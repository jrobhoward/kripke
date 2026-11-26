//! Liveness (DESIGN.md, "Liveness").
//!
//! Each property `P` is checked by looking for a behavior that satisfies
//! the specification's fairness and `~P`. Their conjunction, in negation
//! normal form, is put into disjunctive normal form of four kinds of
//! condition, each a boolean combination of predicates:
//!
//! - `I c`: `c` holds of the first state;
//! - `A c`: `[]c`, on every step of the behavior;
//! - `AE c`: `[]<>c`, infinitely often;
//! - `EA c`: `<>[]c`, from some point on.
//!
//! What is left of a disjunct (`<>(P /\ []~Q)` from `~(P ~> Q)`, among
//! others) is checked with a [`Tableau`].
//!
//! A disjunct is satisfied by a lasso: a path from an initial state where
//! every `I` holds, along steps where every `A` holds, to a cycle of steps
//! where every `A` and every `EA` holds and every `AE` holds on some step,
//! all of it running along the tableau's nodes and keeping its promises.
//! The search records the behaviour graph (each state's steps, a stuttering
//! one included, with the conditions' values on each), and the check
//! looks for such a cycle among the strongly connected components of its
//! product with the tableau.

use std::collections::{HashMap, HashSet, VecDeque};

use kripke_eval::{EvalError, Live, Model, OfNext, Pred};
use kripke_ir::Expr;
use kripke_value::{Bump, Value};

use crate::error::TemporalError;
use crate::fingerprint::Fingerprint;
use crate::tableau::Tableau;
use crate::tracelog::Place;

/// The most disjuncts a property's normal form may have (strong
/// fairness doubles them: `SF` is a disjunction).
const MAX_DISJUNCTS: usize = 1 << 16;

/// A boolean combination of predicates, by index; `true` is positive.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Cond {
    Pred(usize, bool),
    And(Vec<Cond>),
    Or(Vec<Cond>),
}

impl Cond {
    fn holds(&self, preds: &[bool]) -> bool {
        match self {
            Self::Pred(i, positive) => preds.get(*i).copied().unwrap_or(false) == *positive,
            Self::And(cs) => cs.iter().all(|c| c.holds(preds)),
            Self::Or(cs) => cs.iter().any(|c| c.holds(preds)),
        }
    }

    fn reads_step(&self, preds: &[Pred<'_>]) -> bool {
        match self {
            Self::Pred(i, _) => preds.get(*i).is_some_and(|p| p.action),
            Self::And(cs) | Self::Or(cs) => cs.iter().any(|c| c.reads_step(preds)),
        }
    }
}

impl Disjunct {
    /// Whether `other` has the same product: tableau, initial and always
    /// conditions.
    fn same_product(&self, other: &Self) -> bool {
        self.tf == other.tf && self.init == other.init && self.always == other.always
    }
}

impl Nnf {
    /// Whether it has an action predicate.
    fn reads_step(&self, preds: &[Pred<'_>]) -> bool {
        match self {
            Self::Pred(i, _) => preds.get(*i).is_some_and(|p| p.action),
            Self::And(xs) | Self::Or(xs) => xs.iter().any(|x| x.reads_step(preds)),
            Self::Always(x) | Self::Eventually(x) => x.reads_step(preds),
        }
    }
}

/// A formula in negation normal form; ordered, for the tableau's sets.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Nnf {
    Pred(usize, bool),
    And(Vec<Nnf>),
    Or(Vec<Nnf>),
    Always(Box<Nnf>),
    Eventually(Box<Nnf>),
}

impl Nnf {
    fn temporal_free(&self) -> bool {
        match self {
            Self::Pred(..) => true,
            Self::And(xs) | Self::Or(xs) => xs.iter().all(Self::temporal_free),
            Self::Always(_) | Self::Eventually(_) => false,
        }
    }

    /// A temporal-free formula as a condition.
    fn cond(&self) -> Cond {
        match self {
            Self::Pred(i, p) => Cond::Pred(*i, *p),
            Self::And(xs) => Cond::And(xs.iter().map(Self::cond).collect()),
            Self::Or(xs) => Cond::Or(xs.iter().map(Self::cond).collect()),
            Self::Always(_) | Self::Eventually(_) => Cond::And(Vec::new()),
        }
    }
}

/// The kinds of condition, by index into [`Liveness::conds`], and the
/// formulas for a tableau, by index into the formulas kept for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Init(usize),
    Always(usize),
    AlwaysEventually(usize),
    EventuallyAlways(usize),
    Tableau(usize),
}

/// One disjunct of a property's normal form.
#[derive(Debug, Clone)]
#[allow(clippy::struct_field_names)]
struct Disjunct {
    init: Vec<usize>,
    always: Vec<usize>,
    ae: Vec<usize>,
    ea: Vec<usize>,
    tableau: Tableau,
    /// What is left to the tableau, for TLC's count of branches.
    tf: Option<Nnf>,
    /// The specification's strong fairness, each `SF_v(A)` a pair of
    /// conditions (`~ENABLED <<A>>_v` eventually always, or `<<A>>_v`
    /// always eventually), kept out of the normal form, which each would
    /// double, and checked on each component as a Streett condition.
    strong: Vec<(usize, usize)>,
}

/// A property to check, with its normal form.
#[derive(Debug)]
struct Property {
    name: String,
    disjuncts: Vec<Disjunct>,
}

/// What the search keeps of a state's steps: to each successor (`None`,
/// the state itself, for the stuttering step), the conditions' values,
/// and with `SYMMETRY` or `VIEW` the successor's own state conditions, of
/// the very state rather than the one kept for its fingerprint.
#[derive(Debug, Default)]
pub(crate) struct Steps {
    steps: Vec<Step>,
}

/// One recorded step: its target (`None`, stuttering), its conditions,
/// and the target's own state conditions when they are kept.
type Step = (Option<Fingerprint>, Box<[u64]>, Option<Box<[u64]>>);

/// A step as the graph keeps it: its conditions and its target's own by
/// index in [`Graph::table`], `NONE` for none.
#[derive(Debug, Clone, Copy)]
struct Recorded {
    to: Option<Fingerprint>,
    bits: u32,
    target: u32,
}

const NONE: u32 = u32::MAX;

/// The liveness properties of a run, their predicates and conditions.
#[derive(Debug)]
pub(crate) struct Liveness<'a> {
    preds: Vec<Pred<'a>>,
    conds: Vec<Cond>,
    /// Each condition's index, so that one is kept once.
    interned: HashMap<Cond, usize>,
    /// Each tableau built, by its formula: cases share one (`SF` doubles
    /// the cases, not their tableaux).
    tableaux: HashMap<Nnf, Tableau>,
    /// The formulas left to tableaux, by [`Item::Tableau`].
    formulas: Vec<Nnf>,
    /// The specification's strong fairness as pairs ([`Disjunct::strong`]).
    strong: Vec<(usize, usize)>,
    /// A successor's state conditions are taken of the successor itself,
    /// not of the state its fingerprint stands for (`SYMMETRY`, `VIEW`).
    pub(crate) actual_targets: bool,
    /// Each predicate's [`OfNext`]: of the next-state action, decided by
    /// the steps the search found rather than by evaluating it.
    of_next: Vec<Option<OfNext>>,
    properties: Vec<Property>,
}

/// A lasso: the places of a path from an initial state and of a cycle,
/// the cycle's last step back to `path[back]`; a cycle of none is the
/// last state stuttering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lasso {
    pub(crate) property: String,
    pub(crate) path: Vec<Place>,
    pub(crate) back: Option<usize>,
}

fn bit(bits: &[u64], i: usize) -> bool {
    bits.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1)
}

impl<'a> Liveness<'a> {
    /// The liveness properties `properties` (name and formula) under the
    /// conjunction of `fairness`, in normal form.
    ///
    /// # Errors
    ///
    /// What kripke does not check yet, in the property named.
    pub(crate) fn new(
        properties: Vec<(String, Live<'a>)>,
        fairness: Vec<Live<'a>>,
    ) -> Result<Self, TemporalError> {
        let mut out = Self {
            preds: Vec::new(),
            conds: Vec::new(),
            interned: HashMap::new(),
            tableaux: HashMap::new(),
            formulas: Vec::new(),
            strong: Vec::new(),
            actual_targets: false,
            of_next: Vec::new(),
            properties: Vec::new(),
        };
        // Strong fairness as pairs; the rest of the fairness into the
        // normal form.
        let mut fair: Vec<Nnf> = Vec::new();
        let mut strong: Vec<(usize, usize)> = Vec::new();
        let mut todo: Vec<Nnf> = fairness.iter().map(|f| out.nnf(f, false)).collect();
        while let Some(f) = todo.pop() {
            match f {
                Nnf::And(xs) => todo.extend(xs),
                Nnf::Or(xs) => match xs.as_slice() {
                    [Nnf::Eventually(e), Nnf::Always(a)]
                        if matches!((&**e, &**a), (Nnf::Always(x), Nnf::Eventually(y))
                            if x.temporal_free() && y.temporal_free()) =>
                    {
                        if let (Nnf::Always(x), Nnf::Eventually(y)) = (&**e, &**a) {
                            let pair = (out.cond(x), out.cond(y));
                            if !strong.contains(&pair) {
                                strong.push(pair);
                            }
                        }
                    }
                    _ => fair.push(Nnf::Or(xs)),
                },
                other => fair.push(other),
            }
        }
        out.strong = strong;
        for (name, p) in properties {
            let mut parts = fair.clone();
            parts.push(out.nnf(&p, true));
            let dnf = out
                .dnf(&Nnf::And(parts))
                .map_err(|why| TemporalError::Property {
                    name: name.clone(),
                    why: Box::new(why),
                })?;
            let mut disjuncts = Vec::with_capacity(dnf.len());
            for items in dnf {
                disjuncts.push(
                    out.disjunct(&items)
                        .map_err(|why| TemporalError::Property {
                            name: name.clone(),
                            why: Box::new(why),
                        })?,
                );
            }
            out.properties.push(Property { name, disjuncts });
        }
        Ok(out)
    }

    fn nnf(&mut self, f: &Live<'a>, negate: bool) -> Nnf {
        match f {
            Live::Pred(p) => {
                self.preds.push(p.clone());
                Nnf::Pred(self.preds.len() - 1, !negate)
            }
            Live::Not(x) => self.nnf(x, !negate),
            Live::And(xs) | Live::Or(xs) => {
                let parts = xs.iter().map(|x| self.nnf(x, negate)).collect();
                if matches!(f, Live::And(_)) != negate {
                    Nnf::And(parts)
                } else {
                    Nnf::Or(parts)
                }
            }
            Live::Always(x) | Live::Eventually(x) => {
                let inner = Box::new(self.nnf(x, negate));
                if matches!(f, Live::Always(_)) != negate {
                    Nnf::Always(inner)
                } else {
                    Nnf::Eventually(inner)
                }
            }
        }
    }

    /// A disjunct of its items, its tableau built.
    fn disjunct(&mut self, items: &[Item]) -> Result<Disjunct, TemporalError> {
        let (mut init, mut always, mut ae, mut ea, mut left) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for item in items {
            match *item {
                Item::Init(c) => init.push(c),
                Item::Always(c) => always.push(c),
                Item::AlwaysEventually(c) => ae.push(c),
                Item::EventuallyAlways(c) => ea.push(c),
                Item::Tableau(f) => left.extend(self.formulas.get(f).cloned()),
            }
        }
        let tf = (!left.is_empty()).then(|| Nnf::And(left.clone()));
        let tableau = match &tf {
            None => Tableau::trivial(self.intern(Cond::And(Vec::new()))),
            Some(f) => {
                if let Some(t) = self.tableaux.get(f) {
                    t.clone()
                } else {
                    let action: Vec<bool> = self.preds.iter().map(|p| p.action).collect();
                    let t = Tableau::new(
                        &left,
                        &|i| action.get(i).copied().unwrap_or(false),
                        &mut |c| self.intern(c),
                    )?;
                    self.tableaux.insert(f.clone(), t.clone());
                    t
                }
            }
        };
        Ok(Disjunct {
            init,
            always,
            ae,
            ea,
            tableau,
            tf,
            strong: self.strong.clone(),
        })
    }

    /// The index of condition `c`, kept once.
    fn intern(&mut self, c: Cond) -> usize {
        if let Some(&i) = self.interned.get(&c) {
            return i;
        }
        self.conds.push(c.clone());
        self.interned.insert(c, self.conds.len() - 1);
        self.conds.len() - 1
    }

    fn cond(&mut self, n: &Nnf) -> usize {
        self.intern(n.cond())
    }

    /// `n` left to a tableau, which, as TLC's, takes no action predicate.
    fn tableau_item(&mut self, n: &Nnf) -> Result<Vec<Vec<Item>>, TemporalError> {
        if n.reads_step(&self.preds) {
            return Err(TemporalError::ActionForm);
        }
        self.formulas.push(n.clone());
        Ok(vec![vec![Item::Tableau(self.formulas.len() - 1)]])
    }

    /// The disjunctive normal form of `n`, each disjunct its items.
    fn dnf(&mut self, n: &Nnf) -> Result<Vec<Vec<Item>>, TemporalError> {
        if n.temporal_free() {
            let c = self.cond(n);
            if self.conds[c].reads_step(&self.preds) {
                return Err(TemporalError::ActionForm);
            }
            return Ok(vec![vec![Item::Init(c)]]);
        }
        match n {
            Nnf::And(xs) => {
                let mut out: Vec<Vec<Item>> = vec![Vec::new()];
                for x in xs {
                    let part = self.dnf(x)?;
                    let mut next = Vec::with_capacity(out.len() * part.len());
                    for a in &out {
                        for b in &part {
                            next.push(a.iter().chain(b).copied().collect());
                        }
                    }
                    if next.len() > MAX_DISJUNCTS {
                        return Err(TemporalError::TooManyCases(MAX_DISJUNCTS));
                    }
                    out = next;
                }
                Ok(out)
            }
            Nnf::Or(xs) => {
                let mut out = Vec::new();
                for x in xs {
                    out.extend(self.dnf(x)?);
                }
                if out.len() > MAX_DISJUNCTS {
                    return Err(TemporalError::TooManyCases(MAX_DISJUNCTS));
                }
                Ok(out)
            }
            Nnf::Always(x) => match &**x {
                Nnf::Eventually(y) if y.temporal_free() => {
                    Ok(vec![vec![Item::AlwaysEventually(self.cond(y))]])
                }
                y if y.temporal_free() => {
                    if y.reads_step(&self.preds) {
                        return Err(TemporalError::ActionForm);
                    }
                    Ok(vec![vec![Item::Always(self.cond(y))]])
                }
                _ => self.tableau_item(n),
            },
            Nnf::Eventually(x) => match &**x {
                Nnf::Always(y) if y.temporal_free() => {
                    Ok(vec![vec![Item::EventuallyAlways(self.cond(y))]])
                }
                _ => self.tableau_item(n),
            },
            Nnf::Pred(..) => self.tableau_item(n),
        }
    }

    /// TLC's number of branches (`OrderOfSolution`s): the distinct tableau
    /// formulas of the cases, those without one counting as one.
    pub(crate) fn branches(&self) -> usize {
        let mut seen: Vec<&Option<Nnf>> = Vec::new();
        for d in self.properties.iter().flat_map(|p| &p.disjuncts) {
            if !seen.contains(&&d.tf) {
                seen.push(&d.tf);
            }
        }
        seen.len()
    }

    fn case(&self, property: usize, disjunct: usize) -> Option<&Disjunct> {
        self.properties.get(property)?.disjuncts.get(disjunct)
    }

    fn words(&self) -> usize {
        self.conds.len().div_ceil(64).max(1)
    }

    /// Each predicate's value: of `s`, or of the step from `s` to `t`
    /// for an action predicate (`t` itself `s`, stuttering, when absent).
    /// Marks the predicates of `next`, the behavior's next-state action
    /// ([`Model::of_next`]).
    pub(crate) fn mark_next(&mut self, model: &Model, next: &Expr) {
        self.of_next = self.preds.iter().map(|p| model.of_next(p, next)).collect();
    }

    fn of_next(&self, i: usize) -> Option<OfNext> {
        self.of_next.get(i).copied().flatten()
    }

    /// The predicates' values on the step from `s` to `t`, a step of the
    /// next-state action when `of_next`.
    fn values<'v>(
        &self,
        model: &'a Model,
        s: &[Value<'v>],
        (t, of_next): (&[Value<'v>], bool),
        state: &[Option<bool>],
        arena: &'v Bump,
    ) -> Result<Vec<bool>, EvalError>
    where
        'a: 'v,
    {
        self.preds
            .iter()
            .enumerate()
            .map(|(i, p)| match state.get(i).copied().flatten() {
                Some(v) => Ok(v),
                None if of_next && self.of_next(i) == Some(OfNext::Angle) => {
                    model.pred_changes(p, s, t, arena)
                }
                None => model.pred_holds(p, s, Some(t), arena),
            })
            .collect()
    }

    /// The state predicates' values of `s` (the others `None`).
    /// With `all`, every successor of `s` by the next-state action
    /// (before constraints, as `ENABLED` takes it), `ENABLED <<Next>>_v`
    /// is read from them.
    fn state_values<'v>(
        &self,
        model: &'a Model,
        s: &[Value<'v>],
        all: Option<&[&[Value<'v>]]>,
        arena: &'v Bump,
    ) -> Result<Vec<Option<bool>>, EvalError>
    where
        'a: 'v,
    {
        self.preds
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if p.action {
                    return Ok(None);
                }
                if let (Some(all), Some(OfNext::Enabled)) = (all, self.of_next(i)) {
                    for t in all {
                        if model.pred_changes(p, s, t, arena)? {
                            return Ok(Some(true));
                        }
                    }
                    return Ok(Some(false));
                }
                model.pred_holds(p, s, None, arena).map(Some)
            })
            .collect()
    }

    fn bits(&self, values: &[bool]) -> Box<[u64]> {
        let mut out = vec![0u64; self.words()];
        for (i, c) in self.conds.iter().enumerate() {
            if c.holds(values) {
                out[i / 64] |= 1 << (i % 64);
            }
        }
        out.into_boxed_slice()
    }

    /// The steps of `s` to `successors` (fingerprint and state), and the
    /// stuttering one, with the conditions' values on each; `all` is
    /// every successor by the next-state action, before constraints, when
    /// known.
    ///
    /// # Errors
    ///
    /// The errors of evaluating a predicate.
    pub(crate) fn steps<'v>(
        &self,
        model: &'a Model,
        s: &[Value<'v>],
        successors: &[(Fingerprint, &[Value<'v>])],
        all: Option<&[&[Value<'v>]]>,
        arena: &'v Bump,
    ) -> Result<Steps, EvalError>
    where
        'a: 'v,
    {
        let state = self.state_values(model, s, all, arena)?;
        let mut steps = Vec::with_capacity(successors.len() + 1);
        for &(fp, t) in successors {
            let values = self.values(model, s, (t, true), &state, arena)?;
            let target = if self.actual_targets {
                Some(self.initial(model, t, arena)?)
            } else {
                None
            };
            steps.push((Some(fp), self.bits(&values), target));
        }
        // Stuttering: `<<Next>>_v` is false on it, `v` unchanged, whether
        // or not it is a step of `Next`.
        let values = self.values(model, s, (s, true), &state, arena)?;
        steps.push((None, self.bits(&values), None));
        Ok(Steps { steps })
    }

    /// The conditions' values at an initial state `s`, for `I` items.
    ///
    /// # Errors
    ///
    /// The errors of evaluating a predicate.
    pub(crate) fn initial<'v>(
        &self,
        model: &'a Model,
        s: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<Box<[u64]>, EvalError>
    where
        'a: 'v,
    {
        let state = self.state_values(model, s, None, arena)?;
        let values: Vec<bool> = state.iter().map(|v| v.unwrap_or(false)).collect();
        Ok(self.bits(&values))
    }
}

/// The behaviour graph, by place in the trace log.
#[derive(Debug, Default)]
pub(crate) struct Graph {
    steps: Vec<Option<Box<[Recorded]>>>,
    /// The distinct conditions' values the steps have, each kept once:
    /// most steps share a few.
    table: Vec<Box<[u64]>>,
    ids: HashMap<Box<[u64]>, u32>,
    /// Each initial state's fingerprint and conditions.
    initial: Vec<(Fingerprint, Box<[u64]>)>,
    /// Each recorded state's place, by fingerprint, as far as the trace
    /// log has been read (`read`), for the early check.
    place_of: HashMap<Fingerprint, Place>,
    read: Place,
    /// TLC's early check, for each case with a tableau of its own.
    early: Vec<Early>,
    /// The behavior the early check found, as places.
    pub(crate) prefix: Option<Vec<Place>>,
}

/// The product of the graph so far with one case's tableau, kept as the
/// search goes, as TLC keeps it: a node reached that settles the case (its
/// tableau steps to an accepting node) is a violation whatever follows, and
/// TLC reports it at once, as a finite behavior (exit 12). TLC assumes any
/// behavior so far can go on fairly, and so does this check: it ignores the
/// case's fairness. A case with an always condition (in TLC's tableau, a
/// `[]` that never settles) has none.
#[derive(Debug)]
struct Early {
    property: usize,
    disjunct: usize,
    /// Each product node (state, tableau node) reached, and the one it was
    /// reached from.
    pred: HashMap<(usize, usize), Option<(usize, usize)>>,
    /// Each state's tableau nodes reached, in the order reached.
    at: HashMap<usize, Vec<usize>>,
    /// Nodes of states not yet expanded whose predicates are still to be
    /// tested of their state, which is known once it is.
    unchecked: HashSet<(usize, usize)>,
}

impl Graph {
    /// An empty graph for `live`'s cases.
    pub(crate) fn new(live: &Liveness<'_>) -> Self {
        let mut early: Vec<Early> = Vec::new();
        for (property, p) in live.properties.iter().enumerate() {
            for (disjunct, d) in p.disjuncts.iter().enumerate() {
                // One for each group of cases with one tableau and initial
                // conditions, as TLC's check is one for each of its groups.
                let shared = early.iter().any(|e| {
                    e.property == property
                        && live
                            .case(property, e.disjunct)
                            .is_some_and(|o| o.tf == d.tf && o.init == d.init)
                });
                // Only a tableau with an accepting node can settle a case
                // (`~(P ~> Q)`'s, whose `[]~Q` never settles, has none).
                let settles = d.tableau.nodes.iter().any(|n| n.accepting);
                if !d.tableau.trivial && d.always.is_empty() && settles && !shared {
                    early.push(Early {
                        property,
                        disjunct,
                        pred: HashMap::new(),
                        at: HashMap::new(),
                        unchecked: HashSet::new(),
                    });
                }
            }
        }
        Self {
            early,
            ..Self::default()
        }
    }

    /// Records an initial state, by fingerprint, and its conditions;
    /// `log_len` and `fp_of` read the trace log.
    pub(crate) fn add_initial(
        &mut self,
        fp: Fingerprint,
        bits: Box<[u64]>,
        live: &Liveness<'_>,
        log_len: Place,
        fp_of: &dyn Fn(Place) -> Option<Fingerprint>,
    ) {
        self.read_log(log_len, fp_of);
        let Some(s) = self
            .place_of
            .get(&fp)
            .and_then(|p| usize::try_from(*p).ok())
        else {
            return;
        };
        for e in &mut self.early {
            let Some(d) = live.case(e.property, e.disjunct) else {
                continue;
            };
            if !d.init.iter().all(|&c| bit(&bits, c)) {
                continue;
            }
            for &t in &d.tableau.initial {
                let ok = d
                    .tableau
                    .nodes
                    .get(t)
                    .is_some_and(|n| bit(&bits, n.init_cond));
                if ok && !e.pred.contains_key(&(s, t)) {
                    e.pred.insert((s, t), None);
                    e.at.entry(s).or_default().push(t);
                }
            }
        }
        self.initial.push((fp, bits));
    }

    /// The index of `bits` in the table, kept once.
    fn intern(&mut self, bits: Box<[u64]>) -> u32 {
        if let Some(&i) = self.ids.get(&bits) {
            return i;
        }
        let i = u32::try_from(self.table.len()).unwrap_or(NONE);
        self.table.push(bits.clone());
        self.ids.insert(bits, i);
        i
    }

    /// Each recorded state's place, as far as the trace log goes.
    fn read_log(&mut self, log_len: Place, fp_of: &dyn Fn(Place) -> Option<Fingerprint>) {
        while self.read < log_len {
            if let Some(fp) = fp_of(self.read) {
                self.place_of.entry(fp).or_insert(self.read);
            }
            self.read += 1;
        }
    }

    /// Records the steps of the state at `place`, expanded; with TLC's
    /// early check, a violation found: the property, the behavior that
    /// settles it kept as [`Graph::prefix`]. `log_len` and `fp_of` read the
    /// trace log.
    pub(crate) fn add_steps(
        &mut self,
        place: Place,
        steps: Steps,
        live: &Liveness<'_>,
        log_len: Place,
        fp_of: &dyn Fn(Place) -> Option<Fingerprint>,
    ) -> Option<String> {
        let at = usize::try_from(place).unwrap_or(usize::MAX);
        if self.steps.len() <= at {
            self.steps.resize_with(at + 1, || None);
        }
        let recorded: Box<[Recorded]> = steps
            .steps
            .into_iter()
            .map(|(to, bits, target)| Recorded {
                to,
                bits: self.intern(bits),
                target: target.map_or(NONE, |t| self.intern(t)),
            })
            .collect();
        self.steps[at] = Some(recorded);
        if self.early.is_empty() {
            return None;
        }
        self.read_log(log_len, fp_of);
        let Self {
            steps,
            table,
            place_of,
            early,
            prefix,
            ..
        } = self;
        for e in early.iter_mut() {
            let Some(d) = live.case(e.property, e.disjunct) else {
                continue;
            };
            if let Some(chain) = e.expand(at, &d.tableau, steps, table, place_of) {
                *prefix = Some(chain);
                return Some(live.properties.get(e.property)?.name.clone());
            }
        }
        None
    }

    /// The first violation of a property, in their order: a lasso; `fps`
    /// gives each place's fingerprint.
    pub(crate) fn check(
        &self,
        live: &Liveness<'_>,
        places: usize,
        fp_of: &dyn Fn(Place) -> Option<Fingerprint>,
    ) -> Option<Lasso> {
        // Each step's target as a place.
        let mut place_of: HashMap<Fingerprint, Place> = HashMap::with_capacity(places);
        for p in 0..places as u64 {
            if let Some(fp) = fp_of(p) {
                place_of.entry(fp).or_insert(p);
            }
        }
        // A state's own state conditions: those of its first step, all of
        // which share them.
        let row = |i: u32| self.table.get(i as usize).map_or(&[][..], |b| &b[..]);
        let own = |w: usize| -> &[u64] {
            self.steps
                .get(w)
                .and_then(Option::as_ref)
                .and_then(|s| s.first())
                .map_or(&[], |r| row(r.bits))
        };
        let edges: Vec<Vec<Edge<'_>>> = (0..places)
            .map(|v| {
                self.steps
                    .get(v)
                    .and_then(Option::as_ref)
                    .map(|s| {
                        s.iter()
                            .filter_map(|r| {
                                let w = match r.to {
                                    None => v,
                                    Some(fp) => usize::try_from(*place_of.get(&fp)?).ok()?,
                                };
                                let target = if r.target == NONE {
                                    own(w)
                                } else {
                                    row(r.target)
                                };
                                Some((w, row(r.bits), target))
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect();
        let initial: Vec<(usize, &[u64])> = self
            .initial
            .iter()
            .filter_map(|(fp, bits)| Some((usize::try_from(*place_of.get(fp)?).ok()?, &bits[..])))
            .collect();
        for property in &live.properties {
            // Cases that share a tableau and their initial and always
            // conditions share a product and its components, as TLC's
            // `OrderOfSolution` groups its cases (`SF` doubles them).
            let mut groups: Vec<Vec<&Disjunct>> = Vec::new();
            for d in &property.disjuncts {
                match groups.iter_mut().find(|g| g[0].same_product(d)) {
                    Some(g) => g.push(d),
                    None => groups.push(vec![d]),
                }
            }
            for group in &groups {
                if let Some((path, back)) = Self::lasso(group, &edges, &initial) {
                    return Some(Lasso {
                        property: property.name.clone(),
                        path,
                        back,
                    });
                }
            }
        }
        None
    }

    /// A lasso satisfying a case of `group`, which share a product: the
    /// path's places and where the cycle goes back to (`None`: the last
    /// state stutters).
    fn lasso(
        group: &[&Disjunct],
        edges: &[Vec<Edge<'_>>],
        initial: &[(usize, &[u64])],
    ) -> Option<(Vec<Place>, Option<usize>)> {
        let first = group.first()?;
        let product = Product {
            edges,
            tableau: &first.tableau,
            k: first.tableau.nodes.len().max(1),
        };
        let path_ok = |bits: &[u64]| first.always.iter().all(|&c| bit(bits, c));
        let reach = Self::reach(first, &product, initial, &path_ok);
        let comps = components(&product, &reach, &path_ok);
        for d in group {
            let cycle_ok = |bits: &[u64]| path_ok(bits) && d.ea.iter().all(|&c| bit(bits, c));
            for comp in &comps {
                // Within the component, the steps that keep the case's
                // eventually-always conditions, split again.
                let parts = if d.ea.is_empty() {
                    vec![comp.clone()]
                } else {
                    within(&product, comp, &reach, &cycle_ok)
                };
                for nodes in parts {
                    if let Some(found) = Self::streett(d, &product, &reach, nodes, &cycle_ok) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }

    /// A lasso of case `d` through strongly connected `nodes` under its
    /// strong fairness, by the Streett check: a pair is kept in a
    /// component with a step of its action, or whose steps all keep its
    /// action disabled; a component where a pair is neither is cut to the
    /// steps that keep it disabled and split again.
    fn streett(
        d: &Disjunct,
        product: &Product<'_, '_>,
        reach: &Reach,
        nodes: Vec<usize>,
        cycle_ok: &dyn Fn(&[u64]) -> bool,
    ) -> Option<(Vec<Place>, Option<usize>)> {
        let mut work: Vec<(Vec<usize>, Vec<usize>)> = vec![(nodes, Vec::new())];
        while let Some((nodes, cut)) = work.pop() {
            let ok = |bits: &[u64]| cycle_ok(bits) && cut.iter().all(|&c| bit(bits, c));
            let set: HashSet<usize> = nodes.iter().copied().collect();
            let steps: Vec<&[u64]> = nodes
                .iter()
                .flat_map(|&v| product.succ(v, &ok))
                .filter(|(w, _)| set.contains(w))
                .map(|(_, bits)| bits)
                .collect();
            if steps.is_empty() {
                continue;
            }
            // Pairs neither taken nor kept disabled here.
            let broken: Vec<usize> = d
                .strong
                .iter()
                .filter(|&&(off, act)| {
                    !steps.iter().any(|b| bit(b, act)) && !steps.iter().all(|b| bit(b, off))
                })
                .map(|&(off, _)| off)
                .collect();
            if broken.is_empty() {
                // The pairs taken here, the cycle through a step of each.
                let taken: Vec<usize> = d
                    .strong
                    .iter()
                    .filter(|&&(off, act)| {
                        steps.iter().any(|b| bit(b, act)) && !steps.iter().all(|b| bit(b, off))
                    })
                    .map(|&(_, act)| act)
                    .collect();
                if let Some(found) = Self::accept(d, product, reach, &nodes, &ok, &taken) {
                    return Some(found);
                }
                continue;
            }
            let mut tighter = cut.clone();
            tighter.extend(broken);
            let ok2 = |bits: &[u64]| cycle_ok(bits) && tighter.iter().all(|&c| bit(bits, c));
            for sub in within(product, &nodes, reach, &ok2).into_iter().rev() {
                work.push((sub, tighter.clone()));
            }
        }
        None
    }

    /// The lasso of case `d` through strongly connected `nodes` (nearest
    /// an initial node first), if they make one: a step inside, a step
    /// meeting each always-eventually condition and each of `taken`, a
    /// node keeping each promise.
    fn accept(
        d: &Disjunct,
        product: &Product<'_, '_>,
        reach: &Reach,
        nodes: &[usize],
        cycle_ok: &dyn Fn(&[u64]) -> bool,
        taken: &[usize],
    ) -> Option<(Vec<Place>, Option<usize>)> {
        // The component's own steps, by node.
        let local: HashMap<usize, usize> = nodes.iter().enumerate().map(|(i, &v)| (v, i)).collect();
        let inner: Vec<Vec<(usize, &[u64])>> = nodes
            .iter()
            .map(|&v| {
                product
                    .succ(v, cycle_ok)
                    .into_iter()
                    .filter_map(|(w, bits)| Some((*local.get(&w)?, bits)))
                    .collect()
            })
            .collect();
        if inner.iter().all(Vec::is_empty) {
            return None;
        }
        // What the cycle must pass through: a step meeting each
        // always-eventually condition, a node keeping each promise.
        let mut wants: Vec<Want<'_>> = Vec::new();
        for &c in d.ae.iter().chain(taken) {
            wants.push(Want::Step(Box::new(move |bits: &[u64]| bit(bits, c))));
        }
        for keeps in &d.tableau.promises {
            let nodes = &nodes;
            let k = product.k;
            wants.push(Want::Node(Box::new(move |v| {
                keeps.get(nodes[v] % k).copied().unwrap_or(false)
            })));
        }
        if !wants.iter().all(|want| match want {
            Want::Step(ok) => inner.iter().flatten().any(|(_, bits)| ok(bits)),
            Want::Node(ok) => (0..inner.len()).any(ok),
        }) {
            return None;
        }
        // The path to the component's nearest node, then the cycle, as
        // states: a step between two nodes of one state is stuttering,
        // not a state of its own.
        let start = nodes[0];
        let mut chain = vec![start];
        let mut at = start;
        while let Some(p) = reach.pred[at] {
            chain.push(p);
            at = p;
        }
        chain.reverse();
        let mut path: Vec<usize> = Vec::new();
        for v in chain {
            let s = product.state(v);
            if path.last() != Some(&s) {
                path.push(s);
            }
        }
        let back_index = path.len() - 1;
        let start_state = product.state(start);
        let cycle = cycle(&wants, &inner)?;
        let mut shown: Vec<usize> = Vec::new();
        for i in cycle {
            let s = product.state(nodes[i]);
            if shown.last().copied().unwrap_or(start_state) != s {
                shown.push(s);
            }
        }
        if shown.last() == Some(&start_state) {
            shown.pop();
        }
        let stutters = shown.is_empty();
        path.extend(shown);
        let places = path.into_iter().map(|v| v as Place).collect();
        Some((places, (!stutters).then_some(back_index)))
    }

    /// The product's nodes reachable from its initial ones (an initial
    /// state where every `I` of `d` holds, at an initial node of its
    /// tableau whose state predicates hold), along steps where `path_ok`.
    fn reach(
        d: &Disjunct,
        product: &Product<'_, '_>,
        initial: &[(usize, &[u64])],
        path_ok: &dyn Fn(&[u64]) -> bool,
    ) -> Reach {
        let n = product.len();
        let mut reach = Reach {
            pred: vec![None; n],
            seen: vec![false; n],
            order: vec![usize::MAX; n],
        };
        // Breadth first by states, a step between two tableau nodes of one
        // state costing nothing (it is stuttering): the shortest behavior
        // to each node, not the fewest product steps.
        let mut dist = vec![usize::MAX; n];
        let mut reached = 0;
        let mut queue = VecDeque::new();
        for &(s, bits) in initial {
            if s >= product.edges.len() || !d.init.iter().all(|&c| bit(bits, c)) {
                continue;
            }
            for &t in &product.tableau.initial {
                let cond = product.tableau.nodes.get(t).map(|n| n.init_cond);
                let v = s * product.k + t;
                if cond.is_some_and(|c| bit(bits, c)) && dist[v] == usize::MAX {
                    dist[v] = 0;
                    reach.seen[v] = true;
                    queue.push_back(v);
                }
            }
        }
        let mut done = vec![false; n];
        while let Some(v) = queue.pop_front() {
            if done[v] {
                continue;
            }
            done[v] = true;
            reach.order[v] = reached;
            reached += 1;
            for (w, _) in product.succ(v, path_ok) {
                let cost = usize::from(product.state(w) != product.state(v));
                if dist[v] + cost < dist[w] {
                    dist[w] = dist[v] + cost;
                    reach.seen[w] = true;
                    reach.pred[w] = Some(v);
                    if cost == 0 {
                        queue.push_front(w);
                    } else {
                        queue.push_back(w);
                    }
                }
            }
        }
        reach
    }
}

impl Early {
    /// Product nodes of state `s`, just expanded, taken along its steps
    /// and on through states expanded before; a node that settles the
    /// case: the states of the behavior to it.
    fn expand(
        &mut self,
        s: usize,
        tableau: &Tableau,
        steps: &[Option<Box<[Recorded]>>],
        table: &[Box<[u64]>],
        place_of: &HashMap<Fingerprint, Place>,
    ) -> Option<Vec<Place>> {
        let expanded = |v: usize| steps.get(v).is_some_and(Option::is_some);
        let row = |i: u32| table.get(i as usize).map(|b| &b[..]);
        // A state's own state conditions, once it is expanded.
        let own = |v: usize| {
            steps
                .get(v)
                .and_then(Option::as_ref)
                .and_then(|st| st.first())
                .and_then(|r| row(r.bits))
        };
        let holds =
            |bits: &[u64], t: usize| tableau.nodes.get(t).is_some_and(|n| bit(bits, n.init_cond));
        // A node settles the case when it steps to an accepting node (its
        // predicates hold of its state: it is made only then).
        let settles = |t: usize| {
            tableau.nodes.get(t).is_some_and(|node| {
                node.next
                    .iter()
                    .any(|&m| tableau.nodes.get(m).is_some_and(|n| n.accepting))
            })
        };
        // The nodes of `s` made before it was expanded, their predicates
        // now tested of it.
        let mut work: VecDeque<(usize, usize)> = VecDeque::new();
        let made: Vec<usize> = self.at.get(&s).cloned().unwrap_or_default();
        let mut kept = Vec::with_capacity(made.len());
        for t in made {
            if self.unchecked.remove(&(s, t)) && !own(s).is_some_and(|b| holds(b, t)) {
                self.pred.remove(&(s, t));
                continue;
            }
            kept.push(t);
        }
        self.at.insert(s, kept.clone());
        for t in kept {
            if settles(t) {
                return Some(self.chain((s, t)));
            }
            work.push_back((s, t));
        }
        while let Some((v, t)) = work.pop_front() {
            let (Some(Some(out)), Some(node)) = (steps.get(v), tableau.nodes.get(t)) else {
                continue;
            };
            // The stuttering step first, as TLC takes it.
            let order = out
                .iter()
                .rev()
                .take(1)
                .chain(out.iter().rev().skip(1).rev());
            for r in order {
                let (to, bits) = (&r.to, row(r.bits).unwrap_or_default());
                let target = if r.target == NONE {
                    None
                } else {
                    row(r.target)
                };
                if !holds(bits, t) {
                    continue;
                }
                let w = match to {
                    None => v,
                    Some(fp) => match place_of.get(fp).and_then(|p| usize::try_from(*p).ok()) {
                        Some(w) => w,
                        None => continue,
                    },
                };
                // The target's own conditions: given with the step, or the
                // state's once it is expanded, or tested when it is.
                let known = target.or_else(|| own(w));
                for &m in &node.next {
                    if self.pred.contains_key(&(w, m)) {
                        continue;
                    }
                    if let Some(b) = known
                        && !holds(b, m)
                    {
                        continue;
                    }
                    self.pred.insert((w, m), Some((v, t)));
                    self.at.entry(w).or_default().push(m);
                    if known.is_none() {
                        self.unchecked.insert((w, m));
                    } else if expanded(w) {
                        if settles(m) {
                            return Some(self.chain((w, m)));
                        }
                        work.push_back((w, m));
                    }
                }
            }
        }
        None
    }

    /// The states of the way to product node `v`, a stuttering step not a
    /// state of its own.
    fn chain(&self, v: (usize, usize)) -> Vec<Place> {
        let mut nodes = vec![v];
        let mut at = v;
        while let Some(Some(p)) = self.pred.get(&at) {
            nodes.push(*p);
            at = *p;
        }
        nodes.reverse();
        let mut out: Vec<Place> = Vec::new();
        for (s, _) in nodes {
            let p = s as Place;
            if out.last() != Some(&p) {
                out.push(p);
            }
        }
        out
    }
}

/// A step of the graph: its target, its conditions, and the target's own
/// state conditions.
type Edge<'b> = (usize, &'b [u64], &'b [u64]);

/// The product of the behaviour graph and a tableau: node `s * k + t` is
/// state `s` at tableau node `t`, and it steps along each step of `s`
/// (when `t`'s predicates hold of `s`) to each successor of `t` whose
/// predicates hold of the step's target, the very successor under
/// `SYMMETRY` or `VIEW` (TLC's `tnode.isConsistent(s1)`). Without them
/// the two tests are one; with them, both, as TLC finds the violations
/// of a symmetric model it finds.
struct Product<'g, 'b> {
    edges: &'g [Vec<Edge<'b>>],
    tableau: &'g Tableau,
    k: usize,
}

impl<'b> Product<'_, 'b> {
    fn len(&self) -> usize {
        self.edges.len().saturating_mul(self.k)
    }

    fn state(&self, v: usize) -> usize {
        v / self.k
    }

    /// The steps of node `v` whose conditions meet `ok`.
    fn succ(&self, v: usize, ok: &dyn Fn(&[u64]) -> bool) -> Vec<(usize, &'b [u64])> {
        let (s, t) = (v / self.k, v % self.k);
        let (Some(out), Some(node)) = (self.edges.get(s), self.tableau.nodes.get(t)) else {
            return Vec::new();
        };
        let nodes = &self.tableau.nodes;
        out.iter()
            .filter(|(_, bits, _)| bit(bits, node.init_cond) && ok(bits))
            .flat_map(|&(w, bits, target)| {
                node.next
                    .iter()
                    .filter(move |&&m| nodes.get(m).is_some_and(|n| bit(target, n.init_cond)))
                    .map(move |&m| (w * self.k + m, bits))
            })
            .collect()
    }
}

/// The strongly connected components of `comp`'s nodes along steps where
/// `cycle_ok` holds, each its nodes nearest an initial node first, the
/// component nearest first.
fn within(
    product: &Product<'_, '_>,
    comp: &[usize],
    reach: &Reach,
    cycle_ok: &dyn Fn(&[u64]) -> bool,
) -> Vec<Vec<usize>> {
    let local: HashMap<usize, usize> = comp.iter().enumerate().map(|(i, &v)| (v, i)).collect();
    let found = tarjan(comp.len(), |i| {
        product
            .succ(comp[i], cycle_ok)
            .into_iter()
            .filter_map(|(w, _)| local.get(&w).copied())
            .collect()
    });
    let mut members: Vec<Vec<usize>> = Vec::new();
    for (i, c) in found.iter().enumerate() {
        if let Some(c) = *c {
            if members.len() <= c {
                members.resize_with(c + 1, Vec::new);
            }
            members[c].push(comp[i]);
        }
    }
    members.retain(|nodes| !nodes.is_empty());
    for nodes in &mut members {
        nodes.sort_by_key(|&v| reach.order[v]);
    }
    members.sort_by_key(|nodes| nodes.first().map_or(usize::MAX, |&v| reach.order[v]));
    members
}

/// What [`Graph::reach`] finds: each node's predecessor on a shortest
/// path, whether it is reached, and when, breadth first.
struct Reach {
    pred: Vec<Option<usize>>,
    seen: Vec<bool>,
    order: Vec<usize>,
}

/// The strongly connected components of the reached nodes along steps
/// where `cycle_ok` holds: the component nearest an initial node first,
/// each its nodes, nearest first.
fn components(
    product: &Product<'_, '_>,
    reach: &Reach,
    cycle_ok: &dyn Fn(&[u64]) -> bool,
) -> Vec<Vec<usize>> {
    let comp = tarjan(product.len(), |v| {
        if !reach.seen[v] {
            return Vec::new();
        }
        product
            .succ(v, cycle_ok)
            .into_iter()
            .filter(|(w, _)| reach.seen[*w])
            .map(|(w, _)| w)
            .collect()
    });
    let mut members: Vec<Vec<usize>> = Vec::new();
    for (v, c) in comp.iter().enumerate() {
        if let Some(c) = *c
            && reach.seen[v]
        {
            if members.len() <= c {
                members.resize_with(c + 1, Vec::new);
            }
            members[c].push(v);
        }
    }
    members.retain(|nodes| !nodes.is_empty());
    for nodes in &mut members {
        nodes.sort_by_key(|&v| reach.order[v]);
    }
    members.sort_by_key(|nodes| nodes.first().map_or(usize::MAX, |&v| reach.order[v]));
    members
}

/// What a cycle must pass through: a step with these conditions, or a
/// node (by its index in the component) of this kind.
enum Want<'w> {
    Step(StepTest<'w>),
    Node(Box<dyn Fn(usize) -> bool + 'w>),
}

/// A test of a step's conditions.
type StepTest<'w> = Box<dyn Fn(&[u64]) -> bool + 'w>;

/// A cycle from node 0 of a strongly connected component back to it, at
/// least one step, through each of `wants`; `inner` gives each node's
/// steps inside the component. Its nodes after the first, the last 0.
fn cycle(wants: &[Want<'_>], inner: &[Vec<(usize, &[u64])>]) -> Option<Vec<usize>> {
    let mut cycle: Vec<usize> = Vec::new();
    let mut cur = 0;
    let met = |cycle: &[usize], want: &Want<'_>| match want {
        Want::Node(ok) => ok(0) || cycle.iter().any(|&v| ok(v)),
        Want::Step(ok) => {
            let mut from = 0;
            cycle.iter().any(|&to| {
                let hit = inner[from].iter().any(|(w, bits)| *w == to && ok(bits));
                from = to;
                hit
            })
        }
    };
    for want in wants {
        if met(&cycle, want) {
            continue;
        }
        match want {
            Want::Step(ok) => {
                let (a, b) = inner.iter().enumerate().find_map(|(v, out)| {
                    out.iter().find(|(_, bits)| ok(bits)).map(|(w, _)| (v, *w))
                })?;
                if a != cur {
                    cycle.extend(way(inner, cur, a)?);
                }
                cycle.push(b);
                cur = b;
            }
            Want::Node(ok) => {
                let a = (0..inner.len()).find(|&v| ok(v))?;
                cycle.extend(way(inner, cur, a)?);
                cur = a;
            }
        }
    }
    if cur != 0 || cycle.is_empty() {
        cycle.extend(way(inner, cur, 0)?);
    }
    Some(cycle)
}

/// A shortest way from `from` to `to` along `inner`'s steps, at least one
/// step: its nodes after `from`.
fn way(inner: &[Vec<(usize, &[u64])>], from: usize, to: usize) -> Option<Vec<usize>> {
    let mut prev: Vec<Option<usize>> = vec![None; inner.len()];
    let mut queue = VecDeque::from([from]);
    while let Some(v) = queue.pop_front() {
        for &(w, _) in &inner[v] {
            if w == to {
                let mut out = vec![w];
                let mut cur = v;
                while cur != from {
                    out.push(cur);
                    cur = prev[cur]?;
                }
                out.reverse();
                return Some(out);
            }
            if w != from && prev[w].is_none() {
                prev[w] = Some(v);
                queue.push_back(w);
            }
        }
    }
    None
}

/// Strongly connected components of a graph of `n` nodes, by Tarjan's
/// algorithm without recursion: each node's component, numbered in the
/// order the components complete. Every node has one; whether a
/// component has a step inside it is for the caller to see.
fn tarjan(n: usize, succ: impl Fn(usize) -> Vec<usize>) -> Vec<Option<usize>> {
    let mut index = vec![usize::MAX; n];
    let mut low = vec![0usize; n];
    let mut on_stack = vec![false; n];
    let mut stack = Vec::new();
    let mut comp = vec![None; n];
    let mut next_index = 0;
    let mut next_comp = 0;
    for root in 0..n {
        if index[root] != usize::MAX {
            continue;
        }
        let mut work: Vec<(usize, Vec<usize>, usize)> = vec![(root, succ(root), 0)];
        index[root] = next_index;
        low[root] = next_index;
        next_index += 1;
        stack.push(root);
        on_stack[root] = true;
        while let Some((v, ws, i)) = work.last_mut() {
            let v = *v;
            if let Some(&w) = ws.get(*i) {
                *i += 1;
                if index[w] == usize::MAX {
                    index[w] = next_index;
                    low[w] = next_index;
                    next_index += 1;
                    stack.push(w);
                    on_stack[w] = true;
                    let s = succ(w);
                    work.push((w, s, 0));
                } else if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
            } else {
                work.pop();
                if let Some((u, _, _)) = work.last() {
                    let u = *u;
                    low[u] = low[u].min(low[v]);
                }
                if low[v] == index[v] {
                    while let Some(w) = stack.pop() {
                        on_stack[w] = false;
                        comp[w] = Some(next_comp);
                        if w == v {
                            break;
                        }
                    }
                    next_comp += 1;
                }
            }
        }
    }
    comp
}

/// The behaviour graph as a checkpoint keeps it (`graph-N.bin`): little
/// endian, counts before lists, `u64::MAX` for none.
mod saved {
    use std::io;

    use super::{Early, Fingerprint, Graph, HashMap, HashSet, Recorded};
    use crate::checkpoint::Hashed;

    const NO: u64 = u64::MAX;

    fn put(out: &mut Vec<u8>, n: u64) {
        out.extend_from_slice(&n.to_le_bytes());
    }

    fn put_fp(out: &mut Vec<u8>, fp: Fingerprint) {
        out.extend_from_slice(&fp.to_le_bytes());
    }

    fn put_bits(out: &mut Vec<u8>, bits: &[u64]) {
        put(out, bits.len() as u64);
        for &w in bits {
            put(out, w);
        }
    }

    /// The graph, in bytes, into `file` a chunk at a time.
    ///
    /// # Errors
    ///
    /// The system's.
    pub(crate) fn write(g: &Graph, file: &mut Hashed) -> io::Result<()> {
        let out = file.buf();
        put(out, g.table.len() as u64);
        for bits in &g.table {
            put_bits(file.buf(), bits);
            file.spill()?;
        }
        put(file.buf(), g.steps.len() as u64);
        for s in &g.steps {
            let out = file.buf();
            match s {
                None => put(out, NO),
                Some(steps) => {
                    put(out, steps.len() as u64);
                    for r in steps.iter() {
                        match r.to {
                            None => out.push(0),
                            Some(fp) => {
                                out.push(1);
                                put_fp(out, fp);
                            }
                        }
                        put(out, u64::from(r.bits));
                        put(out, u64::from(r.target));
                    }
                }
            }
            file.spill()?;
        }
        put(file.buf(), g.initial.len() as u64);
        for (fp, bits) in &g.initial {
            put_fp(file.buf(), *fp);
            put_bits(file.buf(), bits);
            file.spill()?;
        }
        put(file.buf(), g.early.len() as u64);
        for e in &g.early {
            let out = file.buf();
            put(out, e.property as u64);
            put(out, e.disjunct as u64);
            let mut pred: Vec<_> = e.pred.iter().collect();
            pred.sort_unstable();
            put(out, pred.len() as u64);
            for (&(s, t), from) in pred {
                put(out, s as u64);
                put(out, t as u64);
                match from {
                    None => put(out, NO),
                    Some((v, u)) => {
                        put(out, *v as u64);
                        put(out, *u as u64);
                    }
                }
            }
            let mut at: Vec<_> = e.at.iter().collect();
            at.sort_unstable();
            put(out, at.len() as u64);
            for (&s, ts) in at {
                put(out, s as u64);
                put(out, ts.len() as u64);
                for &t in ts {
                    put(out, t as u64);
                }
            }
            let mut unchecked: Vec<_> = e.unchecked.iter().collect();
            unchecked.sort_unstable();
            put(out, unchecked.len() as u64);
            for &(s, t) in unchecked {
                put(out, s as u64);
                put(out, t as u64);
            }
            file.spill()?;
        }
        Ok(())
    }

    struct Input<'a>(&'a [u8]);

    impl Input<'_> {
        fn take(&mut self, n: usize) -> Option<&[u8]> {
            if self.0.len() < n {
                return None;
            }
            let (head, rest) = self.0.split_at(n);
            self.0 = rest;
            Some(head)
        }

        fn u64(&mut self) -> Option<u64> {
            Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
        }

        fn usize(&mut self) -> Option<usize> {
            usize::try_from(self.u64()?).ok()
        }

        fn fp(&mut self) -> Option<Fingerprint> {
            Some(u128::from_le_bytes(self.take(16)?.try_into().ok()?))
        }

        fn bits(&mut self) -> Option<Box<[u64]>> {
            let n = self.usize()?;
            (0..n).map(|_| self.u64()).collect()
        }
    }

    /// The graph `write` wrote, for the search to go on with; `None`
    /// when the bytes are not one.
    pub(crate) fn read(bytes: &[u8]) -> Option<Graph> {
        let mut input = Input(bytes);
        let mut g = Graph::default();
        for _ in 0..input.usize()? {
            let bits = input.bits()?;
            let i = u32::try_from(g.table.len()).ok()?;
            g.ids.insert(bits.clone(), i);
            g.table.push(bits);
        }
        for _ in 0..input.usize()? {
            let steps = read_steps(&mut input)?;
            g.steps.push(steps);
        }
        for _ in 0..input.usize()? {
            let fp = input.fp()?;
            g.initial.push((fp, input.bits()?));
        }
        for _ in 0..input.usize()? {
            g.early.push(read_early(&mut input)?);
        }
        input.0.is_empty().then_some(g)
    }

    /// One state's steps, `None` for a state not expanded.
    fn read_steps(input: &mut Input<'_>) -> Option<Option<Box<[Recorded]>>> {
        let n = input.u64()?;
        if n == NO {
            return Some(None);
        }
        let mut steps = Vec::with_capacity(usize::try_from(n).ok()?);
        for _ in 0..n {
            let to = match input.take(1)?[0] {
                0 => None,
                _ => Some(input.fp()?),
            };
            let bits = u32::try_from(input.u64()?).ok()?;
            let target = u32::try_from(input.u64()?).ok()?;
            steps.push(Recorded { to, bits, target });
        }
        Some(Some(steps.into_boxed_slice()))
    }

    /// One early check's product so far.
    fn read_early(input: &mut Input<'_>) -> Option<Early> {
        let property = input.usize()?;
        let disjunct = input.usize()?;
        let mut pred = HashMap::new();
        for _ in 0..input.usize()? {
            let key = (input.usize()?, input.usize()?);
            let v = input.u64()?;
            let from = if v == NO {
                None
            } else {
                Some((usize::try_from(v).ok()?, input.usize()?))
            };
            pred.insert(key, from);
        }
        let mut at = HashMap::new();
        for _ in 0..input.usize()? {
            let s = input.usize()?;
            let ts: Option<Vec<usize>> = (0..input.usize()?).map(|_| input.usize()).collect();
            at.insert(s, ts?);
        }
        let mut unchecked = HashSet::new();
        for _ in 0..input.usize()? {
            unchecked.insert((input.usize()?, input.usize()?));
        }
        Some(Early {
            property,
            disjunct,
            pred,
            at,
            unchecked,
        })
    }
}

pub(crate) use saved::{read as read_graph, write as write_graph};

#[cfg(test)]
#[path = "liveness_tests.rs"]
mod liveness_tests;
