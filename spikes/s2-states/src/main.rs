//! Spike S2: how small can queued states be (ROADMAP S2, DESIGN.md
//! "States in the queue are small")?
//!
//! `s2-states SPEC.xml CONFIG.cfg N`: a breadth-first search of the model
//! for its first N distinct states, in the order a queue holds them, then
//! each encoding's bytes a state and its encode and decode rates on one
//! thread.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Instant;

use kripke_check::Fingerprinter;
use kripke_eval::{Model, State};
use kripke_value::{Value, encode, snapshot};

const BLOCK: usize = 1024;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let xml = std::fs::read_to_string(&args[0]).unwrap();
    let config = kripke_cfg::read(std::path::Path::new(&args[1])).unwrap();
    let n: usize = args[2].parse().unwrap();
    let model = Model::new(kripke_sany::from_xml(&xml).unwrap(), &config).unwrap();
    let states = explore(&model, &config, n);
    let vars = model.variables().len();
    println!("{} states of {vars} variables, from {}\n", states.len(), args[1]);
    println!("| Encoding | Bytes a state | Encode, M states/s | Decode, M states/s | Notes |");
    println!("| --- | --- | --- | --- | --- |");

    canonical(&model, &states);
    let snaps = snapshots(&model, &states);
    for level in [1, 3, 9] {
        zstd_blocks(&format!("snapshot, zstd {level}, blocks of {BLOCK}"), &snaps, level, &model, vars, false);
    }
    collapse(&model, &states);
}

fn explore(model: &Model, config: &kripke_cfg::Config, n: usize) -> Vec<State> {
    let behavior = model.behavior(config).unwrap();
    let next = behavior.next.unwrap();
    let fps = Fingerprinter::new(0, Vec::new());
    let mut seen = HashSet::new();
    let mut queue = VecDeque::new();
    let mut out = Vec::new();
    model
        .init_states(&behavior.init, &mut |s| {
            if seen.insert(fps.of(model, &s).unwrap()) {
                queue.push_back(s.clone());
                out.push(s);
            }
            Ok(())
        })
        .unwrap();
    let t = Instant::now();
    while let Some(s) = queue.pop_front() {
        if out.len() >= n {
            break;
        }
        model
            .next_states(next, &s, &mut |t| {
                if out.len() < n && seen.insert(fps.of(model, &t).unwrap()) {
                    queue.push_back(t.clone());
                    out.push(t);
                }
                Ok(())
            })
            .unwrap();
    }
    eprintln!("explored in {:.1} s", t.elapsed().as_secs_f64());
    out
}

fn row(name: &str, bytes: usize, states: usize, enc: f64, dec: Option<f64>, notes: &str) {
    let dec = dec.map_or_else(|| "".to_owned(), |d| format!("{:.2}", states as f64 / d / 1e6));
    println!(
        "| {name} | {:.1} | {:.2} | {dec} | {notes} |",
        bytes as f64 / states as f64,
        states as f64 / enc / 1e6
    );
}

/// The fingerprint's input: the canonical encoding, by text. For
/// reference; it cannot be read back.
fn canonical(model: &Model, states: &[State]) {
    let t = Instant::now();
    let mut total = 0;
    let mut buf = Vec::new();
    for s in states {
        for v in s.iter() {
            buf.clear();
            encode(v, model.symbols(), &mut buf).unwrap();
            total += buf.len();
        }
    }
    row("canonical (fingerprints'), by text", total, states.len(), t.elapsed().as_secs_f64(), None, "not decodable");
}

/// The checkpoint format: each state's variables, by symbol.
fn snapshots(model: &Model, states: &[State]) -> Vec<Vec<u8>> {
    let t = Instant::now();
    let snaps: Vec<Vec<u8>> = states
        .iter()
        .map(|s| {
            let mut out = Vec::new();
            for v in s.iter() {
                snapshot::write(v, &mut out);
            }
            out
        })
        .collect();
    let enc = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let vars = model.variables().len();
    for b in &snaps {
        let mut input = b.as_slice();
        let s: Vec<Value> = (0..vars).map(|_| snapshot::read(&mut input, model.symbols()).unwrap()).collect();
        std::hint::black_box(s);
    }
    let dec = t.elapsed().as_secs_f64();
    let bytes: usize = snaps.iter().map(Vec::len).sum();
    row("snapshot (K4's checkpoints)", bytes, states.len(), enc, Some(dec), "values decoded share nothing");
    snaps
}

/// `items` concatenated in blocks of `BLOCK` and compressed: a spilled
/// queue is written and read in order. Decoding includes reading the
/// states back, from snapshots or from collapse indices.
fn zstd_blocks(name: &str, items: &[Vec<u8>], level: i32, model: &Model, vars: usize, indices: bool) -> usize {
    let t = Instant::now();
    let blocks: Vec<Vec<u8>> = items
        .chunks(BLOCK)
        .map(|chunk| zstd::bulk::compress(&chunk.concat(), level).unwrap())
        .collect();
    let enc = t.elapsed().as_secs_f64();
    let t = Instant::now();
    for (b, chunk) in blocks.iter().zip(items.chunks(BLOCK)) {
        let raw: usize = chunk.iter().map(Vec::len).sum();
        let plain = zstd::bulk::decompress(b, raw).unwrap();
        if !indices {
            let mut input = plain.as_slice();
            while !input.is_empty() {
                let s: Vec<Value> = (0..vars).map(|_| snapshot::read(&mut input, model.symbols()).unwrap()).collect();
                std::hint::black_box(s);
            }
        } else {
            std::hint::black_box(plain);
        }
    }
    let dec = t.elapsed().as_secs_f64();
    let bytes: usize = blocks.iter().map(Vec::len).sum();
    let note = if indices { "decode: decompression only" } else { "" };
    row(name, bytes, items.len(), enc, Some(dec), note);
    bytes
}

/// Collapse compression: each variable's distinct values in a table, a
/// state as each variable's index in its table (LEB128). The tables stay
/// in memory; values read back are shared from them.
fn collapse(model: &Model, states: &[State]) {
    let vars = model.variables().len();
    let mut ids: Vec<HashMap<Vec<u8>, u32>> = vec![HashMap::new(); vars];
    let mut tables: Vec<Vec<Value>> = vec![Vec::new(); vars];
    let t = Instant::now();
    let mut key = Vec::new();
    let rows: Vec<Vec<u8>> = states
        .iter()
        .map(|s| {
            let mut out = Vec::new();
            for (i, v) in s.iter().enumerate() {
                key.clear();
                snapshot::write(v, &mut key);
                let next = tables[i].len() as u32;
                let id = *ids[i].entry(key.clone()).or_insert_with(|| {
                    tables[i].push(v.clone());
                    next
                });
                snapshot::write_len(id as usize, &mut out);
            }
            out
        })
        .collect();
    let enc = t.elapsed().as_secs_f64();
    let t = Instant::now();
    for r in &rows {
        let mut input = r.as_slice();
        let s: Vec<Value> = (0..vars).map(|i| tables[i][snapshot::read_len(&mut input).unwrap()].clone()).collect();
        std::hint::black_box(s);
    }
    let dec = t.elapsed().as_secs_f64();
    let bytes: usize = rows.iter().map(Vec::len).sum();
    let table_bytes: usize = ids.iter().flat_map(|m| m.keys()).map(Vec::len).sum();
    let distinct: usize = tables.iter().map(Vec::len).sum();
    row(
        "collapse: an index a variable",
        bytes,
        states.len(),
        enc,
        Some(dec),
        &format!("tables: {distinct} values, {:.1} MB as snapshots; decoded values shared", table_bytes as f64 / 1e6),
    );
    for level in [1, 3] {
        zstd_blocks(&format!("collapse, zstd {level}, blocks of {BLOCK}"), &rows, level, model, vars, true);
    }
    println!("\nDistinct values a variable (of {} states):\n", states.len());
    let names: Vec<String> = model
        .variables()
        .iter()
        .map(|&d| model.spec().decl(d).name.clone())
        .collect();
    let mut per: Vec<(usize, &String, usize)> = tables
        .iter()
        .zip(&names)
        .zip(&ids)
        .map(|((t, n), m)| (t.len(), n, m.keys().map(Vec::len).sum::<usize>()))
        .collect();
    per.sort_by(|a, b| b.0.cmp(&a.0));
    println!("| Variable | Distinct values | Snapshot bytes of them |");
    println!("| --- | --- | --- |");
    for (count, name, b) in per {
        println!("| `{name}` | {count} | {b} |");
    }
}
