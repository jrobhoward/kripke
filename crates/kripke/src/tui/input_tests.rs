#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]
// The input is watched on Unix only.
#![cfg(unix)]

use std::io::{self, Write};
use std::time::Duration;

use super::Input;

const SHORT: Duration = Duration::from_millis(20);

#[test]
fn wait____nothing_written____is_false_after_the_timeout() {
    let (reader, _writer) = io::pipe().unwrap();
    let input = Input::of(reader.into());

    let got = input.wait(SHORT).unwrap();

    assert!(!got);
}

#[test]
fn wait____bytes_waiting____is_true() {
    let (reader, mut writer) = io::pipe().unwrap();
    writer.write_all(b"q").unwrap();
    let input = Input::of(reader.into());

    let got = input.wait(SHORT).unwrap();

    assert!(got);
}

#[test]
fn wait____other_side_closed____is_an_error_not_a_spin() {
    let (reader, writer) = io::pipe().unwrap();
    drop(writer);
    let input = Input::of(reader.into());

    let got = input.wait(Duration::from_secs(5));

    let e = got.unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::BrokenPipe);
}
