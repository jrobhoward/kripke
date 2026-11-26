//! The terminal view (`-tui`) on a pseudo-terminal, made by `script`
//! (util-linux's, or the BSDs' and macOS's): the run's log against the
//! plain run's output, the summary after the view, the terminal given back,
//! SIGTERM, and the terminal closed under the run. Skipped, saying so, where
//! `script` is neither.

#![cfg(all(feature = "tui", unix))]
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

/// The `script` that makes the pseudo-terminal: its options differ.
#[derive(Clone, Copy)]
enum Script {
    /// util-linux's: `script -qfec 'command' /dev/null`.
    UtilLinux,
    /// The BSDs' and macOS's: `script -qF /dev/null command...`, whose
    /// status is always the command's.
    Bsd,
}

impl Script {
    /// The `script` here, if it is one of the two; says so when it is not.
    fn find() -> Option<Self> {
        let util_linux = Command::new("script")
            .arg("--version")
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("util-linux"));
        let bsd = cfg!(any(
            target_os = "macos",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "dragonfly",
        ));
        let found = if util_linux {
            Some(Self::UtilLinux)
        } else if bsd {
            Some(Self::Bsd)
        } else {
            None
        };
        if found.is_none() {
            eprintln!("skipped: neither util-linux's nor a BSD's script is installed");
        }
        found
    }

    /// The arguments that run the shell command line `command` on a
    /// pseudo-terminal, its output on `script`'s stdout.
    fn args(self, command: &str) -> Vec<String> {
        match self {
            Self::UtilLinux => vec![
                "-qfec".to_owned(),
                command.to_owned(),
                "/dev/null".to_owned(),
            ],
            Self::Bsd => vec![
                "-qF".to_owned(),
                "/dev/null".to_owned(),
                "sh".to_owned(),
                "-c".to_owned(),
                command.to_owned(),
            ],
        }
    }
}

/// What the shell prints before it becomes kripke, with its process id.
const PID: &str = "kripke-pid ";

/// kripke on a pseudo-terminal of 100 by 30, its output read as it comes.
struct Pty {
    child: Child,
    stdin: ChildStdin,
    output: Arc<Mutex<Vec<u8>>>,
}

/// `text` quoted for the shell.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// kripke with `args`, as a shell command line.
fn kripke_command(args: &[String]) -> String {
    std::iter::once(env!("CARGO_BIN_EXE_kripke"))
        .chain(args.iter().map(String::as_str))
        .map(quote)
        .collect::<Vec<_>>()
        .join(" ")
}

impl Pty {
    fn spawn(script: Script, args: &[String]) -> Self {
        // `exec` keeps the shell's process id: `$$` is kripke's.
        let command = format!(
            "stty cols 100 rows 30; echo {PID}$$; exec {}",
            kripke_command(args)
        );
        Self::run(script, &command)
    }

    /// The shell command line `command` on the pseudo-terminal.
    fn run(script: Script, command: &str) -> Self {
        let mut child = Command::new("script")
            .args(script.args(command))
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

    /// kripke's process id, once the shell has printed it.
    fn pid(&self) -> u32 {
        assert!(self.wait_for(PID), "no process id:\n{}", self.text());
        let text = self.text();
        let (_, rest) = text.split_once(PID).unwrap();
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().unwrap()
    }

    /// Kills `script`, closing the terminal's other side under kripke.
    fn close(&mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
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

/// Whether process `pid` has gone within `limit`; killed if it has not, so
/// that a failing test leaves nothing running.
fn gone_within(pid: u32, limit: Duration) -> bool {
    let alive = || {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    let start = Instant::now();
    while start.elapsed() < limit {
        if !alive() {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = Command::new("kill")
        .args(["-KILL", &pid.to_string()])
        .status();
    false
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
    let Some(script) = Script::find() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let meta = dir.path().join("meta");
    let mut args = vec!["-metadir".to_owned(), meta.display().to_string()];
    args.extend(model_args("Counter", "CounterSmall"));
    let expected = plain_run(&args);
    let mut tui_args = vec!["-tui".to_owned()];
    tui_args.extend(args.iter().cloned());

    let mut pty = Pty::spawn(script, &tui_args);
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
    let Some(script) = Script::find() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let meta = dir.path().join("meta");
    let mut args = vec!["-metadir".to_owned(), meta.display().to_string()];
    args.extend(model_args("Live", "LiveCycle"));
    let expected = plain_run(&args);
    let mut tui_args = vec!["-tui".to_owned()];
    tui_args.extend(args.iter().cloned());

    let mut pty = Pty::spawn(script, &tui_args);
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
    let Some(script) = Script::find() else {
        return;
    };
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

    let mut pty = Pty::spawn(script, &tui_args);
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
    let Some(script) = Script::find() else {
        return;
    };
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

    let pty = Pty::spawn(script, &args);
    assert!(
        pty.wait_for(ENTER),
        "the view never opened:\n{}",
        pty.text()
    );
    // Let the search start before stopping it.
    thread::sleep(Duration::from_millis(1500));
    let midway = fs::read_to_string(Path::new(&meta).join("kripke.out")).unwrap();
    let pid = pty.pid();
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
    let Some(script) = Script::find() else {
        return;
    };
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

    let pty = Pty::spawn(script, &args);
    assert!(
        pty.wait_for(ENTER),
        "the view never opened:\n{}",
        pty.text()
    );
    thread::sleep(Duration::from_millis(1500));
    let pid = pty.pid();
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

/// The arguments of a run that the tests stop midway, its log in `meta`.
fn midway_args(meta: &str) -> Vec<String> {
    let mut args = vec![
        "-tui".to_owned(),
        "-deadlock".to_owned(),
        "-checkpoint".to_owned(),
        "0".to_owned(),
        "-metadir".to_owned(),
        meta.to_owned(),
    ];
    args.extend(model_args("Walk", "WalkWide"));
    args
}

#[test]
fn tui____terminal_closed_under_the_run____stops_as_a_stop_does_and_exits() {
    let Some(script) = Script::find() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let meta = dir.path().join("meta").display().to_string();
    let mut pty = Pty::spawn(script, &midway_args(&meta));
    assert!(
        pty.wait_for(ENTER),
        "the view never opened:\n{}",
        pty.text()
    );
    thread::sleep(Duration::from_millis(1500));
    let pid = pty.pid();

    pty.close();
    let gone = gone_within(pid, Duration::from_secs(20));

    assert!(gone, "kripke still ran after its terminal closed");
    let log = fs::read_to_string(Path::new(&meta).join("kripke.out")).unwrap();
    assert!(
        log.contains("The search was stopped before it finished."),
        "{log}"
    );
}

#[test]
fn tui____terminal_closed_without_a_hangup_signal____stops_with_the_stops_status() {
    let Some(script) = Script::find() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let meta = dir.path().join("meta").display().to_string();
    let status = dir.path().join("status");
    // kripke under a shell that outlives the hangup: the session's leader
    // takes SIGHUP, kripke does not, and the shell records its status.
    let inner = format!("echo {PID}$$; exec {}", kripke_command(&midway_args(&meta)));
    let command = format!(
        "stty cols 100 rows 30; trap '' HUP; sh -c {}; echo $? > {}",
        quote(&inner),
        quote(&status.display().to_string())
    );
    let mut pty = Pty::run(script, &command);
    assert!(
        pty.wait_for(ENTER),
        "the view never opened:\n{}",
        pty.text()
    );
    thread::sleep(Duration::from_millis(1500));
    let pid = pty.pid();

    pty.close();
    let gone = gone_within(pid, Duration::from_secs(20));

    assert!(gone, "kripke still ran after its terminal closed");
    let start = Instant::now();
    while !status.is_file() && start.elapsed() < Duration::from_secs(5) {
        thread::sleep(Duration::from_millis(50));
    }
    let code = fs::read_to_string(&status).unwrap();
    assert_eq!(code.trim(), "255");
    let log = fs::read_to_string(Path::new(&meta).join("kripke.out")).unwrap();
    assert!(
        log.contains("The search was stopped before it finished."),
        "{log}"
    );
}
