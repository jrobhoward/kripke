//! Drawing the terminal view.

use std::time::Duration;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph, Row, Sparkline, Table, Wrap};

use super::app::{App, Ending, Phase};
use super::estimate::Estimate;
use super::format::{about, bytes, count, duration, rate};
use super::history::Span;

/// Draws the whole view, `now` after it started.
pub fn draw(frame: &mut Frame<'_>, app: &App, now: Duration) {
    let [header, middle, levels, messages, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(8),
        Constraint::Min(8),
        Constraint::Length(7),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let [states, resources] =
        Layout::horizontal([Constraint::Percentage(45), Constraint::Percentage(55)]).areas(middle);

    frame.render_widget(header_widget(app, now), header);
    frame.render_widget(states_widget(app), states);
    frame.render_widget(resources_widget(app), resources);
    draw_levels(frame, app, levels);
    frame.render_widget(messages_widget(app, messages.height), messages);
    frame.render_widget(footer_widget(app), footer);
    if let Some(ending) = &app.ending {
        draw_ending(frame, ending);
    }
}

/// The result, in a box over the middle of the view.
fn draw_ending(frame: &mut Frame<'_>, ending: &Ending) {
    let mut lines: Vec<Line<'static>> = ending
        .summary
        .iter()
        .map(|l| Line::from(l.clone()))
        .collect();
    if let Some(first) = lines.first_mut() {
        *first = first.clone().bold();
    }
    lines.push(Line::default());
    lines.push(Line::from(ending.log.clone()));
    lines.push(Line::default());
    lines.push(Line::from("q or Enter: close".dim()));
    let area = frame.area();
    let width = area.width.saturating_sub(4).min(100);
    // Room for the lines once wrapped, and the border.
    let wrapped: usize = lines
        .iter()
        .map(|l| {
            l.width()
                .max(1)
                .div_ceil(usize::from(width.saturating_sub(2).max(1)))
        })
        .sum();
    let height = u16::try_from(wrapped + 2)
        .unwrap_or(u16::MAX)
        .min(area.height);
    let popup = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(Block::bordered().title(" Result ")),
        popup,
    );
}

fn header_widget(app: &App, now: Duration) -> Paragraph<'static> {
    let phase = match (app.stopping, app.phase) {
        (true, _) => "stopping at the next batch".to_owned(),
        (false, Phase::Starting) => "starting".to_owned(),
        (false, Phase::Checkpointing) => "writing a checkpoint".to_owned(),
        (false, Phase::Finished) => "finished".to_owned(),
        (false, Phase::Searching) => app.history.current().map_or_else(
            || "searching".to_owned(),
            |(l, _, _)| format!("searching level {l}"),
        ),
    };
    Paragraph::new(Line::from(vec![
        app.title.clone().bold(),
        format!("  ·  {phase}  ·  running {}", duration(now)).into(),
    ]))
    .block(Block::bordered().title(format!(" kripke {} ", env!("CARGO_PKG_VERSION"))))
}

/// A label and its value, the labels in one column.
fn field(label: &str, value: String) -> Line<'static> {
    Line::from(vec![format!("{label:<11}").dim(), value.into()])
}

fn states_widget(app: &App) -> Paragraph<'static> {
    let mut lines = Vec::new();
    if let Some(latest) = app.history.latest() {
        let p = latest.progress;
        lines.push(field("level", count(p.level)));
        lines.push(field("distinct", count(p.distinct)));
        lines.push(field("generated", count(p.generated)));
        lines.push(field("queue", count(p.left)));
    } else {
        lines.push(Line::from("no progress report yet".dim()));
    }
    if let Some(pace) = app.history.pace() {
        lines.push(field(
            "pace",
            format!("{} distinct/min", rate(pace.distinct)),
        ));
        lines.push(field("", format!("{} generated/min", rate(pace.generated))));
    }
    Paragraph::new(lines).block(Block::bordered().title(" States "))
}

fn resources_widget(app: &App) -> Paragraph<'static> {
    let unknown = || "not available".to_owned();
    let mut lines = vec![
        field(
            "memory",
            app.process.map_or_else(unknown, |p| {
                format!("{} (peak {})", bytes(p.resident), bytes(p.peak))
            }),
        ),
        field(
            "free",
            app.machine.map_or_else(unknown, |m| {
                format!("{} of {}", bytes(m.available), bytes(m.total))
            }),
        ),
        field(
            "disk",
            app.disk
                .map_or_else(unknown, |d| format!("{} in {}", bytes(d), app.run_dir)),
        ),
        Line::default(),
    ];
    let (left, detail) = estimate_text(&app.estimate());
    lines.push(field("time left", left));
    lines.push(field("", detail).dim());
    Paragraph::new(lines).block(Block::bordered().title(" Resources "))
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
pub fn per_level(spans: &[Span]) -> Vec<u64> {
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
    let [spark, table] = Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).areas(inner);

    let spans = app.history.spans();
    let data = per_level(&spans);
    let shown = data.len().saturating_sub(usize::from(spark.width));
    frame.render_widget(Sparkline::default().data(&data[shown..]), spark);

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
        "q twice: stop the search".to_owned()
    };
    Paragraph::new(Line::from(text).dim())
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod view_tests;
