//! Parity tier 1: `OriginalVolume` on `FakeMixer` against what `mt/volume.py` did on the same Windows-like mixer,
//! recorded in `tests/golden/volume.json`: every volume, `pending()` and the restore file after each step. Before
//! each `recover` the file is the one Python wrote, so Rust is shown to read Python's files as well as to write
//! the same ones. Restore files go to a fresh folder under the system temp folder.

use std::path::PathBuf;

use mt_core::pyjson::{self, Json};
use mt_platform::fake::FakeMixer;
use mt_platform::{AppVolume, OriginalVolume};

const ME: u32 = 1;

fn golden() -> Json {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/volume.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/volume.json is missing: run python tests/golden_test.py --write volume <baseline label>",
    );
    pyjson::loads(&raw).expect("tests/golden/volume.json is not valid JSON")
}

fn field<'a>(v: &'a Json, key: &str) -> &'a Json {
    let Json::Object(entries) = v else {
        panic!("not an object: {v:?}");
    };
    pyjson::get(entries, key).unwrap_or_else(|| panic!("no `{key}` in {v:?}"))
}

fn list(v: &Json) -> &[Json] {
    match v {
        Json::List(items) => items,
        v => panic!("not a list: {v:?}"),
    }
}

fn num(v: &Json) -> f64 {
    match v {
        Json::Int(i) => *i as f64,
        Json::Float(f) => *f,
        v => panic!("not a number: {v:?}"),
    }
}

fn text(v: &Json) -> &str {
    match v {
        Json::Str(s) => s,
        v => panic!("not a string: {v:?}"),
    }
}

fn same_number(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan()) || (a - b).abs() < 1e-12
}

// JSON values as Python compares them after json.loads: 1 == 1.0, objects in any key order.
fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Int(_) | Json::Float(_), Json::Int(_) | Json::Float(_)) => {
            same_number(num(a), num(b))
        }
        (Json::List(x), Json::List(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
        }
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| pyjson::get(y, k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn backup_file_matches_python_golden() {
    let g = golden();
    let scenarios = list(field(&g, "scenarios"));
    assert!(scenarios.len() >= 20, "{} scenarios", scenarios.len());
    for (n, case) in scenarios.iter().enumerate() {
        let id = text(field(case, "id"));
        let dir =
            Dir(std::env::temp_dir().join(format!("mt-volume-golden-{}-{n}", std::process::id())));
        let _ = std::fs::remove_dir_all(&dir.0);
        std::fs::create_dir_all(&dir.0).unwrap();
        let path = dir.0.join("volume_restore.json");
        let m = FakeMixer::new(ME, "python.exe");
        let mut ov = OriginalVolume::new(m.clone(), Some(path.clone()));
        let mut python_file: Option<String> = None;
        for (step, s) in list(field(case, "ops")).iter().enumerate() {
            let op = list(field(s, "op"));
            let at = format!("{id} step {step} {op:?}");
            let pid = |i: usize| num(&op[i]) as u32;
            match text(&op[0]) {
                "start" => m.start(pid(1), text(&op[2])),
                "stop" => m.stop(pid(1)),
                "set" => m.set(pid(1), num(&op[2])),
                "proc" => m.process(pid(1), 0, text(&op[2])),
                "file" => std::fs::write(&path, text(&op[1])).unwrap(),
                "apply" => {
                    let level = num(&op[1]);
                    let pids: Option<Vec<u32>> = match &op[2] {
                        Json::Str(all) if all == "all" => None,
                        l => Some(list(l).iter().map(|p| num(p) as u32).collect()),
                    };
                    let matches = |p: u32| pids.as_ref().is_none_or(|l| l.contains(&p));
                    ov.apply(level, &matches)
                        .unwrap_or_else(|e| panic!("{at}: {e}"));
                }
                "restore" => ov.restore().unwrap(),
                "recover" => {
                    match &python_file {
                        Some(t) => std::fs::write(&path, t).unwrap(),
                        None => {
                            let _ = std::fs::remove_file(&path);
                        }
                    }
                    ov = OriginalVolume::new(m.clone(), Some(path.clone()));
                    ov.recover().unwrap_or_else(|e| panic!("{at}: {e}"));
                }
                other => panic!("{at}: unknown op {other}"),
            }
            let want: Vec<(u32, f64)> = list(field(s, "vol"))
                .iter()
                .map(|p| (num(&list(p)[0]) as u32, num(&list(p)[1])))
                .collect();
            let have = m.volumes();
            assert!(
                want.len() == have.len()
                    && want
                        .iter()
                        .zip(&have)
                        .all(|(w, h)| w.0 == h.0 && same_number(w.1, h.1)),
                "{at}: volumes {have:?}, Python {want:?}"
            );
            assert_eq!(
                ov.pending(),
                matches!(field(s, "pending"), Json::Bool(true)),
                "{at}: pending"
            );
            python_file = match field(s, "file") {
                Json::Null => None,
                t => Some(text(t).to_string()),
            };
            let ours = std::fs::read_to_string(&path).ok();
            match (&python_file, &ours) {
                (None, None) => {}
                (Some(p), Some(r)) => {
                    let same_file = match (pyjson::loads(p), pyjson::loads(r)) {
                        (Ok(p), Ok(r)) => same(&p, &r),
                        _ => p == r,
                    };
                    assert!(same_file, "{at}: file {r:?}, Python {p:?}");
                }
                _ => panic!("{at}: file {ours:?}, Python {python_file:?}"),
            }
        }
    }
}
