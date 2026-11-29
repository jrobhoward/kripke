//! TLA+'s tokens, as SANY reads them (`tla2sany/parser/TLAplusParser.jj`
//! and the TLA+ 2 grammar; tree-sitter-tlaplus's grammar, MIT, for the
//! operator list).
//!
//! Only the text of a module is read: from the line of dashes that opens
//! `---- MODULE Name ----` to the line of `=` that closes it; what is
//! before or after is not TLA+. Comments, `\* ...` to the end of a line
//! and `(* ... *)`, which nest, are skipped. Each token keeps its line and
//! column (from 1, a character a column), since TLA+'s `/\` and `\/`
//! lists are laid out by column.

pub use crate::error::LexError;

/// A token's kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tok {
    /// A name: letters, digits and `_`, a letter among them.
    Ident(String),
    /// A reserved word (`MODULE`, `LET`, `\A` is an [`Tok::Op`]).
    Keyword(&'static str),
    /// A number as written: `42`, `1.5`, `\b101`, `\o17`, `\h1F`.
    Number(String),
    /// A string's text, its escapes (`\"`, `\\`, `\t`, `\n`, `\f`, `\r`)
    /// read.
    Str(String),
    /// An operator or punctuation, as written: `/\`, `\in`, `|->`, `(`.
    Op(&'static str),
    /// A proof step's name, `<1>2` or `<*>`: its level and label.
    Step(String),
    /// A line of four or more `-`: `---- MODULE`'s, or a separator.
    Dashes,
    /// A line of four or more `=`: a module's end.
    End,
}

/// A token and where it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// What it is.
    pub kind: Tok,
    /// Its line, from 1.
    pub line: u32,
    /// Its column, from 1.
    pub col: u32,
    /// The line of its last character.
    pub end_line: u32,
    /// The column of its last character.
    pub end_col: u32,
}

/// TLA+'s reserved words, proofs' among them.
const KEYWORDS: &[&str] = &[
    "ACTION",
    "ASSUME",
    "ASSUMPTION",
    "AXIOM",
    "BY",
    "CASE",
    "CHOOSE",
    "CONSTANT",
    "CONSTANTS",
    "COROLLARY",
    "DEF",
    "DEFINE",
    "DEFS",
    "DOMAIN",
    "ELSE",
    "ENABLED",
    "EXCEPT",
    "EXTENDS",
    "HAVE",
    "HIDE",
    "IF",
    "IN",
    "INSTANCE",
    "LAMBDA",
    "LEMMA",
    "LET",
    "LOCAL",
    "MODULE",
    "NEW",
    "OBVIOUS",
    "OMITTED",
    "ONLY",
    "OTHER",
    "PICK",
    "PROOF",
    "PROPOSITION",
    "PROVE",
    "QED",
    "RECURSIVE",
    "SF_",
    "STATE",
    "SUBSET",
    "SUFFICES",
    "TAKE",
    "TEMPORAL",
    "THEN",
    "THEOREM",
    "UNCHANGED",
    "UNION",
    "USE",
    "VARIABLE",
    "VARIABLES",
    "WF_",
    "WITH",
    "WITNESS",
];

/// The columns a tab advances to a multiple of, in SANY.
const TAB: u32 = 8;

/// The operators written `\word`.
const BACKSLASH_WORDS: &[&str] = &[
    "\\A",
    "\\AA",
    "\\E",
    "\\EE",
    "\\X",
    "\\approx",
    "\\asymp",
    "\\bigcirc",
    "\\bullet",
    "\\cap",
    "\\cdot",
    "\\circ",
    "\\cong",
    "\\cup",
    "\\div",
    "\\doteq",
    "\\equiv",
    "\\geq",
    "\\gg",
    "\\in",
    "\\intersect",
    "\\land",
    "\\leq",
    "\\ll",
    "\\lnot",
    "\\lor",
    "\\mod",
    "\\neg",
    "\\notin",
    "\\o",
    "\\odot",
    "\\ominus",
    "\\oplus",
    "\\oslash",
    "\\otimes",
    "\\prec",
    "\\preceq",
    "\\propto",
    "\\sim",
    "\\simeq",
    "\\sqcap",
    "\\sqcup",
    "\\sqsubset",
    "\\sqsubseteq",
    "\\sqsupset",
    "\\sqsupseteq",
    "\\star",
    "\\subset",
    "\\subseteq",
    "\\succ",
    "\\succeq",
    "\\supset",
    "\\supseteq",
    "\\times",
    "\\union",
    "\\uplus",
    "\\wr",
];

/// The symbolic operators and punctuation, longest first, so that the
/// first that matches is the token.
/// The Unicode forms of operators, as their ASCII forms (TLA+'s table
/// of Unicode symbols, which SANY reads), longest first where one starts
/// another (`⟩_` before `⟩`).
pub(crate) const UNICODE_OPERATORS: &[(&str, &str)] = &[
    ("∃", "\\E"),
    ("∀", "\\A"),
    ("∷", "::"),
    ("≜", "=="),
    ("⟨", "<<"),
    ("⟩_", ">>_"),
    ("⟩", ">>"),
    ("→", "->"),
    ("←", "<-"),
    ("↦", "|->"),
    ("⁺", "^+"),
    ("¬", "~"),
    ("□", "[]"),
    ("◇", "<>"),
    ("∧", "/\\"),
    ("∨", "\\/"),
    ("∈", "\\in"),
    ("≈", "\\approx"),
    ("≔", ":="),
    ("≍", "\\asymp"),
    ("◯", "\\bigcirc"),
    ("⩴", "::="),
    ("●", "\\bullet"),
    ("∩", "\\cap"),
    ("⋅", "\\cdot"),
    ("∘", "\\o"),
    ("≅", "\\cong"),
    ("∪", "\\cup"),
    ("÷", "\\div"),
    ("≐", "\\doteq"),
    ("‥", ".."),
    ("…", "..."),
    ("≡", "<=>"),
    ("‼", "!!"),
    ("≥", ">="),
    ("≫", "\\gg"),
    ("⇔", "<=>"),
    ("⇒", "=>"),
    ("⫤", "=|"),
    ("↝", "~>"),
    ("≤", "<="),
    ("≪", "\\ll"),
    ("⊣", "-|"),
    ("≠", "#"),
    ("∉", "\\notin"),
    ("⊙", "\\odot"),
    ("⊖", "\\ominus"),
    ("⊕", "\\oplus"),
    ("⊘", "\\oslash"),
    ("⊗", "\\otimes"),
    ("⇸", "-+->"),
    ("≺", "\\prec"),
    ("⪯", "\\preceq"),
    ("∝", "\\propto"),
    ("⁇", "??"),
    ("⊨", "|="),
    ("⊢", "|-"),
    ("∼", "\\sim"),
    ("≃", "\\simeq"),
    ("⊓", "\\sqcap"),
    ("⊔", "\\sqcup"),
    ("⊏", "\\sqsubset"),
    ("⊑", "\\sqsubseteq"),
    ("⊐", "\\sqsupset"),
    ("⊒", "\\sqsupseteq"),
    ("⋆", "\\star"),
    ("⊂", "\\subset"),
    ("⊆", "\\subseteq"),
    ("≻", "\\succ"),
    ("⪰", "\\succeq"),
    ("⊃", "\\supset"),
    ("⊇", "\\supseteq"),
    ("×", "\\X"),
    ("⊎", "\\uplus"),
    ("‖", "||"),
    ("≀", "\\wr"),
];

const SYMBOLS: &[&str] = &[
    "(\\X)", "-+->", "-.", ">>_", "<=>", "...", "::=", "|->", "(+)", "(-)", "(.)", "(/)", "]_",
    "<<", ">>", "/\\", "\\/", "=>", "=<", "<=", ">=", "/=", "~>", "[]", "<>", "->", "<-", "==",
    "::", ":=", ":>", "<:", "@@", "..", "++", "--", "**", "//", "^^", "##", "$$", "??", "%%", "&&",
    "!!", "||", "|-", "-|", "|=", "=|", "^+", "^*", "^#", "'", "!", "@", "#", "$", "%", "&", "*",
    "+", "-", "/", ":", "<", "=", ">", "?", "^", "|", "~", "(", ")", "[", "]", "{", "}", ",", ".",
    "_", "\\",
];

struct Lexer<'s> {
    chars: Vec<char>,
    at: usize,
    line: u32,
    col: u32,
    out: Vec<Token>,
    _src: &'s str,
}

/// The tokens of the modules in `src`, from the first `---- MODULE`:
/// each module's, with those nested in it, then the next's.
///
/// # Errors
///
/// [`LexError`] for text that is not TLA+ tokens.
pub fn lex(src: &str) -> Result<Vec<Token>, LexError> {
    let mut lx = Lexer {
        chars: src.chars().collect(),
        at: 0,
        line: 1,
        col: 1,
        out: Vec::new(),
        _src: src,
    };
    lx.skip_to_module()?;
    lx.run()?;
    Ok(lx.out)
}

impl Lexer<'_> {
    fn peek(&self, k: usize) -> Option<char> {
        self.chars.get(self.at + k).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.chars.get(self.at).copied()?;
        self.at += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else if c == '\t' {
            // To the next multiple of eight, as SANY's reader counts a
            // tab: the columns decide where a `/\` or `\/` list ends, and
            // are the places SANY reports.
            let width = self.col - 1;
            self.col = width + TAB - width % TAB + 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn starts_with(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(i, c)| self.peek(i) == Some(c))
    }

    /// A token from `line` and `col` to the character just read.
    fn push(&mut self, kind: Tok, line: u32, col: u32) {
        let (end_line, end_col) = (self.line, self.col.saturating_sub(1));
        self.out.push(Token {
            kind,
            line,
            col,
            end_line,
            end_col,
        });
    }

    /// Past the text before the module: to the first run of four or more
    /// `-` followed, after spaces, by `MODULE`.
    fn skip_to_module(&mut self) -> Result<(), LexError> {
        loop {
            if self.peek(0).is_none() {
                return Err(LexError::NoModule);
            }
            if self.starts_with("----") {
                let mut k = 0;
                while self.peek(k) == Some('-') {
                    k += 1;
                }
                while matches!(self.peek(k), Some(' ' | '\t')) {
                    k += 1;
                }
                let word: String = (k..k + 6).filter_map(|i| self.peek(i)).collect();
                if word == "MODULE" {
                    return Ok(());
                }
            }
            self.bump();
        }
    }

    fn run(&mut self) -> Result<(), LexError> {
        // Modules open, nested ones counted, to know the last `====`.
        let mut open = 0usize;
        while let Some(c) = self.peek(0) {
            let (line, col) = (self.line, self.col);
            match c {
                ' ' | '\t' | '\r' | '\n' | '\u{c}' => {
                    self.bump();
                }
                '\\' if self.peek(1) == Some('*') => self.line_comment(),
                '(' if self.peek(1) == Some('*') => self.block_comment()?,
                '-' if self.starts_with("----") => {
                    while self.peek(0) == Some('-') {
                        self.bump();
                    }
                    // `---- MODULE`: one more module open.
                    let mut k = 0;
                    while matches!(self.peek(k), Some(' ' | '\t')) {
                        k += 1;
                    }
                    let word: String = (k..k + 6).filter_map(|i| self.peek(i)).collect();
                    if word == "MODULE" {
                        open += 1;
                    }
                    self.push(Tok::Dashes, line, col);
                }
                '=' if self.starts_with("====") => {
                    while self.peek(0) == Some('=') {
                        self.bump();
                    }
                    self.push(Tok::End, line, col);
                    open = open.saturating_sub(1);
                    // The text after a module, to the next one, is not
                    // TLA+; SANY reads the modules after the first too.
                    if open == 0 && self.skip_to_module().is_err() {
                        return Ok(());
                    }
                }
                '"' => self.string()?,
                '<' if self.step_ahead() => self.step(),
                c if c.is_ascii_alphanumeric() || c == '_' => self.word()?,
                '\\' if self.peek(1).is_some_and(|c| c.is_ascii_alphabetic()) => {
                    self.backslash()?;
                }
                // SANY reads these as names, defined by no standard module.
                'ℕ' | 'ℤ' | 'ℝ' => {
                    self.bump();
                    self.push(Tok::Ident(c.to_string()), line, col);
                }
                c if !c.is_ascii() => self.unicode()?,
                _ => self.symbol()?,
            }
        }
        Ok(())
    }

    fn line_comment(&mut self) {
        while let Some(c) = self.peek(0) {
            if c == '\n' {
                break;
            }
            self.bump();
        }
    }

    fn block_comment(&mut self) -> Result<(), LexError> {
        let (line, col) = (self.line, self.col);
        let mut depth = 0usize;
        loop {
            if self.starts_with("(*") {
                self.bump();
                self.bump();
                depth += 1;
            } else if self.starts_with("*)") {
                self.bump();
                self.bump();
                depth -= 1;
                if depth == 0 {
                    return Ok(());
                }
            } else if self.bump().is_none() {
                return Err(LexError::Comment { line, col });
            }
        }
    }

    fn string(&mut self) -> Result<(), LexError> {
        let (line, col) = (self.line, self.col);
        self.bump();
        let mut text = String::new();
        loop {
            match self.bump() {
                None | Some('\n') => return Err(LexError::String { line, col }),
                Some('"') => break,
                Some('\\') => match self.bump() {
                    Some('"') => text.push('"'),
                    Some('\\') => text.push('\\'),
                    Some('t') => text.push('\t'),
                    Some('n') => text.push('\n'),
                    Some('f') => text.push('\u{c}'),
                    Some('r') => text.push('\r'),
                    Some(other) => {
                        text.push('\\');
                        text.push(other);
                    }
                    None => return Err(LexError::String { line, col }),
                },
                Some(c) => text.push(c),
            }
        }
        self.push(Tok::Str(text), line, col);
        Ok(())
    }

    /// Whether a proof step's name starts here: `<` then digits, `*` or
    /// `+`, then `>`.
    fn step_ahead(&self) -> bool {
        let mut k = 1;
        match self.peek(k) {
            Some('*' | '+') => k += 1,
            Some(c) if c.is_ascii_digit() => {
                while self.peek(k).is_some_and(|c| c.is_ascii_digit()) {
                    k += 1;
                }
            }
            _ => return false,
        }
        self.peek(k) == Some('>')
    }

    fn step(&mut self) {
        let (line, col) = (self.line, self.col);
        let mut text = String::new();
        while let Some(c) = self.bump() {
            text.push(c);
            if c == '>' {
                break;
            }
        }
        while let Some(c) = self.peek(0) {
            if c.is_ascii_alphanumeric() || c == '_' {
                text.push(c);
                self.bump();
            } else {
                break;
            }
        }
        self.push(Tok::Step(text), line, col);
    }

    /// A name, a reserved word or a number.
    fn word(&mut self) -> Result<(), LexError> {
        let (line, col) = (self.line, self.col);
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            if c.is_ascii_alphanumeric() || c == '_' {
                text.push(c);
                self.bump();
            } else {
                break;
            }
        }
        if text == "_" {
            self.push(Tok::Op("_"), line, col);
            return Ok(());
        }
        if text.chars().all(|c| c.is_ascii_digit()) {
            // `1.5`, not `1..5`.
            if self.peek(0) == Some('.') && self.peek(1).is_some_and(|c| c.is_ascii_digit()) {
                text.push('.');
                self.bump();
                while let Some(c) = self.peek(0).filter(char::is_ascii_digit) {
                    text.push(c);
                    self.bump();
                }
            }
            self.push(Tok::Number(text), line, col);
            return Ok(());
        }
        // `WF_vars`: `WF_`, then the subscript's name.
        for fair in ["WF_", "SF_"] {
            if let Some(rest) = text.strip_prefix(fair) {
                self.push(Tok::Keyword(fair), line, col);
                if !rest.is_empty() {
                    let width = u32::try_from(fair.len()).unwrap_or(3);
                    if let Some(t) = self.out.last_mut() {
                        t.end_col = col + width - 1;
                    }
                    self.push(Tok::Ident(rest.to_owned()), line, col + width);
                }
                return Ok(());
            }
        }
        match KEYWORDS.iter().find(|k| **k == text) {
            Some(k) => self.push(Tok::Keyword(k), line, col),
            None => self.push(Tok::Ident(text), line, col),
        }
        Ok(())
    }

    /// `\in` and the other `\word` operators, or `\b`, `\o`, `\h`
    /// numbers.
    fn backslash(&mut self) -> Result<(), LexError> {
        let (line, col) = (self.line, self.col);
        let mut word = String::from("\\");
        let mut k = 1;
        while let Some(c) = self.peek(k).filter(char::is_ascii_alphabetic) {
            word.push(c);
            k += 1;
        }
        // A number in base 2, 8 or 16: its letter, then its digits.
        let base = match self.peek(1) {
            Some('b' | 'B') => Some(2),
            Some('o' | 'O') => Some(8),
            Some('h' | 'H') => Some(16),
            _ => None,
        };
        if let Some(base) = base
            && self.peek(2).is_some_and(|c| c.is_digit(base))
        {
            let mut text = String::new();
            text.push('\\');
            text.push(self.peek(1).unwrap_or('o'));
            self.bump();
            self.bump();
            while let Some(c) = self.peek(0).filter(|c| c.is_digit(base)) {
                text.push(c);
                self.bump();
            }
            self.push(Tok::Number(text), line, col);
            return Ok(());
        }
        // `\exists` and `\forall` are `\E` and `\A` written out, one
        // token each in SANY.
        let known = match word.as_str() {
            "\\exists" => Some(&"\\E"),
            "\\forall" => Some(&"\\A"),
            _ => BACKSLASH_WORDS.iter().find(|w| **w == word),
        };
        match known {
            Some(w) => {
                for _ in 0..word.chars().count() {
                    self.bump();
                }
                self.push(Tok::Op(w), line, col);
                Ok(())
            }
            // `S \ T`: set difference, the word after it a name.
            None if word == "\\" => self.symbol(),
            None => Err(LexError::Unexpected {
                text: word,
                line,
                col,
            }),
        }
    }

    /// An operator in its Unicode form (`∧`, `≜`, `⟨`), read as its ASCII
    /// form, which the parser knows.
    fn unicode(&mut self) -> Result<(), LexError> {
        let (line, col) = (self.line, self.col);
        let ascii = UNICODE_OPERATORS
            .iter()
            .find(|(u, _)| self.starts_with(u))
            .and_then(|&(u, a)| {
                let known = SYMBOLS.iter().chain(BACKSLASH_WORDS).find(|s| **s == a)?;
                Some((u, *known))
            });
        let Some((u, known)) = ascii else {
            let text = self.peek(0).map(String::from).unwrap_or_default();
            return Err(LexError::Unexpected { text, line, col });
        };
        for _ in 0..u.chars().count() {
            self.bump();
        }
        self.push(Tok::Op(known), line, col);
        Ok(())
    }

    fn symbol(&mut self) -> Result<(), LexError> {
        let (line, col) = (self.line, self.col);
        for s in SYMBOLS {
            if self.starts_with(s) {
                for _ in 0..s.chars().count() {
                    self.bump();
                }
                self.push(Tok::Op(s), line, col);
                return Ok(());
            }
        }
        let text = self.peek(0).map(String::from).unwrap_or_default();
        Err(LexError::Unexpected { text, line, col })
    }
}

#[cfg(test)]
#[path = "lexer_tests.rs"]
mod lexer_tests;
