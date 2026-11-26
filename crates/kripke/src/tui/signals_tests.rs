#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use super::{Signals, taken_in};

#[test]
fn taken_in____view_asks_in_time____is_true() {
    let (heard, closed) = (Arc::new(AtomicBool::new(false)), AtomicBool::new(false));
    let asking = Arc::clone(&heard);
    let view = thread::spawn(move || {
        thread::sleep(Duration::from_millis(30));
        asking.store(true, Ordering::Relaxed);
    });

    let got = taken_in(&heard, &closed, Duration::from_secs(5));

    view.join().unwrap();
    assert!(got);
}

#[test]
fn taken_in____view_closed____is_true() {
    let (heard, closed) = (AtomicBool::new(false), AtomicBool::new(true));

    let got = taken_in(&heard, &closed, Duration::from_secs(5));

    assert!(got);
}

#[test]
fn taken_in____view_stuck____is_false_after_the_grace() {
    let (heard, closed) = (AtomicBool::new(false), AtomicBool::new(false));

    let got = taken_in(&heard, &closed, Duration::from_millis(50));

    assert!(!got);
}

#[test]
fn stop_asked____after_a_stop____marks_the_signal_heard() {
    let signals = Signals::default();
    signals.stop.store(true, Ordering::Relaxed);

    let asked = signals.stop_asked();

    assert!(asked);
    assert!(signals.heard.load(Ordering::Relaxed));
}
