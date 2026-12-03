//! Parity tier 1: `mt_core::captions` against what `mt/captions.py` showed after every step of the fictional event
//! scripts recorded in `tests/golden/captions.json`. Each event reaches the models through its line in the event
//! log (`mt_core::events::LogRecord`).

use mt_core::captions::{Captions, Line, Paragraph, Paragraphs, Stream, speaker_name};
use mt_core::events::LogRecord;
use serde_json::{Value, json};

fn golden() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/captions.json"
    );
    let raw = std::fs::read_to_string(path)
        .expect("tests/golden/captions.json is missing: run python tests/golden_test.py --write captions <baseline label>");
    serde_json::from_str(&raw).expect("tests/golden/captions.json is not valid JSON")
}

fn cases<'a>(g: &'a Value, kind: &str) -> &'a [Value] {
    let list = g[kind]
        .as_array()
        .unwrap_or_else(|| panic!("no `{kind}` cases"));
    assert!(!list.is_empty(), "no `{kind}` cases");
    list
}

fn line(l: &Line) -> Value {
    json!([
        l.src,
        l.dst,
        l.live,
        l.src_at,
        l.dst_at,
        l.speaker,
        mt_core::fillers::live(&l.dst)
    ])
}

fn lines(ls: Vec<Line>) -> Value {
    Value::Array(ls.iter().map(line).collect())
}

fn captions_view(c: &Captions, changed: Option<bool>) -> Value {
    let keep = c.keep();
    json!({
        "changed": changed,
        "all": lines(c.lines(keep, true)),
        "final": lines(c.lines(keep, false)),
        "now": lines(c.lines(0, true)),
        "total": [c.total(Stream::Src), c.total(Stream::Dst)],
        "same_tail": c.same_tail(),
        "hearing": c.hearing(),
        "empty": [c.empty(true), c.empty(false)],
        "labelled": c.labelled(),
        "speaker": c.speaker(),
        "updated": c.updated(),
    })
}

fn para(p: &Paragraph) -> Vec<Value> {
    vec![
        json!(p.speaker),
        json!(p.src),
        json!(p.dst),
        json!(p.done),
        // Python's `strip()`, which also takes U+001C..U+001F
        json!(mt_core::fillers::live(p.dst.trim_matches(|c: char| {
            c.is_whitespace() || ('\x1C'..='\x1F').contains(&c)
        }))),
    ]
}

fn paragraphs_view(ps: &Paragraphs, changed: Option<bool>) -> Value {
    let waiting = ps.waiting().map(|(at, p)| {
        let mut v = vec![json!(at)];
        v.extend(para(&p));
        v
    });
    json!({
        "changed": changed,
        "paras": ps.paras().iter().map(para).collect::<Vec<_>>(),
        "src_part": ps.src_part(),
        "same_part": ps.same_part(),
        "labelled": ps.labelled(),
        "empty": ps.empty(),
        "speaker": ps.speaker(),
        "waiting": waiting,
        "updated": ps.updated(),
    })
}

#[test]
fn speaker_name_matches_python_golden() {
    let g = golden();
    for case in cases(&g, "speaker_name") {
        assert_eq!(
            speaker_name(
                case["speaker"].as_str().expect("speaker"),
                case["gender"].as_str()
            ),
            case["out"].as_str().expect("out"),
            "case {}",
            case["id"]
        );
    }
}

#[test]
fn captions_and_paragraphs_match_python_golden() {
    let g = golden();
    let mut steps = 0;
    for script in cases(&g, "scripts") {
        let id = &script["id"];
        let keep = script["keep"].as_u64().expect("keep") as usize;
        let mut listen = (Captions::new(keep), Paragraphs::new());
        let mut speak = (Captions::new(keep), Paragraphs::new());
        let ops = script["ops"].as_array().expect("ops");
        assert!(!ops.is_empty(), "script {id}: no ops");
        for (n, op) in ops.iter().enumerate() {
            let (c, ps) = match op["dir"].as_str() {
                Some("listen") => &mut listen,
                Some("speak") => &mut speak,
                other => panic!("script {id} step {n}: direction {other:?}"),
            };
            let changed = match op["kind"].as_str().expect("kind") {
                "new_connection" => {
                    c.new_connection();
                    ps.new_connection();
                    (None, None)
                }
                "clear" => {
                    c.clear();
                    ps.clear();
                    (None, None)
                }
                _ => {
                    let record = LogRecord::parse(op["line"].as_str().expect("line"))
                        .unwrap_or_else(|e| panic!("script {id} step {n}: {e}"));
                    let now = op["now"].as_f64().expect("now");
                    assert_eq!(record.t, now, "script {id} step {n}: the line's time");
                    (
                        Some(c.feed(&record.event, now)),
                        Some(ps.feed(&record.event, now)),
                    )
                }
            };
            assert_eq!(
                captions_view(c, changed.0),
                op["captions"],
                "script {id} step {n}: Captions"
            );
            assert_eq!(
                paragraphs_view(ps, changed.1),
                op["paragraphs"],
                "script {id} step {n}: Paragraphs"
            );
            steps += 1;
        }
    }
    assert!(steps > 0, "no steps");
}
