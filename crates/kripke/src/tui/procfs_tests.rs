#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;
use std::time::Duration;

use super::{
    CpuMeter, Machine, Process, disk_used, filesystem, parse_loadavg, parse_meminfo, parse_stat,
    parse_status,
};

const STATUS: &str = "\
Name:\tkripke
Umask:\t0022
State:\tR (running)
VmPeak:\t25000000 kB
VmSize:\t24000000 kB
VmHWM:\t23780388 kB
VmRSS:\t21436188 kB
Threads:\t17
";

const MEMINFO: &str = "\
MemTotal:       65777444 kB
MemFree:         1234567 kB
MemAvailable:   39188124 kB
Buffers:          123456 kB
SwapTotal:       8388604 kB
SwapFree:        8126460 kB
";

#[test]
fn parse_status____linux_status____gives_resident_and_peak_in_bytes() {
    let got = parse_status(STATUS);

    assert_eq!(
        got,
        Some(Process {
            resident: 21_436_188 * 1024,
            peak: 23_780_388 * 1024,
        })
    );
}

#[test]
fn parse_status____kernel_thread_without_vm_lines____is_none() {
    let text = "Name:\tkthreadd\nState:\tS (sleeping)\n";

    let got = parse_status(text);

    assert_eq!(got, None);
}

#[test]
fn parse_status____name_that_only_starts_alike____is_not_read() {
    let text = "VmRSSx:\t1 kB\nVmRSS:\t2 kB\nVmHWM:\t3 kB\n";

    let got = parse_status(text);

    assert_eq!(
        got,
        Some(Process {
            resident: 2048,
            peak: 3072
        })
    );
}

#[test]
fn parse_status____unit_other_than_kb____is_none() {
    let text = "VmRSS:\t2 MB\nVmHWM:\t3 kB\n";

    let got = parse_status(text);

    assert_eq!(got, None);
}

#[test]
fn parse_meminfo____linux_meminfo____gives_total_and_available() {
    let got = parse_meminfo(MEMINFO);

    assert_eq!(
        got,
        Some(Machine {
            total: 65_777_444 * 1024,
            available: 39_188_124 * 1024,
            swap_used: (8_388_604 - 8_126_460) * 1024,
        })
    );
}

#[test]
fn disk_used____nested_files____adds_their_lengths() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("log.bin"), [0u8; 1000]).unwrap();
    fs::create_dir(dir.path().join("runs")).unwrap();
    fs::write(dir.path().join("runs").join("0.run"), [0u8; 24]).unwrap();

    let got = disk_used(dir.path()).unwrap();

    assert_eq!(got, 1024);
}

#[test]
fn disk_used____missing_directory____is_zero() {
    let dir = tempfile::tempdir().unwrap();

    let got = disk_used(&dir.path().join("not-yet")).unwrap();

    assert_eq!(got, 0);
}

#[test]
fn parse_meminfo____no_swap_lines____counts_no_swap() {
    let text = "MemTotal: 100 kB\nMemAvailable: 50 kB\n";

    let got = parse_meminfo(text).unwrap();

    assert_eq!(got.swap_used, 0);
}

#[test]
fn parse_stat____command_with_spaces_and_parentheses____reads_user_and_system_ticks() {
    let text = "3163973 (kripke (x) y) R 1 2 3 4 5 6 7 8 9 10 4321 1234 0 0 20 0 17 0 100 0 0";

    let got = parse_stat(text);

    assert_eq!(got, Some(4321 + 1234));
}

#[test]
fn parse_stat____truncated____is_none() {
    let text = "1 (kripke) R 1 2 3";

    let got = parse_stat(text);

    assert_eq!(got, None);
}

#[test]
fn parse_loadavg____linux_loadavg____gives_the_last_minute() {
    let got = parse_loadavg("15.82 12.40 9.03 17/1234 3163973\n");

    assert_eq!(got, Some(15.82));
}

#[test]
fn read____ticks_over_two_seconds____gives_percent_of_one_core() {
    let mut meter = CpuMeter::new(100);

    let first = meter.read(Duration::from_secs(10), 5_000);
    let second = meter.read(Duration::from_secs(12), 5_000 + 2 * 1_412);

    assert_eq!(first, None);
    assert!((second.unwrap() - 1_412.0).abs() < 1e-9);
}

#[test]
fn read____no_time_passed____is_none() {
    let mut meter = CpuMeter::new(100);
    meter.read(Duration::from_secs(10), 5_000);

    let got = meter.read(Duration::from_secs(10), 5_100);

    assert_eq!(got, None);
}

#[test]
fn filesystem____directory_not_made_yet____reads_its_nearest_ancestor() {
    let dir = tempfile::tempdir().unwrap();

    let got = filesystem(&dir.path().join("states").join("24-11-25"));

    let fs = got.unwrap();
    assert!(fs.total > 0 && fs.free <= fs.total);
}

#[test]
fn filesystem____relative_path_not_made_yet____reads_the_current_directory() {
    let path = std::path::Path::new("states-not-made-by-any-test").join("24-11-25");

    let got = filesystem(&path);

    assert!(got.is_some());
}

#[cfg(target_os = "linux")]
#[test]
fn readers____on_linux____read_this_process_and_machine() {
    let got = (
        super::process(),
        super::machine(),
        super::cpu_ticks(),
        super::load(),
        super::ticks_per_second(),
    );

    let (process, machine, ticks, load, hz) = got;
    assert!(process.is_some_and(|p| p.resident > 0 && p.peak >= p.resident));
    assert!(machine.is_some_and(|m| m.total > 0 && m.available <= m.total));
    assert!(ticks.is_some());
    assert!(load.is_some_and(|l| l >= 0.0));
    assert!(hz > 0);
}
