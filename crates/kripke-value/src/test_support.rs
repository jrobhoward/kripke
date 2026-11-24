//! Values for tests, in an arena each test thread keeps to its end.

#![allow(clippy::unwrap_used)]

use bumpalo::Bump;

use crate::error::ValueError;
use crate::symbol::Symbol;
use crate::value::{Fields, LazySet, Pairs, Value, Values};

thread_local! {
    static ARENA: &'static Bump = Box::leak(Box::new(Bump::new()));
}

/// The test thread's arena.
pub(crate) fn arena() -> &'static Bump {
    ARENA.with(|a| *a)
}

pub(crate) fn vset(items: Vec<Value<'static>>) -> Result<Value<'static>, ValueError> {
    Value::set(Values::from_iter_in(items, arena()))
}

pub(crate) fn vtuple(items: Vec<Value<'static>>) -> Value<'static> {
    Value::tuple(Values::from_iter_in(items, arena()))
}

pub(crate) fn vrecord(fields: Vec<(Symbol, Value<'static>)>) -> Result<Value<'static>, ValueError> {
    Value::record(Fields::from_iter_in(fields, arena()))
}

pub(crate) fn vfunction(
    pairs: Vec<(Value<'static>, Value<'static>)>,
) -> Result<Value<'static>, ValueError> {
    Value::function(Pairs::from_iter_in(pairs, arena()))
}

pub(crate) fn vlazy(set: LazySet<'static>) -> Value<'static> {
    Value::lazy(set, arena())
}
