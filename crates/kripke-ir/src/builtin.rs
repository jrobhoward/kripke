//! The operators built into TLA+, as SANY names them.
//!
//! Operators defined in the standard modules (`+`, `Len`, `Cardinality`)
//! are not here: they are definitions of those modules, which the
//! evaluator recognizes by module and name.

/// A built-in operator. The comment on each is the syntax it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BuiltIn {
    /// `FALSE`
    False,
    /// `TRUE`
    True,
    /// `BOOLEAN`
    Boolean,
    /// `STRING`
    String,
    /// `~ e`
    Not,
    /// `UNION S`
    Union,
    /// `SUBSET S`
    Subset,
    /// `DOMAIN f`
    Domain,
    /// `ENABLED A`
    Enabled,
    /// `UNCHANGED e`
    Unchanged,
    /// `[] F`
    Always,
    /// `<> F`
    Eventually,
    /// `e'`
    Prime,
    /// `x \in S`
    In,
    /// `x \notin S`
    NotIn,
    /// `S \ T`
    SetMinus,
    /// `S \union T`
    Cup,
    /// `S \intersect T`
    Cap,
    /// `S \subseteq T`
    SubsetEq,
    /// `P => Q`
    Implies,
    /// `P <=> Q`
    Equiv,
    /// `a = b`
    Eq,
    /// `a /= b`
    Neq,
    /// `P /\ Q`
    And,
    /// `P \/ Q`
    Or,
    /// `P ~> Q`
    LeadsTo,
    /// `A \cdot B`
    Cdot,
    /// `F -+-> G`
    PlusArrow,
    /// A vertically aligned conjunction list.
    ConjList,
    /// A vertically aligned disjunction list.
    DisjList,
    /// `S \X T \X U`
    CartesianProd,
    /// `WF_v(A)`: the subscript is the first operand.
    WeakFair,
    /// `SF_v(A)`: the subscript is the first operand.
    StrongFair,
    /// `[A]_v`: the action is the first operand.
    SquareAct,
    /// `<<A>>_v`: the action is the first operand.
    AngleAct,
    /// `CHOOSE x \in S : P`
    BoundedChoose,
    /// `CHOOSE x : P`
    UnboundedChoose,
    /// `\E x \in S : P`
    BoundedExists,
    /// `\A x \in S : P`
    BoundedForall,
    /// `\E x : P`
    UnboundedExists,
    /// `\A x : P`
    UnboundedForall,
    /// `\EE x : F`
    TemporalExists,
    /// `\AA x : F`
    TemporalForall,
    /// `{e : x \in S}`
    SetOfAll,
    /// `{x \in S : P}`
    SubsetOf,
    /// `{a, b, c}`
    SetEnumerate,
    /// `<<a, b, c>>`
    Tuple,
    /// `[f1 : S, f2 : T]`, operands are `$Pair`s of a field name and a set.
    SetOfRcds,
    /// `[f1 |-> e1, f2 |-> e2]`, operands are `$Pair`s.
    RcdConstructor,
    /// `r.f`: the field is a string operand.
    RcdSelect,
    /// `[S -> T]`
    SetOfFcns,
    /// `[x \in S |-> e]`
    FcnConstructor,
    /// `f[x \in S] == e`, as the body of a definition.
    NonRecursiveFcnSpec,
    /// `f[x \in S] == ... f[...] ...`: the function's own name is an
    /// unbound symbol before the bounds.
    RecursiveFcnSpec,
    /// `f[x]`, or `f[x, y]` with the arguments as a tuple.
    FcnApply,
    /// `IF P THEN a ELSE b`
    IfThenElse,
    /// `[f EXCEPT ![a][b] = e, ...]`: the function, then a `$Pair` per
    /// update of a `$Seq` path and a value.
    Except,
    /// `CASE p1 -> e1 [] ... [] OTHER -> e`: `$Pair`s; `OTHER`'s guard is
    /// the string `"$Other"`.
    Case,
    /// A subexpression name (`Op!<<!>>!1!@`).
    Nop,
    /// Groups two operands (in `$Case`, `$SetOfRcds`, `$RcdConstructor`,
    /// `$Except`).
    Pair,
    /// An `EXCEPT` update path.
    Seq,
}

/// SANY's names, in the order of its XML schema's list.
const NAMES: &[(&str, BuiltIn)] = &[
    ("FALSE", BuiltIn::False),
    ("TRUE", BuiltIn::True),
    ("BOOLEAN", BuiltIn::Boolean),
    ("STRING", BuiltIn::String),
    ("\\lnot", BuiltIn::Not),
    ("UNION", BuiltIn::Union),
    ("SUBSET", BuiltIn::Subset),
    ("DOMAIN", BuiltIn::Domain),
    ("ENABLED", BuiltIn::Enabled),
    ("UNCHANGED", BuiltIn::Unchanged),
    ("[]", BuiltIn::Always),
    ("<>", BuiltIn::Eventually),
    ("'", BuiltIn::Prime),
    ("\\in", BuiltIn::In),
    ("\\notin", BuiltIn::NotIn),
    ("\\", BuiltIn::SetMinus),
    ("\\union", BuiltIn::Cup),
    ("\\intersect", BuiltIn::Cap),
    ("\\subseteq", BuiltIn::SubsetEq),
    ("=>", BuiltIn::Implies),
    ("\\equiv", BuiltIn::Equiv),
    ("=", BuiltIn::Eq),
    ("/=", BuiltIn::Neq),
    ("\\land", BuiltIn::And),
    ("\\lor", BuiltIn::Or),
    ("~>", BuiltIn::LeadsTo),
    ("\\cdot", BuiltIn::Cdot),
    ("-+->", BuiltIn::PlusArrow),
    ("$ConjList", BuiltIn::ConjList),
    ("$DisjList", BuiltIn::DisjList),
    ("$CartesianProd", BuiltIn::CartesianProd),
    ("$WF", BuiltIn::WeakFair),
    ("$SF", BuiltIn::StrongFair),
    ("$SquareAct", BuiltIn::SquareAct),
    ("$AngleAct", BuiltIn::AngleAct),
    ("$BoundedChoose", BuiltIn::BoundedChoose),
    ("$UnboundedChoose", BuiltIn::UnboundedChoose),
    ("$BoundedExists", BuiltIn::BoundedExists),
    ("$BoundedForall", BuiltIn::BoundedForall),
    ("$UnboundedExists", BuiltIn::UnboundedExists),
    ("$UnboundedForall", BuiltIn::UnboundedForall),
    ("$TemporalExists", BuiltIn::TemporalExists),
    ("$TemporalForall", BuiltIn::TemporalForall),
    ("$SetOfAll", BuiltIn::SetOfAll),
    ("$SubsetOf", BuiltIn::SubsetOf),
    ("$SetEnumerate", BuiltIn::SetEnumerate),
    ("$Tuple", BuiltIn::Tuple),
    ("$SetOfRcds", BuiltIn::SetOfRcds),
    ("$RcdConstructor", BuiltIn::RcdConstructor),
    ("$RcdSelect", BuiltIn::RcdSelect),
    ("$SetOfFcns", BuiltIn::SetOfFcns),
    ("$FcnConstructor", BuiltIn::FcnConstructor),
    ("$NonRecursiveFcnSpec", BuiltIn::NonRecursiveFcnSpec),
    ("$RecursiveFcnSpec", BuiltIn::RecursiveFcnSpec),
    ("$FcnApply", BuiltIn::FcnApply),
    ("$IfThenElse", BuiltIn::IfThenElse),
    ("$Except", BuiltIn::Except),
    ("$Case", BuiltIn::Case),
    ("$Nop", BuiltIn::Nop),
    ("$Pair", BuiltIn::Pair),
    ("$Seq", BuiltIn::Seq),
];

impl BuiltIn {
    /// The operator SANY names `name`. Proof-step operators (`$Pick`,
    /// `$Qed`, ...) are not built-ins here: proofs are skipped.
    #[must_use]
    pub fn from_sany_name(name: &str) -> Option<Self> {
        NAMES.iter().find(|(n, _)| *n == name).map(|(_, b)| *b)
    }

    /// SANY's name for the operator.
    #[must_use]
    pub fn sany_name(self) -> &'static str {
        NAMES
            .iter()
            .find(|(_, b)| *b == self)
            .map_or("?", |(n, _)| n)
    }
}

#[cfg(test)]
#[path = "builtin_tests.rs"]
mod builtin_tests;
