//! `mt-cli`: `main.py`'s command line on the Rust core, so far `listen` and `speak` from a WAV file with Soniox.

mod env;
mod sink;
mod wav;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use clap::{Parser, Subcommand};
use mt_core::events::Event;
use mt_core::text::strip;
use mt_core::voices::Gender;
use mt_engine::soniox::Output;
use mt_engine::soniox::client::{self, Count, IN_RATE, Meter, Options, Server};
use mt_engine::soniox::speak::{
    self, Flush, GenderSource, Live, PitchStats, Replayers, SentencePitch, Speak,
};
use mt_engine::soniox::tts::TtsServer;

use crate::sink::Sink;

const MISSING_KEY: &str = "Missing SONIOX_API_KEY. Put it in .env (see .env.example).";

#[derive(Parser)]
#[command(name = "mt-cli", about = "Meeting translator PoC (Soniox)")]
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
        /// play a sentence that had to wait in the queue up to this much faster (needs an output device)
        #[arg(long, default_value_t = 1.0)]
        max_speed: f64,
        /// skip queued sentences once speech is this many seconds behind (needs an output device)
        #[arg(long, default_value_t = 0.0)]
        max_lag: f64,
    },
}

#[derive(clap::Args)]
struct Io {
    /// 16-bit PCM WAV instead of live audio (streamed in real time)
    #[arg(long)]
    file: Option<PathBuf>,
    /// comma-separated glossary terms
    #[arg(long)]
    terms: Option<String>,
    /// write timestamped events to this JSONL file
    #[arg(long, value_name = "FILE")]
    log: Option<PathBuf>,
}

/// Nothing is counted: usage records come with the `usage` port.
struct NoMeter;

impl Meter for NoMeter {
    fn add(&mut self, _count: Count) {}
    fn flush(&mut self, _error: Option<&str>) {}
}

/// No pitch is measured: the CLI reads one voice, never one per speaker or by gender.
struct NoPitch;

impl GenderSource for NoPitch {
    fn write(&mut self, _pcm: &[u8]) {}
    fn speech(&mut self, _speaker: &str, _start_ms: f64, _end_ms: f64) -> Vec<String> {
        Vec::new()
    }
    fn flush(&mut self) -> Vec<String> {
        Vec::new()
    }
    fn gender(&self, _speaker: Option<&str>) -> Option<Gender> {
        None
    }
    fn settled(&self, _speaker: Option<&str>) -> bool {
        false
    }
    fn stats(&self, _speaker: &str) -> PitchStats {
        PitchStats {
            hz: None,
            frames: 0,
            gender: None,
        }
    }
    fn sentence(&self, _start_ms: f64, _end_ms: f64) -> SentencePitch {
        SentencePitch {
            gender: None,
            hz: None,
            frames: 0,
        }
    }
    fn restart(&mut self) {}
}

/// What one run needs once its arguments are checked.
struct Run {
    speak: Option<(String, f64)>,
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

fn main() -> ExitCode {
    // main.py's mt.soniox reads these when imported, before load_env: a .env never changes them
    let stt = match Server::from_env() {
        Ok(s) => s,
        Err(e) => return fail(1, &format!("mt-cli: {e}")),
    };
    let tts = TtsServer::from_env();
    if let Some(path) = env::beside_exe()
        && let Err(e) = env::load(&path)
    {
        return fail(1, &format!("mt-cli: {e}"));
    }
    let (run, io, save_wav) = match Cli::parse().cmd {
        Cmd::Listen { src, dst, io } => (Run::new(None, src, dst, &io), io, None),
        Cmd::Speak {
            src,
            dst,
            io,
            out,
            voice,
            tts_speed,
            save_wav,
            max_speed: _,
            max_lag: _,
        } => {
            if out != "none" {
                return fail(
                    2,
                    "mt-cli: output devices are not ported yet; use --out none",
                );
            }
            (
                Run::new(Some((voice, tts_speed)), src, dst, &io),
                io,
                save_wav,
            )
        }
    };
    let Some(file) = io.file.clone() else {
        return fail(2, "mt-cli: live audio is not ported yet; give --file <WAV>");
    };
    let run = Run { file, ..run };
    let sink = match Sink::new(&run.src, &run.dst, io.log.as_deref(), save_wav.as_deref()) {
        Ok(s) => Arc::new(Mutex::new(s)),
        Err(e) => return fail(1, &format!("mt-cli: {e}")),
    };
    let result = run.go(&sink, stt, tts);
    sink.lock().unwrap_or_else(PoisonError::into_inner).close();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(1, &e),
    }
}

impl Run {
    fn new(speak: Option<(String, f64)>, src: String, dst: String, io: &Io) -> Run {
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
            speak,
            src,
            dst,
            file: PathBuf::new(),
            terms,
        }
    }

    /// The engine on the file until it ends or Ctrl-C; an error is the message to print.
    fn go(self, sink: &Arc<Mutex<Sink>>, stt: Server, tts: TtsServer) -> Result<(), String> {
        let key = std::env::var("SONIOX_API_KEY")
            .ok()
            .filter(|k| !k.is_empty())
            .ok_or(MISSING_KEY)?;
        let wav = wav::open(&self.file, IN_RATE)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("mt-cli: {e}"))?;
        runtime.block_on(async {
            tokio::select! {
                r = self.engine(key, wav, sink, stt, tts) => r.map_err(|e| format!("mt-cli: {e}")),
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
        stt: Server,
        tts: TtsServer,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let start = Instant::now();
        let audio = wav::source(wav, IN_RATE);
        let mut options = Options::new(&self.src, &self.dst);
        options.terms = self.terms;
        let to_sink = {
            let sink = Arc::clone(sink);
            move |e: Event| sink.lock().unwrap_or_else(PoisonError::into_inner).emit(e)
        };
        match self.speak {
            None => {
                let clock = move || start.elapsed().as_secs_f64();
                let mut emit = move |o: Output| {
                    if let Output::Event(e) = o {
                        to_sink(e);
                    }
                };
                client::translate(&stt, &key, options, audio, &clock, &mut NoMeter, &mut emit)
                    .await?;
            }
            Some((voice, tts_speed)) => {
                let cfg = Speak {
                    stt,
                    tts,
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
                };
                speak::speak(
                    cfg,
                    audio,
                    Box::new(NoPitch),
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
