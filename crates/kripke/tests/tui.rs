//! The terminal view (`-tui`) on a pseudo-terminal, made by util-linux's
//! `script`: the run's log against the plain run's output, the summary
//! after the view, the terminal given back, and SIGTERM. Skipped, saying
//! so, where `script` is not util-linux's.

#![cfg(all(feature = "tui", target_os = "linux"))]
#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// The longest any step of a test waits.
const PATIENCE: Duration = Duration::from_secs(60);
/// The alternate screen, entered and left.
const ENTER: &str = "\x1b[?1049h";
const LEAVE: &str = "\x1b[?1049l";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The arguments that read `spec` with `cfg` from the test models.
fn model_args(spec: &str, cfg: &str) -> Vec<String> {
    let root = repo();
    vec![
        "-xml".to_owned(),
        root.join(format!("crates/kripke-sany/tests/fixtures/{spec}.xml"))
            .display()
            .to_string(),
        "-config".to_owned(),
        root.join(format!("tests/specs/{cfg}.cfg"))
            .display()
            .to_string(),
        root.join(format!("tests/specs/{spec}"))
            .display()
            .to_string(),
    ]
}

/// Whether util-linux's `script` is here; says so when it is not.
fn have_script() -> bool {
    let found = Command::new("script")
        .arg("--version")
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("util-linux"));
    if !found {
        eprintln!("skipped: util-linux's script is not installed");
    }
    found
}

/// kripke on a pseudo-terminal of 100 by 30, its output read as it comes.
struct Pty {
    child: Child,
    stdin: ChildStdin,
    output: Arc<Mutex<Vec<u8>>>,
}

impl Pty {
    fn spawn(args: &[String]) -> Self {
        let quoted: Vec<String> = std::iter::once(env!("CARGO_BIN_EXE_kripke").to_owned())
            .chain(args.iter().cloned())
            .map(|a| format!("'{}'", a.replace('\'', r"'\''")))
            .collect();
        let command = format!("stty cols 100 rows 30; exec {}", quoted.join(" "));
        let mut child = Command::new("script")
            .args(["-qfec", &command, "/dev/null"])
            .env_remove("KRIPKE_TLC_JAR")
            .env_remove("NO_COLOR")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let mut stdout = child.stdout.take().unwrap();
        let output = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&output);
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = stdout.read(&mut buf) {
                if n == 0 {
                    break;
                }
                sink.lock().unwrap().extend_from_slice(&buf[..n]);
            }
        });
        Self {
            child,
            stdin,
            output,
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.output.lock().unwrap()).into_owned()
    }

    /// Waits until the output holds `needle`; false after [`PATIENCE`].
    fn wait_for(&self, needle: &str) -> bool {
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            if self.text().contains(needle) {
                return true;
            }
            thread::sleep(Duration::from_millis(50));
        }
        false
    }

    fn send(&mut self, keys: &str) {
        self.stdin.write_all(keys.as_bytes()).unwrap();
        self.stdin.flush().unwrap();
    }

    /// Waits for kripke to exit: its status and all its output. Kills it
    /// after [`PATIENCE`].
    fn wait(mut self) -> (ExitStatus, String) {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                // The reader may still hold the last bytes.
                thread::sleep(Duration::from_millis(200));
                return (status, self.text());
            }
            if start.elapsed() > PATIENCE {
                let _ = self.child.kill();
                panic!("kripke did not exit:\n{}", self.text());
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

/// The process whose command line is kripke's with `marker` in it.
fn kripke_pid(marker: &str) -> Option<u32> {
    let binary = env!("CARGO_BIN_EXE_kripke");
    fs::read_dir("/proc").ok()?.flatten().find_map(|entry| {
        let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
        let cmdline = fs::read(entry.path().join("cmdline")).ok()?;
        let args: Vec<String> = cmdline
            .split(|&b| b == 0)
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect();
        (args.first().map(String::as_str) == Some(binary) && args.iter().any(|a| a == marker))
            .then_some(pid)
    })
}

/// The text with escape sequences taken out.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            while let Some(&n) = chars.peek() {
                chars.next();
                if n.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// What kripke printed after the view closed.
fn after_view(text: &str) -> String {
    let at = text.rfind(LEAVE).expect("the view never closed");
    plain(&text[at..])
}

/// Output with times masked: timestamps, and the run's length.
fn masked(text: &str) -> String {
    text.lines()
        .map(|line| {
            if line.starts_with("Finished in ") {
                return "Finished in".to_owned();
            }
            let mut out = String::new();
            let chars: Vec<char> = line.chars().collect();
            let mut i = 0;
            while i < chars.len() {
                let stamp: String = chars[i..chars.len().min(i + 19)].iter().collect();
                if is_timestamp(&stamp) {
                    out.push_str("TIME");
                    i += 19;
                } else {
                    out.push(chars[i]);
                    i += 1;
                }
            }
            out
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `2026-11-25 02:04:27`.
fn is_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 19
        && b.iter().enumerate().all(|(i, &c)| match i {
            4 | 7 => c == b'-',
            10 => c == b' ',
            13 | 16 => c == b':',
            _ => c.is_ascii_digit(),
        })
}

fn plain_run(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kripke"))
        .args(args)
        .env_remove("KRIPKE_TLC_JAR")
        .output()
        .unwrap()
}

#[test]
fn tui____violation_on_a_terminal____logs_the_plain_output_and_prints_a_summary() {
    if !have_script() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let meta = dir.path().join("meta");
    let mut args = vec!["-metadir".to_owned(), meta.display().to_string()];
    args.extend(model_args("Counter", "CounterSmall"));
    let expected = plain_run(&args);
    let mut tui_args = vec!["-tui".to_owned()];
    tui_args.extend(args.iter().cloned());

    let mut pty = Pty::spawn(&tui_args);
    assert!(pty.wait_for(" Result "), "no result:\n{}", pty.text());
    pty.send("q");
    let (status, text) = pty.wait();

    assert_eq!(status.code(), Some(12), "{text}");
    assert_eq!(text.matches(ENTER).count(), 1, "{text}");
    assert_eq!(text.matches(LEAVE).count(), 1, "{text}");
    let log = fs::read_to_string(meta.join("kripke.out")).unwrap();
    assert_eq!(
        masked(&log),
        masked(&String::from_utf8_lossy(&expected.stdout)),
        "the log differs from the plain run's output"
    );
    let after = after_view(&text);
    assert!(
        after.contains("Error: Invariant Small is violated."),
        "{after}"
    );
    assert!(
        after.contains("The counterexample has 4 states."),
        "{after}"
    );
    assert!(after.contains("Full output: "), "{after}");
    assert!(!after.contains("State 1:"), "{after}");
}

#[test]
fn tui____liveness_violation____logs_the_plain_output_and_prints_a_summary() {
    if !have_script() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let meta = dir.path().join("meta");
    let mut args = vec!["-metadir".to_owned(), meta.display().to_string()];
    args.extend(model_args("Live", "LiveCycle"));
    let expected = plain_run(&args);
    let mut tui_args = vec!["-tui".to_owned()];
    tui_args.extend(args.iter().cloned());

    let mut pty = Pty::spawn(&tui_args);
    assert!(pty.wait_for(" Result "), "no result:\n{}", pty.text());
    pty.send("q");
    let (status, text) = pty.wait();

    assert_eq!(status.code(), Some(13), "{text}");
    let log = fs::read_to_string(meta.join("kripke.out")).unwrap();
    assert_eq!(
        masked(&log),
        masked(&String::from_utf8_lossy(&expected.stdout)),
        "the log differs from the plain run's output"
    );
    let after = after_view(&text);
    assert!(
        after.contains("Error: Temporal properties were violated."),
        "{after}"
    );
    assert!(after.contains("Full output: "), "{after}");
}

#[test]
fn tui____specification_printing____logs_its_lines_as_the_plain_run_prints_them() {
    if !have_script() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let meta = dir.path().join("meta");
    let mut args = vec![
        "-metadir".to_owned(),
        meta.display().to_string(),
        "-workers".to_owned(),
        "1".to_owned(),
    ];
    args.extend(model_args("Printed", "Printed"));
    let expected = plain_run(&args);
    let mut tui_args = vec!["-tui".to_owned()];
    tui_args.extend(args.iter().cloned());

    let mut pty = Pty::spawn(&tui_args);
    assert!(pty.wait_for(" Result "), "no result:\n{}", pty.text());
    pty.send("q");
    let (status, text) = pty.wait();

    assert_eq!(status.code(), Some(0), "{text}");
    let log = fs::read_to_string(meta.join("kripke.out")).unwrap();
    assert!(log.contains("<<\"x\", 2>>"), "{log}");
    assert_eq!(
        masked(&log),
        masked(&String::from_utf8_lossy(&expected.stdout)),
        "the log differs from the plain run's output"
    );
}

#[test]
fn tui____sigterm_midway____stops_keeps_the_log_written_as_it_went_and_gives_the_terminal_back() {
    if !have_script() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let meta = dir.path().join("meta").display().to_string();
    let mut args = vec![
        "-tui".to_owned(),
        "-deadlock".to_owned(),
        "-checkpoint".to_owned(),
        "0".to_owned(),
        "-metadir".to_owned(),
        meta.clone(),
    ];
    args.extend(model_args("Walk", "WalkWide"));

    let pty = Pty::spawn(&args);
    assert!(
        pty.wait_for(ENTER),
        "the view never opened:\n{}",
        pty.text()
    );
    // Let the search start before stopping it.
    thread::sleep(Duration::from_millis(1500));
    let midway = fs::read_to_string(Path::new(&meta).join("kripke.out")).unwrap();
    let pid = kripke_pid(&meta).expect("kripke's process");
    let killed = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .unwrap();
    let (status, text) = pty.wait();

    assert!(killed.success());
    assert_eq!(status.code(), Some(255), "{text}");
    assert_eq!(text.matches(LEAVE).count(), 1, "{text}");
    let after = after_view(&text);
    assert!(
        after.contains("The search was stopped before it finished."),
        "{after}"
    );
    let log = fs::read_to_string(Path::new(&meta).join("kripke.out")).unwrap();
    assert!(
        log.contains("The search was stopped before it finished."),
        "{log}"
    );
    // Written as the run went: its start was there before it ended.
    assert!(midway.contains("Computing initial states..."), "{midway}");
    assert!(!midway.contains("The search was stopped"), "{midway}");
    assert!(log.starts_with(&midway), "{midway}\n---\n{log}");
}

#[test]
fn tui____sigterm_with_checkpoints_on____writes_one_at_the_stop_and_says_how_to_go_on() {
    if !have_script() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let meta = dir.path().join("meta").display().to_string();
    // Thirty minutes between checkpoints, TLC's default: none is due.
    let mut args = vec![
        "-tui".to_owned(),
        "-deadlock".to_owned(),
        "-checkpoint".to_owned(),
        "30".to_owned(),
        "-metadir".to_owned(),
        meta.clone(),
    ];
    args.extend(model_args("Walk", "WalkWide"));

    let pty = Pty::spawn(&args);
    assert!(
        pty.wait_for(ENTER),
        "the view never opened:\n{}",
        pty.text()
    );
    thread::sleep(Duration::from_millis(1500));
    let pid = kripke_pid(&meta).expect("kripke's process");
    let killed = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .unwrap();
    let (status, text) = pty.wait();

    assert!(killed.success());
    assert_eq!(status.code(), Some(255), "{text}");
    assert!(
        Path::new(&meta).join("checkpoint.json").is_file(),
        "no checkpoint at the stop"
    );
    let hint = format!("Its checkpoint is in {meta}: -recover {meta} goes on from it.");
    let after = after_view(&text);
    assert!(after.contains(&hint), "{after}");
    let log = fs::read_to_string(Path::new(&meta).join("kripke.out")).unwrap();
    assert!(log.contains(&hint), "{log}");

    // The checkpoint is of the stop: what the summary counted is what a
    // recovery starts from (`kripke-check`'s tests recover such a run to
    // the uninterrupted result; this model is too large to finish here).
    let manifest = fs::read_to_string(Path::new(&meta).join("checkpoint.json")).unwrap();
    let distinct = after
        .lines()
        .find_map(|l| {
            let (_, rest) = l.split_once(" states generated, ")?;
            rest.split_once(" distinct states found")
                .map(|(n, _)| n.to_owned())
        })
        .expect("the counts");
    assert!(
        manifest.contains(&format!("\"distinct\": {distinct},")),
        "{distinct} distinct states at the stop:\n{manifest}"
    );
}
