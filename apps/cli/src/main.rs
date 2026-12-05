//! `mt-cli`: `main.py`'s command line on the Rust core: `devices`, and `listen` and `speak` from a device or a WAV file,
//! with Soniox or OpenAI realtime.

mod devices;
mod display;
mod env;
mod live;
mod sink;
mod voice;
mod wav;

use std::io::ErrorKind;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use clap::{Parser, Subcommand, ValueEnum};
use futures_util::{Stream, StreamExt};
use mt_core::events::Event;
use mt_core::text::strip;
use mt_engine::soniox::Output;
use mt_engine::soniox::client::{self, AudioError, Chunk, Count, Meter, Options, Server};
use mt_engine::soniox::speak::{self, Flush, Live, PitchSource, Replayers, Speak};
use mt_engine::soniox::tts::TtsServer;
use mt_engine::{ApiKey, openai_rt};
use mt_platform::device::DeviceTable;
use mt_platform::{AudioCapture, CaptureSource, PlatformError};

use crate::live::Failed;
use crate::sink::Sink;

#[cfg(windows)]
type Platform = mt_platform::Wasapi;
#[cfg(not(windows))]
type Platform = mt_platform::NotSupported;

const TERMS_IGNORED: &str = "[warn] --terms is ignored: gpt-realtime-translate has no glossary.";
const PACING_IGNORED: &str = "[warn] --max-speed/--max-lag need sentence boundaries: Soniox only.";
/// `--log` without a file name: `main.py`'s `const`.
const AUTO_LOG: &str = "auto";

#[derive(Parser)]
#[command(
    name = "mt-cli",
    about = "Meeting translator PoC (Soniox vs gpt-realtime-translate)"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// list WASAPI devices
    Devices,
    /// system audio -> translated captions
    Listen {
        /// source language
        #[arg(long, default_value = "en")]
        src: String,
        /// target language
        #[arg(long, default_value = "vi")]
        dst: String,
        #[command(flatten)]
        io: Io,
        /// loopback device idx/name (default: default speakers)
        #[arg(long)]
        device: Option<String>,
    },
    /// microphone -> translated speech on an output device
    Speak {
        /// source language
        #[arg(long, default_value = "vi")]
        src: String,
        /// target language
        #[arg(long, default_value = "en")]
        dst: String,
        #[command(flatten)]
        io: Io,
        /// mic idx/name (default: default mic)
        #[arg(long)]
        mic: Option<String>,
        /// output device idx/name, 'speakers', or 'none'
        #[arg(long, default_value = "CABLE Input")]
        out: String,
        /// Soniox TTS voice
        #[arg(long, default_value = "Adrian")]
        voice: String,
        /// Soniox TTS speaking rate 0.7-1.3 (default 1.1: translations run longer than the source)
        #[arg(long, default_value_t = 1.1)]
        tts_speed: f64,
        /// also save the translated speech to this WAV
        #[arg(long)]
        save_wav: Option<PathBuf>,
        /// play a sentence that had to wait in the queue up to this much faster, e.g. 1.2 (on top of --tts-speed;
        /// Soniox only)
        #[arg(long, default_value_t = 1.0)]
        max_speed: f64,
        /// skip queued sentences once speech is this many seconds behind, e.g. 5 (0: never; Soniox only)
        #[arg(long, default_value_t = 0.0)]
        max_lag: f64,
    },
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Engine {
    Soniox,
    Openai,
}

#[derive(clap::Args)]
struct Io {
    #[arg(long, value_enum, default_value_t = Engine::Soniox)]
    engine: Engine,
    /// 16-bit PCM WAV instead of live audio (streamed in real time)
    #[arg(long)]
    file: Option<PathBuf>,
    /// comma-separated glossary terms (Soniox only)
    #[arg(long)]
    terms: Option<String>,
    /// write timestamped events to this JSONL file (no FILE: logs/<mode>-<date>-<time>.jsonl)
    #[arg(long, value_name = "FILE", num_args = 0..=1, default_missing_value = AUTO_LOG)]
    log: Option<String>,
}

/// Nothing is counted: usage records come with the `usage` port.
struct NoMeter;

impl Meter for NoMeter {
    fn add(&mut self, _count: Count) {}
    fn flush(&mut self, _error: Option<&str>) {}
}

/// The servers, read before the `.env` is: main.py's engine modules read them when imported, before `load_env`.
struct Servers {
    stt: Server,
    tts: TtsServer,
    rt: openai_rt::Server,
}

/// Where the audio comes from: a WAV file, else a device (`audio.capture`).
enum Source {
    File(PathBuf),
    Live(CaptureSource),
}

/// What one run needs once its arguments are checked.
struct Run {
    engine: Engine,
    speak: Option<(String, f64)>,
    /// `--max-speed` and `--max-lag`; `listen` has neither.
    pacing: (f64, f64),
    src: String,
    dst: String,
    source: Source,
    terms: Vec<String>,
}

type Audio = Pin<Box<dyn Stream<Item = Result<Chunk, AudioError>> + Send>>;

/// Ctrl-C; never, when no handler can be installed (no console), rather than at once.
async fn interrupted() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// How a run ended: Ctrl-C (`Ok(true)`) stops it as it stands; else an audio error ends it with its message, as
/// main.py's exception escapes `asyncio.run`, even where the engine lost it to the server's close.
fn outcome(result: Result<bool, String>, failed: Option<String>) -> Result<bool, String> {
    match (result, failed) {
        (Ok(true), _) => Ok(true),
        (_, Some(message)) => Err(message),
        (result, None) => result,
    }
}

fn fail(code: u8, message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(code)
}

/// `main.need`: the variable, or main.py's message when it is unset or empty.
fn need(name: &str) -> Result<String, String> {
    std::env::var(name)
        .ok()
        .filter(|k| !k.is_empty())
        .ok_or_else(|| format!("Missing {name}. Put it in .env (see .env.example)."))
}

/// `time.strftime('%Y%m%d-%H%M%S')` in local time.
#[cfg(windows)]
fn local_stamp() -> String {
    // SAFETY: GetLocalTime only fills the structure it returns
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

#[cfg(windows)]
fn table() -> Result<DeviceTable, PlatformError> {
    mt_platform::Wasapi.table()
}

#[cfg(not(windows))]
fn table() -> Result<DeviceTable, PlatformError> {
    Err(PlatformError::Unsupported("AudioCapture"))
}

/// UTC off Windows: a shortcut for builds that only have to compile, the CLI being a Windows tool.
#[cfg(not(windows))]
fn local_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rem) = ((secs / 86400) as i64, secs % 86400);
    // days since 1970-01-01 to a civil date (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// `logs/<mode>-<date>-<time>.jsonl` beside the program, the folder made if missing, as main.py makes it beside
/// itself.
fn auto_log(mode: &str) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("mt-cli: {e}"))?;
    let dir = exe.with_file_name("logs");
    match std::fs::create_dir(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists && dir.is_dir() => {}
        Err(e) => return Err(format!("mt-cli: {}: {e}", dir.display())),
    }
    Ok(dir.join(format!("{mode}-{}.jsonl", local_stamp())))
}

fn main() -> ExitCode {
    let servers = match Server::from_env() {
        Ok(stt) => Servers {
            stt,
            tts: TtsServer::from_env(),
            rt: openai_rt::Server::from_env(),
        },
        Err(e) => return fail(1, &format!("mt-cli: {e}")),
    };
    if let Some(path) = env::beside_exe()
        && let Err(e) = env::load(&path)
    {
        return fail(1, &format!("mt-cli: {e}"));
    }
    let (mode, run, io, out, save_wav) = match Cli::parse().cmd {
        Cmd::Devices => {
            return match table() {
                Ok(t) => {
                    print!("{}", devices::listing(&t));
                    ExitCode::SUCCESS
                }
                Err(e) => fail(1, &format!("mt-cli: {e}")),
            };
        }
        Cmd::Listen {
            src,
            dst,
            io,
            device,
        } => (
            "listen",
            Run::new(
                None,
                (1.0, 0.0),
                src,
                dst,
                &io,
                CaptureSource::Loopback(device),
            ),
            io,
            None,
            None,
        ),
        Cmd::Speak {
            src,
            dst,
            io,
            mic,
            out,
            voice,
            tts_speed,
            save_wav,
            max_speed,
            max_lag,
        } => {
            let run = Run::new(
                Some((voice, tts_speed)),
                (max_speed, max_lag),
                src,
                dst,
                &io,
                CaptureSource::Mic(mic),
            );
            let out = (out != "none").then_some(out);
            ("speak", run, io, out, save_wav)
        }
    };
    // main.py compares the raw text with "auto", and an empty name is no log
    let log = match io.log.as_deref() {
        Some(AUTO_LOG) => match auto_log(mode) {
            Ok(path) => Some(path),
            Err(e) => return fail(1, &e),
        },
        None | Some("") => None,
        Some(name) => Some(PathBuf::from(name)),
    };
    let platform = Platform::default();
    let pacing = voice::pacing(run.pacing.0, run.pacing.1);
    let out = out.as_deref().map(|spec| (&platform as _, spec, pacing));
    let sink = match Sink::new(&run.src, &run.dst, log.as_deref(), out, save_wav.as_deref()) {
        Ok(s) => Arc::new(Mutex::new(s)),
        Err(e) => return fail(1, &e),
    };
    let result = run.go(&sink, servers, Arc::new(platform));
    // as main.py's `sink.close(wait=not interrupted)`: Ctrl-C drops the voice still queued
    let wait = !matches!(result, Ok(true));
    sink.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .close(wait);
    match result {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => fail(1, &e),
    }
}

impl Run {
    fn new(
        speak: Option<(String, f64)>,
        pacing: (f64, f64),
        src: String,
        dst: String,
        io: &Io,
        device: CaptureSource,
    ) -> Run {
        let terms = io
            .terms
            .as_deref()
            .unwrap_or("")
            .split(',')
            .map(strip)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect();
        Run {
            engine: io.engine,
            speak,
            pacing,
            src,
            dst,
            source: match &io.file {
                Some(file) => Source::File(file.clone()),
                None => Source::Live(device),
            },
            terms,
        }
    }

    /// The engine on the audio until it ends (false) or Ctrl-C (true); an error is the message to print.
    fn go(
        self,
        sink: &Arc<Mutex<Sink>>,
        servers: Servers,
        platform: Arc<dyn AudioCapture>,
    ) -> Result<bool, String> {
        let (key, rate) = match self.engine {
            Engine::Soniox => (need("SONIOX_API_KEY")?, client::IN_RATE),
            Engine::Openai => {
                if !self.terms.is_empty() {
                    eprintln!("{TERMS_IGNORED}");
                }
                let (max_speed, max_lag) = self.pacing;
                if max_speed > 1.0 || max_lag > 0.0 {
                    eprintln!("{PACING_IGNORED}");
                }
                (need("OPENAI_API_KEY")?, openai_rt::IN_RATE)
            }
        };
        let failed = Failed::default();
        let audio: Audio = match &self.source {
            Source::File(file) => Box::pin(wav::source(wav::open(file, rate)?, rate)),
            Source::Live(device) => Box::pin(live::capture(
                platform,
                device.clone(),
                rate,
                failed.clone(),
            )),
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("mt-cli: {e}"))?;
        let result = runtime.block_on(async {
            tokio::select! {
                r = self.engine(key.into(), audio, sink, servers) => r.map(|()| false).map_err(|e| format!("mt-cli: {e}")),
                // as main.py on KeyboardInterrupt: the engine stops, the sink is closed, the run ends normally
                () = interrupted() => Ok(true),
            }
        });
        let failed = failed.lock().unwrap_or_else(PoisonError::into_inner).take();
        outcome(result, failed)
    }

    async fn engine(
        self,
        key: ApiKey,
        audio: Audio,
        sink: &Arc<Mutex<Sink>>,
        servers: Servers,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let start = Instant::now();
        let to_sink = {
            let sink = Arc::clone(sink);
            move |e: Event| sink.lock().unwrap_or_else(PoisonError::into_inner).emit(e)
        };
        if self.engine == Engine::Openai {
            let speak = self.speak.is_some();
            let options = openai_rt::Options {
                want_audio: speak,
                near_field: speak,
                ..openai_rt::Options::new(&self.dst)
            };
            // neither a WAV file nor a device asks the engine to finalize
            let audio = audio.filter_map(|chunk| async move {
                match chunk {
                    Ok(Chunk::Audio(pcm)) => Some(Ok(pcm)),
                    Ok(Chunk::Finalize) => None,
                    Err(e) => Some(Err(e)),
                }
            });
            let mut emit = to_sink;
            openai_rt::translate(&servers.rt, key.expose(), options, audio, &mut emit).await?;
            return Ok(());
        }
        let mut options = Options::new(&self.src, &self.dst);
        options.terms = self.terms;
        match self.speak {
            None => {
                let clock = move || start.elapsed().as_secs_f64();
                let mut emit = move |o: Output| {
                    if let Output::Event(e) = o {
                        to_sink(e);
                    }
                };
                client::translate(
                    &servers.stt,
                    key.expose(),
                    options,
                    audio,
                    &clock,
                    &mut NoMeter,
                    &mut emit,
                )
                .await?;
            }
            Some((voice, tts_speed)) => {
                let cfg = Speak {
                    stt: servers.stt,
                    tts: servers.tts,
                    api_key: key,
                    options,
                    voice,
                    flush: Flush::default(),
                    live: Arc::new(Mutex::new(Live {
                        tts_speed,
                        ..Live::default()
                    })),
                    replayers: Replayers::default(),
                    clock: Arc::new(move || start.elapsed().as_secs_f64()),
                    echo: None,
                    on_tokens: None,
                };
                speak::speak(
                    cfg,
                    audio,
                    Box::new(PitchSource::default()),
                    &mut || Box::new(NoMeter),
                    Box::new(|| Box::new(NoMeter)),
                    Arc::new(to_sink),
                )
                .await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::outcome;

    #[test]
    fn ctrl_c_wins_over_an_audio_error_and_an_audio_error_over_the_rest() {
        let audio = Some("mt-cli: the capture stopped".to_string());
        // an interrupted run stops at once, as main.py's `wait=not interrupted`, and ends normally
        assert_eq!(outcome(Ok(true), audio.clone()), Ok(true));
        assert_eq!(
            outcome(Ok(false), audio.clone()),
            Err("mt-cli: the capture stopped".into())
        );
        assert_eq!(
            outcome(Err("mt-cli: closed".into()), audio),
            Err("mt-cli: the capture stopped".into())
        );
        assert_eq!(outcome(Ok(false), None), Ok(false));
        assert_eq!(
            outcome(Err("mt-cli: closed".into()), None),
            Err("mt-cli: closed".into())
        );
    }
}
