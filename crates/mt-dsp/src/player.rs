//! `mt/audio.py`'s `Player` and `_Track`: the translated voice's queue, paced per sentence and mixed per track, step
//! for step as Python with numpy so that the samples come out the same.

use crate::{Resampler, stretch};
use mt_core::pace;
use std::collections::VecDeque;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// Mixing block in seconds: a new voice starts within one.
pub const BLOCK_S: f64 = 0.02;
/// An older voice under a newer one (about -4.4 dB): still followed, the newer one stands out.
pub const DUCK: f64 = 0.6;
/// (left, right) gain of even and odd tracks: leaning, not hard-panned, so one voice alone is heard by both ears.
pub const PAN: [(f64, f64); 2] = [(1.0, 0.35), (0.35, 1.0)];
// what was just written is still in the device buffer this long
const BUSY_S: f64 = 0.4;

/// Catch-up pacing (`mt/pace.py`): the backlog to aim for, the fastest tempo, and the backlog past which an older
/// sentence is skipped (0: never). `max_speed` 1.0 and `max_lag` 0 turn pacing off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pacing {
    pub target_lag: f64,
    pub max_speed: f64,
    pub max_lag: f64,
}

impl Default for Pacing {
    fn default() -> Self {
        Pacing {
            target_lag: 0.0,
            max_speed: 1.0,
            max_lag: 0.0,
        }
    }
}

/// The output device: interleaved int16, as many samples per frame as the player has channels.
pub trait Sink: Send {
    fn write(&mut self, frames: &[i16]) -> io::Result<()>;
}

/// `time.monotonic()`, in seconds.
pub type Monotonic = Arc<dyn Fn() -> f64 + Send + Sync>;
/// Told what the device plays (mono, after mixing and the volume) and its rate, so a capture can subtract it.
pub type EchoRef = Box<dyn FnMut(&[i16], u32) + Send>;
/// Gets what is played, mono, as mixed and before the volume.
pub type Recorder = Box<dyn FnMut(&[i16]) + Send>;
/// `(track, tempo, at)`: a sentence's first sample goes out at `at` (the player's clock).
pub type OnPlayed = Box<dyn FnMut(usize, f64, f64) + Send>;

enum Item {
    Pcm(Vec<i16>),
    Start,
    End,
}

struct Queue {
    items: VecDeque<Option<(usize, Item)>>, // None: the end of the queue (close)
    queued: usize,                          // samples (at the input rate) not taken by a track yet
    drop: bool,
}

struct Live {
    gain: f64,
    overlap: bool,
    busy_until: f64,
    max_speed: f64,
}

// A hook, called with no lock held so that it may set hooks itself (Python reads them as plain attributes); `set`
// counts replacements so that a hook replaced while it ran is not put back.
struct Slot<T> {
    hook: Option<T>,
    set: u64,
}

impl<T> Slot<T> {
    fn new() -> Mutex<Self> {
        Mutex::new(Slot { hook: None, set: 0 })
    }
}

fn set_hook<T>(slot: &Mutex<Slot<T>>, hook: Option<T>) {
    let mut s = lock(slot);
    s.hook = hook;
    s.set += 1;
}

fn call_hook<T>(slot: &Mutex<Slot<T>>, f: impl FnOnce(&mut T)) {
    let (mut hook, set) = {
        let mut s = lock(slot);
        (s.hook.take(), s.set)
    };
    let Some(h) = hook.as_mut() else {
        return;
    };
    f(h);
    let mut s = lock(slot);
    if s.set == set {
        s.hook = hook;
    }
}

struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
    live: Mutex<Live>,
    echo_ref: Mutex<Slot<EchoRef>>,
    recorder: Mutex<Slot<Recorder>>,
    on_played: Mutex<Slot<OnPlayed>>,
    clock: Monotonic,
}

// A panicking hook must not leave the player unusable for the other thread.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The producer's side of the player: queue audio and sentence marks per track, change the live settings.
#[derive(Clone)]
pub struct Player {
    shared: Arc<Shared>,
    in_rate: u32,
    rate: u32,
    channels: u16,
}

/// The playback loop (Python's `_run`), to run on a thread of its own.
pub struct Playback {
    shared: Arc<Shared>,
    sink: Box<dyn Sink>,
    in_rate: u32,
    rate: u32,
    channels: usize,
    pacing: Pacing,
    tracks: Vec<(usize, Track)>, // in the order they first got an item, track 0 first
}

// One voice's queue: its own resampler, the audio ready to go out (at the device's rate), and how loud it is now.
struct Track {
    rs: Resampler,
    items: VecDeque<Item>,
    buf: Vec<i16>,
    marks: Vec<(usize, f64)>, // (sample offset in buf, tempo): a sentence starts there
    gain: f64,
    target: f64,
}

impl Track {
    fn new(rs: Resampler) -> Self {
        Track {
            rs,
            items: VecDeque::new(),
            buf: Vec::new(),
            marks: Vec::new(),
            gain: 1.0,
            target: 1.0,
        }
    }

    fn add(&mut self, pcm: &[i16]) -> io::Result<()> {
        let y = self.rs.process(pcm).map_err(io::Error::other)?;
        self.buf.extend_from_slice(&y);
        Ok(())
    }
}

impl Player {
    /// A player of mono int16 at `in_rate` onto a device of `channels` at `rate`; run the `Playback` to play.
    pub fn new(
        in_rate: u32,
        rate: u32,
        channels: u16,
        pacing: Pacing,
        sink: Box<dyn Sink>,
        clock: Monotonic,
    ) -> Result<(Player, Playback), crate::ResampleError> {
        let rs = Resampler::new(in_rate, 1, rate)?;
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue {
                items: VecDeque::new(),
                queued: 0,
                drop: false,
            }),
            ready: Condvar::new(),
            live: Mutex::new(Live {
                gain: 1.0,
                overlap: false,
                busy_until: 0.0,
                max_speed: pacing.max_speed,
            }),
            echo_ref: Slot::new(),
            recorder: Slot::new(),
            on_played: Slot::new(),
            clock,
        });
        let player = Player {
            shared: shared.clone(),
            in_rate,
            rate,
            channels,
        };
        let playback = Playback {
            shared,
            sink,
            in_rate,
            rate,
            channels: usize::from(channels),
            pacing,
            tracks: vec![(0, Track::new(rs))],
        };
        Ok((player, playback))
    }

    fn put(&self, track: usize, item: Item) {
        let mut q = lock(&self.shared.queue);
        if let Item::Pcm(p) = &item {
            q.queued += p.len();
        }
        q.items.push_back(Some((track, item)));
        self.shared.ready.notify_one();
    }

    pub fn write(&self, pcm: &[i16], track: usize) {
        self.put(track, Item::Pcm(pcm.to_vec()));
    }

    pub fn start_sentence(&self, track: usize) {
        self.put(track, Item::Start);
    }

    pub fn end_sentence(&self, track: usize) {
        self.put(track, Item::End);
    }

    /// Ends the queue: `wait` plays what is queued first, otherwise it is dropped and playback stops now.
    pub fn close(&self, wait: bool) {
        let mut q = lock(&self.shared.queue);
        if !wait {
            q.drop = true;
            q.items.clear();
        }
        q.items.push_back(None);
        self.shared.ready.notify_one();
    }

    /// True while translated speech is queued or still audible.
    pub fn active(&self) -> bool {
        let queued = lock(&self.shared.queue).queued;
        queued > 0 || (self.shared.clock)() < self.busy_until()
    }

    /// When what was last written leaves the device buffer (the player's clock; 0 before any write).
    pub fn busy_until(&self) -> f64 {
        lock(&self.shared.live).busy_until
    }

    /// The translated-voice volume, read at every write.
    pub fn set_gain(&self, gain: f64) {
        lock(&self.shared.live).gain = gain;
    }

    /// The fastest catch-up tempo, read for each sentence that waited.
    pub fn set_max_speed(&self, max_speed: f64) {
        lock(&self.shared.live).max_speed = max_speed;
    }

    /// Mixing mode: tracks in blocks, panned on two channels or more.
    pub fn set_overlap(&self, on: bool) {
        lock(&self.shared.live).overlap = on;
    }

    pub fn set_echo_ref(&self, echo_ref: Option<EchoRef>) {
        set_hook(&self.shared.echo_ref, echo_ref);
    }

    pub fn set_recorder(&self, recorder: Option<Recorder>) {
        set_hook(&self.shared.recorder, recorder);
    }

    pub fn set_on_played(&self, on_played: Option<OnPlayed>) {
        set_hook(&self.shared.on_played, on_played);
    }

    pub fn in_rate(&self) -> u32 {
        self.in_rate
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }
}

fn taken(shared: &Shared, item: &Item) {
    if let Item::Pcm(p) = item {
        lock(&shared.queue).queued -= p.len();
    }
}

// numpy's int16 cast after np.clip: truncation toward zero
fn to_i16(v: f32) -> i16 {
    v.clamp(-32768.0, 32767.0) as i16
}

// np.linspace(start, stop, n, dtype=np.float32): computed in float64, the last value set to stop, then cast
fn linspace_f32(start: f64, stop: f64, n: usize) -> Vec<f32> {
    let delta = stop - start;
    let div = n as f64 - 1.0;
    let step = delta / div;
    (0..n)
        .map(|i| {
            let i = i as f64;
            let mut y = if n <= 1 {
                i * delta
            } else if step == 0.0 {
                i / div * delta
            } else {
                i * step
            };
            y += start;
            if n > 1 && i == div {
                y = stop;
            }
            y as f32
        })
        .collect()
}

impl Playback {
    /// Plays until the queue is closed and everything before the end was played (or dropped); a device error ends it.
    pub fn run(mut self) -> io::Result<()> {
        let mut open = true;
        loop {
            if lock(&self.shared.queue).drop {
                return Ok(());
            }
            while open {
                // everything that has arrived, without waiting: a sentence's end marker may already be there
                let item = lock(&self.shared.queue).items.pop_front();
                match item {
                    Some(item) => open = self.sort(item)?,
                    None => break,
                }
            }
            for i in 0..self.tracks.len() {
                if self.tracks[i].1.buf.is_empty() {
                    self.step(i)?;
                }
            }
            let busy: Vec<usize> = (0..self.tracks.len())
                .filter(|&i| !self.tracks[i].1.buf.is_empty())
                .collect();
            if busy.is_empty() {
                if !open {
                    if self.tracks.iter().all(|(_, t)| t.items.is_empty()) {
                        return Ok(());
                    }
                    continue;
                }
                let item = {
                    let mut q = lock(&self.shared.queue);
                    loop {
                        if let Some(item) = q.items.pop_front() {
                            break item;
                        }
                        q = self.shared.ready.wait(q).unwrap_or_else(|e| e.into_inner());
                    }
                };
                open = self.sort(item)?;
                continue;
            }
            let overlap = lock(&self.shared.live).overlap;
            let alone =
                busy.len() == 1
                    && self.tracks.iter().enumerate().all(|(i, (_, t))| {
                        i == busy[0] || (t.items.is_empty() && t.buf.is_empty())
                    });
            if !overlap && alone {
                // one voice: all of its ready audio at once, as a single queue does
                let (k, t) = &mut self.tracks[busy[0]];
                let x = std::mem::take(&mut t.buf);
                t.gain = 1.0;
                t.target = 1.0;
                let k = *k;
                self.played(busy[0], k, x.len());
                self.out(x)?;
            } else {
                self.mix()?;
            }
        }
    }

    // An item from the queue into its track; false for the end of the queue.
    fn sort(&mut self, item: Option<(usize, Item)>) -> io::Result<bool> {
        let Some((k, item)) = item else {
            return Ok(false);
        };
        let i = match self.tracks.iter().position(|(j, _)| *j == k) {
            Some(i) => i,
            None => {
                let rs = Resampler::new(self.in_rate, 1, self.rate).map_err(io::Error::other)?;
                self.tracks.push((k, Track::new(rs)));
                self.tracks.len() - 1
            }
        };
        self.tracks[i].1.items.push_back(item);
        Ok(true)
    }

    // Takes track i's next items until some audio is ready to go out or nothing is left: the same decisions, at the
    // same moment (its audio before is out), as a single queue made them.
    fn step(&mut self, i: usize) -> io::Result<()> {
        while !self.tracks[i].1.items.is_empty() && self.tracks[i].1.buf.is_empty() {
            let item = self.tracks[i].1.items.pop_front().expect("an item");
            taken(&self.shared, &item);
            match item {
                Item::Pcm(p) => {
                    self.tracks[i].1.add(&p)?;
                    continue;
                }
                Item::End => continue, // the sentence was streamed
                Item::Start => {}
            }
            for (j, (_, o)) in self.tracks.iter_mut().enumerate() {
                if j != i && !o.buf.is_empty() {
                    o.target = DUCK; // a voice still going on: under this new sentence
                }
            }
            let pacing = Pacing {
                max_speed: lock(&self.shared.live).max_speed,
                ..self.pacing
            };
            let t = &mut self.tracks[i].1;
            t.target = 1.0;
            let complete = t.items.iter().any(|x| matches!(x, Item::End)); // it waited
            if !complete || !(pacing.max_speed > 1.0 || pacing.max_lag > 0.0) {
                t.marks.push((t.buf.len(), 1.0));
                continue; // pacing off, or still being synthesized: stream it as it arrives
            }
            // Behind: this sentence is (mostly) synthesized already, take all of it.
            let mut pcm = Vec::new();
            while let Some(nxt) = t.items.pop_front() {
                taken(&self.shared, &nxt);
                match nxt {
                    Item::End => break,
                    Item::Pcm(p) => pcm.extend_from_slice(&p),
                    Item::Start => {}
                }
            }
            let rate = f64::from(self.in_rate);
            let sentence_s = pcm.len() as f64 / rate;
            let later: usize = t
                .items
                .iter()
                .map(|x| match x {
                    Item::Pcm(p) => p.len(),
                    _ => 0,
                })
                .sum();
            let backlog = sentence_s + later as f64 / rate;
            let newer = t.items.iter().filter(|x| matches!(x, Item::Start)).count();
            let tempo = pace::decide(
                sentence_s,
                backlog,
                newer,
                pacing.target_lag,
                pacing.max_speed,
                pacing.max_lag,
            );
            match tempo {
                None => eprintln!("\n[pace] behind {backlog:.1}s: skipped a sentence"),
                Some(tempo) if !pcm.is_empty() => {
                    t.marks.push((t.buf.len(), tempo));
                    t.add(&stretch(&pcm, tempo, self.in_rate))?;
                }
                Some(_) => {}
            }
        }
        Ok(())
    }

    // n samples of track i (key k) are going out now: report the sentences that start in them.
    fn played(&mut self, i: usize, k: usize, n: usize) {
        let now = (self.shared.clock)();
        let rate = f64::from(self.rate);
        let t = &mut self.tracks[i].1;
        for &(at, tempo) in t.marks.iter().filter(|&&(at, _)| at < n) {
            call_hook(&self.shared.on_played, |f| {
                // a report must never stop the voice
                let _ = catch_unwind(AssertUnwindSafe(|| f(k, tempo, now + at as f64 / rate)));
            });
        }
        t.marks.retain(|&(at, _)| at >= n);
        for m in &mut t.marks {
            m.0 -= n;
        }
    }

    fn record(&self, x: &[i16]) {
        call_hook(&self.shared.recorder, |r| r(x));
    }

    fn echo(&self, x: &[i16]) {
        call_hook(&self.shared.echo_ref, |e| e(x, self.rate));
    }

    fn device(&mut self, frames: &[i16]) -> io::Result<()> {
        self.sink.write(frames)?;
        lock(&self.shared.live).busy_until = (self.shared.clock)() + BUSY_S;
        Ok(())
    }

    // Mono samples at the device's rate: volume, echo reference, every channel.
    fn out(&mut self, x: Vec<i16>) -> io::Result<()> {
        self.record(&x);
        let gain = lock(&self.shared.live).gain;
        let x = if (gain - 1.0).abs() > 0.01 {
            x.iter()
                .map(|&v| to_i16(f32::from(v) * gain as f32))
                .collect()
        } else {
            x
        };
        self.echo(&x);
        let frames: Vec<i16> = x
            .iter()
            .flat_map(|&v| std::iter::repeat_n(v, self.channels))
            .collect();
        self.device(&frames)
    }

    // One block of every track with audio, mixed: leaning left / right by track (overlap on, two channels or more),
    // the older voice ducked.
    fn mix(&mut self) -> io::Result<()> {
        let mut order: Vec<usize> = (0..self.tracks.len())
            .filter(|&i| !self.tracks[i].1.buf.is_empty())
            .collect();
        order.sort_by_key(|&i| self.tracks[i].0);
        let block = ((f64::from(self.rate) * BLOCK_S) as usize).max(1);
        let longest = order
            .iter()
            .map(|&i| self.tracks[i].1.buf.len())
            .max()
            .unwrap_or(0);
        let n = block.min(longest);
        let two = self.channels >= 2 && lock(&self.shared.live).overlap;
        let mut left = vec![0f32; n];
        let mut right = vec![0f32; if two { n } else { 0 }];
        for i in order {
            let (k, t) = &mut self.tracks[i];
            let k = *k;
            let g: Vec<f32> = if t.gain != t.target {
                linspace_f32(t.gain, t.target, n)
            } else {
                vec![t.gain as f32; n]
            };
            t.gain = t.target;
            let (lg, rg) = PAN[k % 2];
            let (lg, rg) = (lg as f32, rg as f32);
            for j in 0..n {
                let x = t.buf.get(j).map_or(0.0, |&v| f32::from(v));
                if two {
                    left[j] += x * g[j] * lg;
                    right[j] += x * g[j] * rg;
                } else {
                    left[j] += x * g[j];
                }
            }
            self.played(i, k, n);
            let t = &mut self.tracks[i].1;
            t.buf.drain(..n.min(t.buf.len()));
        }
        if lock(&self.shared.recorder).hook.is_some() {
            // mono, as mixed, before the volume
            let mono: Vec<i16> = if two {
                left.iter()
                    .zip(&right)
                    .map(|(&l, &r)| to_i16((l + r) / 2.0))
                    .collect()
            } else {
                left.iter().map(|&l| to_i16(l)).collect()
            };
            self.record(&mono);
        }
        let gain = lock(&self.shared.live).gain;
        if (gain - 1.0).abs() > 0.01 {
            let g = gain as f32;
            left.iter_mut().for_each(|v| *v *= g);
            right.iter_mut().for_each(|v| *v *= g);
        }
        let lo: Vec<i16> = left.iter().map(|&v| to_i16(v)).collect();
        let ro: Vec<i16> = if two {
            right.iter().map(|&v| to_i16(v)).collect()
        } else {
            lo.clone()
        };
        // what the device plays, as the loopback hears it (mono): numpy's int32 floor division
        let mono: Vec<i16> = if two {
            lo.iter()
                .zip(&ro)
                .map(|(&l, &r)| (i32::from(l) + i32::from(r)).div_euclid(2) as i16)
                .collect()
        } else {
            lo.clone()
        };
        self.echo(&mono);
        let ch = self.channels;
        let mut frames = Vec::with_capacity(n * ch);
        for j in 0..n {
            if two {
                frames.push(lo[j]);
                frames.push(ro[j]);
                frames.extend(std::iter::repeat_n(mono[j], ch - 2));
            } else {
                frames.extend(std::iter::repeat_n(lo[j], ch));
            }
        }
        self.device(&frames)
    }
}
