//! Errors of evaluation.

use std::fmt;

use kripke_ir::Loc;
use kripke_value::ValueError;
use thiserror::Error;

/// TLC's message of a state not completely specified.
fn not_specified(which: &str, state: &[(String, Option<String>)]) -> String {
    if which == "Initial" {
        return format!(
            "current state is not a legal state\nWhile working on the initial state:\n{}",
            partial_state(state)
        );
    }
    let missing: Vec<&str> = state
        .iter()
        .filter(|(_, v)| v.is_none())
        .map(|(name, _)| name.as_str())
        .collect();
    let (noun, verb) = if missing.len() == 1 {
        ("variable", "is")
    } else {
        ("variables", "are")
    };
    format!(
        "Successor state is not completely specified by the next-state action. The following {noun} {verb} not defined: {}.",
        missing.join(", ")
    )
}

/// A state as TLC prints it, a variable without a value as `null`: `/\ x
/// = 1` per variable, or `x = 1` for a state of one variable.
#[must_use]
pub fn partial_state(state: &[(String, Option<String>)]) -> String {
    let shown = |(name, value): &(String, Option<String>)| {
        format!("{name} = {}", value.as_deref().unwrap_or("null"))
    };
    if let [one] = state {
        return shown(one);
    }
    state
        .iter()
        .map(|v| format!("/\\ {}", shown(v)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where an error happened, if known, for messages.
fn at(loc: &Option<Loc>) -> String {
    loc.as_ref().map_or_else(String::new, |l| format!(" ({l})"))
}

/// An evaluation error's message and place: on the next line where TLC's
/// own message ends in it ([`Raised::EvaluatorAt`]), otherwise in
/// parentheses, kripke's addition (TLC gives the place only in its nested
/// positions).
fn placed(message: &str, loc: &Option<Loc>, by: Raised) -> String {
    match (by, loc) {
        (Raised::EvaluatorAt, Some(l)) => format!("{message}\n{l}"),
        _ => format!("{message}{}", at(loc)),
    }
}

/// TLC's report of a variable read before it has a value.
fn unassigned(variable: &str, loc: Option<&Loc>) -> String {
    let mut out =
        format!("In evaluation, the identifier {variable} is either undefined or not an operator.");
    if let Some(l) = loc {
        out.push_str(&format!("\n{l}"));
    }
    out
}

/// TLC's report of a Java exception, which is how it reports an error of
/// its evaluator ([`Raised::Evaluator`]) in the next-state action or a
/// successor's constraints, before the error's message.
pub const JAVA_EXCEPTION: &str = "TLC threw an unexpected exception.\n\
     This was probably caused by an error in the spec or model.\n\
     See the User Output or TLC Console for clues to what happened.\n\
     The exception was a java.lang.RuntimeException\n: ";

/// Which part of TLC raises an evaluation error, which decides how TLC
/// reports it (probed on TLC 2026.02.28).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Raised {
    /// A standard module's operator (`Head`, `\div`, `Len`, overflow,
    /// `Assert`; TLC's `EvalException`), and kripke's own errors: reported
    /// as they are wherever they happen.
    Operator,
    /// TLC's evaluator (its `Assert.fail`, a Java `RuntimeException`): a
    /// function applied outside its domain, `EXCEPT` of a non-function. In
    /// the next-state action and a successor's constraints TLC reports it
    /// as a Java exception ([`JAVA_EXCEPTION`]); at an initial state's
    /// invariant or constraint, followed by the state.
    Evaluator,
    /// As [`Raised::Evaluator`], with the place on the message's last line
    /// in TLC's words: `CHOOSE` with no element, an `IF` whose condition
    /// is no boolean, `CASE` with no true guard, `DOMAIN` or application
    /// of a non-function, a missing field.
    EvaluatorAt,
}

/// Why a standard module's operator fails on its arguments: reported as
/// [`EvalError::Eval`] where it was applied, in these words.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub(crate) enum StdError {
    /// A value of another kind where an integer is needed.
    #[error("expected an integer, found a {0}")]
    NotInteger(&'static str),
    /// A value of another kind where a sequence is needed.
    #[error("expected a sequence, found a {0}")]
    NotSequence(&'static str),
    /// A result past TLC's 32-bit integers, of the operator named.
    #[error("integer overflow in {0} (TLC's integers are 32-bit)")]
    Overflow(&'static str),
    /// `a + b`, `a - b`, `a * b` or `a ^ b` past TLC's 32-bit integers,
    /// as TLC words it (`2147483647+1`).
    #[error("Overflow when computing {0}")]
    OverflowOf(String),
    /// An operand of `<`, `>`, `<=` or `>=` that is not an integer (shown).
    #[error("The {which} argument of {op} should be an integer, but instead it is:\n{shown}")]
    ComparedNotInteger {
        /// `first` or `second`.
        which: &'static str,
        /// The operator, as TLC spells it.
        op: &'static str,
        /// The value, as TLC prints it.
        shown: String,
    },
    /// `Len`, `Head` or `Tail` of a value that is not a sequence (shown).
    #[error("The argument of {op} should be a sequence, but instead it is:\n{shown}")]
    ArgumentNotSequence {
        /// The operator.
        op: &'static str,
        /// The value, as TLC prints it.
        shown: String,
    },
    /// `Append(s, v)` or `s \o t` with `s` not a sequence (shown).
    #[error("Evaluating an expression of the form {form} when s is not a sequence:\n{shown}")]
    FormNotSequence {
        /// The form: `Append(s, v)` or `s \o t`.
        form: &'static str,
        /// The value, as TLC prints it.
        shown: String,
    },
    /// A length or cardinality past TLC's 32-bit integers.
    #[error("length past TLC's 32-bit integers")]
    LengthOverflow,
    /// `0^0`.
    #[error("0^0 is undefined.")]
    ZeroToZero,
    /// A negative exponent.
    #[error("The second argument of ^ should be a natural number, but instead it is:\n{0}")]
    NegativeExponent(i32),
    /// `x % y` with `y` not positive.
    #[error("The second argument of % should be a positive number, but instead it is:\n{0}")]
    ModNotPositive(i32),
    /// `x \div 0`.
    #[error("The second argument of \\div is 0.")]
    DivisionByZero,
    /// `Head(<<>>)`.
    #[error("Attempted to apply Head to the empty sequence.")]
    HeadOfEmpty,
    /// `Tail(<<>>)`.
    #[error("Attempted to apply Tail to the empty sequence.")]
    TailOfEmpty,
    /// `SubSeq(s, m, n)` with `m` or `n` outside `s`'s domain, as TLC
    /// words it.
    #[error(
        "The {which} argument of SubSeq must be in the domain of its first argument:\n{shown}\n, but instead it is\n{index}"
    )]
    SubSeq {
        /// `second` or `third`.
        which: &'static str,
        /// The sequence, as TLC prints it.
        shown: String,
        /// The index outside it.
        index: i32,
    },
    /// `Cardinality` of a set that cannot be counted, or of another kind
    /// of value (shown), as TLC words it.
    #[error("Attempted to compute cardinality of the value\n{0}")]
    Cardinality(String),
    /// `Cardinality` of a set whose counting fails on its parts: TLC's
    /// words, raised as its evaluator's.
    #[error("Attempted to compute cardinality of the value\n{0}")]
    CardinalityFailed(String),
    /// `IsFiniteSet` of a value that is no set, as TLC's override words it:
    /// its kind and the value shown.
    #[error("Attempted to check if the {0} {1} is a finite set.")]
    IsFiniteSetOf(&'static str, String),
    /// `@@` of values that are not functions.
    #[error("@@ of values that are not functions")]
    MergeNotFunctions,
    /// An operator applied to fewer arguments than it takes.
    #[error("missing argument")]
    MissingArgument,
    /// An operator that takes an operator or the evaluator's state, given
    /// here by mistake.
    #[error("internal: operator needs the evaluator")]
    NeedsEvaluator,
    /// A value that cannot be compared, made or listed.
    #[error("{0}")]
    Value(#[from] ValueError),
}

impl StdError {
    /// How TLC raises it: an operator's Java override failing on a value
    /// of another class (TLC's cast fails, reported as a Java exception)
    /// and a value's error as its evaluator's, the others as the module's
    /// own error (probed against TLC 2026.02.28 in the next-state action,
    /// where the exit statuses differ, 75 and 255).
    pub(crate) fn raised(&self) -> Raised {
        match self {
            Self::NotInteger(_)
            | Self::IsFiniteSetOf(..)
            | Self::CardinalityFailed(_)
            | Self::Value(_) => Raised::Evaluator,
            _ => Raised::Operator,
        }
    }
}

/// A configuration that does not fit the specification, found while
/// binding it.
#[derive(Debug, Clone, PartialEq, Error)]
#[non_exhaustive]
pub enum BindError {
    /// A constant entry's module (`[M]`) that the specification does not
    /// have.
    #[error("line {line}: [{module}]: no module {module}")]
    NoModule {
        /// The configuration's line.
        line: u32,
        /// The module's name.
        module: String,
    },
    /// A replacement (`c <- d`) naming no definition.
    #[error("line {line}: {name} <- {with}: no definition {with}")]
    NoReplacement {
        /// The configuration's line.
        line: u32,
        /// The name replaced.
        name: String,
        /// The name it is replaced with.
        with: String,
    },
    /// A declared constant replaced by a definition that is no constant
    /// (it reads a variable), in TLC's words; TLC adds what failed when it
    /// evaluated the definition.
    #[error("The configuration file substitutes constant {name} with non-constant {with}")]
    NotConstant {
        /// The constant replaced.
        name: String,
        /// The definition it is replaced with.
        with: String,
    },
    /// A name the specification has neither as a constant nor as a
    /// definition, in TLC's words.
    #[error(
        "line {line}: In the configuration file, the identifier {name} does not appear in the specification."
    )]
    NotInSpecification {
        /// The configuration's line.
        line: u32,
        /// The name.
        name: String,
    },
    /// A replacement by a constant that is given no value.
    #[error("line {line}: the constant {name} is not assigned a value by the configuration")]
    ReplacedByUnassigned {
        /// The configuration's line.
        line: u32,
        /// The constant.
        name: String,
    },
    /// A constant of the specification given no value.
    #[error("the constant parameter {0} is not assigned a value by the configuration")]
    Unassigned(String),
    /// A value written in the configuration that is no value (`{1, "a"}`).
    #[error("line {line}: {name}: {why}")]
    Value {
        /// The configuration's line.
        line: u32,
        /// The name it is given to.
        name: String,
        /// Why it is no value.
        why: ValueError,
    },
    /// A name in the configuration's behavior with no definition, in
    /// TLC's words.
    #[error(
        "The {kind} {name} specified in the configuration file\nis not defined in the \
         specification."
    )]
    NoDefinition {
        /// TLC's word for what the configuration names there: "name" for a
        /// `SPECIFICATION`, "initial predicate", "next state action".
        kind: &'static str,
        /// The name.
        name: String,
    },
    /// Neither a `SPECIFICATION` nor an `INIT`, in TLC's words.
    #[error("The configuration file did not specify the initial state predicate.")]
    NoInit,
}

/// An error TLC would report while binding the configuration or
/// evaluating the specification. It is a result, never a panic.
#[derive(Debug, Clone, PartialEq, Error)]
#[non_exhaustive]
pub enum EvalError {
    /// The configuration does not fit the specification.
    #[error("configuration: {0}")]
    Config(BindError),
    /// A construct or operator kripke does not evaluate yet.
    #[error("not supported: {what}{}", at(loc))]
    Unsupported {
        /// What it is.
        what: String,
        /// Where.
        loc: Option<Loc>,
    },
    /// An evaluation error TLC reports: a value of the wrong kind, an
    /// argument outside a function's domain, `CHOOSE` with no element,
    /// overflow, a false `Assert`.
    #[error("{}", placed(message, loc, *by))]
    Eval {
        /// What went wrong.
        message: String,
        /// Where.
        loc: Option<Loc>,
        /// Which part of TLC raises it.
        by: Raised,
    },
    /// A variable read before it has a value: an unprimed one in the
    /// initial predicate, or a primed one in the next-state action. In
    /// TLC's words, its place on the next line; an error of TLC's
    /// evaluator ([`Raised::EvaluatorAt`]).
    #[error("{}", unassigned(variable, loc.as_ref()))]
    Unassigned {
        /// The variable.
        variable: String,
        /// Whether it is primed.
        primed: bool,
        /// Where.
        loc: Option<Loc>,
    },
    /// A temporal formula in the specification TLC refuses, in its words:
    /// `[]S` for `S` of constant or state level.
    #[error("TLC cannot handle the temporal formula {}", loc.as_ref().map_or_else(String::new, ToString::to_string))]
    CannotHandle {
        /// Where the formula is.
        loc: Option<Loc>,
    },
    /// A false `Assert`, with its second argument as TLC prints it.
    #[error("The first argument of Assert evaluated to FALSE; the second argument was:\n{shown}")]
    AssertFailed {
        /// The second argument, printed.
        shown: String,
    },
    /// A state the initial predicate or the next-state action does not
    /// give every variable a value in, in TLC's words: an initial one with
    /// the state, its variables without a value as `null`; a successor
    /// naming them (the search prints the state after the trace).
    #[error("{}", not_specified(which, state))]
    NotSpecified {
        /// "Initial" or "Successor".
        which: &'static str,
        /// Each variable, in TLC's order, with its value as TLC prints it
        /// in a state, or `None` without one.
        state: Vec<(String, Option<String>)>,
        /// The label of the action that made a successor, `<Next line 5,
        /// col 9 to line 5, col 24 of module M>`, once the search has
        /// found it.
        action: Option<String>,
    },
}

/// The message of [`EvalError::found`].
const FOUND: &str = "internal: ENABLED found a successor";

/// An error inside evaluation, boxed, so that an evaluation's result is
/// the size of a value (24 bytes), not of an error (64): each call keeps
/// one on its stack.
pub(crate) type Fail = Box<EvalError>;

impl EvalError {
    /// An evaluation error at `loc`, as a standard module's operator
    /// raises it ([`Raised::Operator`]).
    #[cold]
    #[inline(never)]
    pub(crate) fn eval(message: impl fmt::Display, loc: Option<&Loc>) -> Fail {
        Self::raised(message, loc, Raised::Operator)
    }

    /// An evaluation error at `loc`, raised as `by` says.
    #[cold]
    #[inline(never)]
    pub(crate) fn raised(message: impl fmt::Display, loc: Option<&Loc>, by: Raised) -> Fail {
        Box::new(Self::Eval {
            message: message.to_string(),
            loc: loc.cloned(),
            by,
        })
    }

    /// Whether TLC's evaluator raises it (a Java `RuntimeException` in
    /// TLC), which TLC reports apart in the next-state action and at an
    /// initial state.
    #[must_use]
    pub fn by_evaluator(&self) -> bool {
        matches!(
            self,
            Self::Eval {
                by: Raised::Evaluator | Raised::EvaluatorAt,
                ..
            } | Self::Unassigned { .. }
        )
    }

    /// An unsupported construct at `loc`.
    #[cold]
    #[inline(never)]
    pub(crate) fn unsupported(what: impl fmt::Display, loc: Option<&Loc>) -> Fail {
        Box::new(Self::Unsupported {
            what: what.to_string(),
            loc: loc.cloned(),
        })
    }

    /// What stops a walk for `ENABLED` at its first successor; never
    /// leaves [`crate::Model::enabled`].
    #[cold]
    #[inline(never)]
    pub(crate) fn found() -> Fail {
        Box::new(Self::Eval {
            message: FOUND.to_owned(),
            loc: None,
            by: Raised::Operator,
        })
    }

    /// Whether `e` is [`EvalError::found`]'s.
    pub(crate) fn is_found(e: &Self) -> bool {
        matches!(e, Self::Eval { message, loc: None, .. } if message == FOUND)
    }

    /// A standard module's error at `loc`, raised as TLC raises it
    /// ([`StdError::raised`]).
    #[cold]
    #[inline(never)]
    pub(crate) fn std(error: StdError, loc: Option<&Loc>) -> Fail {
        let by = error.raised();
        Self::raised(error, loc, by)
    }

    /// A value error at `loc`.
    #[cold]
    #[inline(never)]
    pub(crate) fn value(error: &ValueError, loc: Option<&Loc>) -> Fail {
        // TLC raises these from its values (comparisons across kinds,
        // membership, sets it cannot list or count) as Java runtime
        // exceptions, as its evaluator raises its own.
        Self::raised(error, loc, Raised::Evaluator)
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod error_tests;
