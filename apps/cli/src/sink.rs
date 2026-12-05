//! `main.py`'s `Sink`: engine events to the console's captions, the JSONL log, the WAV of the voice and the output
//! device.

use std::fs::File;
use std::io::{BufWriter, Stdout, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use hound::{SampleFormat, WavSpec, WavWriter};
use mt_core::events::{Event, LogRecord};
use mt_dsp::Pacing;
use mt_platform::AudioOutput;
use serde_json::Value;

use crate::devices::for_cli;
use crate::display::Display;
use crate::voice::Voice;

/// Speech restarting after this long without audio is the latency marker `audio_start`.
const AUDIO_GAP: Duration = Duration::from_millis(500);
const VOICE_RATE: u32 = 24000;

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
    display: Display<Stdout>,
    log: Option<BufWriter<File>>,
    wav: Option<WavWriter<BufWriter<File>>>,
    voice: Option<Voice>,
    last_audio: Option<Instant>,
}

/// Where `--out` plays the voice: the platform's outputs, the device spec and the pacing.
pub type Out<'a> = (&'a dyn AudioOutput, &'a str, Pacing);

impl Sink {
    /// Opens the log, the output device and the WAV of the voice when asked, in `main.py`'s order; `[log] <path>` goes
    /// to stderr. An error is the message to print: a device's alone, as `mt/audio.py`'s `SystemExit`.
    pub fn new(
        src: &str,
        dst: &str,
        log: Option<&Path>,
        out: Option<Out>,
        save_wav: Option<&Path>,
    ) -> Result<Sink, String> {
        let t0 = Instant::now();
        let file_error =
            |path: &Path, e: &dyn std::fmt::Display| format!("mt-cli: {}: {e}", path.display());
        let log = match log {
            Some(path) => {
                let file = File::create(path).map_err(|e| file_error(path, &e))?;
                eprintln!("[log] {}", path.display());
                Some(BufWriter::new(file))
            }
            None => None,
        };
        let voice = match out {
            Some((output, spec, pacing)) => {
                Some(Voice::open(output, spec, pacing).map_err(|e| for_cli(&e))?)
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
                Some(WavWriter::create(path, spec).map_err(|e| file_error(path, &e))?)
            }
            None => None,
        };
        Ok(Sink {
            t0,
            display: Display::stdout(src, dst),
            log,
            wav,
            voice,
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
            Event::TtsStart { .. } => {
                if let Some(voice) = &self.voice {
                    voice.start_sentence();
                }
            }
            Event::TtsEnd { .. } => {
                if let Some(voice) = &self.voice {
                    voice.end_sentence();
                }
            }
            Event::Audio { pcm, .. } => {
                let now = Instant::now();
                if self.last_audio.is_none_or(|t| now - t > AUDIO_GAP)
                    && let Some(line) = self.line(Event::AudioStart)
                {
                    self.write_log(&line);
                }
                self.last_audio = Some(now);
                if let Some(voice) = &self.voice {
                    voice.write(&pcm);
                }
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

    /// The captions still pending, the voice played to its end (`wait`) or stopped, then the WAV and the log closed.
    pub fn close(&mut self, wait: bool) {
        self.display.close();
        if let Some(mut voice) = self.voice.take() {
            voice.close(wait);
        }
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
        let mut sink = Sink::new("vi", "en", None, None, Some(&wav)).unwrap();
        sink.emit(Event::Audio {
            track: 0,
            pcm: vec![1; 9600],
        });
        // as wave.writeframes, which updates the header after every write: a killed run leaves a playable file
        let reader = hound::WavReader::open(&wav).unwrap();
        assert_eq!(reader.duration(), 4800);
        sink.close(true);
    }
}
