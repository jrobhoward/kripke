#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;

use super::{Machine, Process, disk_used, parse_meminfo, parse_status};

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
