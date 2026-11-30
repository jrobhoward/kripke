//! The plan of a search: what the configuration asks for, resolved
//! against the model (initial predicate, actions, invariants, properties
//! divided as TLC divides them, constraints, symmetry, goals).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

use kripke_cfg::Config;
use kripke_eval::{Action, EvalError, Live, Model, Pred};
use kripke_ir::{Arg, BuiltIn, Expr, ExprKind, Level as ExprLevel, OpRef};
use kripke_value::{Bump, Symbol, Value, elements};

use crate::error::{CheckError, ConfigError, SymmetryError, TemporalError, Unsupported};
use crate::fingerprint::Fingerprinter;
use crate::liveness::Liveness;

use super::{Options, Shown};

/// A part of a property, as TLC divides one (its implied inits,
/// invariants and actions, and the temporal formulas left), each part
/// named as TLC names it: the property's name when it is the whole
/// property, else its location.
pub(super) enum Part<'a> {
    /// A state predicate, of the initial states.
    Init(String, &'a Expr),
    /// `[]P`, `P` a state predicate: an invariant.
    Invariant(String, &'a Expr),
    /// `[][A]_v`: of every step.
    Step(String, &'a Expr),
    /// Anything else: for liveness.
    Temporal(&'a Expr),
}

/// Where [`split_live`] puts what it divides.
pub(super) struct LiveParts<'p, 'a> {
    pub(super) inits: &'p mut Vec<(String, Check<'a>)>,
    pub(super) invariants: &'p mut Vec<(String, Check<'a>)>,
    pub(super) steps: &'p mut Vec<(String, Check<'a>)>,
    pub(super) rest: &'p mut Vec<Live<'a>>,
}

/// A property's expanded formula divided as [`property_parts`] divides
/// its expression: a state predicate of the initial states, `[]` of one an
/// invariant, `[][A]_v` of each step, the rest left to liveness. A part is
/// named by its location, or by the property's name when it is the whole.
pub(super) fn split_live<'a>(live: Live<'a>, name: &str, whole: bool, out: &mut LiveParts<'_, 'a>) {
    let label = |p: &Pred<'_>| {
        if whole {
            name.to_owned()
        } else {
            p.location().unwrap_or_else(|| p.text.clone())
        }
    };
    match live {
        Live::And(parts) => {
            for part in parts {
                split_live(part, name, false, out);
            }
        }
        Live::Pred(p) if !p.action => out.inits.push((label(&p), Check::Pred(Box::new(p)))),
        Live::Always(inner) => match *inner {
            Live::Pred(p) if !p.action => {
                out.invariants.push((label(&p), Check::Pred(Box::new(p))));
            }
            Live::Pred(p) if p.is_square() => out.steps.push((label(&p), Check::Pred(Box::new(p)))),
            other => out.rest.push(Live::Always(Box::new(other))),
        },
        other => out.rest.push(other),
    }
}

/// The name TLC gives property `name`, `e`, where it is `[]` of a state
/// predicate: that of the innermost definition, applied to arguments or
/// not, whose body it is, through definitions whose bodies are each the
/// application of the next; `name` where `e` is no such definition's.
fn always_name(model: &Model, name: &str, e: &Expr) -> String {
    let mut shown = name;
    let mut e = e;
    for _ in 0..64 {
        match &e.kind {
            ExprKind::Label { body, .. } => e = body,
            ExprKind::Apply {
                op: OpRef::Def(d), ..
            } if model.spec().standard_module(*d).is_none() => {
                let def = model.spec().def(*d);
                shown = &def.name;
                e = &def.body;
            }
            ExprKind::Apply {
                op: OpRef::BuiltIn(BuiltIn::Always),
                ..
            } => return shown.to_owned(),
            _ => break,
        }
    }
    name.to_owned()
}

/// The parts of property `e`, conjunctions and definitions without
/// parameters looked through, into `out`.
pub(super) fn property_parts<'a>(
    model: &'a Model,
    name: &str,
    e: &'a Expr,
    out: &mut Vec<Part<'a>>,
) {
    let state_level =
        |x: &Expr| matches!(x.level, None | Some(ExprLevel::Constant | ExprLevel::State));
    let label = || name.to_owned();
    if e.level != Some(ExprLevel::Temporal) {
        if state_level(e) {
            out.push(Part::Init(label(), e));
        } else {
            out.push(Part::Temporal(e));
        }
        return;
    }
    match &e.kind {
        ExprKind::Label { body, .. } => property_parts(model, name, body, out),
        ExprKind::Apply { op, args, .. } => match (op, args.as_slice()) {
            (OpRef::BuiltIn(BuiltIn::And | BuiltIn::ConjList), parts) => {
                for part in parts {
                    if let Arg::Expr(x) = part {
                        let at = x
                            .loc
                            .as_ref()
                            .map_or_else(|| name.to_owned(), ToString::to_string);
                        property_parts(model, &at, x, out);
                    } else {
                        out.push(Part::Temporal(e));
                        return;
                    }
                }
            }
            (OpRef::BuiltIn(BuiltIn::Always), [Arg::Expr(inner)]) => match inner.as_apply() {
                Some((OpRef::BuiltIn(BuiltIn::SquareAct), _, _)) => {
                    out.push(Part::Step(label(), inner));
                }
                _ if state_level(inner) => out.push(Part::Invariant(label(), inner)),
                _ => out.push(Part::Temporal(e)),
            },
            (OpRef::Def(d), []) if model.spec().def(*d).params.is_empty() => {
                property_parts(model, name, &model.spec().def(*d).body, out);
            }
            _ => out.push(Part::Temporal(e)),
        },
        _ => out.push(Part::Temporal(e)),
    }
}

/// A predicate the search checks: an expression of the root module, or
/// a property's predicate with the environment it was written in (under
/// an instance's substitutions: `Refines == A!Spec`).
pub(super) enum Check<'a> {
    Expr(&'a Expr),
    Pred(Box<Pred<'a>>),
}

impl<'a> Check<'a> {
    pub(super) fn holds<'v>(
        &'a self,
        model: &'a Model,
        s: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<bool, EvalError>
    where
        'a: 'v,
    {
        match self {
            Self::Expr(e) => model.holds(e, s, arena),
            Self::Pred(p) => model.pred_holds(p, s, None, arena),
        }
    }

    pub(super) fn holds_on_step<'v>(
        &'a self,
        model: &'a Model,
        s: &[Value<'v>],
        t: &[Value<'v>],
        arena: &'v Bump,
    ) -> Result<bool, EvalError>
    where
        'a: 'v,
    {
        match self {
            Self::Expr(e) => model.holds_on_step(e, s, t, arena),
            Self::Pred(p) => model.pred_holds(p, s, Some(t), arena),
        }
    }
}

/// What the configuration asks for, resolved against the model.
pub(super) struct Plan<'a> {
    pub(super) init: Vec<&'a Expr>,
    pub(super) actions: Vec<Action<'a>>,
    pub(super) invariants: Vec<(String, Check<'a>)>,
    /// Properties' state predicates, of the initial states.
    pub(super) implied_inits: Vec<(String, Check<'a>)>,
    pub(super) properties: Vec<(String, Check<'a>)>,
    pub(super) constraints: Vec<&'a Expr>,
    pub(super) action_constraints: Vec<&'a Expr>,
    /// `ALIAS`: how a counterexample's states are shown.
    pub(super) alias: Option<&'a Expr>,
    /// `VIEW`: what of a state its fingerprint is taken of.
    pub(super) view: Option<&'a Expr>,
    /// The liveness properties, if any.
    pub(super) live: Option<Liveness<'a>>,
    /// A liveness predicate reads a count of the search (`TLCGet("queue")`),
    /// which TLC reads where it adds a state to the behavior graph: the
    /// search goes a state at a time to give it TLC's value there.
    pub(super) counts_in_liveness: bool,
    /// TLC's warnings of constant-level invariants that hold, before
    /// anything else it prints.
    pub(super) level_warnings: Vec<String>,
    /// TLC's warning of liveness properties under a specification
    /// without fairness, naming it, or without a specification.
    pub(super) unfair: Option<String>,
    pub(super) fingerprints: Fingerprinter,
    pub(super) check_deadlock: bool,
    /// `-continue`: an invariant's violation is reported and the search
    /// goes on.
    pub(super) continue_after: bool,
    /// `-view` and `-difftrace`: how a counterexample's states are printed.
    pub(super) shown: Shown,
    /// `-dump dot` with labels or colors: phase 1 records each successor's
    /// action.
    pub(super) dump_actions: bool,
    /// `-dump`: phase 1 keeps each state not seen before, to write it.
    pub(super) dump_states: bool,
    /// `-dump dot,constrained`: the steps outside the constraints too.
    pub(super) dump_constrained: bool,
    /// The reachability goals: name as given, predicate, negated.
    pub(super) goals: Vec<(String, &'a Expr, bool)>,
    /// `POSTCONDITION`: each name and the body of the definition it names,
    /// evaluated after a search that found nothing.
    pub(super) postconditions: Vec<(String, &'a Expr)>,
    /// The goals not yet reached, a bit each: phase 1 evaluates only
    /// those. Read while phase 2 of the batch before may still clear
    /// bits, which only spares evaluating a goal reached earlier in
    /// TLC's order.
    pub(super) goals_left: AtomicU64,
}

/// The body of the definition `name` names in the configuration as a
/// `kind` (TLC's word for the entry: "invariant", "view function").
pub(super) fn body<'a>(
    model: &'a Model,
    name: &kripke_cfg::Name,
    kind: &'static str,
) -> Result<&'a Expr, CheckError> {
    model
        .def(&name.text)
        .map(|d| &model.spec().def(d).body)
        .ok_or_else(|| {
            CheckError::Config(ConfigError::NoDefinition {
                kind,
                name: name.text.clone(),
            })
        })
}

/// TLC's checks of the configuration's invariants, properties and
/// constraints before the search, and its warnings, in its order: an
/// invariant with primes or temporal operators refused, a property of
/// action level refused and one of state level warned of, and
/// of a constant one that kripke keeps ([`Model::kept_constant`]), as TLC
/// evaluates such definitions first: false refused, true warned of when an
/// invariant; one that fails to evaluate is left to the search, as TLC
/// leaves it. Expressions whose level is not known (SANY's export) are
/// left to the search too.
fn levels(model: &Model, config: &Config) -> Result<Vec<String>, CheckError> {
    let mut warnings = Vec::new();
    let value = |name: &kripke_cfg::Name, e: &Expr| -> Option<bool> {
        if e.level != Some(ExprLevel::Constant) || !model.kept_constant(&name.text) {
            return None;
        }
        match model.constant(e, &Bump::new()) {
            Ok(Value::Bool(b)) => Some(b),
            _ => None,
        }
    };
    for name in &config.invariants {
        let e = body(model, name, "invariant")?;
        if let Some(level @ (ExprLevel::Action | ExprLevel::Temporal)) = e.level {
            return Err(CheckError::NotStatePredicate {
                name: name.text.clone(),
                primed: level == ExprLevel::Action,
            });
        }
        match value(name, e) {
            Some(false) => {
                return Err(ConfigError::ConstantFalse {
                    what: "invariant",
                    name: name.text.clone(),
                }
                .into());
            }
            Some(true) => warnings.push(format!(
                "The invariant {} is a constant-level formula (i.e., it contains no variables, \
                 primes, or temporal operators) and evaluates to TRUE. To assert constant-level \
                 formulas in your spec, use ASSUME ConstInv. If you optionally want to give the \
                 assumption a name, write ASSUME YourAssumption == ConstInv instead. See \
                 https://explain.tlapl.us/assumptions-and-invariants for additional details.",
                name.text
            )),
            None => {}
        }
    }
    // A property of state level is checked at the initial states only, as
    // TLC warns; one of action level TLC refuses.
    for name in &config.properties {
        let e = body(model, name, "property")?;
        match e.level {
            Some(ExprLevel::Action) => {
                return Err(ConfigError::ActionProperty {
                    name: name.text.clone(),
                    at: e
                        .loc
                        .as_ref()
                        .map_or_else(|| "?".to_owned(), ToString::to_string),
                }
                .into());
            }
            Some(ExprLevel::State) => warnings.push(format!(
                "The formula {n} is a state-level formula, but it was used as a PROPERTY (or \
                 PROPERTIES), where a temporal formula is typically expected. State-level \
                 formulas used as PROPERTY or PROPERTIES are only checked in the initial state. \
                 To verify that the formula {n} holds in all states of every behavior, use \
                 INVARIANT {n} instead. Alternatively, applying the \"always\" temporal operator \
                 ([]) to the state-level formula {n} changes it into a temporal formula, \
                 asserting that {n} holds in all states of every behavior. See \
                 https://explain.tlapl.us/invariants-and-properties for additional details.",
                n = name.text
            )),
            _ => {}
        }
    }
    for (what, names) in [
        ("constraint", &config.constraints),
        ("action constraint", &config.action_constraints),
    ] {
        for name in names {
            if value(name, body(model, name, what)?) == Some(false) {
                return Err(ConfigError::ConstantFalse {
                    what,
                    name: name.text.clone(),
                }
                .into());
            }
        }
    }
    Ok(warnings)
}

pub(super) fn plan<'a>(
    model: &'a Model,
    config: &Config,
    options: &Options,
) -> Result<Plan<'a>, CheckError> {
    for (present, what) in [
        (config.periodic.is_some(), "_PERIODIC"),
        (config.rl_reward.is_some(), "_RL_REWARD"),
        (!config.possible.is_empty(), "_POSSIBLE"),
    ] {
        if present {
            return Err(Unsupported::Section(what).into());
        }
    }
    // TLC's checks of the configuration's formulas come first.
    let level_warnings = levels(model, config)?;
    let behavior = model.behavior(config)?;
    // No initial predicate either: a model of assumptions alone.
    if behavior.next.is_none() && !behavior.init.is_empty() {
        return Err(CheckError::NoNext);
    }
    let mut properties = Vec::new();
    let mut implied_inits = Vec::new();
    let mut implied_invariants = Vec::new();
    let mut liveness = Vec::new();
    for name in &config.properties {
        let mut parts = Vec::new();
        let invariants_before = implied_invariants.len();
        let expr = body(model, name, "property")?;
        property_parts(model, &name.text, expr, &mut parts);
        let mut temporal = Vec::new();
        let mut lives = Vec::new();
        for part in parts {
            match part {
                Part::Init(n, e) => implied_inits.push((n, Check::Expr(e))),
                Part::Invariant(n, e) => implied_invariants.push((n, Check::Expr(e))),
                Part::Step(n, e) => properties.push((n, Check::Expr(e))),
                Part::Temporal(e) => lives.push(model.temporal(e)?),
            }
        }
        // The same division of what is left, expanded: through an
        // instance's substitutions (`Refines == A!Spec`), as TLC divides.
        let whole = lives.len() == 1;
        for live in lives {
            split_live(
                live,
                &name.text,
                whole,
                &mut LiveParts {
                    inits: &mut implied_inits,
                    invariants: &mut implied_invariants,
                    steps: &mut properties,
                    rest: &mut temporal,
                },
            );
        }
        // `[]P` of a state predicate checked as an invariant: TLC names it
        // after the innermost definition whose body it is (`A` for `B ==
        // A(s)`, `A(a) == [](a < 5)`).
        let shown = always_name(model, &name.text, expr);
        for (n, _) in &mut implied_invariants[invariants_before..] {
            if *n == name.text {
                n.clone_from(&shown);
            }
        }
        match temporal.len() {
            0 => {}
            1 => liveness.extend(temporal.into_iter().map(|t| (name.text.clone(), t))),
            _ => liveness.push((name.text.clone(), Live::And(temporal))),
        }
    }
    let live = if liveness.is_empty() {
        None
    } else {
        let fairness = behavior
            .fairness
            .iter()
            .map(|f| model.temporal(f))
            .collect::<Result<Vec<_>, _>>()?;
        let mut live = Liveness::new(liveness, fairness).map_err(|e| match e {
            TemporalError::Property { why, .. } if *why == TemporalError::ActionForm => {
                CheckError::ActionForm
            }
            other => Unsupported::Temporal(other).into(),
        })?;
        if let Some(next) = behavior.next {
            live.mark_next(model, next);
        }
        Some(live)
    };
    let counts_in_liveness = live.as_ref().is_some_and(|l| l.reads_counts(model));
    let mut perms = Vec::new();
    if let Some(name) = &config.symmetry {
        let arena = Bump::new();
        let set = model.constant(body(model, name, "symmetry function")?, &arena)?;
        let refuse = |why| ConfigError::Symmetry {
            name: name.text.clone(),
            why,
        };
        let items = elements(&set, &arena).map_err(|e| refuse(SymmetryError::Elements(e)))?;
        for perm in items {
            let pairs = perm
                .pairs()
                .ok_or_else(|| refuse(SymmetryError::NotPermutations))?;
            let mut map = Vec::new();
            for (from, to) in pairs {
                let Value::Model { name: symbol, .. } = from else {
                    return Err(refuse(SymmetryError::NotModelValues).into());
                };
                map.push((symbol, model.keep_value(&to)));
            }
            perms.push(map);
        }
        perms = subgroup(&perms).map_err(refuse)?;
    }
    Ok(Plan {
        level_warnings,
        init: behavior.init,
        actions: match behavior.next {
            Some(next) => model.split(next, behavior.next_name.as_deref())?,
            None => Vec::new(),
        },
        // TLC checks the properties' invariants after the configuration's.
        invariants: config
            .invariants
            .iter()
            .map(|n| Ok((n.text.clone(), Check::Expr(body(model, n, "invariant")?))))
            .chain(implied_invariants.into_iter().map(Ok))
            .collect::<Result<_, CheckError>>()?,
        implied_inits,
        properties,
        constraints: config
            .constraints
            .iter()
            .map(|n| body(model, n, "constraint"))
            .collect::<Result<_, _>>()?,
        action_constraints: config
            .action_constraints
            .iter()
            .map(|n| body(model, n, "action constraint"))
            .collect::<Result<_, _>>()?,
        alias: config
            .alias
            .as_ref()
            .map(|n| body(model, n, "alias"))
            .transpose()?,
        view: config
            .view
            .as_ref()
            .map(|n| body(model, n, "view function"))
            .transpose()?,
        unfair: match (&live, &config.specification) {
            (Some(_), None) => Some(
                "Temporal properties (PROPERTY or PROPERTIES) are being verified without a \
                 behavior specification (SPECIFICATION). Only INIT and NEXT have been provided. \
                 This is likely to result in (trivial) counterexamples showing infinite \
                 stuttering following the initial state. It is recommended to use SPECIFICATION \
                 Spec, with Spec asserting a suitable fairness constraint (compare Chapter 8, \
                 page 87ff of Specifying Systems at \
                 https://lamport.azurewebsites.net/tla/book.html)."
                    .to_owned(),
            ),
            (Some(_), Some(name)) if behavior.fairness.is_empty() => {
                let at = model
                    .def(&name.text)
                    .and_then(|d| model.spec().def(d).loc.as_ref())
                    .map_or_else(|| "?".to_owned(), ToString::to_string);
                Some(format!(
                    "Temporal properties (PROPERTY or PROPERTIES) are being verified without a \
                     fairness constraint conjoined to the behavior specification {n} defined at \
                     {at}. This may lead to trivial counterexamples in which the system exhibits \
                     infinite stuttering immediately after the initial state. To avoid this, it \
                     is recommended to conjoin a suitable fairness constraint to {n} (compare \
                     Chapter 8, page 87ff of Specifying Systems at \
                     https://lamport.azurewebsites.net/tla/book.html).",
                    n = name.text
                ))
            }
            _ => None,
        },
        // Under `SYMMETRY` or `VIEW` a state stands for others: a tableau's
        // predicates are taken of each very successor, as TLC.
        live: live.map(|mut l| {
            l.actual_targets = !perms.is_empty() || config.view.is_some();
            l
        }),
        counts_in_liveness,
        fingerprints: Fingerprinter::new(options.fp_seed, perms),
        check_deadlock: options.check_deadlock && config.check_deadlock != Some(false),
        continue_after: options.continue_after,
        shown: shown(options, config)?,
        dump_actions: options
            .dump
            .as_ref()
            .and_then(|d| d.dot)
            .is_some_and(|d| d.action_labels || d.colorize),
        dump_states: options.dump.is_some(),
        dump_constrained: options
            .dump
            .as_ref()
            .and_then(|d| d.dot)
            .is_some_and(|d| d.constrained),
        goals: goals(model, options)?,
        postconditions: config
            .postconditions
            .iter()
            .map(|n| Ok((n.text.clone(), body(model, n, "post condition")?)))
            .collect::<Result<_, CheckError>>()?,
        goals_left: AtomicU64::new(match options.goals.len() {
            64 => u64::MAX,
            n => (1u64 << n) - 1,
        }),
    })
}

/// `-view` and `-difftrace` as given, refused together with `ALIAS`: TLC
/// prints only a trace's first state then.
fn shown(options: &Options, config: &Config) -> Result<Shown, CheckError> {
    if options.shown.diff && config.alias.is_some() {
        return Err(Unsupported::DiffTraceWithAlias.into());
    }
    Ok(options.shown)
}

/// The reachability goals, resolved: each name, the predicate it names,
/// and whether it is negated (`~P`).
pub(super) fn goals<'a>(
    model: &'a Model,
    options: &Options,
) -> Result<Vec<(String, &'a Expr, bool)>, CheckError> {
    if options.goals.len() > 64 {
        return Err(ConfigError::TooManyGoals(64).into());
    }
    if !options.goals.is_empty() && options.recover {
        return Err(Unsupported::ReachWith("recover").into());
    }
    options
        .goals
        .iter()
        .map(|g| {
            let (negated, name) = match g.strip_prefix('~') {
                Some(rest) => (true, rest.trim()),
                None => (false, g.trim()),
            };
            let def = model
                .def(name)
                .ok_or_else(|| ConfigError::NoGoal(name.to_owned()))?;
            Ok((g.clone(), &model.spec().def(def).body, negated))
        })
        .collect()
}

/// The goals not yet reached that hold in `state`, a bit each.
pub(super) fn goal_bits<'a, 'v>(
    model: &'a Model,
    plan: &Plan<'a>,
    arena: &'v Bump,
    state: &[Value<'v>],
) -> Result<u64, EvalError>
where
    'a: 'v,
{
    let left = plan.goals_left.load(Ordering::Relaxed);
    let mut bits = 0;
    for (i, (_, p, negated)) in plan.goals.iter().enumerate() {
        if left & (1 << i) != 0 && model.holds(p, state, arena)? != *negated {
            bits |= 1 << i;
        }
    }
    Ok(bits)
}

/// The group the permutations `generators` generate, as TLC's
/// `MVPerm.permutationSubgroup` makes it: every composition of them, the
/// identity included, each once. A `SYMMETRY` set need not be a group
/// (`Permutations(Nodes) \cup Permutations(Values)` lacks the
/// permutations that move both), and the least fingerprint is taken over
/// the group.
///
/// # Errors
///
/// [`SymmetryError::NotModelValues`] when a permutation maps a model
/// value to something else.
pub(super) fn subgroup(
    generators: &[Vec<(Symbol, Value<'static>)>],
) -> Result<Vec<Vec<(Symbol, Value<'static>)>>, SymmetryError> {
    type Perm = BTreeMap<Symbol, Symbol>;
    // Each image's value, to give the group's permutations back as values.
    let mut values: BTreeMap<Symbol, Value<'static>> = BTreeMap::new();
    let mut gens: Vec<Perm> = Vec::new();
    for g in generators {
        let mut perm = Perm::new();
        for (from, to) in g {
            let Value::Model { name, .. } = to else {
                return Err(SymmetryError::NotModelValues);
            };
            values.insert(*name, *to);
            if from != name {
                perm.insert(*from, *name);
            }
        }
        gens.push(perm);
    }
    let compose = |g: &Perm, p: &Perm| -> Perm {
        let mut out = Perm::new();
        for &s in g.keys().chain(p.keys()) {
            let mid = p.get(&s).copied().unwrap_or(s);
            let to = g.get(&mid).copied().unwrap_or(mid);
            if to != s {
                out.insert(s, to);
            }
        }
        out
    };
    let mut group: BTreeSet<Perm> = BTreeSet::from([Perm::new()]);
    let mut frontier: Vec<Perm> = vec![Perm::new()];
    while let Some(p) = frontier.pop() {
        for g in &gens {
            let q = compose(g, &p);
            if group.insert(q.clone()) {
                frontier.push(q);
            }
        }
    }
    Ok(group
        .into_iter()
        .map(|p| {
            p.into_iter()
                .filter_map(|(from, to)| Some((from, *values.get(&to)?)))
                .collect()
        })
        .collect())
}

/// The root module and the modules it extends, directly or not: those
/// whose assumptions TLC checks. A module only instantiated is not one
/// (its assumptions are about its own parameters, not the substitutes).
pub(super) fn extended(spec: &kripke_ir::Spec) -> Vec<&kripke_ir::Module> {
    let mut out: Vec<&kripke_ir::Module> = Vec::new();
    let mut todo = vec![spec.root_module()];
    while let Some(m) = todo.pop() {
        if out.iter().any(|seen| std::ptr::eq(*seen, m)) {
            continue;
        }
        out.push(m);
        todo.extend(
            m.extends
                .iter()
                .filter_map(|name| spec.modules.iter().find(|x| &x.name == name)),
        );
    }
    // In the export's order, as before.
    spec.modules
        .iter()
        .filter(|m| out.iter().any(|seen| std::ptr::eq(*seen, *m)))
        .collect()
}
