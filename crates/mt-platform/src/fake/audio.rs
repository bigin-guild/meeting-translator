use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use super::{find, lock};
use crate::{
    AudioCapture, AudioOutput, Capture, CaptureKind, CaptureSource, DeviceKind, Devices,
    InputStream, OutputStream, PlatformError, Result,
};

/// Devices, captures, inputs and outputs: captures read what the test fed per kind, inputs what it fed per device,
/// outputs keep what was written and take as long to write as the frames last, as a device does.
#[derive(Clone, Default)]
pub struct FakeAudio {
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    devices: Devices,
    apps: Vec<String>,
    unsupported: BTreeSet<CaptureKind>,
    refused: BTreeSet<String>,
    fed: BTreeMap<CaptureKind, VecDeque<Vec<u8>>>,
    opened: Vec<(CaptureSource, u32)>,
    format: Option<(u32, u16)>,
    played: BTreeMap<String, Vec<i16>>,
    input_format: Option<(u32, u16)>,
    input_fed: BTreeMap<String, VecDeque<Vec<i16>>>,
    default_output: Option<String>,
    outputs: Vec<String>,
}

impl State {
    fn resolve(&self, kind: DeviceKind, spec: Option<&str>) -> Result<String> {
        let names = self.devices.of(kind);
        let found = match spec {
            None => names.first(),
            Some(s) => find(names, s),
        };
        let name = found.ok_or_else(|| {
            PlatformError::Failed(match spec {
                Some(s) => format!("No '{}' device matching '{s}'.", kind.as_str()),
                None => format!("No '{}' device.", kind.as_str()),
            })
        })?;
        Ok(name.clone())
    }

    fn open(&self, kind: DeviceKind, spec: Option<&str>) -> Result<String> {
        let name = self.resolve(kind, spec)?;
        self.allowed(&name)?;
        Ok(name)
    }

    fn allowed(&self, name: &str) -> Result<()> {
        if self.refused.contains(name) {
            return Err(PlatformError::Failed(format!("'{name}' refused to open")));
        }
        Ok(())
    }
}

impl FakeAudio {
    pub fn new(devices: Devices) -> Self {
        let fake = Self::default();
        lock(&fake.state).devices = devices;
        fake
    }

    /// The devices from now on, as when one is plugged in or the default changes.
    pub fn set_devices(&self, devices: Devices) {
        lock(&self.state).devices = devices;
    }

    pub fn set_running_apps(&self, apps: &[&str]) {
        lock(&self.state).apps = apps.iter().map(|a| a.to_string()).collect();
    }

    /// This platform cannot capture this kind.
    pub fn unsupported(&self, kind: CaptureKind) {
        lock(&self.state).unsupported.insert(kind);
    }

    /// Opening this device (or app) fails from now on.
    pub fn refuse(&self, name: &str) {
        lock(&self.state).refused.insert(name.to_string());
    }

    /// The next piece a capture of this kind reads.
    pub fn feed(&self, kind: CaptureKind, chunk: Vec<u8>) {
        lock(&self.state)
            .fed
            .entry(kind)
            .or_default()
            .push_back(chunk);
    }

    /// Rate and channels of the outputs opened from now on (48 kHz stereo until set).
    pub fn set_output_format(&self, rate: u32, channels: u16) {
        lock(&self.state).format = Some((rate, channels));
    }

    /// Rate and channels of the inputs opened from now on (48 kHz mono until set).
    pub fn set_input_format(&self, rate: u32, channels: u16) {
        lock(&self.state).input_format = Some((rate, channels));
    }

    /// The next block of interleaved frames an input of this device (its full name) reads.
    pub fn feed_input(&self, device: &str, frames: Vec<i16>) {
        lock(&self.state)
            .input_fed
            .entry(device.to_string())
            .or_default()
            .push_back(frames);
    }

    /// What `default_output` says from now on (the first output device until set), even a name not listed.
    pub fn set_default_output(&self, name: &str) {
        lock(&self.state).default_output = Some(name.to_string());
    }

    /// Every output device opened, in order.
    pub fn outputs(&self) -> Vec<String> {
        lock(&self.state).outputs.clone()
    }

    /// Every capture opened, with its rate, in order.
    pub fn opened(&self) -> Vec<(CaptureSource, u32)> {
        lock(&self.state).opened.clone()
    }

    /// Every frame written to this output device.
    pub fn played(&self, device: &str) -> Vec<i16> {
        lock(&self.state)
            .played
            .get(device)
            .cloned()
            .unwrap_or_default()
    }
}

impl AudioCapture for FakeAudio {
    fn supports(&self, kind: CaptureKind) -> bool {
        !lock(&self.state).unsupported.contains(&kind)
    }

    fn devices(&self) -> Result<Devices> {
        Ok(lock(&self.state).devices.clone())
    }

    fn device_name(&self, kind: DeviceKind, spec: Option<&str>) -> Result<String> {
        lock(&self.state).resolve(kind, spec)
    }

    fn running_apps(&self) -> Result<Vec<String>> {
        Ok(lock(&self.state).apps.clone())
    }

    fn capture(&self, source: &CaptureSource, rate: u32) -> Result<Box<dyn Capture>> {
        let mut s = lock(&self.state);
        let kind = source.kind();
        if s.unsupported.contains(&kind) {
            return Err(PlatformError::Unsupported("AudioCapture"));
        }
        match source {
            CaptureSource::Mic(spec) => {
                s.open(DeviceKind::Mic, spec.as_deref())?;
            }
            CaptureSource::Loopback(spec) => {
                s.open(DeviceKind::Loopback, spec.as_deref())?;
            }
            CaptureSource::System => {}
            CaptureSource::App(exe) => {
                if !s.apps.iter().any(|a| a.eq_ignore_ascii_case(exe)) {
                    return Err(PlatformError::Failed(format!(
                        "Không thấy '{exe}' đang chạy. Mở ứng dụng họp trước rồi bấm Bắt đầu."
                    )));
                }
                if s.refused.iter().any(|r| r.eq_ignore_ascii_case(exe)) {
                    return Err(PlatformError::Failed(format!("'{exe}' refused to open")));
                }
            }
        }
        s.opened.push((source.clone(), rate));
        Ok(Box::new(FakeCapture {
            state: self.state.clone(),
            kind,
        }))
    }

    fn input(&self, spec: Option<&str>) -> Result<Box<dyn InputStream>> {
        let s = lock(&self.state);
        if s.unsupported.contains(&CaptureKind::Mic) {
            return Err(PlatformError::Unsupported("AudioCapture"));
        }
        let name = s.open(DeviceKind::Mic, spec)?;
        let (rate, channels) = s.input_format.unwrap_or((48000, 1));
        Ok(Box::new(FakeInput {
            state: self.state.clone(),
            name,
            rate,
            channels,
        }))
    }
}

impl AudioOutput for FakeAudio {
    fn output(&self, spec: Option<&str>) -> Result<Box<dyn OutputStream>> {
        let mut s = lock(&self.state);
        let name = s.open(DeviceKind::Out, spec)?;
        let (rate, channels) = s.format.unwrap_or((48000, 2));
        s.outputs.push(name.clone());
        Ok(Box::new(FakeOutput {
            state: self.state.clone(),
            name,
            rate,
            channels,
        }))
    }

    fn default_output(&self) -> Result<String> {
        let s = lock(&self.state);
        Ok(s.default_output
            .clone()
            .or_else(|| s.devices.out.first().cloned())
            .unwrap_or_default())
    }
}

struct FakeCapture {
    state: Arc<Mutex<State>>,
    kind: CaptureKind,
}

impl Capture for FakeCapture {
    fn read(&mut self) -> Result<Vec<u8>> {
        lock(&self.state)
            .fed
            .get_mut(&self.kind)
            .and_then(VecDeque::pop_front)
            .ok_or_else(|| PlatformError::Failed("fake capture: no more audio".into()))
    }
}

struct FakeInput {
    state: Arc<Mutex<State>>,
    name: String,
    rate: u32,
    channels: u16,
}

impl InputStream for FakeInput {
    fn name(&self) -> &str {
        &self.name
    }

    fn rate(&self) -> u32 {
        self.rate
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn read(&mut self) -> Result<Vec<i16>> {
        let fed = lock(&self.state)
            .input_fed
            .get_mut(&self.name)
            .and_then(VecDeque::pop_front);
        Ok(fed.unwrap_or_else(|| {
            // nothing fed yet: empty after a short wait, as a device that delivers nothing
            thread::sleep(Duration::from_millis(5));
            Vec::new()
        }))
    }
}

struct FakeOutput {
    state: Arc<Mutex<State>>,
    name: String,
    rate: u32,
    channels: u16,
}

impl OutputStream for FakeOutput {
    fn name(&self) -> &str {
        &self.name
    }

    fn rate(&self) -> u32 {
        self.rate
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn write(&mut self, frames: &[i16]) -> Result<()> {
        lock(&self.state)
            .played
            .entry(self.name.clone())
            .or_default()
            .extend_from_slice(frames);
        // a loop that writes, as a player or a pipe does, must not spin through memory
        let n = frames.len() / usize::from(self.channels.max(1));
        thread::sleep(Duration::from_secs_f64(
            n as f64 / f64::from(self.rate.max(1)),
        ));
        Ok(())
    }
}
