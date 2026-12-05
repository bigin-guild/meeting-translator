use crate::Result;

/// A kind of device, as `mt/audio.py` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeviceKind {
    Mic,
    Loopback,
    Out,
}

impl DeviceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceKind::Mic => "mic",
            DeviceKind::Loopback => "loopback",
            DeviceKind::Out => "out",
        }
    }
}

/// Device names by kind, the default device first (`audio.devices()`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices {
    pub mic: Vec<String>,
    pub loopback: Vec<String>,
    pub out: Vec<String>,
}

impl Devices {
    pub fn of(&self, kind: DeviceKind) -> &[String] {
        match kind {
            DeviceKind::Mic => &self.mic,
            DeviceKind::Loopback => &self.loopback,
            DeviceKind::Out => &self.out,
        }
    }
}

/// What to capture. A device spec is `None` for the default device, else an index or part of a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureSource {
    Mic(Option<String>),
    /// What one output device plays.
    Loopback(Option<String>),
    /// Everything the system plays except this process's tree.
    System,
    /// Only one app's process tree, by exe name (`ms-teams.exe`).
    App(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CaptureKind {
    Mic,
    Loopback,
    System,
    App,
}

impl CaptureSource {
    pub fn kind(&self) -> CaptureKind {
        match self {
            CaptureSource::Mic(_) => CaptureKind::Mic,
            CaptureSource::Loopback(_) => CaptureKind::Loopback,
            CaptureSource::System => CaptureKind::System,
            CaptureSource::App(_) => CaptureKind::App,
        }
    }
}

/// A running capture; dropping it closes the device.
pub trait Capture: Send {
    /// Blocks for the next piece of PCM16 mono at the rate asked (about 100 ms); silence while nothing plays, so
    /// the stream stays continuous.
    fn read(&mut self) -> Result<Vec<u8>>;
}

/// An open input device at its own rate and channels; dropping it closes the device.
pub trait InputStream: Send {
    fn name(&self) -> &str;
    fn rate(&self) -> u32;
    fn channels(&self) -> u16;
    /// Blocks for the next ~10 ms of interleaved int16 frames; empty when nothing came for about 50 ms.
    fn read(&mut self) -> Result<Vec<i16>>;
}

/// Audio input: `audio.capture`, `proc_capture.capture`, `audio.devices`, `audio.device_name`.
pub trait AudioCapture: Send + Sync {
    /// Whether this platform can capture this kind at all (`proc_capture.supported()` for system and app).
    fn supports(&self, kind: CaptureKind) -> bool;
    fn devices(&self) -> Result<Devices>;
    /// The name of the device a spec means, without opening it.
    fn device_name(&self, kind: DeviceKind, spec: Option<&str>) -> Result<String>;
    /// Exe names of the known meeting apps running now.
    fn running_apps(&self) -> Result<Vec<String>>;
    fn capture(&self, source: &CaptureSource, rate: u32) -> Result<Box<dyn Capture>>;
    /// An input device (`Mic` kind) as it is, for the pipes that keep its format (`Passthrough`, `Relay`).
    fn input(&self, spec: Option<&str>) -> Result<Box<dyn InputStream>>;
}

/// An open output device; dropping it closes the device.
pub trait OutputStream: Send {
    fn name(&self) -> &str;
    fn rate(&self) -> u32;
    fn channels(&self) -> u16;
    /// Blocks until the interleaved int16 frames are queued on the device.
    fn write(&mut self, frames: &[i16]) -> Result<()>;
}

/// Audio output, the device `audio.Player` plays on.
pub trait AudioOutput: Send + Sync {
    /// `None` is the default output device.
    fn output(&self, spec: Option<&str>) -> Result<Box<dyn OutputStream>>;
    /// An output for a live pipe (`Passthrough`, `Relay`): a short device buffer, PortAudio's low latency, so what is
    /// written plays at once.
    fn live_output(&self, spec: Option<&str>) -> Result<Box<dyn OutputStream>> {
        self.output(spec)
    }
    /// The name of the system's default output device now, "" when there is none (`approute.default_device`).
    fn default_output(&self) -> Result<String>;
}
