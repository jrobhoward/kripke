//! Arbitrary text through kripke's own front end: the lexer, the parser
//! (every module of the text) and SANY's order of declarations, with the
//! text's modules as each other's `EXTENDS` and `INSTANCE`s. None may
//! panic or overflow the stack.

#![no_main]

use kripke_syntax::{declarations, lex, parse_all};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = lex(text);
    if let Ok(modules) = parse_all(text) {
        for m in &modules {
            let _ = declarations(m, &mut |name| {
                modules.iter().find(|o| o.name == name).cloned()
            });
        }
    }
});
