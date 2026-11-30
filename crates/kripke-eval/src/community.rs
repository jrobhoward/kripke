//! The CommunityModules operators TLC implements in Java (the
//! `TLAPlusOperator` overrides in `CommunityModules-deps.jar`'s
//! `tlc2.overrides`, read with `javap`), evaluated as those overrides
//! evaluate them rather than by their TLA+ definitions. The definitions
//! are slow (`SetToSeq` chooses among functions, `Reduce` lists divisors),
//! placeholders (`ChiSquare` is `TRUE`, `atoi` chooses among `Int`), or give
//! another value: the folds take the elements in the order of a `CHOOSE`,
//! the overrides in TLC's order, `acc := op(element, acc)` (`FoldBag`'s
//! `acc := op(acc, element)`). Values and error messages are those of TLC
//! 2026.02.28 with that jar, probed.
//!
//! Where the jar's override itself fails on TLC 2026.02.28 (a method of a
//! newer TLC, `snapshot`, missing): `FoldBag` is its override's value with
//! TLC 2026.11.28, as specifications written against a TLC where it works
//! need it (etcd-io/raft's), and its definition gives another value or an
//! error; `IsInjective` of a function that is not a tuple gives the
//! definition's value; Json's writers of a record or a function are
//! refused, as TLC fails on them.

use std::fmt::Write as _;

use kripke_ir::{Arg, Loc, OpRef};
use kripke_value::{Bump, Fields, LazySet, Pairs, Symbol, Value, Values, elements, tlc_eq};

use crate::error::{EvalError, Fail};
use crate::eval::{Ctx, Env};
use crate::model::Model;

/// A CommunityModules operator kripke evaluates natively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cm {
    /// `SetToSeq(S)`: `S`'s elements in TLC's order.
    SetToSeq,
    /// `SetToSeqs(S)`: every ordering of `S`.
    SetToSeqs,
    /// `Contains(s, e)`.
    Contains,
    /// `LongestCommonPrefix(S)`, of sequences or of strings.
    LongestCommonPrefix,
    /// `FoldSeq(op, base, s)`: `FoldFunction` of a sequence.
    FoldSeq,
    /// `FoldLeft(op, base, s)`.
    FoldLeft,
    /// `FoldRight(op, s, base)`.
    FoldRight,
    /// `FoldLeftDomain(op, base, s)`.
    FoldLeftDomain,
    /// `FoldRightDomain(op, s, base)`.
    FoldRightDomain,
    /// `IsPrefix(s, t)`, of sequences or of strings.
    IsPrefix,
    /// `SelectInSeq(s, Test)`.
    SelectInSeq,
    /// `SelectInSubSeq(s, from, to, Test)`.
    SelectInSubSeq,
    /// `SelectLastInSeq(s, Test)`.
    SelectLastInSeq,
    /// `SelectLastInSubSeq(s, from, to, Test)`.
    SelectLastInSubSeq,
    /// `RemoveFirst(s, e)`.
    RemoveFirst,
    /// `RemoveFirstMatch(s, Test)`.
    RemoveFirstMatch,
    /// `Suffixes(s)`.
    Suffixes,
    /// `AllSubSeqs(s)`.
    AllSubSeqs,
    /// `Quantify(S, P)`.
    Quantify,
    /// `kSubset(k, S)`.
    KSubset,
    /// `FoldSet(op, base, S)`.
    FoldSet,
    /// `IsInjective(f)`.
    IsInjective,
    /// `AntiFunction(f)`.
    AntiFunction,
    /// `FoldFunction(op, base, f)`.
    FoldFunction,
    /// `FoldFunctionOnSet(op, base, f, S)`.
    FoldFunctionOnSet,
    /// `FoldBag(op, base, B)`: `acc := op(acc, e)` for each copy of each
    /// element `e` of `B`'s domain, in TLC's order.
    FoldBag,
    /// Bitwise's `LOCAL And(x, y, n, m)`, which `x & y` applies: `x & y`.
    BitAnd,
    /// Bitwise's `LOCAL Or(x, y, n, m)`: `x | y`.
    BitOr,
    /// Bitwise's `LOCAL Xor(x, y, n, m)`: `x ^^ y`.
    BitXor,
    /// Bitwise's `Not(a)`.
    BitNot,
    /// Bitwise's `shiftR(n, pos)`: Java's `>>>`.
    ShiftR,
    /// Combinatorics' `choose(n, k)`.
    Choose,
    /// DyadicRationals' `LOCAL Reduce(p)`.
    Reduce,
    /// Statistics' `ChiSquare(expected, actual, alpha)`.
    ChiSquare,
    /// IOUtils' `atoi(s)`.
    Atoi,
    /// Json's `ToJson`, `ToJsonArray` or `ToJsonObject`.
    ToJson(Json),
    /// Json's `JsonSerialize(file, v)`, or `ndJsonSerialize` when true.
    JsonSerialize(bool),
}

/// Which of Json's writers: what it accepts at the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Json {
    /// `ToJson`: any value.
    Any,
    /// `ToJsonArray`: a tuple or a set.
    Array,
    /// `ToJsonObject`: a tuple (keys `"0"`, `"1"`, ...).
    Object,
}

/// The operator TLC's Java overrides give `name` of arity `arity` in
/// `module`, if kripke evaluates it natively.
pub(crate) fn bind(module: &str, name: &str, arity: usize) -> Option<Cm> {
    Some(match (module, name, arity) {
        ("SequencesExt", "SetToSeq", 1) => Cm::SetToSeq,
        ("SequencesExt", "SetToSeqs", 1) => Cm::SetToSeqs,
        ("SequencesExt", "Contains", 2) => Cm::Contains,
        ("SequencesExt", "LongestCommonPrefix", 1) => Cm::LongestCommonPrefix,
        ("SequencesExt", "FoldSeq", 3) => Cm::FoldSeq,
        ("SequencesExt", "FoldLeft", 3) => Cm::FoldLeft,
        ("SequencesExt", "FoldRight", 3) => Cm::FoldRight,
        ("SequencesExt", "FoldLeftDomain", 3) => Cm::FoldLeftDomain,
        ("SequencesExt", "FoldRightDomain", 3) => Cm::FoldRightDomain,
        ("SequencesExt", "IsPrefix", 2) => Cm::IsPrefix,
        ("SequencesExt", "SelectInSeq", 2) => Cm::SelectInSeq,
        ("SequencesExt", "SelectInSubSeq", 4) => Cm::SelectInSubSeq,
        ("SequencesExt", "SelectLastInSeq", 2) => Cm::SelectLastInSeq,
        ("SequencesExt", "SelectLastInSubSeq", 4) => Cm::SelectLastInSubSeq,
        ("SequencesExt", "RemoveFirst", 2) => Cm::RemoveFirst,
        ("SequencesExt", "RemoveFirstMatch", 2) => Cm::RemoveFirstMatch,
        ("SequencesExt", "Suffixes", 1) => Cm::Suffixes,
        ("SequencesExt", "AllSubSeqs", 1) => Cm::AllSubSeqs,
        ("FiniteSetsExt", "Quantify", 2) => Cm::Quantify,
        ("FiniteSetsExt", "kSubset", 2) => Cm::KSubset,
        ("FiniteSetsExt", "FoldSet", 3) => Cm::FoldSet,
        ("Functions", "IsInjective", 1) => Cm::IsInjective,
        ("Functions", "AntiFunction", 1) => Cm::AntiFunction,
        ("Functions", "FoldFunction", 3) => Cm::FoldFunction,
        ("Functions", "FoldFunctionOnSet", 4) => Cm::FoldFunctionOnSet,
        ("BagsExt", "FoldBag", 3) => Cm::FoldBag,
        ("Bitwise", "And", 4) => Cm::BitAnd,
        ("Bitwise", "Or", 4) => Cm::BitOr,
        ("Bitwise", "Xor", 4) => Cm::BitXor,
        ("Bitwise", "Not", 1) => Cm::BitNot,
        ("Bitwise", "shiftR", 2) => Cm::ShiftR,
        ("Combinatorics", "choose", 2) => Cm::Choose,
        ("DyadicRationals", "Reduce", 1) => Cm::Reduce,
        ("Statistics", "ChiSquare", 3) => Cm::ChiSquare,
        ("IOUtils", "atoi", 1) => Cm::Atoi,
        ("Json", "ToJson", 1) => Cm::ToJson(Json::Any),
        ("Json", "ToJsonArray", 1) => Cm::ToJson(Json::Array),
        ("Json", "ToJsonObject", 1) => Cm::ToJson(Json::Object),
        ("Json", "JsonSerialize", 2) => Cm::JsonSerialize(false),
        ("Json", "ndJsonSerialize", 2) => Cm::JsonSerialize(true),
        _ => return None,
    })
}

/// TLC's message of an argument of the wrong kind: `which` is `first`,
/// `second`, ... or `None` for an operator's only argument.
fn wrong(which: Option<&str>, op: &str, what: &str, shown: &str) -> String {
    let which = which.map_or_else(|| "The".to_owned(), |w| format!("The {w}"));
    format!("{which} argument of {op} should be a {what}, but instead it is:\n{shown}")
}

/// `x & y`, `x | y`, `x ^^ y` and `Not(a)` as the overrides compute them on
/// Java's 32-bit integers: `Not` flips the bits below `a`'s highest one.
pub(crate) fn bitwise(op: Cm, a: i32, b: i32) -> i32 {
    match op {
        Cm::BitAnd => a & b,
        Cm::BitOr => a | b,
        Cm::BitXor => a ^ b,
        // `(Integer.MAX_VALUE >> (numberOfLeadingZeros(a) - 1)) & ~a`, the
        // shift taken modulo 32 as Java takes it.
        Cm::BitNot => {
            let shift = (a.leading_zeros().wrapping_sub(1)) & 31;
            (i32::MAX >> shift) & !a
        }
        // Java's `>>>`, the shift taken modulo 32.
        Cm::ShiftR => a
            .cast_unsigned()
            .wrapping_shr(b.cast_unsigned())
            .cast_signed(),
        _ => 0,
    }
}

/// `choose(n, k)` as TLC's `Combinatorics.choose` computes it: 0 when `k`
/// is past `n`, otherwise the product taken in 64-bit arithmetic, `None`
/// when it does not fit TLC's integers.
pub(crate) fn binomial(n: i32, k: i32) -> Option<i32> {
    if k == 0 || k == n {
        return Some(1);
    }
    if k == 1 || k == n - 1 {
        return Some(n);
    }
    if n == 0 || k > n {
        return Some(0);
    }
    let k = k.min(n - k);
    let mut c: i64 = 1;
    let mut m = i64::from(n);
    for i in 1..=i64::from(k) {
        c = c.wrapping_mul(m) / i;
        m -= 1;
    }
    i32::try_from(c).ok()
}

/// `atoi(s)` as Java's `Integer.parseInt` reads it: an optional sign and
/// decimal digits, within 32 bits.
pub(crate) fn parse_int(text: &str) -> Option<i32> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Rust's parser takes the same forms (`+5`, `-007`); a lone sign was
    // refused above.
    text.parse().ok()
}

/// commons-math's `ArithmeticUtils.gcd` of two integers: never negative,
/// `gcd(0, 0) = 0`; `None` where it overflows (`2^31`).
pub(crate) fn gcd(a: i32, b: i32) -> Option<i32> {
    let (mut a, mut b) = (i64::from(a).abs(), i64::from(b).abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    i32::try_from(a).ok()
}

/// commons-math's `ChiSquareTest.chiSquareTest(expected, observed, alpha)`:
/// whether the observed counts reject the expected distribution at level
/// `alpha`. The expected counts are scaled to the observed total when the
/// totals differ.
///
/// # Errors
///
/// commons-math's messages for an `alpha` outside `(0, 0.5]`, fewer than two
/// counts, an expected count that is not positive or an observed one that
/// is negative.
pub(crate) fn chi_square_rejects(
    expected: &[f64],
    observed: &[i64],
    alpha: f64,
) -> Result<bool, String> {
    if !(alpha > 0.0 && alpha <= 0.5) {
        return Err(format!(
            "out of bounds significance level {alpha}, must be between 0 and 0.5"
        ));
    }
    if expected.len() < 2 {
        return Err(format!("shape ({})", expected.len().saturating_sub(1)));
    }
    if expected.len() != observed.len() {
        return Err(format!("{} != {}", expected.len(), observed.len()));
    }
    if let Some(e) = expected.iter().find(|&&e| e <= 0.0) {
        return Err(format!("{e} is smaller than, or equal to, the minimum (0)"));
    }
    if let Some(o) = observed.iter().find(|&&o| o < 0) {
        return Err(format!("{o} is smaller than the minimum (0)"));
    }
    let sum_expected: f64 = expected.iter().sum();
    #[allow(clippy::cast_precision_loss)] // as Java widens a long to a double
    let sum_observed: f64 = observed.iter().map(|&o| o as f64).sum();
    let (ratio, rescale) = if (sum_expected - sum_observed).abs() > 10e-6 {
        (sum_observed / sum_expected, true)
    } else {
        (1.0, false)
    };
    let mut statistic = 0.0;
    for (&e, &o) in expected.iter().zip(observed) {
        #[allow(clippy::cast_precision_loss)] // as Java widens a long to a double
        let o = o as f64;
        let e = if rescale { ratio * e } else { e };
        let dev = o - e;
        statistic += dev * dev / e;
    }
    #[allow(clippy::cast_precision_loss)] // a count of values, small
    let df = (expected.len() - 1) as f64;
    let p = 1.0 - regularized_gamma_p(df / 2.0, statistic / 2.0);
    Ok(p < alpha)
}

/// commons-math's `Gamma.regularizedGammaP(a, x)` (epsilon `1e-14`): the
/// series below `a + 1`, the continued fraction of `Q` above.
fn regularized_gamma_p(a: f64, x: f64) -> f64 {
    const EPSILON: f64 = 1e-14;
    if x <= 0.0 {
        return 0.0;
    }
    if x >= a + 1.0 {
        return 1.0 - regularized_gamma_q(a, x);
    }
    let mut n = 0.0;
    let mut an = 1.0 / a;
    let mut sum = an;
    while (an / sum).abs() > EPSILON && n < 1e9 {
        n += 1.0;
        an *= x / (a + n);
        sum += an;
    }
    (-x + a * x.ln() - log_gamma(a)).exp() * sum
}

/// commons-math's `Gamma.regularizedGammaQ(a, x)` for `x >= a + 1`: its
/// continued fraction, by the modified Lentz method.
fn regularized_gamma_q(a: f64, x: f64) -> f64 {
    const EPSILON: f64 = 1e-14;
    const SMALL: f64 = 1e-50;
    // The fraction's terms: a_n = n (a - n), b_n = 2n + 1 - a + x.
    let mut f = x + 1.0 - a;
    if f.abs() < SMALL {
        f = SMALL;
    }
    let (mut c, mut d) = (f, 0.0);
    let mut n = 1.0;
    while n < 1e9 {
        let an = n * (a - n);
        let bn = 2.0 * n + 1.0 - a + x;
        d = bn + an * d;
        if d.abs() < SMALL {
            d = SMALL;
        }
        c = bn + an / c;
        if c.abs() < SMALL {
            c = SMALL;
        }
        d = 1.0 / d;
        let delta = c * d;
        f *= delta;
        if (delta - 1.0).abs() < EPSILON {
            break;
        }
        n += 1.0;
    }
    (-x + a * x.ln() - log_gamma(a)).exp() / f
}

/// The logarithm of the gamma function, by Lanczos' approximation (as
/// commons-math's `Gamma.logGamma` for `x >= 0.5`; the degrees of freedom
/// halved are at least that).
fn log_gamma(x: f64) -> f64 {
    const G: f64 = 607.0 / 128.0;
    const LANCZOS: [f64; 15] = [
        0.999_999_999_999_997_1,
        57.156_235_665_862_92,
        -59.597_960_355_475_49,
        14.136_097_974_741_746,
        -0.491_913_816_097_620_2,
        0.339_946_499_848_118_9e-4,
        0.465_236_289_270_485_7e-4,
        -0.983_744_753_048_795_6e-4,
        0.158_088_703_224_912_5e-3,
        -0.210_264_441_724_104_9e-3,
        0.217_439_618_115_212_6e-3,
        -0.164_318_106_536_763_9e-3,
        0.844_182_239_838_527_4e-4,
        -0.261_908_384_015_814_1e-4,
        0.368_991_826_595_316_2e-5,
    ];
    let mut sum = 0.0;
    for (i, c) in LANCZOS.iter().enumerate().skip(1).rev() {
        #[allow(clippy::cast_precision_loss)] // below 15
        let i = i as f64;
        sum += c / (x + i);
    }
    sum += LANCZOS[0];
    let tmp = x + G + 0.5;
    (x + 0.5) * tmp.ln() - tmp + (0.5 * std::f64::consts::TAU.ln()) + (sum / x).ln()
}

/// A JSON string as Gson's writer quotes it.
fn json_string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            '\u{2028}' | '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

impl Model {
    /// A value as Json's override writes it (`getNode`), into `out`:
    /// integers, booleans, strings and model values as JSON scalars,
    /// tuples and sets as arrays; `form` decides the outermost value.
    ///
    /// # Errors
    ///
    /// TLC's message for a value it cannot write, and a refusal of a record
    /// or function, which TLC 2026.02.28 fails on.
    fn json<'v>(
        &self,
        value: &Value<'v>,
        form: Json,
        out: &mut String,
        arena: &'v Bump,
    ) -> Result<(), String> {
        let unsupported = |class: &str| {
            format!("Cannot convert value: unsupported value type tlc2.value.impl.{class}")
        };
        let array = |items: &[Value<'v>], out: &mut String| -> Result<(), String> {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                self.json(item, Json::Any, out, arena)?;
            }
            out.push(']');
            Ok(())
        };
        match (form, value) {
            (Json::Any, Value::Int(n)) => {
                let _ = write!(out, "{n}");
            }
            (Json::Any, Value::Bool(b)) => out.push_str(if *b { "true" } else { "false" }),
            (Json::Any, Value::Str(_) | Value::Text(_)) => {
                json_string(out, value.as_text(&self.symbols).unwrap_or_default());
            }
            (Json::Any, Value::Model { name, .. }) => json_string(out, self.symbols.text(*name)),
            (Json::Any | Json::Array, Value::Tuple(items)) => array(items, out)?,
            (Json::Object, Value::Tuple(items)) => {
                out.push('{');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    let _ = write!(out, "\"{i}\":");
                    self.json(item, Json::Any, out, arena)?;
                }
                out.push('}');
            }
            (_, Value::Record(_) | Value::Fcn(_)) => {
                return Err(format!(
                    "{} of a record or function: TLC 2026.02.28 with CommunityModules fails on it",
                    match form {
                        Json::Any => "ToJson",
                        Json::Array => "ToJsonArray",
                        Json::Object => "ToJsonObject",
                    }
                ));
            }
            (Json::Any | Json::Array, Value::Lazy(LazySet::Nat | LazySet::Int)) => {
                return Err(unsupported("UserValue"));
            }
            (Json::Any | Json::Array, set) if set.is_set() => {
                array(elements(set, arena).map_err(|e| e.to_string())?, out)?;
            }
            (_, other) => {
                return Err(unsupported(match other {
                    Value::Int(_) => "IntValue",
                    Value::Bool(_) => "BoolValue",
                    Value::Str(_) | Value::Text(_) => "StringValue",
                    Value::Model { .. } => "ModelValue",
                    Value::Interval(..) => "IntervalValue",
                    _ => "SetEnumValue",
                }));
            }
        }
        Ok(())
    }

    /// A CommunityModules operator's value, as TLC's Java override gives it.
    pub(crate) fn std_community<'a, 'v>(
        &'a self,
        op: Cm,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let call = Call {
            model: self,
            op,
            args,
            env,
            ctx,
            loc,
        };
        match op {
            Cm::SetToSeq
            | Cm::SetToSeqs
            | Cm::Contains
            | Cm::IsPrefix
            | Cm::LongestCommonPrefix
            | Cm::RemoveFirst
            | Cm::Suffixes
            | Cm::AllSubSeqs => call.sequences(),
            Cm::SelectInSeq
            | Cm::SelectLastInSeq
            | Cm::SelectInSubSeq
            | Cm::SelectLastInSubSeq
            | Cm::RemoveFirstMatch => call.selections(),
            Cm::FoldSeq
            | Cm::FoldFunction
            | Cm::FoldLeft
            | Cm::FoldLeftDomain
            | Cm::FoldRight
            | Cm::FoldRightDomain
            | Cm::FoldSet
            | Cm::FoldFunctionOnSet
            | Cm::FoldBag => call.folds(),
            Cm::Quantify | Cm::KSubset | Cm::IsInjective | Cm::AntiFunction => {
                call.sets_and_functions()
            }
            Cm::BitAnd
            | Cm::BitOr
            | Cm::BitXor
            | Cm::BitNot
            | Cm::ShiftR
            | Cm::Choose
            | Cm::Reduce
            | Cm::ChiSquare
            | Cm::Atoi => call.numbers(),
            Cm::ToJson(_) | Cm::JsonSerialize(_) => call.json_writers(),
        }
    }

    /// An operator argument's name, as TLC prints an operator value
    /// (`<Operator LAMBDA>`).
    fn operator_name(&self, op: OpRef) -> String {
        match op {
            OpRef::Def(d) => self.spec.def(d).name.clone(),
            OpRef::BuiltIn(b) => b.sany_name().to_owned(),
            _ => "?".to_owned(),
        }
    }
}

/// TLC's report of an exception a Java override throws that is not one of
/// its evaluation errors: the method, then the exception's message.
fn java_failure(op: Cm, message: &str) -> String {
    let method = match op {
        Cm::ChiSquare => {
            "public static tlc2.value.impl.Value tlc2.overrides.Statistics.chiSquare(tlc2.value.impl.Value,tlc2.value.impl.Value,tlc2.value.impl.Value)"
        }
        Cm::ToJson(Json::Any) => {
            "public static tlc2.value.impl.StringValue tlc2.overrides.Json.toJson(tlc2.value.IValue) throws java.io.IOException"
        }
        Cm::ToJson(Json::Array) => {
            "public static tlc2.value.impl.StringValue tlc2.overrides.Json.toJsonArray(tlc2.value.IValue) throws java.io.IOException"
        }
        Cm::ToJson(Json::Object) => {
            "public static tlc2.value.impl.StringValue tlc2.overrides.Json.toJsonObject(tlc2.value.IValue) throws java.io.IOException"
        }
        Cm::JsonSerialize(false) => {
            "public static synchronized tlc2.value.impl.BoolValue tlc2.overrides.Json.serialize(tlc2.value.impl.StringValue,tlc2.value.impl.Value) throws java.io.IOException"
        }
        Cm::JsonSerialize(true) => {
            "public static synchronized tlc2.value.impl.BoolValue tlc2.overrides.Json.ndSerialize(tlc2.value.impl.StringValue,tlc2.value.impl.Value) throws java.io.IOException"
        }
        _ => return message.to_owned(),
    };
    format!(
        "Attempted to apply the operator overridden by the Java method\n{method},\nbut it produced the following error:\n{message}"
    )
}

/// One application of a CommunityModules operator: its arguments, where
/// they are evaluated, and where the application is written.
struct Call<'a, 'f, 'l, 'v> {
    model: &'a Model,
    op: Cm,
    args: &'a [Arg],
    env: Env<'f, 'a, 'v>,
    ctx: Ctx<'f, 'v>,
    loc: Option<&'l Loc>,
}

impl<'v> Call<'_, '_, '_, 'v> {
    fn fail(&self, message: String) -> Fail {
        EvalError::eval(message, self.loc)
    }

    fn arena(&self) -> &'v Bump {
        self.env.arena()
    }

    fn show(&self, v: &Value<'v>) -> String {
        self.model.show_value(v)
    }

    /// The `i`th argument's value.
    fn value(&self, i: usize) -> Result<Value<'v>, Fail> {
        let arg = self
            .args
            .get(i)
            .ok_or_else(|| self.fail(format!("internal: {:?} lacks argument {i}", self.op)))?;
        self.model.arg_value(arg, self.env, self.ctx)
    }

    /// The `i`th argument, an operator.
    fn operator(&self, i: usize) -> Result<OpRef, Fail> {
        match self.args.get(i) {
            Some(Arg::Op { op, .. }) => Ok(*op),
            _ => Err(self.fail(format!(
                "internal: {:?}'s argument {i} is no operator",
                self.op
            ))),
        }
    }

    /// An operator argument applied to values.
    fn apply(&self, f: OpRef, values: &[Value<'v>]) -> Result<Value<'v>, Fail> {
        self.model
            .apply_op_values(f, values, self.env, self.ctx, self.loc)
    }

    /// A test operator's verdict on `v`.
    fn test(&self, f: OpRef, v: Value<'v>, name: &str) -> Result<bool, Fail> {
        match self.apply(f, &[v])? {
            Value::Bool(b) => Ok(b),
            other => Err(self.fail(format!(
                "The operator argument of {name} should give a boolean, but instead it gives:\n{}",
                self.show(&other)
            ))),
        }
    }

    /// `v`'s elements as a sequence, or TLC's message naming the argument.
    fn seq(&self, v: &Value<'v>, which: Option<&str>, name: &str) -> Result<&'v [Value<'v>], Fail> {
        v.as_seq()
            .ok_or_else(|| self.fail(wrong(which, name, "sequence", &self.show(v))))
    }

    fn int(&self, v: &Value<'v>, which: Option<&str>, name: &str, what: &str) -> Result<i32, Fail> {
        match v {
            Value::Int(n) => Ok(*n),
            other => Err(self.fail(wrong(which, name, what, &self.show(other)))),
        }
    }

    fn eq(&self, a: &Value<'v>, b: &Value<'v>) -> Result<bool, Fail> {
        tlc_eq(a, b, self.arena()).map_err(|e| EvalError::value(&e, self.loc))
    }

    fn listed(&self, set: &Value<'v>) -> Result<&'v [Value<'v>], Fail> {
        elements(set, self.arena()).map_err(|e| EvalError::value(&e, self.loc))
    }

    fn set_of(&self, items: Values<'v>) -> Result<Value<'v>, Fail> {
        Value::set(items).map_err(|e| EvalError::value(&e, self.loc))
    }

    fn tuple(&self, items: &[Value<'v>]) -> Value<'v> {
        Value::Tuple(self.arena().alloc_slice_copy(items))
    }

    /// The 1-based index of the 0-based position `i`.
    fn index(&self, i: usize) -> Result<Value<'v>, Fail> {
        i32::try_from(i + 1)
            .map(Value::Int)
            .map_err(|_| self.fail("index past TLC's 32-bit integers".to_owned()))
    }

    /// SequencesExt's operators of sequences and sets that take no
    /// operator.
    fn sequences(&self) -> Result<Value<'v>, Fail> {
        let arena = self.arena();
        match self.op {
            Cm::SetToSeq => Ok(self.tuple(self.listed(&self.value(0)?)?)),
            Cm::SetToSeqs => {
                let items = self.listed(&self.value(0)?)?;
                let mut order: Vec<usize> = (0..items.len()).collect();
                let mut out = Values::new_in(arena);
                loop {
                    out.push(Value::Tuple(
                        arena.alloc_slice_fill_iter(order.iter().map(|&i| items[i])),
                    ));
                    if !next_permutation(&mut order) {
                        break;
                    }
                }
                self.set_of(out)
            }
            Cm::Contains => {
                let (s, e) = (self.value(0)?, self.value(1)?);
                for item in self.seq(&s, None, "Contains")? {
                    if self.eq(item, &e)? {
                        return Ok(Value::TRUE);
                    }
                }
                Ok(Value::FALSE)
            }
            Cm::IsPrefix => self.is_prefix(),
            Cm::LongestCommonPrefix => self.longest_common_prefix(),
            Cm::RemoveFirst => {
                let (s, e) = (self.value(0)?, self.value(1)?);
                let items = self.seq(&s, Some("first"), "RemoveFirst")?;
                let mut at = None;
                for (i, item) in items.iter().enumerate() {
                    if self.eq(item, &e)? {
                        at = Some(i);
                        break;
                    }
                }
                Ok(without(items, at, arena))
            }
            Cm::Suffixes => {
                let s = self.value(0)?;
                let items = self.seq(&s, None, "Suffixes")?;
                self.set_of(Values::from_iter_in(
                    (0..=items.len()).map(|i| self.tuple(&items[i..])),
                    arena,
                ))
            }
            Cm::AllSubSeqs => {
                let s = self.value(0)?;
                let items = self.seq(&s, None, "AllSubSeqs")?;
                let n = u32::try_from(items.len())
                    .ok()
                    .filter(|&n| n < 31)
                    .ok_or_else(|| {
                        self.fail(format!(
                            "AllSubSeqs of a sequence of {} elements: too many subsequences",
                            items.len()
                        ))
                    })?;
                let mut out = Values::new_in(arena);
                for mask in 0..1u32 << n {
                    let mut sub = Values::new_in(arena);
                    sub.extend(
                        items
                            .iter()
                            .enumerate()
                            .filter(|&(i, _)| mask & (1 << i) != 0)
                            .map(|(_, &v)| v),
                    );
                    out.push(Value::tuple(sub));
                }
                self.set_of(out)
            }
            _ => Err(self.internal("sequences")),
        }
    }

    fn internal(&self, family: &str) -> Fail {
        self.fail(format!("internal: {:?} is not among {family}", self.op))
    }

    /// `IsPrefix(s, t)`: of two strings, or of two sequences.
    fn is_prefix(&self) -> Result<Value<'v>, Fail> {
        let (s, t) = (self.value(0)?, self.value(1)?);
        let symbols = &self.model.symbols;
        if let (Some(a), Some(b)) = (s.as_text(symbols), t.as_text(symbols)) {
            return Ok(Value::Bool(b.starts_with(a)));
        }
        let (Some(a), Some(b)) = (s.as_seq(), t.as_seq()) else {
            return Err(self.fail(format!(
                "IsPrefix of {} and {}: not two sequences or two strings",
                self.show(&s),
                self.show(&t)
            )));
        };
        if a.len() > b.len() {
            return Ok(Value::FALSE);
        }
        for (x, y) in a.iter().zip(b) {
            if !self.eq(x, y)? {
                return Ok(Value::FALSE);
            }
        }
        Ok(Value::TRUE)
    }

    /// `LongestCommonPrefix(S)`: of a set of strings, or of sequences.
    fn longest_common_prefix(&self) -> Result<Value<'v>, Fail> {
        let s = self.value(0)?;
        let symbols = &self.model.symbols;
        let not_set = || {
            self.fail(wrong(
                None,
                "LongestCommonPrefix",
                "non-empty set",
                &self.show(&s),
            ))
        };
        if !s.is_set() {
            return Err(not_set());
        }
        let items = self.listed(&s)?;
        let Some((first, rest)) = items.split_first() else {
            return Err(not_set());
        };
        if let Some(text) = first.as_text(symbols) {
            let mut prefix = text.chars().count();
            for other in rest {
                let Some(other) = other.as_text(symbols) else {
                    return Err(self.fail(format!(
                        "Attempted to compare string {} with non-string:\n{}",
                        self.show(first),
                        self.show(other)
                    )));
                };
                prefix = text
                    .chars()
                    .zip(other.chars())
                    .take(prefix)
                    .take_while(|(a, b)| a == b)
                    .count();
            }
            let cut: String = text.chars().take(prefix).collect();
            return Ok(Value::text(&cut, symbols, self.arena()));
        }
        let first = self.seq(first, None, "LongestCommonPrefix")?;
        let mut prefix = first.len();
        for other in rest {
            let other = self.seq(other, None, "LongestCommonPrefix")?;
            let mut n = 0;
            while n < prefix.min(other.len()) && self.eq(&first[n], &other[n])? {
                n += 1;
            }
            prefix = n;
        }
        Ok(self.tuple(&first[..prefix]))
    }

    /// SequencesExt's operators that look for an element with a test.
    fn selections(&self) -> Result<Value<'v>, Fail> {
        let (name, sub, last) = match self.op {
            Cm::SelectInSeq => ("SelectInSeq", false, false),
            Cm::SelectLastInSeq => ("SelectLastInSeq", false, true),
            Cm::SelectInSubSeq => ("SelectInSubSeq", true, false),
            Cm::SelectLastInSubSeq => ("SelectLastInSubSeq", true, true),
            Cm::RemoveFirstMatch => ("RemoveFirstMatch", false, false),
            _ => return Err(self.internal("selections")),
        };
        let s = self.value(0)?;
        let f = self.operator(if sub { 3 } else { 1 })?;
        let items = self.seq(&s, Some("first"), name)?;
        let (from, to) = if sub {
            let from = self.int(&self.value(1)?, Some("second"), name, "natural number")?;
            let to = self.int(&self.value(2)?, Some("third"), name, "natural number")?;
            // An empty range is 0 before its ends are checked.
            if from > to {
                return Ok(Value::Int(0));
            }
            (
                self.in_domain(items, from, "second", name)?,
                self.in_domain(items, to, "third", name)?,
            )
        } else {
            (1, items.len())
        };
        let range = items
            .iter()
            .enumerate()
            .take(to)
            .skip(from.saturating_sub(1));
        let found = if last {
            first_index(range.rev(), |v| self.test(f, v, name))?
        } else {
            first_index(range, |v| self.test(f, v, name))?
        };
        if self.op == Cm::RemoveFirstMatch {
            return Ok(without(items, found, self.arena()));
        }
        found.map_or(Ok(Value::Int(0)), |i| self.index(i))
    }

    /// `i` as an index of `s`, as `SelectInSubSeq` checks its ends.
    fn in_domain(&self, s: &[Value<'v>], i: i32, which: &str, name: &str) -> Result<usize, Fail> {
        usize::try_from(i)
            .ok()
            .filter(|&i| i >= 1 && i <= s.len())
            .ok_or_else(|| {
                self.fail(format!(
                    "The {which} argument of {name} must be in the domain of its first argument:\n{}\n, but instead it is\n{i}",
                    self.show(&self.tuple(s))
                ))
            })
    }

    /// The folds, each in the order of TLC's override: a sequence, a
    /// function or a bag by its domain, a set in TLC's order.
    fn folds(&self) -> Result<Value<'v>, Fail> {
        let f = self.operator(0)?;
        let mut acc;
        match self.op {
            Cm::FoldSeq | Cm::FoldFunction => {
                let (base, s) = (self.value(1)?, self.value(2)?);
                let Some(pairs) = s.pairs() else {
                    return Err(self.fail(wrong(
                        Some("third"),
                        "FoldFunction",
                        "function",
                        &self.show(&s),
                    )));
                };
                acc = base;
                for (_, v) in pairs {
                    acc = self.apply(f, &[v, acc])?;
                }
            }
            Cm::FoldLeft | Cm::FoldLeftDomain => {
                let (base, s) = (self.value(1)?, self.value(2)?);
                let domain = self.op == Cm::FoldLeftDomain;
                let name = if domain { "FoldLeftDomain" } else { "FoldLeft" };
                acc = base;
                for (i, &item) in self.seq(&s, Some("third"), name)?.iter().enumerate() {
                    let x = if domain { self.index(i)? } else { item };
                    acc = self.apply(f, &[acc, x])?;
                }
            }
            Cm::FoldRight | Cm::FoldRightDomain => {
                let (s, base) = (self.value(1)?, self.value(2)?);
                let domain = self.op == Cm::FoldRightDomain;
                let name = if domain {
                    "FoldRightDomain"
                } else {
                    "FoldRight"
                };
                acc = base;
                for (i, &item) in self.seq(&s, Some("second"), name)?.iter().enumerate().rev() {
                    let x = if domain { self.index(i)? } else { item };
                    acc = self.apply(f, &[x, acc])?;
                }
            }
            Cm::FoldSet => {
                let (base, s) = (self.value(1)?, self.value(2)?);
                if !s.is_set() {
                    return Err(self.fail(wrong(Some("third"), "FoldSet", "set", &self.show(&s))));
                }
                acc = base;
                for &item in self.listed(&s)? {
                    acc = self.apply(f, &[item, acc])?;
                }
            }
            Cm::FoldFunctionOnSet => {
                let (base, fun, s) = (self.value(1)?, self.value(2)?, self.value(3)?);
                let Some(pairs) = fun.pairs() else {
                    return Err(self.fail(wrong(
                        Some("third"),
                        "FoldFunctionOnSet",
                        "function",
                        &self.show(&fun),
                    )));
                };
                let pairs: Vec<_> = pairs.collect();
                acc = base;
                for x in self.listed(&s)? {
                    let mut at = None;
                    for (k, v) in &pairs {
                        if self.eq(k, x)? {
                            at = Some(*v);
                            break;
                        }
                    }
                    let Some(v) = at else {
                        return Err(self.fail(format!(
                            "Attempted to apply function:\n{}\nto argument {}, which is not in the domain of the function.",
                            self.show(&fun),
                            self.show(x)
                        )));
                    };
                    acc = self.apply(f, &[v, acc])?;
                }
            }
            Cm::FoldBag => {
                let (base, bag) = (self.value(1)?, self.value(2)?);
                let Some(pairs) = bag.pairs() else {
                    return Err(self.fail(wrong(
                        Some("third"),
                        "FoldBag",
                        "bag",
                        &self.show(&bag),
                    )));
                };
                acc = base;
                for (e, n) in pairs {
                    let copies = match n {
                        Value::Int(c) if c > 0 => c,
                        _ => {
                            return Err(self.fail(format!(
                                "Applying FoldBag to the following value,\nwhich is not an element of Nat:\n{} (in: {}:>{})",
                                self.show(&n),
                                self.show(&e),
                                self.show(&n)
                            )));
                        }
                    };
                    for _ in 0..copies {
                        acc = self.apply(f, &[acc, e])?;
                    }
                }
            }
            _ => return Err(self.internal("folds")),
        }
        Ok(acc)
    }

    /// FiniteSetsExt's `Quantify` and `kSubset`, Functions' `IsInjective`
    /// and `AntiFunction`.
    fn sets_and_functions(&self) -> Result<Value<'v>, Fail> {
        let arena = self.arena();
        match self.op {
            Cm::Quantify => {
                let (s, f) = (self.value(0)?, self.operator(1)?);
                if !s.is_set() {
                    return Err(self.fail(wrong(Some("first"), "Quantify", "set", &self.show(&s))));
                }
                let mut n = 0i32;
                for &item in self.listed(&s)? {
                    match self.apply(f, &[item])? {
                        Value::Bool(true) => n += 1,
                        Value::Bool(false) => {}
                        _ => {
                            return Err(self.fail(wrong(
                                Some("second"),
                                "Quantify",
                                "boolean-valued operator",
                                &format!("<Operator {}>", self.model.operator_name(f)),
                            )));
                        }
                    }
                }
                Ok(Value::Int(n))
            }
            Cm::KSubset => {
                let (k, s) = (self.value(0)?, self.value(1)?);
                let k = self.int(&k, Some("first"), "kSubset", "natural number")?;
                if !s.is_set() {
                    return Err(self.fail(wrong(Some("second"), "kSubset", "set", &self.show(&s))));
                }
                Ok(Value::lazy(LazySet::KSubset { k, base: s }, arena))
            }
            Cm::IsInjective => {
                let f = self.value(0)?;
                let Some(pairs) = f.pairs() else {
                    return Err(self.fail(wrong(None, "IsInjective", "function", &self.show(&f))));
                };
                let values = Values::from_iter_in(pairs.map(|(_, v)| v), arena);
                let n = values.len();
                // Distinct values are as many as the arguments.
                match self.set_of(values)? {
                    Value::Set(distinct) => Ok(Value::Bool(distinct.len() == n)),
                    _ => Err(self.internal("sets_and_functions")),
                }
            }
            Cm::AntiFunction => {
                let f = self.value(0)?;
                let Some(pairs) = f.pairs() else {
                    return Err(self.fail(wrong(
                        None,
                        "AntiFunction",
                        "functions",
                        &self.show(&f),
                    )));
                };
                // Each value to the first argument giving it.
                let mut out = Pairs::new_in(arena);
                for (k, v) in pairs {
                    let mut seen = false;
                    for (w, _) in out.iter() {
                        if self.eq(w, &v)? {
                            seen = true;
                            break;
                        }
                    }
                    if !seen {
                        out.push((v, k));
                    }
                }
                Value::function(out).map_err(|e| EvalError::value(&e, self.loc))
            }
            _ => Err(self.internal("sets_and_functions")),
        }
    }

    /// Bitwise, Combinatorics' `choose`, DyadicRationals' `Reduce`,
    /// Statistics' `ChiSquare` and IOUtils' `atoi`.
    fn numbers(&self) -> Result<Value<'v>, Fail> {
        match self.op {
            Cm::BitAnd | Cm::BitOr | Cm::BitXor | Cm::ShiftR => {
                let name = match self.op {
                    Cm::BitAnd => "And",
                    Cm::BitOr => "Or",
                    Cm::BitXor => "Xor",
                    _ => "shiftR",
                };
                let a = self.int(&self.value(0)?, Some("first"), name, "integer")?;
                let b = self.int(&self.value(1)?, Some("second"), name, "integer")?;
                Ok(Value::Int(bitwise(self.op, a, b)))
            }
            Cm::BitNot => {
                let a = self.int(&self.value(0)?, None, "Not", "integer")?;
                Ok(Value::Int(bitwise(self.op, a, 0)))
            }
            Cm::Choose => {
                let nat = |v: &Value<'v>, which: &str| match v {
                    Value::Int(x) if *x >= 0 => Ok(*x),
                    other => Err(self.fail(wrong(
                        Some(which),
                        "choose",
                        "natural number",
                        &self.show(other),
                    ))),
                };
                let n = nat(&self.value(0)?, "first")?;
                let k = nat(&self.value(1)?, "second")?;
                binomial(n, k)
                    .map(Value::Int)
                    .ok_or_else(|| self.fail(format!("Overflow when computing {n}choose{k}")))
            }
            Cm::Reduce => self.reduce(),
            Cm::ChiSquare => self.chi_square(),
            Cm::Atoi => {
                let s = self.value(0)?;
                s.as_text(&self.model.symbols)
                    .and_then(parse_int)
                    .map(Value::Int)
                    .ok_or_else(|| self.fail(wrong(None, "atoi", "string", &self.show(&s))))
            }
            _ => Err(self.internal("numbers")),
        }
    }

    /// `Reduce(p)` of a record `[num |-> n, den |-> d]`: divided by their
    /// greatest common divisor, `p` itself when that is 1.
    fn reduce(&self) -> Result<Value<'v>, Fail> {
        let p = self.value(0)?;
        let symbols = &self.model.symbols;
        let (num_name, den_name) = (symbols.get("num"), symbols.get("den"));
        let field = |name: Option<Symbol>| -> Option<i32> {
            let (Value::Record(fields), Some(name)) = (p, name) else {
                return None;
            };
            match fields.iter().find(|(f, _)| *f == name)?.1 {
                Value::Int(n) => Some(n),
                _ => None,
            }
        };
        let (Some(num), Some(den), Some(num_name), Some(den_name)) =
            (field(num_name), field(den_name), num_name, den_name)
        else {
            return Err(self.fail(wrong(None, "Half", "record", &self.show(&p))));
        };
        match gcd(den, num) {
            Some(1) => Ok(p),
            Some(0) => Err(self.fail("/ by zero".to_owned())),
            Some(g) => {
                let mut out = Fields::with_capacity_in(2, self.arena());
                out.push((num_name, Value::Int(num / g)));
                out.push((den_name, Value::Int(den / g)));
                Value::record(out).map_err(|e| EvalError::value(&e, self.loc))
            }
            None => Err(self.fail(format!("overflow: gcd({den}, {num}) is 2^31"))),
        }
    }

    /// `ChiSquare(expected, actual, alpha)`: whether `actual` fits
    /// `expected` at significance `alpha`, a string.
    fn chi_square(&self) -> Result<Value<'v>, Fail> {
        let counts = |v: &Value<'v>, which: &str| -> Result<Vec<i32>, Fail> {
            let Some(pairs) = v.pairs() else {
                return Err(self.fail(wrong(Some(which), "ChiSquare", "function", &self.show(v))));
            };
            pairs
                .map(|(_, x)| match x {
                    Value::Int(n) => Ok(n),
                    other => Err(self.fail(format!(
                        "ChiSquare of a count that is not an integer: {}",
                        self.show(&other)
                    ))),
                })
                .collect()
        };
        let expected: Vec<f64> = counts(&self.value(0)?, "first")?
            .into_iter()
            .map(f64::from)
            .collect();
        let observed: Vec<i64> = counts(&self.value(1)?, "second")?
            .into_iter()
            .map(i64::from)
            .collect();
        let alpha = self.value(2)?;
        let text = alpha.as_text(&self.model.symbols).ok_or_else(|| {
            self.fail(wrong(
                Some("third"),
                "ChiSquare",
                "StringValue representing a double in (0, .5]",
                &self.show(&alpha),
            ))
        })?;
        let java = |m: String| self.fail(java_failure(self.op, &m));
        let alpha: f64 = text
            .trim()
            .parse()
            .map_err(|_| java(format!("For input string: \"{text}\"")))?;
        chi_square_rejects(&expected, &observed, alpha)
            .map(|rejects| Value::Bool(!rejects))
            .map_err(java)
    }

    /// Json's `ToJson`, `ToJsonArray`, `ToJsonObject`, `JsonSerialize` and
    /// `ndJsonSerialize`.
    fn json_writers(&self) -> Result<Value<'v>, Fail> {
        let arena = self.arena();
        let java = |m: String| self.fail(java_failure(self.op, &m));
        match self.op {
            Cm::ToJson(form) => {
                let v = self.value(0)?;
                let mut out = String::new();
                self.model.json(&v, form, &mut out, arena).map_err(java)?;
                Ok(Value::text(&out, &self.model.symbols, arena))
            }
            Cm::JsonSerialize(lines) => {
                let (file, v) = (self.value(0)?, self.value(1)?);
                let name = if lines {
                    "ndJsonSerialize"
                } else {
                    "JsonSerialize"
                };
                let Some(path) = file.as_text(&self.model.symbols) else {
                    return Err(self.fail(wrong(Some("first"), name, "string", &self.show(&file))));
                };
                let mut out = String::new();
                match (lines, v) {
                    (true, Value::Tuple(items)) => {
                        for item in items {
                            self.model
                                .json(item, Json::Any, &mut out, arena)
                                .map_err(java)?;
                            out.push('\n');
                        }
                    }
                    (false, Value::Tuple(_) | Value::Record(_)) => {
                        self.model
                            .json(&v, Json::Any, &mut out, arena)
                            .map_err(java)?;
                    }
                    _ => {
                        let what = if lines {
                            "sequence"
                        } else {
                            "sequence or record"
                        };
                        return Err(self.fail(wrong(Some("second"), name, what, &self.show(&v))));
                    }
                }
                std::fs::write(path, out).map_err(|e| java(format!("{path}: {e}")))?;
                Ok(Value::TRUE)
            }
            _ => Err(self.internal("json_writers")),
        }
    }
}

/// The position of the first item of `items` that `test` holds of.
fn first_index<'v, 'x>(
    items: impl Iterator<Item = (usize, &'x Value<'v>)>,
    mut test: impl FnMut(Value<'v>) -> Result<bool, Fail>,
) -> Result<Option<usize>, Fail>
where
    'v: 'x,
{
    for (i, &v) in items {
        if test(v)? {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

/// `items` without the one at `at`, if any.
fn without<'v>(items: &[Value<'v>], at: Option<usize>, arena: &'v Bump) -> Value<'v> {
    let Some(at) = at else {
        return Value::Tuple(arena.alloc_slice_copy(items));
    };
    let mut kept = Values::with_capacity_in(items.len() - 1, arena);
    kept.extend(
        items
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != at)
            .map(|(_, &v)| v),
    );
    Value::tuple(kept)
}

/// The next permutation of `order` in lexicographic order; false after the
/// last.
fn next_permutation(order: &mut [usize]) -> bool {
    let Some(i) = (1..order.len()).rev().find(|&i| order[i - 1] < order[i]) else {
        return false;
    };
    let pivot = i - 1;
    let Some(j) = (i..order.len()).rev().find(|&j| order[j] > order[pivot]) else {
        return false;
    };
    order.swap(pivot, j);
    order[i..].reverse();
    true
}

#[cfg(test)]
#[path = "community_tests.rs"]
mod community_tests;
