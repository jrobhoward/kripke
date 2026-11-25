#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use ratatui::style::{Color, Style};

use super::Palette;
use crate::run::Ended;
use crate::tui::estimate::Estimate;
use crate::tui::system::{Filesystem, Machine};

fn machine(available: u64) -> Machine {
    Machine {
        total: 100,
        available,
        swap_used: 0,
    }
}

#[test]
fn ended____each_kind____has_its_colour() {
    let p = Palette::new(true);

    let got = [
        Ended::Passed,
        Ended::Violated,
        Ended::Stopped,
        Ended::Failed,
    ]
    .map(|e| p.ended(e).fg);

    assert_eq!(
        got,
        [
            Some(Color::Green),
            Some(Color::Red),
            Some(Color::Yellow),
            Some(Color::Red)
        ]
    );
}

#[test]
fn free____by_share_of_the_machine____plain_then_warn_then_bad() {
    let p = Palette::new(true);

    let got = [
        machine(50),
        machine(20),
        machine(19),
        machine(10),
        machine(9),
    ]
    .map(|m| p.free(m).fg);

    assert_eq!(
        got,
        [
            None,
            None,
            Some(Color::Yellow),
            Some(Color::Yellow),
            Some(Color::Red)
        ]
    );
}

#[test]
fn free____machine_of_no_memory____is_plain() {
    let p = Palette::new(true);

    let got = p.free(Machine {
        total: 0,
        available: 0,
        swap_used: 0,
    });

    assert_eq!(got, Style::default());
}

#[test]
fn estimate____growing_and_shrinking____warn_and_good() {
    let p = Palette::new(true);

    let got = [
        p.estimate(&Estimate::Unknown).fg,
        p.estimate(&Estimate::Growing { ratio: 1.2 }).fg,
        p.estimate(&Estimate::Shrinking {
            ratio: 0.8,
            to_find: 1,
            left: std::time::Duration::ZERO,
        })
        .fg,
    ];

    assert_eq!(got, [None, Some(Color::Yellow), Some(Color::Green)]);
}

#[test]
fn palette____without_colour____draws_everything_plain() {
    let p = Palette::new(false);

    let got = [
        p.active(),
        p.warn(),
        p.good(),
        p.bad(),
        p.ended(Ended::Violated),
        p.free(machine(1)),
    ];

    assert!(got.iter().all(|s| *s == Style::default()));
}

#[test]
fn disk_free____by_share_of_the_filesystem____plain_then_warn_then_bad() {
    let p = Palette::new(true);
    let fs = |free| Filesystem { total: 1000, free };

    let got = [fs(100), fs(99), fs(50), fs(49)].map(|f| p.disk_free(f).fg);

    assert_eq!(
        got,
        [
            None,
            Some(Color::Yellow),
            Some(Color::Yellow),
            Some(Color::Red)
        ]
    );
}

#[test]
fn load____above_the_cores____warns() {
    let p = Palette::new(true);

    let got = [p.load(16.0, 16).fg, p.load(16.5, 16).fg];

    assert_eq!(got, [None, Some(Color::Yellow)]);
}
