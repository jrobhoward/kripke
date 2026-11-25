#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::collections::HashMap;

use super::Tableau;
use crate::liveness::{Cond, Nnf};

fn build(f: &Nnf) -> (Tableau, Vec<Cond>) {
    let mut conds: Vec<Cond> = Vec::new();
    let mut ids: HashMap<Cond, usize> = HashMap::new();
    let t = Tableau::new(std::slice::from_ref(f), &|_| false, &mut |c| {
        *ids.entry(c.clone()).or_insert_with(|| {
            conds.push(c);
            conds.len() - 1
        })
    })
    .unwrap();
    (t, conds)
}

fn p(i: usize, positive: bool) -> Nnf {
    Nnf::Pred(i, positive)
}

#[test]
fn new____always____is_one_node_stepping_to_itself() {
    let (t, conds) = build(&Nnf::Always(Box::new(p(0, true))));

    assert_eq!(t.nodes.len(), 1);
    assert_eq!(t.nodes[0].next, vec![0]);
    assert_eq!(
        conds[t.nodes[0].init_cond],
        Cond::And(vec![Cond::Pred(0, true)])
    );
    assert!(t.promises.is_empty());
}

#[test]
fn new____not_leads_to____has_a_promise_kept_only_after_it_is_met() {
    // ~(P ~> Q) is <>(P /\ []~Q).
    let f = Nnf::Eventually(Box::new(Nnf::And(vec![
        p(0, true),
        Nnf::Always(Box::new(p(1, false))),
    ])));

    let (t, _) = build(&f);

    assert_eq!(t.promises.len(), 1);
    // The node still waiting (holding <>F, not F) does not keep it.
    let waiting: Vec<usize> = (0..t.nodes.len()).filter(|&n| !t.promises[0][n]).collect();
    assert_eq!(waiting.len(), 1);
    assert!(t.nodes[waiting[0]].next.contains(&waiting[0]));
}

#[test]
fn new____contradiction____has_no_initial_node() {
    let (t, _) = build(&Nnf::And(vec![p(0, true), p(0, false)]));

    assert!(t.initial.is_empty());
}
