#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;

use super::{FpStore, REM_BITS, Seen};

/// A table of 1,024 slots.
const MIN_BITS: u32 = 10;

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// A fingerprint as random as a real one.
fn fp(i: u64) -> u128 {
    (u128::from(mix(i)) << 64) | u128::from(mix(i ^ 0x5555))
}

/// A fingerprint whose home slot in a table of `bits` bits is `home`.
fn fp_at(home: u128, bits: u32, i: u64) -> u128 {
    (home << (128 - bits)) | (fp(i) >> bits)
}

/// Inserts `fps` in batches of `batch`, as the search does; each must be
/// new.
fn fill(store: &mut FpStore, fps: &[u128], batch: usize) {
    for chunk in fps.chunks(batch) {
        for &f in chunk {
            assert_eq!(store.seen(f).unwrap(), Seen::No);
            assert!(store.insert(f), "{f:x} not new");
        }
        store.between_batches().unwrap();
    }
}

fn assert_all_seen(store: &FpStore, fps: &[u128]) {
    for &f in fps {
        assert_ne!(store.seen(f).unwrap(), Seen::No, "{f:x} not seen");
    }
}

#[test]
fn insert____again____is_not_new() {
    let store = FpStore::new(MIN_BITS, None);

    assert!(store.insert(fp(1)));
    assert!(!store.insert(fp(1)));
    assert_eq!(store.seen(fp(1)).unwrap(), Seen::Memory);
    assert_eq!(store.seen(fp(2)).unwrap(), Seen::No);
    assert_eq!(store.len(), 1);
}

#[test]
fn between_batches____past_a_quarter____moves_into_the_table() {
    let mut store = FpStore::new(MIN_BITS, None);
    let fps: Vec<u128> = (0..400).map(fp).collect();

    fill(&mut store, &fps, 50);

    assert!(store.has_table());
    assert_all_seen(&store, &fps);
    for i in 400..2000 {
        assert_eq!(store.seen(fp(i)).unwrap(), Seen::No);
    }
}

#[test]
fn between_batches____full_with_a_directory____writes_runs_and_finds_them() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = FpStore::new(MIN_BITS, Some(tmp.path().join("run")));
    let fps: Vec<u128> = (0..5000).map(fp).collect();

    fill(&mut store, &fps, 37);

    assert!(store.runs() >= 5, "{} runs", store.runs());
    assert_eq!(store.len(), 5000);
    assert_all_seen(&store, &fps);
    let on_disk = fps
        .iter()
        .filter(|&&f| store.seen(f).unwrap() == Seen::Disk)
        .count();
    assert!(on_disk > 3000, "{on_disk} on disk");
    for i in 5000..20_000 {
        assert_eq!(store.seen(fp(i)).unwrap(), Seen::No, "{i}");
    }
}

#[test]
fn spill____runs____are_sorted_without_repeats() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let mut store = FpStore::new(MIN_BITS, Some(dir.clone()));
    let fps: Vec<u128> = (0..3000).map(fp).collect();

    fill(&mut store, &fps, 64);

    let width = (MIN_BITS + REM_BITS).div_ceil(8) as usize;
    for (n, run) in store.runs.iter().enumerate() {
        let bytes = fs::read(dir.join(format!("fp-{n}.bin"))).unwrap();
        let keys: Vec<u128> = bytes
            .chunks_exact(width)
            .map(|k| {
                let mut full = [0u8; 16];
                full[..width].copy_from_slice(k);
                u128::from_le_bytes(full)
            })
            .collect();
        assert!(keys.windows(2).all(|w| w[0] < w[1]), "run {n}");
        assert_eq!(keys.len(), run.len, "run {n}");
    }
}

#[test]
fn insert____crowded_home____overflows_and_is_still_found() {
    let tmp = tempfile::tempdir().unwrap();
    let mut on_disk = FpStore::new(MIN_BITS, Some(tmp.path().join("run")));
    let mut in_memory = FpStore::new(MIN_BITS, None);
    // Enough to make the table, then 400 with one home slot, more than
    // fit within reach of it.
    let mut fps: Vec<u128> = (0..300).map(fp).collect();
    fps.extend((0..400).map(|i| fp_at(77, MIN_BITS, 10_000 + i)));

    fill(&mut on_disk, &fps[..300], 300);
    fill(&mut in_memory, &fps[..300], 300);
    fill(&mut on_disk, &fps[300..], 400);
    fill(&mut in_memory, &fps[300..], 400);

    assert!(on_disk.runs() >= 1);
    assert!(in_memory.overflow_len() > 0);
    assert_all_seen(&on_disk, &fps);
    assert_all_seen(&in_memory, &fps);
}

#[test]
fn spill____table_smaller_than_reach____writes_each_key_once() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = FpStore::new(4, Some(tmp.path().join("run")));
    let fps: Vec<u128> = (0..200).map(fp).collect();

    fill(&mut store, &fps, 3);

    assert!(store.runs() >= 10);
    assert_all_seen(&store, &fps);
    let written: usize = store.runs.iter().map(|r| r.len).sum();
    assert_eq!(written + store.in_memory_len(), fps.len());
}

#[test]
fn insert____from_many_threads_while_others_look____each_fingerprint_new_once() {
    let mut store = FpStore::new(MIN_BITS, None);
    fill(&mut store, &(0..300).map(fp).collect::<Vec<_>>(), 300);
    assert!(store.has_table());
    let fps: Vec<u128> = (1000..1400).map(fp).collect();

    let news: usize = std::thread::scope(|s| {
        let store = &store;
        let fps = &fps;
        for _ in 0..4 {
            s.spawn(move || {
                for &f in fps {
                    let _ = store.seen(f).unwrap();
                }
            });
        }
        let inserters: Vec<_> = (0..4)
            .map(|_| s.spawn(move || fps.iter().filter(|&&f| store.insert(f)).count()))
            .collect();
        inserters.into_iter().map(|h| h.join().unwrap()).sum()
    });

    assert_eq!(news, fps.len());
    assert_all_seen(&store, &fps);
}

#[test]
fn spill____entries_wrapped_past_the_end____are_written_once_and_found() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = FpStore::new(MIN_BITS, Some(tmp.path().join("run")));
    let last = (1u128 << MIN_BITS) - 1;
    let mut fps: Vec<u128> = (0..300).map(fp).collect();
    fps.extend((0..200).map(|i| fp_at(last, MIN_BITS, 20_000 + i)));
    fps.extend((300..900).map(fp));

    fill(&mut store, &fps, 100);

    assert!(store.runs() >= 1);
    assert_eq!(store.len(), fps.len() as u64);
    assert_all_seen(&store, &fps);
    let written: usize = store.runs.iter().map(|r| r.len).sum();
    assert_eq!(
        written + store.in_memory_len(),
        fps.len(),
        "each fingerprint once"
    );
}
