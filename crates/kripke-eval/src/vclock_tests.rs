#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{Fp64, Key, Line, OrderError, causal_order, hash_map_order};

#[test]
fn hash_map_order____small_hashes____in_bucket_order() {
    // Buckets 3, 1, 2 of a table of 16.
    assert_eq!(hash_map_order(&[3, 1, 2]), Some(vec![1, 2, 0]));
}

#[test]
fn hash_map_order____one_bucket____last_added_first() {
    assert_eq!(hash_map_order(&[16, 0, 32]), Some(vec![2, 1, 0]));
}

#[test]
fn hash_map_order____thirteenth_key____fits_in_sixteen() {
    // 13 keys: the table grows only before a 14th, so 16 shares bucket 0
    // with nothing and comes first.
    let hashes: Vec<i32> = (4..17).collect();
    let order = hash_map_order(&hashes).unwrap();
    assert_eq!(order.first(), Some(&12));
}

#[test]
fn hash_map_order____fourteenth_key____grows_the_table_first() {
    // 14 keys: buckets of 32, so 16 and 17 come after 15.
    let hashes: Vec<i32> = (4..18).collect();
    let order = hash_map_order(&hashes).unwrap();
    assert_eq!(order.first(), Some(&0));
    assert_eq!(&order[12..], &[12, 13]);
}

/// The orders TLC 2026.02.28's override gave `EWD998ChanTrace`'s five
/// nodes, added as "0", "4", "1", "2", "3", at these `-fp` (probed
/// 2026-11-27: a rotation of these is what TLC's sorted log allows).
#[test]
fn hash_map_order____tlc_hash_codes____tlc_order() {
    for (fp, want) in [
        (0, "42301"),
        (1, "23410"),
        (7, "43210"),
        (63, "31420"),
        (100, "13402"),
    ] {
        let h = Fp64::new(fp);
        let names = ["0", "4", "1", "2", "3"];
        let hashes: Vec<i32> = names.iter().map(|n| h.hash_code(Key::Str(n))).collect();
        let got: String = hash_map_order(&hashes)
            .unwrap()
            .iter()
            .map(|&i| names[i])
            .collect();
        assert_eq!(got, want, "fp {fp}");
    }
}

#[test]
fn hash_map_order____high_bits____spread_into_the_bucket() {
    // h ^ (h >>> 16): 0x10000 lands in bucket 1, before 2.
    assert_eq!(hash_map_order(&[2, 0x1_0000]), Some(vec![1, 0]));
}

/// Each value's `hashCode()` in TLC 2026.02.28 after `FP64.Init(fp)`.
#[test]
fn hash_code____strings____tlc_hash_codes() {
    assert_eq!(Fp64::new(0).hash_code(Key::Str("0")), 1_464_943_983);
    assert_eq!(Fp64::new(0).hash_code(Key::Str("4")), -2_024_592_407);
    assert_eq!(Fp64::new(100).hash_code(Key::Str("2")), 772_267_736);
    assert_eq!(Fp64::new(0).hash_code(Key::Str("h\u{e9}llo")), 926_270_603);
}

#[test]
fn hash_code____integers_and_booleans____tlc_hash_codes() {
    let fp = Fp64::new(0);
    assert_eq!(fp.hash_code(Key::Int(0)), -579_344_629);
    assert_eq!(fp.hash_code(Key::Int(7)), 2_146_825_805);
    assert_eq!(fp.hash_code(Key::Int(-1)), 1_276_988_278);
    assert_eq!(fp.hash_code(Key::Bool(true)), -1_255_538_333);
    assert_eq!(fp.hash_code(Key::Bool(false)), -569_491_157);
}

#[test]
fn hash_code____each_polynomial____differs() {
    let a = Fp64::new(0).hash_code(Key::Str("0"));
    let b = Fp64::new(1).hash_code(Key::Str("0"));
    assert_ne!(a, b);
    assert_eq!(Fp64::new(131).hash_code(Key::Str("0")), a);
}

#[test]
fn hash_code____kinds____differ() {
    let fp = Fp64::new(0);
    assert_ne!(fp.hash_code(Key::Int(0)), fp.hash_code(Key::Str("0")));
    assert_ne!(
        fp.hash_code(Key::Bool(true)),
        fp.hash_code(Key::Bool(false))
    );
}

fn line(node: usize, time: i32, clock: &[(usize, i32)]) -> Line {
    Line {
        node,
        time,
        clock: clock.iter().map(|&(n, t)| (Some(n), t)).collect(),
    }
}

#[test]
fn causal_order____receive_after_send____sender_first() {
    // Node 1's line 0 has seen node 0's first event (line 1).
    let lines = [line(1, 1, &[(0, 1), (1, 1)]), line(0, 1, &[(0, 1)])];
    assert_eq!(causal_order(&lines, 2, &[1, 0]).unwrap(), vec![1, 0]);
}

#[test]
fn causal_order____unrelated_lines____in_the_nodes_order() {
    let lines = [line(0, 1, &[(0, 1)]), line(1, 1, &[(1, 1)])];
    assert_eq!(causal_order(&lines, 2, &[1, 0]).unwrap(), vec![1, 0]);
    assert_eq!(causal_order(&lines, 2, &[0, 1]).unwrap(), vec![0, 1]);
}

#[test]
fn causal_order____one_node_out_of_order____sorted_by_its_clock() {
    let lines = [line(0, 2, &[(0, 2)]), line(0, 1, &[(0, 1)])];
    assert_eq!(causal_order(&lines, 1, &[0]).unwrap(), vec![1, 0]);
}

#[test]
fn causal_order____clock_past_the_log____missing_event() {
    let lines = [line(0, 1, &[(0, 1), (1, 2)]), line(1, 1, &[(1, 1)])];
    assert_eq!(
        causal_order(&lines, 2, &[0, 1]),
        Err(OrderError::MissingEvent {
            line: 0,
            node: 1,
            time: 2
        })
    );
}

#[test]
fn causal_order____unknown_node____refused() {
    let lines = [Line {
        node: 0,
        time: 1,
        clock: vec![(None, 1)],
    }];
    assert_eq!(
        causal_order(&lines, 1, &[0]),
        Err(OrderError::UnknownNode { line: 0 })
    );
}
