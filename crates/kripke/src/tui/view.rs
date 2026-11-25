//! Drawing the terminal view.

use std::time::Duration;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Row, Sparkline, Table, Wrap};

use super::app::{App, Ending, Phase};
use super::estimate::Estimate;
use super::format::{about, bytes, count, duration, rate};
use super::history::Span as LevelSpan;
use super::style::Palette;

/// The fewest rows the Levels pane keeps while the search runs.
const LEVELS_LEAST: u16 = 5;
/// The most rows of TLC's messages, which give way first.
const MESSAGES_MOST: u16 = 7;
/// Rows a sparkline takes in the Levels pane, when it has room for it and
/// two rows of the table.
const SPARK_ROWS: u16 = 3;

/// Draws the whole view, `now` after it started. While the search runs,
/// TLC's messages fill the bottom; once it has ended, the result does.
pub fn draw(frame: &mut Frame<'_>, app: &App, now: Duration) {
    let area = frame.area();
    let (states_text, resources_text) = (states_lines(app), resources_lines(app));
    let middle_rows =
        u16::try_from(states_text.len().max(resources_text.len()) + 2).unwrap_or(u16::MAX);
    let (levels_rows, bottom_rows) = match &app.ending {
        None => (
            Constraint::Min(LEVELS_LEAST),
            Constraint::Max(MESSAGES_MOST),
        ),
        Some(ending) => (
            Constraint::Fill(1),
            Constraint::Length(ending_height(ending, area.width)),
        ),
    };
    let [header, middle, levels, bottom, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(middle_rows),
        levels_rows,
        bottom_rows,
        Constraint::Length(1),
    ])
    .areas(area);
    let [states, resources] =
        Layout::horizontal([Constraint::Percentage(45), Constraint::Percentage(55)]).areas(middle);

    frame.render_widget(header_widget(app, now), header);
    frame.render_widget(
        Paragraph::new(states_text).block(Block::bordered().title(" States ")),
        states,
    );
    frame.render_widget(
        Paragraph::new(resources_text).block(Block::bordered().title(" Resources ")),
        resources,
    );
    draw_levels(frame, app, levels);
    match &app.ending {
        None => frame.render_widget(messages_widget(app, bottom.height), bottom),
        Some(ending) => frame.render_widget(ending_widget(ending, app.palette), bottom),
    }
    frame.render_widget(footer_widget(app), footer);
}

/// The result's lines: the verdict in bold, the counts, where the full
/// output went.
fn ending_lines(ending: &Ending, palette: Palette) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = ending
        .summary
        .iter()
        .map(|l| Line::from(l.clone()))
        .collect();
    if let Some(first) = lines.first_mut() {
        *first = first
            .clone()
            .patch_style(palette.ended(ending.ended))
            .bold();
    }
    lines.push(Line::from(ending.log.clone()));
    lines
}

/// Rows the result takes at `width`, its lines wrapped, with the border.
fn ending_height(ending: &Ending, width: u16) -> u16 {
    let inner = usize::from(width.saturating_sub(2).max(1));
    let rows: usize = ending_lines(ending, Palette::new(false))
        .iter()
        .map(|l| l.width().max(1).div_ceil(inner))
        .sum();
    u16::try_from(rows + 2).unwrap_or(u16::MAX)
}

fn ending_widget(ending: &Ending, palette: Palette) -> Paragraph<'static> {
    Paragraph::new(ending_lines(ending, palette))
        .wrap(Wrap { trim: false })
        .block(
            Block::bordered()
                .title(" Result ")
                .border_style(palette.ended(ending.ended)),
        )
}

fn header_widget(app: &App, now: Duration) -> Paragraph<'static> {
    let p = app.palette;
    let (phase, style) = match (app.stopping, app.phase) {
        (true, _) => ("stopping at the next batch".to_owned(), p.warn()),
        (false, Phase::Starting) => ("starting".to_owned(), Style::default()),
        (false, Phase::Checkpointing) => ("writing a checkpoint".to_owned(), p.warn()),
        (false, Phase::CheckingLiveness) => ("checking liveness".to_owned(), p.active()),
        (false, Phase::Finished) => (
            "finished".to_owned(),
            app.ending
                .as_ref()
                .map_or_else(Style::default, |e| p.ended(e.ended)),
        ),
        (false, Phase::Searching) if app.simulation.is_some() => (
            format!(
                "simulating, {} traces",
                count(app.simulation.map_or(0, |s| s.traces))
            ),
            p.active(),
        ),
        (false, Phase::Searching) => (
            app.history.current().map_or_else(
                || "searching".to_owned(),
                |(l, _, _)| format!("searching level {l}"),
            ),
            p.active(),
        ),
    };
    Paragraph::new(Line::from(vec![
        app.title.clone().bold(),
        "  ·  ".into(),
        Span::styled(phase, style),
        format!("  ·  running {}", duration(now)).into(),
    ]))
    .block(Block::bordered().title(format!(" kripke {} ", env!("CARGO_PKG_VERSION"))))
}

/// A label and its value, the labels in one column.
fn field(label: &str, value: String) -> Line<'static> {
    styled_field(label, value, Style::default())
}

/// A label and its value drawn in `style`.
fn styled_field(label: &str, value: String, style: Style) -> Line<'static> {
    Line::from(vec![
        format!("{label:<11}").dim(),
        Span::styled(value, style),
    ])
}

fn states_lines(app: &App) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    // A simulation: its traces, the states they checked, their lengths.
    if let Some(sim) = app.simulation {
        let (mean, _, sd) = sim.lengths;
        lines.push(field("traces", count(sim.traces)));
        lines.push(field("checked", count(sim.checked)));
        lines.push(field("length", format!("mean {mean}, sd {sd}")));
        return lines;
    }
    if let Some(latest) = app.history.latest() {
        let p = latest.progress;
        lines.push(field("level", count(p.level)));
        lines.push(field("distinct", count(p.distinct)));
        lines.push(field("generated", count(p.generated)));
        lines.push(field("queue", count(p.left)));
    } else {
        lines.push(Line::from("no progress report yet".dim()));
    }
    if let Some(pace) = app.history.pace().filter(|_| app.ending.is_none()) {
        lines.push(field(
            "pace",
            format!("{} distinct/min", rate(pace.distinct)),
        ));
        lines.push(field("", format!("{} generated/min", rate(pace.generated))));
    }
    lines
}

/// Memory, disk and CPU, and while the search runs the time left.
fn resources_lines(app: &App) -> Vec<Line<'static>> {
    let p = app.palette;
    let unknown = || "not available".to_owned();
    let mut lines = vec![field(
        "memory",
        app.process.map_or_else(unknown, |m| {
            format!("{} (peak {})", bytes(m.resident), bytes(m.peak))
        }),
    )];
    lines.push(app.machine.map_or_else(
        || field("free", unknown()),
        |m| {
            styled_field(
                "free",
                format!("{} of {}", bytes(m.available), bytes(m.total)),
                p.free(m),
            )
        },
    ));
    if let Some(m) = app.machine.filter(|m| m.swap_used > 0) {
        lines.push(styled_field(
            "swap",
            format!("{} in use", bytes(m.swap_used)),
            p.swap(),
        ));
    }
    lines.push(disk_line(app));
    lines.push(cpu_line(app));
    // No estimate of a simulation: it runs until stopped or `num`.
    if app.ending.is_none() && app.simulation.is_none() {
        let estimate = app.estimate();
        let (left, detail) = estimate_text(&estimate);
        lines.push(Line::default());
        lines.push(styled_field("time left", left, p.estimate(&estimate)));
        lines.push(field("", detail).dim());
    }
    lines
}

/// `169.5 GiB used · 1.2 TiB free`: the run's directory, and what is left
/// on its filesystem.
fn disk_line(app: &App) -> Line<'static> {
    let mut spans = vec![format!("{:<11}", "disk").dim()];
    match (app.disk, app.filesystem) {
        (None, None) => spans.push("not available".into()),
        (used, fs) => {
            spans.push(format!("{} used", used.map_or_else(|| "-".to_owned(), bytes)).into());
            if let Some(fs) = fs {
                spans.push(" · ".into());
                spans.push(Span::styled(
                    format!("{} free", bytes(fs.free)),
                    app.palette.disk_free(fs),
                ));
            }
        }
    }
    Line::from(spans)
}

/// `1,412% of 1,600% · load 15.8`: this process's CPU use against the
/// machine's cores, and the machine's load.
fn cpu_line(app: &App) -> Line<'static> {
    let mut spans = vec![format!("{:<11}", "cpu").dim()];
    let of = count(
        u64::try_from(app.cores)
            .unwrap_or(u64::MAX)
            .saturating_mul(100),
    );
    spans.push(match app.cpu {
        Some(cpu) => format!("{}% of {of}%", rate(cpu)).into(),
        None => format!("-% of {of}%").into(),
    });
    if let Some(load) = app.load {
        spans.push(" · ".into());
        spans.push(Span::styled(
            format!("load {load:.1}"),
            app.palette.load(load, app.cores),
        ));
    }
    Line::from(spans)
}

/// The time left and what it rests on, in words.
pub fn estimate_text(estimate: &Estimate) -> (String, String) {
    match *estimate {
        Estimate::Unknown => (
            "no estimate yet".to_owned(),
            "needs three levels and a minute of pace".to_owned(),
        ),
        Estimate::Growing { ratio } => (
            "no estimate: still growing".to_owned(),
            format!("each level finds {ratio:.2} times the one before"),
        ),
        Estimate::Shrinking {
            ratio,
            to_find,
            left,
        } => (
            format!("{} (an estimate)", duration(left)),
            format!(
                "about {} states to find; levels shrink to {ratio:.2} each",
                about(to_find)
            ),
        ),
    }
}

/// States found per level, a span of several levels spread evenly.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "an average of u64 counts, for a sparkline"
)]
pub fn per_level(spans: &[LevelSpan]) -> Vec<u64> {
    spans
        .iter()
        .flat_map(|s| {
            let each = s.per_level().round() as u64;
            (0..s.levels()).map(move |_| each)
        })
        .collect()
}

fn draw_levels(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let block = Block::bordered().title(" Levels: states found by each, newest first ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    // The table's header and two rows come before the sparkline.
    let spark_rows = if inner.height >= SPARK_ROWS + 3 {
        SPARK_ROWS
    } else {
        0
    };
    let [spark, table] =
        Layout::vertical([Constraint::Length(spark_rows), Constraint::Min(1)]).areas(inner);

    let spans = app.history.spans();
    let data = per_level(&spans);
    let shown = data.len().saturating_sub(usize::from(spark.width));
    frame.render_widget(
        Sparkline::default()
            .data(&data[shown..])
            .style(app.palette.active()),
        spark,
    );

    let mut rows = Vec::new();
    if let Some((level, found, took)) = app.history.current() {
        let queue = app.history.latest().map_or(0, |s| s.progress.left);
        rows.push(
            Row::new(vec![
                format!("{level} (now)"),
                count(found),
                duration(took),
                per_minute(found, took),
                count(queue),
            ])
            .style(Style::default().add_modifier(Modifier::BOLD)),
        );
    }
    rows.extend(spans.iter().rev().map(|s| {
        let level = if s.levels() == 1 {
            s.from.to_string()
        } else {
            format!("{}-{}", s.from, s.to - 1)
        };
        Row::new(vec![
            level,
            count(s.found),
            duration(s.took),
            per_minute(s.found, s.took),
            count(s.queue),
        ])
    }));
    let widths = [
        Constraint::Length(13),
        Constraint::Length(16),
        Constraint::Length(12),
        Constraint::Length(16),
        Constraint::Length(16),
    ];
    let header = Row::new(vec![
        "level",
        "found",
        "took",
        "distinct/min",
        "queue at start",
    ])
    .style(Style::default().add_modifier(Modifier::DIM));
    frame.render_widget(Table::new(rows, widths).header(header), table);
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a rate for display; exact to 2^53 states"
)]
fn per_minute(found: u64, took: Duration) -> String {
    let minutes = took.as_secs_f64() / 60.0;
    if minutes <= 0.0 {
        return "-".to_owned();
    }
    rate(found as f64 / minutes)
}

fn messages_widget(app: &App, height: u16) -> Paragraph<'static> {
    let shown = usize::from(height.saturating_sub(2));
    let skip = app.messages.len().saturating_sub(shown);
    let lines: Vec<Line<'static>> = app
        .messages
        .iter()
        .skip(skip)
        .map(|m| Line::from(m.clone()))
        .collect();
    Paragraph::new(lines).block(Block::bordered().title(" TLC's messages "))
}

fn footer_widget(app: &App) -> Paragraph<'static> {
    let text = if app.phase == Phase::Finished {
        "q or Enter: close the view".to_owned()
    } else if app.stopping {
        "Stopping: the search ends at the next batch, after any checkpoint due there.".to_owned()
    } else if app.stop_pending.is_some() {
        "Press q again to stop the search.".to_owned()
    } else {
        format!(
            "q twice: stop the search  ·  run directory: {}",
            app.run_dir
        )
    };
    Paragraph::new(Line::from(text).dim())
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod view_tests;
