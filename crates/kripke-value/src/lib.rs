//! TLA+ values: booleans, integers, strings, model values, sets,
//! functions, records, tuples and sequences, and the lazily enumerated
//! sets (intervals, `SUBSET S`, `[S -> T]`, `[f : S]`, `S \X T`, `Nat`,
//! `Int`, `STRING`).
//!
//! Equality and ordering follow TLC's ([`tlc_cmp`], [`tlc_eq`]), since
//! TLC's ordering decides what `CHOOSE` returns and the order in which
//! sets are enumerated, and so the states a model reaches: strings and
//! model values compare by their [`Symbol`]'s place in a [`Symbols`]
//! table, which the front end fills in TLC's intern order (DESIGN.md,
//! "TLC's string order, reproduced").
//! Comparisons TLC refuses (`1 = "a"`) are errors here too. Constructors
//! normalize, so that equal values share one representation, and
//! [`encode`] gives the canonical bytes a fingerprint hashes, independent
//! of the intern order.

#![forbid(unsafe_code)]

mod arena;
mod display;
mod encode;
mod error;
mod order;
mod permute;
pub mod pprint;
mod set;
pub mod snapshot;
mod symbol;
#[cfg(test)]
mod test_support;
mod value;

pub use arena::Arena;
pub use bumpalo::Bump;
pub use bumpalo_herd::{Herd, Member};
pub use display::Shown;
pub use encode::encode;
pub use error::ValueError;
pub use order::{Blame, tlc_cmp, tlc_eq, tlc_eq_blaming, tlc_equals, tlc_equals_blaming, try_sort};
pub use permute::permute;
pub use set::{
    MAX_ELEMENTS, Refused, cardinality, contains, contains_blaming, elements,
    elements_in_tlc_order, for_each_combination,
};
pub use symbol::{Symbol, Symbols, model_type};
pub use value::{
    BOOLEAN, Fcn, Fields, FilterTest, Lambda, LambdaBody, LazySet, Pairs, PairsIter, Value, Values,
};
