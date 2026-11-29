//! The behavior graph the search records in TLC's order (each distinct
//! state's steps and their conditions' values), and TLC's early check of
//! a case a finite behavior settles during the search.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::fingerprint::Fingerprint;
use crate::tableau::Tableau;
use crate::tracelog::Place;

use super::*;

/// The behavior graph, by place in the trace log.
#[derive(Debug, Default)]
pub(crate) struct Graph {
    pub(super) steps: Vec<Option<Box<[Recorded]>>>,
    /// Under `SYMMETRY` or `VIEW`, each step's target's own state
    /// conditions by index in `table`, by place and step, for the states
    /// with one (`NONE` for none); empty otherwise ([`target_of`]).
    pub(super) targets: Vec<Option<Box<[u32]>>>,
    /// The distinct conditions' values the steps have, each kept once:
    /// most steps share a few.
    pub(super) table: Vec<Box<[u64]>>,
    pub(super) ids: HashMap<Box<[u64]>, u32>,
    /// Each initial state's fingerprint and conditions.
    pub(super) initial: Vec<(Fingerprint, Box<[u64]>)>,
    /// Each recorded state's place, by fingerprint, as far as the trace
    /// log has been read (`read`), for the early check.
    pub(super) place_of: HashMap<Fingerprint, Place>,
    pub(super) read: Place,
    /// TLC's early check, for each case with a tableau of its own.
    pub(super) early: Vec<Early>,
    /// The behavior the early check found, as places.
    pub(crate) prefix: Option<Vec<Place>>,
}

/// [`Graph::steps`] and [`Graph::targets`], read together.
type StepsAndTargets<'g> = (&'g [Option<Box<[Recorded]>>], &'g [Option<Box<[u32]>>]);

/// Step `i` of state `v`'s target's own state conditions in `targets`
/// ([`Graph::targets`]), `NONE` for none.
pub(super) fn target_of(targets: &[Option<Box<[u32]>>], v: usize, i: usize) -> u32 {
    targets
        .get(v)
        .and_then(Option::as_deref)
        .and_then(|t| t.get(i))
        .copied()
        .unwrap_or(NONE)
}

/// The product of the graph so far with one case's tableau, kept as the
/// search goes, as TLC keeps it: a node reached that settles the case (its
/// tableau steps to an accepting node) is a violation whatever follows, and
/// TLC reports it at once, as a finite behavior (exit 12). TLC assumes any
/// behavior so far can go on fairly, and so does this check: it ignores the
/// case's fairness. A case with an always condition (in TLC's tableau, a
/// `[]` that never settles) has none.
#[derive(Debug)]
pub(super) struct Early {
    pub(super) property: usize,
    pub(super) disjunct: usize,
    /// Each product node (state, tableau node) reached, and the one it was
    /// reached from.
    pub(super) pred: HashMap<(usize, usize), Option<(usize, usize)>>,
    /// Each state's tableau nodes reached, in the order reached.
    pub(super) at: HashMap<usize, Vec<usize>>,
    /// Nodes of states not yet expanded whose predicates are still to be
    /// tested of their state, which is known once it is.
    pub(super) unchecked: HashSet<(usize, usize)>,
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
                // And only a case with nothing else to meet: a finite
                // behavior that settles the tableau is a counterexample
                // only if every continuation is one. Under the
                // specification's fairness, or with an always-eventually
                // or eventually-always condition of the property's own
                // (`<>P => <>[]Q`), the check at the end decides, by a
                // lasso. TLC's builds after 2026.02.28 ask the same of a
                // group's cases (`OrderOfSolution.hasEmptyPEM`, its issue
                // 790); 2026.02.28 reported the finite behavior whatever
                // was left to meet, a violation of properties that hold.
                let unconditional = d.ae.is_empty() && d.ea.is_empty() && d.strong.is_empty();
                if !d.tableau.trivial && d.always.is_empty() && unconditional && settles && !shared
                {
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

    /// State `at`'s steps, and their targets' own state conditions (all
    /// `NONE` but under `SYMMETRY` or `VIEW`, and then kept apart).
    pub(super) fn put_steps(&mut self, at: usize, steps: Box<[Recorded]>, targets: &[u32]) {
        if self.steps.len() <= at {
            self.steps.resize_with(at + 1, || None);
        }
        self.steps[at] = Some(steps);
        if targets.iter().any(|&t| t != NONE) {
            if self.targets.len() <= at {
                self.targets.resize_with(at + 1, || None);
            }
            self.targets[at] = Some(targets.into());
        }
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
        let mut targets: Vec<u32> = Vec::new();
        let recorded: Box<[Recorded]> = steps
            .steps
            .into_iter()
            .map(|(to, bits, target)| {
                let bits = self.intern(bits);
                targets.push(target.map_or(NONE, |t| self.intern(t)));
                Recorded::new(to, bits)
            })
            .collect();
        self.put_steps(at, recorded, &targets);
        if self.early.is_empty() {
            return None;
        }
        self.read_log(log_len, fp_of);
        let Self {
            steps,
            targets,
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
            if let Some(chain) = e.expand(at, &d.tableau, (steps, targets), table, place_of) {
                *prefix = Some(chain);
                return Some(live.properties.get(e.property)?.name.clone());
            }
        }
        None
    }

    /// The first violation of a property, in their order: a lasso; `fps`
    /// gives each place's fingerprint. The search's steps are read here
    /// once, at its end, each state's freed as they go into the check's
    /// arrays, so that the two are never held whole at once.
    pub(crate) fn check(
        &mut self,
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
        // Each state's steps, their targets as places, in arrays; a state's
        // own state conditions are those of its first step, all of which
        // share them. A place past 2^32 would not fit, nor would a graph of
        // so many states in memory.
        let mut recorded = std::mem::take(&mut self.steps);
        let targets = std::mem::take(&mut self.targets);
        let total = recorded.iter().flatten().map(|s| s.len()).sum();
        let mut edges = Edges::with_capacity(&self.table, places, total);
        for v in 0..places {
            let steps = recorded.get_mut(v).and_then(Option::take);
            let own = steps
                .as_deref()
                .and_then(<[Recorded]>::first)
                .map_or(NONE, Recorded::bits);
            let out = steps
                .iter()
                .flat_map(|s| s.iter())
                .enumerate()
                .filter_map(|(i, r)| {
                    let w = match r.to() {
                        None => v,
                        Some(fp) => usize::try_from(*place_of.get(&fp)?).ok()?,
                    };
                    Some((u32::try_from(w).ok()?, r.bits(), target_of(&targets, v, i)))
                });
            edges.push(own, out);
        }
        drop(recorded);
        drop(targets);
        let initial: Vec<(usize, &[u64])> = self
            .initial
            .iter()
            .filter_map(|(fp, bits)| Some((usize::try_from(*place_of.get(fp)?).ok()?, &bits[..])))
            .collect();
        drop(place_of);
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
        edges: &Edges<'_>,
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
            let mut sorted = nodes.clone();
            sorted.sort_unstable();
            // Of the steps inside, in one pass rather than kept: whether
            // there is one, and for each pair whether one takes its action
            // and whether all keep it disabled.
            let mut inside = false;
            let mut acts = vec![false; d.strong.len()];
            let mut offs = vec![true; d.strong.len()];
            for &v in &nodes {
                for (w, bits) in product.succ(v, &ok) {
                    if sorted.binary_search(&w).is_err() {
                        continue;
                    }
                    inside = true;
                    for (i, &(off, act)) in d.strong.iter().enumerate() {
                        acts[i] |= bit(bits, act);
                        offs[i] &= bit(bits, off);
                    }
                }
            }
            drop(sorted);
            if !inside {
                continue;
            }
            // Pairs neither taken nor kept disabled here.
            let broken: Vec<usize> = d
                .strong
                .iter()
                .enumerate()
                .filter(|&(i, _)| !acts[i] && !offs[i])
                .map(|(_, &(off, _))| off)
                .collect();
            if broken.is_empty() {
                // The pairs taken here, the cycle through a step of each.
                let taken: Vec<usize> = d
                    .strong
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| acts[i] && !offs[i])
                    .map(|(_, &(_, act))| act)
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
        let inner = Inner::new(product, nodes, cycle_ok);
        if inner.no_steps() {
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
            Want::Step(ok) => (0..inner.len()).any(|v| inner.out(v).any(|(_, bits)| ok(bits))),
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
        while reach.pred[at] != NO_NODE {
            let p = reach.pred[at];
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
            pred: vec![NO_NODE; n],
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
                    reach.pred[w] = v;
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
        (steps, targets): StepsAndTargets<'_>,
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
                .and_then(|r| row(r.bits()))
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
            let last = out.len().saturating_sub(1);
            let order = out
                .iter()
                .enumerate()
                .rev()
                .take(1)
                .chain(out.iter().enumerate().take(last));
            for (i, r) in order {
                let (to, bits) = (r.to(), row(r.bits()).unwrap_or_default());
                let target = match target_of(targets, v, i) {
                    NONE => None,
                    t => row(t),
                };
                if !holds(bits, t) {
                    continue;
                }
                let w = match to {
                    None => v,
                    Some(fp) => match place_of.get(&fp).and_then(|p| usize::try_from(*p).ok()) {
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
