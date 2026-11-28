//! The order SANY lists a module's constants and variables in, which is
//! the order TLC prints a state's variables in (DESIGN.md).
//!
//! SANY (`tla2sany.semantic.Context`, MIT) keeps a module's symbols in a
//! `java.util.Hashtable` keyed by name, and `ModuleNode` lists the
//! constants and variables in that table's enumeration order, reversed.
//! The order therefore depends on every name in the module's context:
//! the built-in operators it starts with, what `EXTENDS` and `INSTANCE`
//! bring in, and the module's own names, each table position a function
//! of the name's Java `String.hashCode` and of the capacity the table has
//! grown to. This module simulates that table: its puts, its rehashes and
//! its enumeration.

use std::collections::{HashMap, HashSet};

use crate::ast::{Module, Unit};

/// SANY's built-in operators, in `BuiltInOperators.Properties`'s order,
/// the global context every module's context is copied from.
const BUILTINS: &[&str] = &[
    "STRING",
    "FALSE",
    "TRUE",
    "BOOLEAN",
    "=",
    "/=",
    ".",
    "'",
    "\\lnot",
    "\\neg",
    "\\land",
    "\\lor",
    "\\equiv",
    "=>",
    "SUBSET",
    "UNION",
    "DOMAIN",
    "\\subseteq",
    "\\in",
    "\\notin",
    "\\",
    "\\intersect",
    "\\union",
    "\\times",
    "~>",
    "[]",
    "<>",
    "ENABLED",
    "UNCHANGED",
    "\\cdot",
    "-+->",
    "$AngleAct",
    "$BoundedChoose",
    "$BoundedExists",
    "$BoundedForall",
    "$CartesianProd",
    "$Case",
    "$ConjList",
    "$DisjList",
    "$Except",
    "$FcnApply",
    "$FcnConstructor",
    "$IfThenElse",
    "$NonRecursiveFcnSpec",
    "$Pair",
    "$RcdConstructor",
    "$RcdSelect",
    "$RecursiveFcnSpec",
    "$Seq",
    "$SetEnumerate",
    "$SetOfAll",
    "$SetOfFcns",
    "$SetOfRcds",
    "$SF",
    "$SquareAct",
    "$SubsetOf",
    "$TemporalExists",
    "$TemporalForall",
    "$TemporalWhile",
    "$Tuple",
    "$UnboundedChoose",
    "$UnboundedExists",
    "$UnboundedForall",
    "$WF",
    "$Nop",
    "$Qed",
    "$Pfcase",
    "$Have",
    "$Take",
    "$Pick",
    "$Witness",
    "$Suffices",
];

/// What a symbol is, as far as the order needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    BuiltIn,
    Constant,
    Variable,
    /// A user's definition (`OpDefNode` of `UserDefinedOpKind`).
    Def,
    /// A named instance's own name (`ModuleInstanceKind`).
    Instance,
    /// A named theorem or assumption.
    Theorem,
}

#[derive(Debug, Clone)]
struct Sym {
    name: String,
    hash: i32,
    kind: Kind,
    local: bool,
    /// The module whose node this is: where it is written, or the module
    /// whose `INSTANCE` made a node of its own for it.
    origin: String,
    /// Whether that module has constants or variables, which an
    /// `INSTANCE` substitutes: one that has none is imported as the same
    /// node.
    params: bool,
}

/// Java's `String.hashCode`: over UTF-16 code units, `31 * h + c`.
fn java_hash(s: &str) -> i32 {
    s.encode_utf16()
        .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// A `java.util.Hashtable` of default capacity (11, load factor 0.75), as
/// far as its order goes: buckets of symbol indices, each head first.
#[derive(Debug, Clone)]
struct Table {
    buckets: Vec<Vec<usize>>,
    count: usize,
    threshold: usize,
}

impl Table {
    fn new() -> Self {
        Self {
            buckets: vec![Vec::new(); 11],
            count: 0,
            threshold: 8,
        }
    }

    fn index(hash: i32, len: usize) -> usize {
        usize::try_from(hash & 0x7FFF_FFFF).unwrap_or(0) % len
    }

    /// `put` of a key not in the table: `addEntry`.
    fn add(&mut self, hash: i32, id: usize, syms: &[Sym]) {
        if self.count >= self.threshold {
            self.rehash(syms);
        }
        let i = Self::index(hash, self.buckets.len());
        self.buckets[i].insert(0, id);
        self.count += 1;
    }

    /// Twice the capacity and one more, the old buckets moved from the
    /// last, each entry to the head of its new bucket.
    fn rehash(&mut self, syms: &[Sym]) {
        let capacity = self.buckets.len() * 2 + 1;
        // `(int) (newCapacity * 0.75f)`.
        self.threshold = capacity * 3 / 4;
        let mut buckets = vec![Vec::new(); capacity];
        for old in self.buckets.iter().rev() {
            for &id in old {
                let i = Self::index(syms[id].hash, capacity);
                buckets[i].insert(0, id);
            }
        }
        self.buckets = buckets;
    }

    /// `elements()`: the buckets from the last, each from its head.
    fn elements(&self) -> impl Iterator<Item = usize> + '_ {
        self.buckets.iter().rev().flat_map(|b| b.iter().copied())
    }
}

/// A module's context: its symbols in the order they were added (SANY's
/// list of `Pair`s, oldest first) and its hash table.
#[derive(Debug, Clone)]
struct Context {
    syms: Vec<Sym>,
    table: Table,
    names: HashSet<String>,
    /// The module's name.
    module: String,
    /// Whether it has constants or variables, its own or extended.
    params: bool,
}

impl Context {
    /// A copy of the global context: the list in its order, the table
    /// filled from the newest pair (`Context.duplicate`).
    fn global() -> Self {
        let mut ctx = Self {
            syms: Vec::new(),
            table: Table::new(),
            names: HashSet::new(),
            module: String::new(),
            params: false,
        };
        for name in BUILTINS {
            ctx.syms.push(Sym {
                name: (*name).to_owned(),
                hash: java_hash(name),
                kind: Kind::BuiltIn,
                local: false,
                origin: String::new(),
                params: false,
            });
            ctx.names.insert((*name).to_owned());
        }
        for id in (0..ctx.syms.len()).rev() {
            ctx.table.add(ctx.syms[id].hash, id, &ctx.syms);
        }
        ctx
    }

    /// Adds a symbol whose name is not yet bound (`addSymbol`); a bound
    /// name is left as it is.
    /// Adds a node of the module's own.
    fn add(&mut self, name: &str, kind: Kind, local: bool) {
        let (origin, params) = (self.module.clone(), self.params);
        self.put(name, kind, local, origin, params);
    }

    fn put(&mut self, name: &str, kind: Kind, local: bool, origin: String, params: bool) {
        if !self.names.insert(name.to_owned()) {
            return;
        }
        let id = self.syms.len();
        self.syms.push(Sym {
            name: name.to_owned(),
            hash: java_hash(name),
            kind,
            local,
            origin,
            params,
        });
        self.table.add(self.syms[id].hash, id, &self.syms);
    }

    /// `mergeExtendContext`: the other context's symbols that are not
    /// local, oldest first.
    fn merge(&mut self, other: &Self) {
        for s in &other.syms {
            if !s.local {
                self.put(&s.name, s.kind, false, s.origin.clone(), s.params);
            }
        }
    }

    /// The symbols in the table's enumeration order.
    fn enumerated(&self) -> impl Iterator<Item = &Sym> + '_ {
        self.table.elements().map(|id| &self.syms[id])
    }
}

/// A module's constants and variables in SANY's order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Declarations {
    /// The constants.
    pub constants: Vec<String>,
    /// The variables.
    pub variables: Vec<String>,
    /// The module's own definitions, and those its `INSTANCE`s bring in
    /// (`I!Op` for a named one), in the order SANY lists them.
    pub definitions: Vec<String>,
    /// Every definition visible in the module, `EXTENDS`'s and `LOCAL`
    /// ones included, in the order SANY lists a module's definitions
    /// (`ModuleNode.getOpDefs`: the order they entered its context).
    pub visible: Vec<String>,
}

/// The definitions an `INSTANCE` of `module` brings, by their names in
/// `module`, in SANY's order: its context's enumeration
/// (`Context.getByClass`), those not local.
pub(crate) fn instanced(
    module: &Module,
    load: &mut dyn FnMut(&str) -> Option<Module>,
) -> Vec<String> {
    let mut done = HashMap::new();
    let ctx = context(module, load, &mut done, &mut Vec::new());
    ctx.enumerated()
        .filter(|s| !s.local && s.kind == Kind::Def)
        .map(|s| s.name.clone())
        .collect()
}

/// The constants and variables visible in `module` (its own and those
/// `EXTENDS` brings in), in the order SANY lists them. `load` gives the
/// module of a name `EXTENDS` or `INSTANCE` refers to; a module it does
/// not give adds nothing.
pub fn declarations(module: &Module, load: &mut dyn FnMut(&str) -> Option<Module>) -> Declarations {
    let mut done = HashMap::new();
    let ctx = context(module, load, &mut done, &mut Vec::new());
    let pick = |kind: Kind| -> Vec<String> {
        let mut out: Vec<String> = ctx
            .enumerated()
            .filter(|s| s.kind == kind)
            .map(|s| s.name.clone())
            .collect();
        out.reverse();
        out
    };
    Declarations {
        constants: pick(Kind::Constant),
        variables: pick(Kind::Variable),
        definitions: ctx
            .syms
            .iter()
            .filter(|s| s.origin == module.name && s.kind == Kind::Def)
            .map(|s| s.name.clone())
            .collect(),
        visible: ctx
            .syms
            .iter()
            .filter(|s| s.kind == Kind::Def)
            .map(|s| s.name.clone())
            .collect(),
    }
}

/// The context of `module`, those of the modules it uses kept in `done`.
fn context(
    module: &Module,
    load: &mut dyn FnMut(&str) -> Option<Module>,
    done: &mut HashMap<String, Context>,
    open: &mut Vec<String>,
) -> Context {
    context_from(Context::global(), module, load, done, open)
}

/// The context of `module` starting from `ctx`: the global context's
/// copy, or for a module written inside another an empty one (SANY's
/// `Generator` pushes `new Context(...)` for it).
fn context_from(
    mut ctx: Context,
    module: &Module,
    load: &mut dyn FnMut(&str) -> Option<Module>,
    done: &mut HashMap<String, Context>,
    open: &mut Vec<String>,
) -> Context {
    ctx.module.clone_from(&module.name);
    open.push(module.name.clone());
    for name in &module.extends {
        if let Some(other) = used(name, load, done, open) {
            ctx.merge(&other);
        }
    }
    ctx.params = ctx
        .syms
        .iter()
        .any(|s| matches!(s.kind, Kind::Constant | Kind::Variable))
        || module.units.iter().any(|u| match u {
            Unit::Constants(v) => !v.is_empty(),
            Unit::Variables(v) => !v.is_empty(),
            _ => false,
        });
    for unit in &module.units {
        match unit {
            Unit::Constants(cs) => {
                for (name, _, _) in cs {
                    ctx.add(name, Kind::Constant, false);
                }
            }
            Unit::Variables(vs) => {
                for (name, _) in vs {
                    ctx.add(name, Kind::Variable, false);
                }
            }
            Unit::Recursive(rs) => {
                for (name, _, _) in rs {
                    ctx.add(name, Kind::Def, false);
                }
            }
            Unit::Definition(d) => ctx.add(&d.name, Kind::Def, d.local),
            Unit::Assume(Some(name), _, _) | Unit::Theorem(Some(name), _) => {
                ctx.add(name, Kind::Theorem, false);
            }
            Unit::Instance(inst) => {
                let Some(other) = used(&inst.module, load, done, open) else {
                    continue;
                };
                let defs: Vec<Sym> = other
                    .enumerated()
                    .filter(|s| !s.local && matches!(s.kind, Kind::Def | Kind::Instance))
                    .cloned()
                    .collect();
                let theorems: Vec<Sym> = other
                    .enumerated()
                    .filter(|s| !s.local && s.kind == Kind::Theorem)
                    .cloned()
                    .collect();
                match &inst.name {
                    None => {
                        // A node of its own when `LOCAL` or substituted
                        // into; the instanced node otherwise.
                        for s in defs
                            .iter()
                            .chain(&theorems)
                            .filter(|s| s.kind != Kind::Instance)
                        {
                            if inst.local || s.params {
                                ctx.add(&s.name, s.kind, inst.local);
                            } else {
                                ctx.put(&s.name, s.kind, false, s.origin.clone(), s.params);
                            }
                        }
                    }
                    Some((name, _)) => {
                        for s in &defs {
                            ctx.add(&format!("{name}!{}", s.name), Kind::Def, inst.local);
                        }
                        for s in &theorems {
                            ctx.add(&format!("{name}!{}", s.name), Kind::Theorem, inst.local);
                        }
                        ctx.add(name, Kind::Instance, inst.local);
                    }
                }
            }
            Unit::Module(inner) => {
                let empty = Context {
                    syms: Vec::new(),
                    table: Table::new(),
                    names: HashSet::new(),
                    module: String::new(),
                    params: false,
                };
                let inner_ctx = context_from(empty, inner, load, done, open);
                done.insert(inner.name.clone(), inner_ctx);
            }
            Unit::Proof | Unit::Separator | Unit::Assume(None, _, _) | Unit::Theorem(None, _) => {}
        }
    }
    open.pop();
    ctx
}

/// The context of the module named `name`, made once.
fn used(
    name: &str,
    load: &mut dyn FnMut(&str) -> Option<Module>,
    done: &mut HashMap<String, Context>,
    open: &mut Vec<String>,
) -> Option<Context> {
    if let Some(ctx) = done.get(name) {
        return Some(ctx.clone());
    }
    if open.iter().any(|m| m == name) {
        return None;
    }
    let module = load(name)?;
    let ctx = context(&module, load, done, open);
    done.insert(name.to_owned(), ctx.clone());
    Some(ctx)
}

#[cfg(test)]
#[path = "context_tests.rs"]
mod context_tests;
