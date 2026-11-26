//! Interned strings, ordered as TLC orders them.
//!
//! TLC compares strings and model values by the position of their text in
//! its intern table (`util.UniqueString.compareTo`): the order in which it
//! first saw each text while reading the configuration, starting up and
//! parsing. A [`Symbol`]'s id is its position in a [`Symbols`] table, and
//! symbols compare by id, so interning texts in TLC's order (DESIGN.md,
//! "TLC's string order, reproduced") before building values makes every comparison TLC's.

use std::collections::HashMap;
use std::sync::Arc;

/// An interned string. Symbols compare by their position in the table,
/// not by their text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Symbol(u32);

impl Symbol {
    /// The symbol at `index` of a table, for tests that build values from
    /// a table interned in a known order.
    #[cfg(test)]
    pub(crate) fn from_index(index: u32) -> Self {
        Self(index)
    }

    /// The symbol's position in its table.
    #[must_use]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A table of interned strings, in the order they were interned.
#[derive(Debug, Clone, Default)]
pub struct Symbols {
    texts: Vec<Arc<str>>,
    ids: HashMap<Arc<str>, Symbol>,
}

impl Symbols {
    /// An empty table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The symbol for `text`, interning it after every symbol so far if it
    /// is new.
    pub fn intern(&mut self, text: &str) -> Symbol {
        if let Some(&s) = self.ids.get(text) {
            return s;
        }
        let symbol = Symbol(u32::try_from(self.texts.len()).unwrap_or(u32::MAX));
        let text: Arc<str> = Arc::from(text);
        self.texts.push(text.clone());
        self.ids.insert(text, symbol);
        symbol
    }

    /// The symbol for `text`, if it has been interned.
    #[must_use]
    pub fn get(&self, text: &str) -> Option<Symbol> {
        self.ids.get(text).copied()
    }

    /// A symbol's text; empty for a symbol of another table.
    #[must_use]
    pub fn text(&self, symbol: Symbol) -> &str {
        self.texts.get(symbol.index()).map_or("", |t| t)
    }

    /// The symbol at `index` of this table, if it holds that many.
    #[must_use]
    pub fn at(&self, index: usize) -> Option<Symbol> {
        (index < self.texts.len()).then(|| Symbol(u32::try_from(index).unwrap_or(u32::MAX)))
    }

    /// How many symbols the table holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.texts.len()
    }

    /// Whether the table is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }
}

/// A model value's type: TLC types a model value whose name is longer than
/// two characters and has `_` second (`A_x` has type `A`); typed model
/// values compare only with model values of their type or untyped ones.
#[must_use]
pub fn model_type(name: &str) -> Option<u8> {
    let bytes = name.as_bytes();
    (name.chars().count() > 2 && bytes.get(1) == Some(&b'_')).then(|| bytes[0])
}

#[cfg(test)]
#[path = "symbol_tests.rs"]
mod symbol_tests;
