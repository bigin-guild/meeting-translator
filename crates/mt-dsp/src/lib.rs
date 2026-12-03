//! Audio signal processing, ported from the Python `mt` modules.

mod levels;
mod resample;
mod wsola;

pub use levels::{
    AutoLevel, Gate, OwnVoice, TRANSLATE_WAIT_S, Translating, VoiceGate, VoiceGateParams, amplify,
    own_voice_off,
};
pub use resample::{ResampleError, Resampler};
pub use wsola::stretch;
