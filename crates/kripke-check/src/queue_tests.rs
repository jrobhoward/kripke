#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use kripke_value::{Value, tlc_eq};

use super::{BadRow, Block, Level, Tables};

fn int(n: i32) -> Value {
    Value::Int(n)
}

fn state(values: &[i32]) -> Vec<Value> {
    values
        .iter()
        .map(|&n| Value::tuple(vec![int(n), int(n + 1)]))
        .collect()
}

fn same_values(a: &[Value], b: &[Value]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| tlc_eq(x, y).unwrap())
}

#[test]
fn decode____encoded_state____gives_it_back() {
    let tables = Tables::new(3);
    let s = state(&[1, 2, 3]);
    let mut row = Vec::new();
    tables.encode(&s, None, &[], &mut row);

    let got = tables
        .decode(&row, &mut Vec::new(), &mut Vec::new())
        .unwrap();

    assert!(same_values(&got, &s));
}

#[test]
fn encode____unchanged_variable____takes_the_parents_index() {
    let tables = Tables::new(2);
    let parent = state(&[1, 2]);
    let mut row = Vec::new();
    tables.encode(&parent, None, &[], &mut row);
    let mut ids = Vec::new();
    let decoded = tables.decode(&row, &mut ids, &mut Vec::new()).unwrap();
    let child = vec![decoded[0].clone(), Value::tuple(vec![int(9)])];

    let mut child_row = Vec::new();
    tables.encode(&child, Some((&decoded, &ids)), &[], &mut child_row);
    let mut child_ids = Vec::new();
    let got = tables
        .decode(&child_row, &mut child_ids, &mut Vec::new())
        .unwrap();

    assert_eq!(child_ids[0], ids[0]);
    assert_ne!(child_ids[1], ids[1]);
    assert!(same_values(&got, &child));
}

#[test]
fn encode____equal_values____share_an_index() {
    let tables = Tables::new(1);
    let (mut a, mut b) = (Vec::new(), Vec::new());

    tables.encode(&state(&[4]), None, &[], &mut a);
    tables.encode(&state(&[4]), None, &[], &mut b);

    assert_eq!(a, b);
}

#[test]
fn encode____from_many_threads____every_row_decodes_to_its_state() {
    let tables = Tables::new(2);
    let rows: Vec<(Vec<Value>, Vec<u8>)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..8)
            .map(|t| {
                let tables = &tables;
                s.spawn(move || {
                    (0..200)
                        .map(|i| {
                            let st = state(&[i % 17, (i * t) % 23]);
                            let mut row = Vec::new();
                            tables.encode(&st, None, &[], &mut row);
                            (st, row)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });

    for (st, row) in &rows {
        let got = tables
            .decode(row, &mut Vec::new(), &mut Vec::new())
            .unwrap();
        assert!(same_values(&got, st));
    }
}

#[test]
fn from_snapshot____tables_and_blocks_written_and_read____decode_the_same_states() {
    let tables = Tables::new(2);
    let mut level = Level::new(2);
    let states: Vec<Vec<Value>> = (0..5).map(|i| state(&[i, i * 2])).collect();
    for (i, st) in states.iter().enumerate() {
        level.push_with(u64::try_from(i).unwrap(), |out| {
            tables.encode(st, None, &[], out)
        });
    }
    let mut bytes = Vec::new();
    for b in level.blocks() {
        b.write(&mut bytes);
    }

    let restored = Tables::from_snapshot(tables.snapshot(), &|_| Ok::<u128, ()>(0)).unwrap();
    let mut input = bytes.as_slice();
    let blocks: Vec<Block> = (0..level.blocks().len())
        .map(|_| Block::read(&mut input).unwrap())
        .collect();

    assert!(input.is_empty());
    assert_eq!(blocks.iter().map(Block::len).sum::<usize>(), 5);
    let mut i = 0;
    for b in &blocks {
        for j in 0..b.len() {
            assert_eq!(b.parent(j), u64::try_from(i).unwrap());
            assert!(same_values(
                &restored
                    .decode(b.row(j), &mut Vec::new(), &mut Vec::new())
                    .unwrap(),
                &states[i]
            ));
            i += 1;
        }
    }
}

#[test]
fn decode____index_past_the_table____is_a_bad_row() {
    let tables = Tables::new(1);

    let got = tables.decode(&[5], &mut Vec::new(), &mut Vec::new());

    assert_eq!(got.unwrap_err(), BadRow);
}

#[test]
fn level____more_states_than_a_block_holds____splits_into_blocks() {
    let mut level = Level::new(2);

    for i in 0..5 {
        level.push(i, &[0]);
    }

    assert_eq!(level.len(), 5);
    assert_eq!(
        level.blocks().iter().map(Block::len).collect::<Vec<_>>(),
        [2, 2, 1]
    );
}

#[test]
fn decode____values_stored_with_hashes____give_them_back() {
    let tables = Tables::new(2);
    let mut row = Vec::new();
    tables.encode(&state(&[1, 2]), None, &[11, 22], &mut row);

    let mut hashes = Vec::new();
    tables.decode(&row, &mut Vec::new(), &mut hashes).unwrap();

    assert_eq!(hashes, [11, 22]);
}
