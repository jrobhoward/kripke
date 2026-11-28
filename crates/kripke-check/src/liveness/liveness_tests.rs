#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::components::{tarjan, tarjan_loops};

#[test]
fn tarjan____cycle_and_tail____are_apart() {
    // 0 -> 1 -> 2 -> 1, 2 -> 3.
    let succ = |v: usize, out: &mut Vec<usize>| match v {
        0 => out.push(1),
        1 => out.push(2),
        2 => out.extend([1, 3]),
        _ => {}
    };

    let got = tarjan(4, succ);

    assert_eq!(got[1], got[2]);
    assert_ne!(got[0], got[1]);
    assert_ne!(got[3], got[1]);
    assert_ne!(got[0], got[3]);
}

#[test]
fn tarjan____two_cycles_through_one_node____one_component() {
    // 0 -> 1 -> 0, 0 -> 2 -> 0, 2 -> 3, 3 alone; a frame's successors
    // after a deeper frame's are taken off.
    let succ = |v: usize, out: &mut Vec<usize>| match v {
        0 => out.extend([1, 2]),
        1 => out.push(0),
        2 => out.extend([3, 0]),
        _ => {}
    };

    let got = tarjan(4, succ);

    assert_eq!(got[0], got[1]);
    assert_eq!(got[0], got[2]);
    assert_ne!(got[3], got[0]);
}

#[test]
fn tarjan_loops____step_to_itself____marked() {
    // 0 -> 0, 0 -> 1, 1 -> 2, 2 -> 2; nodes 65 and 70 of a wider graph.
    let succ = |v: usize, out: &mut Vec<usize>| match v {
        0 => out.extend([0, 1]),
        1 => out.push(2),
        2 | 65 => out.push(v),
        _ => {}
    };

    let (_, loops) = tarjan_loops(80, succ);

    let marked = |v: usize| loops[v / 64] & (1 << (v % 64)) != 0;
    assert!(marked(0) && marked(2) && marked(65));
    assert!(!marked(1) && !marked(70));
}

#[test]
fn tarjan____long_chain____does_not_recurse() {
    let n = 200_000;

    let got = tarjan(n, |v, out: &mut Vec<usize>| {
        if v + 1 < n {
            out.push(v + 1);
        }
    });

    assert!(got.iter().all(|&c| c != super::NO_NODE));
    assert_ne!(got[0], got[n - 1]);
}

#[test]
fn recorded____a_step____takes_20_bytes_and_keeps_its_target_and_conditions() {
    let fp: crate::fingerprint::Fingerprint = (7 << 96) | (5 << 64) | (3 << 32) | 9;

    let step = super::Recorded::new(Some(fp), 3);
    let stutter = super::Recorded::new(None, 5);
    let top = super::Recorded::new(Some(u128::MAX), 0);

    assert_eq!(std::mem::size_of::<super::Recorded>(), 20);
    assert_eq!((step.to(), step.bits()), (Some(fp), 3));
    assert_eq!((stutter.to(), stutter.bits()), (None, 5));
    assert_eq!(top.to(), Some(u128::MAX));
}

#[test]
fn graph____targets____kept_only_for_states_with_one() {
    let mut g = super::Graph::default();
    let step = super::Recorded::new(Some(1), 0);

    g.put_steps(0, vec![step].into_boxed_slice(), &[super::NONE]);
    g.put_steps(3, vec![step, step].into_boxed_slice(), &[super::NONE, 7]);

    assert!(g.targets.first().is_none_or(Option::is_none));
    assert_eq!(super::graph::target_of(&g.targets, 3, 1), 7);
    assert_eq!(super::graph::target_of(&g.targets, 3, 0), super::NONE);
    assert_eq!(super::graph::target_of(&g.targets, 0, 0), super::NONE);
}

/// A tableau of one node stepping to itself whose condition, bit 0, every
/// row of [`rows`] holds: the product is the graph itself.
fn trivial() -> crate::tableau::Tableau {
    crate::tableau::Tableau {
        nodes: vec![crate::tableau::Node {
            next: vec![0],
            init_cond: 0,
            accepting: false,
        }],
        initial: vec![0],
        promises: Vec::new(),
        trivial: true,
    }
}

/// Row 0 holds bit 0; row 1 holds bits 0 and 1.
fn rows() -> Vec<Box<[u64]>> {
    vec![Box::new([1]), Box::new([3])]
}

#[test]
fn edges____target_without_conditions_of_its_own____takes_its_states() {
    let table = rows();
    let mut edges = super::components::Edges::new(&table);
    // State 0 (own conditions: row 1) steps to 1; state 1 (row 0) to 0,
    // with conditions of its own for the target (row 1).
    edges.push(1, [(1, 1, super::NONE)].into_iter());
    edges.push(0, [(0, 0, 1)].into_iter());

    let from0: Vec<_> = edges.get(0).unwrap().collect();
    let from1: Vec<_> = edges.get(1).unwrap().collect();

    assert_eq!(edges.len(), 2);
    assert_eq!(from0, vec![(1, &[3u64][..], &[1u64][..])]);
    assert_eq!(from1, vec![(0, &[1u64][..], &[3u64][..])]);
    assert!(edges.get(2).is_none());
}

#[test]
fn inner____component_of_a_graph____keeps_its_own_steps_by_local_index() {
    let table = rows();
    let mut edges = super::components::Edges::new(&table);
    // 0 -> 1 -> 2 -> 1, 2 -> 3: the component {1, 2}.
    edges.push(0, [(1, 0, super::NONE)].into_iter());
    edges.push(0, [(2, 0, super::NONE)].into_iter());
    edges.push(0, [(1, 1, super::NONE), (3, 0, super::NONE)].into_iter());
    edges.push(0, std::iter::empty());
    let tableau = trivial();
    let product = super::components::Product {
        edges: &edges,
        tableau: &tableau,
        k: 1,
    };

    let inner = super::components::Inner::new(&product, &[2, 1], &|_| true);

    assert_eq!(inner.len(), 2);
    assert!(!inner.no_steps());
    // Node 2 is index 0: its step to 1 (index 1) stays, its step to 3 not.
    assert_eq!(inner.out(0).collect::<Vec<_>>(), vec![(1, &[3u64][..])]);
    assert_eq!(inner.out(1).collect::<Vec<_>>(), vec![(0, &[1u64][..])]);
    assert_eq!(super::components::way(&inner, 0, 1), Some(vec![1]));
    assert_eq!(super::components::way(&inner, 1, 1), Some(vec![0, 1]));
}
