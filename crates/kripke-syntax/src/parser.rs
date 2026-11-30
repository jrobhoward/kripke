//! TLA+'s tokens into the syntax tree ([`crate::ast`]).
//!
//! Expressions are read by precedence. TLA+ gives each operator a range
//! (`\cdot` is 5 to 14); the parser binds by its low end on the left and
//! asks the right operand for more than its high end, which reads every
//! expression SANY accepts. Two operators at one level whose ranges
//! overlap are SANY's precedence conflict, refused, unless one associative
//! operator repeats (`a + b + c`); so is an infix operator after a prefix
//! one's operand whose range overlaps the prefix one's (`DOMAIN f + g`, with
//! SANY's 10 to 13 for `DOMAIN`, `SUBSET` and `UNION`). A `/\` or `\/` that opens
//! an expression starts a list laid out by column: a token at or left of
//! the bullet's column ends the item, as in SANY; inside brackets the
//! column does not count. Proofs, and `USE` and `HIDE`, are skipped: a
//! theorem's text runs to the next token in column 1 that does not belong
//! to a proof.

use crate::ast::{Bound, Definition, Expr, ExprKind, Instance, Module, PathStep, Span, Unit};
use crate::error::ParseError;
use crate::lexer::{Tok, Token, lex};

type R<T> = Result<T, ParseError>;

/// How deep and how high an expression the parser reads. Every pass after
/// it (the lowering, the levels, the evaluator) recurses as the tree
/// nests, on the caller's stack, so the caller says what its stack holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most expressions (and modules) one inside another: brackets,
    /// `IF` in an `ELSE`, a quantifier's body. The parser recurses once for
    /// each, about 11 KB of stack in a debug build.
    pub nest: usize,
    /// The highest tree: the nesting, and the operators applied one after
    /// another to a left operand (`1 + 1 + 1`), which the parser reads
    /// without recursing and the passes after it do not.
    pub height: usize,
}

impl Default for Limits {
    /// What a thread of 2 MB, Rust's default, reads without overflowing:
    /// [`parse`]'s limits.
    fn default() -> Self {
        Self {
            nest: 128,
            height: 10_000,
        }
    }
}

/// The first module in `src`, the modules inside it included, within the
/// default [`Limits`].
///
/// # Errors
///
/// [`ParseError`] for text that is not a TLA+ module.
pub fn parse(src: &str) -> R<Module> {
    parse_with(src, Limits::default())
}

/// As [`parse`], within `limits`.
///
/// # Errors
///
/// [`ParseError`] for text that is not a TLA+ module.
pub fn parse_with(src: &str, limits: Limits) -> R<Module> {
    Parser::new(lex(src)?, limits).module()
}

/// Every module in `src`: the first, then those after it in the same
/// file, which SANY reads as modules of their own; within the default
/// [`Limits`].
///
/// # Errors
///
/// [`ParseError`] for text that is not TLA+ modules.
pub fn parse_all(src: &str) -> R<Vec<Module>> {
    parse_all_with(src, Limits::default())
}

/// As [`parse_all`], within `limits`.
///
/// # Errors
///
/// [`ParseError`] for text that is not TLA+ modules.
pub fn parse_all_with(src: &str, limits: Limits) -> R<Vec<Module>> {
    let mut p = Parser::new(lex(src)?, limits);
    let mut out = Vec::new();
    while p.pos < p.tokens.len() {
        out.push(p.module()?);
    }
    Ok(out)
}

/// The name SANY gives an operator written another way
/// (`Operators.resolveSynonym`): `(+)` is `\oplus`, `<=` is `\leq`.
#[must_use]
pub fn canonical(name: &str) -> &str {
    match name {
        "(+)" => "\\oplus",
        "(-)" => "\\ominus",
        "(.)" => "\\odot",
        "(/)" => "\\oslash",
        "(\\X)" => "\\otimes",
        "<=" | "=<" => "\\leq",
        ">=" => "\\geq",
        "\\circ" => "\\o",
        _ => name,
    }
}

/// An infix operator's precedence range.
fn infix(op: &str) -> Option<(u8, u8)> {
    Some(match op {
        "=>" => (1, 1),
        "-+->" | "<=>" | "\\equiv" | "~>" => (2, 2),
        "/\\" | "\\land" | "\\/" | "\\lor" => (3, 3),
        "/=" | "#" | "-|" | "::=" | ":=" | "<" | "=" | "=|" | ">" | "\\approx" | "\\asymp"
        | "\\cong" | "\\doteq" | "\\geq" | ">=" | "\\gg" | "\\in" | "\\notin" | "\\leq" | "<="
        | "=<" | "\\ll" | "\\prec" | "\\preceq" | "\\propto" | "\\sim" | "\\simeq"
        | "\\sqsubset" | "\\sqsubseteq" | "\\sqsupset" | "\\sqsupseteq" | "\\subset"
        | "\\subseteq" | "\\succ" | "\\succeq" | "\\supset" | "\\supseteq" | "|-" | "|=" => (5, 5),
        "\\cdot" => (5, 14),
        "@@" => (6, 6),
        ":>" | "<:" => (7, 7),
        "\\" | "\\cap" | "\\intersect" | "\\cup" | "\\union" => (8, 8),
        "..." | ".." => (9, 9),
        "!!" | "##" | "$" | "$$" | "??" | "\\sqcap" | "\\sqcup" | "\\uplus" => (9, 13),
        "\\wr" => (9, 14),
        "(+)" | "\\oplus" | "+" | "++" => (10, 10),
        "%" | "%%" | "|" | "||" => (10, 11),
        "(-)" | "\\ominus" | "-" | "--" => (11, 11),
        "&" | "&&" | "(.)" | "\\odot" | "(/)" | "\\oslash" | "(\\X)" | "\\otimes" | "*" | "**"
        | "/" | "//" | "\\bigcirc" | "\\bullet" | "\\div" | "\\o" | "\\circ" | "\\star" => (13, 13),
        "^" | "^^" => (14, 14),
        _ => return None,
    })
}

/// Whether an infix operator may repeat without parentheses
/// (`a + b + c`), as SANY allows (probed on SANY 2026.02.28).
fn associative(op: &str) -> bool {
    matches!(
        op,
        "/\\"
            | "\\land"
            | "\\/"
            | "\\lor"
            | "\\cdot"
            | "@@"
            | "\\cap"
            | "\\intersect"
            | "\\cup"
            | "\\union"
            | "##"
            | "$"
            | "$$"
            | "??"
            | "\\sqcap"
            | "\\sqcup"
            | "\\uplus"
            | "(+)"
            | "\\oplus"
            | "+"
            | "++"
            | "%%"
            | "|"
            | "||"
            | "(-)"
            | "\\ominus"
            | "-"
            | "--"
            | "&"
            | "&&"
            | "(.)"
            | "\\odot"
            | "(\\X)"
            | "\\otimes"
            | "*"
            | "**"
            | "\\bigcirc"
            | "\\bullet"
            | "\\o"
            | "\\circ"
            | "\\star"
            | "\\X"
            | "\\times"
    )
}

/// An operator's name in SANY's messages: its synonyms as one.
fn sany_name(op: &str) -> &str {
    match op {
        "\\land" => "/\\",
        "\\lor" => "\\/",
        "\\intersect" => "\\cap",
        "\\union" => "\\cup",
        "\\X" => "\\times",
        "#" => "/=",
        _ => canonical(op),
    }
}

/// Whether `next` may follow `prev` at one level of an expression, `a prev
/// b next c`, as SANY decides: their ranges apart (`prev` binds tighter,
/// since a tighter `next` would be in `b`), or one associative operator.
fn conflict(prev: (&str, u8, u8), next: (&str, u8, u8)) -> bool {
    let (p, plo, phi) = prev;
    let (n, nlo, nhi) = next;
    let overlap = plo <= nhi && nlo <= phi;
    overlap && !(sany_name(p) == sany_name(n) && associative(p))
}

/// A prefix operator's range, SANY's (`tla2sany.parser.Operators`, not
/// the book's 8 and 9 for `SUBSET`, `UNION` and `DOMAIN`): its operand
/// takes the infix operators above the range, and one that overlaps it is
/// a precedence conflict.
fn prefix(tok: &Tok) -> Option<(&'static str, u8, u8)> {
    Some(match tok {
        Tok::Op(o @ ("~" | "\\lnot" | "\\neg")) => (o, 4, 4),
        Tok::Op(o @ ("[]" | "<>")) | Tok::Keyword(o @ ("ENABLED" | "UNCHANGED")) => (o, 4, 15),
        Tok::Keyword(o @ ("SUBSET" | "UNION" | "DOMAIN")) => (o, 10, 13),
        Tok::Op(o @ "-") => (o, 12, 12),
        _ => return None,
    })
}

fn is_postfix(op: &str) -> bool {
    matches!(op, "'" | "^+" | "^*" | "^#")
}

/// Words that belong to a proof, which end no theorem.
const PROOF_WORDS: &[&str] = &[
    "PROOF", "BY", "OBVIOUS", "OMITTED", "QED", "DEF", "DEFS", "ONLY",
];

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    /// The columns of the `/\` and `\/` lists open, innermost last; 0
    /// inside brackets.
    fences: Vec<u32>,
    /// Calls of [`Self::expr_above`] open: the parser's own recursion.
    nest: usize,
    /// The height of the tree being read: those calls, and operators
    /// applied to a left operand in each, which a drop of the tree
    /// recurses through.
    height: usize,
    /// The most of each.
    limits: Limits,
}

impl Parser {
    fn new(tokens: Vec<Token>, limits: Limits) -> Self {
        Self {
            tokens,
            pos: 0,
            fences: Vec::new(),
            nest: 0,
            height: 0,
            limits,
        }
    }

    /// The token `k` ahead, unless the innermost list's column hides it.
    fn tok(&self, k: usize) -> Option<&Tok> {
        let t = self.tokens.get(self.pos + k)?;
        let fence = self.fences.last().copied().unwrap_or(0);
        (t.col > fence).then_some(&t.kind)
    }

    fn op(&self, k: usize, s: &str) -> bool {
        matches!(self.tok(k), Some(Tok::Op(o)) if *o == s)
    }

    fn kw(&self, k: usize, s: &str) -> bool {
        matches!(self.tok(k), Some(Tok::Keyword(w)) if *w == s)
    }

    fn ident_at(&self, k: usize) -> bool {
        matches!(self.tok(k), Some(Tok::Ident(_)))
    }

    fn eat_op(&mut self, s: &str) -> bool {
        let found = self.op(0, s);
        if found {
            self.pos += 1;
        }
        found
    }

    fn eat_kw(&mut self, s: &str) -> bool {
        let found = self.kw(0, s);
        if found {
            self.pos += 1;
        }
        found
    }

    fn err<T>(&self, message: impl Into<String>) -> R<T> {
        let at = self
            .tokens
            .get(self.pos)
            .or_else(|| self.tokens.last())
            .map_or((0, 0), |t| (t.line, t.col));
        Err(ParseError::Syntax {
            message: message.into(),
            line: at.0,
            col: at.1,
        })
    }

    fn found(&self) -> String {
        match self.tok(0) {
            None => "the end of an item or of the module".to_owned(),
            // As written: `Next`, `"text"`, `\in`.
            Some(t) => match t {
                Tok::Ident(s) | Tok::Number(s) | Tok::Step(s) => s.clone(),
                Tok::Str(s) => format!("\"{s}\""),
                Tok::Keyword(s) | Tok::Op(s) => (*s).to_owned(),
                Tok::Dashes => "a line of dashes".to_owned(),
                Tok::End => "the end of the module".to_owned(),
            },
        }
    }

    fn expect_op(&mut self, s: &str) -> R<()> {
        if self.eat_op(s) {
            Ok(())
        } else {
            self.err(format!("expected {s}, found {}", self.found()))
        }
    }

    fn expect_kw(&mut self, s: &str) -> R<()> {
        if self.eat_kw(s) {
            Ok(())
        } else {
            self.err(format!("expected {s}, found {}", self.found()))
        }
    }

    /// Whether a label with parameters starts here: a name, then names in
    /// parentheses, then `::`.
    fn label_params_ahead(&self) -> bool {
        if !self.op(1, "(") {
            return false;
        }
        let mut i = 2;
        loop {
            if !self.ident_at(i) {
                return false;
            }
            i += 1;
            if self.op(i, ",") {
                i += 1;
                continue;
            }
            return self.op(i, ")") && self.op(i + 1, "::");
        }
    }

    /// A name and where it is.
    fn spanned_ident(&mut self) -> R<(String, Span)> {
        let start = self.pos;
        let name = self.ident()?;
        Ok((name, self.span_from(start)))
    }

    fn ident(&mut self) -> R<String> {
        match self.tok(0) {
            Some(Tok::Ident(s)) => {
                let s = s.clone();
                self.pos += 1;
                Ok(s)
            }
            _ => self.err(format!("expected a name, found {}", self.found())),
        }
    }

    /// Whether token `k` can name a record's field: a name, or a reserved
    /// word, which SANY takes after a `.` (`r.NEW`, `!.THEN`).
    fn field_at(&self, k: usize) -> bool {
        matches!(self.tok(k), Some(Tok::Ident(_) | Tok::Keyword(_)))
    }

    /// A record's field after a `.`: a name or a reserved word.
    fn field(&mut self) -> R<String> {
        if let Some(Tok::Keyword(word)) = self.tok(0) {
            let word = (*word).to_owned();
            self.pos += 1;
            return Ok(word);
        }
        self.ident()
    }

    /// An expression of `kind` from token `start` to the last token read.
    fn wrap(&self, start: usize, kind: ExprKind) -> Expr {
        Expr {
            kind,
            span: self.span_from(start),
        }
    }

    /// Where token `i` is.
    fn span_of(&self, i: usize) -> Span {
        self.tokens.get(i).map_or_else(Span::default, |t| Span {
            line: t.line,
            col: t.col,
            end_line: t.end_line,
            end_col: t.end_col,
        })
    }

    /// From token `start` to the last token read.
    fn span_from(&self, start: usize) -> Span {
        let first = self.tokens.get(start).or_else(|| self.tokens.last());
        let last = self
            .tokens
            .get(self.pos.saturating_sub(1).max(start))
            .or(first);
        match (first, last) {
            (Some(f), Some(l)) => Span {
                line: f.line,
                col: f.col,
                end_line: l.end_line,
                end_col: l.end_col,
            },
            _ => Span::default(),
        }
    }

    /// `f` with the lists' columns set aside, as inside brackets.
    fn fenced<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        self.fences.push(0);
        let r = f(self);
        self.fences.pop();
        r
    }

    // ---- Modules and units ----

    fn module(&mut self) -> R<Module> {
        if self.tok(0) != Some(&Tok::Dashes) {
            return self.err("expected ---- MODULE");
        }
        self.pos += 1;
        self.expect_kw("MODULE")?;
        let name = self.ident()?;
        if self.tok(0) != Some(&Tok::Dashes) {
            return self.err("expected a line of dashes after the module's name");
        }
        self.pos += 1;
        let mut extends = Vec::new();
        if self.eat_kw("EXTENDS") {
            loop {
                extends.push(self.ident()?);
                if !self.eat_op(",") {
                    break;
                }
            }
        }
        let mut units = Vec::new();
        let mut recursive = Vec::new();
        loop {
            match self.tok(0) {
                Some(Tok::End) => {
                    self.pos += 1;
                    return Ok(Module {
                        name,
                        extends,
                        units,
                    });
                }
                None => return self.err("the module is not closed by ===="),
                Some(_) => {
                    let mut unit = self.unit()?;
                    mark_recursive(&mut unit, &mut recursive);
                    units.push(unit);
                }
            }
        }
    }

    fn unit(&mut self) -> R<Unit> {
        let Some(t) = self.tok(0).cloned() else {
            return self.err("expected a definition or declaration");
        };
        match t {
            Tok::Dashes if self.kw(1, "MODULE") => {
                // A module inside: the parser recurses, as for an
                // expression.
                self.nest += 1;
                if self.nest > self.limits.nest {
                    return self.err(format!(
                        "modules nested more than {} deep",
                        self.limits.nest
                    ));
                }
                let inner = self.module();
                self.nest -= 1;
                Ok(Unit::Module(inner?))
            }
            Tok::Dashes => {
                self.pos += 1;
                Ok(Unit::Separator)
            }
            Tok::Keyword("CONSTANT" | "CONSTANTS") => {
                self.pos += 1;
                Ok(Unit::Constants(self.declarations()?))
            }
            Tok::Keyword("RECURSIVE") => {
                self.pos += 1;
                Ok(Unit::Recursive(self.declarations()?))
            }
            Tok::Keyword("VARIABLE" | "VARIABLES") => {
                self.pos += 1;
                let mut names = vec![self.spanned_ident()?];
                while self.eat_op(",") {
                    names.push(self.spanned_ident()?);
                }
                Ok(Unit::Variables(names))
            }
            Tok::Keyword("ASSUME" | "ASSUMPTION" | "AXIOM") => {
                let start = self.pos;
                self.pos += 1;
                let name = self.statement_name()?;
                let e = self.expr()?;
                Ok(Unit::Assume(name, e, self.span_from(start)))
            }
            Tok::Keyword("THEOREM" | "LEMMA" | "PROPOSITION" | "COROLLARY") => {
                self.pos += 1;
                let name = self.statement_name()?;
                // The statement, unless `ASSUME ... PROVE`, which is
                // skipped with the proof.
                let start = self.pos;
                let statement = if self.kw(0, "ASSUME") {
                    None
                } else {
                    self.expr().ok()
                };
                if statement.is_none() {
                    self.pos = start;
                }
                self.skip_proof();
                Ok(Unit::Theorem(name, statement))
            }
            Tok::Keyword("USE" | "HIDE") => {
                self.pos += 1;
                self.skip_proof();
                Ok(Unit::Proof)
            }
            Tok::Keyword("LOCAL") => {
                // SANY's location of a local instance starts at `LOCAL`.
                let start = self.pos;
                self.pos += 1;
                if self.kw(0, "INSTANCE") {
                    Ok(Unit::Instance(self.instance(None, true, start)?))
                } else {
                    self.definition_unit(true, start)
                }
            }
            Tok::Keyword("INSTANCE") => Ok(Unit::Instance(self.instance(None, false, self.pos)?)),
            Tok::Step(_) => {
                // A proof's step outside a theorem: skipped with it.
                self.skip_proof();
                Ok(Unit::Proof)
            }
            _ => self.definition_unit(false, self.pos),
        }
    }

    /// `Name ==` before an assumption's or a theorem's statement.
    fn statement_name(&mut self) -> R<Option<String>> {
        if self.ident_at(0) && self.op(1, "==") {
            let name = self.ident()?;
            self.pos += 1;
            return Ok(Some(name));
        }
        Ok(None)
    }

    /// Past a theorem's statement and proof, or a `USE`: to the next token
    /// in column 1 that does not belong to a proof.
    fn skip_proof(&mut self) {
        while let Some(t) = self.tokens.get(self.pos) {
            let proof = match &t.kind {
                Tok::Step(_) => true,
                Tok::Keyword(w) => PROOF_WORDS.contains(w),
                Tok::Dashes | Tok::End => return,
                _ => false,
            };
            if t.col == 1 && !proof {
                return;
            }
            self.pos += 1;
        }
    }

    /// Names with their arities: `N`, `F(_, _)`, `_ ** _`, `-. _`.
    fn declarations(&mut self) -> R<Vec<(String, usize, Span)>> {
        let mut out = Vec::new();
        loop {
            out.push(self.declaration()?);
            if !self.eat_op(",") {
                return Ok(out);
            }
        }
    }

    /// A declaration, `F(_, _)` or `_ + _` or `x`, and where it is.
    fn declaration(&mut self) -> R<(String, usize, Span)> {
        let start = self.pos;
        let (name, arity) = self.declared()?;
        Ok((name, arity, self.span_from(start)))
    }

    fn declared(&mut self) -> R<(String, usize)> {
        if self.eat_op("_") {
            // `_ op _` or `_ op`.
            let Some(Tok::Op(o)) = self.tok(0).cloned() else {
                return self.err("expected an operator after _");
            };
            self.pos += 1;
            if self.eat_op("_") {
                return Ok((o.to_owned(), 2));
            }
            return Ok((o.to_owned(), 1));
        }
        if let Some(Tok::Op(o)) = self.tok(0).cloned() {
            // `op _`, `-. _`.
            self.pos += 1;
            self.expect_op("_")?;
            return Ok((o.to_owned(), 1));
        }
        let name = self.ident()?;
        let mut arity = 0;
        if self.eat_op("(") {
            loop {
                self.expect_op("_")?;
                arity += 1;
                if !self.eat_op(",") {
                    break;
                }
            }
            self.expect_op(")")?;
        }
        Ok((name, arity))
    }

    /// A definition, or a named instance (`I == INSTANCE M`).
    fn definition_unit(&mut self, local: bool, from: usize) -> R<Unit> {
        let start = self.pos;
        let (name, params, param_spans, function, line) = self.head()?;
        if self.kw(0, "INSTANCE") {
            if function.is_some() {
                self.pos = start;
                return self.err("a function cannot be an instance");
            }
            return Ok(Unit::Instance(self.instance(
                Some((name, params)),
                local,
                from,
            )?));
        }
        let body = self.expr()?;
        Ok(Unit::Definition(Definition {
            name,
            params,
            param_spans,
            function,
            body,
            local,
            // The module's or the `LET`'s units say (`mark_recursive`).
            recursive: false,
            line,
            // From `LOCAL` for a local one, as SANY's location.
            span: self.span_from(from),
        }))
    }

    /// A definition's head, through `==`: its name, parameters and where
    /// each is, a function's bounds, and its line.
    #[allow(clippy::type_complexity)]
    fn head(
        &mut self,
    ) -> R<(
        String,
        Vec<(String, usize)>,
        Vec<Span>,
        Option<Vec<Bound>>,
        u32,
    )> {
        let line = self.tokens.get(self.pos).map_or(0, |t| t.line);
        let at = self.pos;
        let one = |p: &Self, i: usize| p.span_of(at + i);
        let found = match (
            self.tok(0).cloned(),
            self.tok(1).cloned(),
            self.tok(2).cloned(),
        ) {
            (Some(Tok::Ident(n)), Some(Tok::Op("==")), _) => {
                self.pos += 2;
                return Ok((n, Vec::new(), Vec::new(), None, line));
            }
            (Some(Tok::Ident(n)), Some(Tok::Op("(")), _) => {
                self.pos += 2;
                let mut params = Vec::new();
                let mut spans = Vec::new();
                loop {
                    let (p, arity, span) = self.declaration()?;
                    params.push((p, arity));
                    spans.push(span);
                    if !self.eat_op(",") {
                        break;
                    }
                }
                self.expect_op(")")?;
                (n, params, spans, None)
            }
            (Some(Tok::Ident(n)), Some(Tok::Op("[")), _) => {
                self.pos += 2;
                let bounds = self.fenced(Self::bounds)?;
                self.expect_op("]")?;
                (n, Vec::new(), Vec::new(), Some(bounds))
            }
            (Some(Tok::Op(o)), Some(Tok::Ident(a)), _) => {
                self.pos += 2;
                (o.to_owned(), vec![(a, 0)], vec![one(self, 1)], None)
            }
            (Some(Tok::Ident(a)), Some(Tok::Op(o)), Some(Tok::Ident(b))) => {
                self.pos += 3;
                let spans = vec![one(self, 0), one(self, 2)];
                (o.to_owned(), vec![(a, 0), (b, 0)], spans, None)
            }
            (Some(Tok::Ident(a)), Some(Tok::Op(o)), Some(Tok::Op("=="))) if is_postfix(o) => {
                self.pos += 2;
                (o.to_owned(), vec![(a, 0)], vec![one(self, 0)], None)
            }
            _ => return self.err(format!("expected a definition, found {}", self.found())),
        };
        self.expect_op("==")?;
        Ok((
            canonical(&found.0).to_owned(),
            found.1,
            found.2,
            found.3,
            line,
        ))
    }

    /// `INSTANCE M WITH a <- e, ...`, the `INSTANCE` not yet read.
    fn instance(
        &mut self,
        name: Option<(String, Vec<(String, usize)>)>,
        local: bool,
        start: usize,
    ) -> R<Instance> {
        self.expect_kw("INSTANCE")?;
        let module = self.ident()?;
        let mut substs = Vec::new();
        let mut target_spans = Vec::new();
        if self.eat_kw("WITH") {
            loop {
                target_spans.push(self.span_of(self.pos));
                let what = match self.tok(0).cloned() {
                    Some(Tok::Ident(s)) => s,
                    Some(Tok::Op(o)) => o.to_owned(),
                    _ => return self.err("expected what WITH substitutes"),
                };
                self.pos += 1;
                self.expect_op("<-")?;
                let by = self.argument()?;
                substs.push((what, by));
                if !self.eat_op(",") {
                    break;
                }
            }
        }
        Ok(Instance {
            name,
            module,
            substs,
            target_spans,
            local,
            span: self.span_from(start),
        })
    }

    // ---- Expressions ----

    fn expr(&mut self) -> R<Expr> {
        self.expr_above(0)
    }

    /// An expression whose operators bind at `min` or tighter.
    fn expr_above(&mut self, min: u8) -> R<Expr> {
        let outer = (self.nest, self.height);
        let r = self.expr_nested(min);
        (self.nest, self.height) = outer;
        r
    }

    fn expr_nested(&mut self, min: u8) -> R<Expr> {
        self.nest += 1;
        if self.nest > self.limits.nest {
            return self.err(format!(
                "expressions nested more than {} deep",
                self.limits.nest
            ));
        }
        self.higher()?;
        let start = self.pos;
        let mut left = self.operand()?;
        // The last infix operator at this level, with its range and
        // place, for SANY's precedence conflicts.
        let mut prev: Option<(&'static str, u8, u8, usize)> = None;
        while let Some(Tok::Op(op)) = self.tok(0).cloned() {
            self.higher()?;
            if is_postfix(op) {
                let at = self.span_from(self.pos);
                self.pos += 1;
                left = self.wrap(start, ExprKind::Postfix(op, at, Box::new(left)));
                continue;
            }
            if op == "[" && min <= 16 {
                self.pos += 1;
                let args = self.list("]")?;
                left = self.wrap(start, ExprKind::Apply(Box::new(left), args));
                continue;
            }
            if op == "." && self.field_at(1) {
                self.pos += 1;
                let field = self.field()?;
                left = self.wrap(start, ExprKind::Field(Box::new(left), field));
                continue;
            }
            if matches!(op, "\\X" | "\\times") {
                if min > 10 {
                    break;
                }
                self.precedence(prev, (op, 10, 13))?;
                prev = Some((op, 10, 13, self.pos));
                let mut sets = vec![left];
                while self.eat_op("\\X") || self.eat_op("\\times") {
                    self.prefix_minus(op, 13)?;
                    sets.push(self.expr_above(14)?);
                }
                left = self.wrap(start, ExprKind::Times(sets));
                continue;
            }
            let Some((lo, hi)) = infix(op) else {
                break;
            };
            if lo < min {
                break;
            }
            self.precedence(prev, (op, lo, hi))?;
            prev = Some((op, lo, hi, self.pos));
            let at = self.span_from(self.pos);
            self.pos += 1;
            self.prefix_minus(op, hi)?;
            let right = self.expr_above(hi + 1)?;
            left = self.wrap(
                start,
                ExprKind::Infix(op, at, Box::new(left), Box::new(right)),
            );
        }
        Ok(left)
    }

    /// One level higher, unless that is too high.
    fn higher(&mut self) -> R<()> {
        self.height += 1;
        if self.height > self.limits.height {
            return self.err(format!(
                "an expression more than {} operators high",
                self.limits.height
            ));
        }
        Ok(())
    }

    /// SANY's precedence conflict between `prev`, the last infix operator
    /// at this level (with its token's index), and `next`.
    fn precedence(
        &self,
        prev: Option<(&'static str, u8, u8, usize)>,
        next: (&str, u8, u8),
    ) -> R<()> {
        match prev {
            Some((p, lo, hi, at)) if conflict((p, lo, hi), next) => {
                self.conflict_at(at, p, sany_name(next.0))
            }
            _ => Ok(()),
        }
    }

    /// SANY's precedence conflict between infix `op`, binding up to `hi`,
    /// and a prefix `-` opening its right operand (`a * -b`), whose 12 is
    /// below what that operand needs; SANY names it `-.`.
    fn prefix_minus(&self, op: &str, hi: u8) -> R<()> {
        if hi >= 12 && matches!(self.tok(0), Some(Tok::Op("-"))) {
            return self.conflict_at(self.pos - 1, op, "-.");
        }
        Ok(())
    }

    /// SANY's words for a precedence conflict, at operator `op`'s token.
    fn conflict_at<T>(&self, at: usize, op: &str, next: &str) -> R<T> {
        let (line, col) = self.tokens.get(at).map_or((0, 0), |t| (t.line, t.col));
        Err(ParseError::Syntax {
            message: format!(
                "Precedence conflict between ops {} and {next}.",
                sany_name(op)
            ),
            line,
            col,
        })
    }

    /// A prefix operator's application, a list of `/\` or `\/`, or a
    /// primary expression.
    fn operand(&mut self) -> R<Expr> {
        let Some(t) = self.tok(0).cloned() else {
            return self.err("expected an expression, found the end of an item");
        };
        let start = self.pos;
        if let Tok::Op(b @ ("/\\" | "\\/")) = t {
            let list = self.junction(b)?;
            return Ok(self.wrap(start, list));
        }
        if let Some((op, lo, hi)) = prefix(&t) {
            let at = self.span_from(self.pos);
            self.pos += 1;
            let operand = self.expr_above(hi + 1)?;
            // SANY's precedence conflict: an infix operator after the
            // operand whose range is not wholly below the prefix one's.
            if let Some(Tok::Op(next)) = self.tok(0).cloned() {
                let range = match next {
                    "\\X" | "\\times" => Some((10, 13)),
                    other if is_postfix(other) => None,
                    other => infix(other),
                };
                if let Some((nlo, nhi)) = range
                    && nlo <= hi
                    && nhi >= lo
                {
                    let name = if op == "-" { "-." } else { op };
                    return self.conflict_at(start, name, sany_name(next));
                }
            }
            return Ok(self.wrap(start, ExprKind::Prefix(op, at, Box::new(operand))));
        }
        // An infix or postfix operator applied as a prefix one, `+(4, 6)`,
        // `^+(4)`, `-.(4)`, as SANY reads it: the application of `4 + 6`,
        // `4^+`, `-4`. Not `-`, the prefix minus above, and not a
        // junction's bullet.
        if let Tok::Op(op) = t
            && (infix(op).is_some() || is_postfix(op) || op == "-.")
            && self.op(1, "(")
        {
            let at = self.span_from(self.pos);
            self.pos += 2;
            let mut args = self.fenced(|p| p.items(")"))?;
            let want = if infix(op).is_some() { 2 } else { 1 };
            if args.len() != want {
                return self.err(format!(
                    "the operator {op} applied to {} arguments",
                    args.len()
                ));
            }
            let last = args.pop();
            let kind = match (args.pop(), last) {
                (Some(left), Some(right)) => {
                    ExprKind::Infix(op, at, Box::new(left), Box::new(right))
                }
                (None, Some(arg)) if op == "-." => ExprKind::Prefix("-", at, Box::new(arg)),
                (None, Some(arg)) => ExprKind::Postfix(op, at, Box::new(arg)),
                _ => return self.err(format!("the operator {op} applied to no arguments")),
            };
            return Ok(self.wrap(start, kind));
        }
        self.primary()
    }

    fn junction(&mut self, bullet: &'static str) -> R<ExprKind> {
        let col = self.tokens.get(self.pos).map_or(0, |t| t.col);
        let mut items = Vec::new();
        while self
            .tokens
            .get(self.pos)
            .is_some_and(|t| t.col == col && t.kind == Tok::Op(bullet))
        {
            self.pos += 1;
            self.fences.push(col);
            let item = self.expr();
            self.fences.pop();
            items.push(item?);
        }
        Ok(ExprKind::Junction(bullet == "/\\", items))
    }

    /// A primary expression: a parenthesized one keeps its inner span.
    fn primary(&mut self) -> R<Expr> {
        let start = self.pos;
        if self.eat_op("(") {
            return self.fenced(|p| {
                let e = p.expr()?;
                p.expect_op(")")?;
                Ok(e)
            });
        }
        let kind = self.primary_kind()?;
        Ok(self.wrap(start, kind))
    }

    #[allow(clippy::too_many_lines)]
    fn primary_kind(&mut self) -> R<ExprKind> {
        let Some(t) = self.tok(0).cloned() else {
            return self.err("expected an expression");
        };
        match t {
            Tok::Number(n) => {
                self.pos += 1;
                Ok(ExprKind::Num(n))
            }
            Tok::Str(s) => {
                self.pos += 1;
                Ok(ExprKind::Str(s))
            }
            Tok::Op("@") => {
                self.pos += 1;
                Ok(ExprKind::At)
            }
            Tok::Op("{") => {
                self.pos += 1;
                self.fenced(Self::set)
            }
            Tok::Op("[") => {
                self.pos += 1;
                self.fenced(Self::bracket)
            }
            Tok::Op("<<") => {
                self.pos += 1;
                self.fenced(Self::tuple)
            }
            Tok::Keyword("IF") => {
                self.pos += 1;
                let c = self.expr()?;
                self.expect_kw("THEN")?;
                let a = self.expr()?;
                self.expect_kw("ELSE")?;
                let b = self.expr()?;
                Ok(ExprKind::If(Box::new(c), Box::new(a), Box::new(b)))
            }
            Tok::Keyword("CASE") => {
                self.pos += 1;
                self.case()
            }
            Tok::Keyword("LET") => {
                self.pos += 1;
                self.let_in()
            }
            Tok::Keyword("CHOOSE") => {
                self.pos += 1;
                let mut bounds = self.bounds()?;
                if bounds.len() != 1 {
                    return self.err("CHOOSE binds one name or tuple");
                }
                let bound = bounds.remove(0);
                self.expect_op(":")?;
                let body = self.expr()?;
                Ok(ExprKind::Choose(Box::new(bound), Box::new(body)))
            }
            Tok::Op(q @ ("\\A" | "\\E" | "\\AA" | "\\EE")) => {
                self.pos += 1;
                let bounds = self.bounds()?;
                self.expect_op(":")?;
                let body = self.expr()?;
                Ok(ExprKind::Quant(q, bounds, Box::new(body)))
            }
            Tok::Keyword("LAMBDA") => {
                self.pos += 1;
                let mut names = vec![self.ident()?];
                while self.eat_op(",") {
                    names.push(self.ident()?);
                }
                self.expect_op(":")?;
                let body = self.expr()?;
                Ok(ExprKind::Lambda(names, Box::new(body)))
            }
            Tok::Keyword(f @ ("WF_" | "SF_")) => {
                self.pos += 1;
                let sub = self.subscript()?;
                self.expect_op("(")?;
                let action = self.fenced(|p| {
                    let e = p.expr()?;
                    p.expect_op(")")?;
                    Ok(e)
                })?;
                Ok(ExprKind::Fairness(
                    f == "SF_",
                    Box::new(sub),
                    Box::new(action),
                ))
            }
            Tok::Ident(_) if self.op(1, "::") => {
                let label = self.ident()?;
                self.pos += 1;
                let body = self.expr()?;
                Ok(ExprKind::Label(label, Vec::new(), Box::new(body)))
            }
            // `lab(p, q) :: e`.
            Tok::Ident(_) if self.label_params_ahead() => {
                let label = self.ident()?;
                self.expect_op("(")?;
                let mut params = vec![self.spanned_ident()?];
                while self.eat_op(",") {
                    params.push(self.spanned_ident()?);
                }
                self.expect_op(")")?;
                self.expect_op("::")?;
                let body = self.expr()?;
                Ok(ExprKind::Label(label, params, Box::new(body)))
            }
            Tok::Ident(_) => self.name(),
            _ => self.err(format!("expected an expression, found {}", self.found())),
        }
    }

    /// A name, applied and qualified through instances: `I(x)!Op(y)`.
    fn name(&mut self) -> R<ExprKind> {
        let mut segments = Vec::new();
        loop {
            let name = match self.tok(0).cloned() {
                Some(Tok::Ident(s)) => s,
                // `Inv!2`: a subexpression by its place.
                Some(Tok::Number(s)) if !segments.is_empty() => s,
                // `F!<=(4, 6)`: an operator by its canonical name.
                Some(Tok::Op(o)) if !segments.is_empty() => canonical(o).to_owned(),
                _ => return self.err(format!("expected a name, found {}", self.found())),
            };
            self.pos += 1;
            let args = if self.eat_op("(") {
                self.fenced(|p| p.items(")"))?
            } else {
                Vec::new()
            };
            segments.push((name, args));
            if !self.eat_op("!") {
                return Ok(ExprKind::Name(segments));
            }
        }
    }

    /// An operator's argument: an operator itself (`\cup`, `+`) or an
    /// expression.
    fn argument(&mut self) -> R<Expr> {
        if let Some(Tok::Op(o)) = self.tok(0).cloned()
            && (infix(o).is_some()
                // `-.` names the prefix minus; the postfix operators.
                || matches!(o, "\\X" | "\\times" | "-." | "^+" | "^*" | "^#" | "'")
                || prefix(&Tok::Op(o)).is_some())
            && (self.op(1, ",") || self.op(1, ")"))
        {
            let start = self.pos;
            self.pos += 1;
            return Ok(self.wrap(start, ExprKind::OpArg(o)));
        }
        // A prefix operator that is a word: `F(SUBSET)`, `F(DOMAIN)`.
        if let Some(word @ Tok::Keyword(_)) = self.tok(0).cloned()
            && let Some((o, _, _)) = prefix(&word)
            && (self.op(1, ",") || self.op(1, ")"))
        {
            let start = self.pos;
            self.pos += 1;
            return Ok(self.wrap(start, ExprKind::OpArg(o)));
        }
        self.expr()
    }

    /// Arguments up to `close`, which is read.
    fn items(&mut self, close: &str) -> R<Vec<Expr>> {
        let mut out = Vec::new();
        if self.eat_op(close) {
            return Ok(out);
        }
        loop {
            out.push(self.argument()?);
            if !self.eat_op(",") {
                break;
            }
        }
        self.expect_op(close)?;
        Ok(out)
    }

    /// Expressions up to `close`, inside brackets.
    fn list(&mut self, close: &str) -> R<Vec<Expr>> {
        self.fenced(|p| p.items(close))
    }

    /// Bound names, each list with its set or none: `x, y \in S, z \in T`
    /// or `<<a, b>> \in S` or `x, y`.
    fn bounds(&mut self) -> R<Vec<Bound>> {
        let mut out = Vec::new();
        loop {
            let (named, tuple): (Vec<(String, Span)>, bool) = if self.eat_op("<<") {
                let mut names = vec![self.spanned_ident()?];
                while self.eat_op(",") {
                    names.push(self.spanned_ident()?);
                }
                self.expect_op(">>")?;
                (names, true)
            } else {
                let mut names = vec![self.spanned_ident()?];
                while self.op(0, ",") && self.ident_at(1) {
                    self.pos += 1;
                    names.push(self.spanned_ident()?);
                }
                (names, false)
            };
            let (names, spans) = named.into_iter().unzip();
            let set = if self.eat_op("\\in") {
                Some(self.expr()?)
            } else {
                None
            };
            let more = set.is_some() && self.op(0, ",");
            out.push(Bound {
                names,
                spans,
                tuple,
                set,
            });
            if !more {
                return Ok(out);
            }
            self.pos += 1;
        }
    }

    /// Whether `x \in` or `<<x, y>> \in` is next.
    fn bound_ahead(&self) -> bool {
        if self.ident_at(0) {
            return self.op(1, "\\in");
        }
        if !self.op(0, "<<") {
            return false;
        }
        let mut k = 1;
        loop {
            if !self.ident_at(k) {
                return false;
            }
            k += 1;
            if self.op(k, ">>") {
                return self.op(k + 1, "\\in");
            }
            if !self.op(k, ",") {
                return false;
            }
            k += 1;
        }
    }

    /// Whether a `|->` comes before the bracket open here closes.
    fn maps_to_ahead(&self) -> bool {
        let mut depth = 0usize;
        let mut k = self.pos;
        while let Some(t) = self.tokens.get(k) {
            match &t.kind {
                Tok::Op("(" | "[" | "{" | "<<") => depth += 1,
                Tok::Op(")" | "]" | "}" | ">>" | "]_" | ">>_") => {
                    if depth == 0 {
                        return false;
                    }
                    depth -= 1;
                }
                Tok::Op("|->") if depth == 0 => return true,
                Tok::End => return false,
                _ => {}
            }
            k += 1;
        }
        false
    }

    /// After `{`.
    fn set(&mut self) -> R<ExprKind> {
        if self.eat_op("}") {
            return Ok(ExprKind::SetEnum(Vec::new()));
        }
        let first = if self.bound_ahead() {
            let bstart = self.pos;
            let mut bounds = self.bounds()?;
            if bounds.len() == 1 && self.eat_op(":") {
                let bound = bounds.remove(0);
                let test = self.expr()?;
                self.expect_op("}")?;
                return Ok(ExprKind::SetFilter(Box::new(bound), Box::new(test)));
            }
            // `{x \in S}`: a set of one truth value; bounds read back.
            let mut elems = Vec::new();
            for b in bounds {
                let names: Vec<Expr> = b
                    .names
                    .into_iter()
                    .map(|n| self.wrap(bstart, ExprKind::Name(vec![(n, Vec::new())])))
                    .collect();
                let lhs = if b.tuple {
                    self.wrap(bstart, ExprKind::Tuple(names))
                } else {
                    names
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| self.wrap(bstart, ExprKind::SetEnum(Vec::new())))
                };
                match b.set {
                    Some(s) => {
                        let at = lhs.span;
                        let member = ExprKind::Infix("\\in", at, Box::new(lhs), Box::new(s));
                        elems.push(self.wrap(bstart, member));
                    }
                    None => elems.push(lhs),
                }
            }
            if self.eat_op(",") {
                elems.extend(self.items("}")?);
            } else {
                self.expect_op("}")?;
            }
            return Ok(ExprKind::SetEnum(elems));
        } else {
            self.expr()?
        };
        if self.eat_op(":") {
            let bounds = self.bounds()?;
            self.expect_op("}")?;
            return Ok(ExprKind::SetMap(Box::new(first), bounds));
        }
        let mut elems = vec![first];
        if self.eat_op(",") {
            elems.extend(self.items("}")?);
        } else {
            self.expect_op("}")?;
        }
        Ok(ExprKind::SetEnum(elems))
    }

    /// After `[`.
    fn bracket(&mut self) -> R<ExprKind> {
        if self.ident_at(0) && (self.op(1, "|->") || self.op(1, ":")) {
            let record = self.op(1, "|->");
            let mut fields = Vec::new();
            loop {
                let (name, at) = self.spanned_ident()?;
                self.pos += 1;
                fields.push((name, at, self.expr()?));
                if !self.eat_op(",") {
                    break;
                }
            }
            self.expect_op("]")?;
            return Ok(if record {
                ExprKind::Record(fields)
            } else {
                ExprKind::RecordSet(fields)
            });
        }
        if self.maps_to_ahead() {
            let bounds = self.bounds()?;
            self.expect_op("|->")?;
            let body = self.expr()?;
            self.expect_op("]")?;
            return Ok(ExprKind::Function(bounds, Box::new(body)));
        }
        let e = self.expr()?;
        if self.eat_op("->") {
            let range = self.expr()?;
            self.expect_op("]")?;
            return Ok(ExprKind::FunctionSet(Box::new(e), Box::new(range)));
        }
        if self.eat_kw("EXCEPT") {
            return self.except(e);
        }
        if self.eat_op("]_") {
            let sub = self.subscript()?;
            return Ok(ExprKind::Subscript(false, Box::new(e), Box::new(sub)));
        }
        self.err(format!("expected ]_, -> or EXCEPT, found {}", self.found()))
    }

    /// After `[f EXCEPT`.
    fn except(&mut self, f: Expr) -> R<ExprKind> {
        let mut changes = Vec::new();
        loop {
            self.expect_op("!")?;
            let mut path = Vec::new();
            loop {
                if self.eat_op("[") {
                    path.push(PathStep::Index(self.list("]")?));
                } else if self.eat_op(".") {
                    path.push(PathStep::Field(self.field()?));
                } else {
                    break;
                }
            }
            self.expect_op("=")?;
            changes.push((path, self.expr()?));
            if !self.eat_op(",") {
                break;
            }
        }
        self.expect_op("]")?;
        Ok(ExprKind::Except(Box::new(f), changes))
    }

    /// After `<<`.
    fn tuple(&mut self) -> R<ExprKind> {
        if self.eat_op(">>") {
            return Ok(ExprKind::Tuple(Vec::new()));
        }
        let mut elems = vec![self.expr()?];
        while self.eat_op(",") {
            elems.push(self.expr()?);
        }
        if self.eat_op(">>_") {
            if elems.len() != 1 {
                return self.err("<<A>>_v has one action");
            }
            let sub = self.subscript()?;
            let action = elems.remove(0);
            return Ok(ExprKind::Subscript(true, Box::new(action), Box::new(sub)));
        }
        self.expect_op(">>")?;
        Ok(ExprKind::Tuple(elems))
    }

    /// The subscript of `[A]_v`, `<<A>>_v`, `WF_v(A)`: a name, a tuple or
    /// a parenthesized expression.
    fn subscript(&mut self) -> R<Expr> {
        let start = self.pos;
        match self.tok(0).cloned() {
            Some(Tok::Ident(n)) => {
                self.pos += 1;
                let mut segments = vec![(n, Vec::new())];
                while self.op(0, "!") && self.ident_at(1) {
                    self.pos += 1;
                    segments.push((self.ident()?, Vec::new()));
                }
                Ok(self.wrap(start, ExprKind::Name(segments)))
            }
            Some(Tok::Op("<<")) => {
                self.pos += 1;
                let tuple = self.fenced(Self::tuple)?;
                Ok(self.wrap(start, tuple))
            }
            Some(Tok::Op("(")) => {
                self.pos += 1;
                self.fenced(|p| {
                    let e = p.expr()?;
                    p.expect_op(")")?;
                    Ok(e)
                })
            }
            _ => self.err(format!("expected a subscript, found {}", self.found())),
        }
    }

    /// After `CASE`.
    fn case(&mut self) -> R<ExprKind> {
        let mut arms = Vec::new();
        let mut other = None;
        loop {
            if self.eat_kw("OTHER") {
                self.expect_op("->")?;
                other = Some(Box::new(self.expr()?));
                break;
            }
            let guard = self.expr()?;
            self.expect_op("->")?;
            let value = self.expr()?;
            arms.push((guard, value));
            if !self.eat_op("[]") {
                break;
            }
        }
        Ok(ExprKind::Case(arms, other))
    }

    /// After `LET`.
    fn let_in(&mut self) -> R<ExprKind> {
        let mut defs = Vec::new();
        let mut recursive = Vec::new();
        while !self.kw(0, "IN") {
            if self.eat_kw("RECURSIVE") {
                recursive.extend(self.declarations()?.into_iter().map(|(name, ..)| name));
                continue;
            }
            let mut unit = self.definition_unit(false, self.pos)?;
            mark_recursive(&mut unit, &mut recursive);
            defs.push(unit);
        }
        self.expect_kw("IN")?;
        let body = self.expr()?;
        Ok(ExprKind::Let(defs, Box::new(body)))
    }
}

/// Notes the names a `RECURSIVE` statement declares, in `declared`, and
/// marks a definition of one of them: SANY's `recursive` of a definition,
/// which those written after the statement under other names do not have.
fn mark_recursive(unit: &mut Unit, declared: &mut Vec<String>) {
    match unit {
        Unit::Recursive(names) => declared.extend(names.iter().map(|(name, ..)| name.clone())),
        Unit::Definition(d) => d.recursive = declared.contains(&d.name),
        _ => {}
    }
}

#[cfg(test)]
#[path = "parser_tests.rs"]
mod parser_tests;
