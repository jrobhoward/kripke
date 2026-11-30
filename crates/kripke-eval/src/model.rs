//! A specification bound to a configuration: constants, overrides,
//! variables, interned strings, and the standard operators recognized.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use kripke_cfg::{CfgValue, Config, ConstantEntry, Name};
use kripke_ir::{
    Arg, Bound, BuiltIn, DeclId, DefId, Expr, ExprKind, Level, ModuleId, OpRef, ParamId, Spec,
    Subst,
};
use kripke_value::{Bump, Herd, Symbol, Symbols, Value, Values, pprint};

use crate::error::{BindError, EvalError};
use crate::fold::Folded;
use crate::stdlib::StdOp;

/// A state kept past the evaluation that made it, in the model's arena
/// ([`Model::keep`]): one value per variable, in [`Model::variables`]'
/// order.
pub type State = &'static [Value<'static>];

/// A configuration's `c <- d` with `d` a declared constant: `c` as a
/// constant or a definition, `d`, and the two names as written.
type ByConstant<'c> = (Option<DeclId>, Option<DefId>, DeclId, &'c Name, &'c Name);

/// One point of an operator given point by point in the configuration
/// (`F(a, b) = v`): its arguments and its value.
pub(crate) type Point = (&'static [Value<'static>], Value<'static>);

/// What a constant is bound to.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ConstBinding {
    /// `c = v`.
    Value(Value<'static>),
    /// `F(a) = v`, `F(b) = w`, ...: the points, in the configuration's
    /// order, as TLC shows them.
    Table(&'static [Point]),
    /// `c <- d`: the definition `d`.
    Def(DefId),
}

/// What replaces a definition.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Override {
    /// `Op = v` in the configuration.
    Value(Value<'static>),
    /// `Op(a) = v`, `Op(b) = w`, ... in the configuration.
    Table(&'static [Point]),
    /// `Op <- Other`.
    Def(DefId),
}

/// The parts of a specification the search needs: the initial
/// predicate's conjuncts, the next-state action, and fairness.
#[derive(Debug, Clone)]
pub struct Behavior<'a> {
    /// The initial predicate, as conjuncts.
    pub init: Vec<&'a Expr>,
    /// The next-state action, if the specification has one.
    pub next: Option<&'a Expr>,
    /// The configuration's `NEXT` name, TLC's label of an action that is
    /// the next-state action's body whole.
    pub next_name: Option<String>,
    /// The `v` of `[][Next]_v`, when the specification gives it.
    pub vars: Option<&'a Expr>,
    /// `WF_v(A)`, `SF_v(A)` and `\A x \in S : WF...` conjuncts.
    pub fairness: Vec<&'a Expr>,
}

/// A specification bound to a configuration.
#[derive(Debug)]
pub struct Model {
    pub(crate) spec: Spec,
    pub(crate) symbols: Symbols,
    pub(crate) constants: Vec<Option<ConstBinding>>,
    /// Each definition's replacement from the configuration, by [`DefId`].
    pub(crate) overrides: Vec<Option<Override>>,
    /// Each string literal's symbol, by [`kripke_ir::StrId`].
    pub(crate) literals: Vec<Symbol>,
    pub(crate) std_ops: Vec<Option<StdOp>>,
    pub(crate) variables: Vec<DeclId>,
    pub(crate) slots: Vec<Option<usize>>,
    pub(crate) cache: Vec<OnceLock<Value<'static>>>,
    /// The constant subexpressions evaluated once ([`crate::fold`]).
    pub(crate) folded: Folded,
    /// The definitions TLC computes once, as constants: those of a
    /// module (not of a `LET`, whose body may use the parameters around
    /// it), with no parameters, at constant level.
    pub(crate) precomputed: Vec<bool>,
    /// The definitions of a `LET` (not of a module), which may be bound
    /// in an environment where the `LET` is entered.
    pub(crate) let_defs: Vec<bool>,
    /// The definitions whose value a subset loop may keep while the state
    /// stays the same ([`crate::eval::Memo`]): without parameters, of a
    /// module rather than a `LET` or an instance with substitutions, not
    /// computed once as a constant, not replaced by the configuration, and
    /// reaching no operator that prints, reads the run or draws at random.
    pub(crate) memoizable: Vec<bool>,
    /// The definitions that print, read the run's state or draw at random,
    /// themselves or through what they use.
    pub(crate) impure: Vec<bool>,
    /// The variables each definition reads, by slot, in its body or
    /// through the definitions and replaced constants it uses; `None`
    /// where it reads one without a slot of its own (an instance's,
    /// through its substitutions). An action's loop over a variable's next
    /// values keeps a definition's value only where these had theirs when
    /// it began ([`crate::eval::Frames::begin_loop`]).
    pub(crate) reads: Vec<Option<Box<[usize]>>>,
    /// Whether each definition reads the next state itself (a prime,
    /// `UNCHANGED`, an action's `[A]_v`, `ENABLED`) or through the
    /// definitions it uses: its level does not tell (`x' * 2` is of
    /// constant level, the standard `a*b == TRUE` weighing neither).
    pub(crate) primes: Vec<bool>,
    /// The constants and variables some `INSTANCE` substitutes, by
    /// [`DeclId`]: a reference to one looks for its substitution first.
    pub(crate) substituted: Vec<bool>,
    /// For an `ENABLED` walk, a slot after the state's variables for each
    /// instantiated module's variable an `INSTANCE` substitutes: TLC's
    /// `enabled` takes `x' = e` as an assignment to such a variable
    /// (`getPrimedVar` with its cutoff), not to what it stands for.
    pub(crate) ghosts: Vec<Option<usize>>,
    /// The arena of the values that outlive an evaluation: the
    /// configuration's, definitions computed once, the bound values of
    /// split actions, and the states [`Model::keep`] keeps. Made for the
    /// model and never freed, so that these values are shared by every
    /// thread without counts (DESIGN.md, "Values in arenas").
    pub(crate) herd: &'static Herd,
}

impl Model {
    /// Binds `spec`'s constants and overrides from `config`, and interns
    /// strings: the configuration's first, as TLC does, then the
    /// specification's literals in definition order ([`Model::new_ordered`]
    /// takes TLC's whole order instead).
    ///
    /// # Errors
    ///
    /// [`EvalError::Config`] for a constant the configuration does not
    /// give a value, a name that is neither a constant nor a definition, a
    /// replacement naming no definition, or a value that is not a value
    /// (`{1, "a"}`); [`EvalError::Unsupported`] for entries kripke does not
    /// bind yet (module-scoped ones, operator definitions with arguments).
    pub fn new(spec: Spec, config: &Config) -> Result<Self, EvalError> {
        Self::new_ordered(spec, config, &[])
    }

    /// As [`Model::new`], interning `order` first: TLC's intern order
    /// (`kripke_syntax::tlc_string_order`), so that strings and model values
    /// compare as in TLC.
    ///
    /// # Errors
    ///
    /// As [`Model::new`].
    pub fn new_ordered(spec: Spec, config: &Config, order: &[String]) -> Result<Self, EvalError> {
        let mut symbols = Symbols::new();
        for text in order {
            symbols.intern(text);
        }
        for entry in &config.constants {
            if let ConstantEntry::Value { value, args, .. } = entry {
                args.iter().for_each(|a| intern_cfg(&mut symbols, a));
                intern_cfg(&mut symbols, value);
            }
        }
        for def in &spec.defs {
            intern_literals(&mut symbols, &spec.strings, &def.body);
        }
        for module in &spec.modules {
            for assume in &module.assumes {
                intern_literals(&mut symbols, &spec.strings, &assume.body);
            }
        }
        // Every literal is interned by now; this only looks them up.
        let literals = spec.strings.iter().map(|t| symbols.intern(t)).collect();

        // A standard operator kripke does not implement itself is refused,
        // except Bags': TLC implements them in Java as their TLA+
        // definitions say, so their definitions are evaluated.
        let std_ops = (0..spec.defs.len())
            .map(|i| {
                let id = DefId::new(i);
                let def = spec.def(id);
                // The CommunityModules operators TLC implements in Java,
                // by module and name as TLC binds them, whose definitions
                // it cannot evaluate (`\E p \in Path(G)` over `Seq`).
                // An instance's copy (`D!AreConnectedIn`) is known by where
                // its body is written, as a standard module's is.
                let module = def
                    .body
                    .loc
                    .as_ref()
                    .map_or(spec.module(def.module).name.as_str(), |l| &*l.module);
                let name = def.name.rsplit('!').next().unwrap_or(&def.name);
                let undirected = match module {
                    "Graphs" => Some(false),
                    "UndirectedGraphs" => Some(true),
                    _ => None,
                };
                if module == "IOUtils" && name == "IOEnv" && def.params.is_empty() {
                    return Some(StdOp::IoEnv);
                }
                // What TLC's Java overrides of IOUtils and CSV do (run a
                // process, read or write a file), refused by name: their
                // definitions are placeholders.
                if REFUSED_COMMUNITY.contains(&(module, name)) {
                    return Some(StdOp::Unsupported);
                }
                // `CausalOrder`'s definition, a `CHOOSE` over every
                // function from the log's indices to its lines, is TLC's
                // Java override instead (`vclock`).
                if module == "VectorClocks" && name == "CausalOrder" && def.params.len() == 4 {
                    return Some(StdOp::CausalOrder);
                }
                // SequencesExt's two overrides TLC declares with
                // `@Evaluation`, which take strings too.
                if module == "SequencesExt" && def.params.len() == 3 {
                    match name {
                        "ReplaceAllSubSeqs" => return Some(StdOp::ReplaceSubSeq(true)),
                        "ReplaceFirstSubSeq" => return Some(StdOp::ReplaceSubSeq(false)),
                        _ => {}
                    }
                }
                if module == "Json" && def.params.len() == 1 {
                    match name {
                        "JsonDeserialize" => return Some(StdOp::JsonDeserialize(false)),
                        "ndJsonDeserialize" => return Some(StdOp::JsonDeserialize(true)),
                        _ => {}
                    }
                }
                if let Some(op) = crate::community::bind(module, name, def.params.len()) {
                    return Some(StdOp::Community(op));
                }
                if let Some(u) = undirected {
                    match (name, def.params.len(), u) {
                        ("AreConnectedIn", 3, _) => return Some(StdOp::AreConnectedIn(u)),
                        ("SimplePath", 1, _) => return Some(StdOp::SimplePath(u)),
                        ("ConnectedComponents", 1, true) => {
                            return Some(StdOp::ConnectedComponents);
                        }
                        _ => {}
                    }
                }
                spec.standard_module(id).and_then(|module| {
                    // By its name in the standard module: a named
                    // instance's copy is `S!Len` (`S == INSTANCE Sequences`).
                    let op = StdOp::from_name(name, def.params.len());
                    // Evaluated from their definitions, which say all they
                    // are: Bags' operators but `IsABag`, and TLCExt's
                    // `AssertEq`.
                    let defined = module == "Bags" || (module == "TLCExt" && name == "AssertEq");
                    (!(defined && matches!(op, StdOp::Unsupported))).then_some(op)
                })
            })
            .collect();
        let root = spec.root_module();
        let variables = root.variables.clone();
        let mut slots = vec![None; spec.decls.len()];
        for (slot, &v) in variables.iter().enumerate() {
            slots[v.index()] = Some(slot);
        }
        let cache = (0..spec.defs.len()).map(|_| OnceLock::new()).collect();
        // The constants and variables an `INSTANCE` substitutes, and the
        // modules they are visible in (whose definitions are not kept from
        // one evaluation in a subset loop to the next).
        let mut substituted = vec![false; spec.decls.len()];
        for module in &spec.modules {
            for instance in &module.instances {
                for s in &instance.substs {
                    substituted[s.target.index()] = true;
                }
            }
        }
        let instantiated: Vec<bool> = spec
            .modules
            .iter()
            .map(|m| {
                m.constants
                    .iter()
                    .chain(&m.variables)
                    .any(|d| substituted[d.index()])
            })
            .collect();
        let volatile = volatile_defs(&spec);
        let reads_variables = variable_defs(&spec);
        // What depends on a substituted declaration means something else
        // under each instance; what does not (a file read, a constant of
        // the root module's own) is the same under all of them.
        let reads_substituted = decl_defs(&spec, &|d: DeclId| substituted[d.index()]);
        let mut precomputed = vec![false; spec.defs.len()];
        let mut let_defs = vec![true; spec.defs.len()];
        for module in &spec.modules {
            for &d in &module.defs {
                let_defs[d.index()] = false;
                let def = spec.def(d);
                // Constant by its level, yet reading a variable through an
                // operator that ignores its argument (`PrintT(x)`): TLC's
                // evaluation of it before the search fails, so TLC
                // evaluates it at each use, and so does kripke.
                precomputed[d.index()] = def.params.is_empty()
                    && def.level == Some(Level::Constant)
                    && !volatile[d.index()]
                    && !reads_variables[d.index()]
                    && !reads_substituted[d.index()];
            }
        }

        let mut model = Self {
            constants: vec![None; spec.decls.len()],
            overrides: vec![None; spec.defs.len()],
            literals,
            std_ops,
            variables,
            slots,
            cache,
            folded: Folded::none(),
            precomputed,
            ghosts: {
                let mut next = root.variables.len();
                spec.decls
                    .iter()
                    .enumerate()
                    .map(|(i, decl)| {
                        (substituted[i] && decl.kind == kripke_ir::DeclKind::Variable).then(|| {
                            next += 1;
                            next - 1
                        })
                    })
                    .collect()
            },
            substituted,
            let_defs,
            memoizable: Vec::new(),
            impure: Vec::new(),
            reads: Vec::new(),
            primes: Vec::new(),
            herd: Box::leak(Box::new(Herd::new())),
            symbols,
            spec,
        };
        model.bind(config)?;
        // Once the configuration is bound and the specification's tree no
        // longer changes: its expressions are found by address.
        let impure = impure_defs(&model.spec);
        model.impure.clone_from(&impure);
        let instantiated = |d: DefId| {
            instantiated
                .get(model.spec.def(d).module.index())
                .copied()
                .unwrap_or(false)
        };
        model.memoizable = (0..model.spec.defs.len())
            .map(|i| {
                let d = DefId::new(i);
                let def = model.spec.def(d);
                !impure[i]
                    && !model.let_defs[i]
                    && !instantiated(d)
                    && def.params.is_empty()
                    && !model.precomputed[i]
                    && model.overrides[i].is_none()
                    && model.std_ops[i].is_none()
                    && !def.name.contains('!')
            })
            .collect();
        (model.reads, model.primes) = model.variables_read();
        // Constant by its level, yet reading a variable (`x * 2`: the
        // standard `a*b == TRUE` weighs neither operand), as `precomputed`.
        let constant = |d: DefId| {
            !impure[d.index()]
                && !model.let_defs[d.index()]
                && !instantiated(d)
                && model.spec.def(d).level == Some(Level::Constant)
                && model.reads[d.index()]
                    .as_deref()
                    .is_some_and(<[usize]>::is_empty)
        };
        // A definition or a constant the configuration replaces by a
        // definition is that definition, which must be usable too.
        let usable = |d: DefId| {
            constant(d)
                && match model.overrides[d.index()] {
                    Some(Override::Def(other)) => constant(other),
                    _ => true,
                }
        };
        let named = |d: DeclId| {
            model.spec.decl(d).kind == kripke_ir::DeclKind::Constant
                && !model.substituted[d.index()]
                && match model.constants[d.index()] {
                    Some(ConstBinding::Def(other)) => usable(other),
                    _ => true,
                }
        };
        model.folded = Folded::of(&model.spec, &instantiated, &usable, &named);
        Ok(model)
    }

    fn bind(&mut self, config: &Config) -> Result<(), EvalError> {
        let root = self.spec.root;
        // `c <- d` with `d` a declared constant (`Leader <- L` beside
        // `L = L`): `c` takes `d`'s binding once every entry is read.
        let mut by_constant: Vec<ByConstant<'_>> = Vec::new();
        // Operators given point by point, each bound once.
        let mut tabled: std::collections::HashSet<(&str, Option<&str>)> =
            std::collections::HashSet::new();
        for entry in &config.constants {
            let (name, module) = match entry {
                ConstantEntry::Value { name, module, .. }
                | ConstantEntry::Replace { name, module, .. } => (name, module),
            };
            if name.text.contains('!') {
                return Err(*EvalError::unsupported(
                    format!(
                        "configuration entry {} for an instance (line {})",
                        name.text, name.pos.line
                    ),
                    None,
                ));
            }
            // `c = [M] v` and `c <- [M] d` are about `c` as module `M` sees
            // it (its own copy of a module it instantiates locally, say),
            // the others about the root module's.
            let target = match module {
                None => root,
                Some(m) => (0..self.spec.modules.len())
                    .map(ModuleId::new)
                    .find(|&id| self.spec.module(id).name == m.text)
                    .ok_or_else(|| {
                        EvalError::Config(BindError::NoModule {
                            line: m.pos.line,
                            module: m.text.clone(),
                        })
                    })?,
            };
            let constant = self
                .spec
                .module(target)
                .constants
                .iter()
                .copied()
                .find(|&c| self.spec.decl(c).name == name.text);
            let definition = self.spec.find_def(target, &name.text);
            let binding = match entry {
                ConstantEntry::Value { args, value, .. } if args.is_empty() => {
                    ConstBinding::Value(self.cfg_value(value, name)?)
                }
                // `F(a) = v`: every point the configuration gives `F`, in
                // its order, bound at `F`'s first.
                ConstantEntry::Value { .. } => {
                    if !tabled
                        .insert((name.text.as_str(), module.as_ref().map(|m| m.text.as_str())))
                    {
                        continue;
                    }
                    let mut points = Vec::new();
                    for other in &config.constants {
                        let ConstantEntry::Value {
                            name: n,
                            args,
                            module: m,
                            value,
                        } = other
                        else {
                            continue;
                        };
                        if args.is_empty()
                            || n.text != name.text
                            || m.as_ref().map(|m| &m.text) != module.as_ref().map(|m| &m.text)
                        {
                            continue;
                        }
                        let mut at = Vec::with_capacity(args.len());
                        for a in args {
                            at.push(self.cfg_value(a, n)?);
                        }
                        let at: &'static [Value<'static>] = Box::leak(at.into_boxed_slice());
                        points.push((at, self.cfg_value(value, n)?));
                    }
                    ConstBinding::Table(Box::leak(points.into_boxed_slice()))
                }
                ConstantEntry::Replace { with, .. } => {
                    // The replacement is the root module's, or else M's: a
                    // definition, or a declared constant.
                    let d = self
                        .spec
                        .find_def(root, &with.text)
                        .or_else(|| self.spec.find_def(target, &with.text));
                    let Some(d) = d else {
                        let source = [root, target].into_iter().find_map(|m| {
                            self.spec
                                .module(m)
                                .constants
                                .iter()
                                .copied()
                                .find(|&c| self.spec.decl(c).name == with.text)
                        });
                        let Some(source) = source else {
                            return Err(EvalError::Config(BindError::NoReplacement {
                                line: with.pos.line,
                                name: name.text.clone(),
                                with: with.text.clone(),
                            }));
                        };
                        by_constant.push((constant, definition, source, name, with));
                        continue;
                    };
                    // A declared constant stands for a constant: TLC
                    // evaluates its replacement once, before any state,
                    // and refuses one that reads a variable.
                    let replacement = self.spec.def(d);
                    if constant.is_some()
                        && replacement.params.is_empty()
                        && replacement.level.is_some_and(|l| l > Level::Constant)
                    {
                        return Err(EvalError::Config(BindError::NotConstant {
                            name: name.text.clone(),
                            with: with.text.clone(),
                        }));
                    }
                    ConstBinding::Def(d)
                }
            };
            match (constant, definition) {
                (Some(c), _) => self.constants[c.index()] = Some(binding),
                (None, Some(d)) => {
                    let o = match binding {
                        ConstBinding::Value(v) => Override::Value(v),
                        ConstBinding::Table(t) => Override::Table(t),
                        ConstBinding::Def(other) => Override::Def(other),
                    };
                    // A module's override (`c = [M] v`) holds for the copies
                    // instances make of its definition too; the root's
                    // (`c <- d`) only for the root's own, so that `d` may
                    // reach the original through an instance (`CC!c`), as
                    // in TLC.
                    if module.is_some() {
                        for copy in self.instance_copies(d) {
                            self.overrides[copy.index()] = Some(o);
                        }
                    }
                    self.overrides[d.index()] = Some(o);
                }
                // As TLC: a value for a name the specification does not
                // have is ignored (`L = L` beside `Leader = L`), a
                // replacement of one is an error.
                (None, None) => {
                    if let ConstantEntry::Replace { .. } = entry {
                        return Err(EvalError::Config(BindError::NotInSpecification {
                            line: name.pos.line,
                            name: name.text.clone(),
                        }));
                    }
                }
            }
        }
        for (constant, definition, source, name, with) in by_constant {
            let Some(binding) = self.constants[source.index()] else {
                return Err(EvalError::Config(BindError::ReplacedByUnassigned {
                    line: with.pos.line,
                    name: with.text.clone(),
                }));
            };
            match (constant, definition) {
                (Some(c), _) => self.constants[c.index()] = Some(binding),
                (None, Some(d)) => {
                    self.overrides[d.index()] = Some(match binding {
                        ConstBinding::Value(v) => Override::Value(v),
                        ConstBinding::Table(t) => Override::Table(t),
                        ConstBinding::Def(other) => Override::Def(other),
                    });
                }
                (None, None) => {
                    return Err(EvalError::Config(BindError::NotInSpecification {
                        line: name.pos.line,
                        name: name.text.clone(),
                    }));
                }
            }
        }
        for &c in &self.spec.root_module().constants {
            if self.constants[c.index()].is_none() {
                return Err(EvalError::Config(BindError::Unassigned(
                    self.spec.decl(c).name.to_string(),
                )));
            }
        }
        Ok(())
    }

    /// The copies instances made of definition `d` (`N!Op` of `Op`): each
    /// named `I!` and `d`'s name, its body `d`'s under substitutions. A
    /// module-scoped override of `d` is one of them too, as in TLC.
    fn instance_copies(&self, d: DefId) -> Vec<DefId> {
        let def = self.spec.def(d);
        let suffix = format!("!{}", def.name);
        (0..self.spec.defs.len())
            .map(DefId::new)
            .filter(|&c| {
                let copy = self.spec.def(c);
                copy.name.ends_with(&suffix)
                    && matches!(&copy.body.kind, ExprKind::SubstIn { body, .. }
                        if body.loc.is_some() && body.loc == def.body.loc)
            })
            .collect()
    }

    /// A configuration's value, in the model's arena.
    fn cfg_value(&mut self, value: &CfgValue, at: &Name) -> Result<Value<'static>, EvalError> {
        let arena = Bump::new();
        let made = self.cfg_value_in(value, at, &arena)?;
        Ok(made.copied(&self.herd.get(), None))
    }

    fn cfg_value_in<'v>(
        &mut self,
        value: &CfgValue,
        at: &Name,
        arena: &'v Bump,
    ) -> Result<Value<'v>, EvalError> {
        Ok(match value {
            CfgValue::Int(n) => Value::Int(*n),
            CfgValue::Str(s) => Value::string(&mut self.symbols, s),
            CfgValue::Bool(b) => Value::Bool(*b),
            CfgValue::ModelValue(m) => Value::model(&mut self.symbols, m),
            CfgValue::Set(items) => {
                let mut values = Values::with_capacity_in(items.len(), arena);
                for v in items {
                    values.push(self.cfg_value_in(v, at, arena)?);
                }
                Value::set(values).map_err(|e| {
                    EvalError::Config(BindError::Value {
                        line: at.pos.line,
                        name: at.text.clone(),
                        why: e,
                    })
                })?
            }
        })
    }

    /// `state` copied into the model's arena, to outlive the arena it was
    /// made in: the states of a counterexample.
    #[must_use]
    pub fn keep(&self, state: &[Value<'_>]) -> State {
        let member = self.herd.get();
        let values: Vec<Value<'static>> = state.iter().map(|v| v.copied(&member, None)).collect();
        member.alloc_slice_copy(&values)
    }

    /// `value` copied into the model's arena.
    #[must_use]
    pub fn keep_value(&self, value: &Value<'_>) -> Value<'static> {
        value.copied(&self.herd.get(), None)
    }

    /// The specification.
    #[must_use]
    pub fn spec(&self) -> &Spec {
        &self.spec
    }

    /// The interned strings, for printing values.
    #[must_use]
    pub fn symbols(&self) -> &Symbols {
        &self.symbols
    }

    /// The variables, in the order states hold them (SANY's, which is
    /// TLC's).
    #[must_use]
    pub fn variables(&self) -> &[DeclId] {
        &self.variables
    }

    /// The root module's definition `name`.
    #[must_use]
    pub fn def(&self, name: &str) -> Option<DefId> {
        self.spec.find_def(self.spec.root, name)
    }

    /// Whether the root module's definition `name` is a constant kripke
    /// evaluates once and keeps: of constant level, without parameters,
    /// and using none of `TLCGet`, `TLCSet`, `RandomElement` and
    /// `JavaTime`. TLC evaluates such definitions before the search.
    #[must_use]
    pub fn kept_constant(&self, name: &str) -> bool {
        self.def(name)
            .is_some_and(|d| self.precomputed.get(d.index()).copied().unwrap_or(false))
    }

    /// A value as TLC prints it in a state or by `Print`: broken over
    /// lines when longer than one ([`kripke_value::pprint`]).
    #[must_use]
    pub fn show_value(&self, value: &Value<'_>) -> String {
        pprint::ppr(&value.show(&self.symbols).to_string(), pprint::WIDTH)
    }

    /// A state as TLC prints it: `/\ x = 1` per variable, or `x = 1` for
    /// a state of one variable.
    #[must_use]
    pub fn show_state(&self, state: &[Value<'_>]) -> String {
        // TLC shows a state of one variable without the conjunction.
        if let ([v], [value]) = (self.variables.as_slice(), state) {
            return format!("{} = {}", self.spec.decl(*v).name, self.show_value(value));
        }
        self.variables
            .iter()
            .zip(state)
            .map(|(&v, value)| {
                format!(
                    "/\\ {} = {}",
                    self.spec.decl(v).name,
                    self.show_value(value)
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The specification's initial predicate, next-state action and
    /// fairness, from the configuration's `INIT` and `NEXT` or its
    /// `SPECIFICATION`.
    ///
    /// # Errors
    ///
    /// [`EvalError::Config`] when the configuration names neither, or a
    /// definition the specification does not have, and
    /// [`EvalError::Unsupported`] for a temporal formula in the
    /// specification that is not `[][A]_v` or fairness.
    pub fn behavior(&self, config: &Config) -> Result<Behavior<'_>, EvalError> {
        let body = |name: &Name, kind: &'static str| {
            self.def(&name.text)
                .map(|d| &self.spec.def(d).body)
                .ok_or_else(|| {
                    EvalError::Config(BindError::NoDefinition {
                        kind,
                        name: name.text.clone(),
                    })
                })
        };
        if let Some(spec) = &config.specification {
            let mut behavior = Behavior {
                init: Vec::new(),
                next: None,
                next_name: None,
                vars: None,
                fairness: Vec::new(),
            };
            self.split_spec(body(spec, "name")?, &[], &mut behavior)?;
            // No initial predicate among the specification's conjuncts
            // (`Spec == [][Next]_v`): TLC's error. One that is an operator
            // applied to arguments (`IM(y)!Spec` of a parametrized
            // instance) is not taken apart, and is refused by name rather
            // than checked as a model without states.
            if behavior.init.is_empty() && !self.variables.is_empty() {
                let applied = behavior.fairness.iter().find(|f| {
                    matches!(
                        &f.kind,
                        ExprKind::Apply { op: OpRef::Def(_), args, .. } if !args.is_empty()
                    )
                });
                return Err(match applied {
                    Some(f) => *EvalError::unsupported(
                        format!(
                            "a specification that is an operator applied to arguments ({})",
                            self.spec.show(f)
                        ),
                        f.loc.as_ref(),
                    ),
                    None => EvalError::Config(BindError::NoInit),
                });
            }
            return Ok(behavior);
        }
        match (&config.init, &config.next) {
            (Some(init), next) => Ok(Behavior {
                init: vec![body(init, "initial predicate")?],
                next: next
                    .as_ref()
                    .map(|n| body(n, "next state action"))
                    .transpose()?,
                next_name: next.as_ref().map(|n| n.text.clone()),
                vars: None,
                fairness: Vec::new(),
            }),
            // Without variables there is no behavior to name: the
            // assumptions are checked, and no state is found, as in TLC.
            (None, None) if self.variables.is_empty() => Ok(Behavior {
                init: Vec::new(),
                next: None,
                next_name: None,
                vars: None,
                fairness: Vec::new(),
            }),
            (None, _) => Err(EvalError::Config(BindError::NoInit)),
        }
    }

    /// Splits a specification's conjuncts into `out`, under `substs`,
    /// the substitutions of the instances it was reached through
    /// (`INSTANCE Majority` brings in `Spec` under them): each part is
    /// kept under them too.
    fn split_spec<'a>(
        &'a self,
        e: &'a Expr,
        substs: &[Under<'a>],
        out: &mut Behavior<'a>,
    ) -> Result<(), EvalError> {
        let level = e.level.unwrap_or(Level::Temporal);
        let wrap = |x: &'a Expr| Self::under(substs, x);
        match &e.kind {
            ExprKind::SubstIn { substs: more, body } => {
                let mut inner = substs.to_vec();
                inner.push((more, e.loc.as_ref()));
                self.split_spec(body, &inner, out)
            }
            ExprKind::Apply {
                op: OpRef::BuiltIn(BuiltIn::And | BuiltIn::ConjList),
                args,
                ..
            } => {
                for a in args {
                    let Arg::Expr(a) = a else {
                        return Err(*EvalError::unsupported(
                            "an operator as a conjunct",
                            e.loc.as_ref(),
                        ));
                    };
                    self.split_spec(a, substs, out)?;
                }
                Ok(())
            }
            _ if level <= Level::State => {
                out.init.push(wrap(e));
                Ok(())
            }
            ExprKind::Apply {
                op: OpRef::Def(d),
                args,
                ..
            } if args.is_empty()
                && self.std_ops[d.index()].is_none()
                && self.overrides[d.index()].is_none() =>
            {
                self.split_spec(&self.spec.def(*d).body, substs, out)
            }
            // A definition applied to arguments (`IM(y)!Spec` of a
            // parametrized `INSTANCE`): its body with the arguments for
            // its parameters.
            ExprKind::Apply {
                op: OpRef::Def(d),
                args,
                ..
            } if self.std_ops[d.index()].is_none() && self.overrides[d.index()].is_none() => {
                let def = self.spec.def(*d);
                let binds: Vec<(ParamId, &Arg)> =
                    def.params.iter().copied().zip(args.iter()).collect();
                match bind_params(&self.spec, &def.body, &binds) {
                    Some(body) if def.params.len() == args.len() => {
                        self.split_spec(Box::leak(Box::new(body)), substs, out)
                    }
                    _ if e.level == Some(Level::Temporal) => {
                        out.fairness.push(wrap(e));
                        Ok(())
                    }
                    _ => Err(*EvalError::unsupported(
                        format!(
                            "the temporal formula {} in the specification",
                            self.spec.show(e)
                        ),
                        e.loc.as_ref(),
                    )),
                }
            }
            ExprKind::Apply {
                op: OpRef::BuiltIn(BuiltIn::Always),
                args,
                ..
            } => match args.as_slice() {
                [
                    Arg::Expr(Expr {
                        kind:
                            ExprKind::Apply {
                                op: OpRef::BuiltIn(BuiltIn::SquareAct),
                                args: inner,
                                ..
                            },
                        ..
                    }),
                ] => match inner.as_slice() {
                    [Arg::Expr(action), Arg::Expr(vars)] if out.next.is_none() => {
                        out.next = Some(wrap(action));
                        out.vars = Some(wrap(vars));
                        Ok(())
                    }
                    _ => Err(*EvalError::unsupported(
                        "a second [][A]_v in the specification",
                        e.loc.as_ref(),
                    )),
                },
                // `[]S` for `S` of constant or state level, which TLC cannot
                // handle in a specification either.
                [Arg::Expr(s)] if s.level.is_some_and(|l| l <= Level::State) => {
                    Err(*EvalError::unsupported(
                        "[]S in the specification for S of constant or state level, which TLC \
                         cannot handle",
                        s.loc.as_ref(),
                    ))
                }
                // Any other `[]F` (`[]<>P`): a temporal formula with the
                // fairness, as below.
                _ => {
                    out.fairness.push(wrap(e));
                    Ok(())
                }
            },
            ExprKind::Apply {
                op: OpRef::BuiltIn(BuiltIn::WeakFair | BuiltIn::StrongFair | BuiltIn::BoundedForall),
                ..
            } => {
                out.fairness.push(wrap(e));
                Ok(())
            }
            // Any other temporal formula (`<>[][A]_v`, `[]<>P`): with the
            // fairness, the hypothesis under which TLC checks the
            // properties.
            _ if e.level == Some(Level::Temporal) => {
                out.fairness.push(wrap(e));
                Ok(())
            }
            _ => Err(*EvalError::unsupported(
                format!(
                    "the temporal formula {} in the specification",
                    self.spec.show(e)
                ),
                e.loc.as_ref(),
            )),
        }
    }
    /// `e` under `substs`, outermost first: `e` itself without any, else
    /// a new expression made once for the model's behavior and kept for
    /// the process, as the model's arena is. Each substitution keeps its
    /// own location, the instance's, where TLC locates an action under it.
    fn under<'a>(substs: &[Under<'a>], e: &'a Expr) -> &'a Expr {
        if substs.is_empty() {
            return e;
        }
        let mut out = e.clone();
        for (s, loc) in substs.iter().rev() {
            out = Expr {
                level: out.level,
                loc: loc.cloned().or_else(|| out.loc.clone()),
                kind: ExprKind::SubstIn {
                    substs: s.to_vec(),
                    body: Box::new(out),
                },
            };
        }
        Box::leak(Box::new(out))
    }
}

impl Model {
    /// Whether evaluating `e` may read a count of the search through
    /// `TLCGet` (`"queue"`, `"distinct"`, `"generated"`, `"stats"`, ...,
    /// or a key not written out): any `TLCGet` it reaches through the
    /// definitions it uses but `TLCGet("level")`, which is each state's.
    #[must_use]
    pub fn reads_counts(&self, e: &Expr) -> bool {
        self.reads_counts_in(e, &mut BTreeSet::new())
    }

    fn reads_counts_in(&self, e: &Expr, seen: &mut BTreeSet<DefId>) -> bool {
        let def = |d: DefId, seen: &mut BTreeSet<DefId>| {
            seen.insert(d) && self.reads_counts_in(&self.spec.def(d).body, seen)
        };
        match &e.kind {
            ExprKind::Num(_) | ExprKind::Decimal { .. } | ExprKind::Str(_) => false,
            ExprKind::Apply { op, args, bounds } => {
                if let OpRef::Def(d) = op {
                    if matches!(self.std_ops.get(d.index()), Some(Some(StdOp::TlcGet))) {
                        let level = matches!(args.first(), Some(Arg::Expr(Expr { kind: ExprKind::Str(s), .. }))
                            if self.spec.string(*s) == "level");
                        if !level {
                            return true;
                        }
                    } else if def(*d, seen) {
                        return true;
                    }
                }
                args.iter().any(|a| match a {
                    Arg::Expr(x) => self.reads_counts_in(x, seen),
                    Arg::Op {
                        op: OpRef::Def(d), ..
                    } => def(*d, seen),
                    Arg::Op { .. } => false,
                }) || bounds.iter().any(|b| {
                    b.domain
                        .as_ref()
                        .is_some_and(|x| self.reads_counts_in(x, seen))
                })
            }
            ExprKind::Let { defs, body } => {
                defs.iter().any(|&d| def(d, seen)) || self.reads_counts_in(body, seen)
            }
            ExprKind::Label { body, .. } => self.reads_counts_in(body, seen),
            ExprKind::At { base, path } => {
                self.reads_counts_in(base, seen) || self.reads_counts_in(path, seen)
            }
            ExprKind::SubstIn { substs, body } => {
                substs.iter().any(|s| match &s.with {
                    Arg::Expr(x) => self.reads_counts_in(x, seen),
                    Arg::Op {
                        op: OpRef::Def(d), ..
                    } => def(*d, seen),
                    Arg::Op { .. } => false,
                }) || self.reads_counts_in(body, seen)
            }
        }
    }
}

/// An instance's substitutions with the place of the expression that
/// makes them: its `INSTANCE`.
type Under<'a> = (&'a [kripke_ir::Subst], Option<&'a kripke_ir::Loc>);

/// The texts of a configuration's values (model values and strings, in
/// the file's order), which TLC interns before anything else.
#[must_use]
pub fn config_texts(config: &Config) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(value: &CfgValue, out: &mut Vec<String>) {
        match value {
            CfgValue::Str(s) | CfgValue::ModelValue(s) => out.push(s.clone()),
            CfgValue::Set(items) => items.iter().for_each(|v| walk(v, out)),
            CfgValue::Int(_) | CfgValue::Bool(_) => {}
        }
    }
    for entry in &config.constants {
        if let ConstantEntry::Value { value, args, .. } = entry {
            args.iter().for_each(|a| walk(a, &mut out));
            walk(value, &mut out);
        }
    }
    out
}

/// CommunityModules operators whose TLA+ definitions are placeholders for
/// TLC's Java overrides that run a process or read or write a file, by
/// module and name: refused rather than evaluated.
const REFUSED_COMMUNITY: &[(&str, &str)] = &[
    ("IOUtils", "IOSerialize"),
    ("IOUtils", "IODeserialize"),
    ("IOUtils", "Serialize"),
    ("IOUtils", "Deserialize"),
    ("IOUtils", "IOExec"),
    ("IOUtils", "IOEnvExec"),
    ("IOUtils", "IOExecTemplate"),
    ("IOUtils", "IOEnvExecTemplate"),
    ("CSV", "CSVWrite"),
    ("CSV", "CSVWriteRecord"),
    ("CSV", "CSVRead"),
    ("CSV", "CSVRecords"),
    // Placeholders for what the overrides compute with Java libraries:
    // CBOR's encoding, SVG's strings and layouts, GraphViz's text.
    ("CBOR", "ToCBOR"),
    ("CBOR", "FromCBOR"),
    ("CBOR", "CBORSerialize"),
    ("CBOR", "CBORDeserialize"),
    ("SVG", "SVGElemToString"),
    ("SVG", "NodeOfRingNetwork"),
    ("SVG", "NodesOfDirectedMultiGraph"),
    ("GraphViz", "DotDiGraph"),
];

fn intern_cfg(symbols: &mut Symbols, value: &CfgValue) {
    match value {
        CfgValue::Str(s) | CfgValue::ModelValue(s) => {
            symbols.intern(s);
        }
        CfgValue::Set(items) => items.iter().for_each(|v| intern_cfg(symbols, v)),
        CfgValue::Int(_) | CfgValue::Bool(_) => {}
    }
}

fn intern_literals(symbols: &mut Symbols, strings: &[String], e: &Expr) {
    match &e.kind {
        ExprKind::Str(s) => {
            symbols.intern(&strings[s.index()]);
        }
        ExprKind::Apply { args, bounds, .. } => {
            for b in bounds {
                if let Some(d) = &b.domain {
                    intern_literals(symbols, strings, d);
                }
            }
            for a in args {
                if let Arg::Expr(a) = a {
                    intern_literals(symbols, strings, a);
                }
            }
        }
        ExprKind::Let { body, .. } | ExprKind::Label { body, .. } => {
            intern_literals(symbols, strings, body)
        }
        ExprKind::At { base, path } => {
            intern_literals(symbols, strings, base);
            intern_literals(symbols, strings, path);
        }
        ExprKind::SubstIn { body, .. } => intern_literals(symbols, strings, body),
        ExprKind::Num(_) | ExprKind::Decimal { .. } => {}
    }
}

/// The definitions whose value can change between evaluations although
/// SANY gives them constant level: those reaching TLC's `TLCGet`,
/// `TLCSet`, `RandomElement` or `JavaTime`, which TLC does not evaluate
/// once either (`Lvl == TLCGet("level")` is each state's depth).
fn volatile_defs(spec: &Spec) -> Vec<bool> {
    let mut volatile: Vec<bool> = (0..spec.defs.len())
        .map(|i| {
            let id = DefId::new(i);
            spec.standard_module(id) == Some("TLC")
                && matches!(
                    spec.def(id).name.as_str(),
                    "TLCGet" | "TLCSet" | "RandomElement" | "JavaTime"
                )
        })
        .collect();
    let uses: Vec<Vec<DefId>> = spec
        .defs
        .iter()
        .map(|def| {
            let mut out = Vec::new();
            defs_used(&def.body, &mut out);
            out
        })
        .collect();
    let mut changed = true;
    while changed {
        changed = false;
        for (i, used) in uses.iter().enumerate() {
            if !volatile[i]
                && used
                    .iter()
                    .any(|u| volatile.get(u.index()).copied().unwrap_or(false))
            {
                volatile[i] = true;
                changed = true;
            }
        }
    }
    volatile
}

impl Model {
    /// [`Model::reads`], once the configuration is bound.
    /// [`Model::reads`] and [`Model::primes`], once the configuration is
    /// bound.
    #[allow(clippy::type_complexity)]
    fn variables_read(&self) -> (Vec<Option<Box<[usize]>>>, Vec<bool>) {
        let n = self.spec.defs.len();
        let mut reads: Vec<Option<BTreeSet<usize>>> = Vec::with_capacity(n);
        let mut primes: Vec<bool> = Vec::with_capacity(n);
        let mut uses: Vec<Vec<DefId>> = Vec::with_capacity(n);
        for def in &self.spec.defs {
            let mut decls = Vec::new();
            primes.push(decls_named(&def.body, &mut decls));
            let mut used = Vec::new();
            defs_used(&def.body, &mut used);
            let mut own = Some(BTreeSet::new());
            for d in decls {
                let decl = self.spec.decl(d);
                if decl.kind == kripke_ir::DeclKind::Variable {
                    match (self.slots[d.index()], own.as_mut()) {
                        (Some(slot), Some(set)) => {
                            set.insert(slot);
                        }
                        _ => own = None,
                    }
                } else if let Some(ConstBinding::Def(other)) = &self.constants[d.index()] {
                    used.push(*other);
                }
            }
            reads.push(own);
            uses.push(used);
        }
        for (i, over) in self.overrides.iter().enumerate() {
            if let Some(Override::Def(other)) = over {
                uses[i].push(*other);
            }
        }
        let mut changed = true;
        while changed {
            changed = false;
            for i in 0..n {
                for u in uses[i].clone() {
                    if u.index() == i {
                        continue;
                    }
                    if primes[u.index()] && !primes[i] {
                        primes[i] = true;
                        changed = true;
                    }
                    let theirs = reads[u.index()].clone();
                    match (theirs, &mut reads[i]) {
                        (_, None) => {}
                        (None, mine) => {
                            *mine = None;
                            changed = true;
                        }
                        (Some(theirs), Some(mine)) => {
                            let before = mine.len();
                            mine.extend(theirs);
                            changed |= mine.len() != before;
                        }
                    }
                }
            }
        }
        let reads = reads
            .into_iter()
            .map(|r| r.map(|set| set.into_iter().collect()))
            .collect();
        (reads, primes)
    }
}

/// The declarations `e` names itself (not through a definition), into
/// `out`; whether it reads the next state itself ([`Model::primes`]).
fn decls_named(e: &Expr, out: &mut Vec<DeclId>) -> bool {
    let arg = |a: &Arg, out: &mut Vec<DeclId>| match a {
        Arg::Expr(x) => decls_named(x, out),
        Arg::Op {
            op: OpRef::Decl(d), ..
        } => {
            out.push(*d);
            false
        }
        Arg::Op { .. } => false,
    };
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Decimal { .. } | ExprKind::Str(_) => false,
        ExprKind::Apply { op, args, bounds } => {
            let mut primes = matches!(
                op,
                OpRef::BuiltIn(
                    BuiltIn::Prime
                        | BuiltIn::Unchanged
                        | BuiltIn::Cdot
                        | BuiltIn::SquareAct
                        | BuiltIn::AngleAct
                        | BuiltIn::Enabled
                )
            );
            if let OpRef::Decl(d) = op {
                out.push(*d);
            }
            for a in args {
                primes |= arg(a, out);
            }
            for b in bounds {
                if let Some(domain) = &b.domain {
                    primes |= decls_named(domain, out);
                }
            }
            primes
        }
        ExprKind::Let { body, .. } | ExprKind::Label { body, .. } => decls_named(body, out),
        ExprKind::At { base, path } => decls_named(base, out) | decls_named(path, out),
        ExprKind::SubstIn { substs, body } => {
            let mut primes = false;
            for s in substs {
                primes |= arg(&s.with, out);
            }
            primes | decls_named(body, out)
        }
    }
}

/// The definitions that read a variable, in their own body or through the
/// definitions they use: SANY may give such a one constant level (the
/// argument of `PrintT` does not count toward its level).
fn variable_defs(spec: &Spec) -> Vec<bool> {
    let variable = |d: DeclId| {
        spec.decls
            .get(d.index())
            .is_some_and(|x| x.kind == kripke_ir::DeclKind::Variable)
    };
    decl_defs(spec, &variable)
}

/// The definitions that name a declaration `chosen` picks, in their body
/// or through a definition they use.
fn decl_defs(spec: &Spec, chosen: &dyn Fn(DeclId) -> bool) -> Vec<bool> {
    let mut reads: Vec<bool> = spec
        .defs
        .iter()
        .map(|def| names_decl(&def.body, chosen))
        .collect();
    let uses: Vec<Vec<DefId>> = spec
        .defs
        .iter()
        .map(|def| {
            let mut out = Vec::new();
            defs_used(&def.body, &mut out);
            out
        })
        .collect();
    let mut changed = true;
    while changed {
        changed = false;
        for (i, used) in uses.iter().enumerate() {
            if !reads[i]
                && used
                    .iter()
                    .any(|u| reads.get(u.index()).copied().unwrap_or(false))
            {
                reads[i] = true;
                changed = true;
            }
        }
    }
    reads
}

/// Whether `e` itself names a declaration `chosen` picks (not through a
/// definition).
fn names_decl(e: &Expr, chosen: &dyn Fn(DeclId) -> bool) -> bool {
    let arg = |a: &Arg| match a {
        Arg::Expr(x) => names_decl(x, chosen),
        Arg::Op { .. } => false,
    };
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Decimal { .. } | ExprKind::Str(_) => false,
        ExprKind::Apply { op, args, bounds } => {
            matches!(op, OpRef::Decl(d) if chosen(*d))
                || args.iter().any(arg)
                || bounds
                    .iter()
                    .any(|b| b.domain.as_ref().is_some_and(|d| names_decl(d, chosen)))
        }
        ExprKind::Let { body, .. } | ExprKind::Label { body, .. } => names_decl(body, chosen),
        ExprKind::At { base, path } => names_decl(base, chosen) || names_decl(path, chosen),
        ExprKind::SubstIn { substs, body } => {
            substs.iter().any(|s| arg(&s.with)) || names_decl(body, chosen)
        }
    }
}

/// The definitions a constant subexpression that is evaluated once may
/// not use: those of the standard modules that print, read the run's
/// state, draw at random or read files (every one but `Naturals`,
/// `Integers`, `Reals`, `Sequences`, `FiniteSets` and `Bags`), and those
/// reaching one.
fn impure_defs(spec: &Spec) -> Vec<bool> {
    const PURE: [&str; 6] = [
        "Naturals",
        "Integers",
        "Reals",
        "Sequences",
        "FiniteSets",
        "Bags",
    ];
    let mut impure: Vec<bool> = (0..spec.defs.len())
        .map(|i| {
            spec.standard_module(DefId::new(i))
                .is_some_and(|m| !PURE.contains(&m))
        })
        .collect();
    let uses: Vec<Vec<DefId>> = spec
        .defs
        .iter()
        .map(|def| {
            let mut out = Vec::new();
            defs_used(&def.body, &mut out);
            out
        })
        .collect();
    let mut changed = true;
    while changed {
        changed = false;
        for (i, used) in uses.iter().enumerate() {
            if !impure[i]
                && used
                    .iter()
                    .any(|u| impure.get(u.index()).copied().unwrap_or(false))
            {
                impure[i] = true;
                changed = true;
            }
        }
    }
    impure
}

/// `e` with each parameter of `binds` replaced by its argument: the body
/// of a definition applied to arguments (`IM(y)!Spec`, a parametrized
/// `INSTANCE`), taken apart as a specification. `None` when `e` has a
/// `LET`, whose definitions might name the parameters out of reach.
/// Each expression's level is at least its parts': an argument may be of a
/// higher level than the parameter it replaces, an operator argument
/// (`WF_x(A)` for `Fair(_)`) of a higher one than its application.
fn bind_params(spec: &Spec, e: &Expr, binds: &[(ParamId, &Arg)]) -> Option<Expr> {
    let arg = |a: &Arg| -> Option<Arg> {
        Some(match a {
            Arg::Expr(x) => Arg::Expr(bind_params(spec, x, binds)?),
            Arg::Op {
                op: OpRef::Param(p),
                loc,
            } => match binds.iter().find(|(q, _)| q == p) {
                Some((_, bound)) => (*bound).clone(),
                None => Arg::Op {
                    op: OpRef::Param(*p),
                    loc: loc.clone(),
                },
            },
            Arg::Op { .. } => a.clone(),
        })
    };
    let mut level = e.level;
    let kind = match &e.kind {
        ExprKind::Num(_) | ExprKind::Decimal { .. } | ExprKind::Str(_) => e.kind.clone(),
        ExprKind::Apply { op, args, bounds } => {
            let bound = match op {
                OpRef::Param(p) => binds.iter().find(|(q, _)| q == p).map(|(_, a)| *a),
                _ => None,
            };
            let op = match bound {
                Some(Arg::Expr(x)) if args.is_empty() => return Some(x.clone()),
                Some(Arg::Op { op, .. }) => *op,
                Some(Arg::Expr(_)) => return None,
                None => *op,
            };
            if let OpRef::Def(d) = op {
                level = level.max(spec.def(d).body.level);
            }
            let bounds = bounds
                .iter()
                .map(|b| {
                    Some(Bound {
                        params: b.params.clone(),
                        tuple: b.tuple,
                        domain: match &b.domain {
                            Some(d) => Some(bind_params(spec, d, binds)?),
                            None => None,
                        },
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            ExprKind::Apply {
                op,
                args: args.iter().map(arg).collect::<Option<Vec<_>>>()?,
                bounds,
            }
        }
        ExprKind::Let { .. } => return None,
        ExprKind::Label { name, params, body } => ExprKind::Label {
            name: name.clone(),
            params: params.clone(),
            body: Box::new(bind_params(spec, body, binds)?),
        },
        ExprKind::At { base, path } => ExprKind::At {
            base: Box::new(bind_params(spec, base, binds)?),
            path: Box::new(bind_params(spec, path, binds)?),
        },
        ExprKind::SubstIn { substs, body } => ExprKind::SubstIn {
            substs: substs
                .iter()
                .map(|s| {
                    Some(Subst {
                        target: s.target,
                        with: arg(&s.with)?,
                    })
                })
                .collect::<Option<Vec<_>>>()?,
            body: Box::new(bind_params(spec, body, binds)?),
        },
    };
    let mut parts = Vec::new();
    match &kind {
        ExprKind::Apply { args, bounds, .. } => {
            parts.extend(args.iter().filter_map(|a| match a {
                Arg::Expr(x) => Some(x),
                Arg::Op { .. } => None,
            }));
            parts.extend(bounds.iter().filter_map(|b| b.domain.as_ref()));
        }
        ExprKind::Label { body, .. } => parts.push(body),
        ExprKind::At { base, path } => parts.extend([&**base, &**path]),
        ExprKind::SubstIn { substs, body } => {
            parts.push(body);
            parts.extend(substs.iter().filter_map(|s| match &s.with {
                Arg::Expr(x) => Some(x),
                Arg::Op { .. } => None,
            }));
        }
        _ => {}
    }
    for x in parts {
        level = level.max(x.level);
    }
    Some(Expr {
        level,
        loc: e.loc.clone(),
        kind,
    })
}

/// The definitions `e` applies or passes, into `out`.
fn defs_used(e: &Expr, out: &mut Vec<DefId>) {
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Decimal { .. } | ExprKind::Str(_) => {}
        ExprKind::Apply { op, args, bounds } => {
            if let OpRef::Def(d) = op {
                out.push(*d);
            }
            for a in args {
                match a {
                    Arg::Expr(x) => defs_used(x, out),
                    Arg::Op {
                        op: OpRef::Def(d), ..
                    } => out.push(*d),
                    Arg::Op { .. } => {}
                }
            }
            for b in bounds {
                if let Some(domain) = &b.domain {
                    defs_used(domain, out);
                }
            }
        }
        ExprKind::Let { defs, body } => {
            out.extend(defs.iter().copied());
            defs_used(body, out);
        }
        ExprKind::Label { body, .. } => defs_used(body, out),
        ExprKind::At { base, path } => {
            defs_used(base, out);
            defs_used(path, out);
        }
        ExprKind::SubstIn { substs, body } => {
            for s in substs {
                match &s.with {
                    Arg::Expr(x) => defs_used(x, out),
                    Arg::Op {
                        op: OpRef::Def(d), ..
                    } => out.push(*d),
                    Arg::Op { .. } => {}
                }
            }
            defs_used(body, out);
        }
    }
}
