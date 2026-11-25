//! Arbitrary text as SANY's XML export: `kripke_sany::from_xml` refuses
//! what it cannot read and never panics.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = kripke_sany::from_xml(text);
});
