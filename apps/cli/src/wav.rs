//! `mt/audio.py`'s `wav_source`: a PCM16 WAV streamed at real-time pace, then a short silent tail so the last sentence
//! is endpointed before the stream closes.

use std::fs::File;
use std::io::{BufReader, ErrorKind};
use std::path::Path;
use std::time::Duration;

use futures_util::{Stream, stream};
use hound::{SampleFormat, WavIntoSamples, WavReader};
use mt_dsp::Resampler;
use mt_engine::soniox::client::{AudioError, Chunk};
use tokio::time::{Instant, sleep, sleep_until};

const CHUNK_MS: u32 = 100;
const STEP: Duration = Duration::from_millis(CHUNK_MS as u64);
/// `int(tail_s / step)` for `tail_s` = 2.0.
const TAIL_CHUNKS: u32 = 20;
pub const NOT_16_BIT: &str =
    "WAV must be 16-bit PCM (ffmpeg -i in.m4a -ac 1 -ar 16000 -c:a pcm_s16le out.wav)";

pub struct Wav {
    samples: WavIntoSamples<BufReader<File>, i16>,
    resampler: Resampler,
    per_chunk: usize,
}

/// Opens a 16-bit integer PCM WAV to be streamed as `out_rate` mono.
pub fn open(path: &Path, out_rate: u32) -> Result<Wav, String> {
    let reader = WavReader::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let spec = reader.spec();
    if spec.bits_per_sample != 16 || spec.sample_format != SampleFormat::Int {
        return Err(NOT_16_BIT.into());
    }
    let resampler = Resampler::new(spec.sample_rate, spec.channels, out_rate)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let frames = (u64::from(spec.sample_rate) * u64::from(CHUNK_MS) / 1000) as usize;
    Ok(Wav {
        samples: reader.into_samples(),
        resampler,
        per_chunk: frames * usize::from(spec.channels),
    })
}

struct State {
    wav: Wav,
    silence: Vec<u8>,
    t0: Option<Instant>,
    sent: u32,
    /// The file ended before its header said it would.
    cut: bool,
    tail: Option<u32>,
}

/// The file ran out of bytes; hound says so with an `Other` error of its own words.
fn ended_early(e: &std::io::Error) -> bool {
    e.kind() == ErrorKind::UnexpectedEof
        || (e.kind() == ErrorKind::Other && e.to_string() == "Failed to read enough bytes.")
}

fn le_bytes(pcm: &[i16]) -> Vec<u8> {
    pcm.iter().flat_map(|s| s.to_le_bytes()).collect()
}

/// The file's audio in 100 ms chunks, each due `n * 100 ms` after the first, then 2 s of silence in 100 ms chunks.
pub fn source(wav: Wav, out_rate: u32) -> impl Stream<Item = Result<Chunk, AudioError>> + Send {
    let silence = vec![0; (out_rate * 2 * CHUNK_MS / 1000) as usize];
    let state = State {
        wav,
        silence,
        t0: None,
        sent: 0,
        cut: false,
        tail: None,
    };
    stream::unfold(Some(state), |state| async move {
        let mut s = state?;
        loop {
            match s.tail {
                None => {
                    let t0 = *s.t0.get_or_insert_with(Instant::now);
                    if s.sent > 0 {
                        sleep_until(t0 + STEP * s.sent).await;
                    }
                    let mut pcm = Vec::with_capacity(s.wav.per_chunk);
                    let want = if s.cut { 0 } else { s.wav.per_chunk };
                    for sample in s.wav.samples.by_ref().take(want) {
                        match sample {
                            Ok(v) => pcm.push(v),
                            // a file shorter than its header says ends where it ends, as wave.readframes reads it
                            Err(hound::Error::IoError(e)) if ended_early(&e) => {
                                s.cut = true;
                                break;
                            }
                            Err(e) => return Some((Err(e.into()), None)),
                        }
                    }
                    if pcm.is_empty() {
                        s.tail = Some(0);
                        continue;
                    }
                    s.sent += 1;
                    return match s.wav.resampler.process(&pcm) {
                        Ok(out) => Some((Ok(Chunk::Audio(le_bytes(&out))), Some(s))),
                        Err(e) => Some((Err(e.into()), None)),
                    };
                }
                Some(k) => {
                    if k > 0 {
                        sleep(STEP).await;
                    }
                    if k == TAIL_CHUNKS {
                        return None;
                    }
                    s.tail = Some(k + 1);
                    let silence = s.silence.clone();
                    return Some((Ok(Chunk::Audio(silence)), Some(s)));
                }
            }
        }
    })
}
