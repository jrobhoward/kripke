#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::PathBuf;

use super::{DotOptions, DumpOptions, label};

#[test]
fn file____states_and_graph____are_named_as_tlc_names_them() {
    let cases = [
        ("states.txt", None, "states.txt.dump"),
        ("g.dot", Some(DotOptions::default()), "g.dot"),
        ("g", Some(DotOptions::default()), "g.dot"),
    ];

    for (path, dot, want) in cases {
        let got = DumpOptions {
            path: PathBuf::from(path),
            dot,
        }
        .file();

        assert_eq!(got, PathBuf::from(want));
    }
}

#[test]
fn label____state_with_a_string____escapes_as_tlc() {
    let given = "/\\ s = \"a\\\"b\"\n/\\ x = 1";

    let got = label(given);

    assert_eq!(got, "/\\\\ s = \\\"a\\\\\\\"b\\\"\\n/\\\\ x = 1");
}
