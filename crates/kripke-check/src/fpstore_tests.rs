#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{BloomWriter, FpStore, Seen, Table};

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

    assert!(store.runs_written() >= 5, "{} runs", store.runs_written());
    assert!(store.runs() < store.runs_written(), "{} runs", store.runs());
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

    for (n, run) in store.runs.iter().enumerate() {
        let keys = run.keys().unwrap();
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

    assert!(store.runs_written() >= 10);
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

/// A store that has written runs to `dir`, the fingerprints it holds, and
/// what a checkpoint would record of the runs.
fn spilled(dir: &std::path::Path) -> (Vec<u128>, Vec<(String, u64)>) {
    let mut store = FpStore::new(MIN_BITS, Some(dir.to_owned()));
    let fps: Vec<u128> = (0..5000).map(fp).collect();
    fill(&mut store, &fps, 37);
    let record = store.runs_record();
    // Six written, the first four merged into one.
    assert_eq!(record.len(), 3, "{record:?}");
    (fps, record)
}

/// Overwrites `len` bytes of `file` at `at` with `byte`, its length kept.
fn overwrite(file: &std::path::Path, at: usize, len: usize, byte: u8) {
    let mut bytes = std::fs::read(file).unwrap();
    assert!(at + len <= bytes.len(), "{} bytes", bytes.len());
    bytes[at..at + len].fill(byte);
    std::fs::write(file, bytes).unwrap();
}

#[test]
fn restore_runs____runs_as_they_were_written____are_reopened_with_their_fingerprints() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let (fps, record) = spilled(&dir);
    let held: u64 = record.iter().map(|(_, n)| n).sum();
    let mut store = FpStore::new(MIN_BITS, Some(dir));

    let got = store.restore_runs(&record);

    assert_eq!(got, Some(held));
    assert_eq!(store.runs(), record.len());
    assert_eq!(store.len(), held);
    let on_disk = fps
        .iter()
        .filter(|&&f| store.seen(f).unwrap() == Seen::Disk)
        .count() as u64;
    assert_eq!(on_disk, held);
    for i in 5000..20_000 {
        assert_eq!(store.seen(fp(i)).unwrap(), Seen::No, "{i}");
    }
}

#[test]
fn restore_runs____a_block_of_other_bytes_in_a_run_of_the_right_length____is_refused() {
    // What a power loss leaves of a run that was not synced: its length,
    // and zeros or stale bytes where blocks should be. Each case damages
    // one run of several, the others whole.
    let cases: [(usize, usize, usize, u8); 4] = [
        (0, 0, 64, 0),
        (1, 40, 1, 0xff),
        (2, 100, 300, 0),
        (0, 7, 2, 0x55),
    ];
    for (run, at, len, byte) in cases {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("run");
        let (_, record) = spilled(&dir);
        let name = &record[run].0;
        overwrite(&dir.join(name), at, len, byte);
        let mut store = FpStore::new(MIN_BITS, Some(dir));

        let got = store.restore_runs(&record);

        // The caller rebuilds the set from the log.
        assert_eq!(got, None, "{name} at {at}");
        assert_eq!(store.runs(), 0);
        assert_eq!(store.len(), 0);
    }
}

#[test]
fn restore_runs____a_run_cut_short_or_missing____is_refused() {
    for missing in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("run");
        let (_, record) = spilled(&dir);
        let run = dir.join(&record[1].0);
        if missing {
            std::fs::remove_file(&run).unwrap();
        } else {
            let bytes = std::fs::read(&run).unwrap();
            std::fs::write(&run, &bytes[..bytes.len() - 1]).unwrap();
        }
        let mut store = FpStore::new(MIN_BITS, Some(dir));

        assert_eq!(store.restore_runs(&record), None, "missing: {missing}");
    }
}

#[test]
fn restore_runs____a_sidecar_damaged_missing_or_of_an_older_format____is_refused() {
    for case in ["damaged", "missing", "older"] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("run");
        let (_, record) = spilled(&dir);
        let side = dir.join(&record[0].0).with_extension("idx");
        match case {
            "damaged" => overwrite(&side, 30, 1, 0xff),
            "missing" => std::fs::remove_file(&side).unwrap(),
            // The format before the blocks' digests: its magic, and a
            // digest of its own that matches.
            _ => {
                let mut bytes = std::fs::read(&side).unwrap();
                let body = bytes.len() - 16;
                bytes[..8].copy_from_slice(b"KRIPKEF2");
                let digest = xxhash_rust::xxh3::xxh3_128(&bytes[..body]);
                bytes[body..].copy_from_slice(&digest.to_le_bytes());
                std::fs::write(&side, bytes).unwrap();
            }
        }
        let mut store = FpStore::new(MIN_BITS, Some(dir));

        assert_eq!(store.restore_runs(&record), None, "{case}");
    }
}

#[test]
fn restore_runs____a_table_of_other_bits____is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let (_, record) = spilled(&dir);
    let mut store = FpStore::new(MIN_BITS + 1, Some(dir));

    assert_eq!(store.restore_runs(&record), None);
}

#[test]
fn spill____a_run____has_a_sidecar_and_no_other_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let (_, record) = spilled(&dir);

    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();

    // The four runs merged into `fp-4` are gone: no checkpoint names them.
    let mut expected: Vec<String> = [4, 5, 6]
        .iter()
        .flat_map(|n| [format!("fp-{n}.bin"), format!("fp-{n}.idx")])
        .collect();
    assert_eq!(
        record.iter().map(|r| &r.0).collect::<Vec<_>>(),
        ["fp-4.bin", "fp-5.bin", "fp-6.bin"]
    );
    expected.sort();
    assert_eq!(names, expected);
}

#[test]
fn table____same_kept_bits_from_a_neighbouring_home____are_two_fingerprints() {
    // `first` is pushed one slot past its home, 500, by `settled`, and so
    // lies in slot 501: the home of `second`, whose kept bits are the same.
    let table = Table::new(MIN_BITS);
    let settled = fp_at(500, MIN_BITS, 1);
    let first = fp_at(500, MIN_BITS, 2);
    let second = fp_at(501, MIN_BITS, 2);
    assert_eq!(table.rem(first), table.rem(second));
    assert_eq!(table.insert(settled), Some(true));
    assert_eq!(table.insert(first), Some(true));

    let seen_before = table.contains(second);
    let inserted = table.insert(second);

    assert!(!seen_before, "another home's entry taken for it");
    assert_eq!(inserted, Some(true));
    assert!(table.contains(first));
    assert!(table.contains(second));
    assert_eq!(table.insert(first), Some(false));
    assert_eq!(table.insert(second), Some(false));
    assert_eq!(table.len(), 3);
    // Three keys for a run, as three fingerprints.
    let mut keys: Vec<u128> = (0..1 << MIN_BITS).filter_map(|i| table.key_at(i)).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), 3);
}

#[test]
fn table____same_kept_bits_across_the_tables_end____are_two_fingerprints() {
    // The last slot's fingerprints wrap to the first slots.
    let table = Table::new(MIN_BITS);
    let last = (1 << MIN_BITS) - 1;
    let settled = fp_at(last, MIN_BITS, 1);
    let first = fp_at(last, MIN_BITS, 2);
    let second = fp_at(0, MIN_BITS, 2);
    assert_eq!(table.insert(settled), Some(true));
    assert_eq!(table.insert(first), Some(true));

    assert!(!table.contains(second));
    assert_eq!(table.insert(second), Some(true));
    assert!(table.contains(first) && table.contains(second) && table.contains(settled));
}

#[test]
fn table____a_fingerprint_placed_far_from_home____is_found_at_that_distance() {
    // Forty fingerprints of one home lie at distances 0 to 39.
    let table = Table::new(MIN_BITS);
    let fps: Vec<u128> = (0..40).map(|i| fp_at(700, MIN_BITS, i)).collect();

    for &f in &fps {
        assert_eq!(table.insert(f), Some(true));
    }

    for &f in &fps {
        assert!(table.contains(f));
        assert_eq!(table.insert(f), Some(false));
    }
    assert!(!table.contains(fp_at(700, MIN_BITS, 99)));
    assert!(!table.contains(fp_at(710, MIN_BITS, 5)));
}

#[test]
fn sync_dir____a_directory____is_synced_or_left_alone_without_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("file"), b"x").unwrap();

    // Synced on Unix; nothing to do, and no attempt to open it, elsewhere.
    assert!(super::sync_dir(tmp.path()).is_ok());
}

#[cfg(unix)]
#[test]
fn sync_dir____a_directory_that_is_not_there____is_an_error_on_unix() {
    let tmp = tempfile::tempdir().unwrap();

    assert!(super::sync_dir(&tmp.path().join("missing")).is_err());
}

#[test]
fn insert____many_threads_racing_on_crowded_homes____each_new_once_and_all_found() {
    let bits = 12;
    let rounds = 0..20u64;

    let results: Vec<(usize, usize, u64, u64, bool, bool, bool)> = rounds
        .map(|round| {
            let base = round * 1_000_000;
            let mut store = FpStore::new(bits, None);
            let first: Vec<u128> = (0..1100).map(|i| fp(base + i)).collect();
            fill(&mut store, &first, first.len());
            let crowded: Vec<u128> = (0..1600u64)
                .map(|i| fp_at(u128::from(i % 16) * 7, bits, base + 500_000 + i))
                .collect();
            let absent: Vec<u128> = (0..200).map(|i| fp(base + 900_000 + i)).collect();
            let news: usize = std::thread::scope(|s| {
                let (store, crowded, absent) = (&store, &crowded, &absent);
                for _ in 0..4 {
                    s.spawn(move || {
                        for &f in crowded.iter().chain(absent) {
                            let _ = store.seen(f).unwrap();
                        }
                    });
                }
                let inserters: Vec<_> = (0..8)
                    .map(|t| {
                        s.spawn(move || {
                            let n = crowded.len();
                            (0..n)
                                .filter(|i| store.insert(crowded[(i + t * n / 8) % n]))
                                .count()
                        })
                    })
                    .collect();
                inserters.into_iter().map(|h| h.join().unwrap()).sum()
            });
            let found = crowded
                .iter()
                .chain(&first)
                .all(|&f| store.seen(f).unwrap() != Seen::No);
            let none_absent = absent.iter().all(|&f| store.seen(f).unwrap() == Seen::No);
            let expected = (first.len() + crowded.len()) as u64;
            (
                news,
                crowded.len(),
                store.len(),
                expected,
                found,
                none_absent,
                store.has_table(),
            )
        })
        .collect();

    for (news, inserted, len, expected, found, none_absent, table) in results {
        assert!(table);
        assert_eq!(
            news, inserted,
            "a fingerprint new to more or fewer than one thread"
        );
        assert_eq!(len, expected);
        assert!(found, "an inserted fingerprint not found");
        assert!(none_absent, "a fingerprint never inserted found");
    }
}

#[test]
fn between_batches____the_move____is_a_shard_at_a_time_into_segments_made_as_it_goes() {
    // 2^14 slots: 64 segments of 256, longer than an entry's reach, so
    // each is made when its shard moves in.
    let mut store = FpStore::new(14, None);
    let fps: Vec<u128> = (0..(1u64 << 14) / 4).map(fp).collect();
    for &f in &fps {
        assert!(store.insert(f));
    }

    store.between_batches().unwrap();

    let table = store.table.as_ref().unwrap();
    assert!(table.segments.iter().all(|s| s.len() == 256));
    assert_eq!(table.len() + store.overflow_len(), fps.len());
    assert!(store.small.iter().all(|s| s.read().unwrap().is_empty()));
    for &f in &fps {
        assert_eq!(store.seen(f).unwrap(), Seen::Memory);
        assert!(!store.insert(f));
    }
    assert_eq!(store.seen(fp(u64::MAX)).unwrap(), Seen::No);
}

/// The run files' numbers in `dir`, in order.
fn run_files(dir: &std::path::Path) -> Vec<usize> {
    let mut numbers: Vec<usize> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().to_string_lossy().into_owned();
            name.strip_prefix("fp-")?.strip_suffix(".bin")?.parse().ok()
        })
        .collect();
    numbers.sort_unstable();
    numbers
}

#[test]
fn merge____four_runs_of_a_level____become_one_with_every_key() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let mut store = FpStore::new(MIN_BITS, Some(dir.clone()));
    let fps: Vec<u128> = (0..40_000).map(fp).collect();

    fill(&mut store, &fps, 64);

    // 52 writes of 768 keys: three runs of level 2 (16 writes each), one
    // of level 1; the levels never rise.
    assert_eq!(store.runs_written(), 52);
    let levels: Vec<u32> = store.runs.iter().map(|r| r.level).collect();
    assert_eq!(levels, [2, 2, 2, 1]);
    let mut on_disk = 0;
    for run in &store.runs {
        let keys = run.keys().unwrap();
        assert!(keys.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(keys.len(), run.len);
        on_disk += keys.len();
    }
    assert_eq!(on_disk + store.in_memory_len(), fps.len());
    assert_all_seen(&store, &fps);
    assert_eq!(run_files(&dir).len(), 4);
    for i in 40_000..60_000 {
        assert_eq!(store.seen(fp(i)).unwrap(), Seen::No, "{i}");
    }
}

#[test]
fn on_disk_since____runs_merged_since____are_asked_about_later_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = FpStore::new(MIN_BITS, Some(tmp.path().join("run")));
    let fps: Vec<u128> = (0..6000).map(fp).collect();
    fill(&mut store, &fps[..2000], 64);
    // What phase 1 of a batch remembers, and a fingerprint it did not
    // find, written and merged before its phase 2.
    let written = store.runs_written();
    assert_eq!((written, store.runs()), (2, 2));

    fill(&mut store, &fps[2000..], 64);

    assert_eq!((store.runs_written(), store.runs()), (7, 4));
    let later = fps[2000..]
        .iter()
        .filter(|&&f| store.on_disk_since(f, written).unwrap())
        .count();
    let on_disk = fps[2000..]
        .iter()
        .filter(|&&f| store.seen(f).unwrap() == Seen::Disk)
        .count();
    assert_eq!(later, on_disk);
    assert!(later > 3000, "{later}");
    assert!(!store.on_disk_since(fp(9999), written).unwrap());
    // Nothing written since: nothing asked.
    assert!(!store.on_disk_since(fps[0], store.runs_written()).unwrap());
}

#[test]
fn merge____runs_a_checkpoint_names____are_kept_until_the_next_checkpoint() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let mut store = FpStore::new(MIN_BITS, Some(dir.clone()));
    store.keep_for_checkpoints();
    let fps: Vec<u128> = (0..3100).map(fp).collect();
    fill(&mut store, &fps[..2400], 64);
    // A checkpoint names three runs; the fourth write merges them away.
    let record = store.runs_record();
    store.checkpoint_written();
    assert_eq!(run_files(&dir), [0, 1, 2]);

    fill(&mut store, &fps[2400..], 64);

    // The fourth, which no checkpoint named, is gone; the three stay.
    assert_eq!(store.runs(), 1);
    assert_eq!(run_files(&dir), [0, 1, 2, 4]);
    // A recovery from that checkpoint reopens its runs, removes the
    // rest, and numbers its own after them.
    let mut recovered = FpStore::new(MIN_BITS, Some(dir.clone()));
    let held: u64 = record.iter().map(|(_, n)| n).sum();
    assert_eq!(recovered.restore_runs(&record), Some(held));
    assert_eq!(run_files(&dir), [0, 1, 2]);
    assert_eq!(recovered.next_file, 3);
}

#[test]
fn checkpoint_written____runs_merged_away____are_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let mut store = FpStore::new(MIN_BITS, Some(dir.clone()));
    store.keep_for_checkpoints();
    let fps: Vec<u128> = (0..3100).map(fp).collect();
    fill(&mut store, &fps[..2400], 64);
    store.checkpoint_written();
    fill(&mut store, &fps[2400..], 64);
    assert_eq!(run_files(&dir), [0, 1, 2, 4]);

    store.checkpoint_written();

    assert_eq!(run_files(&dir), [4]);
    assert_all_seen(&store, &fps);
}

#[test]
fn merge____runs_no_checkpoint_names____are_removed_at_once() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("run");
    let mut store = FpStore::new(MIN_BITS, Some(dir.clone()));
    store.keep_for_checkpoints();
    let fps: Vec<u128> = (0..3100).map(fp).collect();

    fill(&mut store, &fps, 64);

    assert_eq!(run_files(&dir), [4]);
}

#[test]
fn bloom____keys_entered____are_found_and_few_others_are() {
    let n = 200_000u64;
    let writer = BloomWriter::new(usize::try_from(n).unwrap());
    for i in 0..n {
        writer.insert(fp(i));
    }

    let bloom = writer.finish();

    assert!((0..n).all(|i| bloom.contains(fp(i))));
    let wrongly = (n..2 * n).filter(|&i| bloom.contains(fp(i))).count();
    // About 1.3% at 10 bits a key in blocks of 512; 0.8% unblocked.
    assert!(wrongly < 4_000, "{wrongly} of {n} keys not entered found");
}

#[test]
fn spill____more_keys_than_a_window_of_chunks____are_written_in_order_and_found() {
    // 2^23 slots: 128 chunks of 2^16 slots, two windows, written on
    // several threads; blocks cross chunks and windows.
    let tmp = tempfile::tempdir().unwrap();
    let mut store = FpStore::new(23, Some(tmp.path().to_owned()));
    let fps: Vec<u128> = (0..(1u64 << 23) / 4 * 3).map(fp).collect();
    for &f in &fps[..1 << 21] {
        store.insert(f);
    }
    store.between_batches().unwrap();
    for &f in &fps[1 << 21..] {
        store.insert(f);
    }

    store.between_batches().unwrap();

    assert_eq!((store.runs(), store.in_memory_len()), (1, 0));
    let keys = store.runs[0].keys().unwrap();
    assert_eq!(keys.len(), fps.len());
    assert!(keys.windows(2).all(|w| w[0] < w[1]));
    assert!(
        fps.iter()
            .step_by(97)
            .all(|&f| store.seen(f).unwrap() == Seen::Disk)
    );
    assert_eq!(store.seen(fp(u64::MAX)).unwrap(), Seen::No);
}

/// The process's resident memory and its peak, as `/proc` gives them
/// (Linux; empty elsewhere).
fn resident() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .map(|v| v.trim().trim_start_matches(':').trim().to_owned())
            .unwrap_or_default()
    };
    format!("{} (peak {})", field("VmRSS"), field("VmHWM"))
}

/// Not a test of results: times a run's writing and lookups in it, for
/// BASELINE.md (`cargo test --release -p kripke-check -- --ignored
/// timing --nocapture`). `KRIPKE_FPSTORE_BITS` is the table's bits (27:
/// a run of 100 million keys), `KRIPKE_FPSTORE_RUNS` how many runs.
#[test]
#[ignore = "a measurement, minutes long"]
fn spill____timing____is_printed() {
    use rayon::prelude::*;
    use std::time::Instant;
    let var = |name: &str, default: u64| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let bits = u32::try_from(var("KRIPKE_FPSTORE_BITS", 27)).unwrap();
    let runs = var("KRIPKE_FPSTORE_RUNS", 4);
    let dir =
        tempfile::tempdir_in(std::env::var("KRIPKE_FPSTORE_DIR").unwrap_or(".".into())).unwrap();
    let mut store = FpStore::new(bits, Some(dir.path().to_owned()));
    let per_run = (1u64 << bits) / 4 * 3;
    let mut next = 0u64;

    for run in 0..runs {
        // A quarter of the slots first, so that the table is made, then
        // the rest.
        for part in [per_run / 3, per_run - per_run / 3] {
            let started = Instant::now();
            (next..next + part).into_par_iter().for_each(|i| {
                store.insert(fp(i));
            });
            next += part;
            let filled = started.elapsed();
            let before = resident();
            let started = Instant::now();
            store.between_batches().unwrap();
            println!(
                "run {run}: {part} inserted in {filled:.2?}, between_batches {:.2?}, runs {}; \
                 resident before {before}, after {}",
                started.elapsed(),
                store.runs(),
                resident()
            );
        }
    }
    let n = 20_000_000u64;
    for (what, from) in [("on disk", 0), ("new", next)] {
        let started = Instant::now();
        let found = (from..from + n)
            .into_par_iter()
            .filter(|&i| store.seen(fp(i)).unwrap() != Seen::No)
            .count();
        println!(
            "{n} lookups of {what} fingerprints: {:.2?}, {found} found, {} runs",
            started.elapsed(),
            store.runs()
        );
    }
}
