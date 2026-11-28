//! Arbitrary bytes as what kripke reads back from a run's directory past
//! the files' digests (a checkpoint's states and behavior graph, the
//! queue's blocks, the trace log): the first byte picks the reader. None
//! may panic, and following the log's parents back must end.

#![no_main]

use kripke_check::fuzzing::{block, graph, log};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&which, bytes)) = data.split_first() else {
        return;
    };
    match which % 3 {
        0 => block(bytes),
        1 => graph(bytes),
        _ => log(bytes),
    }
});
