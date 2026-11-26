#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::time::Duration;

use kripke_check::{Event, Progress, SimProgress};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Color;

use super::{columns, draw};
use crate::run::Ended;
use crate::tui::app::{App, Ending};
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

/// The foreground color where `text` starts on screen.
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
    assert!(!got.contains("time left"), "{got}");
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

fn span(from: u64, to: u64, found: u64) -> Span {
    Span {
        from,
        to,
        found,
        took: Duration::from_secs(1),
        queue: 0,
    }
}

#[test]
fn columns____levels_that_fit____are_a_column_each_with_a_reports_states_spread() {
    let spans = [span(1, 2, 5), span(2, 5, 30)];

    let got = columns(&spans, 10);

    assert_eq!(got, (vec![5, 10, 10, 10], 1));
    assert_eq!(columns(&spans, 4), (vec![5, 10, 10, 10], 1));
}

#[test]
fn columns____more_levels_than_columns____cover_the_whole_search_in_equal_ranges() {
    // Twelve levels: 10 states a level, then 40, then 100.
    let spans = [span(1, 5, 40), span(5, 9, 160), span(9, 13, 400)];

    let (heights, each) = columns(&spans, 6);

    assert_eq!(each, 2);
    assert_eq!(heights, [10, 10, 40, 40, 100, 100]);
}

#[test]
fn columns____ranges_across_reports_and_a_short_last_one____are_means_over_their_levels() {
    // Seven levels in three columns of three: 10, 10, 10 | 10, 70, 70 | 70.
    let spans = [span(1, 5, 40), span(5, 8, 210)];

    let (heights, each) = columns(&spans, 3);

    assert_eq!(each, 3);
    assert_eq!(heights, [10, 50, 70]);
}

#[test]
fn columns____a_search_of_many_narrow_levels____shows_its_shape_not_its_last_report() {
    // 16,384 levels in reports of 512, the states a level rising and
    // falling: what one column a level drew as a solid block.
    let spans: Vec<Span> = (0..32u64)
        .map(|i| {
            let per_level = if i < 16 { i + 1 } else { 32 - i };
            span(1 + i * 512, 1 + (i + 1) * 512, per_level * 512)
        })
        .collect();

    let (heights, each) = columns(&spans, 133);

    assert_eq!(each, 124);
    assert_eq!(heights.len(), 133);
    assert_eq!(heights.first(), Some(&1));
    assert_eq!(heights.iter().max(), Some(&16));
    assert_eq!(heights.last(), Some(&1));
    // The states are all there: each column's mean times its levels.
    let total: u64 = heights
        .iter()
        .enumerate()
        .map(|(c, h)| h * each.min(16_384 - c as u64 * each))
        .sum();
    let found: u64 = spans.iter().map(|s| s.found).sum();
    assert!(
        total.abs_diff(found) < found / 50,
        "{total} against {found}"
    );
}

#[test]
fn columns____no_levels_finished____is_empty() {
    assert_eq!(columns(&[], 80), (Vec::new(), 1));
    assert_eq!(columns(&[span(1, 3, 8)], 0), (vec![4], 2));
}

/// A view of a search of many narrow levels, as the Towers of Hanoi's:
/// a report a second, each some hundreds of levels on, the states a level
/// rising and then falling.
fn deep_app() -> App {
    let mut app = App::new(
        "HanoiPuzzle.tla, HanoiPuzzle.cfg, 16 workers".to_owned(),
        "states/24-11-24".to_owned(),
        Palette::new(true),
    );
    let (mut level, mut distinct) = (1, 1);
    for second in 0..32u64 {
        let per_level = if second < 16 { second + 1 } else { 32 - second };
        app.on_event(
            &Event::Progress(Progress {
                level,
                generated: distinct * 3,
                distinct,
                left: 100,
            }),
            Duration::from_secs(second),
        );
        level += 512;
        distinct += per_level * 512;
    }
    app
}

#[test]
fn draw____search_of_many_levels____draws_the_whole_search_and_says_a_columns_levels() {
    let app = deep_app();

    let got = screen(&app, Duration::from_secs(32), 110, 36);

    // 15,872 levels finished in 108 columns: 147 levels a column.
    assert!(
        got.contains("Levels: states found by each (chart oldest first, 147 levels a column, rows newest first)"),
        "{got}"
    );
    // The first of the chart's three rows: empty at both ends, where a
    // level has few states, and full in the middle, where it has most.
    let top = got
        .lines()
        .skip_while(|l| !l.contains("Levels: states found"))
        .nth(1)
        .unwrap();
    let cells: Vec<char> = top.chars().collect();
    assert_eq!(cells[1], ' ', "{got}");
    assert_eq!(cells[108], ' ', "{got}");
    assert_eq!(cells[54], '█', "{got}");
}

#[test]
fn draw____search_of_few_levels____has_a_column_a_level() {
    let app = running_app();

    let got = screen(&app, Duration::from_secs(80), 110, 36);

    assert!(
        got.contains("Levels: states found by each (chart oldest first, rows newest first)"),
        "{got}"
    );
}

#[test]
fn draw____no_room_for_the_chart____titles_the_table_alone() {
    let app = running_app();

    let got = screen(&app, Duration::from_secs(80), 80, 24);

    assert!(
        got.contains("Levels: states found by each (rows newest first)"),
        "{got}"
    );
}

#[test]
fn draw____finished____shows_the_depth_found_not_the_last_reports_level() {
    let app = finished_app();

    let got = screen(&app, Duration::from_secs(80), 110, 36);

    assert!(got.contains("depth      5"), "{got}");
    assert!(!got.contains("level      4"), "{got}");
    // While it runs, the level being expanded.
    let running = screen(&running_app(), Duration::from_secs(80), 110, 36);
    assert!(running.contains("level      4"), "{running}");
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
    assert!(got.contains("took 1m 20s"), "{got}");
    assert!(!got.contains("running"), "{got}");
    // The final counts, not the last report's, and no pace.
    assert!(got.contains("65,000"), "{got}");
    assert!(!got.contains("generated/min"), "{got}");
    assert!(!got.contains("time left"), "{got}");
    // The levels table stays readable above the result.
    // The level the search stopped in, with its states, not "(now)".
    assert!(row("5,000").unwrap() < row(" Result ").unwrap(), "{got}");
    assert!(!got.contains("(now)"), "{got}");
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
    assert!(text.contains("cpu        1,412% of 1,600%"), "{text}");
    // The machine's, on a line of its own.
    assert!(
        text.contains("machine    40.0 GiB of 64.0 GiB free · load 17.2"),
        "{text}"
    );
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

/// A run of three levels reported done, one a second, ended `ended` with
/// the depth `depth`.
fn levelled_app(levels: u64, depth: u64, ended: Ended) -> App {
    let mut app = App::new(
        "Walk.tla, Walk.cfg, 4 workers".to_owned(),
        "states/x".to_owned(),
        Palette::new(true),
    );
    app.on_event(
        &Event::InitialStates {
            generated: 1,
            distinct: 1,
        },
        Duration::ZERO,
    );
    let mut distinct = 1;
    for level in 1..=levels {
        distinct += 10 * level;
        let done = Progress {
            level,
            generated: distinct * 2,
            distinct,
            left: 10 * level,
        };
        app.on_event(&Event::LevelDone(done), Duration::from_secs(level));
    }
    app.finish(
        Ending {
            summary: vec!["Model checking completed. No error has been found.".to_owned()],
            log: "Full output: states/x/kripke.out".to_owned(),
            ended,
        },
        Some(Progress {
            level: depth,
            generated: distinct * 2,
            distinct,
            left: 0,
        }),
        Duration::from_secs(levels),
    );
    app
}

#[test]
fn draw____levels_reported_done____shows_each_level_and_its_queue() {
    let app = levelled_app(3, 3, Ended::Passed);

    let got = screen(&app, Duration::from_secs(3), 110, 36);

    // Each level a row: its states, time, pace and the queue at its start.
    let fields = |l: &str| -> Vec<String> {
        l.trim_matches('│')
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    };
    let rows: Vec<Vec<String>> = got.lines().map(fields).collect();
    for want in [
        ["3", "30", "1s", "1,800", "20"],
        ["2", "20", "1s", "1,200", "10"],
        ["1", "10", "1s", "600", "1"],
    ] {
        assert!(rows.iter().any(|r| r == &want), "{want:?}\n{got}");
    }
    // After the last level, no row for one past the depth.
    assert!(!got.contains("(now)"), "{got}");
    assert!(
        !got.lines()
            .any(|l| l.trim_start_matches('│').starts_with('4')),
        "{got}"
    );
}
