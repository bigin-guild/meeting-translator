//! The first run's check for the virtual cable the Speak direction plays into (F-60): the device list read, nothing
//! opened or changed.

use std::sync::Arc;

use mt_platform::AudioCapture;
use mt_platform::device::{cable_mic, is_virtual_mic};
use serde::Serialize;

const NOT_READ: &str = "Không đọc được danh sách thiết bị âm thanh.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum CableStatus {
    /// A cable's playback end and its recording end, by name.
    Found {
        play: String,
        record: String,
    },
    Missing,
    Error {
        message: &'static str,
    },
}

/// The audio the cable commands read.
#[derive(Clone)]
pub struct Cable(pub Arc<dyn AudioCapture>);

/// The first virtual cable among the outputs with its recording end among the mics.
pub fn status(audio: &dyn AudioCapture) -> CableStatus {
    let Ok(devices) = audio.devices() else {
        return CableStatus::Error { message: NOT_READ };
    };
    devices
        .out
        .iter()
        .filter(|o| is_virtual_mic(o) && o.to_lowercase().contains("input"))
        .find_map(|o| {
            cable_mic(&devices.out, &devices.mic, o)
                .ok()
                .map(|record| CableStatus::Found {
                    play: o.clone(),
                    record,
                })
        })
        .unwrap_or(CableStatus::Missing)
}
