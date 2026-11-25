//! Numbers as the terminal view shows them.

use std::time::Duration;

/// A count with thousands separators: `1,234,567`.
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A rate, rounded to a whole count: `14,213,442`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a rate for display, clamped to 0 and u64's range"
)]
pub fn rate(per_minute: f64) -> String {
    count(per_minute.max(0.0).round() as u64)
}

/// Bytes in binary units: `512 B`, `1.5 KiB`, `21.9 GiB`.
#[expect(
    clippy::cast_precision_loss,
    reason = "one decimal shown; exact to 2^53 bytes"
)]
pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut value = n as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// A length of time to the second: `42s`, `4m 05s`, `3h 05m 40s`, and
/// for long ones `2d 03h 10m`.
pub fn duration(d: Duration) -> String {
    let s = d.as_secs();
    let (days, hours, minutes, seconds) = (s / 86_400, s / 3600 % 24, s / 60 % 60, s % 60);
    if days > 0 {
        format!("{days}d {hours:02}h {minutes:02}m")
    } else if hours > 0 {
        format!("{hours}h {minutes:02}m {seconds:02}s")
    } else if minutes > 0 {
        format!("{minutes}m {seconds:02}s")
    } else {
        format!("{seconds}s")
    }
}

/// A large count in words: `950`, `12.3 thousand`, `4.1 million`, `5.8
/// billion`.
#[expect(
    clippy::cast_precision_loss,
    reason = "one decimal shown; exact to 2^53"
)]
pub fn about(n: u64) -> String {
    const SCALES: [(f64, &str); 4] = [
        (1e12, "trillion"),
        (1e9, "billion"),
        (1e6, "million"),
        (1e3, "thousand"),
    ];
    let x = n as f64;
    SCALES.iter().find(|(scale, _)| x >= *scale).map_or_else(
        || n.to_string(),
        |(scale, word)| format!("{:.1} {word}", x / scale),
    )
}

#[cfg(test)]
#[path = "format_tests.rs"]
mod format_tests;
