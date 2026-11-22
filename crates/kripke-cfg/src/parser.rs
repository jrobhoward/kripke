//! The configuration grammar, as TLC's `ModelConfig` reads it.
//!
//! A file is a sequence of sections, each opened by a keyword. Single-name
//! sections take one identifier; list sections take identifiers up to the
//! next keyword; `CONSTANT` sections take entries up to the next keyword.
//! Where TLC accepts any token (a name after `INIT`, an entry of a list),
//! kripke asks for an identifier, so a stray symbol is an error at its
//! place rather than a name no definition has.

use std::iter::Peekable;
use std::vec::IntoIter;

use crate::config::{CfgValue, Config, ConstantEntry, Name, Pos};
use crate::error::CfgError;
use crate::lexer::{Punct, Tok, Token, lex};

/// The keywords of a configuration file, TLC's `ALL_KEYWORDS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keyword {
    Constant,
    Constraint,
    ActionConstraint,
    Invariant,
    Init,
    Next,
    View,
    Symmetry,
    Specification,
    Property,
    Alias,
    Postcondition,
    Periodic,
    RlReward,
    Possible,
    CheckDeadlock,
}

impl Keyword {
    fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "CONSTANT" | "CONSTANTS" => Self::Constant,
            "CONSTRAINT" | "CONSTRAINTS" => Self::Constraint,
            "ACTION_CONSTRAINT" | "ACTION_CONSTRAINTS" => Self::ActionConstraint,
            "INVARIANT" | "INVARIANTS" => Self::Invariant,
            "INIT" => Self::Init,
            "NEXT" => Self::Next,
            "VIEW" => Self::View,
            "SYMMETRY" => Self::Symmetry,
            "SPECIFICATION" => Self::Specification,
            "PROPERTY" | "PROPERTIES" => Self::Property,
            "ALIAS" => Self::Alias,
            "POSTCONDITION" | "POSTCONDITIONS" => Self::Postcondition,
            "_PERIODIC" => Self::Periodic,
            "_RL_REWARD" => Self::RlReward,
            "_POSSIBLE" => Self::Possible,
            "CHECK_DEADLOCK" => Self::CheckDeadlock,
            _ => return None,
        })
    }

    fn text(self) -> &'static str {
        match self {
            Self::Constant => "CONSTANT",
            Self::Constraint => "CONSTRAINT",
            Self::ActionConstraint => "ACTION_CONSTRAINT",
            Self::Invariant => "INVARIANT",
            Self::Init => "INIT",
            Self::Next => "NEXT",
            Self::View => "VIEW",
            Self::Symmetry => "SYMMETRY",
            Self::Specification => "SPECIFICATION",
            Self::Property => "PROPERTY",
            Self::Alias => "ALIAS",
            Self::Postcondition => "POSTCONDITION",
            Self::Periodic => "_PERIODIC",
            Self::RlReward => "_RL_REWARD",
            Self::Possible => "_POSSIBLE",
            Self::CheckDeadlock => "CHECK_DEADLOCK",
        }
    }
}

/// Whether a token opens a section.
fn is_keyword(token: &Token) -> bool {
    matches!(&token.tok, Tok::Ident(word) if Keyword::from_word(word).is_some())
}

/// Parses the text of a configuration file.
///
/// # Errors
///
/// [`CfgError`] for a lexical error (a character no token starts with, an
/// unclosed comment or string, an escape in a string, an integer out of
/// TLC's range), a token the grammar does not allow where it stands, or a
/// single-name entry given twice.
pub fn parse(text: &str) -> Result<Config, CfgError> {
    let mut parser = Parser {
        tokens: lex(text)?.into_iter().peekable(),
    };
    let mut config = Config::default();
    while let Some(token) = parser.tokens.next() {
        let keyword = match &token.tok {
            Tok::Ident(word) => Keyword::from_word(word),
            _ => None,
        };
        let Some(keyword) = keyword else {
            return Err(expected(&token, "a keyword"));
        };
        parser.section(keyword, token.pos, &mut config)?;
    }
    Ok(config)
}

fn expected(token: &Token, what: &'static str) -> CfgError {
    CfgError::Expected {
        pos: token.pos,
        expected: what,
        found: token.tok.describe(),
    }
}

#[derive(Debug)]
struct Parser {
    tokens: Peekable<IntoIter<Token>>,
}

impl Parser {
    fn section(&mut self, keyword: Keyword, pos: Pos, config: &mut Config) -> Result<(), CfgError> {
        match keyword {
            Keyword::Init => self.single(keyword, pos, &mut config.init),
            Keyword::Next => self.single(keyword, pos, &mut config.next),
            Keyword::Specification => self.single(keyword, pos, &mut config.specification),
            Keyword::View => self.single(keyword, pos, &mut config.view),
            Keyword::Symmetry => self.single(keyword, pos, &mut config.symmetry),
            Keyword::Alias => self.single(keyword, pos, &mut config.alias),
            Keyword::Periodic => self.single(keyword, pos, &mut config.periodic),
            Keyword::RlReward => self.single(keyword, pos, &mut config.rl_reward),
            Keyword::Invariant => self.list(&mut config.invariants),
            Keyword::Property => self.list(&mut config.properties),
            Keyword::Constraint => self.list(&mut config.constraints),
            Keyword::ActionConstraint => self.list(&mut config.action_constraints),
            Keyword::Postcondition => self.list(&mut config.postconditions),
            Keyword::Possible => self.list(&mut config.possible),
            Keyword::CheckDeadlock => self.check_deadlock(pos, config),
            Keyword::Constant => self.constants(&mut config.constants),
        }
    }

    /// The next token, which the grammar needs to be there.
    fn need(&mut self, what: &'static str) -> Result<Token, CfgError> {
        self.tokens
            .next()
            .ok_or(CfgError::UnexpectedEnd { expected: what })
    }

    /// An identifier that is not a keyword.
    fn name(&mut self, what: &'static str) -> Result<Name, CfgError> {
        let token = self.need(what)?;
        match token.tok {
            Tok::Ident(text) if Keyword::from_word(&text).is_none() => Ok(Name {
                text,
                pos: token.pos,
            }),
            _ => Err(expected(&token, what)),
        }
    }

    fn punct(&mut self, punct: Punct, what: &'static str) -> Result<Pos, CfgError> {
        let token = self.need(what)?;
        if token.tok == Tok::Punct(punct) {
            Ok(token.pos)
        } else {
            Err(expected(&token, what))
        }
    }

    /// Takes the next token if it is `punct`.
    fn eat(&mut self, punct: Punct) -> bool {
        self.tokens
            .next_if(|t| t.tok == Tok::Punct(punct))
            .is_some()
    }

    /// Whether the section has ended: the file ends or a keyword follows.
    fn at_section_end(&mut self) -> bool {
        self.tokens.peek().is_none_or(is_keyword)
    }

    fn single(
        &mut self,
        keyword: Keyword,
        pos: Pos,
        slot: &mut Option<Name>,
    ) -> Result<(), CfgError> {
        let name = self.name("a name")?;
        if slot.is_some() {
            return Err(CfgError::Twice {
                pos,
                keyword: keyword.text(),
            });
        }
        *slot = Some(name);
        Ok(())
    }

    fn list(&mut self, names: &mut Vec<Name>) -> Result<(), CfgError> {
        while !self.at_section_end() {
            names.push(self.name("a name or a keyword")?);
        }
        Ok(())
    }

    fn check_deadlock(&mut self, pos: Pos, config: &mut Config) -> Result<(), CfgError> {
        let token = self.need("TRUE or FALSE")?;
        let value = match &token.tok {
            Tok::Ident(word) if word == "TRUE" => true,
            Tok::Ident(word) if word == "FALSE" => false,
            _ => return Err(expected(&token, "TRUE or FALSE")),
        };
        if config.check_deadlock.is_some() {
            return Err(CfgError::Twice {
                pos,
                keyword: Keyword::CheckDeadlock.text(),
            });
        }
        config.check_deadlock = Some(value);
        Ok(())
    }

    fn constants(&mut self, entries: &mut Vec<ConstantEntry>) -> Result<(), CfgError> {
        while !self.at_section_end() {
            entries.push(self.constant_entry()?);
        }
        Ok(())
    }

    /// `c = v`, `F(a, ...) = v`, `c = [M] v`, `c <- d` or `c <- [M] d`,
    /// where `c` may be an instance path `I!J!c`.
    fn constant_entry(&mut self) -> Result<ConstantEntry, CfgError> {
        let mut name = self.name("a constant")?;
        while self.eat(Punct::Bang) {
            let part = self.name("a name after !")?;
            name.text.push('!');
            name.text.push_str(&part.text);
        }

        if self.eat(Punct::LeftArrow) {
            let module = self.module()?;
            let with = self.name("a definition after <-")?;
            return Ok(ConstantEntry::Replace { name, module, with });
        }

        let mut args = Vec::new();
        if self.eat(Punct::LeftParen) {
            loop {
                args.push(self.value()?);
                if !self.eat(Punct::Comma) {
                    break;
                }
            }
            self.punct(Punct::RightParen, ", or )")?;
        }
        self.punct(Punct::Eq, "= or <-")?;
        let module = self.module()?;
        let value = self.value()?;
        Ok(ConstantEntry::Value {
            name,
            args,
            module,
            value,
        })
    }

    /// `[M]` before a value or a definition, if there is one.
    fn module(&mut self) -> Result<Option<Name>, CfgError> {
        if !self.eat(Punct::LeftBracket) {
            return Ok(None);
        }
        let module = self.name("a module name")?;
        self.punct(Punct::RightBracket, "]")?;
        Ok(Some(module))
    }

    /// An integer, a string, `TRUE`, `FALSE`, a set of values, or any other
    /// identifier as a model value.
    fn value(&mut self) -> Result<CfgValue, CfgError> {
        let token = self.need("a value")?;
        match token.tok {
            Tok::Number(text) => {
                text.parse()
                    .map(CfgValue::Int)
                    .map_err(|_| CfgError::IntegerOutOfRange {
                        pos: token.pos,
                        text,
                    })
            }
            Tok::Str(s) => Ok(CfgValue::Str(s)),
            Tok::Ident(word) if word == "TRUE" => Ok(CfgValue::Bool(true)),
            Tok::Ident(word) if word == "FALSE" => Ok(CfgValue::Bool(false)),
            Tok::Ident(word) => Ok(CfgValue::ModelValue(word)),
            Tok::Punct(Punct::LeftBrace) => self.set(),
            Tok::Punct(_) => Err(expected(&token, "a value")),
        }
    }

    /// The elements of a set and its closing brace; `{` was taken.
    fn set(&mut self) -> Result<CfgValue, CfgError> {
        let mut elements = Vec::new();
        if self.eat(Punct::RightBrace) {
            return Ok(CfgValue::Set(elements));
        }
        loop {
            elements.push(self.value()?);
            if !self.eat(Punct::Comma) {
                break;
            }
        }
        self.punct(Punct::RightBrace, ", or }")?;
        Ok(CfgValue::Set(elements))
    }
}

#[cfg(test)]
#[path = "parser_tests.rs"]
mod parser_tests;
