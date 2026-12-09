//! `save_fields`: only the keys named change in `settings.json`; every other key, unknown ones included, keeps its
//! value and place.

use std::path::PathBuf;

use mt_core::pyjson::{self, Json};
use mt_core::settings::{self, Settings};

fn temp(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("mt-settings-fields-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("settings.json")
}

fn read(p: &PathBuf) -> Json {
    pyjson::loads(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn keys(v: &Json) -> Vec<String> {
    match v {
        Json::Object(entries) => entries.iter().map(|(k, _)| k.clone()).collect(),
        other => panic!("not an object: {other:?}"),
    }
}

fn at<'a>(v: &'a Json, path: &[&str]) -> &'a Json {
    path.iter().fold(v, |v, k| match v {
        Json::Object(entries) => pyjson::get(entries, k).unwrap_or_else(|| panic!("no {k}")),
        other => panic!("not an object at {k}: {other:?}"),
    })
}

#[test]
fn top_level_and_section_keys_are_set_and_the_rest_is_kept() {
    let p = temp("set");
    std::fs::write(
        &p,
        "{\n  \"future\": {\"a\": [1, 2.5, null]},\n  \"listen\": {\"src\": \"en\", \"glow\": 3},\n  \"tts_speed\": 1.1,\n  \"zzz\": \"last\"\n}",
    )
    .unwrap();
    settings::save_fields(
        &p,
        &[
            ("tts_speed".into(), Json::Float(1.25)),
            ("listen.input_volume".into(), Json::Float(1.5)),
            ("listen.src".into(), Json::Str("ja".into())),
            ("speak.device".into(), Json::Str("Mic".into())),
            ("hide_after_s".into(), Json::Float(4.0)),
        ],
    )
    .unwrap();
    let v = read(&p);
    assert_eq!(
        keys(&v),
        [
            "future",
            "listen",
            "tts_speed",
            "zzz",
            "speak",
            "hide_after_s"
        ],
        "known places kept, new keys at the end"
    );
    assert_eq!(
        at(&v, &["future"]),
        &pyjson::loads("{\"a\": [1, 2.5, null]}").unwrap()
    );
    assert_eq!(keys(at(&v, &["listen"])), ["src", "glow", "input_volume"]);
    assert_eq!(at(&v, &["listen", "src"]), &Json::Str("ja".into()));
    assert_eq!(at(&v, &["listen", "glow"]), &Json::Int(3));
    assert_eq!(at(&v, &["tts_speed"]), &Json::Float(1.25));
    assert_eq!(at(&v, &["speak", "device"]), &Json::Str("Mic".into()));
    assert_eq!(at(&v, &["zzz"]), &Json::Str("last".into()));
    let text = std::fs::read_to_string(&p).unwrap();
    if cfg!(windows) {
        assert!(text.contains("\r\n"), "Python's text mode line ends");
    }
    assert!(!p.with_extension("tmp").exists());
}

#[test]
fn a_section_that_is_not_an_object_becomes_one() {
    let p = temp("not-object");
    std::fs::write(&p, "{\"listen\": 5, \"x\": 1}").unwrap();
    settings::save_fields(&p, &[("listen.src".into(), Json::Str("en".into()))]).unwrap();
    let v = read(&p);
    assert_eq!(
        at(&v, &["listen"]),
        &Json::Object(vec![("src".into(), Json::Str("en".into()))])
    );
    assert_eq!(at(&v, &["x"]), &Json::Int(1));
}

#[test]
fn a_missing_file_gets_the_defaults_and_a_broken_one_is_kept() {
    let p = temp("missing");
    settings::save_fields(&p, &[("catch_up".into(), Json::Float(1.4))]).unwrap();
    let want = Settings {
        catch_up: 1.4,
        ..Default::default()
    };
    assert_eq!(settings::load(&p).unwrap(), want);
    assert_eq!(read(&p), want.to_json(), "the defaults in asdict order");

    for broken in ["{not json", "[1, 2]", "\"text\""] {
        let p = temp("broken");
        std::fs::write(&p, broken).unwrap();
        let err = settings::save_fields(&p, &[("catch_up".into(), Json::Float(1.4))])
            .expect_err("a file that is not a JSON object is not overwritten");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData, "{broken}");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), broken);
    }
}

#[test]
fn save_section_writes_as_before() {
    let p = temp("section");
    std::fs::write(
        &p,
        "{\"listen_overlay\": {\"x\": 1, \"glow\": true}, \"k\": 2}",
    )
    .unwrap();
    settings::save_section(&p, "listen_overlay", &[("x".into(), Json::Int(5))]).unwrap();
    let v = read(&p);
    assert_eq!(at(&v, &["listen_overlay", "x"]), &Json::Int(5));
    assert_eq!(at(&v, &["listen_overlay", "glow"]), &Json::Bool(true));
    assert_eq!(keys(&v), ["listen_overlay", "k"]);
}
