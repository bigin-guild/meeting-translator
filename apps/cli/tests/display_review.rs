//! `Display` on a console that shows only what was flushed, and widths past any console.

#[path = "../src/display.rs"]
#[allow(dead_code)]
mod display;

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use display::{Display, columns_from};
use mt_core::events::Event;

/// A console that shows bytes once they are flushed, as `Stdout` does past its line buffer.
#[derive(Default)]
struct Console {
    buffered: Vec<u8>,
    shown: Rc<RefCell<Vec<u8>>>,
}

impl Write for Console {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.buffered.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.shown.borrow_mut().append(&mut self.buffered);
        Ok(())
    }
}

/// Python's console stdout shows a write holding `\r` at once: a live line wiped with nothing to redraw is gone
/// before the next line comes.
#[test]
fn a_live_line_wiped_with_nothing_to_redraw_is_shown_wiped() {
    let console = Console::default();
    let shown = Rc::clone(&console.shown);
    let mut display = Display::new(console, Box::new(|| 80), "vi", "en");
    display.feed(&Event::DstPartial("Hel".into()));
    display.feed(&Event::Dst(" ".into()));
    assert_eq!(
        String::from_utf8(shown.borrow().clone()).unwrap(),
        "\r\x1b[2KEN > Hel\r\x1b[2K"
    );
}

/// A `COLUMNS` past every integer type still shows the whole line, on 32-bit targets too.
#[test]
fn a_huge_columns_saturates() {
    let huge = "9".repeat(40);
    assert!(columns_from(Some(&huge), Some(80)) >= u32::MAX as usize);
}
