//! The tableau of a temporal formula (ROADMAP L2; DESIGN.md, "Liveness").
//!
//! The parts of a case that are not `[]<>c`, `<>[]c`, `[]c` or a condition
//! of the first state (`~(P ~> Q)`, `<>(P /\ []~Q)`, among them) are
//! checked with a tableau, as TLC checks them (`tlc2.tool.liveness`, after
//! Manna and Pnueli). Its nodes are particles: sets of formulas closed
//! under expansion, `F /\ G` holding both, `F \/ G` one of them, `[]F`
//! holding `F` and promising `[]F` of the next state, `<>F` holding `F` or
//! promising `<>F` of the next. A node's predicates are what a state must
//! satisfy at it (an action predicate, the step leaving the state); its
//! successors are the particles of what it promises. A behavior satisfies
//! the formula when it runs along nodes from an initial one, every
//! `<>F` met: a cycle of the product with the behaviour graph keeps every
//! promise when for each `<>F` some node on it lacks `<>F` or holds `F`.

use std::collections::{BTreeSet, HashMap, VecDeque};

use crate::liveness::{Cond, Nnf};

/// The most nodes a tableau may have.
pub(crate) const MAX_NODES: usize = 4096;

/// A node of a tableau.
#[derive(Debug, Clone)]
pub(crate) struct Node {
    /// The nodes it may step to.
    pub(crate) next: Vec<usize>,
    /// Its predicates, as a condition (by index) on a state and the step
    /// leaving it.
    pub(crate) cond: usize,
    /// Its state predicates alone, as a condition on a state.
    pub(crate) init_cond: usize,
    /// It holds nothing and steps only to itself: a behavior reaching it
    /// satisfies the formula whatever follows (TLC's `isAccepting`).
    pub(crate) accepting: bool,
}

/// The tableau of a formula; of `TRUE`, one node stepping to itself.
#[derive(Debug, Clone)]
pub(crate) struct Tableau {
    pub(crate) nodes: Vec<Node>,
    /// The nodes a behavior may start at.
    pub(crate) initial: Vec<usize>,
    /// For each promise `<>F`, whether each node keeps it: lacks `<>F` or
    /// holds `F`.
    pub(crate) promises: Vec<Vec<bool>>,
    /// The tableau of `TRUE`, for a case with nothing left to it.
    pub(crate) trivial: bool,
}

/// A particle: the formulas it holds, and those it promises of the next
/// state.
type Particle = (BTreeSet<Nnf>, BTreeSet<Nnf>);

impl Tableau {
    /// The tableau of `TRUE`, its one node's conditions `truth`.
    pub(crate) fn trivial(truth: usize) -> Self {
        Self {
            nodes: vec![Node {
                next: vec![0],
                cond: truth,
                init_cond: truth,
                accepting: true,
            }],
            initial: vec![0],
            promises: Vec::new(),
            trivial: true,
        }
    }

    /// The tableau of the conjunction of `formulas`; `action` tells an
    /// action predicate by index, and `intern` gives a condition its index.
    ///
    /// # Errors
    ///
    /// A message when it would have more than [`MAX_NODES`] nodes.
    pub(crate) fn new(
        formulas: &[Nnf],
        action: &dyn Fn(usize) -> bool,
        intern: &mut dyn FnMut(Cond) -> usize,
    ) -> Result<Self, String> {
        // A node is what it holds and what it promises: two ways may hold
        // the same and promise differently.
        let mut ids: HashMap<Particle, usize> = HashMap::new();
        let mut held: Vec<BTreeSet<Nnf>> = Vec::new();
        let mut promised: Vec<BTreeSet<Nnf>> = Vec::new();
        let mut queue = VecDeque::new();
        let mut id_of = |p: Particle,
                         held: &mut Vec<BTreeSet<Nnf>>,
                         promised: &mut Vec<BTreeSet<Nnf>>,
                         queue: &mut VecDeque<usize>|
         -> Result<usize, String> {
            if let Some(&id) = ids.get(&p) {
                return Ok(id);
            }
            if held.len() >= MAX_NODES {
                return Err(format!("a tableau of more than {MAX_NODES} nodes"));
            }
            let id = held.len();
            ids.insert(p.clone(), id);
            held.push(p.0);
            promised.push(p.1);
            queue.push_back(id);
            Ok(id)
        };
        let mut initial = Vec::new();
        for p in particles(formulas.to_vec()) {
            let id = id_of(p, &mut held, &mut promised, &mut queue)?;
            if !initial.contains(&id) {
                initial.push(id);
            }
        }
        let mut next: Vec<Vec<usize>> = Vec::new();
        while let Some(id) = queue.pop_front() {
            let todo: Vec<Nnf> = promised[id].iter().cloned().collect();
            let mut succ = Vec::new();
            for p in particles(todo) {
                let s = id_of(p, &mut held, &mut promised, &mut queue)?;
                if !succ.contains(&s) {
                    succ.push(s);
                }
            }
            if next.len() <= id {
                next.resize_with(id + 1, Vec::new);
            }
            next[id] = succ;
        }
        next.resize_with(held.len(), Vec::new);
        let nodes = held
            .iter()
            .zip(next)
            .enumerate()
            .map(|(id, (h, next))| {
                let lits: Vec<(usize, bool)> = h
                    .iter()
                    .filter_map(|f| match f {
                        Nnf::Pred(i, p) => Some((*i, *p)),
                        _ => None,
                    })
                    .collect();
                let all = lits.iter().map(|&(i, p)| Cond::Pred(i, p)).collect();
                let state = lits
                    .iter()
                    .filter(|(i, _)| !action(*i))
                    .map(|&(i, p)| Cond::Pred(i, p))
                    .collect();
                Node {
                    accepting: h.is_empty() && next == [id],
                    next,
                    cond: intern(Cond::And(all)),
                    init_cond: intern(Cond::And(state)),
                }
            })
            .collect();
        let promise_set: BTreeSet<&Nnf> = held
            .iter()
            .flat_map(|h| h.iter().filter(|f| matches!(f, Nnf::Eventually(_))))
            .collect();
        let promises = promise_set
            .into_iter()
            .map(|p| {
                let Nnf::Eventually(body) = p else {
                    return vec![true; held.len()];
                };
                held.iter()
                    .map(|h| !h.contains(p) || h.contains(&**body))
                    .collect()
            })
            .collect();
        Ok(Self {
            nodes,
            initial,
            promises,
            trivial: false,
        })
    }
}

/// The particles of the conjunction of `todo`, in an order that depends on
/// the formulas alone; none when every way is contradictory.
fn particles(todo: Vec<Nnf>) -> Vec<Particle> {
    let mut out: Vec<Particle> = Vec::new();
    let mut work: Vec<(Vec<Nnf>, Particle)> = vec![(todo, (BTreeSet::new(), BTreeSet::new()))];
    'ways: while let Some((mut todo, (mut held, mut next))) = work.pop() {
        while let Some(f) = todo.pop() {
            if held.contains(&f) {
                continue;
            }
            match &f {
                Nnf::Pred(i, p) => {
                    if held.contains(&Nnf::Pred(*i, !*p)) {
                        continue 'ways;
                    }
                }
                Nnf::And(xs) => todo.extend(xs.iter().cloned()),
                Nnf::Or(xs) => {
                    // `FALSE`, a disjunction of none, has no way.
                    let Some((first, rest)) = xs.split_first() else {
                        continue 'ways;
                    };
                    for x in rest.iter().rev() {
                        let mut t = todo.clone();
                        t.push(x.clone());
                        let mut h = held.clone();
                        h.insert(f.clone());
                        work.push((t, (h, next.clone())));
                    }
                    todo.push(first.clone());
                }
                Nnf::Always(x) => {
                    todo.push((**x).clone());
                    next.insert(f.clone());
                }
                Nnf::Eventually(x) => {
                    let mut h = held.clone();
                    h.insert(f.clone());
                    let mut n = next.clone();
                    n.insert(f.clone());
                    work.push((todo.clone(), (h, n)));
                    todo.push((**x).clone());
                }
            }
            held.insert(f);
        }
        let p = (held, next);
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

#[cfg(test)]
#[path = "tableau_tests.rs"]
mod tableau_tests;
