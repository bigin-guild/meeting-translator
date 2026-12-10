use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use futures_util::{StreamExt, stream};
use mt_core::events::{Direction, Event, LogRecord};
use mt_dsp::{ResampleError, Resampler};

use super::{Audio, Clock};
use crate::soniox::client::{Chunk, IN_RATE};

// `pcm` (16 kHz mono 16-bit) to a new WAV file at `path`, as Python's `wave` module writes it.
pub(crate) fn write_wav(path: &Path, pcm: &[u8]) -> io::Result<()> {
    let mut wav = Wav {
        out: Box::new(File::create(path)?),
        header: None,
        written: 0,
    };
    wav.write(pcm)?;
    wav.close()
}

/// Told why a recording or a log stopped; the run goes on.
pub type OnError = Box<dyn FnMut(String) + Send>;

trait Output: Write + Seek + Send {}
impl<T: Write + Seek + Send> Output for T {}

// A 16 kHz mono 16-bit WAV file written as Python's `wave` module writes it.
struct Wav {
    out: Box<dyn Output>,
    // where the header starts and the data size it says, once it is written
    header: Option<(u64, u32)>,
    written: u64,
}

// The RIFF size (data + 36) is a 32-bit field; past 4 GiB (about 37 hours at 16 kHz) both sizes stay at their
// largest consistent values
fn size32(n: u64) -> u32 {
    u32::try_from(n).map_or(u32::MAX - 36, |n| n.min(u32::MAX - 36))
}

impl Wav {
    fn header(&mut self, initlength: usize) -> io::Result<()> {
        if self.header.is_some() {
            return Ok(());
        }
        // whole frames of the first chunk, as `wave` sizes it before the sizes are known
        let datalength = size32(initlength as u64 / 2 * 2);
        let start = self.out.stream_position()?;
        let mut h = Vec::with_capacity(44);
        h.extend_from_slice(b"RIFF");
        h.extend_from_slice(&(datalength + 36).to_le_bytes());
        h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&1u16.to_le_bytes()); // PCM
        h.extend_from_slice(&1u16.to_le_bytes()); // mono
        h.extend_from_slice(&IN_RATE.to_le_bytes());
        h.extend_from_slice(&(IN_RATE * 2).to_le_bytes());
        h.extend_from_slice(&2u16.to_le_bytes());
        h.extend_from_slice(&16u16.to_le_bytes());
        h.extend_from_slice(b"data");
        h.extend_from_slice(&datalength.to_le_bytes());
        self.out.write_all(&h)?;
        self.header = Some((start, datalength));
        Ok(())
    }

    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        self.header(data.len())?;
        self.out.write_all(data)?;
        self.written += data.len() as u64;
        Ok(())
    }

    fn close(mut self) -> io::Result<()> {
        self.header(0)?;
        let written = size32(self.written);
        if let Some((start, said)) = self.header
            && said != written
        {
            self.out.seek(SeekFrom::Start(start + 4))?;
            self.out.write_all(&(written + 36).to_le_bytes())?;
            self.out.seek(SeekFrom::Start(start + 40))?;
            self.out.write_all(&written.to_le_bytes())?;
            self.out.seek(SeekFrom::End(0))?;
        }
        self.out.flush()
    }
}

/// A 16 kHz mono WAV of what Soniox hears. A write error stops the recording only, never the translation.
pub struct Recorder {
    wav: Option<Wav>,
    on_error: Option<OnError>,
}

impl Recorder {
    pub fn new(path: &Path, on_error: Option<OnError>) -> Recorder {
        match File::create(path) {
            Ok(file) => Recorder::with_writer(file, on_error),
            Err(e) => {
                let mut rec = Recorder {
                    wav: None,
                    on_error,
                };
                rec.fail(format!("Không lưu được file âm thanh: {e}"));
                rec
            }
        }
    }

    /// Records into `out` instead of a file of its own.
    pub fn with_writer<W: Write + Seek + Send + 'static>(
        out: W,
        on_error: Option<OnError>,
    ) -> Recorder {
        Recorder {
            wav: Some(Wav {
                out: Box::new(out),
                header: None,
                written: 0,
            }),
            on_error,
        }
    }

    fn fail(&mut self, message: String) {
        if let Some(f) = self.on_error.as_mut() {
            f(message);
        }
    }

    // Ends an open recording and says why: the header is still made to match what is on disk, as Python's `wave`
    // object does when it is closed or collected. With no file open there is nothing to say.
    fn stop(&mut self, message: String) {
        if let Some(wav) = self.wav.take() {
            let _ = wav.close();
            self.fail(message);
        }
    }

    pub fn write(&mut self, pcm: &[u8]) {
        if pcm.is_empty() {
            return;
        }
        if let Some(wav) = self.wav.as_mut()
            && let Err(e) = wav.write(pcm)
        {
            self.stop(format!("Ngừng lưu file âm thanh: {e}"));
        }
    }

    /// Writes the final sizes into the header; also done when the recorder is dropped.
    pub fn close(&mut self) {
        if let Some(wav) = self.wav.take() {
            // the audio is on disk; a header left unpatched is all a failure here costs
            let _ = wav.close();
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.close();
    }
}

/// Saves exactly the audio Soniox hears to a WAV file at `path` and passes the stream on unchanged.
pub fn recorded(source: Audio, path: &Path, on_error: Option<OnError>) -> Audio {
    struct State {
        source: Audio,
        path: PathBuf,
        on_error: Option<OnError>,
        rec: Option<Recorder>,
        ended: bool,
    }
    let state = State {
        source,
        path: path.to_path_buf(),
        on_error,
        rec: None,
        ended: false,
    };
    Box::pin(stream::unfold(state, |mut s| async move {
        if s.ended {
            return None;
        }
        // like Python's generator, the file is opened when the stream first runs
        let rec = s
            .rec
            .get_or_insert_with(|| Recorder::new(&s.path, s.on_error.take()));
        let item = s.source.next().await;
        match &item {
            Some(Ok(Chunk::Audio(pcm))) => rec.write(pcm),
            Some(Ok(Chunk::Finalize)) => {}
            // the source's end or its error ends the recording at once, as Python's `finally`
            Some(Err(_)) | None => {
                rec.close();
                s.ended = true;
            }
        }
        item.map(|item| (item, s))
    }))
}

struct Voice {
    rec: Recorder,
    rs: Option<Resampler>,
    clock: Clock,
    t0: f64,
    frames: i64,
    closed: bool,
}

/// A 16 kHz mono WAV of the translated voice as the player plays it, on the run's clock: the time the app is not
/// speaking is silence, so second 75 is the same moment as in the recording of what was heard. `write` comes from
/// the player's thread; a write error stops the recording only.
pub struct VoiceRecorder(Mutex<Voice>);

impl VoiceRecorder {
    pub const RATE: u32 = IN_RATE;
    /// Shorter gaps are timing jitter between chunks, not a pause.
    pub const MIN_GAP_S: f64 = 0.05;

    /// Records what a player at `in_rate` plays into `path`.
    pub fn new(
        path: &Path,
        in_rate: u32,
        on_error: Option<OnError>,
        clock: Clock,
    ) -> Result<VoiceRecorder, ResampleError> {
        let rs = Resampler::new(in_rate, 1, Self::RATE)?;
        let t0 = clock();
        Ok(VoiceRecorder(Mutex::new(Voice {
            rec: Recorder::new(path, on_error),
            rs: Some(rs),
            clock,
            t0,
            frames: 0,
            closed: false,
        })))
    }

    fn lock(&self) -> MutexGuard<'_, Voice> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn write(&self, pcm: &[i16]) {
        let mut v = self.lock();
        // the player's thread may still play a moment after the stop
        if v.closed {
            return;
        }
        let Some(rs) = v.rs.as_mut() else { return };
        match rs.process(pcm) {
            Ok(out) => {
                v.pad_to_now();
                v.rec.write(&bytes(&out));
                v.frames += out.len() as i64;
            }
            Err(e) => {
                v.rs = None;
                v.rec.stop(format!("Ngừng lưu file âm thanh: {e}"));
            }
        }
    }

    /// Ends the file as long as the run: what the resampler still holds, then silence up to now.
    pub fn close(&self) {
        let mut v = self.lock();
        if v.closed {
            return;
        }
        v.closed = true;
        // the end of the last sentence, held by the resampler
        match v.rs.take().map(Resampler::flush) {
            Some(Ok(tail)) => {
                v.rec.write(&bytes(&tail));
                v.frames += tail.len() as i64;
            }
            Some(Err(e)) => v.rec.stop(format!("Ngừng lưu file âm thanh: {e}")),
            None => {}
        }
        v.pad_to_now();
        v.rec.close();
    }
}

impl Voice {
    fn pad_to_now(&mut self) {
        let rate = i64::from(VoiceRecorder::RATE);
        let mut gap = (((self.clock)() - self.t0) * rate as f64) as i64 - self.frames;
        // playing back to back: the device buffer keeps the voice ahead of the clock
        if (gap as f64) < VoiceRecorder::MIN_GAP_S * rate as f64 {
            return;
        }
        self.frames += gap;
        // a long pause in one-second pieces, not one huge buffer
        let second = vec![0u8; 2 * rate as usize];
        while gap > 0 {
            let n = gap.min(rate);
            self.rec.write(&second[..2 * n as usize]);
            gap -= n;
        }
    }
}

fn bytes(x: &[i16]) -> Vec<u8> {
    x.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// The raw event log of one direction (`app.py`'s `_raw_write`): one JSON line per event, flushed at once. A write
/// error closes the file and is reported once.
pub struct RawLog {
    file: Option<Box<dyn Write + Send>>,
    direction: Direction,
    clock: Clock,
    t0: f64,
    on_error: OnError,
}

impl RawLog {
    /// A log into `file`, its time counted from now.
    pub fn new(
        file: Box<dyn Write + Send>,
        direction: Direction,
        clock: Clock,
        on_error: OnError,
    ) -> RawLog {
        let t0 = clock();
        RawLog {
            file: Some(file),
            direction,
            clock,
            t0,
            on_error,
        }
    }

    pub fn write(&mut self, event: &Event) {
        let Some(file) = self.file.as_mut() else {
            return;
        };
        // the voice's audio events have no log form; Python's session never hands them to the log
        let Ok(line) = LogRecord::at((self.clock)() - self.t0, event.clone()).to_line() else {
            return;
        };
        let wrote = file
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| file.flush());
        if wrote.is_err() {
            self.file = None;
            let name = match self.direction {
                Direction::Listen => "Nghe",
                Direction::Speak => "Nói",
            };
            (self.on_error)(format!(
                "Không ghi được log thô cho {name}; đã dừng ghi log."
            ));
        }
    }

    pub fn is_open(&self) -> bool {
        self.file.is_some()
    }
}
