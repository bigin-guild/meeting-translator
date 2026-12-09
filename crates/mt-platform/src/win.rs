use std::collections::VecDeque;
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use mt_dsp::Resampler;
use wasapi::{
    AudioCaptureClient, AudioClient, AudioRenderClient, DeviceEnumerator, Direction, Handle, Role,
    SampleType, StreamMode, WasapiError, WaveFormat,
};
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{AUDCLNT_BUFFERFLAGS_SILENT, IAudioCaptureClient};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

mod hotkeys;
mod keys;
mod mixer;
mod proxy;
mod route;

pub use hotkeys::WinHotkeys;
pub use keys::WinKeyStore;
pub use mixer::WinVolume;
pub use proxy::WinProxySettings;
pub use route::{WinRouteOs, WinRouter};

use crate::device::{DeviceTable, Endpoint, cable_input, cable_key, cable_mic, is_virtual_mic};
use crate::process::{self, Drain, OPEN_LIMIT, Process, root_pid, running_apps, supported_build};
use crate::{
    AudioCapture, AudioOutput, Capture, CaptureKind, CaptureSource, DeviceKind, Devices,
    InputStream, OutputStream, PlatformError, Result, VirtualMic,
};

const BUFFER_HNS: i64 = 1_000_000; // 100 ms in the device, as PortAudio's high latency
const LIVE_BUFFER_HNS: i64 = 200_000; // 20 ms: the pipes' ~30 ms from mic to cable, as PortAudio's low latency
const CHUNK_MS: usize = 100; // `audio.capture`'s frames_per_buffer
const BLOCK_MS: usize = 10; // `Passthrough` and `Relay`: frames_per_buffer = rate // 100
const SILENT_AFTER: Duration = Duration::from_millis(250);
const POLL: u32 = 50; // ms: a stream thread looks at its stop flag at least this often
const DRAIN_LIMIT: Duration = Duration::from_secs(2);
const PROCESS_BUFFER_HNS: i64 = 2_000_000; // asked of a process-loopback stream; Windows keeps less

/// Windows audio through WASAPI: devices, mic and loopback capture, playback, and the virtual cable's names.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wasapi;

fn failed(e: impl Display) -> PlatformError {
    PlatformError::Failed(e.to_string())
}

// COM objects live and die on a thread of their own in the multithreaded apartment, so the caller's thread
// (a UI thread must stay single-threaded) is never initialized by us.
fn on_com_thread<T: Send>(f: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    thread::scope(|s| {
        s.spawn(|| {
            let joined = wasapi::initialize_mta().is_ok();
            let out = f();
            if joined {
                // SAFETY: balances the initialization above; f dropped every COM object it made.
                unsafe { wasapi::deinitialize() };
            }
            out
        })
        .join()
        .unwrap_or_else(|_| Err(failed("audio thread panicked")))
    })
}

/// The endpoints as `mt/audio.py` sees them, and each one's Windows id.
struct Listed {
    table: DeviceTable,
    ids: Vec<String>,
}

impl Listed {
    fn id(&self, d: &Endpoint) -> &str {
        &self.ids[d.index]
    }
}

// Outputs, then inputs, then one loopback per output: the order indexes count in.
fn list() -> Result<Listed> {
    let en = DeviceEnumerator::new().map_err(failed)?;
    let mut endpoints: Vec<Endpoint> = Vec::new();
    let mut ids = Vec::new();
    for dir in [Direction::Render, Direction::Capture] {
        for dev in &en.get_device_collection(dir).map_err(failed)? {
            // a device can vanish while we look at it
            let Ok(dev) = dev else { continue };
            let (Ok(name), Ok(id)) = (dev.get_friendlyname(), dev.get_id()) else {
                continue;
            };
            let Ok(format) = dev.get_iaudioclient().and_then(|c| c.get_mixformat()) else {
                continue;
            };
            let channels = format.get_nchannels();
            let render = dir == Direction::Render;
            endpoints.push(Endpoint {
                index: endpoints.len(),
                name,
                inputs: if render { 0 } else { channels },
                outputs: if render { channels } else { 0 },
                loopback: false,
                rate: format.get_samplespersec(),
            });
            ids.push(id);
        }
    }
    let outputs: Vec<Endpoint> = endpoints
        .iter()
        .filter(|d| d.outputs > 0)
        .cloned()
        .collect();
    for out in outputs {
        ids.push(ids[out.index].clone());
        endpoints.push(Endpoint {
            index: endpoints.len(),
            name: format!("{} [Loopback]", out.name),
            inputs: out.outputs,
            outputs: 0,
            loopback: true,
            rate: out.rate,
        });
    }
    let default = |dir: Direction| {
        let id = en
            .get_default_device_for_role(dir, Role::Multimedia)
            .and_then(|d| d.get_id())
            .ok()?;
        endpoints
            .iter()
            .find(|d| !d.loopback && ids[d.index] == id)
            .map(|d| d.index)
    };
    let table = DeviceTable {
        default_input: default(Direction::Capture),
        default_output: default(Direction::Render),
        endpoints,
    };
    Ok(Listed { table, ids })
}

// Every active endpoint's name, whether or not it opens, as `approute.endpoints` lists them.
fn names(en: &DeviceEnumerator, dir: Direction) -> Result<Vec<String>> {
    Ok((&en.get_device_collection(dir).map_err(failed)?)
        .into_iter()
        .filter_map(|d| d.and_then(|d| d.get_friendlyname()).ok())
        .collect())
}

fn speakers(spec: Option<&str>) -> Option<&str> {
    spec.filter(|s| *s != "speakers")
}

struct Stream {
    client: AudioClient,
    event: Handle,
}

fn open_stream(
    id: &str,
    direction: Direction,
    rate: u32,
    channels: u16,
    buffer_hns: i64,
) -> Result<Stream> {
    let dev = DeviceEnumerator::new()
        .and_then(|en| en.get_device(id))
        .map_err(failed)?;
    let mut client = dev.get_iaudioclient().map_err(failed)?;
    let format = WaveFormat::new(
        16,
        16,
        SampleType::Int,
        rate as usize,
        usize::from(channels),
        None,
    );
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: buffer_hns,
    };
    client
        .initialize_client(&format, direction, mode, None)
        .map_err(failed)?;
    let event = client.set_get_eventhandle().map_err(failed)?;
    Ok(Stream { client, event })
}

// Runs a stream on its own thread: `open` reports through `ready` before `run` streams; the device is stopped
// before its clients are dropped.
fn spawn_stream<C, O, R>(open: O, run: R) -> Result<JoinHandle<()>>
where
    O: FnOnce() -> Result<(Stream, C)> + Send + 'static,
    R: FnOnce(&Stream, &C) + Send + 'static,
    C: 'static,
{
    let (ready, opened) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        let joined = wasapi::initialize_mta().is_ok();
        let started = open().and_then(|(stream, part)| {
            stream.client.start_stream().map_err(failed)?;
            Ok((stream, part))
        });
        match started {
            Err(e) => {
                let _ = ready.send(Err(e));
            }
            Ok((stream, part)) => {
                let _ = ready.send(Ok(()));
                run(&stream, &part);
                let _ = stream.client.stop_stream();
                drop(part);
            }
        }
        if joined {
            // SAFETY: balances the initialization above; the stream and its parts were dropped.
            unsafe { wasapi::deinitialize() };
        }
    });
    match opened.recv() {
        Ok(Ok(())) => Ok(worker),
        Ok(Err(e)) => {
            let _ = worker.join();
            Err(e)
        }
        Err(_) => {
            let _ = worker.join();
            Err(failed("audio thread panicked"))
        }
    }
}

impl Wasapi {
    /// The endpoints with their indexes, rates and the default devices, as `mt-cli devices` lists them.
    pub fn table(&self) -> Result<DeviceTable> {
        on_com_thread(|| Ok(list()?.table))
    }
}

impl AudioCapture for Wasapi {
    fn supports(&self, kind: CaptureKind) -> bool {
        match kind {
            CaptureKind::Mic | CaptureKind::Loopback => true,
            CaptureKind::System | CaptureKind::App => supported_build(windows_build()),
        }
    }

    fn devices(&self) -> Result<Devices> {
        on_com_thread(|| Ok(list()?.table.devices()))
    }

    fn device_name(&self, kind: DeviceKind, spec: Option<&str>) -> Result<String> {
        on_com_thread(|| list()?.table.device_name(kind, spec))
    }

    fn running_apps(&self) -> Result<Vec<String>> {
        Ok(running_apps(&processes()))
    }

    fn capture(&self, source: &CaptureSource, rate: u32) -> Result<Box<dyn Capture>> {
        let (kind, spec) = match source {
            CaptureSource::Mic(spec) => (DeviceKind::Mic, spec.as_deref()),
            CaptureSource::Loopback(spec) => (DeviceKind::Loopback, spec.as_deref()),
            CaptureSource::System => {
                return capture_process(
                    std::process::id(),
                    false,
                    "toàn bộ âm thanh trừ app này".into(),
                    rate,
                );
            }
            CaptureSource::App(exe) => {
                if !self.supports(CaptureKind::App) {
                    return Err(PlatformError::Unsupported("AudioCapture"));
                }
                let pid = root_pid(&processes(), exe).ok_or_else(|| {
                    failed(format!(
                        "Không thấy '{exe}' đang chạy. Mở ứng dụng họp trước rồi bấm Bắt đầu."
                    ))
                })?;
                return capture_process(pid, true, format!("app {exe} (pid {pid})"), rate);
            }
        };
        let (dev, id) = on_com_thread(|| {
            let listed = list()?;
            let dev = listed.table.find(kind, spec)?.clone();
            let id = listed.id(&dev).to_string();
            Ok((dev, id))
        })?;
        WasapiCapture::open(kind, dev, id, rate)
    }

    fn input(&self, spec: Option<&str>) -> Result<Box<dyn InputStream>> {
        let (dev, id) = on_com_thread(|| {
            let listed = list()?;
            let dev = listed.table.find(DeviceKind::Mic, spec)?.clone();
            let id = listed.id(&dev).to_string();
            Ok((dev, id))
        })?;
        WasapiInput::open(dev, id)
    }
}

// The real build number: `GetVersionExW` reports an older Windows to a program without a manifest.
fn windows_build() -> u32 {
    let mut v = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: `v` is a valid OSVERSIONINFOW with its size set.
    let _ = unsafe { RtlGetVersion(&mut v) };
    v.dwBuildNumber
}

/// Running processes; none when Windows cannot take the snapshot, as `proc_capture.processes`.
fn processes() -> Vec<Process> {
    let mut out = Vec::new();
    // SAFETY: the snapshot handle is closed once below, and each entry carries its own size.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(e.szExeFile.len());
            out.push(Process {
                pid: e.th32ProcessID,
                parent: e.th32ParentProcessID,
                exe: String::from_utf16_lossy(&e.szExeFile[..len]),
            });
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn capture_process(pid: u32, include: bool, what: String, rate: u32) -> Result<Box<dyn Capture>> {
    if !supported_build(windows_build()) {
        return Err(PlatformError::Unsupported("AudioCapture"));
    }
    let cap = process::spawn(move || open_loopback(pid, include, rate), rate, OPEN_LIMIT)?;
    eprintln!("[audio] process loopback: {what}");
    Ok(Box::new(cap))
}

// Python's `_check` wording; its three activation steps are one wasapi call here, labelled as its last.
fn stage<E: Into<WasapiError>>(what: &'static str) -> impl Fn(E) -> String {
    move |e| match e.into() {
        WasapiError::Windows(e) => format!("{what} failed: HRESULT 0x{:08X}", e.code().0 as u32),
        e => format!("{what} failed: {e}"),
    }
}

// Balances the reader thread's COM initialization once every COM object made after it is gone.
struct Com(bool);

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances `initialize_mta` on this thread; the objects made after it were dropped first.
            unsafe { wasapi::deinitialize() };
        }
    }
}

// Fields drop in order: the capture client, then the client, then COM, after `drop` stopped the stream.
struct Loopback {
    capture: IAudioCaptureClient,
    client: AudioClient,
    _com: Com,
}

// A failure at any stage drops what the stages before it made, as `ProcessCapture.__init__` releases them.
fn open_loopback(pid: u32, include: bool, rate: u32) -> std::result::Result<Loopback, String> {
    let com = Com(wasapi::initialize_mta().is_ok());
    let mut client = AudioClient::new_application_loopback_client(pid, include)
        .map_err(stage("process loopback activation"))?;
    let format = WaveFormat::new(16, 16, SampleType::Int, rate as usize, 1, None);
    let mode = StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: PROCESS_BUFFER_HNS,
    };
    client
        .initialize_client(&format, Direction::Capture, mode, None)
        .map_err(stage("IAudioClient.Initialize"))?;
    // SAFETY: the client is initialized; the service lives in the same apartment as the client.
    let capture: IAudioCaptureClient = unsafe { client.as_iaudioclient().GetService() }
        .map_err(stage("GetService(IAudioCaptureClient)"))?;
    client.start_stream().map_err(stage("IAudioClient.Start"))?;
    Ok(Loopback {
        capture,
        client,
        _com: com,
    })
}

impl Drain for Loopback {
    // As `ProcessCapture.read`: a packet flagged silent, or one without data, is zeros.
    fn read(&mut self) -> std::result::Result<Vec<u8>, String> {
        let mut out = Vec::new();
        loop {
            // SAFETY: GetBuffer's pointer is read only for `frames` mono int16 frames and before ReleaseBuffer.
            unsafe {
                let next = self
                    .capture
                    .GetNextPacketSize()
                    .map_err(stage("GetNextPacketSize"))?;
                if next == 0 {
                    return Ok(out);
                }
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                    .map_err(stage("GetBuffer"))?;
                let size = frames as usize * 2;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    out.resize(out.len() + size, 0);
                } else {
                    out.extend_from_slice(std::slice::from_raw_parts(data, size));
                }
                let _ = self.capture.ReleaseBuffer(frames);
            }
        }
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        let _ = self.client.stop_stream();
    }
}

struct WasapiInput {
    name: String,
    rate: u32,
    channels: u16,
    pieces: Receiver<std::result::Result<Vec<i16>, String>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl WasapiInput {
    fn open(dev: Endpoint, id: String) -> Result<Box<dyn InputStream>> {
        let (rate, channels) = (dev.rate, dev.inputs);
        if channels == 0 {
            return Err(failed(format!("'{}' has no input channels", dev.name)));
        }
        let (tx, pieces) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let halt = stop.clone();
        let worker = spawn_stream(
            move || {
                let stream = open_stream(&id, Direction::Capture, rate, channels, BUFFER_HNS)?;
                let client = stream.client.get_audiocaptureclient().map_err(failed)?;
                Ok((stream, client))
            },
            move |stream, client: &AudioCaptureClient| {
                // at least one frame: a 0-byte piece would never leave the reading loop
                let piece = (rate as usize * BLOCK_MS / 1000).max(1) * usize::from(channels) * 2;
                if let Err(e) = read_pieces(stream, client, piece, &tx, &halt) {
                    let _ = tx.send(Err(e));
                }
            },
        )?;
        Ok(Box::new(WasapiInput {
            name: dev.name,
            rate,
            channels,
            pieces,
            stop,
            worker: Some(worker),
        }))
    }
}

impl InputStream for WasapiInput {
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
        match self
            .pieces
            .recv_timeout(Duration::from_millis(u64::from(POLL)))
        {
            Ok(Ok(pcm)) => Ok(pcm),
            Ok(Err(e)) => Err(failed(e)),
            Err(RecvTimeoutError::Timeout) => Ok(Vec::new()),
            Err(RecvTimeoutError::Disconnected) => Err(failed("the input device stopped")),
        }
    }
}

impl Drop for WasapiInput {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct WasapiCapture {
    kind: &'static str,
    pieces: Receiver<std::result::Result<Vec<i16>, String>>,
    rs: Resampler,
    silence: Vec<u8>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl WasapiCapture {
    fn open(kind: DeviceKind, dev: Endpoint, id: String, rate: u32) -> Result<Box<dyn Capture>> {
        let channels = dev.inputs;
        if channels == 0 {
            return Err(failed(format!("'{}' has no input channels", dev.name)));
        }
        let rs = Resampler::new(dev.rate, channels, rate).map_err(failed)?;
        let (tx, pieces) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let halt = stop.clone();
        let device_rate = dev.rate;
        let worker = spawn_stream(
            move || {
                let stream =
                    open_stream(&id, Direction::Capture, device_rate, channels, BUFFER_HNS)?;
                let client = stream.client.get_audiocaptureclient().map_err(failed)?;
                Ok((stream, client))
            },
            move |stream, client: &AudioCaptureClient| {
                let piece = device_rate as usize * CHUNK_MS / 1000 * usize::from(channels) * 2;
                if let Err(e) = read_pieces(stream, client, piece, &tx, &halt) {
                    let _ = tx.send(Err(e));
                }
            },
        )?;
        eprintln!(
            "[audio] {}: {} ({} Hz, {} ch)",
            kind.as_str(),
            dev.name,
            dev.rate,
            channels
        );
        Ok(Box::new(WasapiCapture {
            kind: kind.as_str(),
            pieces,
            rs,
            silence: vec![0; rate as usize * 2 * 250 / 1000],
            stop,
            worker: Some(worker),
        }))
    }
}

fn read_pieces(
    stream: &Stream,
    client: &AudioCaptureClient,
    piece: usize,
    tx: &mpsc::Sender<std::result::Result<Vec<i16>, String>>,
    stop: &AtomicBool,
) -> std::result::Result<(), String> {
    let mut q: VecDeque<u8> = VecDeque::new();
    while !stop.load(Ordering::Relaxed) {
        // asked after a timeout too: a device that is gone never signals, and only this call says so
        let _ = stream.event.wait_for_event(POLL);
        while client
            .get_next_packet_size()
            .map_err(|e| e.to_string())?
            .unwrap_or(0)
            > 0
        {
            client
                .read_from_device_to_deque(&mut q)
                .map_err(|e| e.to_string())?;
        }
        while q.len() >= piece {
            let pcm = q
                .drain(..piece)
                .collect::<Vec<u8>>()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&b| i16::from_le_bytes(b))
                .collect();
            if tx.send(Ok(pcm)).is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

impl Capture for WasapiCapture {
    fn read(&mut self) -> Result<Vec<u8>> {
        match self.pieces.recv_timeout(SILENT_AFTER) {
            Ok(Ok(pcm)) => {
                let mono = self.rs.process(&pcm).map_err(failed)?;
                return Ok(mono.iter().flat_map(|s| s.to_le_bytes()).collect());
            }
            // the device stopped: said once, then silence, as PortAudio's callback that is no longer called
            Ok(Err(e)) => {
                eprintln!("[audio] {}: {e}", self.kind);
                thread::sleep(SILENT_AFTER);
            }
            Err(RecvTimeoutError::Disconnected) => thread::sleep(SILENT_AFTER),
            Err(RecvTimeoutError::Timeout) => {}
        }
        Ok(self.silence.clone())
    }
}

impl Drop for WasapiCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl AudioOutput for Wasapi {
    fn output(&self, spec: Option<&str>) -> Result<Box<dyn OutputStream>> {
        let (dev, id) = on_com_thread(|| {
            let listed = list()?;
            let dev = listed.table.find(DeviceKind::Out, speakers(spec))?.clone();
            let id = listed.id(&dev).to_string();
            Ok((dev, id))
        })?;
        WasapiOutput::open(dev, id, BUFFER_HNS)
    }

    fn live_output(&self, spec: Option<&str>) -> Result<Box<dyn OutputStream>> {
        let (dev, id) = on_com_thread(|| {
            let listed = list()?;
            let dev = listed.table.find(DeviceKind::Out, speakers(spec))?.clone();
            let id = listed.id(&dev).to_string();
            Ok((dev, id))
        })?;
        WasapiOutput::open(dev, id, LIVE_BUFFER_HNS)
    }

    fn default_output(&self) -> Result<String> {
        on_com_thread(|| {
            let en = DeviceEnumerator::new().map_err(failed)?;
            // as approute.default_device: no default device for any failure to get one, an error only for its name
            match en.get_default_device_for_role(Direction::Render, Role::Multimedia) {
                Err(_) => Ok(String::new()),
                Ok(d) => d.get_friendlyname().map_err(failed),
            }
        })
    }
}

struct WasapiOutput {
    name: String,
    rate: u32,
    channels: u16,
    blocks: Option<SyncSender<Vec<i16>>>,
    queued: Receiver<()>,
    error: Arc<Mutex<Option<String>>>,
    worker: Option<JoinHandle<()>>,
}

impl WasapiOutput {
    fn open(dev: Endpoint, id: String, buffer_hns: i64) -> Result<Box<dyn OutputStream>> {
        let (rate, channels) = (dev.rate, dev.outputs);
        if channels == 0 {
            return Err(failed(format!("'{}' has no output channels", dev.name)));
        }
        let (blocks, rx) = mpsc::sync_channel(0);
        let (done, queued) = mpsc::sync_channel(1);
        let error = Arc::new(Mutex::new(None));
        let seen = error.clone();
        let worker = spawn_stream(
            move || {
                let stream = open_stream(&id, Direction::Render, rate, channels, buffer_hns)?;
                let client = stream.client.get_audiorenderclient().map_err(failed)?;
                Ok((stream, client))
            },
            move |stream, client: &AudioRenderClient| {
                if let Err(e) = play(stream, client, usize::from(channels), &rx, &done) {
                    *seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
                }
            },
        )?;
        eprintln!("[audio] out: {} ({rate} Hz, {channels} ch)", dev.name);
        Ok(Box::new(WasapiOutput {
            name: dev.name,
            rate,
            channels,
            blocks: Some(blocks),
            queued,
            error,
            worker: Some(worker),
        }))
    }

    fn broken(&self) -> PlatformError {
        let e = self.error.lock().unwrap_or_else(|e| e.into_inner());
        failed(e.as_deref().unwrap_or("the output device stopped"))
    }
}

// Each block is taken once the one before is all in the device, and acknowledged when it is in too: `write`
// returns with at most the device's buffer still to play, as PortAudio's blocking write.
fn play(
    stream: &Stream,
    client: &AudioRenderClient,
    channels: usize,
    blocks: &Receiver<Vec<i16>>,
    queued: &SyncSender<()>,
) -> std::result::Result<(), String> {
    let mut q: VecDeque<i16> = VecDeque::new();
    let mut owed = false;
    loop {
        if q.len() < channels {
            if owed {
                owed = false;
                let _ = queued.send(());
            }
            match blocks.recv_timeout(Duration::from_millis(u64::from(POLL))) {
                Ok(block) => {
                    // a partial last frame is dropped, as PortAudio's write does: kept, it would shift every
                    // frame after it to the next channel
                    q.extend(&block[..block.len() - block.len() % channels]);
                    owed = true;
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        let space = stream
            .client
            .get_available_space_in_frames()
            .map_err(|e| e.to_string())? as usize;
        let n = space.min(q.len() / channels);
        if n > 0 {
            let bytes: Vec<u8> = q
                .drain(..n * channels)
                .flat_map(|s| s.to_le_bytes())
                .collect();
            client
                .write_to_device(&bytes, None)
                .map_err(|e| e.to_string())?;
        }
        if q.len() >= channels {
            let _ = stream.event.wait_for_event(POLL);
        }
    }
    let start = Instant::now();
    while start.elapsed() < DRAIN_LIMIT
        && stream
            .client
            .get_current_padding()
            .map_err(|e| e.to_string())?
            > 0
    {
        let _ = stream.event.wait_for_event(POLL);
    }
    Ok(())
}

impl OutputStream for WasapiOutput {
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
        let sent = self
            .blocks
            .as_ref()
            .is_some_and(|b| b.send(frames.to_vec()).is_ok());
        if sent && self.queued.recv().is_ok() {
            return Ok(());
        }
        Err(self.broken())
    }
}

impl Drop for WasapiOutput {
    fn drop(&mut self) {
        self.blocks = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl VirtualMic for Wasapi {
    fn is_virtual(&self, device: &str) -> bool {
        is_virtual_mic(device)
    }

    fn cable_key(&self, name: &str) -> Result<String> {
        Ok(cable_key(name))
    }

    fn cable_input(&self, recording_end: &str) -> Result<String> {
        Ok(cable_input(recording_end))
    }

    fn cable_mic(&self, play_end: &str) -> Result<String> {
        on_com_thread(|| {
            let en = DeviceEnumerator::new().map_err(failed)?;
            cable_mic(
                &names(&en, Direction::Render)?,
                &names(&en, Direction::Capture)?,
                play_end,
            )
        })
    }
}
