//! Constant subexpressions evaluated once, as TLC does (its
//! `processConstants`): a set written out in an invariant
//! (`pc[i] \in {"e2", "e3"}`), a set of functions (`[Procs -> Nat]`), a sum
//! of constants. Without it each is built, and a set sorted, at every
//! evaluation: on `MCBoulanger` that was a good part of the invariants'
//! time (BASELINE.md, "MCBoulanger, profiled").
//!
//! An expression is kept when it has operands and is made only of
//! literals, declared constants, definitions of constant level and the
//! built-in operators of values (sets, tuples, records, logic, bounded
//! quantifiers and `CHOOSE`, application), and is closed: it names no
//! variable, no bound variable or parameter but those it binds itself, no
//! definition of a `LET` (which may use the parameters around it), nothing
//! an `INSTANCE` substitutes, no operator passed as an argument, no
//! function written over its domain (one over a set that cannot be listed
//! is applied without being made, from the expression), and nothing that
//! prints, reads the run's state or draws at random (the standard modules
//! past `Naturals`, `Integers`, `Reals`, `Sequences`, `FiniteSets` and
//! `Bags`, and whatever uses them). An expression's own level is not
//! trusted for this: SANY's export gives 0 to nodes it has not checked.
//! The largest such expressions are found once, when the model is made,
//! by their place in memory, which the specification's tree keeps for the
//! model's life; each one's value is kept at its first evaluation, an
//! error or a set kept as a filter evaluated again at each use.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::OnceLock;

use kripke_ir::{Arg, BuiltIn, DeclId, DefId, Expr, ExprKind, Level, OpRef, ParamId, Spec};
use kripke_value::Value;

/// A hasher of an expression's address.
#[derive(Default)]
pub(crate) struct AddrHasher(u64);

impl Hasher for AddrHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    fn write_usize(&mut self, n: usize) {
        self.0 = mix(n);
    }
}

/// An address's bits spread: its low ones are the alignment's zeros.
fn mix(n: usize) -> u64 {
    let h = (n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^ (h >> 32)
}

/// Bits of the filter asked before the table: a miss, nearly every
/// expression's, is then one read of a few kilobytes all threads share.
const FILTER_BITS: usize = 1 << 16;

/// The expressions kept, by address, each with its value once evaluated.
pub(crate) struct Folded {
    filter: Box<[u64]>,
    slots: HashMap<usize, OnceLock<Value<'static>>, BuildHasherDefault<AddrHasher>>,
}

impl std::fmt::Debug for Folded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Folded")
            .field("expressions", &self.slots.len())
            .finish_non_exhaustive()
    }
}

fn address(e: &Expr) -> usize {
    std::ptr::from_ref(e) as usize
}

impl Folded {
    /// Nothing kept.
    pub(crate) fn none() -> Self {
        Self {
            filter: vec![0; FILTER_BITS / 64].into_boxed_slice(),
            slots: HashMap::default(),
        }
    }

    /// The expressions of `spec` to keep. `skip` says which definitions'
    /// bodies are not looked at (those of a module an `INSTANCE`
    /// substitutes into mean something else under each instance),
    /// `usable` which definitions a kept expression may apply, and
    /// `named` which declarations it may name: the constants, but one
    /// replaced by a definition that is not usable.
    pub(crate) fn of(
        spec: &Spec,
        skip: &dyn Fn(DefId) -> bool,
        usable: &dyn Fn(DefId) -> bool,
        named: &dyn Fn(DeclId) -> bool,
    ) -> Self {
        let may = May {
            apply: usable,
            name: named,
        };
        let mut found = Vec::new();
        for (i, def) in spec.defs.iter().enumerate() {
            if skip(DefId::new(i)) {
                continue;
            }
            let mut inside = Vec::new();
            let _ = summary(&def.body, &may, &mut inside);
            found.append(&mut inside);
        }
        let mut folded = Self::none();
        for e in found {
            let at = address(e);
            let bit = (mix(at) as usize) % FILTER_BITS;
            folded.filter[bit / 64] |= 1 << (bit % 64);
            folded.slots.insert(at, OnceLock::new());
        }
        folded
    }

    /// How many expressions are kept.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }

    /// Where `e`'s value is kept, if it is one of them.
    pub(crate) fn slot(&self, e: &Expr) -> Option<&OnceLock<Value<'static>>> {
        let at = address(e);
        let bit = (mix(at) as usize) % FILTER_BITS;
        if self.filter[bit / 64] & (1 << (bit % 64)) == 0 {
            return None;
        }
        self.slots.get(&at)
    }
}

/// What a kept expression may use.
struct May<'a> {
    /// The definitions it may apply.
    apply: &'a dyn Fn(DefId) -> bool,
    /// The declarations it may name: constants.
    name: &'a dyn Fn(DeclId) -> bool,
}

/// Whether a kept expression may use built-in `b`: an operator of values,
/// evaluated the same wherever it is. Not the temporal and action
/// operators, nor a function written over its domain.
fn of_values(b: BuiltIn) -> bool {
    use BuiltIn::{
        And, Boolean, BoundedChoose, BoundedExists, BoundedForall, Cap, CartesianProd, Case,
        ConjList, Cup, DisjList, Domain, Eq, Equiv, Except, False, FcnApply, IfThenElse, Implies,
        In, Neq, Not, NotIn, Or, Pair, RcdConstructor, RcdSelect, Seq, SetEnumerate, SetMinus,
        SetOfAll, SetOfFcns, SetOfRcds, String, Subset, SubsetEq, SubsetOf, True, Tuple, Union,
    };
    matches!(
        b,
        False
            | True
            | Boolean
            | String
            | Not
            | Union
            | Subset
            | Domain
            | In
            | NotIn
            | SetMinus
            | Cup
            | Cap
            | SubsetEq
            | Implies
            | Equiv
            | Eq
            | Neq
            | And
            | Or
            | ConjList
            | DisjList
            | CartesianProd
            | BoundedChoose
            | BoundedExists
            | BoundedForall
            | SetOfAll
            | SubsetOf
            | SetEnumerate
            | Tuple
            | SetOfRcds
            | RcdConstructor
            | RcdSelect
            | SetOfFcns
            | FcnApply
            | IfThenElse
            | Except
            | Case
            | Pair
            | Seq
    )
}

/// What an expression's subtree says of keeping it or an expression
/// around it.
struct Summary {
    /// Something in it is evaluated at each use whatever its level.
    never: bool,
    /// The parameters it names and does not bind.
    free: Vec<ParamId>,
}

impl Summary {
    fn clean() -> Self {
        Self {
            never: false,
            free: Vec::new(),
        }
    }

    fn never() -> Self {
        Self {
            never: true,
            free: Vec::new(),
        }
    }

    fn add(&mut self, other: Self) {
        self.never |= other.never;
        for p in other.free {
            if !self.free.contains(&p) {
                self.free.push(p);
            }
        }
    }
}

/// `e`'s summary; into `kept`, the largest expressions of its subtree to
/// keep: `e` alone when it is one.
fn summary<'e>(e: &'e Expr, may: &May<'_>, kept: &mut Vec<&'e Expr>) -> Summary {
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Str(_) => Summary::clean(),
        ExprKind::Decimal { .. } | ExprKind::At { .. } => Summary::never(),
        // Under an instance's substitutions: not looked into.
        ExprKind::SubstIn { .. } => Summary::never(),
        ExprKind::Label { params, body, .. } => {
            let mut s = summary(body, may, kept);
            s.never |= !params.is_empty();
            s
        }
        // A `LET` is not kept whole (its definitions are looked at as
        // every definition is); what is inside its body may be.
        ExprKind::Let { body, .. } => {
            let _ = summary(body, may, kept);
            Summary::never()
        }
        ExprKind::Apply { op, args, bounds } => {
            let before = kept.len();
            // A `$Pair`, `$Seq` or subexpression name groups operands for
            // the operator around it, which reads them itself: not a
            // value to keep, though what is around it may be.
            let groups = matches!(op, OpRef::BuiltIn(BuiltIn::Pair | BuiltIn::Seq));
            let mut s = match op {
                OpRef::BuiltIn(b) if of_values(*b) => Summary::clean(),
                OpRef::Decl(d) if (may.name)(*d) => Summary::clean(),
                OpRef::Def(d) if (may.apply)(*d) => Summary::clean(),
                OpRef::BuiltIn(_) | OpRef::Decl(_) | OpRef::Def(_) => Summary::never(),
                OpRef::Param(p) => Summary {
                    never: false,
                    free: vec![*p],
                },
            };
            for arg in args {
                match arg {
                    Arg::Expr(x) => s.add(summary(x, may, kept)),
                    Arg::Op { .. } => s.never = true,
                }
            }
            for bound in bounds {
                if let Some(domain) = &bound.domain {
                    s.add(summary(domain, may, kept));
                }
            }
            for bound in bounds {
                s.free.retain(|p| !bound.params.contains(p));
            }
            let closed = !s.never && s.free.is_empty();
            if closed
                && !groups
                && e.level == Some(Level::Constant)
                && !(args.is_empty() && bounds.is_empty())
            {
                kept.truncate(before);
                kept.push(e);
            }
            s
        }
    }
}

#[cfg(test)]
#[path = "fold_tests.rs"]
mod fold_tests;
