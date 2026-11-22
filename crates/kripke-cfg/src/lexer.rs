//! Splits a configuration file into tokens.
//!
//! TLC reads configuration files with the TLA+ lexer, so comments are TLA+
//! comments: `\*` to the end of the line, and `(* ... *)`, which nest.
//! Identifiers are runs of letters, digits and underscores with at least
//! one letter or underscore; a run of digits alone is a number.

use crate::config::Pos;
use crate::error::CfgError;

/// A punctuation token of the configuration grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Punct {
    Eq,
    LeftArrow,
    LeftBracket,
    RightBracket,
    LeftParen,
    RightParen,
    Comma,
    LeftBrace,
    RightBrace,
    Bang,
}

impl Punct {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Eq => "=",
            Self::LeftArrow => "<-",
            Self::LeftBracket => "[",
            Self::RightBracket => "]",
            Self::LeftParen => "(",
            Self::RightParen => ")",
            Self::Comma => ",",
            Self::LeftBrace => "{",
            Self::RightBrace => "}",
            Self::Bang => "!",
        }
    }
}

/// What a token is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tok {
    Ident(String),
    Number(String),
    /// The contents of a string literal, without its quotes.
    Str(String),
    Punct(Punct),
}

impl Tok {
    /// The token as it would be written, for error messages.
    pub(crate) fn describe(&self) -> String {
        match self {
            Self::Ident(s) | Self::Number(s) => s.clone(),
            Self::Str(s) => format!("\"{s}\""),
            Self::Punct(p) => p.text().to_owned(),
        }
    }
}

/// A token and where it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Token {
    pub(crate) tok: Tok,
    pub(crate) pos: Pos,
}

/// Characters with their positions.
struct Chars<'a> {
    rest: std::iter::Peekable<std::str::Chars<'a>>,
    pos: Pos,
}

impl<'a> Chars<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            rest: text.chars().peekable(),
            pos: Pos { line: 1, column: 1 },
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.rest.peek().copied()
    }

    /// The character after the next one.
    fn peek_second(&self) -> Option<char> {
        let mut ahead = self.rest.clone();
        ahead.next();
        ahead.next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.rest.next()?;
        if c == '\n' {
            self.pos.line += 1;
            self.pos.column = 1;
        } else {
            self.pos.column += 1;
        }
        Some(c)
    }
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The tokens of `text`, comments and white space dropped.
pub(crate) fn lex(text: &str) -> Result<Vec<Token>, CfgError> {
    let mut chars = Chars::new(text);
    let mut tokens = Vec::new();
    while let Some(c) = chars.peek() {
        let pos = chars.pos;
        match c {
            c if c.is_whitespace() => {
                chars.bump();
            }
            '\\' if chars.peek_second() == Some('*') => skip_line(&mut chars),
            '(' if chars.peek_second() == Some('*') => skip_block_comment(&mut chars)?,
            '"' => tokens.push(Token {
                tok: Tok::Str(string(&mut chars)?),
                pos,
            }),
            c if is_word_char(c) => tokens.push(Token {
                tok: word(&mut chars),
                pos,
            }),
            '<' if chars.peek_second() == Some('-') => {
                chars.bump();
                chars.bump();
                tokens.push(Token {
                    tok: Tok::Punct(Punct::LeftArrow),
                    pos,
                });
            }
            c => {
                let punct = match c {
                    '=' => Punct::Eq,
                    '[' => Punct::LeftBracket,
                    ']' => Punct::RightBracket,
                    '(' => Punct::LeftParen,
                    ')' => Punct::RightParen,
                    ',' => Punct::Comma,
                    '{' => Punct::LeftBrace,
                    '}' => Punct::RightBrace,
                    '!' => Punct::Bang,
                    found => return Err(CfgError::UnexpectedChar { pos, found }),
                };
                chars.bump();
                tokens.push(Token {
                    tok: Tok::Punct(punct),
                    pos,
                });
            }
        }
    }
    Ok(tokens)
}

/// Skips `\*` and the rest of its line.
fn skip_line(chars: &mut Chars<'_>) {
    while let Some(c) = chars.bump() {
        if c == '\n' {
            break;
        }
    }
}

/// Skips a `(* ... *)` comment, counting nested ones.
fn skip_block_comment(chars: &mut Chars<'_>) -> Result<(), CfgError> {
    let start = chars.pos;
    chars.bump();
    chars.bump();
    let mut depth = 1u32;
    while depth > 0 {
        match chars.bump() {
            None => return Err(CfgError::UnclosedComment { pos: start }),
            Some('(') if chars.peek() == Some('*') => {
                chars.bump();
                depth += 1;
            }
            Some('*') if chars.peek() == Some(')') => {
                chars.bump();
                depth -= 1;
            }
            Some(_) => {}
        }
    }
    Ok(())
}

/// A string literal's contents; the opening quote is next.
fn string(chars: &mut Chars<'_>) -> Result<String, CfgError> {
    let start = chars.pos;
    chars.bump();
    let mut contents = String::new();
    loop {
        match chars.bump() {
            None | Some('\n') => return Err(CfgError::UnclosedString { pos: start }),
            Some('"') => return Ok(contents),
            Some('\\') => return Err(CfgError::EscapeInString { pos: start }),
            Some(c) => contents.push(c),
        }
    }
}

/// An identifier or a number; its first character is next.
fn word(chars: &mut Chars<'_>) -> Tok {
    let mut text = String::new();
    while let Some(c) = chars.peek() {
        if !is_word_char(c) {
            break;
        }
        text.push(c);
        chars.bump();
    }
    if text.bytes().all(|b| b.is_ascii_digit()) {
        Tok::Number(text)
    } else {
        Tok::Ident(text)
    }
}

#[cfg(test)]
#[path = "lexer_tests.rs"]
mod lexer_tests;
