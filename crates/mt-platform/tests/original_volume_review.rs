//! Review round 1 of `OriginalVolume`: a pass refused because the restore file cannot be written changes nothing it
//! reports or keeps, and `FakeMixer` leaves the system sounds (pid 0) out as Windows does. Restore files go to a fresh
//! folder under the system temp folder.

use std::path::PathBuf;

use mt_platform::fake::FakeMixer;
use mt_platform::{AppVolume, Mixer, OriginalVolume, raise_own};

const ME: u32 = 7;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir =
            std::env::temp_dir().join(format!("mt-volume-review-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-6)
}

#[test]
fn a_refused_pass_keeps_the_level_and_every_lowered_program() {
    let dir = Dir::new("refused");
    let path = dir.0.join("volume_restore.json");
    let m = FakeMixer::new(ME, "mt-app.exe");
    // Teams' WebView2 (matched) and Outlook's (same exe, not matched)
    m.start(301, "msedgewebview2.exe");
    m.start(302, "msedgewebview2.exe");
    let mut ov = OriginalVolume::new(m.clone(), Some(path.clone()));
    ov.apply(0.3, &|p| p == 301).unwrap();
    assert!(close(m.volume(301), 0.3) && close(Some(ov.level()), 0.3));
    let before = std::fs::read_to_string(&path).unwrap();

    std::fs::create_dir(dir.0.join("volume_restore.json.tmp")).unwrap();
    assert!(ov.apply(0.5, &|p| p == 301).is_err());
    assert!(
        close(Some(ov.level()), 0.3),
        "the level of the pass that was refused: {}",
        ov.level()
    );
    assert!(close(m.volume(301), 0.3));
    assert!(ov.pending(), "the program still lowered stays listed");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        before,
        "and stays in the file"
    );
    ov.restore().unwrap();
    assert_eq!((m.volume(301), m.volume(302)), (Some(1.0), Some(1.0)));
    assert!(!ov.pending());

    // refused from the first pass: still nothing lowered
    let blocked = dir.0.join("a-file");
    std::fs::write(&blocked, "x").unwrap();
    let mut first = OriginalVolume::new(m.clone(), Some(blocked.join("volume_restore.json")));
    assert!(first.apply(0.3, &|_| true).is_err());
    assert_eq!(first.level(), 1.0);
    assert!(!first.pending());
}

#[test]
fn a_pass_writes_every_program_it_lowers_before_the_first_change() {
    let dir = Dir::new("one-write");
    let path = dir.0.join("volume_restore.json");
    let m = FakeMixer::new(ME, "mt-app.exe");
    m.start(101, "ms-teams.exe");
    m.start(201, "zoom.exe");
    m.start(301, "slack.exe");
    m.watch(&path);
    let mut ov = OriginalVolume::new(m.clone(), Some(path.clone()));
    ov.apply(0.3, &|_| true).unwrap();
    ov.apply(0.5, &|_| true).unwrap();
    let sets = m.sets();
    assert_eq!(sets.len(), 6, "{sets:?}");
    for (pass, s) in sets.iter().enumerate() {
        let file = s.file.as_deref().unwrap_or_default();
        let want = if pass < 3 { "0.3" } else { "0.5" };
        for exe in ["ms-teams.exe", "zoom.exe", "slack.exe"] {
            assert!(
                file.contains(exe) && file.matches(want).count() >= 3,
                "{exe} at {want} not in the file when {} was set: {file}",
                s.exe
            );
        }
    }
}

#[test]
fn fake_mixer_leaves_the_system_sounds_out() {
    let m = FakeMixer::new(0, "mt-app.exe");
    m.start(0, "mt-app.exe");
    m.set(0, 0.5);
    m.set_peak(0, 0.8);
    m.start(103, "ms-teams.exe");
    assert_eq!(raise_own(&m).unwrap(), None, "pid 0 is not ours to raise");
    assert_eq!(m.volume(0), Some(0.5));
    assert!(!m.peaks().unwrap().contains_key(&0));
    let mut seen = Vec::new();
    m.sessions(None, &mut |pid, _| seen.push(pid)).unwrap();
    assert_eq!(seen, vec![103]);
}
