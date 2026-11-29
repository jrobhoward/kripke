#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::hint::black_box;
use std::thread;

use super::{Depth, Fail, MAX_DEPTH, set_thread_stack};

/// A thread's stack in these tests: room for `MAX_DEPTH` of `descend`'s
/// frames in any build.
const STACK: usize = 64 << 20;

/// Enters `levels` applications one inside another, and gives how many
/// were entered inside the first.
#[inline(never)]
fn descend(levels: u32) -> Result<u32, Fail> {
    let _depth = Depth::enter(None)?;
    if levels == 0 {
        return Ok(0);
    }
    Ok(descend(levels - 1)? + 1)
}

/// As `descend`, each level taking 4 KB of stack or more.
#[inline(never)]
fn descend_wide(levels: u32) -> Result<u32, Fail> {
    let _depth = Depth::enter(None)?;
    let frame = black_box([0_u8; 4096]);
    if levels == 0 {
        return Ok(u32::from(frame[0]));
    }
    Ok(descend_wide(levels - 1)? + 1 + u32::from(black_box(&frame)[4095]))
}

/// Runs `f` on a thread of `STACK` bytes that says its stack is `says`.
fn on_thread<T: Send + 'static>(says: usize, f: impl FnOnce() -> T + Send + 'static) -> T {
    thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            set_thread_stack(says);
            f()
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn depth____within_the_count_and_the_stack____is_entered() {
    let levels = MAX_DEPTH - 1;

    let entered = on_thread(STACK, move || descend(levels));

    assert_eq!(entered.unwrap(), levels);
}

#[test]
fn depth____more_than_the_count____is_an_error() {
    let levels = MAX_DEPTH;

    let entered = on_thread(STACK, move || descend(levels));

    let message = entered.unwrap_err().to_string();
    assert!(
        message.contains(&format!("operators applied more than {MAX_DEPTH} deep")),
        "{message}"
    );
}

#[test]
fn depth____most_of_the_stack_used____is_an_error_before_the_count() {
    // A megabyte of stack said, frames of 4 KB or more: the share is used
    // within a few hundred levels, far below the count in any build.
    let levels = MAX_DEPTH - 1;

    let entered = on_thread(1 << 20, move || descend_wide(levels));

    let message = entered.unwrap_err().to_string();
    assert!(
        message.contains("until most of the stack was used"),
        "{message}"
    );
}

#[test]
fn depth____after_an_error____counts_from_nothing_again() {
    let levels = MAX_DEPTH - 1;

    let (first, second) = on_thread(STACK, move || {
        let first = descend(levels + 1).is_err();
        (first, descend(levels))
    });

    assert!(first);
    assert_eq!(second.unwrap(), levels);
}
