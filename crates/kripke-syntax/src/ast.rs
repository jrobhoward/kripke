//! The syntax tree the parser builds: modules, their units and
//! expressions, as written (names not yet resolved, levels not yet
//! known).

/// A module.
#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    /// Its name.
    pub name: String,
    /// The modules it extends.
    pub extends: Vec<String>,
    /// Its units, in order.
    pub units: Vec<Unit>,
}

/// One unit of a module.
#[derive(Debug, Clone, PartialEq)]
pub enum Unit {
    /// `CONSTANT(S)`: each name, its arity, and where it is declared
    /// (`F(_, _)` whole).
    Constants(Vec<(String, usize, Span)>),
    /// `VARIABLE(S)`: each name and where it is.
    Variables(Vec<(String, Span)>),
    /// An operator or function definition, `LOCAL` or not.
    Definition(Definition),
    /// `I == INSTANCE M WITH ...` or `INSTANCE M WITH ...`.
    Instance(Instance),
    /// `ASSUME`, `ASSUMPTION` or `AXIOM`, named or not, and where it is
    /// written, from its keyword.
    Assume(Option<String>, Expr, Span),
    /// `THEOREM` and the like, named or not, with the statement when it
    /// is an expression (not `ASSUME ... PROVE`); proofs are skipped.
    Theorem(Option<String>, Option<Expr>),
    /// `USE` or `HIDE`: not parsed yet.
    Proof,
    /// `RECURSIVE F(_), G`: each name, its arity, and where it is declared.
    Recursive(Vec<(String, usize, Span)>),
    /// A module inside this one.
    Module(Module),
    /// A line of dashes between units.
    Separator,
}

/// `Op(p1, ..., pn) == body`, `f[x \in S] == body`, or an infix, prefix
/// or postfix operator's definition (`a ++ b == ...`).
#[derive(Debug, Clone, PartialEq)]
pub struct Definition {
    /// Its name: the operator's symbol for an infix, prefix or postfix one.
    pub name: String,
    /// Its parameters, each with its arity (`F(_)` is 1).
    pub params: Vec<(String, usize)>,
    /// Where each parameter is written (`F(_)` whole).
    pub param_spans: Vec<Span>,
    /// For a function definition, its bounds.
    pub function: Option<Vec<Bound>>,
    /// Its body.
    pub body: Expr,
    /// Declared `LOCAL`.
    pub local: bool,
    /// Named by a `RECURSIVE` statement before it, in its module or `LET`.
    pub recursive: bool,
    /// Where its name is.
    pub line: u32,
    /// Where it is written: from its name (or `LOCAL`) to the end of its
    /// body, as SANY's location of a definition.
    pub span: Span,
}

/// `INSTANCE M WITH a <- e, ...`, named (`I(p) == INSTANCE ...`) or not.
#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    /// The instance's name and parameters, for a named one.
    pub name: Option<(String, Vec<(String, usize)>)>,
    /// The module instantiated.
    pub module: String,
    /// The substitutions: what is substituted, and by what.
    pub substs: Vec<(String, Expr)>,
    /// Where each substitution's target is written.
    pub target_spans: Vec<Span>,
    /// Declared `LOCAL`.
    pub local: bool,
    /// Where it is written, from `LOCAL` or its name.
    pub span: Span,
}

/// The variables a quantifier, `CHOOSE`, set or function constructor
/// binds: names, or a tuple of them, and the set they range over.
#[derive(Debug, Clone, PartialEq)]
pub struct Bound {
    /// The names.
    pub names: Vec<String>,
    /// Where each name is.
    pub spans: Vec<Span>,
    /// Written as a tuple, `<<x, y>> \in S`.
    pub tuple: bool,
    /// The set, absent for an unbounded one (`\A x : P`).
    pub set: Option<Expr>,
}

/// A step of an `EXCEPT` path: `[e]` or `.f`.
#[derive(Debug, Clone, PartialEq)]
pub enum PathStep {
    /// `[e1, ..., en]`.
    Index(Vec<Expr>),
    /// `.f`.
    Field(String),
}

/// Where an expression is written: from its first token's first
/// character to its last token's last, lines and columns from 1, as
/// SANY's locations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    /// The first line.
    pub line: u32,
    /// The first column.
    pub col: u32,
    /// The last line.
    pub end_line: u32,
    /// The last column.
    pub end_col: u32,
}

/// An expression and where it is written.
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    /// What it is.
    pub kind: ExprKind,
    /// Where.
    pub span: Span,
}

/// What an expression is.
#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// A name, possibly applied and qualified through instances
    /// (`I(x)!Op(y)`): each segment's name and arguments.
    Name(Vec<(String, Vec<Expr>)>),
    /// An operator passed as an argument (`ReduceSet(\intersect, ...)`).
    OpArg(&'static str),
    /// A number as written.
    Num(String),
    /// A string.
    Str(String),
    /// `@` in an `EXCEPT`.
    At,
    /// A prefix operator: `~`, `[]`, `ENABLED`, `-`, ..., and where the
    /// operator is written.
    Prefix(&'static str, Span, Box<Expr>),
    /// An infix operator, where it is written, and its operands.
    Infix(&'static str, Span, Box<Expr>, Box<Expr>),
    /// A postfix operator: `'`, `^+`, `^*`, `^#`, and where it is written.
    Postfix(&'static str, Span, Box<Expr>),
    /// A junction list laid out by column: `/\` (true) or `\/` items.
    Junction(bool, Vec<Expr>),
    /// `\A`, `\E`, `\AA` or `\EE` over bounds.
    Quant(&'static str, Vec<Bound>, Box<Expr>),
    /// `CHOOSE x \in S : P`.
    Choose(Box<Bound>, Box<Expr>),
    /// `{a, b}`.
    SetEnum(Vec<Expr>),
    /// `{x \in S : P}`.
    SetFilter(Box<Bound>, Box<Expr>),
    /// `{e : x \in S, ...}`.
    SetMap(Box<Expr>, Vec<Bound>),
    /// `[x \in S |-> e]`.
    Function(Vec<Bound>, Box<Expr>),
    /// `A \X B \X C`: its sets.
    Times(Vec<Expr>),
    /// `[S -> T]`.
    FunctionSet(Box<Expr>, Box<Expr>),
    /// `[a |-> e, ...]`: each field, where its name is, and its value.
    Record(Vec<(String, Span, Expr)>),
    /// `[a : S, ...]`: each field, where its name is, and its set.
    RecordSet(Vec<(String, Span, Expr)>),
    /// `[f EXCEPT ![x] = e, !.a = e]`.
    Except(Box<Expr>, Vec<(Vec<PathStep>, Expr)>),
    /// `f[x, y]`.
    Apply(Box<Expr>, Vec<Expr>),
    /// `r.f`.
    Field(Box<Expr>, String),
    /// `<<a, b>>`.
    Tuple(Vec<Expr>),
    /// `[A]_v` (false) or `<<A>>_v` (true).
    Subscript(bool, Box<Expr>, Box<Expr>),
    /// `WF_v(A)` (false) or `SF_v(A)` (true).
    Fairness(bool, Box<Expr>, Box<Expr>),
    /// `IF c THEN a ELSE b`.
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `CASE p -> e [] ... [] OTHER -> d`.
    Case(Vec<(Expr, Expr)>, Option<Box<Expr>>),
    /// `LET defs IN e`: its definitions and instances, in order.
    Let(Vec<Unit>, Box<Expr>),
    /// `LAMBDA x, y : e`.
    Lambda(Vec<String>, Box<Expr>),
    /// `lbl :: e` or `lbl(p, q) :: e`: the label, its parameters with
    /// where each is, and the expression.
    Label(String, Vec<(String, Span)>, Box<Expr>),
}
