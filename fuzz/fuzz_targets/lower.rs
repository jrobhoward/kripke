//! Arbitrary text through kripke's own front end to the semantic tree:
//! the first module of the text lowered, the text's other modules and
//! TLC's standard modules as what it extends and instances, SANY's
//! semantic and level errors reported where it has them. None may panic
//! or overflow the stack.

#![no_main]

use kripke_syntax::{lower_warned, parse, parse_all, standard_module};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let Ok(modules) = parse_all(text) else {
        return;
    };
    let Some(root) = modules.first() else {
        return;
    };
    let mut load = |name: &str| {
        modules
            .iter()
            .find(|m| m.name == name)
            .cloned()
            .or_else(|| standard_module(name).and_then(|t| parse(t).ok()))
    };
    let _ = lower_warned(root, &mut load);
});
