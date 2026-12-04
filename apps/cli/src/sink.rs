//! `main.py`'s `Sink` without a Player: engine events to the console's caption lines, the JSONL log and the WAV of
//! the voice.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use hound::{SampleFormat, WavSpec, WavWriter};
use mt_core::events::{Event, LogRecord};
use mt_core::text::SentenceBuffer;
use serde_json::Value;

/// Speech restarting after this long without audio is the latency marker `audio_start`.
const AUDIO_GAP: Duration = Duration::from_millis(500);
/// `SentenceBuffer`'s default cut for a run-on sentence.
const MAX_CHARS: usize = 220;
const VOICE_RATE: u32 = 24000;

/// `mt.text.Display`'s permanent lines; the live line it redraws in place is not drawn.
struct Display {
    src_label: String,
    dst_label: String,
    src: SentenceBuffer,
    dst: SentenceBuffer,
}

impl Display {
    fn new(src: &str, dst: &str) -> Self {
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
        Display {
            src_label: src.to_uppercase(),
            dst_label: dst.to_uppercase(),
            src: SentenceBuffer::new(MAX_CHARS),
            dst: SentenceBuffer::new(MAX_CHARS),
        }
    }

    fn print(line: String) {
        // a closed console stops the captions, not the run, as nothing else reads them
        let _ = writeln!(std::io::stdout().lock(), "{line}");
    }

    fn src_lines(&self, sentences: Vec<String>) {
        for s in sentences {
            Self::print(format!("\x1b[2m{} | {s}\x1b[0m", self.src_label));
        }
    }

    fn dst_lines(&self, sentences: Vec<String>) {
        for s in sentences {
            Self::print(format!("{} | {s}", self.dst_label));
        }
    }

    fn feed(&mut self, event: &Event) {
        match event {
            Event::Src(text) => {
                let lines = self.src.push(text);
                self.src_lines(lines);
            }
            Event::Dst(text) | Event::Same(text) => {
                let lines = self.dst.push(text);
                self.dst_lines(lines);
            }
            Event::Endpoint => {
                let (src, dst) = (self.src.flush(), self.dst.flush());
                self.src_lines(src);
                self.dst_lines(dst);
            }
            Event::Error(text) => Self::print(format!("\x1b[31m!! {text}\x1b[0m")),
            _ => {}
        }
    }
}

/// Python's truth value of a JSON payload.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

pub struct Sink {
    t0: Instant,
    display: Display,
    log: Option<BufWriter<File>>,
    wav: Option<WavWriter<BufWriter<File>>>,
    last_audio: Option<Instant>,
}

impl Sink {
    /// Opens the log and the WAV of the voice when asked; `[log] <path>` goes to stderr, as in `main.py`.
    pub fn new(
        src: &str,
        dst: &str,
        log: Option<&Path>,
        save_wav: Option<&Path>,
    ) -> Result<Sink, String> {
        let t0 = Instant::now();
        let log = match log {
            Some(path) => {
                let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
                eprintln!("[log] {}", path.display());
                Some(BufWriter::new(file))
            }
            None => None,
        };
        let wav = match save_wav {
            Some(path) => {
                let spec = WavSpec {
                    channels: 1,
                    sample_rate: VOICE_RATE,
                    bits_per_sample: 16,
                    sample_format: SampleFormat::Int,
                };
                Some(
                    WavWriter::create(path, spec)
                        .map_err(|e| format!("{}: {e}", path.display()))?,
                )
            }
            None => None,
        };
        Ok(Sink {
            t0,
            display: Display::new(src, dst),
            log,
            wav,
            last_audio: None,
        })
    }

    fn write_log(&mut self, line: &str) {
        let Some(log) = self.log.as_mut() else {
            return;
        };
        if let Err(e) = writeln!(log, "{line}").and_then(|()| log.flush()) {
            eprintln!("[log] cannot write the log, it stops here: {e}");
            self.log = None;
        }
    }

    fn line(&self, event: Event) -> Option<String> {
        let kind = event.kind();
        match LogRecord::at(self.t0.elapsed().as_secs_f64(), event).to_line() {
            Ok(line) => Some(line),
            Err(e) => {
                eprintln!("[log] {kind} not logged: {e}");
                None
            }
        }
    }

    pub fn emit(&mut self, event: Event) {
        match event {
            // sentence boundaries pace a Player; with no output device there is none
            Event::TtsStart { .. } | Event::TtsEnd { .. } => {}
            Event::Audio { pcm, .. } => {
                let now = Instant::now();
                if self.last_audio.is_none_or(|t| now - t > AUDIO_GAP)
                    && let Some(line) = self.line(Event::AudioStart)
                {
                    self.write_log(&line);
                }
                self.last_audio = Some(now);
                if let Some(wav) = self.wav.as_mut() {
                    let written = pcm
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .try_for_each(|b| wav.write_sample(i16::from_le_bytes(*b)))
                        // the header follows every write, as wave.writeframes keeps it: a killed run still plays
                        .and_then(|()| wav.flush());
                    if let Err(e) = written {
                        eprintln!("[wav] cannot write the WAV, it stops here: {e}");
                        self.wav = None;
                    }
                }
            }
            event => {
                self.display.feed(&event);
                let (kind, endpoint) = (event.kind(), event == Event::Endpoint);
                if kind == "dst_partial" || self.log.is_none() {
                    return;
                }
                let Some(line) = self.line(event) else {
                    return;
                };
                let payload: Value = serde_json::from_str::<Value>(&line)
                    .map(|mut v| v["text"].take())
                    .unwrap_or(Value::Null);
                if truthy(&payload) || endpoint {
                    self.write_log(&line);
                }
            }
        }
    }

    /// The captions still pending, then the WAV and the log closed.
    pub fn close(&mut self) {
        self.display.feed(&Event::Endpoint);
        if let Some(wav) = self.wav.take()
            && let Err(e) = wav.finalize()
        {
            eprintln!("[wav] cannot finish the WAV: {e}");
        }
        if let Some(mut log) = self.log.take()
            && let Err(e) = log.flush()
        {
            eprintln!("[log] cannot write the log: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mt-cli-sink-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_saved_wav_is_readable_while_the_run_goes_on() {
        let wav = scratch("wav").join("out.wav");
        let mut sink = Sink::new("vi", "en", None, Some(&wav)).unwrap();
        sink.emit(Event::Audio {
            track: 0,
            pcm: vec![1; 9600],
        });
        // as wave.writeframes, which updates the header after every write: a killed run leaves a playable file
        let reader = hound::WavReader::open(&wav).unwrap();
        assert_eq!(reader.duration(), 4800);
        sink.close();
    }
}
