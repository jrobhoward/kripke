//! Where values are made: a worker's arena, reset after each state, or a
//! thread's part of an arena shared by threads, for values that outlive a
//! state (DESIGN.md, "Values in arenas").

use bumpalo::Bump;
use bumpalo_herd::Member;

use crate::symbol::Symbol;
use crate::value::{Fcn, Lambda, LazySet, Value};

/// An arena values live in for `'t`: a [`Bump`] or a thread's
/// [`Member`] of a [`bumpalo_herd::Herd`].
pub trait Arena<'t> {
    /// A copy of `items` in the arena.
    fn values(&self, items: &[Value<'t>]) -> &'t [Value<'t>];
    /// A copy of `fields` in the arena.
    fn fields(&self, fields: &[(Symbol, Value<'t>)]) -> &'t [(Symbol, Value<'t>)];
    /// `f` in the arena.
    fn fcn(&self, f: Fcn<'t>) -> &'t Fcn<'t>;
    /// `set` in the arena.
    fn lazy(&self, set: LazySet<'t>) -> &'t LazySet<'t>;
    /// A copy of `text` in the arena.
    fn text(&self, text: &str) -> &'t str;
    /// A function over a set that cannot be listed.
    fn lambda(&self, l: Lambda<'t>) -> &'t Lambda<'t>;
    /// `(argument, value)` pairs.
    fn pairs(&self, pairs: &[(Value<'t>, Value<'t>)]) -> &'t [(Value<'t>, Value<'t>)];
}

impl<'t> Arena<'t> for &'t Bump {
    fn values(&self, items: &[Value<'t>]) -> &'t [Value<'t>] {
        self.alloc_slice_copy(items)
    }

    fn fields(&self, fields: &[(Symbol, Value<'t>)]) -> &'t [(Symbol, Value<'t>)] {
        self.alloc_slice_copy(fields)
    }

    fn fcn(&self, f: Fcn<'t>) -> &'t Fcn<'t> {
        self.alloc(f)
    }

    fn lazy(&self, set: LazySet<'t>) -> &'t LazySet<'t> {
        self.alloc(set)
    }

    fn text(&self, text: &str) -> &'t str {
        self.alloc_str(text)
    }

    fn lambda(&self, l: Lambda<'t>) -> &'t Lambda<'t> {
        self.alloc(l)
    }

    fn pairs(&self, pairs: &[(Value<'t>, Value<'t>)]) -> &'t [(Value<'t>, Value<'t>)] {
        self.alloc_slice_copy(pairs)
    }
}

impl<'t> Arena<'t> for Member<'t> {
    fn values(&self, items: &[Value<'t>]) -> &'t [Value<'t>] {
        self.alloc_slice_copy(items)
    }

    fn fields(&self, fields: &[(Symbol, Value<'t>)]) -> &'t [(Symbol, Value<'t>)] {
        self.alloc_slice_copy(fields)
    }

    fn fcn(&self, f: Fcn<'t>) -> &'t Fcn<'t> {
        self.alloc(f)
    }

    fn lazy(&self, set: LazySet<'t>) -> &'t LazySet<'t> {
        self.alloc(set)
    }

    fn text(&self, text: &str) -> &'t str {
        self.alloc_str(text)
    }

    fn lambda(&self, l: Lambda<'t>) -> &'t Lambda<'t> {
        self.alloc(l)
    }

    fn pairs(&self, pairs: &[(Value<'t>, Value<'t>)]) -> &'t [(Value<'t>, Value<'t>)] {
        self.alloc_slice_copy(pairs)
    }
}
