//! `WinVolume` on this machine's Volume Mixer. Reading (peaks, levels) runs wherever there is an output device; the
//! only sound played is a tone into CABLE Input, which nobody hears; the one test that changes a volume changes only
//! its own child's, and runs only with VB-Cable and `MT_TEST_MIXER=1`. Everything else says SKIP on stderr.
#![cfg(windows)]

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use mt_platform::{AppVolume, AudioCapture, AudioOutput, PlatformError, Wasapi, WinVolume};

const CHILD: &str = "MT_MIXER_TONE_CHILD";
const OPT_IN: &str = "MT_TEST_MIXER";

fn skip(test: &str, why: &str) {
    let _ = writeln!(std::io::stderr(), "SKIP {test}: {why}");
}

fn outputs() -> Vec<String> {
    Wasapi.devices().map(|d| d.out).unwrap_or_default()
}

fn has_cable() -> bool {
    outputs().iter().any(|n| n.contains("CABLE Input"))
}

/// Run only as the child of the tests below: plays a 440 Hz tone into CABLE Input for `MT_MIXER_TONE_CHILD` seconds.
#[test]
fn mixer_tone_child() {
    let Some(seconds) = std::env::var(CHILD)
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
    else {
        return;
    };
    let mut out = Wasapi.output(Some("CABLE Input")).expect("CABLE Input");
    let (rate, channels) = (out.rate() as usize, usize::from(out.channels()));
    let tone: Vec<i16> = (0..rate * seconds)
        .flat_map(|i| {
            let s = (6000.0 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / rate as f64).sin())
                as i16;
            std::iter::repeat_n(s, channels)
        })
        .collect();
    println!("PLAYING");
    std::io::stdout().flush().unwrap();
    out.write(&tone).expect("write");
}

// A copy of this test binary under another name: our own program is never turned down, the child must not be it.
fn tone_child(seconds: u32, dir: &std::path::Path) -> (Child, String) {
    let me = std::env::current_exe().unwrap();
    let exe = dir.join("mt-mixer-tone-child.exe");
    std::fs::copy(&me, &exe).expect("copy of the test binary");
    let mut child = Command::new(&exe)
        .args([
            "mixer_tone_child",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, seconds.to_string())
        .stdout(Stdio::piped())
        .spawn()
        .expect("tone child");
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    assert!(
        lines.any(|l| l.is_ok_and(|l| l.contains("PLAYING"))),
        "the child plays"
    );
    // read to the end: a closed pipe would make the child's last lines fail
    thread::spawn(move || lines.for_each(drop));
    (child, "mt-mixer-tone-child.exe".into())
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mt-mixer-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn mixer_reads_from_many_threads() {
    let outs = outputs();
    let Some(device) = outs.first().cloned() else {
        return skip("mixer_reads_from_many_threads", "no output device");
    };
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let device = device.clone();
            thread::spawn(move || {
                let v = WinVolume::new(None);
                for _ in 0..3 {
                    let peaks = v.peaks().expect("peaks");
                    assert!(peaks.values().all(|p| (0.0..=1.0).contains(p)), "{peaks:?}");
                    let levels = v
                        .app_levels(&device, &["ms-teams.exe", "zoom.exe", "chrome.exe"])
                        .expect("levels");
                    assert!(
                        levels.values().all(|l| (0.0..=1.0).contains(l)),
                        "{levels:?}"
                    );
                }
                assert!(!v.pending() && v.level() == 1.0);
            })
        })
        .collect();
    for w in workers {
        w.join().expect("a reader thread");
    }
    assert_eq!(
        WinVolume::new(None).app_levels("No Such Device Orrin", &["zoom.exe"]),
        Err(PlatformError::Failed(
            "không thấy thiết bị phát “No Such Device Orrin”".into()
        ))
    );
}

#[test]
fn peaks_see_a_tone_in_the_cable() {
    if outputs().is_empty() {
        return skip("peaks_see_a_tone_in_the_cable", "no output device");
    }
    if !has_cable() {
        return skip("peaks_see_a_tone_in_the_cable", "VB-Cable not installed");
    }
    let dir = temp_dir("peaks");
    let (mut child, _) = tone_child(3, &dir);
    let pid = child.id();
    let v = WinVolume::new(None);
    let start = Instant::now();
    let mut peak = 0.0;
    while start.elapsed() < Duration::from_secs(2) && peak <= 0.05 {
        peak = v.peaks().expect("peaks").get(&pid).copied().unwrap_or(0.0);
        thread::sleep(Duration::from_millis(100));
    }
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(peak > 0.05, "the child's peak {peak}");
}

#[test]
fn real_mixer_lowers_and_recovers() {
    const TEST: &str = "real_mixer_lowers_and_recovers";
    if std::env::var(OPT_IN).as_deref() != Ok("1") {
        return skip(
            TEST,
            "changes a mixer volume: set MT_TEST_MIXER=1 to run it",
        );
    }
    if !has_cable() {
        return skip(TEST, "VB-Cable not installed");
    }
    let dir = temp_dir("lower");
    let backup = dir.join("volume_restore.json");
    let (child, exe) = tone_child(6, &dir);
    let pid = child.id();
    // whatever fails below, the child's volume is put back from the file and the child ends
    let _cleanup = Cleanup {
        child,
        backup: backup.clone(),
        dir,
    };
    let level = |v: &WinVolume| {
        v.app_levels("CABLE Input", &[exe.as_str()])
            .ok()
            .and_then(|l| l.get(&exe).copied())
    };
    let mut crashed = WinVolume::new(Some(backup.clone()));
    let start = level(&crashed).expect("the child has a session on the cable");
    let lowered = crashed.apply(0.25, &|p| p == pid);
    let after = level(&crashed);
    // drop without restore: a crash; a new instance puts the volume back from the file
    drop(crashed);
    let had_file = backup.exists();
    let mut next = WinVolume::new(Some(backup.clone()));
    let recovered = next.recover();
    let back = level(&next);
    let gone = !backup.exists();
    lowered.expect("apply");
    recovered.expect("recover");
    assert!(
        after.is_some_and(|a| (a - start * 0.25).abs() < 0.01),
        "{after:?} from {start}"
    );
    assert!(had_file, "the restore file existed while lowered");
    assert!(
        back.is_some_and(|b| (b - start).abs() < 0.01),
        "{back:?}, was {start}"
    );
    assert!(gone, "the restore file is deleted once put back");
}

struct Cleanup {
    child: Child,
    backup: PathBuf,
    dir: PathBuf,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = WinVolume::new(Some(self.backup.clone())).recover();
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
