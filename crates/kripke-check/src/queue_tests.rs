#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use kripke_value::{Bump, Herd, Value, tlc_eq};

use std::sync::atomic::Ordering;

use super::{BadRow, Block, Level, OnDisk, TABLE_LIMIT, Tables};
use crate::error::StoreError;

thread_local! {
    static ARENA: &'static Bump = Box::leak(Box::new(Bump::new()));
}

/// The test thread's arena.
fn arena() -> &'static Bump {
    ARENA.with(|a| *a)
}

fn int(n: i32) -> Value<'static> {
    Value::Int(n)
}

fn tuple(items: &[Value<'static>]) -> Value<'static> {
    Value::Tuple(arena().alloc_slice_copy(items))
}

fn state(values: &[i32]) -> Vec<Value<'static>> {
    values
        .iter()
        .map(|&n| tuple(&[int(n), int(n + 1)]))
        .collect()
}

fn same_values(a: &[Value<'_>], b: &[Value<'_>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| tlc_eq(x, y, arena()).unwrap())
}

#[test]
fn decode____encoded_state____gives_it_back() {
    let herd = Herd::new();
    let tables = Tables::new(3, &herd);
    let s = state(&[1, 2, 3]);
    let mut row = Vec::new();
    tables.encode(&s, None, &[], &mut row);

    let got = tables
        .decode(&row, &mut Vec::new(), &mut Vec::new(), arena())
        .unwrap();

    assert!(same_values(got, &s));
}

#[test]
fn encode____unchanged_variable____takes_the_parents_index() {
    let herd = Herd::new();
    let tables = Tables::new(2, &herd);
    let parent = state(&[1, 2]);
    let mut row = Vec::new();
    tables.encode(&parent, None, &[], &mut row);
    let mut ids = Vec::new();
    let decoded = tables
        .decode(&row, &mut ids, &mut Vec::new(), arena())
        .unwrap();
    let child = vec![decoded[0], tuple(&[int(9)])];

    let mut child_row = Vec::new();
    tables.encode(&child, Some(&ids), &[], &mut child_row);
    let mut child_ids = Vec::new();
    let got = tables
        .decode(&child_row, &mut child_ids, &mut Vec::new(), arena())
        .unwrap();

    assert_eq!(child_ids[0], ids[0]);
    assert_ne!(child_ids[1], ids[1]);
    assert!(same_values(got, &child));
}

#[test]
fn encode____table_with_no_index_left____is_marked_full_and_does_not_wrap() {
    let herd = Herd::new();
    let tables = Tables::new(2, &herd);
    let mut row = Vec::new();
    tables.encode(&state(&[1, 2]), None, &[], &mut row);
    // As if the second variable had taken every value its table numbers.
    tables.vars[1].count.store(TABLE_LIMIT, Ordering::Release);
    let before = tables.full();

    tables.encode(&state(&[1, 3]), None, &[], &mut row);

    assert_eq!(before, None);
    assert_eq!(tables.full(), Some(1));
    assert_eq!(tables.vars[1].count.load(Ordering::Acquire), TABLE_LIMIT);
}

#[test]
fn encode____equal_values____share_an_index() {
    let herd = Herd::new();
    let tables = Tables::new(1, &herd);
    let (mut a, mut b) = (Vec::new(), Vec::new());

    tables.encode(&state(&[4]), None, &[], &mut a);
    tables.encode(&state(&[4]), None, &[], &mut b);

    assert_eq!(a, b);
}

#[test]
fn encode____from_many_threads____every_row_decodes_to_its_state() {
    let herd = Herd::new();
    let tables = Tables::new(2, &herd);
    let rows: Vec<(Vec<Value<'static>>, Vec<u8>)> = std::thread::scope(|s| {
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
            .decode(row, &mut Vec::new(), &mut Vec::new(), arena())
            .unwrap();
        assert!(same_values(got, st));
    }
}

#[test]
fn encode____thousands_of_values_from_many_threads____each_has_one_index() {
    // One variable taking 5,000 values, each met by all 8 threads at
    // about the same time: the indices' first array of 1,024 slots is
    // outgrown three times while they are read.
    let herd = Herd::new();
    let tables = Tables::new(1, &herd);

    let rows: Vec<Vec<Vec<u8>>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let tables = &tables;
                s.spawn(move || {
                    (0..5000)
                        .map(|i| {
                            let mut row = Vec::new();
                            tables.encode(&state(&[i]), None, &[], &mut row);
                            row
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    assert_eq!(tables.sizes(), [5000]);
    for thread in &rows {
        assert_eq!(thread, &rows[0]);
    }
    for (i, row) in rows[0].iter().enumerate() {
        let got = tables
            .decode(row, &mut Vec::new(), &mut Vec::new(), arena())
            .unwrap();
        assert!(same_values(got, &state(&[i32::try_from(i).unwrap()])));
    }
}

#[test]
fn whole_states____one_variable____its_rows_hold_the_value_and_no_table_does() {
    let herd = Herd::new();
    let symbols = kripke_value::Symbols::new();
    let tables = Tables::new(1, &herd).whole_states(&symbols);
    let states: Vec<Vec<Value<'static>>> = (0..40).map(|i| state(&[i])).collect();

    let rows: Vec<Vec<u8>> = states
        .iter()
        .enumerate()
        .map(|(i, st)| {
            let mut row = Vec::new();
            tables.encode(st, None, &[1000 + i as u128], &mut row);
            row
        })
        .collect();

    assert_eq!(tables.sizes(), [0]);
    for (i, (st, row)) in states.iter().zip(&rows).enumerate() {
        let (mut ids, mut hashes) = (Vec::new(), Vec::new());
        let got = tables.decode(row, &mut ids, &mut hashes, arena()).unwrap();
        assert!(same_values(got, st));
        assert_eq!((ids, hashes), (vec![u32::MAX], vec![1000 + i as u128]));
        // A successor's row takes nothing from an index that is none.
        let mut again = Vec::new();
        tables.encode(got, Some(&[u32::MAX]), &[1000 + i as u128], &mut again);
        assert_eq!(&again, row);
    }
    assert_eq!(tables.images(&[u32::MAX]), None);
    let cut = tables.decode(&rows[0][..10], &mut Vec::new(), &mut Vec::new(), arena());
    assert_eq!(cut.unwrap_err(), BadRow);
}

#[test]
fn whole_states____several_variables____keep_their_tables() {
    let herd = Herd::new();
    let symbols = kripke_value::Symbols::new();
    let tables = Tables::new(2, &herd).whole_states(&symbols);
    let mut row = Vec::new();

    tables.encode(&state(&[1, 2]), None, &[], &mut row);

    assert_eq!(tables.sizes(), [1, 1]);
    // Each variable's index plus one: 0 would be a value in the row.
    assert_eq!(row, [1, 1]);
}

/// The level's blocks, as a checkpoint is given them.
fn blocks_of(level: &Level) -> Vec<Block> {
    let mut blocks = Vec::new();
    level
        .each(&mut |b| {
            blocks.push(b.clone());
            Ok(())
        })
        .unwrap();
    blocks
}

#[test]
fn from_snapshot____tables_and_blocks_written_and_read____decode_the_same_states() {
    let herd = Herd::new();
    let tables = Tables::new(2, &herd);
    let mut level = Level::new(2);
    let states: Vec<Vec<Value<'static>>> = (0..5).map(|i| state(&[i, i * 2])).collect();
    for (i, st) in states.iter().enumerate() {
        level.push_with(u64::try_from(i).unwrap(), |out| {
            tables.encode(st, None, &[], out)
        });
    }
    let mut bytes = Vec::new();
    for b in &blocks_of(&level) {
        b.write(&mut bytes);
    }

    let restored = Tables::from_snapshot(tables.snapshot(), &herd, &|_| Ok::<u128, ()>(0)).unwrap();
    let mut input = bytes.as_slice();
    let blocks: Vec<Block> = (0..level.blocks())
        .map(|_| Block::read(&mut input).unwrap())
        .collect();

    assert!(input.is_empty());
    assert_eq!(blocks.iter().map(Block::len).sum::<usize>(), 5);
    let mut i = 0;
    for b in &blocks {
        for j in 0..b.len() {
            assert_eq!(b.parent(j), u64::try_from(i).unwrap());
            assert!(same_values(
                restored
                    .decode(b.row(j), &mut Vec::new(), &mut Vec::new(), arena())
                    .unwrap(),
                &states[i]
            ));
            i += 1;
        }
    }
}

#[test]
fn decode____index_past_the_table____is_a_bad_row() {
    let herd = Herd::new();
    let tables = Tables::new(1, &herd);

    let got = tables.decode(&[5], &mut Vec::new(), &mut Vec::new(), arena());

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
        blocks_of(&level).iter().map(Block::len).collect::<Vec<_>>(),
        [2, 2, 1]
    );
}

/// The rows and parents of `block`.
fn rows(block: &Block) -> Vec<(u64, Vec<u8>)> {
    (0..block.len())
        .map(|i| (block.parent(i), block.row(i).to_vec()))
        .collect()
}

/// The queue's files in `dir`.
fn queue_files(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("queue-"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn level____blocks_past_the_budget____go_to_its_file_and_come_back_as_pushed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    // Room for one block of three states (3 rows of 2 bytes, 12 bytes a
    // state beside): the rest go to the file.
    let disk = OnDisk::new(dir.clone(), 42);
    let mut level = Level::on_disk(3, Some(disk));
    let pushed: Vec<(u64, Vec<u8>)> = (0..11u8).map(|i| (u64::from(i), vec![i, i + 1])).collect();
    for (parent, row) in &pushed {
        level.push(*parent, row);
    }
    assert_eq!((level.len(), level.blocks(), level.written()), (11, 4, 2));
    assert_eq!(queue_files(&dir), ["queue-0.bin"]);
    // What a checkpoint writes of the level being filled.
    let so_far: Vec<(u64, Vec<u8>)> = blocks_of(&level).iter().flat_map(rows).collect();
    assert_eq!(so_far, pushed);

    let mut frontier = level.take();

    assert!(level.is_empty() && level.take_error().is_none());
    assert_eq!((frontier.blocks(), frontier.states_from(0)), (4, 11));
    assert_eq!(frontier.states_from(2), 5);
    // The rest of the level from its second block, as a checkpoint
    // writes it, before any block is read back.
    let mut rest = Vec::new();
    frontier
        .each_from(1, &mut |b| {
            rest.extend(rows(b));
            Ok(())
        })
        .unwrap();
    assert_eq!(rest, pushed[3..]);
    let mut got = Vec::new();
    for b in 0..frontier.blocks() {
        assert_eq!(frontier.states(b), [3, 3, 3, 2][b]);
        frontier.load(b).unwrap();
        got.extend(rows(frontier.block(b).unwrap()));
        frontier.release(b);
        assert_eq!(frontier.block(b).unwrap().len(), 0);
    }
    assert_eq!(got, pushed);
    // The file goes with the frontier; the next level's has the next
    // number.
    drop(frontier);
    assert!(queue_files(&dir).is_empty());
    for (parent, row) in &pushed {
        level.push(*parent, row);
    }
    assert_eq!(queue_files(&dir), ["queue-1.bin"]);
}

#[test]
fn level____blocks_on_disk____are_compressed_and_come_back_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let mut level = Level::on_disk(1000, Some(OnDisk::new(tmp.path().to_owned(), 0)));
    // Rows as a search's are: a few variables, most the same from one
    // state to the next.
    let pushed: Vec<(u64, Vec<u8>)> = (0..5000u64)
        .map(|i| (i / 3, vec![7, 7, (i % 5) as u8, 1, (i % 2) as u8, 9, 9, 9]))
        .collect();

    for (parent, row) in &pushed {
        level.push(*parent, row);
    }

    let (raw, written) = level.packed();
    assert_eq!(level.written(), 5);
    assert_eq!(
        std::fs::metadata(tmp.path().join("queue-0.bin"))
            .unwrap()
            .len(),
        written
    );
    assert!(written * 4 < raw, "{raw} bytes written as {written}");
    let mut frontier = level.take();
    let mut got = Vec::new();
    for b in 0..frontier.blocks() {
        frontier.load(b).unwrap();
        got.extend(rows(frontier.block(b).unwrap()));
    }
    assert_eq!(got, pushed);
}

#[test]
fn level____a_file_of_an_earlier_run____is_removed_with_the_first_block_written() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("queue-7.bin"), b"left behind").unwrap();
    std::fs::write(tmp.path().join("queue-notes.bin"), b"not the queue's").unwrap();
    let disk = OnDisk::new(tmp.path().to_owned(), 0);
    let mut level = Level::on_disk(1, Some(disk));

    level.push(0, &[1]);

    assert_eq!(queue_files(tmp.path()), ["queue-0.bin", "queue-notes.bin"]);
}

#[test]
fn frontier____a_block_changed_on_disk____is_an_error_not_other_states() {
    let tmp = tempfile::tempdir().unwrap();
    let disk = OnDisk::new(tmp.path().to_owned(), 0);
    let mut level = Level::on_disk(2, Some(disk));
    for i in 0..4u8 {
        level.push(u64::from(i), &[i]);
    }
    let mut frontier = level.take();
    let path = tmp.path().join("queue-0.bin");
    let mut bytes = std::fs::read(&path).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&path, bytes).unwrap();

    let (first, second) = (frontier.load(0), frontier.load(1));

    assert!(first.is_ok());
    assert!(
        matches!(second, Err(StoreError::Damaged { .. })),
        "{second:?}"
    );
}

#[test]
fn level____a_directory_that_cannot_be_made____keeps_the_blocks_and_reports_it() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("a-file");
    std::fs::write(&file, b"").unwrap();
    let disk = OnDisk::new(file.join("under-a-file"), 0);
    let mut level = Level::on_disk(1, Some(disk));

    level.push(0, &[1]);
    level.push(1, &[2]);

    assert!(level.take_error().is_some());
    let frontier = level.take();
    assert_eq!(frontier.block(0).map(Block::len), Some(1));
    assert_eq!(frontier.block(1).map(Block::len), Some(1));
}

#[test]
fn decode____values_stored_with_hashes____give_them_back() {
    let herd = Herd::new();
    let tables = Tables::new(2, &herd);
    let mut row = Vec::new();
    tables.encode(&state(&[1, 2]), None, &[11, 22], &mut row);

    let mut hashes = Vec::new();
    tables
        .decode(&row, &mut Vec::new(), &mut hashes, arena())
        .unwrap();

    assert_eq!(hashes, [11, 22]);
}

#[test]
fn images____given_when_encoded____come_back_for_the_row() {
    let herd = Herd::new();
    let tables = Tables::new(2, &herd);
    let s = state(&[1, 2]);
    // Two permutations' rows of two variables each.
    let images = [10u128, 20, 11, 21];
    let mut row = Vec::new();

    tables.encode_with_images(&s, None, &images, &mut row);
    let mut ids = Vec::new();
    tables
        .decode(&row, &mut ids, &mut Vec::new(), arena())
        .unwrap();
    let got = tables.images(&ids);

    assert_eq!(got, Some(images.to_vec()));
}

#[test]
fn images____values_encoded_without_them____are_none() {
    let herd = Herd::new();
    let tables = Tables::new(2, &herd);
    let s = state(&[1, 2]);
    let mut row = Vec::new();

    tables.encode(&s, None, &[], &mut row);
    let mut ids = Vec::new();
    tables
        .decode(&row, &mut ids, &mut Vec::new(), arena())
        .unwrap();
    let got = tables.images(&ids);

    assert_eq!(got, None);
}

#[test]
fn encode____variable_new_in_every_state____goes_in_the_rows() {
    let herd = Herd::new();
    let symbols = kripke_value::Symbols::new();
    let tables = Tables::new(2, &herd).whole_states(&symbols);
    // Variable 0 takes a new value in every state, variable 1 one of two.
    let n = i32::try_from(super::INLINE_AFTER).unwrap() + 10;
    let mut rows = Vec::new();
    for i in 0..n {
        let s = vec![int(i), int(i % 2)];
        let mut row = Vec::new();
        tables.encode(&s, None, &[u128::from(i.unsigned_abs()), 7], &mut row);
        rows.push((s, row));
    }

    assert_eq!(tables.inline(), vec![true, false]);
    assert!(tables.sizes()[0] <= super::INLINE_AFTER as usize);
    for (s, row) in &rows {
        let (mut ids, mut hashes) = (Vec::new(), Vec::new());
        let got = tables.decode(row, &mut ids, &mut hashes, arena()).unwrap();
        assert!(same_values(got, s));
    }
    // The last value is in its row, with the hash it was given.
    let (_, row) = rows.last().unwrap();
    let mut hashes = Vec::new();
    tables
        .decode(row, &mut Vec::new(), &mut hashes, arena())
        .unwrap();
    assert_eq!(hashes, vec![u128::from((n - 1).unsigned_abs()), 7]);
}

#[test]
fn encode____without_hashes____keeps_values_in_tables() {
    let herd = Herd::new();
    let symbols = kripke_value::Symbols::new();
    let tables = Tables::new(1 + 1, &herd).whole_states(&symbols);
    let n = i32::try_from(super::INLINE_AFTER).unwrap() + 10;
    for i in 0..n {
        let mut row = Vec::new();
        tables.encode(&[int(i), int(0)], None, &[], &mut row);
    }

    assert_eq!(tables.inline(), vec![false, false]);
}
