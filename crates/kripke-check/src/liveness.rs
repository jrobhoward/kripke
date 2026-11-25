//! Liveness (ROADMAP L1; DESIGN.md, "Liveness").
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
//! A disjunct is satisfied by a lasso: a path from an initial state where
//! every `I` holds, along steps where every `A` holds, to a cycle of steps
//! where every `A` and every `EA` holds and every `AE` holds on some step.
//! The search records the behaviour graph (each state's steps, a stuttering
//! one included, with the conditions' values on each), and the check
//! looks for such a cycle among the strongly connected components.
//! Formulas needing a tableau (`~>`, and `[]` or `<>` over anything but
//! a predicate, `[]<>` and `<>[]`) are refused (ROADMAP L2).

use std::collections::{HashMap, VecDeque};

use kripke_eval::{EvalError, Live, Model, Pred};
use kripke_value::{Bump, Value};

use crate::fingerprint::Fingerprint;
use crate::tracelog::Place;

/// The most disjuncts a property's normal form may have.
const MAX_DISJUNCTS: usize = 4096;

/// A boolean combination of predicates, by index; `true` is positive.
#[derive(Debug, Clone)]
enum Cond {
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

/// A formula in negation normal form.
#[derive(Debug, Clone)]
enum Nnf {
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

/// The kinds of condition, by index into [`Liveness::conds`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Init(usize),
    Always(usize),
    AlwaysEventually(usize),
    EventuallyAlways(usize),
}

/// One disjunct of a property's normal form.
#[derive(Debug, Clone, Default)]
struct Disjunct {
    init: Vec<usize>,
    always: Vec<usize>,
    ae: Vec<usize>,
    ea: Vec<usize>,
}

/// A property to check, with its normal form.
#[derive(Debug)]
struct Property {
    name: String,
    disjuncts: Vec<Disjunct>,
}

/// What the search keeps of a state's steps: to each successor (`None`,
/// the state itself, for the stuttering step), the conditions' values.
#[derive(Debug, Default)]
pub(crate) struct Steps {
    steps: Vec<(Option<Fingerprint>, Box<[u64]>)>,
}

/// The liveness properties of a run, their predicates and conditions.
#[derive(Debug)]
pub(crate) struct Liveness<'a> {
    preds: Vec<Pred<'a>>,
    conds: Vec<Cond>,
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
    /// A message naming what kripke does not check yet.
    pub(crate) fn new(
        properties: Vec<(String, Live<'a>)>,
        fairness: Vec<Live<'a>>,
    ) -> Result<Self, String> {
        let mut out = Self {
            preds: Vec::new(),
            conds: Vec::new(),
            properties: Vec::new(),
        };
        let fair: Vec<Nnf> = fairness.iter().map(|f| out.nnf(f, false)).collect();
        for (name, p) in properties {
            let mut parts = fair.clone();
            parts.push(out.nnf(&p, true));
            let dnf = out
                .dnf(&Nnf::And(parts))
                .map_err(|why| format!("PROPERTY {name}: {why}"))?;
            let disjuncts = dnf
                .into_iter()
                .map(|items| {
                    let mut d = Disjunct::default();
                    for item in items {
                        match item {
                            Item::Init(c) => d.init.push(c),
                            Item::Always(c) => d.always.push(c),
                            Item::AlwaysEventually(c) => d.ae.push(c),
                            Item::EventuallyAlways(c) => d.ea.push(c),
                        }
                    }
                    d
                })
                .collect();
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

    fn cond(&mut self, n: &Nnf) -> usize {
        self.conds.push(n.cond());
        self.conds.len() - 1
    }

    /// The disjunctive normal form of `n`, each disjunct its items.
    fn dnf(&mut self, n: &Nnf) -> Result<Vec<Vec<Item>>, String> {
        if n.temporal_free() {
            let c = self.cond(n);
            if self.conds[c].reads_step(&self.preds) {
                return Err("an action predicate outside [] and <>".to_owned());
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
                        return Err(format!("more than {MAX_DISJUNCTS} cases to check"));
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
                    return Err(format!("more than {MAX_DISJUNCTS} cases to check"));
                }
                Ok(out)
            }
            Nnf::Always(x) => match &**x {
                Nnf::Eventually(y) if y.temporal_free() => {
                    Ok(vec![vec![Item::AlwaysEventually(self.cond(y))]])
                }
                y if y.temporal_free() => Ok(vec![vec![Item::Always(self.cond(y))]]),
                _ => Err(Self::tableau()),
            },
            Nnf::Eventually(x) => match &**x {
                Nnf::Always(y) if y.temporal_free() => {
                    Ok(vec![vec![Item::EventuallyAlways(self.cond(y))]])
                }
                _ => Err(Self::tableau()),
            },
            Nnf::Pred(..) => Err(Self::tableau()),
        }
    }

    fn tableau() -> String {
        "~> and other temporal formulas that need a tableau (ROADMAP L2); kripke checks []<>, \
         <>[], <> and [] of state and action predicates, and conjunctions and disjunctions of \
         them"
            .to_owned()
    }

    fn words(&self) -> usize {
        self.conds.len().div_ceil(64).max(1)
    }

    /// Each predicate's value: of `s`, or of the step from `s` to `t`
    /// for an action predicate (`t` itself `s`, stuttering, when absent).
    fn values<'v>(
        &self,
        model: &'a Model,
        s: &[Value<'v>],
        t: &[Value<'v>],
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
                None => model.pred_holds(p, s, Some(t), arena),
            })
            .collect()
    }

    /// The state predicates' values of `s` (the others `None`).
    fn state_values<'v>(
        &self,
        model: &'a Model,
        s: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<Vec<Option<bool>>, EvalError>
    where
        'a: 'v,
    {
        self.preds
            .iter()
            .map(|p| {
                if p.action {
                    Ok(None)
                } else {
                    model.pred_holds(p, s, None, arena).map(Some)
                }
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
    /// stuttering one, with the conditions' values on each.
    ///
    /// # Errors
    ///
    /// The errors of evaluating a predicate.
    pub(crate) fn steps<'v>(
        &self,
        model: &'a Model,
        s: &[Value<'v>],
        successors: &[(Fingerprint, &[Value<'v>])],
        arena: &'v Bump,
    ) -> Result<Steps, EvalError>
    where
        'a: 'v,
    {
        let state = self.state_values(model, s, arena)?;
        let mut steps = Vec::with_capacity(successors.len() + 1);
        for &(fp, t) in successors {
            let values = self.values(model, s, t, &state, arena)?;
            steps.push((Some(fp), self.bits(&values)));
        }
        let values = self.values(model, s, s, &state, arena)?;
        steps.push((None, self.bits(&values)));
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
        let state = self.state_values(model, s, arena)?;
        let values: Vec<bool> = state.iter().map(|v| v.unwrap_or(false)).collect();
        Ok(self.bits(&values))
    }
}

/// The behaviour graph, by place in the trace log.
#[derive(Debug, Default)]
pub(crate) struct Graph {
    steps: Vec<Option<Steps>>,
    initial: Vec<(Place, Box<[u64]>)>,
}

impl Graph {
    pub(crate) fn add_initial(&mut self, place: Place, bits: Box<[u64]>) {
        self.initial.push((place, bits));
    }

    pub(crate) fn add_steps(&mut self, place: Place, steps: Steps) {
        let at = usize::try_from(place).unwrap_or(usize::MAX);
        if self.steps.len() <= at {
            self.steps.resize_with(at + 1, || None);
        }
        self.steps[at] = Some(steps);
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
        let edges: Vec<Vec<(usize, &[u64])>> = (0..places)
            .map(|v| {
                self.steps
                    .get(v)
                    .and_then(Option::as_ref)
                    .map(|s| {
                        s.steps
                            .iter()
                            .filter_map(|(to, bits)| {
                                let w = match to {
                                    None => v,
                                    Some(fp) => usize::try_from(*place_of.get(fp)?).ok()?,
                                };
                                Some((w, &bits[..]))
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect();
        for property in &live.properties {
            for d in &property.disjuncts {
                if let Some((path, back)) = self.lasso(d, &edges) {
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

    /// A lasso satisfying `d`: the path's places and where the cycle goes
    /// back to (`None`: the last state stutters).
    fn lasso(
        &self,
        d: &Disjunct,
        edges: &[Vec<(usize, &[u64])>],
    ) -> Option<(Vec<Place>, Option<usize>)> {
        let reach = self.reach(d, edges);
        let cycle_ok = |bits: &[u64]| {
            d.always.iter().all(|&c| bit(bits, c)) && d.ea.iter().all(|&c| bit(bits, c))
        };
        for nodes in components(edges, &reach, &cycle_ok) {
            // The component's own steps, by node.
            let local: HashMap<usize, usize> =
                nodes.iter().enumerate().map(|(i, &v)| (v, i)).collect();
            let inner: Vec<Vec<(usize, &[u64])>> = nodes
                .iter()
                .map(|&v| {
                    edges[v]
                        .iter()
                        .filter(|(w, bits)| local.contains_key(w) && cycle_ok(bits))
                        .filter_map(|(w, bits)| Some((*local.get(w)?, *bits)))
                        .collect()
                })
                .collect();
            if inner.iter().all(Vec::is_empty)
                || !d.ae.iter().all(|&c| {
                    inner
                        .iter()
                        .any(|out| out.iter().any(|(_, bits)| bit(bits, c)))
                })
            {
                continue;
            }
            // The path to the component's nearest node, then the cycle.
            let start = nodes[0];
            let mut path = vec![start];
            let mut at = start;
            while let Some(p) = reach.pred[at] {
                path.push(p);
                at = p;
            }
            path.reverse();
            let back_index = path.len() - 1;
            let cycle = cycle(&d.ae, &inner)?;
            // Stuttering steps are not states of their own; a cycle of
            // the start state alone is its stuttering.
            let mut shown: Vec<usize> = Vec::new();
            for i in cycle {
                let v = nodes[i];
                if shown.last().copied().unwrap_or(start) != v {
                    shown.push(v);
                }
            }
            if shown.last() == Some(&start) {
                shown.pop();
            }
            let stutters = shown.is_empty();
            path.extend(shown);
            let places = path.into_iter().map(|v| v as Place).collect();
            return Some((places, (!stutters).then_some(back_index)));
        }
        None
    }

    /// The states reachable from the initial states where every `I` of
    /// `d` holds, along steps where every `A` does.
    fn reach(&self, d: &Disjunct, edges: &[Vec<(usize, &[u64])>]) -> Reach {
        let n = edges.len();
        let mut reach = Reach {
            pred: vec![None; n],
            seen: vec![false; n],
            order: vec![usize::MAX; n],
        };
        let mut reached = 0;
        let mut queue = VecDeque::new();
        for (p, bits) in &self.initial {
            let Ok(v) = usize::try_from(*p) else {
                continue;
            };
            if v < n && !reach.seen[v] && d.init.iter().all(|&c| bit(bits, c)) {
                reach.seen[v] = true;
                queue.push_back(v);
            }
        }
        while let Some(v) = queue.pop_front() {
            reach.order[v] = reached;
            reached += 1;
            for &(w, bits) in &edges[v] {
                if !reach.seen[w] && d.always.iter().all(|&c| bit(bits, c)) {
                    reach.seen[w] = true;
                    reach.pred[w] = Some(v);
                    queue.push_back(w);
                }
            }
        }
        reach
    }
}

/// What [`Graph::reach`] finds: each state's predecessor on a shortest
/// path, whether it is reached, and when, breadth first.
struct Reach {
    pred: Vec<Option<usize>>,
    seen: Vec<bool>,
    order: Vec<usize>,
}

/// The strongly connected components of the reached states along steps
/// where `cycle_ok` holds: the component nearest an initial state first,
/// each its nodes, nearest first.
fn components(
    edges: &[Vec<(usize, &[u64])>],
    reach: &Reach,
    cycle_ok: &dyn Fn(&[u64]) -> bool,
) -> Vec<Vec<usize>> {
    let comp = tarjan(edges.len(), |v| {
        edges[v]
            .iter()
            .filter(|(w, bits)| reach.seen[v] && reach.seen[*w] && cycle_ok(bits))
            .map(|(w, _)| *w)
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

/// A cycle from node 0 of a strongly connected component back to it, at
/// least one step, through a step meeting each condition of `ae`; `inner`
/// gives each node's steps inside the component. Its nodes after the
/// first, the last 0.
fn cycle(ae: &[usize], inner: &[Vec<(usize, &[u64])>]) -> Option<Vec<usize>> {
    let mut cycle: Vec<usize> = Vec::new();
    let mut cur = 0;
    let met = |cycle: &[usize], c: usize| {
        let mut from = 0;
        cycle.iter().any(|&to| {
            let hit = inner[from].iter().any(|(w, bits)| *w == to && bit(bits, c));
            from = to;
            hit
        })
    };
    for &c in ae {
        if met(&cycle, c) {
            continue;
        }
        let (a, b) = inner.iter().enumerate().find_map(|(v, out)| {
            out.iter()
                .find(|(_, bits)| bit(bits, c))
                .map(|(w, _)| (v, *w))
        })?;
        if a != cur {
            cycle.extend(way(inner, cur, a)?);
        }
        cycle.push(b);
        cur = b;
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

#[cfg(test)]
#[path = "liveness_tests.rs"]
mod liveness_tests;
