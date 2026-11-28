//! Errors of value operations: the comparisons TLC refuses, sets it cannot
//! enumerate, and sets too large to enumerate.

use thiserror::Error;

/// A value operation that TLC would report as an error.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum ValueError {
    /// Values of kinds TLC does not compare or test for equality (an
    /// integer and a string, a set and a function, model values of
    /// different types).
    #[error("attempted to compare {left} with {right}")]
    Incomparable {
        /// The left value's kind.
        left: &'static str,
        /// The right value's kind.
        right: &'static str,
    },
    /// A value tested for membership in a set whose elements are of
    /// another kind (`"a" \in Nat`, `1 \in SUBSET S`, `1 \in [S -> T]`),
    /// which TLC's `member` refuses rather than answering false.
    #[error("attempted to check if a value of kind {element} is an element of {set}")]
    NotMember {
        /// The value's kind.
        element: &'static str,
        /// The set, as TLC names it or by its form.
        set: &'static str,
    },
    /// A set that cannot be enumerated (`Nat`, `Int`, `STRING`, or a set
    /// built from one).
    #[error("cannot enumerate the infinite set {0}")]
    Infinite(&'static str),
    /// A set with more elements than TLC enumerates (its integers are
    /// 32-bit).
    #[error("set too large to enumerate: {0} elements")]
    TooLarge(u64),
    /// A record with a field given twice.
    #[error("record field given twice")]
    DuplicateField,
    /// A function with a domain element given twice.
    #[error("function argument given twice")]
    DuplicateArgument,
    /// A set filter's predicate failed to evaluate; the evaluator's
    /// message.
    #[error("{0}")]
    Filter(String),
    /// A set filter over an infinite set, kept beyond the evaluation that
    /// made it, which alone can test its predicate.
    #[error("a set filter over an infinite set, kept beyond the evaluation that made it")]
    Unkept,
    /// A function over an infinite set, kept beyond the evaluation that
    /// made it, which alone can apply its body.
    #[error("a function over an infinite set, kept beyond the evaluation that made it")]
    UnkeptFunction,
    /// `kSubset(k, S)` listed or counted with `k` outside `0..n`, `n`
    /// the size of `S`, in the words of TLC's Java override.
    #[error("k={k} and n={n}")]
    KSubset {
        /// The size asked for.
        k: i32,
        /// The size of the set.
        n: u64,
    },
    /// Bytes that are not a value written by [`crate::snapshot::write()`].
    #[error("not a value written by kripke: {0}")]
    Snapshot(&'static str),
}
