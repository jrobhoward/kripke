//! A specification: its modules and the tables their definitions,
//! declarations and parameters live in.

use crate::expr::{Expr, Subst};
use crate::ids::{DeclId, DefId, ModuleId, ParamId, StrId};
use crate::loc::{Level, Loc};

/// Whether a declaration is a constant or a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeclKind {
    /// `CONSTANT`.
    Constant,
    /// `VARIABLE`.
    Variable,
}

/// A `CONSTANT` or `VARIABLE` declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct Decl {
    /// Its name.
    pub name: String,
    /// Constant or variable.
    pub kind: DeclKind,
    /// The number of arguments of a constant operator (`CONSTANT F(_)`);
    /// 0 otherwise.
    pub arity: u32,
    /// Where it is declared.
    pub loc: Option<Loc>,
}

/// A formal parameter of a definition, or a bound variable.
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    /// Its name.
    pub name: String,
    /// The number of arguments of an operator parameter (`Op(F(_)) ==`);
    /// 0 otherwise.
    pub arity: u32,
    /// Where it is written.
    pub loc: Option<Loc>,
}

/// An operator definition: `Op(p1, ..., pn) == body`, including those of
/// `LET`s and those an instance brings in (`I!Op`).
#[derive(Debug, Clone, PartialEq)]
pub struct OpDef {
    /// Its name; `I!Op` for one an instance brings in.
    pub name: String,
    /// The module it belongs to: the first module, in dependency order,
    /// that lists it; for a `LET` definition, the module of the definition
    /// around it.
    pub module: ModuleId,
    /// Its parameters.
    pub params: Vec<ParamId>,
    /// Its body.
    pub body: Expr,
    /// Its level.
    pub level: Option<Level>,
    /// Declared `RECURSIVE`.
    pub recursive: bool,
    /// Declared `LOCAL`.
    pub local: bool,
    /// Where it is written.
    pub loc: Option<Loc>,
}

/// `INSTANCE M WITH ...`, named (`I == INSTANCE M`) or not.
#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    /// The instance's name, if it has one.
    pub name: Option<String>,
    /// The instantiated module's name.
    pub module: String,
    /// The substitutions.
    pub substs: Vec<Subst>,
    /// The instance's parameters (`I(x) == INSTANCE M`).
    pub params: Vec<ParamId>,
    /// Declared `LOCAL`.
    pub local: bool,
    /// Where it is written.
    pub loc: Option<Loc>,
}

/// `ASSUME e`, named or not.
#[derive(Debug, Clone, PartialEq)]
pub struct Assume {
    /// The assumption's name, if it has one.
    pub name: Option<String>,
    /// What is assumed.
    pub body: Expr,
    /// Where it is written.
    pub loc: Option<Loc>,
}

/// A module, with everything visible in it: what it declares and defines
/// and what it gets from the modules it extends.
#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    /// Its name.
    pub name: String,
    /// The modules it extends, by name.
    pub extends: Vec<String>,
    /// The constants visible in it, in order.
    pub constants: Vec<DeclId>,
    /// The variables visible in it, in order.
    pub variables: Vec<DeclId>,
    /// The definitions visible in it, in order.
    pub defs: Vec<DefId>,
    /// Its instances.
    pub instances: Vec<Instance>,
    /// Its assumptions.
    pub assumes: Vec<Assume>,
    /// Where it is written.
    pub loc: Option<Loc>,
}

/// A whole specification: the root module and every module it depends on.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    /// The root module.
    pub root: ModuleId,
    /// Every module, each after the modules it depends on.
    pub modules: Vec<Module>,
    /// Every definition, indexed by [`DefId`].
    pub defs: Vec<OpDef>,
    /// Every declaration, indexed by [`DeclId`].
    pub decls: Vec<Decl>,
    /// Every parameter and bound variable, indexed by [`ParamId`].
    pub params: Vec<Param>,
    /// The text of every distinct string literal, indexed by [`StrId`].
    pub strings: Vec<String>,
}

/// The standard modules whose operators the evaluator implements itself
/// rather than by their bodies (TLC overrides the same modules in Java).
pub const STANDARD_MODULES: &[&str] = &[
    "Naturals",
    "Integers",
    "Reals",
    "Sequences",
    "FiniteSets",
    "Bags",
    "TLC",
    "TLCExt",
    "Randomization",
    "RealTime",
    "Json",
    "Toolbox",
];

impl Spec {
    /// The root module.
    #[must_use]
    pub fn root_module(&self) -> &Module {
        self.module(self.root)
    }

    /// A module.
    #[must_use]
    pub fn module(&self, id: ModuleId) -> &Module {
        &self.modules[id.index()]
    }

    /// A definition.
    #[must_use]
    pub fn def(&self, id: DefId) -> &OpDef {
        &self.defs[id.index()]
    }

    /// A string literal's text.
    #[must_use]
    pub fn string(&self, id: StrId) -> &str {
        &self.strings[id.index()]
    }

    /// A declaration.
    #[must_use]
    pub fn decl(&self, id: DeclId) -> &Decl {
        &self.decls[id.index()]
    }

    /// A parameter.
    #[must_use]
    pub fn param(&self, id: ParamId) -> &Param {
        &self.params[id.index()]
    }

    /// The definition visible in `module` under `name`, if any.
    #[must_use]
    pub fn find_def(&self, module: ModuleId, name: &str) -> Option<DefId> {
        self.module(module)
            .defs
            .iter()
            .copied()
            .find(|&d| self.def(d).name == name)
    }

    /// The standard module a definition belongs to, if it belongs to one.
    #[must_use]
    pub fn standard_module(&self, def: DefId) -> Option<&'static str> {
        let standard = |name: &str| STANDARD_MODULES.iter().copied().find(|m| *m == name);
        let d = self.def(def);
        // A module that instantiates a standard one locally lists its own
        // copies of the definitions (`LOCAL INSTANCE Naturals`), located
        // where it instantiates them, their bodies in the standard module.
        standard(&self.module(d.module).name)
            .or_else(|| d.body.loc.as_ref().and_then(|l| standard(&l.module)))
    }
}
