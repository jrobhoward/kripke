//! What the command line adds to the specification (`-inv`,
//! `-postCondition`), as TLC adds it.

use std::time::SystemTime;

use kripke_cfg::Config;

use crate::cli::CheckArgs;
use crate::run::LIMITS;

/// The start of TLC's message for an `-inv` expression it cannot read, as
/// TLC prints it (twice, without a space).
pub(crate) const BREAKPOINT_FAILED: &str =
    "Parsing or semantic analysis failed.Parsing or semantic analysis failed.";

/// What the command line adds to the specification: the module
/// `-postCondition` names, which the root module then extends as in TLC,
/// and each `-inv` expression as a definition named as TLC names it.
pub(crate) struct Additions {
    /// `-postCondition`'s module and operator.
    pub(crate) postcondition: Option<(String, String)>,
    /// Each `-inv`: its definition's name and the expression.
    pub(crate) invariants: Vec<(String, String)>,
}

impl Additions {
    pub(crate) fn of(args: &CheckArgs) -> Self {
        // TLC's `__DebuggerExpr__` and the time in milliseconds; one apart
        // for each further `-inv`.
        let millis = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        Self {
            postcondition: args.postcondition.clone(),
            invariants: args
                .invariants
                .iter()
                .enumerate()
                .map(|(i, e)| (format!("__DebuggerExpr__{}", millis + i as u128), e.clone()))
                .collect(),
        }
    }

    /// Whether `-postCondition`'s module, in `ir`, lacks its operator.
    pub(crate) fn missing_postcondition(&self, ir: &kripke_ir::Spec) -> bool {
        let Some((module, op)) = &self.postcondition else {
            return false;
        };
        !ir.modules
            .iter()
            .filter(|m| m.name == *module)
            .any(|m| m.defs.iter().any(|&d| ir.def(d).name == *op))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.postcondition.is_none() && self.invariants.is_empty()
    }

    /// The configuration with the additions: `-inv`'s invariants after its
    /// own, `-postCondition`'s operator before its postconditions.
    pub(crate) fn configure(&self, config: &mut Config) {
        let name = |text: &str| kripke_cfg::Name {
            text: text.to_owned(),
            pos: kripke_cfg::Pos { line: 0, column: 0 },
        };
        config
            .invariants
            .extend(self.invariants.iter().map(|(n, _)| name(n)));
        if let Some((_, op)) = &self.postcondition {
            config.postconditions.insert(0, name(op));
        }
    }

    /// `root` with the additions.
    pub(crate) fn applied(
        &self,
        root: &kripke_syntax::Module,
    ) -> Result<kripke_syntax::Module, String> {
        let mut out = root.clone();
        if let Some((module, _)) = &self.postcondition
            && *module != root.name
            && !out.extends.contains(module)
        {
            out.extends.push(module.clone());
        }
        for (name, expr) in &self.invariants {
            let mut unit = Self::definition(name, expr)?;
            // After the module's own text, so that it sees every name
            // the module declares, as TLC's added definition does.
            if let kripke_syntax::Unit::Definition(d) = &mut unit {
                let after = u32::MAX / 2;
                d.line = after;
                d.span.line = after;
                d.span.end_line = after;
            }
            out.units.push(unit);
        }
        Ok(out)
    }

    /// `name == expr` as a unit of a module, or TLC's message.
    fn definition(name: &str, expr: &str) -> Result<kripke_syntax::Unit, String> {
        let text = format!("---- MODULE {name} ----\n{name} == {expr}\n====\n");
        let failed = || {
            format!(
                "{BREAKPOINT_FAILED}Syntax error while parsing breakpoint expression \"{expr}\""
            )
        };
        let module = kripke_syntax::parse_with(&text, LIMITS).map_err(|_| failed())?;
        match module.units.into_iter().next() {
            Some(unit @ kripke_syntax::Unit::Definition(_)) => Ok(unit),
            _ => Err(failed()),
        }
    }

    /// The first `-inv` expression that `root` does not lower with, when
    /// it lowers without them.
    pub(crate) fn blamed(
        &self,
        root: &kripke_syntax::Module,
        load: &mut dyn FnMut(&str) -> Option<kripke_syntax::Module>,
    ) -> Option<String> {
        let mut base = Self {
            postcondition: self.postcondition.clone(),
            invariants: Vec::new(),
        };
        kripke_syntax::lower(&base.applied(root).ok()?, load).ok()?;
        for added in &self.invariants {
            base.invariants = vec![added.clone()];
            if kripke_syntax::lower(&base.applied(root).ok()?, load).is_err() {
                return Some(added.1.clone());
            }
        }
        None
    }
}
