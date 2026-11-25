#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::time::Duration;

use kripke_check::{Event, Progress, SimProgress};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Color;

use super::{draw, estimate_text, per_level};
use crate::run::Ended;
use crate::tui::app::{App, Ending};
use crate::tui::estimate::Estimate;
use crate::tui::history::Span;
use crate::tui::style::Palette;
use crate::tui::system::{Filesystem, Machine, Process};

/// The view drawn on a terminal of `width` by `height`, as its buffer.
fn buffer(app: &App, width: u16, height: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|f| draw(f, app, Duration::from_secs(80)))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The foreground colour where `text` starts on screen.
fn colour_of(buffer: &Buffer, text: &str) -> Option<Color> {
    for y in 0..buffer.area.height {
        let row: String = (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol().to_owned())
            .collect();
        if let Some(i) = row.find(text) {
            let x = u16::try_from(row[..i].chars().count()).unwrap();
            return Some(buffer[(x, y)].fg);
        }
    }
    None
}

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
        Palette::new(true),
    );
    app.on_event(
        &Event::InitialStates {
            generated: 3,
            distinct: 3,
        },
        Duration::ZERO,
    );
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

/// `running_app` once its search has ended with a violation, the last
/// counts newer than the last report.
fn finished_app() -> App {
    let mut app = running_app();
    app.finish(
        Ending {
            summary: vec![
                "Error: Invariant NoFailback is violated.".to_owned(),
                "The counterexample has 40 states.".to_owned(),
                "130000 states generated, 65000 distinct states found, 51000 states left on queue."
                    .to_owned(),
                "The depth of the complete state graph search is 5.".to_owned(),
                "Finished in 01m 20s at (2026-11-25 02:04:27)".to_owned(),
            ],
            log: "Full output: states/24-11-24/kripke.out".to_owned(),
            ended: Ended::Violated,
        },
        Some(Progress {
            level: 5,
            generated: 130_000,
            distinct: 65_000,
            left: 51_000,
        }),
        Duration::from_secs(80),
    );
    app
}

#[test]
fn draw____finished_on_80_by_24____shows_the_result_below_the_levels() {
    let app = finished_app();

    let got = screen(&app, Duration::from_secs(80), 80, 24);

    let row = |text: &str| got.lines().position(|l| l.contains(text));
    assert!(
        got.contains("Error: Invariant NoFailback is violated."),
        "{got}"
    );
    assert!(
        got.contains("Full output: states/24-11-24/kripke.out"),
        "{got}"
    );
    assert!(got.contains("q or Enter: close the view"), "{got}");
    assert!(got.contains("finished"), "{got}");
    // The final counts, not the last report's, and no pace or estimate.
    assert!(got.contains("65,000"), "{got}");
    assert!(!got.contains("generated/min"), "{got}");
    assert!(!got.contains("time left"), "{got}");
    // The levels table stays readable above the result.
    assert!(row("4 (now)").unwrap() < row(" Result ").unwrap(), "{got}");
    assert!(row("51,000           45s").is_some(), "{got}");
}

#[test]
fn draw____running_on_80_by_24____keeps_five_rows_of_levels() {
    let app = running_app();

    let got = screen(&app, Duration::from_secs(80), 80, 24);

    let row = |text: &str| got.lines().position(|l| l.contains(text)).unwrap();
    assert!(row(" TLC's messages ") - row(" Levels") >= 5, "{got}");
    assert!(
        got.contains("Checkpointing of run states/24-11-24"),
        "{got}"
    );
}

#[test]
fn draw____finished_on_a_tiny_terminal____does_not_panic() {
    let app = finished_app();

    let got = screen(&app, Duration::from_secs(80), 3, 2);

    assert_eq!(got.lines().count(), 2);
}

#[test]
fn draw____violation____colours_the_verdict_and_border_red() {
    let app = finished_app();

    let got = buffer(&app, 80, 24);

    assert_eq!(
        colour_of(&got, "Error: Invariant NoFailback is violated."),
        Some(Color::Red)
    );
    assert_eq!(colour_of(&got, "┌ Result"), Some(Color::Red));
    assert_eq!(colour_of(&got, "finished"), Some(Color::Red));
    assert_eq!(colour_of(&got, "65,000"), Some(Color::Reset));
}

#[test]
fn draw____searching____colours_the_state_cyan() {
    let app = running_app();

    let got = buffer(&app, 110, 36);

    assert_eq!(colour_of(&got, "searching level 4"), Some(Color::Cyan));
    assert_eq!(
        colour_of(&got, "no estimate: still growing"),
        Some(Color::Yellow)
    );
}

#[test]
fn draw____without_colour____uses_no_colour_anywhere() {
    let mut app = finished_app();
    app.palette = Palette::new(false);

    let got = buffer(&app, 80, 24);

    assert!(got.content().iter().all(|c| c.fg == Color::Reset));
}

/// `running_app` with every resource read: 16 cores, a load above them,
/// swap in use, a filesystem nearly full.
fn measured_app() -> App {
    let mut app = running_app();
    app.cores = 16;
    app.cpu = Some(1_412.4);
    app.load = Some(17.25);
    app.machine = Some(Machine {
        total: 64 << 30,
        available: 40 << 30,
        swap_used: 1 << 30,
    });
    app.disk = Some(169 << 30);
    app.filesystem = Some(Filesystem {
        total: 1000 << 30,
        free: 40 << 30,
    });
    app
}

#[test]
fn draw____every_resource_read____shows_disk_cpu_load_and_swap() {
    let app = measured_app();

    let got = buffer(&app, 110, 36);
    let text = screen(&app, Duration::from_secs(80), 110, 36);

    assert!(text.contains("169.0 GiB used · 40.0 GiB free"), "{text}");
    assert!(text.contains("1,412% of 1,600% · load 17.2"), "{text}");
    assert!(text.contains("1.0 GiB in use"), "{text}");
    assert!(text.contains("run directory: states/24-11-24"), "{text}");
    assert_eq!(colour_of(&got, "40.0 GiB free"), Some(Color::Red));
    assert_eq!(colour_of(&got, "load 17.2"), Some(Color::Yellow));
    assert_eq!(colour_of(&got, "1.0 GiB in use"), Some(Color::Yellow));
}

#[test]
fn draw____no_swap_in_use____leaves_out_the_swap_line() {
    let mut app = measured_app();
    app.machine = app.machine.map(|m| Machine { swap_used: 0, ..m });

    let got = screen(&app, Duration::from_secs(80), 110, 36);

    assert!(!got.contains("swap"), "{got}");
}

#[test]
fn draw____running_simulation____shows_traces_not_levels() {
    let mut app = App::new(
        "Counter.tla, Counter.cfg, 4 workers".to_owned(),
        "states/x".to_owned(),
        Palette::new(true),
    );
    app.on_event(&Event::ComputedInitialStates(1), Duration::ZERO);
    app.on_event(
        &Event::SimulationProgress(SimProgress {
            checked: 12_345,
            traces: 678,
            lengths: (18, 4, 2),
        }),
        Duration::from_secs(5),
    );

    let got = screen(&app, Duration::from_secs(6), 110, 36);

    assert!(got.contains("simulating, 678 traces"), "{got}");
    assert!(got.contains("12,345"), "{got}");
    assert!(got.contains("mean 18, sd 2"), "{got}");
    assert!(!got.contains("time left"), "{got}");
}
