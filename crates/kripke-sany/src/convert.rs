//! SANY's XML into a [`Spec`].
//!
//! The export is a context table of entries keyed by UID (definitions,
//! declarations, parameters, modules, built-ins), the modules in
//! dependency order, and expressions that refer to entries by UID. The
//! conversion assigns module ids in that order, notes for each definition
//! the first module that lists it (the jar this was written against does
//! not export `originallyDefinedInModule`), then converts each module and,
//! on demand, every definition, declaration and parameter it reaches.

use std::collections::HashMap;
use std::sync::Arc;

use kripke_ir::{
    Arg, Assume, Bound, BuiltIn, Decl, DeclId, DeclKind, DefId, Expr, ExprKind, Instance, Level,
    Loc, Module, ModuleId, OpDef, OpRef, Param, ParamId, Spec, StrId, Subst,
};
use roxmltree::{Document, Node};

use crate::error::SanyError;
use crate::xml::{child, elements, first, line, need, need_number, need_text, text, uid};

/// Converts the text of SANY's XML export into a [`Spec`].
///
/// # Errors
///
/// [`SanyError::Xml`] for text that is not XML, and the other
/// [`SanyError`] variants for XML that is not an export kripke can read:
/// missing or unexpected elements, references to UIDs the context table
/// does not have, unknown built-in operators, and unparsable numbers.
pub fn from_xml(xml: &str) -> Result<Spec, SanyError> {
    let doc = Document::parse(xml).map_err(SanyError::Xml)?;
    let root = doc.root_element();
    if !root.has_tag_name("modules") {
        return Err(SanyError::Unexpected {
            found: root.tag_name().name().to_owned(),
            context: "the document (expected <modules>)",
            line: line(root),
        });
    }
    let root_name = need_text(root, "RootModule")?.trim().to_owned();
    let mut converter = Converter::new(need(root, "context")?)?;

    let module_uids = elements(root)
        .filter(|n| n.has_tag_name("ModuleNodeRef"))
        .map(uid)
        .collect::<Result<Vec<_>, _>>()?;
    converter.assign_modules(&module_uids)?;
    for &module_uid in &module_uids {
        let module = converter.module(module_uid)?;
        converter.modules.push(module);
    }
    let root = converter
        .modules
        .iter()
        .position(|m| m.name == root_name)
        .map(ModuleId::new)
        .ok_or_else(|| SanyError::Missing {
            element: "ModuleNodeRef",
            parent: format!("modules (for root module {root_name})"),
            line: 1,
        })?;
    converter.finish(root)
}

/// Child elements that carry the node's location and level, skipped when
/// looking for its operands.
fn is_meta(node: Node<'_, '_>) -> bool {
    node.has_tag_name("location") || node.has_tag_name("level")
}

struct Converter<'a, 'input> {
    /// Each context entry's content, by UID.
    entries: HashMap<u64, Node<'a, 'input>>,
    /// Module names as they appear in locations, shared.
    files: HashMap<String, Arc<str>>,
    module_ids: HashMap<u64, ModuleId>,
    /// The first module, in dependency order, that lists each definition.
    def_modules: HashMap<u64, ModuleId>,
    /// The module of the definition being converted, for `LET`s.
    current_module: ModuleId,
    modules: Vec<Module>,
    defs: Vec<Option<OpDef>>,
    def_ids: HashMap<u64, DefId>,
    decls: Vec<Decl>,
    decl_ids: HashMap<u64, DeclId>,
    params: Vec<Param>,
    param_ids: HashMap<u64, ParamId>,
    builtins: HashMap<u64, BuiltIn>,
    strings: Vec<String>,
    string_ids: HashMap<String, StrId>,
    /// Named instances, by name, for the parameters of the theorems they
    /// copy (`P(s) == INSTANCE M` makes `P!L` of `M`'s `LEMMA L`).
    instances: HashMap<String, Node<'a, 'input>>,
}

impl<'a, 'input> Converter<'a, 'input> {
    fn new(context: Node<'a, 'input>) -> Result<Self, SanyError> {
        let mut entries = HashMap::new();
        for entry in elements(context) {
            let id = uid(entry)?;
            let content = elements(entry)
                .find(|c| !c.has_tag_name("UID"))
                .ok_or_else(|| SanyError::Missing {
                    element: "definition",
                    parent: "entry".to_owned(),
                    line: line(entry),
                })?;
            entries.insert(id, content);
        }
        let instances = context
            .document()
            .descendants()
            .filter(|n| n.has_tag_name("InstanceNode"))
            .filter_map(|n| Some((text(child(n, "uniquename")?).to_owned(), n)))
            .collect();
        Ok(Self {
            instances,
            entries,
            files: HashMap::new(),
            module_ids: HashMap::new(),
            def_modules: HashMap::new(),
            current_module: ModuleId::new(0),
            modules: Vec::new(),
            defs: Vec::new(),
            def_ids: HashMap::new(),
            decls: Vec::new(),
            decl_ids: HashMap::new(),
            params: Vec::new(),
            param_ids: HashMap::new(),
            builtins: HashMap::new(),
            strings: Vec::new(),
            string_ids: HashMap::new(),
        })
    }

    /// The context entry `uid`, which must be a `kind` element.
    fn entry(
        &self,
        uid: u64,
        kind: &'static str,
        at: Node<'_, '_>,
    ) -> Result<Node<'a, 'input>, SanyError> {
        self.entries
            .get(&uid)
            .copied()
            .filter(|n| n.has_tag_name(kind))
            .ok_or(SanyError::BadReference {
                uid,
                expected: kind,
                line: line(at),
            })
    }

    fn assign_modules(&mut self, module_uids: &[u64]) -> Result<(), SanyError> {
        for (index, &module_uid) in module_uids.iter().enumerate() {
            let id = ModuleId::new(index);
            self.module_ids.insert(module_uid, id);
            let node = self
                .entries
                .get(&module_uid)
                .copied()
                .ok_or(SanyError::BadReference {
                    uid: module_uid,
                    expected: "ModuleNode",
                    line: 1,
                })?;
            for member in elements(node).filter(|n| n.has_tag_name("UserDefinedOpKindRef")) {
                self.def_modules.entry(uid(member)?).or_insert(id);
            }
        }
        Ok(())
    }

    fn finish(self, root: ModuleId) -> Result<Spec, SanyError> {
        let defs = self
            .defs
            .into_iter()
            .enumerate()
            .map(|(i, d)| {
                d.ok_or_else(|| SanyError::Missing {
                    element: "body",
                    parent: format!("definition {i} (never completed)"),
                    line: 1,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Spec {
            root,
            modules: self.modules,
            defs,
            decls: self.decls,
            params: self.params,
            strings: self.strings,
        })
    }

    /// The id of a string literal's text, numbered as first met.
    fn string(&mut self, text: &str) -> StrId {
        if let Some(id) = self.string_ids.get(text) {
            return *id;
        }
        let id = StrId::new(self.strings.len());
        self.strings.push(text.to_owned());
        self.string_ids.insert(text.to_owned(), id);
        id
    }

    // Locations and levels.

    fn loc(&mut self, node: Node<'_, '_>) -> Result<Option<Loc>, SanyError> {
        let Some(location) = child(node, "location") else {
            return Ok(None);
        };
        let column = need(location, "column")?;
        let row = need(location, "line")?;
        let file = need_text(location, "filename")?;
        let module = self
            .files
            .entry(file.to_owned())
            .or_insert_with(|| Arc::from(file))
            .clone();
        Ok(Some(Loc {
            module,
            begin_line: need_number(row, "begin")?,
            begin_column: need_number(column, "begin")?,
            end_line: need_number(row, "end")?,
            end_column: need_number(column, "end")?,
        }))
    }

    fn level(node: Node<'_, '_>) -> Result<Option<Level>, SanyError> {
        let Some(level) = child(node, "level") else {
            return Ok(None);
        };
        let number: u32 = need_number(node, "level")?;
        Level::from_number(number)
            .map(Some)
            .ok_or_else(|| SanyError::Invalid {
                what: "level",
                text: number.to_string(),
                line: line(level),
            })
    }

    // Modules.

    fn module(&mut self, module_uid: u64) -> Result<Module, SanyError> {
        let missing = SanyError::BadReference {
            uid: module_uid,
            expected: "ModuleNode",
            line: 1,
        };
        let (Some(&node), Some(&id)) = (
            self.entries.get(&module_uid),
            self.module_ids.get(&module_uid),
        ) else {
            return Err(missing);
        };
        if !node.has_tag_name("ModuleNode") {
            return Err(missing);
        }
        self.current_module = id;
        let mut module = Module {
            name: need_text(node, "uniquename")?.to_owned(),
            extends: elements(need(node, "extends")?)
                .map(|n| text(n).to_owned())
                .collect(),
            constants: Vec::new(),
            variables: Vec::new(),
            defs: Vec::new(),
            instances: Vec::new(),
            assumes: Vec::new(),
            loc: self.loc(node)?,
        };
        for member in elements(node) {
            match member.tag_name().name() {
                "OpDeclNodeRef" => {
                    let id = self.decl(uid(member)?, member)?;
                    match self.decls[id.index()].kind {
                        DeclKind::Constant => module.constants.push(id),
                        DeclKind::Variable => module.variables.push(id),
                    }
                }
                "UserDefinedOpKindRef" => module.defs.push(self.def(uid(member)?, member)?),
                "AssumeNodeRef" => {
                    let assume = self.entry(uid(member)?, "AssumeNode", member)?;
                    module.assumes.push(self.assume(assume)?);
                }
                "InstanceNode" => module.instances.push(self.instance(member)?),
                // Not checked: proofs, theorems, inner modules, the
                // definitions of named instances (their I!Op definitions
                // are listed as such) and built-ins.
                "location"
                | "level"
                | "uniquename"
                | "extends"
                | "TheoremNodeRef"
                | "UseOrHideNode"
                | "ModuleNodeRef"
                | "ModuleInstanceKindRef"
                | "BuiltInKindRef" => {}
                other => {
                    return Err(SanyError::Unexpected {
                        found: other.to_owned(),
                        context: "a module",
                        line: line(member),
                    });
                }
            }
        }
        Ok(module)
    }

    fn assume(&mut self, node: Node<'_, '_>) -> Result<Assume, SanyError> {
        let body = first(need(node, "body")?, "expression")?;
        let (name, expr) = if body.has_tag_name("AssumeDef") {
            let expr = elements(body)
                .find(|c| !is_meta(*c) && !c.has_tag_name("uniquename"))
                .ok_or_else(|| SanyError::Missing {
                    element: "expression",
                    parent: "AssumeDef".to_owned(),
                    line: line(body),
                })?;
            (Some(need_text(body, "uniquename")?.to_owned()), expr)
        } else {
            (None, body)
        };
        Ok(Assume {
            name,
            body: self.expr(expr)?,
            loc: self.loc(node)?,
        })
    }

    fn instance(&mut self, node: Node<'_, '_>) -> Result<Instance, SanyError> {
        let substs = elements(need(node, "substs")?)
            .map(|s| self.subst(s))
            .collect::<Result<Vec<_>, _>>()?;
        let params = elements(need(node, "params")?)
            .map(|p| self.param(uid(p)?, p))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Instance {
            name: child(node, "uniquename").map(|n| text(n).to_owned()),
            module: need_text(node, "module")?.to_owned(),
            substs,
            params,
            local: child(node, "local").is_some(),
            loc: self.loc(node)?,
        })
    }

    fn subst(&mut self, node: Node<'_, '_>) -> Result<Subst, SanyError> {
        let target = need(node, "OpDeclNodeRef")?;
        let with = elements(node)
            .find(|c| !c.has_tag_name("OpDeclNodeRef"))
            .ok_or_else(|| SanyError::Missing {
                element: "expression",
                parent: "Subst".to_owned(),
                line: line(node),
            })?;
        Ok(Subst {
            target: self.decl(uid(target)?, target)?,
            with: self.arg(with)?,
        })
    }

    // Entries reached by reference.

    fn decl(&mut self, decl_uid: u64, at: Node<'_, '_>) -> Result<DeclId, SanyError> {
        if let Some(&id) = self.decl_ids.get(&decl_uid) {
            return Ok(id);
        }
        let node = self.entry(decl_uid, "OpDeclNode", at)?;
        let kind_text = need_text(node, "kind")?.trim();
        let kind = match kind_text {
            "2" => DeclKind::Constant,
            "3" => DeclKind::Variable,
            other => {
                return Err(SanyError::Invalid {
                    what: "declaration kind (2 for CONSTANT, 3 for VARIABLE)",
                    text: other.to_owned(),
                    line: line(node),
                });
            }
        };
        let decl = Decl {
            name: need_text(node, "uniquename")?.to_owned(),
            kind,
            arity: need_number(node, "arity")?,
            loc: self.loc(node)?,
        };
        let id = DeclId::new(self.decls.len());
        self.decls.push(decl);
        self.decl_ids.insert(decl_uid, id);
        Ok(id)
    }

    fn param(&mut self, param_uid: u64, at: Node<'_, '_>) -> Result<ParamId, SanyError> {
        if let Some(&id) = self.param_ids.get(&param_uid) {
            return Ok(id);
        }
        let node = self.entry(param_uid, "FormalParamNode", at)?;
        let param = Param {
            name: need_text(node, "uniquename")?.to_owned(),
            arity: need_number(node, "arity")?,
            loc: self.loc(node)?,
        };
        let id = ParamId::new(self.params.len());
        self.params.push(param);
        self.param_ids.insert(param_uid, id);
        Ok(id)
    }

    fn builtin(&mut self, builtin_uid: u64, at: Node<'_, '_>) -> Result<BuiltIn, SanyError> {
        if let Some(&b) = self.builtins.get(&builtin_uid) {
            return Ok(b);
        }
        let node = self.entry(builtin_uid, "BuiltInKind", at)?;
        let name = need_text(node, "uniquename")?;
        let builtin = BuiltIn::from_sany_name(name).ok_or_else(|| SanyError::UnknownBuiltIn {
            name: name.to_owned(),
            line: line(node),
        })?;
        self.builtins.insert(builtin_uid, builtin);
        Ok(builtin)
    }

    /// The definition `def_uid`, converting it the first time. Its id is
    /// reserved before its body is converted, so a recursive definition
    /// refers to itself by id.
    fn def(&mut self, def_uid: u64, at: Node<'_, '_>) -> Result<DefId, SanyError> {
        if let Some(&id) = self.def_ids.get(&def_uid) {
            return Ok(id);
        }
        let node = self.entry(def_uid, "UserDefinedOpKind", at)?;
        let id = DefId::new(self.defs.len());
        self.defs.push(None);
        self.def_ids.insert(def_uid, id);

        let module = self
            .def_modules
            .get(&def_uid)
            .copied()
            .unwrap_or(self.current_module);
        let outer = std::mem::replace(&mut self.current_module, module);
        let params = elements(need(node, "params")?)
            .map(|lp| {
                let reference = need(lp, "FormalParamNodeRef")?;
                self.param(uid(reference)?, reference)
            })
            .collect::<Result<Vec<_>, _>>();
        let body = params.and_then(|params| {
            Ok((
                params,
                self.expr(first(need(node, "body")?, "expression")?)?,
            ))
        });
        self.current_module = outer;
        let (params, body) = body?;

        self.defs[id.index()] = Some(OpDef {
            name: need_text(node, "uniquename")?.to_owned(),
            module,
            params,
            body,
            level: Self::level(node)?,
            recursive: child(node, "recursive").is_some(),
            local: child(node, "local").is_some(),
            loc: self.loc(node)?,
        });
        Ok(id)
    }

    /// A named theorem or assumption applied as an operator (`LEMMA L ==
    /// e`, `ASSUME A == e`, used as `L` or `P(s)!L`): a definition whose
    /// body is its statement, as TLC evaluates it, with the parameters of
    /// the instance that copied it, if any. `kind` is the entry's tag.
    fn named_def(
        &mut self,
        def_uid: u64,
        kind: &'static str,
        at: Node<'_, '_>,
    ) -> Result<DefId, SanyError> {
        if let Some(&id) = self.def_ids.get(&def_uid) {
            return Ok(id);
        }
        let node = self.entry(def_uid, kind, at)?;
        let id = DefId::new(self.defs.len());
        self.defs.push(None);
        self.def_ids.insert(def_uid, id);
        let module = self
            .def_modules
            .get(&def_uid)
            .copied()
            .unwrap_or(self.current_module);
        // A copy a parameterized instance made takes its parameters.
        let name = need_text(node, "uniquename")?.to_owned();
        let instance = name
            .split_once('!')
            .and_then(|(prefix, _)| self.instances.get(prefix).copied());
        let params = match instance.and_then(|i| child(i, "params")) {
            Some(list) => elements(list)
                .map(|p| self.param(uid(p)?, p))
                .collect::<Result<Vec<_>, _>>()?,
            None => Vec::new(),
        };
        let outer = std::mem::replace(&mut self.current_module, module);
        let statement = elements(node)
            .find(|c| !matches!(c.tag_name().name(), "location" | "level" | "uniquename"))
            .ok_or_else(|| SanyError::Missing {
                element: "statement",
                parent: kind.to_owned(),
                line: line(node),
            })
            .and_then(|e| self.expr(e));
        self.current_module = outer;
        self.defs[id.index()] = Some(OpDef {
            name,
            module,
            params,
            body: statement?,
            level: Self::level(node)?,
            recursive: false,
            local: false,
            loc: self.loc(node)?,
        });
        Ok(id)
    }

    // Expressions.

    fn op_ref(&mut self, node: Node<'_, '_>) -> Result<OpRef, SanyError> {
        match node.tag_name().name() {
            "BuiltInKindRef" => Ok(OpRef::BuiltIn(self.builtin(uid(node)?, node)?)),
            "UserDefinedOpKindRef" => Ok(OpRef::Def(self.def(uid(node)?, node)?)),
            "OpDeclNodeRef" => Ok(OpRef::Decl(self.decl(uid(node)?, node)?)),
            "FormalParamNodeRef" => Ok(OpRef::Param(self.param(uid(node)?, node)?)),
            "TheoremDefRef" => Ok(OpRef::Def(self.named_def(
                uid(node)?,
                "TheoremDefNode",
                node,
            )?)),
            "AssumeDefRef" => Ok(OpRef::Def(self.named_def(uid(node)?, "AssumeDef", node)?)),
            other => Err(SanyError::Unexpected {
                found: other.to_owned(),
                context: "an operator (modules and instances cannot be applied)",
                line: line(node),
            }),
        }
    }

    fn arg(&mut self, node: Node<'_, '_>) -> Result<Arg, SanyError> {
        if node.has_tag_name("OpArgNode") {
            let op = self.op_ref(first(need(node, "argument")?, "operator")?)?;
            return Ok(Arg::Op {
                op,
                loc: self.loc(node)?,
            });
        }
        Ok(Arg::Expr(self.expr(node)?))
    }

    fn bounds(&mut self, node: Node<'_, '_>) -> Result<Vec<Bound>, SanyError> {
        let mut bounds = Vec::new();
        for symbol in elements(node) {
            let mut params = Vec::new();
            let mut tuple = false;
            let mut domain = None;
            for part in elements(symbol) {
                match part.tag_name().name() {
                    "FormalParamNodeRef" => params.push(self.param(uid(part)?, part)?),
                    "tuple" => tuple = true,
                    _ if symbol.has_tag_name("bound") => domain = Some(self.expr(part)?),
                    other => {
                        return Err(SanyError::Unexpected {
                            found: other.to_owned(),
                            context: "an unbound symbol",
                            line: line(part),
                        });
                    }
                }
            }
            if symbol.has_tag_name("bound") && domain.is_none() {
                return Err(SanyError::Missing {
                    element: "expression",
                    parent: "bound".to_owned(),
                    line: line(symbol),
                });
            }
            bounds.push(Bound {
                params,
                tuple,
                domain,
            });
        }
        Ok(bounds)
    }

    fn expr(&mut self, node: Node<'_, '_>) -> Result<Expr, SanyError> {
        let kind = match node.tag_name().name() {
            "NumeralNode" => ExprKind::Num(need_number(node, "IntValue")?),
            "DecimalNode" => ExprKind::Decimal {
                mantissa: need_text(node, "mantissa")?.trim().to_owned(),
                exponent: need_text(node, "exponent")?.trim().to_owned(),
            },
            "StringNode" => ExprKind::Str(self.string(need_text(node, "StringValue")?)),
            "OpApplNode" => {
                let op = self.op_ref(first(need(node, "operator")?, "operator")?)?;
                let args = elements(need(node, "operands")?)
                    .map(|a| self.arg(a))
                    .collect::<Result<Vec<_>, _>>()?;
                let bounds = match child(node, "boundSymbols") {
                    Some(symbols) => self.bounds(symbols)?,
                    None => Vec::new(),
                };
                ExprKind::Apply { op, args, bounds }
            }
            "LetInNode" => {
                let mut defs = Vec::new();
                for d in elements(need(node, "opDefs")?) {
                    if !d.has_tag_name("UserDefinedOpKindRef") {
                        return Err(SanyError::Unexpected {
                            found: d.tag_name().name().to_owned(),
                            context: "a LET (only operator definitions are supported)",
                            line: line(d),
                        });
                    }
                    defs.push(self.def(uid(d)?, d)?);
                }
                let body = Box::new(self.expr(first(need(node, "body")?, "expression")?)?);
                ExprKind::Let { defs, body }
            }
            "LabelNode" => {
                let params = elements(need(node, "params")?)
                    .map(|p| self.param(uid(p)?, p))
                    .collect::<Result<Vec<_>, _>>()?;
                ExprKind::Label {
                    name: need_text(node, "uniquename")?.to_owned(),
                    params,
                    body: Box::new(self.expr(first(need(node, "body")?, "expression")?)?),
                }
            }
            "AtNode" => {
                let mut parts = elements(node).filter(|c| !is_meta(*c));
                let (Some(base), Some(path)) = (parts.next(), parts.next()) else {
                    return Err(SanyError::Missing {
                        element: "expression",
                        parent: "AtNode".to_owned(),
                        line: line(node),
                    });
                };
                ExprKind::At {
                    base: Box::new(self.expr(base)?),
                    path: Box::new(self.expr(path)?),
                }
            }
            // A theorem's statement under an instance's substitutions has
            // the same form.
            "SubstInNode" | "APSubstInNode" => {
                let substs = elements(need(node, "substs")?)
                    .map(|s| self.subst(s))
                    .collect::<Result<Vec<_>, _>>()?;
                ExprKind::SubstIn {
                    substs,
                    body: Box::new(self.expr(first(need(node, "body")?, "expression")?)?),
                }
            }
            other => {
                return Err(SanyError::Unexpected {
                    found: other.to_owned(),
                    context: "an expression",
                    line: line(node),
                });
            }
        };
        Ok(Expr {
            kind,
            level: Self::level(node)?,
            loc: self.loc(node)?,
        })
    }
}

#[cfg(test)]
#[path = "convert_tests.rs"]
mod convert_tests;
