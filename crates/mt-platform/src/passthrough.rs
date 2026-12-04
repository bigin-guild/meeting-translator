use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use mt_dsp::{AutoLevel, FloatStream, Gate, Monotonic, OwnVoice, ResampleError, VoiceGate};

use crate::{AudioCapture, AudioOutput, InputStream, OutputStream, PlatformError, Result};

/// Whether your own voice is off now (the push-to-translate key held), asked once per block.
pub type Closed = Arc<dyn Fn() -> bool + Send + Sync>;

// An audio thread that panicked holding the core must not stop the other one for good.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn resample_failed(e: ResampleError) -> PlatformError {
    PlatformError::Failed(e.to_string())
}

pub(crate) fn channels(n: u16, what: &str) -> Result<usize> {
    if n == 0 {
        return Err(PlatformError::Failed(format!("{what} has no channels")));
    }
    Ok(usize::from(n))
}

// numpy's `np.frombuffer(data, np.int16).astype(np.float32) / 32768`
pub(crate) fn to_float(pcm: &[i16]) -> impl Iterator<Item = f32> + '_ {
    pcm.iter().map(|&s| f32::from(s) / 32768.0)
}

// A thread that runs until it is dropped: the flag it is given turns true, then it is joined.
pub(crate) struct Worker {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Worker {
    pub(crate) fn spawn(run: impl FnOnce(&AtomicBool) + Send + 'static) -> Worker {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = thread::spawn(move || run(&flag));
        Worker {
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

// Reads an input until stopped, handing each block to `heard`; a failure is said once and ends the thread.
pub(crate) fn spawn_input(
    mut input: Box<dyn InputStream>,
    what: &'static str,
    mut heard: impl FnMut(&[i16]) -> Result<()> + Send + 'static,
) -> Worker {
    Worker::spawn(move |stop| {
        while !stop.load(Ordering::Relaxed) {
            let done = match input.read() {
                Ok(pcm) if pcm.is_empty() => Ok(()),
                Ok(pcm) => heard(&pcm),
                Err(e) => Err(e),
            };
            if let Err(e) = done {
                eprintln!("[audio] {what}: {e}");
                break;
            }
        }
    })
}

// Writes the blocks `next` makes until stopped; the device's blocking write paces it.
pub(crate) fn spawn_output(
    mut output: Box<dyn OutputStream>,
    what: &'static str,
    mut next: impl FnMut(usize) -> Vec<i16> + Send + 'static,
) -> Worker {
    // 10 ms, PortAudio's frames_per_buffer here; at least one frame, or an empty write would spin
    let frames = ((output.rate() / 100) as usize).max(1);
    Worker::spawn(move |stop| {
        while !stop.load(Ordering::Relaxed) {
            if let Err(e) = output.write(&next(frames)) {
                eprintln!("[audio] {what}: {e}");
                break;
            }
        }
    })
}

/// `Passthrough`'s processing without devices: the mic's blocks in, the output's blocks out.
pub struct PassthroughCore {
    in_ch: usize,
    out_ch: usize,
    gain: f64,
    rs: Option<FloatStream>,
    gate: Gate,
    voice_gate: VoiceGate,
    level: AutoLevel,
    buf: VecDeque<f32>,
    max_lag: usize,
}

impl PassthroughCore {
    /// A slow output drops old audio instead of drifting behind.
    pub const MAX_LAG_S: f64 = 0.12;

    pub fn new(
        in_rate: u32,
        in_channels: u16,
        rate: u32,
        out_channels: u16,
        gain: f64,
    ) -> Result<Self> {
        let rs = if in_rate == rate {
            None
        } else {
            Some(FloatStream::new(in_rate, rate).map_err(resample_failed)?)
        };
        Ok(PassthroughCore {
            in_ch: channels(in_channels, "the mic")?,
            out_ch: channels(out_channels, "the output")?,
            gain,
            rs,
            gate: Gate::new(rate),
            voice_gate: VoiceGate::new(rate),
            level: AutoLevel::new(),
            buf: VecDeque::new(),
            max_lag: (Self::MAX_LAG_S * f64::from(rate)) as usize,
        })
    }

    /// One block of interleaved mic frames, through the `OwnVoice` chain into the buffer.
    pub fn heard(&mut self, pcm: &[i16], own: &OwnVoice) -> Result<()> {
        let mut x: Vec<f32> = to_float(pcm).collect();
        if self.in_ch > 1 {
            let n = self.in_ch as f32;
            x = x
                .chunks_exact(self.in_ch)
                .map(|f| f[1..].iter().fold(f[0], |a, &b| a + b) / n)
                .collect();
        }
        if let Some(rs) = self.rs.as_mut() {
            x = rs.process(&x).map_err(resample_failed)?;
        }
        let mut learn = true;
        if own.reduce_room {
            x = self.voice_gate.apply(&x);
            learn = self.voice_gate.is_open();
        }
        if own.auto_level {
            x = self.level.apply(&x, learn);
        }
        self.buf.extend(x);
        let extra = self.buf.len().saturating_sub(self.max_lag);
        self.buf.drain(..extra);
        Ok(())
    }

    /// The next `frames` frames for the output, silence where the buffer runs short; `now` is the monotonic clock.
    pub fn play(&mut self, frames: usize, closed: bool, now: f64, own: &OwnVoice) -> Vec<i16> {
        let take = frames.min(self.buf.len());
        let mut x: Vec<f32> = self.buf.drain(..take).collect();
        x.resize(frames, 0.0);
        let k = self.gain * own.volume;
        let mut y: Vec<f64> = self
            .gate
            .apply(&x, closed, now)
            .into_iter()
            .map(|v| v * k)
            .collect();
        // np.abs(x).max(): NaN wins, and then the limiter does not run
        let peak = y.iter().fold(0.0f64, |m, v| {
            if m.is_nan() || v.is_nan() {
                f64::NAN
            } else {
                m.max(v.abs())
            }
        });
        if peak > AutoLevel::LIMIT {
            let scale = AutoLevel::LIMIT / peak;
            y.iter_mut().for_each(|v| *v *= scale);
        }
        y.iter()
            .flat_map(|v| {
                let s = (v * 32767.0).clamp(-32768.0, 32767.0) as i16;
                std::iter::repeat_n(s, self.out_ch)
            })
            .collect()
    }

    /// Frames waiting to be played.
    pub fn buffered(&self) -> usize {
        self.buf.len()
    }
}

/// Your own voice from the mic straight to an output device (the virtual cable) while `closed()` is false: full
/// quality and little delay, apart from the 16 kHz stream sent for translation.
pub struct Passthrough {
    names: (String, String),
    _threads: [Worker; 2],
}

impl Passthrough {
    /// `mic` and `out` are device specs (`None` the default; `out` may be `"speakers"`, the default too); `own` is
    /// read at every block, so a settings change applies at once.
    pub fn open<A: AudioCapture + AudioOutput + ?Sized>(
        audio: &A,
        mic: Option<&str>,
        out: Option<&str>,
        closed: Closed,
        gain: f64,
        own: Arc<Mutex<OwnVoice>>,
        clock: Monotonic,
    ) -> Result<Passthrough> {
        let out = out.filter(|o| *o != "speakers");
        let input = audio.input(mic)?;
        let output = audio.live_output(out)?;
        let core = PassthroughCore::new(
            input.rate(),
            input.channels(),
            output.rate(),
            output.channels(),
            gain,
        )?;
        let names = (input.name().to_string(), output.name().to_string());
        let core = Arc::new(Mutex::new(core));
        let (heard_core, heard_own) = (core.clone(), own.clone());
        let reader = spawn_input(input, "passthrough", move |pcm| {
            let own = *lock(&heard_own);
            lock(&heard_core).heard(pcm, &own)
        });
        let player = spawn_output(output, "passthrough", move |frames| {
            let own = *lock(&own);
            let (shut, now) = (closed(), clock());
            lock(&core).play(frames, shut, now, &own)
        });
        eprintln!("[audio] passthrough: {} -> {}", names.0, names.1);
        Ok(Passthrough {
            names,
            _threads: [reader, player],
        })
    }

    /// (mic, output) device names.
    pub fn names(&self) -> (&str, &str) {
        (&self.names.0, &self.names.1)
    }

    /// Stops both threads and closes the devices; dropping does the same.
    pub fn close(self) {}
}
