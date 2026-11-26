//! Drawing the terminal view.

use std::time::Duration;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Row, Sparkline, Table, Wrap};

use super::app::{App, Ending, Phase};
use super::format::{bytes, count, duration, rate};
use super::history::Span as LevelSpan;
use super::style::Palette;

/// The fewest rows the Levels pane keeps while the search runs.
const LEVELS_LEAST: u16 = 5;
/// The most rows of TLC's messages, which give way first.
const MESSAGES_MOST: u16 = 7;
/// The least time a row of the levels table stands for: quicker levels are
/// put together with older ones, the row's range of levels exact.
const ROW_LEAST: Duration = Duration::from_secs(1);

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
        // The run's length: still going, or what it took once ended (the
        // view then shows the time it ended at).
        format!(
            "  ·  {} {}",
            if app.phase == Phase::Finished {
                "took"
            } else {
                "running"
            },
            duration(now)
        )
        .into(),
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
        // Once the search has ended: the depth it found, the Result pane's,
        // where the last report's level may be many levels behind.
        match app.depth.filter(|_| app.ending.is_some()) {
            Some(depth) => lines.push(field("depth", count(depth))),
            None => lines.push(field("level", count(p.level))),
        }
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

/// The run's memory, CPU and disk, then the machine's: free memory, load
/// and swap, which other processes share.
fn resources_lines(app: &App) -> Vec<Line<'static>> {
    let unknown = || "not available".to_owned();
    let mut lines = vec![
        field(
            "memory",
            app.process.map_or_else(unknown, |m| {
                format!("{} (peak {})", bytes(m.resident), bytes(m.peak))
            }),
        ),
        cpu_line(app),
        disk_line(app),
        machine_line(app),
    ];
    if let Some(m) = app.machine.filter(|m| m.swap_used > 0) {
        lines.push(styled_field(
            "swap",
            format!("{} in use", bytes(m.swap_used)),
            app.palette.swap(),
        ));
    }
    lines
}

/// `42.6 GiB of 62.7 GiB free · load 13.4`: the machine's, whatever else
/// runs on it.
fn machine_line(app: &App) -> Line<'static> {
    let p = app.palette;
    let mut spans = vec![format!("{:<11}", "machine").dim()];
    match app.machine {
        Some(m) => spans.push(Span::styled(
            format!("{} of {} free", bytes(m.available), bytes(m.total)),
            p.free(m),
        )),
        None => spans.push("memory not available".into()),
    }
    if let Some(load) = app.load {
        spans.push(" · ".into());
        spans.push(Span::styled(
            format!("load {load:.1}"),
            p.load(load, app.cores),
        ));
    }
    Line::from(spans)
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

/// `1,412% of 1,600%`: this process's CPU use against the machine's
/// cores.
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
    Line::from(spans)
}

/// The sparkline's columns, oldest first, and how many levels each
/// stands for: the states found per level, one level a column while the
/// levels fit in `width` columns, and otherwise equal ranges of levels,
/// so that the whole search is drawn whatever its depth. A report's
/// states are spread evenly over the levels it covers, and a column's
/// height is the mean over its levels, so that a last column of fewer
/// levels compares with the rest.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "means of u64 counts, for a sparkline; exact to 2^53 states"
)]
pub fn columns(spans: &[LevelSpan], width: usize) -> (Vec<u64>, u64) {
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else {
        return (Vec::new(), 1);
    };
    let levels = last.to.saturating_sub(first.from);
    let width = width.max(1) as u64;
    let each = levels.div_ceil(width).max(1);
    let mut found = vec![0.0f64; levels.div_ceil(each) as usize];
    for s in spans {
        let per_level = s.per_level();
        // The span's levels, counted from the first level drawn.
        let (from, to) = (s.from - first.from, s.to - first.from);
        let mut at = from;
        while at < to {
            let column = at / each;
            let end = to.min((column + 1) * each);
            if let Some(slot) = found.get_mut(column as usize) {
                *slot += per_level * (end - at) as f64;
            }
            at = end;
        }
    }
    let heights = found
        .iter()
        .enumerate()
        .map(|(c, total)| {
            let held = each.min(levels - c as u64 * each);
            (total / held as f64).round() as u64
        })
        .collect();
    (heights, each)
}

/// The Levels pane's title: what the sparkline draws, when there is one
/// (the oldest level at the left, `each` levels a column once the levels
/// outnumber the columns), and the order of the table's rows.
fn levels_title(sparkline: bool, each: u64) -> String {
    let chart = match (sparkline, each) {
        (false, _) => "",
        (true, 1) => "chart oldest first, ",
        (true, _) => &format!("chart oldest first, {} levels a column, ", count(each)),
    };
    format!(" Levels: states found by each ({chart}rows newest first) ")
}

fn draw_levels(frame: &mut Frame<'_>, app: &App, area: Rect) {
    // The pane's inside, before its title is known: the title says how
    // many levels a column of the sparkline holds.
    let inner = Block::bordered().inner(area);
    // The table's header and two rows come before the sparkline.
    let spark_rows = if inner.height >= SPARK_ROWS + 3 {
        SPARK_ROWS
    } else {
        0
    };
    let [spark, table] =
        Layout::vertical([Constraint::Length(spark_rows), Constraint::Min(1)]).areas(inner);

    let spans = app.history.spans();
    let (data, each) = columns(&spans, usize::from(spark.width));
    frame.render_widget(
        Block::bordered().title(levels_title(spark_rows > 0, each)),
        area,
    );
    frame.render_widget(
        Sparkline::default().data(&data).style(app.palette.active()),
        spark,
    );

    let mut rows = Vec::new();
    // The level being expanded; once ended, the level the search stopped
    // in, and none after a search that expanded its last level.
    let current = app.history.current().filter(|&(level, _, _)| {
        app.phase != Phase::Finished || app.depth.is_none_or(|depth| level <= depth)
    });
    if let Some((level, found, took)) = current {
        let queue = app.history.current_queue().unwrap_or(0);
        let label = if app.phase == Phase::Finished {
            level.to_string()
        } else {
            format!("{level} (now)")
        };
        rows.push(
            Row::new(vec![
                label,
                count(found),
                duration(took),
                per_minute(found, took),
                count(queue),
            ])
            .style(Style::default().add_modifier(Modifier::BOLD)),
        );
    }
    rows.extend(app.history.grouped(ROW_LEAST).iter().map(|s| {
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
