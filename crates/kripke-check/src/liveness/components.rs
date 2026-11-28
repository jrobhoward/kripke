//! The product of the behavior graph and a case's tableau, its strongly
//! connected components (Tarjan's), and within them the cycle a case's
//! conditions want and the way to it: the lasso of a counterexample.

use std::collections::{HashMap, VecDeque};

use crate::tableau::Tableau;

use super::*;

/// A step of the graph: its target, its conditions, and the target's own
/// state conditions.
pub(super) type Edge<'b> = (usize, &'b [u64], &'b [u64]);

/// The behavior graph's steps by place, for the check at the end, in
/// arrays rather than a vector a state: a step is its target's place and
/// two indices into the graph's table of conditions (16 bytes, where an
/// [`Edge`] in a vector of its own state's took 40 and the vector 24),
/// read back as [`Edge`]s.
pub(super) struct Edges<'b> {
    /// Where each state's steps start in `to`, one more than the states.
    starts: Vec<usize>,
    to: Vec<usize>,
    bits: Vec<u32>,
    /// The target's own state conditions, or [`NONE`] for those of its
    /// first step (`own`).
    target: Vec<u32>,
    /// Each state's own state conditions: its first step's, [`NONE`] for
    /// a state without steps.
    own: Vec<u32>,
    table: &'b [Box<[u64]>],
}

impl<'b> Edges<'b> {
    /// No steps yet, over the graph's table of conditions.
    pub(super) fn new(table: &'b [Box<[u64]>]) -> Self {
        Self {
            starts: vec![0],
            to: Vec::new(),
            bits: Vec::new(),
            target: Vec::new(),
            own: Vec::new(),
            table,
        }
    }

    /// The next state's steps, each its target, its conditions' index and
    /// its target's own (or [`NONE`]); `own` its own conditions' index.
    pub(super) fn push(&mut self, own: u32, steps: impl Iterator<Item = (usize, u32, u32)>) {
        for (w, bits, target) in steps {
            self.to.push(w);
            self.bits.push(bits);
            self.target.push(target);
        }
        self.starts.push(self.to.len());
        self.own.push(own);
    }

    /// How many states.
    pub(super) fn len(&self) -> usize {
        self.own.len()
    }

    /// Row `i` of the graph's table of conditions; empty for [`NONE`].
    pub(super) fn row(&self, i: u32) -> &'b [u64] {
        self.table.get(i as usize).map_or(&[][..], |b| &b[..])
    }

    /// State `s`'s steps as their targets, their conditions' indices in the
    /// table and their targets' own conditions; `None` past the last state.
    fn get_ids(&self, s: usize) -> Option<impl Iterator<Item = (usize, u32, &'b [u64])> + '_> {
        let (start, end) = (*self.starts.get(s)?, *self.starts.get(s + 1)?);
        Some((start..end).map(move |i| {
            let w = self.to[i];
            let target = match self.target[i] {
                NONE => self.own.get(w).map_or(&[][..], |&o| self.row(o)),
                t => self.row(t),
            };
            (w, self.bits[i], target)
        }))
    }

    /// State `s`'s steps; `None` past the last state.
    pub(super) fn get(&self, s: usize) -> Option<impl Iterator<Item = Edge<'b>> + '_> {
        let (start, end) = (*self.starts.get(s)?, *self.starts.get(s + 1)?);
        Some((start..end).map(move |i| {
            let w = self.to[i];
            let target = match self.target[i] {
                NONE => self.own.get(w).map_or(&[][..], |&o| self.row(o)),
                t => self.row(t),
            };
            (w, self.row(self.bits[i]), target)
        }))
    }
}

/// The product of the behavior graph and a tableau: node `s * k + t` is
/// state `s` at tableau node `t`, and it steps along each step of `s`
/// (when `t`'s predicates hold of `s`) to each successor of `t` whose
/// predicates hold of the step's target, the very successor under
/// `SYMMETRY` or `VIEW` (TLC's `tnode.isConsistent(s1)`). Without them
/// the two tests are one; with them, both, as TLC finds the violations
/// of a symmetric model it finds.
pub(super) struct Product<'g, 'b> {
    pub(super) edges: &'g Edges<'b>,
    pub(super) tableau: &'g Tableau,
    pub(super) k: usize,
}

impl<'b> Product<'_, 'b> {
    pub(super) fn len(&self) -> usize {
        self.edges.len().saturating_mul(self.k)
    }

    pub(super) fn state(&self, v: usize) -> usize {
        v / self.k
    }

    /// The steps of node `v` whose conditions meet `ok`.
    pub(super) fn succ(&self, v: usize, ok: &dyn Fn(&[u64]) -> bool) -> Vec<(usize, &'b [u64])> {
        let (s, t) = (v / self.k, v % self.k);
        let (Some(out), Some(node)) = (self.edges.get(s), self.tableau.nodes.get(t)) else {
            return Vec::new();
        };
        let nodes = &self.tableau.nodes;
        out.filter(|(_, bits, _)| bit(bits, node.init_cond) && ok(bits))
            .flat_map(|(w, bits, target)| {
                node.next
                    .iter()
                    .filter(move |&&m| nodes.get(m).is_some_and(|n| bit(target, n.init_cond)))
                    .map(move |&m| (w * self.k + m, bits))
            })
            .collect()
    }
}

impl Product<'_, '_> {
    /// [`Product::succ`] with each step's conditions as their index in the
    /// graph's table rather than the row ([`Edges::row`] reads it).
    pub(super) fn succ_ids(&self, v: usize, ok: &dyn Fn(&[u64]) -> bool) -> Vec<(usize, u32)> {
        let (s, t) = (v / self.k, v % self.k);
        let (Some(out), Some(node)) = (self.edges.get_ids(s), self.tableau.nodes.get(t)) else {
            return Vec::new();
        };
        let nodes = &self.tableau.nodes;
        out.filter(|&(_, bits, _)| {
            let row = self.edges.row(bits);
            bit(row, node.init_cond) && ok(row)
        })
        .flat_map(|(w, bits, target)| {
            node.next
                .iter()
                .filter(move |&&m| nodes.get(m).is_some_and(|n| bit(target, n.init_cond)))
                .map(move |&m| (w * self.k + m, bits))
        })
        .collect()
    }
}

/// A strongly connected component's own steps, by each node's index in it,
/// in arrays (a step a target and a table index, 12 bytes, where a vector
/// a node of 24-byte steps took a vector's header, its allocation and its
/// slack besides): what [`cycle`] and [`way`] walk.
pub(super) struct Inner<'g, 'b> {
    starts: Vec<usize>,
    to: Vec<usize>,
    bits: Vec<u32>,
    edges: &'g Edges<'b>,
}

impl<'g, 'b> Inner<'g, 'b> {
    /// The steps of `nodes` that stay among them and meet `ok`.
    pub(super) fn new(
        product: &Product<'g, 'b>,
        nodes: &[usize],
        ok: &dyn Fn(&[u64]) -> bool,
    ) -> Self {
        // Each node's index, by a binary search of the nodes sorted.
        let mut sorted: Vec<(usize, usize)> =
            nodes.iter().enumerate().map(|(i, &v)| (v, i)).collect();
        sorted.sort_unstable();
        let local = |w: usize| {
            sorted
                .binary_search_by_key(&w, |&(v, _)| v)
                .ok()
                .map(|k| sorted[k].1)
        };
        let mut inner = Self {
            starts: Vec::with_capacity(nodes.len() + 1),
            to: Vec::new(),
            bits: Vec::new(),
            edges: product.edges,
        };
        inner.starts.push(0);
        for &v in nodes {
            for (w, bits) in product.succ_ids(v, ok) {
                if let Some(i) = local(w) {
                    inner.to.push(i);
                    inner.bits.push(bits);
                }
            }
            inner.starts.push(inner.to.len());
        }
        inner
    }

    /// How many nodes.
    pub(super) fn len(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    /// Whether no step stays inside.
    pub(super) fn no_steps(&self) -> bool {
        self.to.is_empty()
    }

    /// Node `v`'s steps: each target's index and the step's conditions.
    pub(super) fn out(&self, v: usize) -> impl Iterator<Item = (usize, &'b [u64])> + '_ {
        let (start, end) = (
            self.starts.get(v).copied().unwrap_or(0),
            self.starts.get(v + 1).copied().unwrap_or(0),
        );
        (start..end).map(move |i| (self.to[i], self.edges.row(self.bits[i])))
    }
}

/// The strongly connected components of `comp`'s nodes along steps where
/// `cycle_ok` holds, each its nodes nearest an initial node first, the
/// component nearest first.
pub(super) fn within(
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
    for (i, &c) in found.iter().enumerate() {
        if c != NO_NODE {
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
pub(super) struct Reach {
    /// Each node's predecessor on a shortest behavior to it, [`NO_NODE`]
    /// for none (8 bytes a product node, where an `Option` took 16).
    pub(super) pred: Vec<usize>,
    pub(super) seen: Vec<bool>,
    pub(super) order: Vec<usize>,
}

/// The strongly connected components of the reached nodes along steps
/// where `cycle_ok` holds: the component nearest an initial node first,
/// each its nodes, nearest first.
pub(super) fn components(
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
    for (v, &c) in comp.iter().enumerate() {
        if c != NO_NODE && reach.seen[v] {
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
pub(super) enum Want<'w> {
    Step(StepTest<'w>),
    Node(Box<dyn Fn(usize) -> bool + 'w>),
}

/// A test of a step's conditions.
pub(super) type StepTest<'w> = Box<dyn Fn(&[u64]) -> bool + 'w>;

/// A cycle from node 0 of a strongly connected component back to it, at
/// least one step, through each of `wants`; `inner` gives each node's
/// steps inside the component. Its nodes after the first, the last 0.
pub(super) fn cycle(wants: &[Want<'_>], inner: &Inner<'_, '_>) -> Option<Vec<usize>> {
    let mut cycle: Vec<usize> = Vec::new();
    let mut cur = 0;
    let met = |cycle: &[usize], want: &Want<'_>| match want {
        Want::Node(ok) => ok(0) || cycle.iter().any(|&v| ok(v)),
        Want::Step(ok) => {
            let mut from = 0;
            cycle.iter().any(|&to| {
                let hit = inner.out(from).any(|(w, bits)| w == to && ok(bits));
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
                let (a, b) = (0..inner.len())
                    .find_map(|v| inner.out(v).find(|(_, bits)| ok(bits)).map(|(w, _)| (v, w)))?;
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
pub(super) fn way(inner: &Inner<'_, '_>, from: usize, to: usize) -> Option<Vec<usize>> {
    let mut prev: Vec<usize> = vec![NO_NODE; inner.len()];
    let mut queue = VecDeque::from([from]);
    while let Some(v) = queue.pop_front() {
        for (w, _) in inner.out(v) {
            if w == to {
                let mut out = vec![w];
                let mut cur = v;
                while cur != from {
                    out.push(cur);
                    cur = *prev.get(cur).filter(|&&p| p != NO_NODE)?;
                }
                out.reverse();
                return Some(out);
            }
            if w != from && prev[w] == NO_NODE {
                prev[w] = v;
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
/// No node or component: what an index of either is before it has one.
pub(super) const NO_NODE: usize = usize::MAX;

/// Each node's strongly connected component, numbered in the order they
/// are completed; [`NO_NODE`] for none (not reached).
pub(super) fn tarjan(n: usize, succ: impl Fn(usize) -> Vec<usize>) -> Vec<usize> {
    let mut index = vec![usize::MAX; n];
    let mut low = vec![0usize; n];
    let mut on_stack = vec![false; n];
    let mut stack = Vec::new();
    let mut comp = vec![NO_NODE; n];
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
                        comp[w] = next_comp;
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
