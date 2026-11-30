//! Runs other model checkers on the same models and compares their results
//! with kripke's.
//!
//! TLC is the reference; the other checkers listed in docs/REFERENCES.md
//! give second opinions where TLC's behavior looks accidental. A corpus
//! manifest ([`manifest`]) names the models; an [`Oracle`] is a command
//! line whose output is TLC's ([`tlc_output`]); each run is recorded
//! ([`Record`]) under the oracle's build, the options and the hashes of
//! the inputs, so a slow TLC run is made once and compared many times
//! ([`compare()`]), its counterexample too, read again from the run's
//! output ([`trace`]). Oracles run as separate processes; none is linked.

#![forbid(unsafe_code)]

pub mod cache;
pub mod compare;
mod error;
pub mod examples;
mod glob;
mod hash;
pub mod manifest;
pub mod oracle;
pub mod outcome;
pub mod random;
pub mod run;
pub mod tlc_output;
pub mod trace;
pub mod variants;

pub use cache::{Cache, Record};
pub use compare::{Comparison, Difference, compare, exact_trace, with_traces};
pub use error::OracleError;
pub use examples::{Expected, ExpectedResult};
pub use manifest::{Corpus, Model, load};
pub use oracle::Oracle;
pub use outcome::{Outcome, Verdict};
