use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use mt_dsp::FloatStream;

use crate::device::cable_key;
use crate::passthrough::{
    Worker, channels, lock, resample_failed, spawn_input, spawn_output, to_float,
};
use crate::{AudioCapture, AudioOutput, DeviceKind, PlatformError, Result};

/// The level of the original sound ("Giọng gốc", 0..1), asked once per block on the audio thread: keep it quick.
pub type Level = Arc<dyn Fn() -> f64 + Send + Sync>;
/// Puts our own mixer level back to 100 %, returning the level it was at (`volume.raise_own`), or `None`.
pub type RaiseOwn = Arc<dyn Fn() -> Option<f64> + Send + Sync>;

/// What `Relay::follow_default` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Followed {
    /// The sound plays on this device now.
    Moved(String),
    /// The default device is not among the outputs; said once.
    Unknown(String),
}

/// `Relay`'s processing without devices: the cable's blocks in, the output's blocks out, stereo kept.
pub struct RelayCore {
    in_rate: u32,
    in_ch: usize,
    ch: usize,
    out_ch: usize,
    rs: Vec<FloatStream>,
    step: f64,
    g: f64,
    buf: VecDeque<f32>,
    max_lag: usize,
}

impl RelayCore {
    /// A slow output drops old audio instead of drifting behind.
    pub const MAX_LAG_S: f64 = 0.12;
    /// About this long from one level to the next.
    pub const RAMP_S: f64 = 0.05;

    /// `level` is the level the sound starts at, as read when the relay opens.
    pub fn new(
        in_rate: u32,
        in_channels: u16,
        rate: u32,
        out_channels: u16,
        level: f64,
    ) -> Result<Self> {
        let in_ch = channels(in_channels, "the cable")?;
        let mut core = RelayCore {
            in_rate,
            in_ch,
            ch: if in_ch >= 2 { 2 } else { 1 },
            out_ch: 1,
            rs: Vec::new(),
            step: 1.0,
            g: level,
            buf: VecDeque::new(),
            max_lag: 0,
        };
        core.set_output(rate, out_channels)?;
        Ok(core)
    }

    /// Plays on another device from now on: its rate and channels, a resampler to it, an empty buffer.
    pub fn set_output(&mut self, rate: u32, out_channels: u16) -> Result<()> {
        let out_ch = channels(out_channels, "the output")?;
        // libsoxr filters each channel on its own, so one mono stream per channel gives the stereo stream's samples
        let rs = if self.in_rate == rate {
            Vec::new()
        } else {
            (0..self.ch)
                .map(|_| FloatStream::new(self.in_rate, rate).map_err(resample_failed))
                .collect::<Result<_>>()?
        };
        self.out_ch = out_ch;
        self.rs = rs;
        self.step = 1.0 / ((Self::RAMP_S * f64::from(rate)) as i64).max(1) as f64;
        self.buf.clear();
        self.max_lag = (Self::MAX_LAG_S * f64::from(rate)) as usize;
        Ok(())
    }

    /// One block of interleaved frames from the cable.
    pub fn heard(&mut self, pcm: &[i16]) -> Result<()> {
        let all: Vec<f32> = to_float(pcm).collect();
        let n = self.in_ch as f32;
        let mut x: Vec<f32> = Vec::with_capacity(all.len() / self.in_ch * self.ch);
        for f in all.chunks_exact(self.in_ch) {
            if self.ch == 2 {
                x.extend_from_slice(&f[..2]);
            } else {
                x.push(f[1..].iter().fold(f[0], |a, &b| a + b) / n);
            }
        }
        if !self.rs.is_empty() {
            let ch = self.ch;
            let mut outs = Vec::with_capacity(ch);
            for (c, rs) in self.rs.iter_mut().enumerate() {
                let one: Vec<f32> = x.iter().skip(c).step_by(ch).copied().collect();
                outs.push(rs.process(&one).map_err(resample_failed)?);
            }
            let len = outs.iter().map(Vec::len).min().unwrap_or(0);
            x = (0..len)
                .flat_map(|i| outs.iter().map(move |o| o[i]))
                .collect();
        }
        self.buf.extend(x);
        let extra = self.buf.len().saturating_sub(self.max_lag * self.ch);
        self.buf.drain(..extra);
        Ok(())
    }

    // n per-sample gains from the level now to `level`, at most RAMP_S per full swing; float32 as numpy's.
    fn gains(&mut self, n: usize, level: f64) -> Vec<f32> {
        // min(1.0, max(0.0, level)) in Python's argument order: NaN gives 0
        let target = if level > 0.0 { level } else { 0.0 };
        let target = if target < 1.0 { target } else { 1.0 };
        if target == self.g || n == 0 {
            return vec![self.g as f32; n];
        }
        let step = (if target > self.g {
            self.step
        } else {
            -self.step
        }) as f32;
        let (g, lo, hi) = (
            self.g as f32,
            self.g.min(target) as f32,
            self.g.max(target) as f32,
        );
        let ramp: Vec<f32> = (1..=n)
            .map(|k| (g + k as f32 * step).max(lo).min(hi))
            .collect();
        self.g = f64::from(ramp[n - 1]);
        ramp
    }

    /// The next `frames` frames for the output at `level` (clamped to 0..1, ramped), silence where the buffer runs
    /// short: mono on every channel, stereo into the first two, or the mean of the two on a mono output.
    pub fn play(&mut self, frames: usize, level: f64) -> Vec<i16> {
        let ch = self.ch;
        let take = frames.min(self.buf.len() / ch) * ch;
        let mut x: Vec<f32> = self.buf.drain(..take).collect();
        x.resize(frames * ch, 0.0);
        let gains = self.gains(frames, level);
        let pcm: Vec<i16> = x
            .chunks_exact(ch)
            .zip(&gains)
            .flat_map(|(f, &g)| {
                f.iter()
                    .map(move |&v| (v * g * 32767.0).clamp(-32768.0, 32767.0) as i16)
            })
            .collect();
        let out_ch = self.out_ch;
        if out_ch == ch {
            return pcm;
        }
        let mut wide = Vec::with_capacity(frames * out_ch);
        for f in pcm.chunks_exact(ch) {
            if ch == 1 {
                wide.extend(std::iter::repeat_n(f[0], out_ch));
            } else if out_ch == 1 {
                wide.push(((f64::from(f[0]) + f64::from(f[1])) / 2.0) as i16);
            } else {
                wide.extend_from_slice(f);
                wide.extend(std::iter::repeat_n(0, out_ch - 2));
            }
        }
        wide
    }

    /// Frames waiting to be played.
    pub fn buffered(&self) -> usize {
        self.buf.len() / self.ch
    }
}

struct Switch {
    closed: bool,
    out_name: String,
    unknown: String,
    raised: Option<f64>,
    output: Option<Worker>,
}

/// The original sound, from the recording end of a virtual cable to the speakers, at a level of the app's own
/// ("Giọng gốc"). With the default output it can follow a new Windows default while it runs.
pub struct Relay {
    capture: Arc<dyn AudioCapture>,
    output: Arc<dyn AudioOutput>,
    core: Arc<Mutex<RelayCore>>,
    level: Level,
    raise_own: RaiseOwn,
    follow: bool,
    cable: String,
    input: Mutex<Option<Worker>>,
    switch: Mutex<Switch>,
}

// The output device that is the default now (exactly one of the outputs), or None.
fn default_dst(
    capture: &dyn AudioCapture,
    output: &dyn AudioOutput,
    name: Option<String>,
) -> Result<Option<String>> {
    let name = match name {
        Some(n) => n,
        None => match output.default_output() {
            Ok(n) => n,
            Err(_) => return Ok(None),
        },
    };
    if name.is_empty() {
        return Ok(None);
    }
    Ok(capture.devices()?.out.into_iter().find(|d| *d == name))
}

impl Relay {
    /// `cable` is the cable's recording end (a device spec); `out` a device spec, `None` or `"speakers"` for the
    /// default output, which `follow_default` then follows.
    pub fn open<A: AudioCapture + AudioOutput + 'static>(
        audio: Arc<A>,
        cable: &str,
        out: Option<&str>,
        level: Level,
        raise_own: RaiseOwn,
    ) -> Result<Relay> {
        let capture: Arc<dyn AudioCapture> = audio.clone();
        let output: Arc<dyn AudioOutput> = audio;
        let follow = matches!(out, None | Some("speakers"));
        let src = capture.device_name(DeviceKind::Mic, Some(cable))?;
        let dst = match follow {
            true => default_dst(&*capture, &*output, None)?,
            false => None,
        };
        let dst = match dst {
            Some(d) => d,
            None => capture.device_name(DeviceKind::Out, if follow { None } else { out })?,
        };
        if cable_key(&src) == cable_key(&dst) {
            return Err(PlatformError::Failed(format!(
                "Âm thanh gốc không thể phát lại vào chính cáp {dst}: chọn loa hoặc tai nghe thật ở mục \
                 “Phát giọng dịch vào” (tab Thiết bị)."
            )));
        }
        let input = capture.input(Some(cable))?;
        let g = level();
        let stream = output.live_output(Some(&dst))?;
        let core = RelayCore::new(
            input.rate(),
            input.channels(),
            stream.rate(),
            stream.channels(),
            g,
        )?;
        let ch = core.ch;
        let core = Arc::new(Mutex::new(core));
        let names = (input.name().to_string(), stream.name().to_string());
        let player = Self::player(&core, &level, stream);
        let heard = core.clone();
        let reader = spawn_input(input, "relay", move |pcm| lock(&heard).heard(pcm));
        let raised = raise_own();
        eprintln!("[audio] relay: {} -> {} ({ch} ch)", names.0, names.1);
        Ok(Relay {
            capture,
            output,
            core,
            level,
            raise_own,
            follow,
            cable: names.0,
            input: Mutex::new(Some(reader)),
            switch: Mutex::new(Switch {
                closed: false,
                out_name: names.1,
                unknown: String::new(),
                raised,
                output: Some(player),
            }),
        })
    }

    fn player(
        core: &Arc<Mutex<RelayCore>>,
        level: &Level,
        stream: Box<dyn crate::OutputStream>,
    ) -> Worker {
        let (core, level) = (core.clone(), level.clone());
        spawn_output(stream, "relay", move |frames| {
            let target = level();
            lock(&core).play(frames, target)
        })
    }

    // Plays on `dst` from now on; the caller has stopped the output before.
    fn open_out(&self, dst: &str) -> Result<(Worker, String)> {
        let stream = self.output.live_output(Some(dst))?;
        lock(&self.core).set_output(stream.rate(), stream.channels())?;
        let name = stream.name().to_string();
        Ok((Self::player(&self.core, &self.level, stream), name))
    }

    /// (cable, output) device names.
    pub fn names(&self) -> (String, String) {
        (self.cable.clone(), lock(&self.switch).out_name.clone())
    }

    /// Our mixer level before it was put back to 100 % on the device played now, or `None`.
    pub fn raised(&self) -> Option<f64> {
        lock(&self.switch).raised
    }

    /// With the default output: when the system default changed since the last call, plays there. `Unknown` when
    /// that device is not among the outputs (said once); `None` when there is nothing to do, also for the cable
    /// itself as the default. A device that fails to open: back on the old one, the error returned, not tried again.
    pub fn follow_default(&self) -> Result<Option<Followed>> {
        if !self.follow {
            return Ok(None);
        }
        let mut sw = lock(&self.switch);
        if sw.closed {
            return Ok(None);
        }
        let Ok(name) = self.output.default_output() else {
            return Ok(None);
        };
        if name.is_empty()
            || name == sw.out_name
            || name == sw.unknown
            || cable_key(&name) == cable_key(&self.cable)
        {
            return Ok(None);
        }
        let Some(dst) = default_dst(&*self.capture, &*self.output, Some(name.clone()))? else {
            sw.unknown = name.clone();
            return Ok(Some(Followed::Unknown(name)));
        };
        sw.output = None;
        let (player, played) = match self.open_out(&dst) {
            Ok(opened) => opened,
            Err(e) => {
                sw.unknown = name;
                let back = sw.out_name.clone();
                let (player, _) = self.open_out(&back)?;
                sw.output = Some(player);
                return Err(e);
            }
        };
        sw.output = Some(player);
        sw.out_name = played.clone();
        sw.unknown.clear();
        sw.raised = (self.raise_own)();
        eprintln!("[audio] relay: now -> {played}");
        Ok(Some(Followed::Moved(played)))
    }

    /// Stops both threads and closes the devices; `follow_default` does nothing after it. Dropping does the same.
    pub fn close(&self) {
        let player = {
            let mut sw = lock(&self.switch);
            sw.closed = true;
            sw.output.take()
        };
        drop(player);
        drop(lock(&self.input).take());
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.close();
    }
}
