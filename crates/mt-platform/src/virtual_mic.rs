use crate::Result;

/// The virtual cable driver's devices: a playback end apps play into and a recording end apps use as a mic.
pub trait VirtualMic: Send + Sync {
    /// The device (or a saved spec of it) is a virtual cable end, not real speakers or a mic.
    fn is_virtual(&self, device: &str) -> bool;
    /// One key for both ends of a cable.
    fn cable_key(&self, name: &str) -> Result<String>;
    /// The playback end of the cable whose recording end is given.
    fn cable_input(&self, recording_end: &str) -> Result<String>;
    /// The recording end (the mic a meeting app must use) of the cable whose playback end is given.
    fn cable_mic(&self, play_end: &str) -> Result<String>;
}
