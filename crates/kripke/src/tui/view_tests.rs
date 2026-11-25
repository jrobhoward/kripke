#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::time::Duration;

use kripke_check::{Event, Progress};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::{draw, estimate_text, per_level};
use crate::tui::app::{App, Ending};
use crate::tui::estimate::Estimate;
use crate::tui::history::Span;
use crate::tui::procfs::Process;

/// The view drawn on a terminal of `width` by `height`, as text.
fn screen(app: &App, now: Duration, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| draw(f, app, now)).unwrap();
    let buffer = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            text.push_str(buffer[(x, y)].symbol());
        }
        text.push('\n');
    }
    text
}

fn running_app() -> App {
    let mut app = App::new(
        "DrFailover.tla, DrF_Off1.cfg, 16 workers".to_owned(),
        "states/24-11-24".to_owned(),
    );
    app.on_event(&Event::InitialStates(3), Duration::ZERO);
    for (s, level, distinct, left) in [
        (10, 1, 100, 90),
        (20, 2, 1_000, 800),
        (30, 3, 9_000, 7_000),
        (75, 4, 60_000, 50_000),
    ] {
        app.on_event(
            &Event::Progress(Progress {
                level,
                generated: distinct * 2,
                distinct,
                left,
            }),
            Duration::from_secs(s),
        );
    }
    app.process = Some(Process {
        resident: 3 << 30,
        peak: 4 << 30,
    });
    app.on_message("Checkpointing of run states/24-11-24".to_owned());
    app
}

#[test]
fn draw____running_search____shows_counts_levels_and_memory() {
    let app = running_app();

    let got = screen(&app, Duration::from_secs(80), 110, 36);

    assert!(
        got.contains("DrFailover.tla, DrF_Off1.cfg, 16 workers"),
        "{got}"
    );
    assert!(got.contains("searching level 4"), "{got}");
    assert!(got.contains("running 1m 20s"), "{got}");
    assert!(got.contains("60,000"), "{got}");
    assert!(got.contains("3.0 GiB (peak 4.0 GiB)"), "{got}");
    assert!(got.contains("4 (now)"), "{got}");
    assert!(got.contains("8,000"), "{got}");
    assert!(
        got.contains("Checkpointing of run states/24-11-24"),
        "{got}"
    );
    assert!(got.contains("no estimate: still growing"), "{got}");
}

#[test]
fn draw____small_terminal____does_not_panic() {
    let app = running_app();

    let got = screen(&app, Duration::from_secs(80), 20, 5);

    assert_eq!(got.lines().count(), 5);
}

#[test]
fn draw____stop_key_pressed____asks_for_a_second() {
    let mut app = running_app();
    app.on_stop_key(Duration::from_secs(80));

    let got = screen(&app, Duration::from_secs(80), 110, 36);

    assert!(got.contains("Press q again to stop the search."), "{got}");
}

#[test]
fn estimate_text____shrinking____gives_the_time_and_states_left() {
    let estimate = Estimate::Shrinking {
        ratio: 0.97,
        to_find: 1_234_000_000,
        left: Duration::from_secs(3 * 3600 + 58 * 60),
    };

    let (left, detail) = estimate_text(&estimate);

    assert_eq!(left, "3h 58m 00s (an estimate)");
    assert_eq!(
        detail,
        "about 1.2 billion states to find; levels shrink to 0.97 each"
    );
}

#[test]
fn per_level____span_of_several_levels____spreads_its_states() {
    let spans = [
        Span {
            from: 1,
            to: 2,
            found: 5,
            took: Duration::from_secs(1),
            queue: 0,
        },
        Span {
            from: 2,
            to: 5,
            found: 30,
            took: Duration::from_secs(1),
            queue: 0,
        },
    ];

    let got = per_level(&spans);

    assert_eq!(got, [5, 10, 10, 10]);
}

#[test]
fn draw____finished____shows_the_result_over_the_view() {
    let mut app = running_app();
    app.finish(Ending {
        summary: vec![
            "Error: Invariant NoFailback is violated.".to_owned(),
            "The counterexample has 40 states.".to_owned(),
            "2770378 states generated, 1849568 distinct states found, 281965 states left on queue."
                .to_owned(),
        ],
        log: "Full output: states/24-11-24/kripke.out".to_owned(),
    });

    let got = screen(&app, Duration::from_secs(80), 110, 36);

    assert!(got.contains(" Result "), "{got}");
    assert!(
        got.contains("Error: Invariant NoFailback is violated."),
        "{got}"
    );
    assert!(got.contains("The counterexample has 40 states."), "{got}");
    assert!(
        got.contains("Full output: states/24-11-24/kripke.out"),
        "{got}"
    );
    assert!(got.contains("finished"), "{got}");
}

#[test]
fn draw____finished_on_a_tiny_terminal____does_not_panic() {
    let mut app = running_app();
    app.finish(Ending {
        summary: vec!["Model checking completed. No error has been found.".to_owned(); 5],
        log: "Full output: states/x/kripke.out".to_owned(),
    });

    let got = screen(&app, Duration::from_secs(80), 3, 2);

    assert_eq!(got.lines().count(), 2);
}
