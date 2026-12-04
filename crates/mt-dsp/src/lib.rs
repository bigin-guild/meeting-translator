//! Audio signal processing, ported from the Python `mt` modules.

pub mod echo;
mod levels;
pub mod pitch;
mod player;
mod resample;
mod wsola;

pub use levels::{
    AutoLevel, Gate, OwnVoice, TRANSLATE_WAIT_S, Translating, VoiceGate, VoiceGateParams, amplify,
    own_voice_off, rms,
};
pub use player::{
    BLOCK_S, DUCK, EchoRef, Monotonic, OnPlayed, PAN, Pacing, Playback, Player, Recorder, Sink,
};
pub use resample::{FloatStream, ResampleError, Resampler};
pub use wsola::stretch;
