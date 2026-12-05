//! `mt-cli`: `main.py`'s command line on the Rust core, so far `listen` and `speak` from a WAV file, with Soniox or
//! OpenAI realtime.

mod display;
mod env;
mod sink;
mod wav;

use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use clap::{Parser, Subcommand, ValueEnum};
use futures_util::StreamExt;
use mt_core::events::Event;
use mt_core::text::strip;
use mt_engine::openai_rt;
use mt_engine::soniox::Output;
use mt_engine::soniox::client::{self, Chunk, Count, Meter, Options, Server};
use mt_engine::soniox::speak::{self, Flush, Live, PitchSource, Replayers, Speak};
use mt_engine::soniox::tts::TtsServer;

use crate::sink::Sink;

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
        /// output device idx/name, 'speakers', or 'none' (only 'none' so far)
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
        /// play a sentence that had to wait in the queue up to this much faster (needs an output device; Soniox only)
        #[arg(long, default_value_t = 1.0)]
        max_speed: f64,
        /// skip queued sentences once speech is this many seconds behind (needs an output device; Soniox only)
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

/// What one run needs once its arguments are checked.
struct Run {
    engine: Engine,
    speak: Option<(String, f64)>,
    /// `--max-speed` and `--max-lag`; `listen` has neither.
    pacing: (f64, f64),
    src: String,
    dst: String,
    file: PathBuf,
    terms: Vec<String>,
}

/// Ctrl-C; never, when no handler can be installed (no console), rather than at once.
async fn interrupted() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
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
    let (mode, run, io, save_wav) = match Cli::parse().cmd {
        Cmd::Listen { src, dst, io } => (
            "listen",
            Run::new(None, (1.0, 0.0), src, dst, &io),
            io,
            None,
        ),
        Cmd::Speak {
            src,
            dst,
            io,
            out,
            voice,
            tts_speed,
            save_wav,
            max_speed,
            max_lag,
        } => {
            if out != "none" {
                return fail(
                    2,
                    "mt-cli: output devices are not ported yet; use --out none",
                );
            }
            let run = Run::new(
                Some((voice, tts_speed)),
                (max_speed, max_lag),
                src,
                dst,
                &io,
            );
            ("speak", run, io, save_wav)
        }
    };
    let Some(file) = io.file.clone() else {
        return fail(2, "mt-cli: live audio is not ported yet; give --file <WAV>");
    };
    let run = Run { file, ..run };
    // main.py compares the raw text with "auto", and an empty name is no log
    let log = match io.log.as_deref() {
        Some(AUTO_LOG) => match auto_log(mode) {
            Ok(path) => Some(path),
            Err(e) => return fail(1, &e),
        },
        None | Some("") => None,
        Some(name) => Some(PathBuf::from(name)),
    };
    let sink = match Sink::new(&run.src, &run.dst, log.as_deref(), save_wav.as_deref()) {
        Ok(s) => Arc::new(Mutex::new(s)),
        Err(e) => return fail(1, &format!("mt-cli: {e}")),
    };
    let result = run.go(&sink, servers);
    sink.lock().unwrap_or_else(PoisonError::into_inner).close();
    match result {
        Ok(()) => ExitCode::SUCCESS,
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
            file: PathBuf::new(),
            terms,
        }
    }

    /// The engine on the file until it ends or Ctrl-C; an error is the message to print.
    fn go(self, sink: &Arc<Mutex<Sink>>, servers: Servers) -> Result<(), String> {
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
        let wav = wav::open(&self.file, rate)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("mt-cli: {e}"))?;
        runtime.block_on(async {
            tokio::select! {
                r = self.engine(key, wav, sink, servers) => r.map_err(|e| format!("mt-cli: {e}")),
                // as main.py on KeyboardInterrupt: the engine stops, the sink is closed, the run ends normally
                () = interrupted() => Ok(()),
            }
        })
    }

    async fn engine(
        self,
        key: String,
        wav: wav::Wav,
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
            // a WAV file never asks the engine to finalize
            let audio = wav::source(wav, openai_rt::IN_RATE).filter_map(|chunk| async move {
                match chunk {
                    Ok(Chunk::Audio(pcm)) => Some(Ok(pcm)),
                    Ok(Chunk::Finalize) => None,
                    Err(e) => Some(Err(e)),
                }
            });
            let mut emit = to_sink;
            openai_rt::translate(&servers.rt, &key, options, audio, &mut emit).await?;
            return Ok(());
        }
        let audio = wav::source(wav, client::IN_RATE);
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
                    &key,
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
