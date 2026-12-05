//! `apps/cli/src/display.rs` against `tests/golden/display.json` (what `mt.text.Display` writes at a fixed console
//! width) and `shutil.get_terminal_size`'s choice of width.

#[path = "../src/display.rs"]
#[allow(dead_code)]
mod display;

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use display::{Display, columns_from};
use mt_core::events::Event;
use serde_json::Value;

/// What the display wrote, readable while it still holds the writer.
#[derive(Clone, Default)]
struct Shared(Rc<RefCell<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn event(kind: &str, text: &str) -> Event {
    let t = text.to_owned();
    match kind {
        "src" => Event::Src(t),
        "dst" => Event::Dst(t),
        "same" => Event::Same(t),
        "src_partial" => Event::SrcPartial(t),
        "dst_partial" => Event::DstPartial(t),
        "endpoint" => Event::Endpoint,
        "error" => Event::Error(t),
        "speaker" => Event::Speaker(t),
        "language" => Event::Language(t),
        other => panic!("tests/golden/display.json: kind {other} is not mapped"),
    }
}

/// As `shutil.get_terminal_size`: a positive `COLUMNS` (Python's `int()` text), else the console's width when it is
/// positive, else 100.
#[test]
fn width_is_columns_then_the_console_then_100() {
    for (var, console, want) in [
        (Some("80"), Some(120), 80),
        (Some(" 72	"), None, 72),
        (Some("+6_0"), Some(120), 60),
        (Some("0"), Some(120), 120),
        (Some("-5"), Some(120), 120),
        (Some("abc"), Some(120), 120),
        (Some("1__0"), Some(120), 120),
        (Some("_10"), Some(120), 120),
        (Some(""), Some(90), 90),
        (None, Some(0), 100),
        (None, None, 100),
    ] {
        assert_eq!(columns_from(var, console), want, "{var:?} {console:?}");
    }
    assert!(columns_from(Some("99999999999999999999999"), None) >= u32::MAX as usize);
}

/// Every case of `tests/golden/display.json`: what is written after each event, and after `close`, is what
/// `mt.text.Display` wrote at the same console width.
#[test]
fn display_matches_python_golden() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/display.json"
    );
    let raw = std::fs::read_to_string(path).expect(
        "tests/golden/display.json is missing: run python tests/golden_test.py --write display <label>",
    );
    let golden: Value = serde_json::from_str(&raw).unwrap();
    let mut problems = Vec::new();
    for case in golden["display"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let columns = case["columns"].as_u64().unwrap() as usize;
        let out = Shared::default();
        let mut display = Display::new(
            out.clone(),
            Box::new(move || columns),
            case["src"].as_str().unwrap(),
            case["dst"].as_str().unwrap(),
        );
        for (n, op) in case["ops"].as_array().unwrap().iter().enumerate() {
            let (kind, text) = (op[0].as_str().unwrap(), op[1].as_str().unwrap());
            let start = out.0.borrow().len();
            if kind == "close" {
                display.close();
            } else {
                display.feed(&event(kind, text));
            }
            let written = String::from_utf8(out.0.borrow()[start..].to_vec()).unwrap();
            if written != op[2].as_str().unwrap() {
                problems.push(format!(
                    "{id} step {n} ({kind} {text:?}): golden {:?} != {written:?}",
                    op[2]
                ));
                break;
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
