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
//! The search records the behavior graph (each state's steps, a stuttering
//! one included, with the conditions' values on each), and the check
//! looks for such a cycle among the strongly connected components of its
//! product with the tableau.

// A cast that could lose bits says why it does not.
#![warn(clippy::cast_possible_truncation)]

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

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

    /// Marks in `used` the predicates the condition reads.
    fn mark(&self, used: &mut [bool]) {
        match self {
            Self::Pred(i, _) => {
                if let Some(u) = used.get_mut(*i) {
                    *u = true;
                }
            }
            Self::And(cs) | Self::Or(cs) => cs.iter().for_each(|c| c.mark(used)),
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

/// A step as the graph keeps it: its target's fingerprint, and its
/// conditions by index in [`Graph::table`]. The fingerprint is kept as
/// four 4-byte words, so that a step takes 20 bytes, where an
/// `Option<u128>` and its alignment made it 48 and two 8-byte words 24 (on
/// `EWD998`, about 6.9 steps a state, most of the behavior graph); a
/// stuttering step has [`STUTTER`] set in its conditions' index. Its
/// target's own state conditions, kept only under `SYMMETRY` or `VIEW`,
/// are apart ([`Graph::targets`]).
#[derive(Debug, Clone, Copy)]
struct Recorded {
    to: [u32; 4],
    bits: u32,
}

const NONE: u32 = u32::MAX;

/// The bit of [`Recorded::bits`] that marks a stuttering step: the
/// conditions' table holds the distinct values the steps have, a few, far
/// from 2^31.
const STUTTER: u32 = 1 << 31;

impl Recorded {
    fn new(to: Option<Fingerprint>, bits: u32) -> Self {
        let fp = to.unwrap_or(0);
        let word = |i: u32| u32::try_from((fp >> (32 * i)) & u128::from(u32::MAX)).unwrap_or(0);
        Self {
            to: [word(0), word(1), word(2), word(3)],
            bits: if to.is_none() { bits | STUTTER } else { bits },
        }
    }

    /// Its target's fingerprint; `None` for a stuttering step.
    fn to(&self) -> Option<Fingerprint> {
        (self.bits & STUTTER == 0).then(|| {
            self.to
                .iter()
                .enumerate()
                .fold(0u128, |fp, (i, &w)| fp | (u128::from(w) << (32 * i)))
        })
    }

    /// Its conditions' index in [`Graph::table`].
    fn bits(&self) -> u32 {
        self.bits & !STUTTER
    }
}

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
    /// The predicates an initial state's conditions read ([`Liveness::initial`]).
    initial_preds: OnceLock<Vec<bool>>,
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
            initial_preds: OnceLock::new(),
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
    /// formulas of the cases, those without one counting as one, a case's
    /// `[]` of a state predicate counted with its tableau formula, as TLC
    /// keeps it there (kripke checks it apart, as `always`).
    pub(crate) fn branches(&self) -> usize {
        let mut seen: Vec<(&Option<Nnf>, Vec<usize>)> = Vec::new();
        for d in self.properties.iter().flat_map(|p| &p.disjuncts) {
            let mut always = d.always.clone();
            always.sort_unstable();
            let key = (&d.tf, always);
            if !seen.contains(&key) {
                seen.push(key);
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

    /// Whether a predicate may read a count of the search through
    /// `TLCGet`, whose value TLC has where it checks the state: the search
    /// then gives those counts as TLC's ([`kripke_eval::set_counts`]).
    pub(crate) fn reads_counts(&self, model: &Model) -> bool {
        self.preds.iter().any(|p| p.reads_counts(model))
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
        // Only the predicates of the cases' initial conditions and of their
        // tableaux' initial nodes, as TLC's `addInitState` evaluates them:
        // the others (`ENABLED` of the fairness among them) TLC evaluates
        // once the state's successors are found, so that an action's error
        // is the next-state action's, after every initial state and its
        // invariants. Those others' bits are not read here.
        let used = self.initial_preds.get_or_init(|| {
            let mut used = vec![false; self.preds.len()];
            for d in self.properties.iter().flat_map(|p| &p.disjuncts) {
                let nodes = d
                    .tableau
                    .initial
                    .iter()
                    .filter_map(|&t| d.tableau.nodes.get(t));
                for c in d.init.iter().copied().chain(nodes.map(|n| n.init_cond)) {
                    if let Some(c) = self.conds.get(c) {
                        c.mark(&mut used);
                    }
                }
            }
            used
        });
        let values = self
            .preds
            .iter()
            .zip(used)
            .map(|(p, &u)| {
                if p.action || !u {
                    return Ok(false);
                }
                model.pred_holds(p, s, None, arena)
            })
            .collect::<Result<Vec<bool>, EvalError>>()?;
        Ok(self.bits(&values))
    }
}

mod components;
mod graph;
mod saved;

use components::{Edges, Inner, NO_NODE, Product, Reach, Want, components, cycle, within};
use graph::Early;
pub(crate) use graph::Graph;

pub(crate) use saved::{read as read_graph, write as write_graph};

#[cfg(test)]
#[path = "liveness_tests.rs"]
mod liveness_tests;
