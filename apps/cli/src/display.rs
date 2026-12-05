//! `mt.text.Display`: finished sentences become permanent lines; the unfinished translation is redrawn in place on the
//! last console line.

use std::io::{Stdout, Write};

use mt_core::events::Event;
use mt_core::text::{SentenceBuffer, is_space, strip};

/// `SentenceBuffer`'s default cut for a run-on sentence.
const MAX_CHARS: usize = 220;
/// `shutil.get_terminal_size`'s fallback width here.
const FALLBACK_COLUMNS: usize = 100;
const CLEAR: &str = "\r\x1b[2K";

/// Python's `int()` of a text: surrounding whitespace, a sign, ASCII digits with single underscores between them;
/// past `i64` it saturates, as any width that long shows the whole line.
fn py_int(text: &str) -> Option<i64> {
    let text = strip(text);
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return None;
    }
    let mut n: i64 = 0;
    for b in digits.bytes().filter(|&b| b != b'_') {
        if !b.is_ascii_digit() {
            return None;
        }
        n = n.saturating_mul(10).saturating_add(i64::from(b - b'0'));
    }
    Some(if negative { -n } else { n })
}

/// `shutil.get_terminal_size((100, 20)).columns`: a positive `COLUMNS`, else a positive console width, else 100.
pub fn columns_from(var: Option<&str>, console: Option<i64>) -> usize {
    let positive = |n: i64| (n > 0).then(|| usize::try_from(n).unwrap_or(usize::MAX));
    var.and_then(py_int)
        .and_then(positive)
        .or_else(|| console.and_then(positive))
        .unwrap_or(FALLBACK_COLUMNS)
}

/// The width of the console window standard output writes to; none when it is not a console.
#[cfg(windows)]
fn console_columns() -> Option<i64> {
    use windows::Win32::System::Console::{
        CONSOLE_SCREEN_BUFFER_INFO, GetConsoleScreenBufferInfo, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: a handle from GetStdHandle and a buffer that lives across the call
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE).ok()?;
        GetConsoleScreenBufferInfo(handle, &mut info).ok()?;
    }
    Some(i64::from(info.srWindow.Right) - i64::from(info.srWindow.Left) + 1)
}

#[cfg(not(windows))]
fn console_columns() -> Option<i64> {
    None
}

/// The console width a redraw cuts the live line to, read at every redraw as Python does.
pub fn columns() -> usize {
    let var = std::env::var("COLUMNS").ok();
    columns_from(var.as_deref(), console_columns())
}

pub struct Display<W: Write> {
    out: W,
    columns: Box<dyn Fn() -> usize + Send>,
    src_label: String,
    dst_label: String,
    src: SentenceBuffer,
    dst: SentenceBuffer,
    partial: String,
    /// The last console line is the live line.
    live: bool,
}

impl Display<Stdout> {
    pub fn stdout(src: &str, dst: &str) -> Self {
        // Python's os.system(""): cmd.exe turns on the console's escape-code handling, which a legacy conhost
        // leaves off, and keeps it on; without a console it does nothing
        // (the C runtime's system() runs COMSPEC, never a cmd.exe found beside the program)
        #[cfg(windows)]
        if let Some(shell) = std::env::var_os("COMSPEC") {
            let _ = std::process::Command::new(shell)
                .args(["/c", ""])
                .stdin(std::process::Stdio::null())
                .status();
        }
        Display::new(std::io::stdout(), Box::new(columns), src, dst)
    }
}

impl<W: Write> Display<W> {
    pub fn new(out: W, columns: Box<dyn Fn() -> usize + Send>, src: &str, dst: &str) -> Self {
        Display {
            out,
            columns,
            src_label: src.to_uppercase(),
            dst_label: dst.to_uppercase(),
            src: SentenceBuffer::new(MAX_CHARS),
            dst: SentenceBuffer::new(MAX_CHARS),
            partial: String::new(),
            live: false,
        }
    }

    // a closed console stops the captions, not the run, as nothing else reads them: write errors are dropped
    fn clear(&mut self) {
        if self.live {
            let _ = self.out.write_all(CLEAR.as_bytes());
            let _ = self.out.flush();
            self.live = false;
        }
    }

    fn line(&mut self, line: String) {
        self.clear();
        let _ = writeln!(self.out, "{line}");
    }

    fn src_lines(&mut self, sentences: Vec<String>) {
        for s in sentences {
            let line = format!("\x1b[2m{} | {s}\x1b[0m", self.src_label);
            self.line(line);
        }
    }

    fn dst_lines(&mut self, sentences: Vec<String>) {
        for s in sentences {
            let line = format!("{} | {s}", self.dst_label);
            self.line(line);
        }
    }

    fn redraw(&mut self) {
        let tail = format!("{}{}", self.dst.pending(), self.partial).replace('\n', " ");
        let tail = tail.trim_start_matches(is_space);
        if tail.is_empty() {
            self.clear();
            return;
        }
        let label = self.dst_label.chars().count();
        let width = (self.columns)()
            .saturating_sub(label)
            .saturating_sub(5)
            .max(20);
        let skip = tail.chars().count().saturating_sub(width);
        let shown: String = tail.chars().skip(skip).collect();
        let _ = write!(self.out, "{CLEAR}{} > {shown}", self.dst_label);
        let _ = self.out.flush();
        self.live = true;
    }

    pub fn feed(&mut self, event: &Event) {
        match event {
            Event::Src(text) => {
                let lines = self.src.push(text);
                self.src_lines(lines);
            }
            // already in the target language: shown like a translation
            Event::Dst(text) | Event::Same(text) => {
                self.partial.clear();
                let lines = self.dst.push(text);
                self.dst_lines(lines);
            }
            Event::DstPartial(text) => self.partial.clone_from(text),
            Event::Endpoint => {
                let (src, dst) = (self.src.flush(), self.dst.flush());
                self.src_lines(src);
                self.dst_lines(dst);
            }
            Event::Error(text) => self.line(format!("\x1b[31m!! {text}\x1b[0m")),
            _ => return,
        }
        self.redraw();
    }

    /// The sentences still pending as lines, and the live line wiped.
    pub fn close(&mut self) {
        self.partial.clear();
        self.feed(&Event::Endpoint);
        self.clear();
        let _ = self.out.flush();
    }
}
