//! The syntax tree into `kripke-ir`'s semantic tree, in the form
//! kripke-sany's import of SANY's export gives (ROADMAP P1): names
//! resolved to definitions, declarations, parameters and built-ins, and
//! the syntax's forms as SANY's built-in operators (`$ConjList`,
//! `$FcnApply`, `$Except`, ...).
//!
//! Levels are SANY's (`levels`). Not yet: definitions' own locations, named instances and those with substitutions, decimal
//! numbers, proofs. What is not
//! done is refused by name, never lowered differently.

use std::collections::HashMap;
use std::sync::Arc;

use kripke_ir::{
    Arg, Assume, Bound as IrBound, BuiltIn, Decl, DeclId, DeclKind, DefId, Expr as IrExpr,
    ExprKind as IrKind, Level, Loc, Module as IrModule, ModuleId, OpDef, OpRef, Param, ParamId,
    Spec, StrId, Subst,
};

use crate::ast::{Bound, Definition, Expr, ExprKind, Module, PathStep, Span, Unit};
use crate::context::declarations;
use crate::error::{LowerError, SemanticError};
use crate::lexer::UNICODE_OPERATORS;
use crate::parser::canonical;

type R<T> = Result<T, LowerError>;

/// The specification whose root module is `root`, with every module it
/// extends; `load` gives a module by name (the standard modules among
/// them).
///
/// # Errors
///
/// [`LowerError`] for a module `load` does not give, a name that is not
/// defined, and what is not lowered yet.
pub fn lower(root: &Module, load: &mut dyn FnMut(&str) -> Option<Module>) -> R<Spec> {
    lower_warned(root, load).map(|(spec, _)| spec)
}

/// [`lower`], with SANY's warnings of a module that lowers (a variable or
/// constant declared twice), which TLC prints before the run.
///
/// # Errors
///
/// As [`lower`]; SANY's warnings are reported with its errors.
pub fn lower_warned(
    root: &Module,
    load: &mut dyn FnMut(&str) -> Option<Module>,
) -> R<(Spec, Vec<SemanticError>)> {
    let mut modules = Vec::new();
    let mut seen = HashMap::new();
    order(root, load, &mut seen, &mut modules)?;
    let mut l = Lowering::default();
    for m in &modules {
        l.module(m, load, HashMap::new())?;
    }
    let failed = l.errors.iter().any(|(_, e)| !e.warning);
    if !l.errors.is_empty() {
        // In order of place within each module, the modules in the order
        // they were read.
        // Each error is ordered by its own place, but for an operator
        // symbol's, by its expression's: SANY reports the symbol, then the
        // expression it could not resolve.
        let mut errors = std::mem::take(&mut l.errors);
        let mut modules: Vec<Option<String>> = Vec::new();
        for (_, e) in &errors {
            let m = e.at.as_ref().map(|a| a.module.to_string());
            if !modules.contains(&m) {
                modules.push(m);
            }
        }
        errors.sort_by_key(|(key, e)| {
            let m = e.at.as_ref().map(|a| a.module.to_string());
            (modules.iter().position(|x| *x == m), *key)
        });
        l.errors = errors;
    }
    let found: Vec<SemanticError> = std::mem::take(&mut l.errors)
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    if failed {
        return Err(LowerError::Semantic(found));
    }
    let root_id = ModuleId::new(
        l.modules
            .iter()
            .position(|m| m.name == root.name)
            .unwrap_or(l.modules.len().saturating_sub(1)),
    );
    let mut spec = Spec {
        root: root_id,
        modules: l.modules,
        defs: l
            .defs
            .into_iter()
            .map(|d| {
                d.ok_or(LowerError::Unsupported(
                    "a definition never completed".into(),
                ))
            })
            .collect::<R<Vec<_>>>()?,
        decls: l.decls,
        params: l.params,
        strings: l.strings,
    };
    let maxima = crate::levels::assign(&mut spec);
    let mut errors = crate::levels::errors(&spec, &maxima);
    // SANY's level error of an assumption above constants.
    for (m, i, at) in &l.assume_at {
        let level = spec.modules[*m].assumes.get(*i).and_then(|a| a.body.level);
        if let Some(level) = level.filter(|l| *l > Level::Constant) {
            errors.push(SemanticError {
                at: at.clone(),
                message: format!(
                    "Level error: assumptions must be level 0 (Constant), \nbut this one has level {}.",
                    level as u8
                ),
                warning: false,
            });
        }
    }
    if !errors.is_empty() {
        errors.extend(found);
        return Err(LowerError::Semantic(errors));
    }
    Ok((spec, found))
}

/// The modules `m` depends on through `EXTENDS`, then `m`: each once, a
/// module after those it extends.
fn order(
    m: &Module,
    load: &mut dyn FnMut(&str) -> Option<Module>,
    seen: &mut HashMap<String, ()>,
    out: &mut Vec<Module>,
) -> R<()> {
    if seen.insert(m.name.clone(), ()).is_some() {
        return Ok(());
    }
    // Modules written inside `m` are lowered with it; what they use is
    // loaded first.
    let mut inner = Vec::new();
    inners(m, &mut inner);
    let mut used = Vec::new();
    uses(m, &mut used);
    for name in used {
        if seen.contains_key(&name) || inner.contains(&name) {
            continue;
        }
        let other = load(&name).ok_or_else(|| LowerError::Module(name.clone()))?;
        order(&other, load, seen, out)?;
    }
    out.push(m.clone());
    Ok(())
}

/// The names of the modules written inside `m`, at any depth.
fn inners(m: &Module, out: &mut Vec<String>) {
    for unit in &m.units {
        if let Unit::Module(inner) = unit {
            out.push(inner.name.clone());
            inners(inner, out);
        }
    }
}

/// The modules `m` and the modules inside it extend and instance, at
/// module level or in a `LET`.
fn uses(m: &Module, out: &mut Vec<String>) {
    out.extend(m.extends.iter().cloned());
    let mut in_let = |e: &Expr| {
        if let ExprKind::Let(units, _) = &e.kind {
            for u in units {
                if let Unit::Instance(i) = u {
                    out.push(i.module.clone());
                }
            }
        }
    };
    for unit in &m.units {
        match unit {
            Unit::Definition(d) => visit(&d.body, &mut in_let),
            Unit::Assume(_, e, _) | Unit::Theorem(_, Some(e)) => visit(e, &mut in_let),
            _ => {}
        }
    }
    for unit in &m.units {
        match unit {
            Unit::Instance(i) => out.push(i.module.clone()),
            Unit::Module(inner) => uses(inner, out),
            _ => {}
        }
    }
}

/// What a module-level name is.
#[derive(Debug, Clone, Copy)]
enum Global {
    Def(DefId, usize),
    Decl(DeclId, usize),
}

/// What a name inside an expression is bound to.
#[derive(Debug, Clone, Copy)]
enum Local {
    Param(ParamId, usize),
    Def(DefId, usize),
}

#[derive(Default)]
struct Lowering {
    modules: Vec<IrModule>,
    defs: Vec<Option<OpDef>>,
    decls: Vec<Decl>,
    params: Vec<Param>,
    strings: Vec<String>,
    string_ids: HashMap<String, StrId>,
    /// Each module's names, local ones marked.
    scopes: HashMap<String, HashMap<String, (Global, bool)>>,
    /// Each module's named theorems and assumptions, its own and those of
    /// the modules it extends: definitions of their statements, reached
    /// by name and not listed among the module's definitions.
    theorems: HashMap<String, Vec<DefId>>,
    /// Every definition of a theorem's or assumption's statement, copies
    /// an `INSTANCE` made included.
    theorem_ids: std::collections::HashSet<DefId>,
    /// Operators a `RECURSIVE` statement declared and no definition has
    /// defined yet, with the id their definition takes: SANY makes the
    /// operator at the statement, so that an `INSTANCE`'s substitution
    /// written before the definition may name it.
    recursive_pending: HashMap<String, DefId>,
    /// Each module's definitions in the order an `INSTANCE` of it brings
    /// them (`context::instanced`).
    enumerations: HashMap<String, Vec<String>>,
    /// The module being lowered.
    module: String,
    module_id: usize,
    file: Option<Arc<str>>,
    /// The names visible at module level.
    globals: HashMap<String, Global>,
    /// Bound names, innermost last.
    locals: Vec<(String, Local)>,
    /// The function and path `@` stands for, innermost last.
    at: Vec<(IrExpr, IrExpr)>,
    /// The semantic errors found so far: lowering goes on past each, as
    /// SANY does, so that all of them are reported together.
    /// Each with the place it is ordered by.
    errors: Vec<((u32, u32), SemanticError)>,
    /// Where each declaration, parameter and definition is written, for
    /// SANY's errors of a name declared or defined twice.
    decl_at: HashMap<DeclId, Loc>,
    param_at: HashMap<ParamId, Loc>,
    def_at: HashMap<DefId, Loc>,
    /// Where the module-level definition or assumption being lowered
    /// starts: what its module declares or defines after it is not yet
    /// declared for the names it binds, as in SANY.
    unit_start: Option<(Arc<str>, u32, u32)>,
    /// Where each name of the module being lowered is first declared or
    /// defined (a `RECURSIVE` statement included): a module-level unit
    /// written before that does not see it, as in SANY.
    declared_here: HashMap<String, (u32, u32)>,
    /// The `LET` definitions whose bodies are being lowered: bound before
    /// their bodies for recursion, but not declared there for SANY.
    defining: Vec<DefId>,
    /// Where the names a label must list start among `locals`: those
    /// bound since the definition's body or the enclosing label began.
    label_base: usize,
    /// Each assumption's module, place among the module's, and where it
    /// is written from its keyword: SANY's level error is placed there.
    assume_at: Vec<(usize, usize, Option<Loc>)>,
}

/// SANY's built-in for an infix operator.
fn infix_builtin(op: &str) -> Option<BuiltIn> {
    Some(match op {
        "=>" => BuiltIn::Implies,
        "<=>" | "\\equiv" => BuiltIn::Equiv,
        "/\\" | "\\land" => BuiltIn::And,
        "\\/" | "\\lor" => BuiltIn::Or,
        "=" => BuiltIn::Eq,
        "/=" | "#" => BuiltIn::Neq,
        "\\in" => BuiltIn::In,
        "\\notin" => BuiltIn::NotIn,
        "\\" => BuiltIn::SetMinus,
        "\\cup" | "\\union" => BuiltIn::Cup,
        "\\cap" | "\\intersect" => BuiltIn::Cap,
        "\\subseteq" => BuiltIn::SubsetEq,
        "~>" => BuiltIn::LeadsTo,
        "\\cdot" => BuiltIn::Cdot,
        "-+->" => BuiltIn::PlusArrow,
        _ => return None,
    })
}

/// SANY's built-in for a prefix operator.
fn prefix_builtin(op: &str) -> Option<BuiltIn> {
    Some(match op {
        "~" | "\\lnot" | "\\neg" => BuiltIn::Not,
        "[]" => BuiltIn::Always,
        "<>" => BuiltIn::Eventually,
        "ENABLED" => BuiltIn::Enabled,
        "UNCHANGED" => BuiltIn::Unchanged,
        "SUBSET" => BuiltIn::Subset,
        "UNION" => BuiltIn::Union,
        "DOMAIN" => BuiltIn::Domain,
        _ => return None,
    })
}

/// SANY's built-in for a postfix operator passed as an argument: the
/// prime (`F(')`).
fn postfix_builtin(op: &str) -> Option<BuiltIn> {
    (op == "'").then_some(BuiltIn::Prime)
}

/// SANY's built-in constants.
fn constant_builtin(name: &str) -> Option<BuiltIn> {
    Some(match name {
        "TRUE" => BuiltIn::True,
        "FALSE" => BuiltIn::False,
        "BOOLEAN" => BuiltIn::Boolean,
        "STRING" => BuiltIn::String,
        _ => return None,
    })
}

/// Where each segment of `A(x)!B!C` written at `span` starts: after the
/// one before, its arguments' parentheses and the `!` (written without
/// spaces, as such names are).
fn segment_starts(span: Span, segs: &[(String, Vec<Expr>)]) -> Vec<(u32, u32)> {
    let mut out = Vec::with_capacity(segs.len());
    let mut at = (span.line, span.col);
    for (name, args) in segs {
        out.push(at);
        at = match args.last() {
            Some(a) => (a.span.end_line, a.span.end_col + 3),
            None => {
                let width = u32::try_from(name.chars().count()).unwrap_or(0);
                (at.0, at.1 + width + 1)
            }
        };
    }
    out
}

/// Where the segment `name` starting at `start` is.
fn segment_span(start: (u32, u32), name: &str) -> Span {
    let width = u32::try_from(name.chars().count()).unwrap_or(1);
    Span {
        line: start.0,
        col: start.1,
        end_line: start.0,
        end_col: start.1 + width.saturating_sub(1),
    }
}

/// SANY's error of a built-in constant (`TRUE`, `BOOLEAN`) declared,
/// defined or bound.
fn built_in_redefined(name: &str) -> String {
    format!("Symbol {name} is a built-in operator, and cannot be redefined.")
}

/// SANY's error of a name declared, defined or bound where it already is.
fn multiply_defined(name: &str, earlier: &Loc) -> String {
    format!(
        "Multiply-defined symbol '{name}': this definition or declaration conflicts \nwith the one at {earlier}."
    )
}

/// SANY's warning of a name defined, or declared as the same kind, again.
fn duplicated(name: &str, earlier: &Loc) -> String {
    format!(
        "Multiple declarations or definitions for symbol {name}.  \nThis duplicates the one at {earlier}."
    )
}

/// A number as written: decimal, or `\b`, `\o`, `\h` and its digits.
fn number(text: &str) -> R<i64> {
    let bad = || LowerError::Unsupported(format!("the number {text}"));
    let (digits, radix) = match text.get(..2) {
        Some("\\b" | "\\B") => (&text[2..], 2),
        Some("\\o" | "\\O") => (&text[2..], 8),
        Some("\\h" | "\\H") => (&text[2..], 16),
        _ => (text, 10),
    };
    if digits.contains('.') {
        return Err(bad());
    }
    i64::from_str_radix(digits, radix).map_err(|_| bad())
}

fn apply(op: OpRef, args: Vec<Arg>, bounds: Vec<IrBound>) -> IrKind {
    IrKind::Apply { op, args, bounds }
}

fn built(b: BuiltIn, args: Vec<IrExpr>) -> IrKind {
    apply(
        OpRef::BuiltIn(b),
        args.into_iter().map(Arg::Expr).collect(),
        Vec::new(),
    )
}

impl Lowering {
    fn loc(&self, span: Span) -> Option<Loc> {
        let module = self.file.clone()?;
        Some(Loc {
            module,
            begin_line: span.line,
            begin_column: span.col,
            end_line: span.end_line,
            end_column: span.end_col,
        })
    }

    fn node(&self, kind: IrKind, span: Span) -> IrExpr {
        IrExpr {
            kind,
            level: None,
            loc: self.loc(span),
        }
    }

    fn string(&mut self, text: &str) -> StrId {
        if let Some(&id) = self.string_ids.get(text) {
            return id;
        }
        let id = StrId::new(self.strings.len());
        self.strings.push(text.to_owned());
        self.string_ids.insert(text.to_owned(), id);
        id
    }

    fn str_expr(&mut self, text: &str, span: Span) -> IrExpr {
        let id = self.string(text);
        self.node(IrKind::Str(id), span)
    }

    fn param(&mut self, name: &str, arity: usize, span: Option<Span>) -> ParamId {
        let id = ParamId::new(self.params.len());
        let loc = span.and_then(|s| self.loc(s));
        self.params.push(Param {
            name: name.to_owned(),
            arity: u32::try_from(arity).unwrap_or(u32::MAX),
            loc,
        });
        id
    }

    // ---- Modules ----

    /// A module; `outer` is what a module written inside another sees of
    /// it (the names declared and defined before it), empty otherwise.
    fn module(
        &mut self,
        m: &Module,
        load: &mut dyn FnMut(&str) -> Option<Module>,
        outer: HashMap<String, Global>,
    ) -> R<()> {
        self.module.clone_from(&m.name);
        // The module's id is its place when it starts: those written
        // inside it come after it.
        let id = self.modules.len();
        self.module_id = id;
        self.modules.push(IrModule {
            name: m.name.clone(),
            extends: m.extends.clone(),
            constants: Vec::new(),
            variables: Vec::new(),
            defs: Vec::new(),
            instances: Vec::new(),
            assumes: Vec::new(),
            loc: None,
        });
        // A module inside another is in the outer one's file.
        if outer.is_empty() {
            self.file = Some(Arc::from(m.name.as_str()));
        }
        self.globals = outer;
        self.unit_start = None;
        self.declared_here = HashMap::new();
        // What `EXTENDS` brings: the names of those modules not local.
        let mut own: HashMap<String, (Global, bool)> = HashMap::new();
        for name in &m.extends {
            if let Some(scope) = self.scopes.get(name) {
                for (n, (g, local)) in scope {
                    if !local {
                        own.entry(n.clone()).or_insert((*g, false));
                    }
                }
            }
        }
        for (n, (g, _)) in &own {
            self.globals.insert(n.clone(), *g);
        }
        let mut assumes = Vec::new();
        let mut instances = Vec::new();
        let mut theorems: Vec<DefId> = m
            .extends
            .iter()
            .filter_map(|n| self.theorems.get(n))
            .flatten()
            .copied()
            .collect();
        // Declarations and definitions' ids first, so that a definition
        // may name one written after it (`RECURSIVE`).
        let mut bodies = Vec::new();
        for unit in &m.units {
            match unit {
                Unit::Constants(cs) => {
                    for (name, arity, span) in cs {
                        self.declare_here(name, *span);
                        let g = self.declared(name, DeclKind::Constant, *arity, *span);
                        self.globals.insert(name.clone(), g);
                        own.insert(name.clone(), (g, false));
                    }
                }
                Unit::Variables(vs) => {
                    for (name, span) in vs {
                        self.declare_here(name, *span);
                        let g = self.declared(name, DeclKind::Variable, 0, *span);
                        self.globals.insert(name.clone(), g);
                        own.insert(name.clone(), (g, false));
                    }
                }
                Unit::Definition(d) => {
                    self.declare_here(&d.name, d.span);
                    let at = self.loc(d.span);
                    let pending = self.recursive_pending.remove(&d.name);
                    let earlier = match pending {
                        Some(_) => None,
                        None => self.visible(&d.name),
                    };
                    let again = self.defined_again(&d.name, d.params.len(), at.as_ref(), earlier);
                    let id = pending.unwrap_or_else(|| {
                        self.defs.push(None);
                        DefId::new(self.defs.len() - 1)
                    });
                    if let Some(at) = at {
                        self.def_at.insert(id, at);
                    }
                    // A definition refused keeps the name the one before.
                    let g = Global::Def(id, d.params.len());
                    if !again {
                        self.globals.insert(d.name.clone(), g);
                        own.insert(d.name.clone(), (g, d.local));
                    }
                    bodies.push((id, d.clone()));
                }
                // `ASSUME A == e`, `LEMMA L == e`: `A` and `L` name `e`.
                Unit::Assume(Some(name), e, _) | Unit::Theorem(Some(name), Some(e)) => {
                    self.declare_here(name, e.span);
                    let id = DefId::new(self.defs.len());
                    self.defs.push(None);
                    let g = Global::Def(id, 0);
                    if !self.globals.contains_key(name) {
                        self.globals.insert(name.clone(), g);
                        own.insert(name.clone(), (g, false));
                    }
                    theorems.push(id);
                    self.theorem_ids.insert(id);
                    bodies.push((
                        id,
                        Definition {
                            name: name.clone(),
                            params: Vec::new(),
                            param_spans: Vec::new(),
                            function: None,
                            body: e.clone(),
                            local: false,
                            recursive: false,
                            line: e.span.line,
                            span: e.span,
                        },
                    ));
                }
                Unit::Instance(i) => {
                    let record = self.instance_unit(i, &mut own, &mut theorems)?;
                    instances.push(record);
                }
                Unit::Module(inner) => self.inner_module(inner, load)?,
                Unit::Recursive(rs) => {
                    for (name, arity, span) in rs {
                        self.declare_here(name, *span);
                        if !self.globals.contains_key(name) {
                            let id = DefId::new(self.defs.len());
                            self.defs.push(None);
                            self.globals.insert(name.clone(), Global::Def(id, *arity));
                            self.recursive_pending.insert(name.clone(), id);
                        }
                    }
                }
                Unit::Assume(..) | Unit::Theorem(..) | Unit::Proof | Unit::Separator => {}
            }
        }
        self.recursive_undefined(m);
        self.assume_in_recursive_section(m);
        for (id, d) in &bodies {
            let def = self.definition(d)?;
            self.defs[id.index()] = Some(def);
        }
        for unit in &m.units {
            if let Unit::Assume(name, e, span) = unit {
                self.unit_start = self.file.clone().map(|f| (f, e.span.line, e.span.col));
                let at = self.loc(*span);
                self.assume_at.push((id, assumes.len(), at));
                let body = self.expr(e)?;
                assumes.push(Assume {
                    name: name.clone(),
                    loc: body.loc.clone(),
                    body,
                });
            }
        }
        let order = declarations(m, load);
        let pick = |names: &[String]| -> Vec<DeclId> {
            names
                .iter()
                .filter_map(|n| match self.globals.get(n) {
                    Some(Global::Decl(id, _)) => Some(*id),
                    _ => None,
                })
                .collect()
        };
        let constants = pick(&order.constants);
        let variables = pick(&order.variables);
        let defs = order
            .visible
            .iter()
            .filter_map(|n| match own.get(n) {
                Some((Global::Def(id, _), _)) => Some(*id),
                _ => None,
            })
            .collect();
        self.modules[id] = IrModule {
            name: m.name.clone(),
            extends: m.extends.clone(),
            constants,
            variables,
            defs,
            instances,
            assumes,
            loc: None,
        };
        self.scopes.insert(m.name.clone(), own);
        self.theorems.insert(m.name.clone(), theorems);
        self.enumerations
            .insert(m.name.clone(), crate::context::instanced(m, load));
        Ok(())
    }

    /// SANY's error of an `ASSUME` written after a `RECURSIVE` statement
    /// and before every name it declares is defined.
    fn assume_in_recursive_section(&mut self, m: &Module) {
        let mut pending: Vec<&str> = Vec::new();
        for unit in &m.units {
            match unit {
                Unit::Recursive(rs) => pending.extend(rs.iter().map(|(n, _, _)| n.as_str())),
                Unit::Definition(d) => pending.retain(|n| *n != d.name),
                Unit::Assume(_, _, span) if !pending.is_empty() => {
                    let at = self.loc(*span);
                    self.error(
                        at,
                        "An ASSUME may not appear within a recursive definition section."
                            .to_owned(),
                    );
                }
                _ => {}
            }
        }
    }

    /// SANY's error of each name `m` declares `RECURSIVE` and does not
    /// define; the name is declared all the same.
    fn recursive_undefined(&mut self, m: &Module) {
        for unit in &m.units {
            let Unit::Recursive(rs) = unit else {
                continue;
            };
            for (name, _, span) in rs {
                let defined = m
                    .units
                    .iter()
                    .any(|u| matches!(u, Unit::Definition(d) if d.name == *name));
                if !defined && self.recursive_pending.remove(name).is_some() {
                    // Reported after the module's other errors, as SANY
                    // finds it at the module's end.
                    let at = self.loc(*span);
                    self.errors.push((
                        (u32::MAX, span.line),
                        SemanticError {
                            at,
                            message: format!(
                                "Symbol {name} declared in RECURSIVE statement but not defined."
                            ),
                            warning: false,
                        },
                    ));
                }
            }
        }
    }

    /// A module-level `INSTANCE`: the names it adds bound, with their
    /// place (a name already bound keeps its binding, as in SANY's
    /// `SymbolTable.addSymbol`), the theorems it brings kept with the
    /// module's.
    fn instance_unit(
        &mut self,
        i: &crate::ast::Instance,
        own: &mut HashMap<String, (Global, bool)>,
        theorems: &mut Vec<DefId>,
    ) -> R<kripke_ir::Instance> {
        let (names, record) = self.instance(i)?;
        for (name, g) in names {
            if self.globals.contains_key(&name) {
                continue;
            }
            self.declare_here(&name, i.span);
            if let Global::Def(id, _) = g
                && self.theorem_ids.contains(&id)
            {
                theorems.push(id);
            }
            self.globals.insert(name.clone(), g);
            own.insert(name, (g, i.local));
        }
        Ok(record)
    }

    /// A module written inside the one being lowered: it sees what the
    /// outer one declared before it, and the outer one's state is put
    /// back after it.
    fn inner_module(
        &mut self,
        inner: &Module,
        load: &mut dyn FnMut(&str) -> Option<Module>,
    ) -> R<()> {
        let saved = (
            self.module.clone(),
            self.module_id,
            self.file.clone(),
            self.globals.clone(),
            std::mem::take(&mut self.declared_here),
            self.unit_start.take(),
        );
        let r = self.module(inner, load, saved.3.clone());
        (
            self.module,
            self.module_id,
            self.file,
            self.globals,
            self.declared_here,
            self.unit_start,
        ) = saved;
        r
    }

    /// What an `INSTANCE` brings in, as SANY makes it, and the instance.
    /// A named one (`I(p) == INSTANCE M`): `I!Op` for each definition
    /// visible in `M` that is not local, taking `p` before `Op`'s own
    /// parameters. An unnamed one: `Op` itself, as the same definition
    /// unless the instance is `LOCAL` or `Op`'s module has parameters to
    /// substitute, when it is a new one of this module. A new
    /// definition's body is the original's under the substitutions:
    /// `WITH`'s, and `x <- x` for each constant and variable of `M` it
    /// leaves out.
    fn instance(
        &mut self,
        i: &crate::ast::Instance,
    ) -> R<(Vec<(String, Global)>, kripke_ir::Instance)> {
        let missing = || LowerError::Module(i.module.clone());
        let scope = self.scopes.get(&i.module).ok_or_else(missing)?.clone();
        let m = self
            .modules
            .iter()
            .find(|m| m.name == i.module)
            .ok_or_else(missing)?
            .clone();
        let depth = self.locals.len();
        let params: Vec<(String, ParamId, usize)> = i
            .name
            .iter()
            .flat_map(|(_, ps)| ps.iter())
            .map(|(n, arity)| (n.clone(), self.param(n, *arity, None), *arity))
            .collect();
        for (n, id, arity) in &params {
            self.locals.push((n.clone(), Local::Param(*id, *arity)));
        }
        let substs = self.substitutions(i, &m);
        self.locals.truncate(depth);
        let substs = substs?;
        let param_ids: Vec<ParamId> = params.iter().map(|(_, id, _)| *id).collect();

        let mut out = Vec::new();
        let theorems = self.theorems.get(&i.module).cloned().unwrap_or_default();
        for &id in m.defs.iter().chain(&theorems) {
            let Some(def) = self.defs[id.index()].clone() else {
                continue;
            };
            if !matches!(scope.get(&def.name), Some((_, false))) {
                continue;
            }
            let origin = &self.modules[def.module.index()];
            let substituted = !origin.constants.is_empty() || !origin.variables.is_empty();
            let (name, new) = match &i.name {
                Some((prefix, _)) => (format!("{prefix}!{}", def.name), true),
                None => (def.name.clone(), i.local || substituted),
            };
            if !new {
                out.push((name, Global::Def(id, def.params.len())));
                continue;
            }
            let mut ps = param_ids.clone();
            ps.extend(def.params.iter().copied());
            let arity = ps.len();
            let body = if substs.is_empty() {
                def.body.clone()
            } else {
                // SANY's location of the substitution: the instance's.
                IrExpr {
                    level: None,
                    loc: self.loc(i.span),
                    kind: IrKind::SubstIn {
                        substs: substs.clone(),
                        body: Box::new(def.body.clone()),
                    },
                }
            };
            let copy = DefId::new(self.defs.len());
            self.defs.push(Some(OpDef {
                name: name.clone(),
                module: ModuleId::new(self.module_id),
                params: ps,
                body,
                level: None,
                recursive: def.recursive,
                local: i.local,
                // SANY's location of a definition an instance makes: the
                // instance's.
                loc: self.loc(i.span),
            }));
            if self.theorem_ids.contains(&id) {
                self.theorem_ids.insert(copy);
            }
            out.push((name, Global::Def(copy, arity)));
        }
        let record = kripke_ir::Instance {
            name: i.name.as_ref().map(|(n, _)| n.clone()),
            module: i.module.clone(),
            substs,
            params: param_ids,
            local: i.local,
            loc: self.loc(i.span),
        };
        Ok((out, record))
    }

    /// An instance's substitutions: for each constant and variable of
    /// `m`, `WITH`'s expression, or the name in this module.
    fn substitutions(&mut self, i: &crate::ast::Instance, m: &IrModule) -> R<Vec<Subst>> {
        let mut out = Vec::new();
        // SANY's error of a target the instanced module does not declare.
        for (k, (what, _)) in i.substs.iter().enumerate() {
            let declared = m
                .constants
                .iter()
                .chain(&m.variables)
                .any(|d| self.decls[d.index()].name == canonical(what));
            if !declared {
                let at = i.target_spans.get(k).and_then(|s| self.loc(*s));
                self.error(
                    at,
                    format!(
                        "Identifier '{what}' is not a legal target of a substitution. \nA legal target must be a declared CONSTANT or VARIABLE in the module being instantiated. \n(Also, check for warnings about multiple declarations of this same identifier.)"
                    ),
                );
            }
        }
        for &target in m.constants.iter().chain(&m.variables) {
            let (name, arity) = {
                let d = &self.decls[target.index()];
                (d.name.clone(), d.arity)
            };
            let with = match i.substs.iter().find(|(n, _)| canonical(n) == name) {
                Some((_, e)) => self.argument(e)?,
                None => {
                    // SANY's error of a declaration neither substituted nor
                    // declared where the instance is.
                    let Some((op, _)) = self.lookup(&name) else {
                        let at = self.loc(i.span);
                        let declared = self
                            .decl_at
                            .get(&target)
                            .map(ToString::to_string)
                            .unwrap_or_default();
                        let message = format!(
                            "Substitution missing for symbol {name} declared at {declared} \nand instantiated in module {}.",
                            self.module
                        );
                        self.error(at, message);
                        continue;
                    };
                    if arity > 0 {
                        Arg::Op { op, loc: None }
                    } else {
                        Arg::Expr(IrExpr {
                            kind: apply(op, Vec::new(), Vec::new()),
                            level: None,
                            loc: None,
                        })
                    }
                }
            };
            out.push(Subst { target, with });
        }
        Ok(out)
    }

    fn decl(&mut self, name: &str, kind: DeclKind, arity: usize) -> DeclId {
        let id = DeclId::new(self.decls.len());
        self.decls.push(Decl {
            name: name.to_owned(),
            kind,
            arity: u32::try_from(arity).unwrap_or(u32::MAX),
            loc: None,
        });
        id
    }

    /// A definition of the module or of a `LET`, its id already given.
    fn definition(&mut self, d: &Definition) -> R<OpDef> {
        let depth = self.locals.len();
        if depth == 0 {
            self.unit_start = self.file.clone().map(|f| (f, d.span.line, d.span.col));
        }
        let mut params = Vec::with_capacity(d.params.len());
        for (i, (n, arity)) in d.params.iter().enumerate() {
            let id = self.param(n, *arity, None);
            let at = d.param_spans.get(i).and_then(|s| self.loc(*s));
            self.bind(n, Local::Param(id, *arity), at);
            params.push(id);
        }
        // A label in the body lists the names bound in it, not these.
        let base = std::mem::replace(&mut self.label_base, self.locals.len());
        let body = match &d.function {
            None => self.expr(&d.body),
            Some(bounds) => self.function_def(&d.name, bounds, &d.body),
        };
        self.label_base = base;
        self.locals.truncate(depth);
        Ok(OpDef {
            name: d.name.clone(),
            module: ModuleId::new(self.module_id),
            params,
            body: body?,
            level: None,
            recursive: d.recursive,
            local: d.local,
            loc: self.loc(d.span),
        })
    }

    /// `f[x \in S] == e`: `$NonRecursiveFcnSpec`, or `$RecursiveFcnSpec`
    /// with `f` itself bound first when `e` names it.
    fn function_def(&mut self, name: &str, bounds: &[Bound], body: &Expr) -> R<IrExpr> {
        let span = body.span;
        let recursive = names(body, name);
        let depth = self.locals.len();
        let mut ir_bounds = Vec::new();
        if recursive {
            let f = self.param(name, 0, None);
            self.locals.push((name.to_owned(), Local::Param(f, 0)));
            ir_bounds.push(IrBound {
                params: vec![f],
                tuple: false,
                domain: None,
            });
        }
        let lowered = self.bounds(bounds).and_then(|b| {
            ir_bounds.extend(b);
            self.expr(body)
        });
        self.locals.truncate(depth);
        let op = if recursive {
            BuiltIn::RecursiveFcnSpec
        } else {
            BuiltIn::NonRecursiveFcnSpec
        };
        let kind = apply(OpRef::BuiltIn(op), vec![Arg::Expr(lowered?)], ir_bounds);
        Ok(self.node(kind, span))
    }

    // ---- Names ----

    fn lookup(&self, name: &str) -> Option<(OpRef, usize)> {
        for (n, l) in self.locals.iter().rev() {
            if n == name {
                return Some(match *l {
                    Local::Param(id, a) => (OpRef::Param(id), a),
                    Local::Def(id, a) => (OpRef::Def(id), a),
                });
            }
        }
        // A name of this module declared after the unit being lowered is
        // not declared there yet.
        if let (Some(&at), Some((_, line, col))) = (self.declared_here.get(name), &self.unit_start)
            && at >= (*line, *col)
        {
            return None;
        }
        match self.globals.get(name)? {
            Global::Def(id, a) => Some((OpRef::Def(*id), *a)),
            Global::Decl(id, a) => Some((OpRef::Decl(*id), *a)),
        }
    }

    /// `name` declared or defined at `at` in the module being lowered,
    /// where it was not before.
    fn declare_here(&mut self, name: &str, at: Span) {
        self.declared_here
            .entry(name.to_owned())
            .or_insert((at.line, at.col));
    }

    // ---- Names declared twice ----

    /// What `name` already is where it is declared, defined or bound
    /// now, as SANY's context has it: where that is written, and the
    /// arity of a definition (`None` for a declaration or bound name).
    /// What the module writes after the unit being lowered is not
    /// declared yet.
    fn visible(&self, name: &str) -> Option<(Option<Loc>, Option<usize>)> {
        for (n, l) in self.locals.iter().rev() {
            if matches!(l, Local::Def(id, _) if self.defining.contains(id)) {
                continue;
            }
            if n == name {
                return Some(match *l {
                    Local::Param(id, _) => (self.param_at.get(&id).cloned(), None),
                    Local::Def(id, a) => (self.def_at.get(&id).cloned(), Some(a)),
                });
            }
        }
        let g = *self.globals.get(name)?;
        let (at, def) = match g {
            Global::Decl(id, _) => (self.decl_at.get(&id).cloned(), None),
            Global::Def(id, a) => (
                self.def_at.get(&id).cloned().or_else(|| {
                    self.defs
                        .get(id.index())
                        .and_then(|d| d.as_ref())
                        .and_then(|d| d.loc.clone())
                }),
                Some(a),
            ),
        };
        if let (Some(a), Some((file, line, col))) = (&at, &self.unit_start)
            && a.module == *file
            && (a.begin_line, a.begin_column) >= (*line, *col)
        {
            return None;
        }
        Some((at, def))
    }

    /// `name` bound as `l` (a parameter or a bound name) written at `at`:
    /// SANY's error when it is already declared, defined or bound.
    fn bind(&mut self, name: &str, l: Local, at: Option<Loc>) {
        if constant_builtin(name).is_some() {
            self.error(at.clone(), built_in_redefined(name));
        } else if let (Some(at), Some((Some(earlier), _))) = (&at, self.visible(name)) {
            self.error(Some(at.clone()), multiply_defined(name, &earlier));
        }
        if let (Local::Param(id, _), Some(at)) = (l, at) {
            self.param_at.insert(id, at);
        }
        self.locals.push((name.to_owned(), l));
    }

    /// A definition of `name` with `arity` parameters written at `at`,
    /// where `earlier` is what the name already is: SANY's error, then its
    /// warning when that was a definition of the same arity, and its error
    /// otherwise. Whether it was refused.
    fn defined_again(
        &mut self,
        name: &str,
        arity: usize,
        at: Option<&Loc>,
        earlier: Option<(Option<Loc>, Option<usize>)>,
    ) -> bool {
        // TRUE, FALSE, BOOLEAN, STRING: SANY's two errors.
        if let (Some(at), Some(_)) = (at, constant_builtin(name)) {
            self.error(
                Some(at.clone()),
                format!("Operator {name} already defined or declared."),
            );
            self.error(Some(at.clone()), built_in_redefined(name));
            return true;
        }
        let (Some(at), Some((was, def))) = (at, earlier) else {
            return false;
        };
        self.error(
            Some(at.clone()),
            format!("Operator {name} already defined or declared."),
        );
        match (was, def) {
            (Some(was), Some(a)) if a == arity => {
                self.warning(Some(at.clone()), duplicated(name, &was));
            }
            (Some(was), _) => self.error(Some(at.clone()), multiply_defined(name, &was)),
            (None, _) => {}
        }
        true
    }

    /// A constant or variable `name` declared at `span`: SANY's warning,
    /// and the declaration before kept, when one of the same kind was
    /// declared before; its error when the name is something else.
    fn declared(&mut self, name: &str, kind: DeclKind, arity: usize, span: Span) -> Global {
        let at = self.loc(span);
        if constant_builtin(name).is_some() {
            self.error(at.clone(), built_in_redefined(name));
        }
        let earlier = self.globals.get(name).copied();
        if let (Some(at), Some(g)) = (&at, earlier) {
            let was = match g {
                Global::Decl(id, _) => self.decl_at.get(&id).cloned(),
                Global::Def(..) => self.visible(name).and_then(|(w, _)| w),
            };
            let same = matches!(g, Global::Decl(id, _) if self.decls[id.index()].kind == kind);
            match (was, same) {
                (Some(was), true) => {
                    self.warning(Some(at.clone()), duplicated(name, &was));
                    return g;
                }
                (Some(was), false) => self.error(Some(at.clone()), multiply_defined(name, &was)),
                (None, _) => {}
            }
        }
        let id = self.decl(name, kind, arity);
        if let Some(at) = at {
            self.decl_at.insert(id, at);
        }
        Global::Decl(id, arity)
    }

    // ---- Operator arguments ----

    /// The arity of each parameter of what `op` names, where known: a
    /// definition's (once lowered) and a constant operator's, whose
    /// parameters take values.
    fn parameter_arities(&self, op: OpRef) -> Option<Vec<usize>> {
        match op {
            OpRef::Def(id) => {
                let def = self.defs.get(id.index())?.as_ref()?;
                Some(
                    def.params
                        .iter()
                        .map(|p| self.params[p.index()].arity as usize)
                        .collect(),
                )
            }
            OpRef::Decl(id) => Some(vec![0; self.decls[id.index()].arity as usize]),
            _ => None,
        }
    }

    /// The arity of an operator written as a symbol: a built-in infix
    /// operator's 2, a prefix one's 1, a definition's its own.
    fn symbol_arity(&self, sym: &str) -> Option<usize> {
        if infix_builtin(sym).is_some() {
            return Some(2);
        }
        if prefix_builtin(sym).is_some() || postfix_builtin(sym).is_some() {
            return Some(1);
        }
        self.lookup(canonical(sym)).map(|(_, a)| a)
    }

    /// Where the definition `op` names is written, as SANY names an
    /// operator by its place.
    fn definition_place(&self, op: OpRef) -> String {
        let OpRef::Def(id) = op else {
            return String::new();
        };
        self.def_at
            .get(&id)
            .cloned()
            .or_else(|| self.defs.get(id.index())?.as_ref()?.loc.clone())
            .map(|l| l.to_string())
            .unwrap_or_default()
    }

    /// Whether what `op` names has a parameter that takes an operator.
    fn takes_operators(&self, op: OpRef) -> bool {
        self.parameter_arities(op)
            .is_some_and(|a| a.iter().any(|&n| n > 0))
    }

    /// SANY's errors of `name`'s arguments `args` (lowered as `lowered`)
    /// that are not what its parameters take: an operator of another
    /// arity, or an expression, where one taking arguments is required
    /// (then SANY's second error at the application `whole`), and an
    /// operator where a value is. `named` is where `name` is written.
    fn operator_arguments(
        &mut self,
        name: &str,
        op: OpRef,
        args: &[Expr],
        lowered: &[Arg],
        named: Span,
        whole: Span,
    ) {
        let Some(arities) = self.parameter_arities(op) else {
            return;
        };
        for (i, ((&want, a), l)) in arities.iter().zip(args).zip(lowered).enumerate() {
            let n = i + 1;
            if want == 0 {
                // An operator where a value is taken.
                if let (Arg::Op { op, .. }, ExprKind::Name(segs)) = (l, &a.kind)
                    && let Some((_, found)) = self.lookup(&segs[0].0).filter(|(r, _)| r == op)
                    && found > 0
                {
                    let at = self.loc(a.span);
                    let what = &segs[0].0;
                    self.error(
                        at,
                        format!("The operator {what} requires {found} arguments."),
                    );
                }
                continue;
            }
            // SANY's first error, if it gives one, and whether the
            // argument is wrong at all (then its error at the application).
            let (first, wrong) = match (&a.kind, l) {
                (ExprKind::Lambda(params, _), _) if params.len() != want => (
                    Some((
                        named,
                        format!(
                            "Lambda expression with arity {} used as argument {n} of operator `{name}', \nbut an operator of arity {want} is required.",
                            params.len()
                        ),
                    )),
                    true,
                ),
                (ExprKind::Lambda(..), _) => (None, false),
                (ExprKind::OpArg(sym), _) => match self.symbol_arity(sym) {
                    Some(found) if found != want => {
                        let callee = self.definition_place(op);
                        (
                            Some((
                                named,
                                format!(
                                    "Operator with incorrect arity passed as argument. \nOperator '{sym}' of arity {found} is argument number {n} (counting from 1) to operator `{callee}', \nbut an operator of arity {want} was expected."
                                ),
                            )),
                            true,
                        )
                    }
                    _ => (None, false),
                },
                // A name, or an instance's operator (`L!T`).
                (ExprKind::Name(segs), _) if segs.iter().all(|(_, args)| args.is_empty()) => {
                    let name = segs
                        .iter()
                        .map(|(n, _)| n.as_str())
                        .collect::<Vec<_>>()
                        .join("!");
                    match self.lookup(&name) {
                        Some((_, found)) if found != want => (
                            Some((
                                a.span,
                                format!(
                                    "Expected arity {want} but found operator of arity {found}."
                                ),
                            )),
                            true,
                        ),
                        // An operator whose own parameters take operators,
                        // where those of a parameter take values.
                        Some((r, _)) => (None, self.takes_operators(r)),
                        None => (None, false),
                    }
                }
                _ => (
                    Some((
                        a.span,
                        format!(
                            "An expression appears as argument number {n} (counting from 1) to operator '{name}', in a position an operator is required."
                        ),
                    )),
                    true,
                ),
            };
            if !wrong {
                continue;
            }
            // Both ordered by the first's place, as SANY reports them.
            let key = first
                .as_ref()
                .map_or((whole.line, whole.col), |(at, _)| (at.line, at.col));
            let whole_at = self.loc(whole);
            if let Some((at, message)) = first {
                let at = self.loc(at);
                self.errors.push((
                    key,
                    SemanticError {
                        at,
                        message,
                        warning: false,
                    },
                ));
            }
            self.errors.push((
                key,
                SemanticError {
                    at: whole_at,
                    message: format!(
                        "Argument number {n} to operator '{name}' \nshould be a {want}-parameter operator."
                    ),
                    warning: false,
                },
            ));
        }
    }

    /// The parameters of the label `name` written at `whole`, as SANY
    /// takes them: exactly the names bound since the definition's body
    /// or the enclosing label began, in any order. SANY's errors of a
    /// name that is not a parameter, one written twice, one not bound
    /// there, and one bound there and left out, all ordered by the label.
    fn label_parameters(
        &mut self,
        name: &str,
        written: &[(String, Span)],
        whole: Span,
    ) -> Vec<ParamId> {
        let start = self.label_base.min(self.locals.len());
        let bound: Vec<(String, ParamId)> = self.locals[start..]
            .iter()
            .filter_map(|(n, l)| match *l {
                Local::Param(id, 0) => Some((n.clone(), id)),
                _ => None,
            })
            .collect();
        let key = (whole.line, whole.col);
        let mut found: Vec<(Option<Loc>, String)> = Vec::new();
        let mut params = Vec::new();
        let mut extra = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        for (p, at) in written {
            if seen.contains(&p.as_str()) {
                found.push((
                    self.loc(whole),
                    format!("Repeated formal parameter {p} \nin label `{name}'."),
                ));
                continue;
            }
            seen.push(p);
            match bound.iter().rev().find(|(n, _)| n == p) {
                Some((_, id)) => params.push(*id),
                None => {
                    if !matches!(self.lookup(p), Some((OpRef::Param(_), _))) {
                        found.push((
                            self.loc(*at),
                            format!("Illegal parameter {p} of label `{name}'."),
                        ));
                    }
                    extra.push(p.as_str());
                }
            }
        }
        if !extra.is_empty() {
            let listed: String = extra.iter().map(|p| format!(" {p} ")).collect();
            found.push((
                self.loc(whole),
                format!("Label {name} declares extra parameter(s) {listed} "),
            ));
        }
        for (n, _) in &bound {
            if !seen.contains(&n.as_str()) {
                found.push((
                    self.loc(whole),
                    format!("Label {name} must contain formal parameter `{n}'."),
                ));
            }
        }
        for (at, message) in found {
            self.errors.push((
                key,
                SemanticError {
                    at,
                    message,
                    warning: false,
                },
            ));
        }
        params
    }

    /// One of SANY's warnings at `at`, ordered by its place.
    fn warning(&mut self, at: Option<Loc>, message: String) {
        let key = at
            .as_ref()
            .map_or((0, 0), |a| (a.begin_line, a.begin_column));
        self.errors.push((
            key,
            SemanticError {
                at,
                message,
                warning: true,
            },
        ));
    }

    /// A semantic error at `at`, ordered by its place.
    fn error(&mut self, at: Option<Loc>, message: String) {
        let key = at
            .as_ref()
            .map_or((0, 0), |a| (a.begin_line, a.begin_column));
        self.errors.push((
            key,
            SemanticError {
                at,
                message,
                warning: false,
            },
        ));
    }

    /// A user's operator written as a symbol (`+`, `(+)`, `-.`), written
    /// at `at` in `whole`, a `fix` (prefix, infix or postfix) operator:
    /// `None` when nothing defines it, after recording SANY's two errors.
    fn symbol(&mut self, op: &str, at: Span, fix: &str, whole: Span) -> Option<OpRef> {
        if let Some((r, _)) = self.lookup(canonical(op)) {
            return Some(r);
        }
        // As written: a symbol narrower than its ASCII form was written in
        // Unicode (`⊂` for `\subset`), each user-definable one in one way.
        let width = at.end_col.saturating_sub(at.col) + 1;
        let op = if at.line == at.end_line && width as usize != op.chars().count() {
            UNICODE_OPERATORS
                .iter()
                .find(|(u, a)| *a == op && u.chars().count() == width as usize)
                .map_or(op, |(u, _)| u)
        } else {
            op
        };
        // SANY's messages pass the symbol through a format string, which
        // halves `%%` (`'%'` for `%%`).
        let op = op.replace("%%", "%");
        let key = (whole.line, whole.col);
        let message = format!("Could not find declaration or definition of symbol '{op}'.");
        self.errors.push((
            key,
            SemanticError {
                at: self.loc(at),
                message,
                warning: false,
            },
        ));
        let message = format!("Couldn't resolve {fix} operator symbol `{op}'.");
        self.errors.push((
            key,
            SemanticError {
                at: self.loc(whole),
                message,
                warning: false,
            },
        ));
        None
    }

    /// A user's operator written as a symbol (`+`, `\leq`, `-.`).
    fn operator(&self, op: &str) -> R<OpRef> {
        self.lookup(canonical(op))
            .map(|(r, _)| r)
            .ok_or_else(|| LowerError::Undefined {
                name: op.to_owned(),
                at: None,
            })
    }

    /// An operator's argument: an operator itself when it names one that
    /// takes arguments, or is a symbol; an expression otherwise.
    fn argument(&mut self, e: &Expr) -> R<Arg> {
        match &e.kind {
            // A definition named `LAMBDA`, passed as an operator.
            ExprKind::Lambda(names, body) => {
                let depth = self.locals.len();
                let params: Vec<ParamId> = names
                    .iter()
                    .map(|n| {
                        let id = self.param(n, 0, None);
                        self.locals.push((n.clone(), Local::Param(id, 0)));
                        id
                    })
                    .collect();
                let lowered = self.expr(body);
                self.locals.truncate(depth);
                let id = DefId::new(self.defs.len());
                self.defs.push(Some(OpDef {
                    name: "LAMBDA".to_owned(),
                    module: ModuleId::new(self.module_id),
                    params,
                    body: lowered?,
                    level: None,
                    recursive: false,
                    local: false,
                    loc: None,
                }));
                Ok(Arg::Op {
                    op: OpRef::Def(id),
                    loc: self.loc(e.span),
                })
            }
            ExprKind::OpArg(sym) => {
                let op = match infix_builtin(sym)
                    .or_else(|| prefix_builtin(sym))
                    .or_else(|| postfix_builtin(sym))
                {
                    Some(b) => OpRef::BuiltIn(b),
                    None => self.operator(sym)?,
                };
                Ok(Arg::Op {
                    op,
                    loc: self.loc(e.span),
                })
            }
            ExprKind::Name(segs) if segs.len() == 1 && segs[0].1.is_empty() => {
                match self.lookup(&segs[0].0) {
                    Some((op, arity)) if arity > 0 => Ok(Arg::Op {
                        op,
                        loc: self.loc(e.span),
                    }),
                    _ => Ok(Arg::Expr(self.expr(e)?)),
                }
            }
            // `L!T`: an instance's operator, passed as one, as SANY takes it.
            ExprKind::Name(segs) if segs.iter().all(|(_, args)| args.is_empty()) => {
                let name = segs
                    .iter()
                    .map(|(n, _)| n.as_str())
                    .collect::<Vec<_>>()
                    .join("!");
                match self.lookup(&name) {
                    Some((op @ OpRef::Def(_), arity)) if arity > 0 => Ok(Arg::Op {
                        op,
                        loc: self.loc(e.span),
                    }),
                    _ => Ok(Arg::Expr(self.expr(e)?)),
                }
            }
            _ => Ok(Arg::Expr(self.expr(e)?)),
        }
    }

    // ---- Expressions ----

    fn exprs(&mut self, es: &[Expr]) -> R<Vec<IrExpr>> {
        es.iter().map(|e| self.expr(e)).collect()
    }

    /// Bounds, their names bound from here on (the caller unbinds them).
    fn bounds(&mut self, bounds: &[Bound]) -> R<Vec<IrBound>> {
        let mut out = Vec::new();
        let mut names = Vec::new();
        for b in bounds {
            // A bound's set is outside the names bound so far in it.
            let domain = match &b.set {
                Some(s) => Some(self.expr(s)?),
                None => None,
            };
            let params: Vec<ParamId> = b.names.iter().map(|n| self.param(n, 0, None)).collect();
            for (i, (n, id)) in b.names.iter().zip(&params).enumerate() {
                names.push((n.clone(), *id, b.spans.get(i).copied()));
            }
            out.push(IrBound {
                params,
                tuple: b.tuple,
                domain,
            });
        }
        for (n, id, span) in names {
            let at = span.and_then(|s| self.loc(s));
            self.bind(&n, Local::Param(id, 0), at);
        }
        Ok(out)
    }

    /// `op` over `bounds` and the operands `f` lowers inside them.
    fn binding(
        &mut self,
        op: BuiltIn,
        bounds: &[Bound],
        span: Span,
        f: impl FnOnce(&mut Self) -> R<Vec<IrExpr>>,
    ) -> R<IrExpr> {
        let depth = self.locals.len();
        let r = self.bounds(bounds).and_then(|b| Ok((b, f(self)?)));
        self.locals.truncate(depth);
        let (b, args) = r?;
        let kind = apply(
            OpRef::BuiltIn(op),
            args.into_iter().map(Arg::Expr).collect(),
            b,
        );
        Ok(self.node(kind, span))
    }

    #[allow(clippy::too_many_lines)]
    /// `e` lowered; an unknown name in it placed at the innermost
    /// expression that uses it.
    /// An unknown name is recorded, in SANY's words, and the expression
    /// lowered as a placeholder, so that the rest is read and its errors
    /// found too ([`LowerError::Semantic`]).
    fn expr(&mut self, e: &Expr) -> R<IrExpr> {
        match self.expr_unplaced(e) {
            Err(LowerError::Undefined { name, at }) => {
                let at = at.or_else(|| self.loc(e.span));
                self.error(at, format!("Unknown operator: `{name}'."));
                Ok(self.node(IrKind::Num(0), e.span))
            }
            other => other,
        }
    }

    fn expr_unplaced(&mut self, e: &Expr) -> R<IrExpr> {
        let span = e.span;
        let kind = match &e.kind {
            ExprKind::Num(n) => IrKind::Num(number(n)?),
            ExprKind::Str(s) => IrKind::Str(self.string(s)),
            ExprKind::Name(segs) if segs.len() > 1 => {
                // `I(x)!Op(y)`: the definition `I!Op`, applied to the
                // instance's arguments, then the operator's.
                let path: Vec<&str> = segs.iter().map(|(n, _)| n.as_str()).collect();
                let name = path.join("!");
                let starts = segment_starts(span, segs);
                // `x!y` of a declaration or bound name: SANY's error at
                // the name.
                if let Some((OpRef::Decl(_) | OpRef::Param(_), _)) = self.lookup(path[0]) {
                    let at = self.loc(segment_span(starts[0], path[0]));
                    self.error(at, format!("Cannot take subexpression of `{}'.", path[0]));
                    return Ok(self.node(IrKind::Num(0), span));
                }
                // `Inv!2`, `Op!:`, `Op!<<`: a subexpression by its place.
                // (`R!+` is an operator through an instance, not one.)
                let selector = |s: &str| {
                    s.chars().all(|c| c.is_ascii_digit()) || matches!(s, ":" | "<<" | ">>" | "@")
                };
                if let Some(first) = path.iter().skip(1).position(|s| selector(s)) {
                    let kind = self.subexpression(segs, first + 1, &name, &starts)?;
                    return Ok(self.node(kind, span));
                }
                let Some((op, _)) = self.lookup(&name) else {
                    // `Inv!P0`: a definition, then labels in its body.
                    let def = (1..segs.len()).rev().find(|&k| {
                        let prefix: Vec<&str> = path[..k].to_vec();
                        matches!(self.lookup(&prefix.join("!")), Some((OpRef::Def(_), 0)))
                    });
                    return match def {
                        Some(k) => {
                            let kind = self.subexpression(segs, k, &name, &starts)?;
                            Ok(self.node(kind, span))
                        }
                        // SANY's error names the last segment, where it is.
                        None => {
                            let last = segs.len() - 1;
                            let at = self.loc(segment_span(starts[last], path[last]));
                            self.error(at, format!("Unknown operator: `{}'.", path[last]));
                            Ok(self.node(IrKind::Num(0), span))
                        }
                    };
                };
                let args = segs
                    .iter()
                    .flat_map(|(_, a)| a.iter())
                    .map(|a| self.argument(a))
                    .collect::<R<Vec<_>>>()?;
                apply(op, args, Vec::new())
            }
            ExprKind::Name(segs) => {
                let (name, args) = &segs[0];
                if args.is_empty()
                    && let Some(b) = constant_builtin(name)
                    && self.lookup(name).is_none()
                {
                    built(b, Vec::new())
                } else {
                    // An unknown name placed at the name itself, as SANY
                    // places it, not at its application.
                    let width = u32::try_from(name.chars().count()).unwrap_or(0);
                    let (op, arity) = self.lookup(name).ok_or_else(|| LowerError::Undefined {
                        name: name.clone(),
                        at: self.loc(Span {
                            end_line: span.line,
                            end_col: span.col + width.saturating_sub(1),
                            ..span
                        }),
                    })?;
                    if arity != args.len() {
                        // As SANY places it: the arguments in parentheses,
                        // or the name used without them.
                        let at = if args.is_empty() {
                            span
                        } else {
                            Span {
                                col: span.col + width,
                                ..span
                            }
                        };
                        let at = self.loc(at);
                        self.error(
                            at,
                            format!("The operator {name} requires {arity} arguments."),
                        );
                    }
                    let lowered = args
                        .iter()
                        .map(|a| self.argument(a))
                        .collect::<R<Vec<_>>>()?;
                    if arity == args.len() {
                        let named = Span {
                            end_line: span.line,
                            end_col: span.col + width.saturating_sub(1),
                            ..span
                        };
                        self.operator_arguments(name, op, args, &lowered, named, span);
                    }
                    apply(op, lowered, Vec::new())
                }
            }
            ExprKind::OpArg(sym) => {
                return Err(LowerError::Unsupported(format!(
                    "{sym} outside an argument"
                )));
            }
            ExprKind::At => {
                let Some((base, path)) = self.at.last().cloned() else {
                    let at = self.loc(span);
                    self.error(at, "@ used where its meaning is not defined.".to_owned());
                    return Ok(self.node(IrKind::Num(0), span));
                };
                IrKind::At {
                    base: Box::new(base),
                    path: Box::new(path),
                }
            }
            ExprKind::Prefix(op, at, a) => match prefix_builtin(op) {
                Some(b) => built(b, vec![self.expr(a)?]),
                None => {
                    let name = if *op == "-" { "-." } else { op };
                    // SANY reads no further than a symbol it cannot resolve.
                    let Some(r) = self.symbol(name, *at, "prefix", span) else {
                        return Ok(self.node(IrKind::Num(0), span));
                    };
                    let a = self.expr(a)?;
                    apply(r, vec![Arg::Expr(a)], Vec::new())
                }
            },
            ExprKind::Postfix(op, at, a) => {
                if *op == "'" {
                    built(BuiltIn::Prime, vec![self.expr(a)?])
                } else {
                    let Some(r) = self.symbol(op, *at, "postfix", span) else {
                        return Ok(self.node(IrKind::Num(0), span));
                    };
                    let a = self.expr(a)?;
                    apply(r, vec![Arg::Expr(a)], Vec::new())
                }
            }
            ExprKind::Infix(op, at, a, b) => match infix_builtin(op) {
                Some(builtin) => {
                    let (a, b) = (self.expr(a)?, self.expr(b)?);
                    built(builtin, vec![a, b])
                }
                None => {
                    let Some(r) = self.symbol(op, *at, "infix", span) else {
                        return Ok(self.node(IrKind::Num(0), span));
                    };
                    let (a, b) = (self.expr(a)?, self.expr(b)?);
                    apply(r, vec![Arg::Expr(a), Arg::Expr(b)], Vec::new())
                }
            },
            ExprKind::Junction(and, items) => {
                let items = self.exprs(items)?;
                built(
                    if *and {
                        BuiltIn::ConjList
                    } else {
                        BuiltIn::DisjList
                    },
                    items,
                )
            }
            ExprKind::Times(sets) => {
                let sets = self.exprs(sets)?;
                built(BuiltIn::CartesianProd, sets)
            }
            ExprKind::Quant(q, bounds, body) => {
                let bounded = bounds.iter().all(|b| b.set.is_some());
                let op = match (*q, bounded) {
                    ("\\A", true) => BuiltIn::BoundedForall,
                    ("\\A", false) => BuiltIn::UnboundedForall,
                    ("\\E", true) => BuiltIn::BoundedExists,
                    ("\\E", false) => BuiltIn::UnboundedExists,
                    ("\\AA", _) => BuiltIn::TemporalForall,
                    _ => BuiltIn::TemporalExists,
                };
                return self.binding(op, bounds, span, |l| Ok(vec![l.expr(body)?]));
            }
            ExprKind::Choose(bound, body) => {
                let op = if bound.set.is_some() {
                    BuiltIn::BoundedChoose
                } else {
                    BuiltIn::UnboundedChoose
                };
                return self.binding(op, std::slice::from_ref(bound), span, |l| {
                    Ok(vec![l.expr(body)?])
                });
            }
            ExprKind::SetEnum(items) => {
                let items = self.exprs(items)?;
                built(BuiltIn::SetEnumerate, items)
            }
            ExprKind::SetFilter(bound, test) => {
                return self.binding(BuiltIn::SubsetOf, std::slice::from_ref(bound), span, |l| {
                    Ok(vec![l.expr(test)?])
                });
            }
            ExprKind::SetMap(value, bounds) => {
                return self.binding(BuiltIn::SetOfAll, bounds, span, |l| {
                    Ok(vec![l.expr(value)?])
                });
            }
            ExprKind::Function(bounds, body) => {
                return self.binding(BuiltIn::FcnConstructor, bounds, span, |l| {
                    Ok(vec![l.expr(body)?])
                });
            }
            ExprKind::FunctionSet(a, b) => {
                let (a, b) = (self.expr(a)?, self.expr(b)?);
                built(BuiltIn::SetOfFcns, vec![a, b])
            }
            ExprKind::Record(fields) | ExprKind::RecordSet(fields) => {
                let op = if matches!(e.kind, ExprKind::Record(_)) {
                    BuiltIn::RcdConstructor
                } else {
                    BuiltIn::SetOfRcds
                };
                let mut pairs = Vec::new();
                let mut seen: Vec<&str> = Vec::new();
                for (name, at, value) in fields {
                    // SANY's error of each field named again.
                    if seen.contains(&name.as_str()) {
                        let at = self.loc(*at);
                        self.error(at, "Non-unique fields in constructor.".to_owned());
                    }
                    seen.push(name);
                    let n = self.str_expr(name, span);
                    let v = self.expr(value)?;
                    pairs.push(self.node(built(BuiltIn::Pair, vec![n, v]), span));
                }
                built(op, pairs)
            }
            ExprKind::Except(f, changes) => {
                let base = self.expr(f)?;
                let mut args = vec![base.clone()];
                for (path, value) in changes {
                    let mut steps = Vec::new();
                    for step in path {
                        steps.push(match step {
                            PathStep::Index(es) if es.len() == 1 => self.expr(&es[0])?,
                            PathStep::Index(es) => {
                                let es = self.exprs(es)?;
                                self.node(built(BuiltIn::Tuple, es), span)
                            }
                            PathStep::Field(n) => self.str_expr(n, span),
                        });
                    }
                    let seq = self.node(built(BuiltIn::Seq, steps), span);
                    self.at.push((base.clone(), seq.clone()));
                    let v = self.expr(value);
                    self.at.pop();
                    args.push(self.node(built(BuiltIn::Pair, vec![seq, v?]), span));
                }
                built(BuiltIn::Except, args)
            }
            ExprKind::Apply(f, args) => {
                let f = self.expr(f)?;
                let arg = if args.len() == 1 {
                    self.expr(&args[0])?
                } else {
                    let es = self.exprs(args)?;
                    self.node(built(BuiltIn::Tuple, es), span)
                };
                built(BuiltIn::FcnApply, vec![f, arg])
            }
            ExprKind::Field(r, name) => {
                let r = self.expr(r)?;
                let n = self.str_expr(name, span);
                built(BuiltIn::RcdSelect, vec![r, n])
            }
            ExprKind::Tuple(items) => {
                let items = self.exprs(items)?;
                built(BuiltIn::Tuple, items)
            }
            ExprKind::Subscript(angle, a, v) => {
                let (a, v) = (self.expr(a)?, self.expr(v)?);
                built(
                    if *angle {
                        BuiltIn::AngleAct
                    } else {
                        BuiltIn::SquareAct
                    },
                    vec![a, v],
                )
            }
            ExprKind::Fairness(strong, v, a) => {
                let (v, a) = (self.expr(v)?, self.expr(a)?);
                built(
                    if *strong {
                        BuiltIn::StrongFair
                    } else {
                        BuiltIn::WeakFair
                    },
                    vec![v, a],
                )
            }
            ExprKind::If(c, a, b) => {
                let es = vec![self.expr(c)?, self.expr(a)?, self.expr(b)?];
                built(BuiltIn::IfThenElse, es)
            }
            ExprKind::Case(arms, other) => {
                let mut pairs = Vec::new();
                for (guard, value) in arms {
                    let es = vec![self.expr(guard)?, self.expr(value)?];
                    pairs.push(self.node(built(BuiltIn::Pair, es), span));
                }
                if let Some(o) = other {
                    // SANY's `OTHER` guard: the string, without a location
                    // (or a level).
                    let other = self.string("$Other");
                    let guard = IrExpr::bare(IrKind::Str(other));
                    let v = self.expr(o)?;
                    pairs.push(self.node(built(BuiltIn::Pair, vec![guard, v]), span));
                }
                built(BuiltIn::Case, pairs)
            }
            ExprKind::Let(units, body) => {
                let depth = self.locals.len();
                let r = self.let_in(units, body);
                self.locals.truncate(depth);
                r?
            }
            ExprKind::Lambda(..) => {
                return Err(LowerError::Unsupported(
                    "LAMBDA outside an argument".to_owned(),
                ));
            }
            ExprKind::Label(name, written, body) => {
                let params = self.label_parameters(name, written, span);
                let base = std::mem::replace(&mut self.label_base, self.locals.len());
                let body = self.expr(body);
                self.label_base = base;
                IrKind::Label {
                    name: name.clone(),
                    params,
                    body: Box::new(body?),
                }
            }
        };
        Ok(self.node(kind, span))
    }

    /// `Inv!2`, `Thm!:`: SANY's `$Nop` of the subexpression itself, the
    /// definition's body followed by the selectors: a number takes that
    /// operand (from 1), `:` the body. `at` is the first selector's
    /// segment; the segments before it name the definition.
    /// `starts` is where each segment is written.
    fn subexpression(
        &mut self,
        segs: &[(String, Vec<Expr>)],
        at: usize,
        name: &str,
        starts: &[(u32, u32)],
    ) -> R<IrKind> {
        let refuse = || LowerError::Unsupported(format!("the subexpression name {name}"));
        if segs.iter().any(|(_, a)| !a.is_empty()) {
            return Err(refuse());
        }
        let def: Vec<&str> = segs[..at].iter().map(|(n, _)| n.as_str()).collect();
        let Some((OpRef::Def(id), 0)) = self.lookup(&def.join("!")) else {
            return Err(refuse());
        };
        let mut e = self.defs[id.index()]
            .as_ref()
            .ok_or_else(refuse)?
            .body
            .clone();
        for (s, _) in &segs[at..] {
            if s == ":" {
                continue;
            }
            // `Inv!P0`: the expression labeled `P0`, the label kept.
            if s.chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c == '_')
            {
                let Some(found) = labelled(&e, s) else {
                    // SANY's error at the label.
                    let k = segs.iter().position(|(n, _)| n == s).unwrap_or(0);
                    let at = self.loc(segment_span(starts[k], s));
                    self.error(at, format!("Cannot find label `{s}'."));
                    return Ok(IrKind::Num(0));
                };
                e = found;
                continue;
            }
            let k: usize = s.parse().map_err(|_| refuse())?;
            e = match e.kind {
                IrKind::Apply { args, .. } => match args.into_iter().nth(k.wrapping_sub(1)) {
                    Some(Arg::Expr(x)) => x,
                    _ => return Err(refuse()),
                },
                _ => return Err(refuse()),
            };
        }
        Ok(built(BuiltIn::Nop, vec![e]))
    }

    fn let_in(&mut self, units: &[Unit], body: &Expr) -> R<IrKind> {
        let mut defs = Vec::new();
        for unit in units {
            // `LET I == INSTANCE M IN ...`: the definitions `I!Op` of the
            // `LET`, in the order SANY lists them.
            if let Unit::Instance(i) = unit
                && let Some((prefix, _)) = &i.name
            {
                let (names, _) = self.instance(i)?;
                for (name, g) in &names {
                    if let Global::Def(id, arity) = g {
                        self.locals.push((name.clone(), Local::Def(*id, *arity)));
                    }
                }
                let order = self
                    .enumerations
                    .get(&i.module)
                    .cloned()
                    .unwrap_or_default();
                for n in order {
                    let full = format!("{prefix}!{n}");
                    if let Some((_, Global::Def(id, _))) = names.iter().find(|(x, _)| *x == full) {
                        defs.push(*id);
                    }
                }
                continue;
            }
            let Unit::Definition(d) = unit else {
                return Err(LowerError::Unsupported(
                    "an unnamed INSTANCE in a LET".to_owned(),
                ));
            };
            let at = self.loc(d.span);
            let earlier = self.visible(&d.name);
            let again = self.defined_again(&d.name, d.params.len(), at.as_ref(), earlier);
            let id = DefId::new(self.defs.len());
            self.defs.push(None);
            if let Some(at) = at {
                self.def_at.insert(id, at);
            }
            // Bound before its body, for a recursive one; a definition
            // refused keeps the name the one before.
            if !again {
                self.locals
                    .push((d.name.clone(), Local::Def(id, d.params.len())));
            }
            self.defining.push(id);
            let def = self.definition(d);
            self.defining.pop();
            let def = def?;
            self.defs[id.index()] = Some(def);
            defs.push(id);
        }
        Ok(IrKind::Let {
            defs,
            body: Box::new(self.expr(body)?),
        })
    }
}

/// The expression labeled `name` in `e`, its label kept: the first
/// found, outermost first.
fn labelled(e: &IrExpr, name: &str) -> Option<IrExpr> {
    if let IrKind::Label { name: n, .. } = &e.kind
        && n == name
    {
        return Some(e.clone());
    }
    match &e.kind {
        IrKind::Apply { args, bounds, .. } => args
            .iter()
            .filter_map(|a| match a {
                Arg::Expr(x) => Some(x),
                Arg::Op { .. } => None,
            })
            .chain(bounds.iter().filter_map(|b| b.domain.as_ref()))
            .find_map(|x| labelled(x, name)),
        IrKind::Let { body, .. } | IrKind::Label { body, .. } | IrKind::SubstIn { body, .. } => {
            labelled(body, name)
        }
        _ => None,
    }
}

/// Whether `e` names `name` (a recursive function definition).
fn names(e: &Expr, name: &str) -> bool {
    let mut found = false;
    visit(e, &mut |x| {
        if let ExprKind::Name(segs) = &x.kind
            && segs.first().is_some_and(|(n, _)| n == name)
        {
            found = true;
        }
    });
    found
}

/// Calls `f` on `e` and every expression inside it.
fn visit(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    let all = |es: &[Expr], f: &mut dyn FnMut(&Expr)| es.iter().for_each(|x| visit(x, f));
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Str(_) | ExprKind::At | ExprKind::OpArg(_) => {}
        ExprKind::Name(segs) => segs.iter().for_each(|(_, a)| all(a, f)),
        ExprKind::Prefix(_, _, a)
        | ExprKind::Postfix(_, _, a)
        | ExprKind::Lambda(_, a)
        | ExprKind::Label(_, _, a) => visit(a, f),
        ExprKind::Infix(_, _, a, b)
        | ExprKind::FunctionSet(a, b)
        | ExprKind::Subscript(_, a, b)
        | ExprKind::Fairness(_, a, b) => {
            visit(a, f);
            visit(b, f);
        }
        ExprKind::Junction(_, es)
        | ExprKind::Times(es)
        | ExprKind::SetEnum(es)
        | ExprKind::Tuple(es) => all(es, f),
        ExprKind::Quant(_, bs, body)
        | ExprKind::Function(bs, body)
        | ExprKind::SetMap(body, bs) => {
            bs.iter()
                .filter_map(|b| b.set.as_ref())
                .for_each(|s| visit(s, f));
            visit(body, f);
        }
        ExprKind::Choose(b, body) | ExprKind::SetFilter(b, body) => {
            if let Some(s) = &b.set {
                visit(s, f);
            }
            visit(body, f);
        }
        ExprKind::Record(fs) | ExprKind::RecordSet(fs) => {
            fs.iter().for_each(|(_, _, x)| visit(x, f));
        }
        ExprKind::Except(g, changes) => {
            visit(g, f);
            for (path, v) in changes {
                for step in path {
                    if let PathStep::Index(es) = step {
                        all(es, f);
                    }
                }
                visit(v, f);
            }
        }
        ExprKind::Apply(g, args) => {
            visit(g, f);
            all(args, f);
        }
        ExprKind::Field(r, _) => visit(r, f),
        ExprKind::If(c, a, b) => {
            visit(c, f);
            visit(a, f);
            visit(b, f);
        }
        ExprKind::Case(arms, other) => {
            for (g, v) in arms {
                visit(g, f);
                visit(v, f);
            }
            if let Some(o) = other {
                visit(o, f);
            }
        }
        ExprKind::Let(units, body) => {
            for u in units {
                if let Unit::Definition(d) = u {
                    visit(&d.body, f);
                }
            }
            visit(body, f);
        }
    }
}
