#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;
use std::path::Path;

use super::{Filesystem, Process, disk_used, filesystem, holding, parse_status};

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
fn filesystem____directory_not_made_yet____reads_its_nearest_ancestor() {
    let dir = tempfile::tempdir().unwrap();

    let got = filesystem(&dir.path().join("states").join("24-11-25"));

    let fs = got.unwrap();
    assert!(fs.total > 0 && fs.free <= fs.total);
}

#[test]
fn filesystem____relative_path_not_made_yet____reads_the_current_directory() {
    let path = Path::new("states-not-made-by-any-test").join("24-11-25");

    let got = filesystem(&path);

    assert!(got.is_some());
}

#[test]
fn holding____nested_mount_points____picks_the_longest() {
    let mounts = [
        (Path::new("/"), 100, 10),
        (Path::new("/srv/runs"), 200, 20),
        (Path::new("/srv"), 300, 30),
    ];

    let got = holding(
        Path::new("/srv/runs/states/24-11-25"),
        mounts.iter().copied(),
    );

    assert_eq!(
        got,
        Some(Filesystem {
            total: 200,
            free: 20
        })
    );
}

#[test]
fn holding____no_mount_above_the_path____is_none() {
    let mounts = [(Path::new("/data"), 100, 10)];

    let got = holding(Path::new("/home/x"), mounts.iter().copied());

    assert_eq!(got, None);
}

#[cfg(target_os = "linux")]
#[test]
fn sample____two_busy_threads_between_samples____reads_about_two_cores() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    use super::Sampler;

    let mut sampler = Sampler::new();
    let stop = Arc::new(AtomicBool::new(false));
    // sysinfo computes no CPU use for a process that had used none at the
    // sample before (kripke has, loading the specification).
    let warm = std::time::Instant::now();
    while warm.elapsed() < Duration::from_millis(50) {}

    let first = sampler.sample();
    let spinning: Vec<_> = (0..2)
        .map(|_| {
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                let mut n = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    n = n.wrapping_add(1);
                }
                n
            })
        })
        .collect();
    thread::sleep(Duration::from_millis(1500));
    let second = sampler.sample();
    stop.store(true, Ordering::Relaxed);
    for t in spinning {
        t.join().unwrap();
    }

    assert!(first.cpu.is_none());
    // Percent of one core: two busy threads near 200, less what other
    // work on the machine takes from them.
    let cpu = second.cpu.unwrap();
    assert!((100.0..250.0).contains(&cpu), "{cpu}");
    let process = second.process.unwrap();
    assert!(process.resident > 0 && process.peak >= process.resident);
    let machine = second.machine.unwrap();
    assert!(machine.total > 0 && machine.available <= machine.total);
    assert!(second.load.is_some_and(|l| l >= 0.0));
}
