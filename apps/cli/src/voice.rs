//! `audio.Player` for `--out`: the translated voice on an output device, paced by `--max-speed` and `--max-lag`.

use std::io;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Instant;

use mt_dsp::{Pacing, Player, Sink};
use mt_platform::{AudioOutput, OutputStream};

/// The voice's rate as both engines send it.
const IN_RATE: u32 = 24000;

/// `audio.Player(spec, max_speed=…, max_lag=…)`: no target lag.
pub fn pacing(max_speed: f64, max_lag: f64) -> Pacing {
    Pacing {
        target_lag: 0.0,
        max_speed,
        max_lag,
    }
}

struct Device(Box<dyn OutputStream>);

impl Sink for Device {
    fn write(&mut self, frames: &[i16]) -> io::Result<()> {
        self.0.write(frames).map_err(io::Error::other)
    }
}

/// The player and the thread that plays it.
pub struct Voice {
    player: Player,
    playback: Option<JoinHandle<()>>,
}

impl Voice {
    /// Opens the device `spec` means (`"speakers"`: the default output) and starts playing; an error is the device's
    /// message as `mt/audio.py` words it.
    pub fn open(output: &dyn AudioOutput, spec: &str, pacing: Pacing) -> Result<Voice, String> {
        let stream = output
            .output((spec != "speakers").then_some(spec))
            .map_err(|e| e.to_string())?;
        let (rate, channels) = (stream.rate(), stream.channels());
        let t0 = Instant::now();
        let (player, playback) = Player::new(
            IN_RATE,
            rate,
            channels,
            pacing,
            Box::new(Device(stream)),
            Arc::new(move || t0.elapsed().as_secs_f64()),
        )
        .map_err(|e| format!("mt-cli: {e}"))?;
        let playback = thread::Builder::new()
            .name("player".into())
            .spawn(move || {
                if let Err(e) = playback.run() {
                    eprintln!("[audio] player: {e}");
                }
            })
            .map_err(|e| format!("mt-cli: {e}"))?;
        Ok(Voice {
            player,
            playback: Some(playback),
        })
    }

    /// PCM16 little-endian mono at 24 kHz.
    pub fn write(&self, pcm: &[u8]) {
        let samples: Vec<i16> = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        self.player.write(&samples, 0);
    }

    pub fn start_sentence(&self) {
        self.player.start_sentence(0);
    }

    pub fn end_sentence(&self) {
        self.player.end_sentence(0);
    }

    /// `wait` plays what is queued first; otherwise it is dropped and playback stops now.
    pub fn close(&mut self, wait: bool) {
        self.player.close(wait);
        if let Some(t) = self.playback.take() {
            let _ = t.join();
        }
    }
}
