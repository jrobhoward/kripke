//! Arbitrary bytes as a value written for a checkpoint:
//! `kripke_value::snapshot::read` never panics, and a value it reads
//! writes back to bytes that read and write to the same bytes (compared as
//! bytes: comparing the values could list a described set of billions). A checkpoint's files
//! are digest-checked before they are read, so only a damaged file that
//! still matches its digest could reach this with such bytes.

#![no_main]

use kripke_value::{Bump, Symbols, snapshot};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let mut symbols = Symbols::new();
    for name in ["a", "b", "c", "p1", "p2"] {
        symbols.intern(name);
    }
    let arena = Bump::new();
    let mut input = bytes;
    let Ok(value) = snapshot::read(&mut input, &symbols, &&arena) else {
        return;
    };
    let mut written = Vec::new();
    snapshot::write(&value, &mut written);
    let mut again = written.as_slice();
    match snapshot::read(&mut again, &symbols, &&arena) {
        Ok(back) => {
            assert!(again.is_empty(), "bytes left after the value written");
            let mut rewritten = Vec::new();
            snapshot::write(&back, &mut rewritten);
            assert_eq!(rewritten, written, "written and read back, the value changed");
        }
        Err(e) => panic!("a value read does not read back once written: {e}"),
    }
});
