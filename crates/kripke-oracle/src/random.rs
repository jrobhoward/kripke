//! Models made at random, to be compared with TLC (docs/ROADMAP.md, C4 and
//! C7): constant expressions, typed so that most evaluate or with some
//! subexpressions of another kind so that many fail, and small
//! specifications, with or without fairness and temporal properties.
//!
//! Each model is a module and a configuration of its own, made from its
//! seed alone by a generator of this module's (so that a seed gives the
//! same model on every machine and with every version of Rust), and the
//! comparison is `kripke-oracle compare`'s: the verdict, the counts, and a
//! safety counterexample state by state. An expressions module puts its
//! expressions in a state that its invariant rejects, so that both checkers
//! print their values as the counterexample's last state.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::error::OracleError;

/// What a model made at random checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Constant expressions typed so that most evaluate.
    Expressions,
    /// Constant expressions with some subexpressions of another kind.
    IllTyped,
    /// A specification with an invariant.
    Specs,
    /// A specification with fairness and temporal properties.
    Liveness,
    /// A specification over a set of model values, with `SYMMETRY`.
    Symmetry,
    /// Constant expressions with the CommunityModules' operators.
    Community,
    /// A specification of two instances of a module beside it, one with
    /// parameters, with substitutions: actions, invariants and properties
    /// through them, and an instance's operator passed as an argument.
    Instances,
    /// A specification over nested values: a record, a function of
    /// functions and a sequence of records, changed by `EXCEPT` paths,
    /// with a `RECURSIVE` operator and `CASE` in its actions.
    Nested,
}

impl Kind {
    /// The prefix of its modules' names.
    #[must_use]
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Expressions => "RE",
            Self::IllTyped => "RI",
            Self::Specs => "RS",
            Self::Liveness => "RL",
            Self::Symmetry => "RY",
            Self::Community => "RC",
            Self::Instances => "RN",
            Self::Nested => "RX",
        }
    }
}

/// A generator of numbers from a seed (SplitMix64): the same sequence on
/// every machine.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// The generator of `seed`.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x5DEE_CE66_D1CE_4E5B)
    }

    /// The next number.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n`, or 0 when `n` is 0.
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        (self.next_u64() % n as u64) as usize
    }

    /// A number in `lo..=hi`.
    pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1).max(1) as usize) as i64
    }

    /// Whether an event of probability `p` happens.
    pub fn chance(&mut self, p: f64) -> bool {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64) < p
    }

    /// One of `items`.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// The type of an expression: what it is made to evaluate to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Ty {
    Int,
    Bool,
    Str,
    Model,
    Set(Box<Ty>),
    Seq(Box<Ty>),
    Rec(Vec<(&'static str, Ty)>),
    /// A function on `1..2` (`true`) or on `{"a", "b"}`.
    Fcn(bool, Box<Ty>),
}

const STRS: [&str; 5] = ["\"a\"", "\"b\"", "\"c\"", "\"ab\"", "\"\""];
const MODELS: [&str; 3] = ["m1", "m2", "m3"];
const FIELDS: [&str; 3] = ["f", "g", "h"];

/// The expression generator: its numbers, the bound variables in scope
/// with their types, and the chance that a subexpression is of another
/// type than its place asks.
#[derive(Debug)]
struct Gen {
    rng: Rng,
    bound: Vec<(String, Ty)>,
    counter: u32,
    ill: f64,
    /// Whether the CommunityModules' operators are among the forms.
    community: bool,
}

impl Gen {
    fn fresh(&mut self) -> String {
        self.counter += 1;
        format!("v{}", self.counter)
    }

    fn ty(&mut self, depth: u32) -> Ty {
        let kinds = if depth > 0 { 8 } else { 4 };
        match self.rng.below(kinds) {
            0 => Ty::Int,
            1 => Ty::Bool,
            2 => Ty::Str,
            3 => Ty::Model,
            4 => Ty::Set(Box::new(self.ty(depth - 1))),
            5 => Ty::Seq(Box::new(self.ty(depth - 1))),
            6 => {
                let n = 1 + self.rng.below(3);
                let mut fields: Vec<&'static str> = FIELDS.to_vec();
                // The first n of a shuffle, in order.
                for i in (1..fields.len()).rev() {
                    let j = self.rng.below(i + 1);
                    fields.swap(i, j);
                }
                fields.truncate(n);
                fields.sort_unstable();
                Ty::Rec(
                    fields
                        .into_iter()
                        .map(|f| (f, self.ty(depth - 1)))
                        .collect(),
                )
            }
            _ => Ty::Fcn(self.rng.chance(0.5), Box::new(self.ty(depth - 1))),
        }
    }

    fn lit(&mut self, t: &Ty) -> String {
        match t {
            Ty::Int => {
                let i = self.rng.range(-3, 5);
                if i < 0 {
                    format!("({i})")
                } else {
                    i.to_string()
                }
            }
            Ty::Bool => (*self.rng.pick(&["TRUE", "FALSE"])).to_owned(),
            Ty::Str => (*self.rng.pick(&STRS)).to_owned(),
            Ty::Model => (*self.rng.pick(&MODELS)).to_owned(),
            Ty::Set(e) => {
                let n = self.rng.below(4);
                let items: Vec<String> = (0..n).map(|_| self.lit(e)).collect();
                format!("{{{}}}", items.join(", "))
            }
            Ty::Seq(e) => {
                let n = self.rng.below(4);
                let items: Vec<String> = (0..n).map(|_| self.lit(e)).collect();
                format!("<<{}>>", items.join(", "))
            }
            Ty::Rec(fields) => {
                let items: Vec<String> = fields
                    .iter()
                    .map(|(f, ft)| format!("{f} |-> {}", self.lit(ft)))
                    .collect();
                format!("[{}]", items.join(", "))
            }
            Ty::Fcn(ints, r) => {
                let v = self.fresh();
                let body = self.lit(r);
                format!("[{v} \\in {} |-> {body}]", domain(*ints))
            }
        }
    }

    /// An expression of type `t`, of depth at most `d`.
    fn expr(&mut self, t: &Ty, d: u32) -> String {
        if d > 0 && self.ill > 0.0 && self.rng.chance(self.ill) {
            let other = self.ty(1);
            return self.expr(&other, d - 1);
        }
        let vars: Vec<String> = self
            .bound
            .iter()
            .filter(|(_, vt)| vt == t)
            .map(|(v, _)| v.clone())
            .collect();
        if d == 0 || self.rng.chance(0.15) {
            if !vars.is_empty() && self.rng.chance(0.6) {
                return self.rng.pick(&vars).clone();
            }
            return self.lit(t);
        }
        if let Some(e) = self.any_type(t, d) {
            return e;
        }
        if self.community
            && self.rng.chance(0.35)
            && let Some(e) = self.community(t, d)
        {
            return e;
        }
        match t {
            Ty::Int => self.int(d),
            Ty::Bool => self.boolean(d),
            Ty::Set(e) => self.set(t, e, d),
            Ty::Seq(e) => self.seq(t, e, d),
            Ty::Rec(fields) => self.rec(t, fields, d),
            Ty::Fcn(ints, r) => self.fcn(t, *ints, r, d),
            // Strings made by `\o` or `ToString` are ordered by when TLC
            // made them and by their text in kripke (DESIGN.md).
            Ty::Str | Ty::Model => self.lit(t),
        }
    }

    /// The forms of any type, or `None` for the type's own.
    fn any_type(&mut self, t: &Ty, d: u32) -> Option<String> {
        let c = self.rng.next_u64() % 100;
        Some(match c {
            0..=7 => {
                let (b, x, y) = (
                    self.expr(&Ty::Bool, d - 1),
                    self.expr(t, d - 1),
                    self.expr(t, d - 1),
                );
                format!("(IF {b} THEN {x} ELSE {y})")
            }
            8..=11 => {
                // CHOOSE over a set with a witness: the first element in
                // TLC's order that holds.
                let v = self.fresh();
                let s = self.expr(&Ty::Set(Box::new(t.clone())), d - 1);
                self.bound.push((v.clone(), t.clone()));
                let body = self.expr(&Ty::Bool, d - 1);
                self.bound.pop();
                let w = self.lit(t);
                format!("(CHOOSE {v} \\in ({s}) \\cup {{{w}}} : {body} \\/ {v} = {w})")
            }
            12..=14 => {
                let st = self.ty(1);
                let v = self.fresh();
                let value = self.lit(&st);
                self.bound.push((v.clone(), st));
                let body = self.expr(t, d - 1);
                self.bound.pop();
                format!("(LET {v} == {value} IN {body})")
            }
            15..=17 if *t != Ty::Bool => {
                let s = self.expr(&Ty::Seq(Box::new(t.clone())), d - 1);
                let w = self.lit(t);
                format!("(IF {s} = <<>> THEN {w} ELSE Head({s}))")
            }
            18..=20 => {
                let (b1, x, b2, y, z) = (
                    self.expr(&Ty::Bool, d - 1),
                    self.expr(t, d - 1),
                    self.expr(&Ty::Bool, d - 1),
                    self.expr(t, d - 1),
                    self.expr(t, d - 1),
                );
                format!("(CASE {b1} -> {x} [] {b2} -> {y} [] OTHER -> {z})")
            }
            _ => return None,
        })
    }

    /// A form of type `t` from FiniteSetsExt, SequencesExt or Functions,
    /// or `None` for none of `t`.
    fn community(&mut self, t: &Ty, d: u32) -> Option<String> {
        if self.rng.chance(0.4)
            && let Some(e) = self.folds_and_tlc(t, d)
        {
            return Some(e);
        }
        let c = self.rng.below(4);
        Some(match t {
            Ty::Int => {
                let s = self.expr(&Ty::Set(Box::new(Ty::Int)), d - 1);
                let w = self.lit(&Ty::Int);
                match c {
                    0 => format!("Max(({s}) \\cup {{{w}}})"),
                    1 => format!("Min(({s}) \\cup {{{w}}})"),
                    2 => format!("SumSet({s})"),
                    _ => {
                        let ints = self.rng.chance(0.5);
                        let f = self.expr(&Ty::Fcn(ints, Box::new(Ty::Int)), d - 1);
                        format!("SumFunction({f})")
                    }
                }
            }
            Ty::Bool => {
                let et = self.ty(1);
                let seq = Ty::Seq(Box::new(et.clone()));
                match c {
                    0 => format!(
                        "Contains({}, {})",
                        self.expr(&seq, d - 1),
                        self.expr(&et, d - 1)
                    ),
                    1 => format!(
                        "IsPrefix({}, {})",
                        self.expr(&seq, d - 1),
                        self.expr(&seq, d - 1)
                    ),
                    2 => format!(
                        "IsSuffix({}, {})",
                        self.expr(&seq, d - 1),
                        self.expr(&seq, d - 1)
                    ),
                    _ => {
                        let f = Ty::Fcn(self.rng.chance(0.5), Box::new(et));
                        format!("IsInjective({})", self.expr(&f, d - 1))
                    }
                }
            }
            Ty::Set(e) => match c {
                0 => format!("ToSet({})", self.expr(&Ty::Seq(e.clone()), d - 1)),
                1 => format!("SymDiff({}, {})", self.expr(t, d - 1), self.expr(t, d - 1)),
                2 => format!(
                    "FlattenSet({{{}, {}}})",
                    self.expr(t, d - 1),
                    self.expr(t, d - 1)
                ),
                _ => match &**e {
                    Ty::Seq(x) => {
                        let s = self.expr(&Ty::Seq(x.clone()), d - 1);
                        let op = *self.rng.pick(&["Prefixes", "Suffixes"]);
                        format!("{op}({s})")
                    }
                    _ => {
                        let f = Ty::Fcn(self.rng.chance(0.5), e.clone());
                        format!("Range({})", self.expr(&f, d - 1))
                    }
                },
            },
            Ty::Seq(e) => {
                let s = self.expr(t, d - 1);
                match self.rng.below(8) {
                    0 => format!("Reverse({s})"),
                    1 => format!("Remove({s}, {})", self.expr(e, d - 1)),
                    2 => format!("Cons({}, {s})", self.expr(e, d - 1)),
                    3 => format!("InsertAt({s}, 1, {})", self.expr(e, d - 1)),
                    4 => format!("ReplaceAll({s}, {}, {})", self.lit(e), self.lit(e)),
                    5 => format!("FlattenSeq(<<{s}, {}>>)", self.expr(t, d - 1)),
                    6 => format!("(IF {s} = <<>> THEN <<>> ELSE Front({s}))"),
                    _ => format!("SetToSeq({})", self.expr(&Ty::Set(e.clone()), d - 1)),
                }
            }
            _ => return None,
        })
    }

    /// A form of type `t` from the Bags module, over bags made of sets of
    /// integers (`SetToBag(S) (+) SetToBag(T)`), or `None` for none of `t`.
    fn bags(&mut self, t: &Ty, d: u32) -> Option<String> {
        let set = Ty::Set(Box::new(Ty::Int));
        let bag = |g: &mut Self| {
            let (a, b) = (g.expr(&set, d - 1), g.expr(&set, d - 1));
            match g.rng.below(3) {
                0 => format!("SetToBag({a})"),
                1 => format!("(SetToBag({a}) (+) SetToBag({b}))"),
                _ => format!("(SetToBag({a}) (-) SetToBag({b}))"),
            }
        };
        Some(match t {
            Ty::Int => match self.rng.below(2) {
                0 => format!("BagCardinality({})", bag(self)),
                _ => format!("CopiesIn({}, {})", self.lit(&Ty::Int), bag(self)),
            },
            Ty::Bool => match self.rng.below(2) {
                0 => format!("BagIn({}, {})", self.lit(&Ty::Int), bag(self)),
                _ => format!("({} \\sqsubseteq {})", bag(self), bag(self)),
            },
            Ty::Set(e) if **e == Ty::Int => format!("BagToSet({})", bag(self)),
            _ => return None,
        })
    }

    /// A form of type `t` from the folds of FiniteSetsExt and SequencesExt
    /// or from the TLC module (`:>` and `@@`, `ToString`, `SortSeq`), or
    /// `None` for none of `t`. An operator that is not commutative (`-`)
    /// tests the order of the folds.
    fn folds_and_tlc(&mut self, t: &Ty, d: u32) -> Option<String> {
        if self.rng.chance(0.3)
            && let Some(e) = self.bags(t, d)
        {
            return Some(e);
        }
        Some(match t {
            Ty::Int => {
                let op = *self.rng.pick(&["+", "-"]);
                match self.rng.below(3) {
                    0 => {
                        let s = self.expr(&Ty::Set(Box::new(Ty::Int)), d - 1);
                        format!("FoldSet(LAMBDA a, b : a {op} b, 0, {s})")
                    }
                    1 => {
                        let s = self.expr(&Ty::Seq(Box::new(Ty::Int)), d - 1);
                        format!("FoldLeft(LAMBDA a, b : a {op} b, 0, {s})")
                    }
                    _ => {
                        let s = self.expr(&Ty::Seq(Box::new(Ty::Int)), d - 1);
                        format!("FoldSeq(LAMBDA a, b : a {op} b, 0, {s})")
                    }
                }
            }
            // Not of a record or a function, which TLC prints in the order
            // they were made (a record's fields as written, `@@`'s left
            // keys first) until it normalizes them, and kripke normalized
            // (`corpus/tlc-tests.txt`, "An ALIAS record").
            Ty::Str => {
                let mut any = self.ty(1);
                while matches!(any, Ty::Rec(_) | Ty::Fcn(..)) {
                    any = self.ty(1);
                }
                format!("ToString({})", self.expr(&any, d - 1))
            }
            Ty::Seq(e) if **e == Ty::Int => {
                let s = self.expr(t, d - 1);
                let op = *self.rng.pick(&["<", ">"]);
                format!("SortSeq({s}, LAMBDA a, b : a {op} b)")
            }
            // A key of the function's domain, so that its domain stays.
            Ty::Fcn(ints, r) => {
                let f = self.expr(t, d - 1);
                let key = if *ints {
                    self.rng.range(1, 2).to_string()
                } else {
                    (*self.rng.pick(&["\"a\"", "\"b\""])).to_owned()
                };
                let v = self.expr(r, d - 1);
                format!("(({key} :> {v}) @@ {f})")
            }
            _ => return None,
        })
    }

    fn int(&mut self, d: u32) -> String {
        match self.rng.next_u64() % 100 {
            0..=29 => {
                let op = *self.rng.pick(&["+", "-", "*"]);
                format!(
                    "({} {op} {})",
                    self.expr(&Ty::Int, d - 1),
                    self.expr(&Ty::Int, d - 1)
                )
            }
            30..=39 => {
                let op = *self.rng.pick(&["\\div", "%"]);
                format!(
                    "({} {op} {})",
                    self.expr(&Ty::Int, d - 1),
                    self.rng.range(1, 4)
                )
            }
            40..=54 => {
                let st = Ty::Set(Box::new(self.ty(1)));
                format!("Cardinality({})", self.expr(&st, d - 1))
            }
            55..=69 => {
                let st = Ty::Seq(Box::new(self.ty(1)));
                format!("Len({})", self.expr(&st, d - 1))
            }
            70..=74 => format!("({} ^ {})", self.rng.range(1, 3), self.rng.range(0, 3)),
            75..=79 => {
                let (f, m) = (self.fresh(), self.fresh());
                let n = self.rng.range(0, 3);
                format!(
                    "(LET {f}[{m} \\in 0..3] == IF {m} = 0 THEN 1 ELSE {m} * {f}[{m} - 1] IN {f}[{n}])"
                )
            }
            _ => format!("(-{})", self.expr(&Ty::Int, d - 1)),
        }
    }

    fn boolean(&mut self, d: u32) -> String {
        match self.rng.next_u64() % 100 {
            0..=24 => {
                let op = *self.rng.pick(&["/\\", "\\/", "=>", "<=>"]);
                format!(
                    "({} {op} {})",
                    self.expr(&Ty::Bool, d - 1),
                    self.expr(&Ty::Bool, d - 1)
                )
            }
            25..=44 => {
                let ot = self.ty(2);
                let op = *self.rng.pick(&["=", "#"]);
                format!("({} {op} {})", self.expr(&ot, d - 1), self.expr(&ot, d - 1))
            }
            45..=54 => {
                let op = *self.rng.pick(&["<", "<=", ">", ">="]);
                format!(
                    "({} {op} {})",
                    self.expr(&Ty::Int, d - 1),
                    self.expr(&Ty::Int, d - 1)
                )
            }
            55..=69 => {
                let et = self.ty(1);
                let op = *self.rng.pick(&["\\in", "\\notin"]);
                let s = Ty::Set(Box::new(et.clone()));
                format!("({} {op} {})", self.expr(&et, d - 1), self.expr(&s, d - 1))
            }
            70..=77 => {
                let s = Ty::Set(Box::new(self.ty(1)));
                format!(
                    "({} \\subseteq {})",
                    self.expr(&s, d - 1),
                    self.expr(&s, d - 1)
                )
            }
            78..=91 => {
                let et = self.ty(1);
                let s = self.expr(&Ty::Set(Box::new(et.clone())), d - 1);
                let v = self.fresh();
                self.bound.push((v.clone(), et));
                let body = self.expr(&Ty::Bool, d - 1);
                self.bound.pop();
                let q = *self.rng.pick(&["\\A", "\\E"]);
                format!("({q} {v} \\in {s} : {body})")
            }
            _ => format!("(~{})", self.expr(&Ty::Bool, d - 1)),
        }
    }

    fn set(&mut self, t: &Ty, e: &Ty, d: u32) -> String {
        match self.rng.next_u64() % 100 {
            0..=29 => {
                let op = *self.rng.pick(&["\\cup", "\\cap", "\\"]);
                format!("({} {op} {})", self.expr(t, d - 1), self.expr(t, d - 1))
            }
            30..=44 => {
                let v = self.fresh();
                let s = self.expr(t, d - 1);
                self.bound.push((v.clone(), e.clone()));
                let body = self.expr(&Ty::Bool, d - 1);
                self.bound.pop();
                format!("{{{v} \\in {s} : {body}}}")
            }
            45..=59 => {
                let st = self.ty(1);
                let v = self.fresh();
                let s = self.expr(&Ty::Set(Box::new(st.clone())), d - 1);
                self.bound.push((v.clone(), st));
                let body = self.expr(e, d - 1);
                self.bound.pop();
                format!("{{{body} : {v} \\in {s}}}")
            }
            60..=69 => match e {
                Ty::Set(inner) => {
                    format!("(SUBSET ({}))", self.expr(&Ty::Set(inner.clone()), d - 1))
                }
                Ty::Int => format!("(({})..({}))", self.rng.range(-1, 2), self.rng.range(0, 3)),
                Ty::Rec(fields) => {
                    let parts: Vec<String> = fields
                        .iter()
                        .map(|(f, ft)| {
                            format!("{f} : {}", self.expr(&Ty::Set(Box::new(ft.clone())), 1))
                        })
                        .collect();
                    format!("[{}]", parts.join(", "))
                }
                Ty::Fcn(true, r) => {
                    format!(
                        "[(1..{}) -> {}]",
                        self.rng.range(1, 2),
                        self.expr(&Ty::Set(r.clone()), 1)
                    )
                }
                _ => self.lit(t),
            },
            70..=79 => match e {
                Ty::Int | Ty::Str => {
                    let r = self.ty(1);
                    format!(
                        "(DOMAIN ({}))",
                        self.expr(&Ty::Fcn(*e == Ty::Int, Box::new(r)), d - 1)
                    )
                }
                _ => self.lit(t),
            },
            80..=89 => format!(
                "(UNION ({}))",
                self.expr(&Ty::Set(Box::new(t.clone())), d - 1)
            ),
            _ => self.lit(t),
        }
    }

    fn seq(&mut self, t: &Ty, e: &Ty, d: u32) -> String {
        match self.rng.next_u64() % 100 {
            0..=24 => format!("Append({}, {})", self.expr(t, d - 1), self.expr(e, d - 1)),
            25..=44 => format!("({} \\o {})", self.expr(t, d - 1), self.expr(t, d - 1)),
            45..=54 => {
                let s = self.expr(t, d - 1);
                format!("(IF {s} = <<>> THEN <<>> ELSE Tail({s}))")
            }
            55..=64 => {
                let s = self.expr(t, d - 1);
                format!("SubSeq({s}, 1, Len({s}))")
            }
            65..=74 => {
                let v = self.fresh();
                let s = self.expr(t, d - 1);
                self.bound.push((v.clone(), e.clone()));
                let body = self.expr(&Ty::Bool, d - 1);
                self.bound.pop();
                format!("SelectSeq({s}, LAMBDA {v} : {body})")
            }
            75..=84 if *e == Ty::Int => {
                let (a, b) = (self.fresh(), self.fresh());
                format!(
                    "SortSeq({}, LAMBDA {a}, {b} : {a} < {b})",
                    self.expr(t, d - 1)
                )
            }
            _ => self.lit(t),
        }
    }

    fn rec(&mut self, t: &Ty, fields: &[(&'static str, Ty)], d: u32) -> String {
        let (f, ft) = self.rng.pick(fields).clone();
        if self.rng.chance(0.4) {
            return format!(
                "[{} EXCEPT !.{f} = {}]",
                self.expr(t, d - 1),
                self.expr(&ft, d - 1)
            );
        }
        let parts: Vec<String> = fields
            .iter()
            .map(|(n, nt)| format!("{n} |-> {}", self.expr(nt, d - 1)))
            .collect();
        format!("[{}]", parts.join(", "))
    }

    fn fcn(&mut self, t: &Ty, ints: bool, r: &Ty, d: u32) -> String {
        match self.rng.next_u64() % 100 {
            0..=34 => {
                let arg = if ints { "1" } else { "\"a\"" };
                format!(
                    "[{} EXCEPT ![{arg}] = {}]",
                    self.expr(t, d - 1),
                    self.expr(r, d - 1)
                )
            }
            35..=69 => {
                let v = self.fresh();
                let dom = if ints { Ty::Int } else { Ty::Str };
                self.bound.push((v.clone(), dom));
                let body = self.expr(r, d - 1);
                self.bound.pop();
                format!("[{v} \\in {} |-> {body}]", domain(ints))
            }
            _ => self.lit(t),
        }
    }
}

fn domain(ints: bool) -> &'static str {
    if ints { "1..2" } else { "{\"a\", \"b\"}" }
}

/// An expressions module of `n` expressions and its configuration: the
/// expressions are the values of `x` after one step, a step the invariant
/// rejects (`done` then holds); with `only`, that expression alone.
#[must_use]
pub fn expressions(
    name: &str,
    seed: u64,
    n: usize,
    (ill, community): (bool, bool),
    only: Option<usize>,
) -> (String, String) {
    let mut g = Gen {
        rng: Rng::new(seed),
        bound: Vec::new(),
        counter: 0,
        ill: if ill { 0.2 } else { 0.0 },
        community,
    };
    let mut items = Vec::with_capacity(n);
    for _ in 0..n {
        let t = g.ty(2);
        let d = 1 + g.rng.below(4) as u32;
        items.push(g.expr(&t, d));
    }
    // One expression alone, numbered from 0, to find which of a module's
    // differs; the others are made all the same, so it is the one made.
    if let Some(k) = only {
        items = items.into_iter().skip(k).take(1).collect();
    }
    let mut module = format!(
        "---- MODULE {name} ----\n\\* Made at random from seed {seed} (`kripke-oracle random`).\n\
         EXTENDS Integers, Sequences, FiniteSets, TLC{}\nCONSTANTS m1, m2, m3\nVARIABLES x, done\n\
         Init == x = 0 /\\ done = FALSE\nNext == ~done /\\ done' = TRUE /\\ x' = <<\n",
        if community {
            ", FiniteSetsExt, SequencesExt, Functions, Bags"
        } else {
            ""
        }
    );
    for (i, e) in items.iter().enumerate() {
        let sep = if i + 1 < items.len() { "," } else { "" };
        let _ = writeln!(module, "    {e}{sep}");
    }
    module.push_str("  >>\nShown == ~done\n====\n");
    let config =
        "INIT Init\nNEXT Next\nINVARIANT Shown\nCONSTANTS\n  m1 = m1\n  m2 = m2\n  m3 = m3\n"
            .to_owned();
    (module, config)
}

/// The specification generator's state expressions over its variables:
/// `x` in `0..3`, `y` a subset of `0..2`, `f` in `[1..2 -> 0..2]`, `s` a
/// sequence of at most two numbers, `b` a boolean.
#[derive(Debug)]
struct SpecGen {
    rng: Rng,
    counter: u32,
}

impl SpecGen {
    fn fresh(&mut self, p: &str) -> String {
        self.counter += 1;
        format!("{p}{}", self.counter)
    }

    fn int(&mut self, d: u32) -> String {
        let c = self.rng.next_u64() % 100;
        if d == 0 || c < 30 {
            let atoms = ["x", "f[1]", "f[2]", "Len(s)", "Cardinality(y)"];
            if self.rng.chance(0.2) {
                return self.rng.range(0, 3).to_string();
            }
            return (*self.rng.pick(&atoms)).to_owned();
        }
        match c {
            30..=59 => format!("(({} + {}) % 4)", self.int(d - 1), self.int(d - 1)),
            60..=74 => format!(
                "(IF {} THEN {} ELSE {})",
                self.boolean(d - 1),
                self.int(d - 1),
                self.int(d - 1)
            ),
            75..=84 => "(IF s = <<>> THEN 0 ELSE Head(s))".to_owned(),
            _ => {
                let v = self.fresh("v");
                format!("(CHOOSE {v} \\in 0..3 : {v} >= {} % 4)", self.int(d - 1))
            }
        }
    }

    fn boolean(&mut self, d: u32) -> String {
        let c = self.rng.next_u64() % 100;
        if d == 0 || c < 40 {
            return match self.rng.below(7) {
                0 => format!(
                    "x {} {}",
                    self.rng.pick(&["<", "#", "=", ">="]),
                    self.rng.range(0, 3)
                ),
                1 => format!("{} \\in y", self.rng.range(0, 2)),
                2 => "b".to_owned(),
                3 => "~b".to_owned(),
                4 => format!("f[{}] = {}", self.rng.range(1, 2), self.rng.range(0, 2)),
                5 => format!(
                    "Len(s) {} {}",
                    self.rng.pick(&["<", "="]),
                    self.rng.range(0, 2)
                ),
                _ => "y \\subseteq {0, 1}".to_owned(),
            };
        }
        match c {
            40..=69 => {
                let op = *self.rng.pick(&["/\\", "\\/", "=>"]);
                format!("({} {op} {})", self.boolean(d - 1), self.boolean(d - 1))
            }
            70..=79 => {
                let e = self.fresh("e");
                let op = *self.rng.pick(&["<", "="]);
                format!("(\\E {e} \\in y : {e} {op} {})", self.int(d - 1))
            }
            80..=89 => {
                let i = self.fresh("i");
                let op = *self.rng.pick(&["<=", "#"]);
                format!("(\\A {i} \\in 1..2 : f[{i}] {op} {})", self.rng.range(0, 2))
            }
            _ => format!("~({})", self.boolean(d - 1)),
        }
    }

    /// Action `A{i}`, written into `m`: a guard now and then, one to three
    /// variables assigned, the others unchanged.
    fn action(&mut self, m: &mut String, i: usize) {
        let k = 1 + self.rng.below(3);
        let mut vars = VARS.to_vec();
        for j in (1..vars.len()).rev() {
            let r = self.rng.below(j + 1);
            vars.swap(j, r);
        }
        let changed: Vec<&str> = vars[..k].to_vec();
        let _ = writeln!(m, "A{i} ==");
        if self.rng.chance(0.7) {
            let _ = writeln!(m, "    /\\ {}", self.boolean(1));
        }
        for v in VARS.iter().filter(|v| changed.contains(v)) {
            let mut a = self.assign(v);
            if self.rng.chance(0.12) {
                a = format!("({a} \\/ {})", self.assign(v));
            }
            let _ = writeln!(m, "    /\\ {a}");
        }
        let kept: Vec<&str> = VARS
            .iter()
            .copied()
            .filter(|v| !changed.contains(v))
            .collect();
        if !kept.is_empty() {
            let _ = writeln!(m, "    /\\ UNCHANGED <<{}>>", kept.join(", "));
        }
    }

    /// A state constraint, an action constraint and a view, each now and
    /// then, written into the module and its configuration; no view with
    /// `liveness`, where TLC keeps of a state's steps to one view
    /// the first in its table of states (DESIGN.md, "Liveness") and at
    /// times fails rebuilding its counterexample: the draw is made all the
    /// same, so that the models of the seeds stay as they were otherwise.
    fn extras(&mut self, m: &mut String, config: &mut String, liveness: bool) {
        if self.rng.chance(0.25) {
            let _ = writeln!(m, "Con == {}", self.boolean(1));
            config.push_str("CONSTRAINT Con\n");
        }
        if self.rng.chance(0.15) {
            let step = *self.rng.pick(&[
                "x' >= x",
                "Len(s') <= Len(s)",
                "b' = b \\/ x' # x",
                "y \\subseteq y'",
            ]);
            let _ = writeln!(m, "ACon == {step}");
            config.push_str("ACTION_CONSTRAINT ACon\n");
        }
        if self.rng.chance(0.15) {
            let view = *self
                .rng
                .pick(&["<<x, y>>", "<<x, f, s>>", "<<b, s, y>>", "x + Len(s)"]);
            if !liveness {
                let _ = writeln!(m, "View == {view}");
                config.push_str("VIEW View\n");
            }
        }
    }

    /// A primed assignment of `v`, its values kept in its domain.
    fn assign(&mut self, v: &str) -> String {
        match v {
            "x" => match self.rng.below(4) {
                0 => format!("x' = (x + {}) % 4", self.rng.range(1, 3)),
                1 => format!("x' = {} % 4", self.int(1)),
                2 => "x' \\in {(x + 1) % 4, (x + 2) % 4}".to_owned(),
                _ => format!("x' = IF {} THEN (x + 1) % 4 ELSE x", self.boolean(1)),
            },
            "y" => match self.rng.below(5) {
                0 => "y' = y \\cup {x % 3}".to_owned(),
                1 => "y' = y \\ {Cardinality(y) % 3}".to_owned(),
                2 => {
                    let e = self.fresh("e");
                    format!("\\E {e} \\in 0..2 : y' = y \\cup {{{e}}}")
                }
                3 => "y' \\in SUBSET (y \\cup {x % 3})".to_owned(),
                _ => "y' = IF y = {} THEN {0} ELSE {}".to_owned(),
            },
            "f" => match self.rng.below(4) {
                0 => {
                    let i = self.fresh("i");
                    format!("\\E {i} \\in 1..2 : f' = [f EXCEPT ![{i}] = (@ + 1) % 3]")
                }
                1 => "f' = [f EXCEPT ![1] = f[2]]".to_owned(),
                2 => {
                    let i = self.fresh("i");
                    format!("f' = [{i} \\in 1..2 |-> {} % 3]", self.int(1))
                }
                _ => "f' \\in {[f EXCEPT ![2] = 0], f}".to_owned(),
            },
            "s" => match self.rng.below(4) {
                0 => "s' = IF Len(s) < 2 THEN Append(s, x) ELSE Tail(s)".to_owned(),
                1 => "s' = IF s = <<>> THEN <<x>> ELSE <<>>".to_owned(),
                2 => {
                    let e = self.fresh("e");
                    format!(
                        "\\E {e} \\in 0..1 : s' = IF Len(s) < 2 THEN <<{e}>> \\o s ELSE <<{e}>>"
                    )
                }
                _ => "s' = SubSeq(s, 1, Len(s) - 1)".to_owned(),
            },
            _ => match self.rng.below(3) {
                0 => "b' = ~b".to_owned(),
                1 => format!("b' = ({})", self.boolean(1)),
                _ => "b' \\in BOOLEAN".to_owned(),
            },
        }
    }
}

const VARS: [&str; 5] = ["x", "y", "f", "s", "b"];

/// A specification and its configuration: two to four actions over five
/// variables, an invariant that may fail, with `liveness` fairness and one
/// or two temporal properties, and now and then a state constraint, an
/// action constraint or a view.
#[must_use]
pub fn specification(name: &str, seed: u64, liveness: bool) -> (String, String) {
    let mut g = SpecGen {
        rng: Rng::new(seed),
        counter: 0,
    };
    let inits = [
        ["x = 0", "x \\in 0..1", "x \\in {0, 2}"].as_slice(),
        ["y = {}", "y \\in {{}, {1}}", "y = {0}"].as_slice(),
        ["f = [i \\in 1..2 |-> 0]", "f \\in [1..2 -> {0, 1}]"].as_slice(),
        ["s = <<>>", "s \\in {<<>>, <<1>>}"].as_slice(),
        ["b = FALSE", "b \\in BOOLEAN"].as_slice(),
    ];
    let mut m = format!(
        "---- MODULE {name} ----\n\\* Made at random from seed {seed} (`kripke-oracle random`).\n\
         EXTENDS Integers, Sequences, FiniteSets, TLC\nVARIABLES x, y, f, s, b\n\
         vars == <<x, y, f, s, b>>\nInit ==\n"
    );
    for options in inits {
        let _ = writeln!(m, "    /\\ {}", g.rng.pick(options));
    }
    let n = 2 + g.rng.below(3);
    for i in 0..n {
        g.action(&mut m, i);
    }
    let actions: Vec<String> = (0..n).map(|i| format!("A{i}")).collect();
    let mut next = actions.join(" \\/ ");
    if g.rng.chance(0.3) {
        next = format!("\\E kk \\in 1..2 : ({next}) /\\ kk > 0");
    }
    let _ = writeln!(m, "Next == {next}");
    let mut fair = Vec::new();
    if liveness {
        for a in &actions {
            if g.rng.chance(0.3) {
                fair.push(format!("WF_vars({a})"));
            } else if g.rng.chance(0.2) {
                fair.push(format!("SF_vars({a})"));
            }
        }
        if g.rng.chance(0.3) {
            fair.push("WF_vars(Next)".to_owned());
        }
    }
    let spec: String = fair.iter().map(|f| format!(" /\\ {f}")).collect();
    let _ = writeln!(m, "Spec == Init /\\ [][Next]_vars{spec}");
    let mut inv = if !liveness || g.rng.chance(0.3) {
        g.boolean(2)
    } else {
        "TRUE".to_owned()
    };
    // Now and then an action's `ENABLED` in the invariant, drawn apart so
    // that the models of the seeds stay as they were otherwise.
    let mut enabled = Rng::new(seed ^ 0x656e_6162_6c65_6421);
    if enabled.chance(0.3) {
        let a = enabled.below(n);
        let other = *enabled.pick(&["x # 3", "b", "y = {}", "Len(s) < 2"]);
        inv = format!("(ENABLED A{a} \\/ {other}) /\\ ({inv})");
    }
    // Half the invariants hold until a level, so that more violations are
    // found past the initial states, with longer counterexamples.
    let mut deeper = Rng::new(seed ^ 0x6465_6570_6572_2121);
    if deeper.chance(0.5) {
        inv = format!("TLCGet(\"level\") < {} \\/ ({inv})", deeper.range(2, 4));
    }
    let _ = writeln!(m, "Inv == {inv}");
    let mut config = "SPECIFICATION Spec\nINVARIANT Inv\n".to_owned();
    if liveness {
        let k = 1 + g.rng.below(2);
        let mut names = Vec::new();
        // Whether a property goes through a definition with parameters
        // (`PropD0(p, q) == <>(p)`, checked as `PropD0(x > 1, ...)`), where
        // a state predicate stands for a parameter: drawn apart, so that
        // the models of the seeds before it stay as they were.
        let mut through = Rng::new(seed ^ 0x7072_6f70_6465_6673);
        for i in 0..k {
            let (p, q) = (g.boolean(1), g.boolean(1));
            let shape = g.rng.below(5);
            let form = |p: &str, q: &str| match shape {
                0 => format!("<>({p})"),
                1 => format!("[]<>({p})"),
                2 => format!("<>[]({p})"),
                3 => format!("({p}) ~> ({q})"),
                _ => format!("[]({p} => <>({q}))"),
            };
            if through.chance(0.4) {
                let _ = writeln!(m, "PropD{i}(p, q) == {}", form("p", "q"));
                let _ = writeln!(m, "Prop{i} == PropD{i}({p}, {q})");
            } else {
                let _ = writeln!(m, "Prop{i} == {}", form(&p, &q));
            }
            names.push(format!("Prop{i}"));
        }
        let _ = writeln!(config, "PROPERTY {}", names.join(" "));
    }
    if g.rng.chance(if liveness { 0.8 } else { 0.5 }) {
        config.push_str("CHECK_DEADLOCK FALSE\n");
    }
    g.extras(&mut m, &mut config, liveness);
    // Now and then an action property, `[][A]_vars`, checked on each step,
    // drawn apart so that the models of the seeds stay as they were
    // otherwise.
    let mut step = Rng::new(seed ^ 0x6163_7469_6f6e_7321);
    if step.chance(0.3) {
        let a = *step.pick(&[
            "x' >= x \\/ x' = 0",
            "Len(s') <= Len(s) + 1",
            "b' = b \\/ x' # x",
            "y \\subseteq y'",
            "f'[1] >= f[1] \\/ s' # s",
        ]);
        let _ = writeln!(m, "Step == [][{a}]_vars");
        config.push_str("PROPERTY Step\n");
    }
    m.push_str("====\n");
    (m, config)
}

/// A specification over nested values, made from `seed`: a record `r`
/// (`a`, a number, and `b`, a set), a function of functions `g` and a
/// sequence of records `q`, actions that change them by `EXCEPT` paths
/// (`![i][j] = @ + 1`, `!.b = @ \cup {v}`, `![k].n`), a `RECURSIVE`
/// operator and a `CASE`, an invariant that may fail.
#[must_use]
pub fn nested(name: &str, seed: u64) -> (String, String) {
    let mut rng = Rng::new(seed);
    let actions = [
        "\\E i \\in 1..2, j \\in 1..2 : g[i][j] < 2 /\\ g' = [g EXCEPT ![i][j] = @ + 1] /\\ UNCHANGED <<r, q>>",
        "r.a < 2 /\\ r' = [r EXCEPT !.a = @ + 1] /\\ UNCHANGED <<g, q>>",
        "\\E v \\in 1..2 : r' = [r EXCEPT !.b = @ \\cup {v}] /\\ UNCHANGED <<g, q>>",
        "Len(q) < 2 /\\ q' = Append(q, [n |-> r.a, s |-> r.b]) /\\ UNCHANGED <<g, r>>",
        "q # <<>> /\\ q' = [q EXCEPT ![1].n = (@ + 1) % 3] /\\ UNCHANGED <<g, r>>",
        "q # <<>> /\\ q' = Tail(q) /\\ UNCHANGED <<g, r>>",
        "Sum(g[1]) + Sum(g[2]) < 3 /\\ r' = [a |-> Sum(g[1]) % 3, b |-> r.b] /\\ UNCHANGED <<g, q>>",
        "r' = (CASE r.a = 0 -> [r EXCEPT !.a = 1] [] r.b = {} -> [r EXCEPT !.b = {1}] [] OTHER -> r) /\\ UNCHANGED <<g, q>>",
        "\\E k \\in DOMAIN q : q[k].s # {} /\\ q' = [q EXCEPT ![k].s = {}] /\\ UNCHANGED <<g, r>>",
        "g' = [i \\in 1..2 |-> [j \\in 1..2 |-> g[3 - i][j]]] /\\ UNCHANGED <<r, q>>",
    ];
    let mut chosen: Vec<&str> = actions
        .iter()
        .copied()
        .filter(|_| rng.chance(0.5))
        .collect();
    if chosen.is_empty() {
        chosen.push(actions[rng.below(actions.len())]);
    }
    let mut m = format!(
        "---- MODULE {name} ----\n\\* Made at random from seed {seed} (`kripke-oracle random`).\n\
         EXTENDS Integers, Sequences, FiniteSets\nVARIABLES r, g, q\nvars == <<r, g, q>>\n\
         RECURSIVE Sum(_)\n\
         Sum(f) == IF DOMAIN f = {{}} THEN 0 ELSE LET k == CHOOSE k \\in DOMAIN f : TRUE IN f[k] + Sum([i \\in DOMAIN f \\ {{k}} |-> f[i]])\n\
         Init == r = [a |-> 0, b |-> {{}}] /\\ g = [i \\in 1..2 |-> [j \\in 1..2 |-> 0]] /\\ q = <<>>\n"
    );
    for (i, a) in chosen.iter().enumerate() {
        let _ = writeln!(m, "A{i} == {a}");
    }
    let next: Vec<String> = (0..chosen.len()).map(|i| format!("A{i}")).collect();
    let _ = writeln!(m, "Next == {}", next.join(" \\/ "));
    let inv = *rng.pick(&[
        "r.a <= 2",
        "Sum(g[1]) < 3",
        "\\A k \\in DOMAIN q : q[k].n < 2",
        "Cardinality(r.b) < 2",
        "g[1][1] + g[2][2] < 3",
        "Len(q) < 2 \\/ q[1].s = q[2].s",
    ]);
    let _ = writeln!(m, "Spec == Init /\\ [][Next]_vars\nInv == {inv}\n====");
    let mut config = "SPECIFICATION Spec\nINVARIANT Inv\n".to_owned();
    if rng.chance(0.7) {
        config.push_str("CHECK_DEADLOCK FALSE\n");
    }
    (m, config)
}

/// A specification of two instances of module `<name>I`, made from
/// `seed`, and that module: `I`, named or not, and `J(k)`, with
/// substitutions of a constant and both variables; actions of each (one
/// under `\E`), fairness of some, an invariant and properties through
/// them (an instance's operator passed as an argument among them).
/// Returns the module, its configuration and the instantiated module.
#[must_use]
pub fn instances(name: &str, seed: u64) -> (String, String, String) {
    let mut rng = Rng::new(seed);
    let inner = format!(
        "---- MODULE {name}I ----\n\\* Instantiated by {name} (`kripke-oracle random`).\n\
         EXTENDS Integers, FiniteSets\nCONSTANT N\nVARIABLES a, c\n\
         Up == a < N /\\ a' = a + 1 /\\ UNCHANGED c\n\
         Wrap == a = N /\\ a' = 0 /\\ UNCHANGED c\n\
         Add(v) == c' = c \\cup {{v % 3}} /\\ UNCHANGED a\n\
         Drop == c # {{}} /\\ c' = c \\ {{CHOOSE e \\in c : TRUE}} /\\ UNCHANGED a\n\
         Bounded == a <= N\nSmall(k) == Cardinality(c) <= k\n\
         Reach == <>(a = N)\nBack == []<>(a = 0)\nT(e) == e < N\n\
         RECURSIVE Sum(_)\n\
         Sum(S) == IF S = {{}} THEN 0 ELSE LET e == CHOOSE e \\in S : TRUE IN e + Sum(S \\ {{e}})\n\
         ====\n"
    );
    let (n1, n2, k) = (rng.range(2, 4), rng.range(2, 3), rng.range(1, 3));
    // `I` named, or unnamed: its definitions then the module's own.
    let named = rng.chance(0.7);
    let i = |d: &str| {
        if named {
            format!("I!{d}")
        } else {
            d.to_owned()
        }
    };
    let j = |d: &str| format!("J({n2})!{d}");
    let instance = if named {
        format!("I == INSTANCE {name}I WITH N <- {n1}, a <- x, c <- y")
    } else {
        format!("INSTANCE {name}I WITH N <- {n1}, a <- x, c <- y")
    };
    let mut actions = vec![format!("{} /\\ UNCHANGED z", i("Up"))];
    if rng.chance(0.6) {
        actions.push(format!("{} /\\ UNCHANGED z", i("Wrap")));
    }
    if rng.chance(0.6) {
        actions.push(format!("\\E v \\in 0..2 : {} /\\ UNCHANGED z", i("Add(v)")));
    }
    actions.push(format!("{} /\\ UNCHANGED x", j("Up")));
    if rng.chance(0.6) {
        actions.push(format!("{} /\\ UNCHANGED x", j("Wrap")));
    }
    if rng.chance(0.5) {
        actions.push(format!("{} /\\ UNCHANGED x", j("Drop")));
    }
    let next: String = actions.iter().map(|a| format!("\n    \\/ {a}")).collect();
    let mut fair = String::new();
    // Each the action `Next` takes, its other variables unchanged: one
    // leaving a variable of `vars` without a value is TLC's error.
    for (chance, f) in [
        (0.4, format!("WF_vars({} /\\ UNCHANGED z)", i("Up"))),
        (0.3, format!("SF_vars({} /\\ UNCHANGED x)", j("Wrap"))),
        (0.3, format!("WF_vars({} /\\ UNCHANGED x)", j("Up"))),
        (0.05, format!("WF_vars({})", i("Up"))),
    ] {
        if rng.chance(chance) {
            fair.push_str(&format!(" /\\ {f}"));
        }
    }
    let mut inv = match rng.below(4) {
        0 => i("Bounded"),
        1 => format!("{} /\\ {}", i("Bounded"), j(&format!("Small({k})"))),
        2 => format!("{} < {}", i("Sum(y)"), rng.range(2, 6)),
        _ => j(&format!("Small({k})")),
    };
    // Drawn apart, so that the models of the seeds before these forms stay
    // as they were: an instance named in a `LET`, and one substituting an
    // expression for a variable (`a <- x + z`, read in a state predicate).
    let mut aux = Rng::new(seed ^ 0x6c65_7469_6e73_7473);
    if aux.chance(0.3) {
        inv = format!(
            "(LET K == INSTANCE {name}I WITH N <- {}, a <- x, c <- y IN K!Bounded) /\\ ({inv})",
            n1 + aux.range(0, 1)
        );
    }
    if aux.chance(0.3) {
        inv = format!(
            "(LET M == INSTANCE {name}I WITH N <- {}, a <- x + z, c <- y IN M!Bounded) /\\ ({inv})",
            n1 + n2 + aux.range(-1, 0)
        );
    }
    let props = [
        i("Reach"),
        j("Back"),
        // `J(k)!T` is no operator argument SANY takes: `I`'s only.
        format!("Holds({}, x)", i("T")),
        format!("[]({} => <>({}))", i("Bounded"), j("Bounded")),
    ];
    let picked: Vec<usize> = (0..1 + rng.below(2))
        .map(|_| rng.below(props.len()))
        .collect();
    let mut module = format!(
        "---- MODULE {name} ----\n\\* Made at random from seed {seed} (`kripke-oracle random`).\n\
         EXTENDS Integers, FiniteSets\nVARIABLES x, y, z\nvars == <<x, y, z>>\n{instance}\n\
         J(k) == INSTANCE {name}I WITH N <- k, a <- z, c <- y\n\
         Holds(op(_), v) == [](op(v))\n\
         Init == x = 0 /\\ y = {{}} /\\ z = 0\nNext =={next}\n\
         Spec == Init /\\ [][Next]_vars{fair}\nInv == {inv}\n"
    );
    let mut names = Vec::new();
    for (n, &p) in picked.iter().enumerate() {
        let _ = writeln!(module, "Prop{n} == {}", props[p]);
        names.push(format!("Prop{n}"));
    }
    module.push_str("====\n");
    let mut config = format!(
        "SPECIFICATION Spec\nINVARIANT Inv\nPROPERTY {}\n",
        names.join(" ")
    );
    if rng.chance(0.7) {
        config.push_str("CHECK_DEADLOCK FALSE\n");
    }
    (module, config, inner)
}

/// A specification over three processes (model values) with `SYMMETRY`:
/// who holds a token (`owner`, a process or `none`), the processes waiting
/// (`waiting`), and a counter for each (`count`), actions for some process
/// chosen by `\E`, an invariant that may fail, and the processes'
/// permutations as the symmetry.
#[must_use]
pub fn symmetric(name: &str, seed: u64) -> (String, String) {
    let mut rng = Rng::new(seed);
    let mut m = format!(
        "---- MODULE {name} ----\n\\* Made at random from seed {seed} (`kripke-oracle random`).\n\
         EXTENDS Integers, FiniteSets, TLC\nCONSTANTS Procs, none\nVARIABLES owner, waiting, count\n\
         vars == <<owner, waiting, count>>\n\
         Init == owner = none /\\ waiting = {{}} /\\ count = [p \\in Procs |-> 0]\n"
    );
    let guards = [
        "owner = none",
        "owner = p",
        "owner # p",
        "p \\notin waiting",
        "p \\in waiting",
        "count[p] < 2",
        "count[p] = 0",
        "waiting = {}",
        "Cardinality(waiting) < 2",
    ];
    let effects = [
        ("owner", "owner' = p"),
        ("owner", "owner' = none"),
        (
            "owner",
            "owner' = IF waiting = {} THEN none ELSE CHOOSE q \\in waiting : TRUE",
        ),
        ("waiting", "waiting' = waiting \\cup {p}"),
        ("waiting", "waiting' = waiting \\ {p}"),
        ("waiting", "waiting' = {q \\in waiting : count[q] < 2}"),
        ("count", "count' = [count EXCEPT ![p] = (@ + 1) % 3]"),
        (
            "count",
            "count' = [q \\in Procs |-> IF q = p THEN 0 ELSE count[q]]",
        ),
    ];
    let n = 2 + rng.below(3);
    for i in 0..n {
        let mut parts = Vec::new();
        for _ in 0..1 + rng.below(2) {
            parts.push((*rng.pick(&guards)).to_owned());
        }
        let mut changed = Vec::new();
        for _ in 0..1 + rng.below(3) {
            let (v, e) = *rng.pick(&effects);
            if !changed.contains(&v) {
                changed.push(v);
                parts.push(e.to_owned());
            }
        }
        let kept: Vec<&str> = ["owner", "waiting", "count"]
            .into_iter()
            .filter(|v| !changed.contains(v))
            .collect();
        if !kept.is_empty() {
            parts.push(format!("UNCHANGED <<{}>>", kept.join(", ")));
        }
        let body: Vec<String> = parts.iter().map(|p| format!("    /\\ {p}")).collect();
        let _ = writeln!(m, "A{i}(p) ==\n{}", body.join("\n"));
    }
    let actions: Vec<String> = (0..n).map(|i| format!("A{i}(p)")).collect();
    let _ = writeln!(m, "Next == \\E p \\in Procs : {}", actions.join(" \\/ "));
    let inv = *rng.pick(&[
        "owner = none \\/ owner \\notin waiting",
        "Cardinality(waiting) < 3",
        "\\A p \\in Procs : count[p] < 2 \\/ p \\notin waiting",
        "owner # none => count[owner] > 0",
        "TRUE",
    ]);
    let _ = writeln!(m, "Inv == {inv}\nPerms == Permutations(Procs)\n====");
    let mut config = "INIT Init\nNEXT Next\nINVARIANT Inv\nSYMMETRY Perms\nCONSTANTS\n  Procs = {p1, p2, p3}\n  none = none\n".to_owned();
    if rng.chance(0.5) {
        config.push_str("CHECK_DEADLOCK FALSE\n");
    }
    (m, config)
}

/// The models of `kind` for the seeds `first..=last`, written into `out`
/// with their manifest (`random.toml`), its root the environment variable
/// `root_env`, an expressions module with only its expression `only` when
/// given; how many were written.
///
/// # Errors
///
/// [`OracleError::Io`] when a file cannot be written.
pub fn write(
    kind: Kind,
    (first, last): (u64, u64),
    only: Option<usize>,
    out: &Path,
    root_env: &str,
) -> Result<usize, OracleError> {
    fs::create_dir_all(out).map_err(OracleError::io(out))?;
    let mut manifest = format!(
        "# Models made at random (docs/ROADMAP.md, C4 and C7), written by\n\
         # `kripke-oracle random`.\nname = \"random\"\nroot_env = \"{root_env}\"\n"
    );
    let mut n = 0;
    for seed in first..=last {
        let name = format!("{}{seed}", kind.prefix());
        let (module, config) = match kind {
            Kind::Expressions => expressions(&name, seed, 50, (false, false), only),
            Kind::IllTyped => expressions(&name, seed, 4, (true, false), only),
            Kind::Community => expressions(&name, seed, 20, (false, true), only),
            Kind::Specs => specification(&name, seed, false),
            Kind::Liveness => specification(&name, seed, true),
            Kind::Symmetry => symmetric(&name, seed),
            Kind::Nested => nested(&name, seed),
            Kind::Instances => {
                let (module, config, inner) = instances(&name, seed);
                let path = out.join(format!("{name}I.tla"));
                fs::write(&path, inner).map_err(OracleError::io(&path))?;
                (module, config)
            }
        };
        let tla = out.join(format!("{name}.tla"));
        fs::write(&tla, module).map_err(OracleError::io(&tla))?;
        let cfg = out.join(format!("{name}.cfg"));
        fs::write(&cfg, config).map_err(OracleError::io(&cfg))?;
        let _ = write!(
            manifest,
            "\n[[group]]\ndir = \".\"\nspec = \"{name}.tla\"\nconfigs = [\"{name}\"]\n"
        );
        // Liveness checked after the search only, as kripke checks it:
        // TLC's check during the search runs when its timer says, so that
        // where it stops depends on the machine's load.
        if kind == Kind::Liveness {
            manifest.push_str("options = [\"-lncheck\", \"final\"]\n");
        }
        n += 1;
    }
    let path = out.join("random.toml");
    fs::write(&path, manifest).map_err(OracleError::io(&path))?;
    Ok(n)
}

#[cfg(test)]
#[path = "random_tests.rs"]
mod random_tests;
