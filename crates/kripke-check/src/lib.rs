//! The state-space search.
//!
//! Breadth-first search over the reachable states ([`check`]), in TLC's
//! order, with TLC's verdicts and counts and a counterexample rebuilt from
//! a log of fingerprints and parents. Fingerprints are 128-bit
//! ([`Fingerprinter`]), reduced by `SYMMETRY`, on several workers, with
//! the set of seen states and the trace log on disk past memory, and
//! checkpoints. Random simulation (`-simulate`), and liveness after the
//! search (DESIGN.md, "Liveness").

#![forbid(unsafe_code)]

pub mod checkpoint;
mod dump;
mod eliasfano;
mod error;
mod fingerprint;
mod fpstore;
#[cfg(fuzzing)]
#[doc(hidden)]
pub mod fuzzing;
mod liveness;
mod queue;
pub mod report;
mod search;
mod tableau;
mod tracelog;

pub use checkpoint::Checkpointing;
pub use dump::{DotOptions, DumpOptions};
pub use error::{CheckError, ConfigError, StoreError, SymmetryError, TemporalError, Unsupported};
pub use fingerprint::{Fingerprint, Fingerprinter};
pub use fpstore::{FPMEM, table_bits};
pub use queue::QUEUE_MEM;
pub use search::{
    BATCH, ErrorIn, Event, LassoEnd, Options, Outcome, Progress, Shown, SimProgress, Simulate,
    Simulation, Spilled, Step, Verdict, check,
};
pub use tracelog::LOG_MEM;
