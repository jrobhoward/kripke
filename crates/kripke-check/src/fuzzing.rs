//! Entry points for `fuzz/`'s `run_files` target, compiled only under
//! cargo-fuzz's `--cfg fuzzing`: what kripke reads back from a run's
//! directory, as a file past its digest could give it.

use crate::liveness::read_graph;
use crate::queue::Block;
use crate::search::chain;
use crate::tracelog::{ENTRY, TraceLog, decode};

/// A block of the queue, as a checkpoint's states file and the queue's
/// file on disk hold one.
pub fn block(bytes: &[u8]) {
    let mut input = bytes;
    let _ = Block::read(&mut input);
}

/// A behavior graph, as a checkpoint's `graph-N.bin` holds one after its
/// header.
pub fn graph(bytes: &[u8]) {
    let _ = read_graph(bytes);
}

/// The trace log's entries, as `log.bin` holds them, then the chain from
/// the last ones back to an initial state: none may go round for ever.
pub fn log(bytes: &[u8]) {
    let mut log = TraceLog::new(None, 1 << 16);
    for entry in bytes.chunks_exact(ENTRY) {
        let Ok(entry) = <&[u8; ENTRY]>::try_from(entry) else {
            return;
        };
        let (fp, parent) = decode(entry);
        if log.push(fp, parent).is_err() {
            return;
        }
    }
    let n = log.len();
    for back in 0..n.min(64) {
        let _ = chain(&log, Some(n - 1 - back));
    }
}
