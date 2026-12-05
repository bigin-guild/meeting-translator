use std::collections::VecDeque;
use std::pin::{Pin, pin};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::{Stream, StreamExt, stream};
use mt_dsp::echo::{CancelEcho, CancelParams, Reference};
use mt_dsp::{amplify, rms};
use mt_platform::{AudioCapture, CaptureSource};
use tokio::sync::mpsc;

use super::{Audio, Check, Clock, Gain, Held};
use crate::soniox::client::{AudioError, Chunk, IN_RATE};

/// `finalize_on_pause`'s default pause after speech, in seconds.
pub const PAUSE_S: f64 = 0.3;
/// Above this RMS (int16 scale) a chunk counts as speech.
pub const LOUD_RMS: f64 = 200.0;
/// `on_demand`: audio from this long before the press is sent too.
pub const PREROLL_S: f64 = 0.3;
/// Push-to-talk: audio this long after the key is released is still sent.
pub const TAIL_S: f64 = 0.3;
/// About −60 dBFS RMS, judged after `with_fallback`'s gain: process loopback hears nothing.
pub const CAPTURE_SILENT: f64 = 0.001;
pub const FALLBACK_EVERY_S: f64 = 1.0;
pub const FALLBACK_NEED: u32 = 3;
pub const WATCH_EVERY_S: f64 = 1.0;
pub const WATCH_NEED: u32 = 5;
pub const METER_EVERY_S: f64 = 0.1;

type Out = VecDeque<Result<Chunk, AudioError>>;
type Sent<'a> = Option<&'a mut (dyn FnMut(&[u8]) + Send)>;

// np.frombuffer(chunk, np.int16): an odd length is numpy's error
fn samples(pcm: &[u8]) -> Result<Vec<i16>, AudioError> {
    if !pcm.len().is_multiple_of(2) {
        return Err("buffer size must be a multiple of element size".into());
    }
    Ok(pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b))
        .collect())
}

fn rms16(x: &[i16]) -> f64 {
    let f: Vec<f32> = x.iter().map(|&v| f32::from(v)).collect();
    rms(&f)
}

fn bytes(x: &[i16]) -> Vec<u8> {
    x.iter().flat_map(|v| v.to_le_bytes()).collect()
}

// The first error, after what was queued before it, ends the stream, as an exception ends Python's generator.
fn pipe<S, F>(src: Audio, state: S, step: F) -> Audio
where
    S: Send + 'static,
    F: FnMut(&mut S, Chunk, &mut Out) -> Result<(), AudioError> + Send + 'static,
{
    struct Pipe<S, F> {
        src: Audio,
        state: S,
        step: F,
        out: Out,
        ended: bool,
    }
    let p = Pipe {
        src,
        state,
        step,
        out: VecDeque::new(),
        ended: false,
    };
    Box::pin(stream::unfold(p, |mut p| async move {
        loop {
            if let Some(item) = p.out.pop_front() {
                return Some((item, p));
            }
            if p.ended {
                return None;
            }
            match p.src.next().await {
                None => return None,
                Some(Err(e)) => {
                    p.ended = true;
                    return Some((Err(e), p));
                }
                Some(Ok(chunk)) => {
                    if let Err(e) = (p.step)(&mut p.state, chunk, &mut p.out) {
                        p.out.push_back(Err(e));
                        p.ended = true;
                    }
                }
            }
        }
    }))
}

/// Asks Soniox to finalize at every pause of `pause_s` after speech (`session.finalize_on_pause`).
pub fn finalize_on_pause(source: Audio, pause_s: f64, loud_rms: f64) -> Audio {
    // (seconds of quiet, spoke since the last finalize)
    pipe(
        source,
        (0.0_f64, false),
        move |(quiet, spoke), chunk, out| {
            let pcm = match chunk {
                Chunk::Audio(p) if !p.is_empty() => p,
                other => {
                    *spoke = *spoke && other != Chunk::Finalize;
                    out.push_back(Ok(other));
                    return Ok(());
                }
            };
            let x = samples(&pcm);
            out.push_back(Ok(Chunk::Audio(pcm)));
            let x = x?;
            if rms16(&x) > loud_rms {
                (*quiet, *spoke) = (0.0, true);
            } else {
                *quiet += x.len() as f64 / f64::from(IN_RATE);
            }
            if *spoke && *quiet >= pause_s {
                *spoke = false;
                out.push_back(Ok(Chunk::Finalize));
            }
            Ok(())
        },
    )
}

/// Calls `on_finalize` for every finalize request passed on.
pub fn mark_finalize(source: Audio, mut on_finalize: impl FnMut() + Send + 'static) -> Audio {
    pipe(source, (), move |_, chunk, out| {
        if chunk == Chunk::Finalize {
            on_finalize();
        }
        out.push_back(Ok(chunk));
        Ok(())
    })
}

/// Passes audio only while `held` (plus `tail_s` after release), silence otherwise, then one finalize request.
pub fn push_to_talk(source: Audio, held: Held, tail_s: f64, clock: Clock) -> Audio {
    // (talking, released at, a finalize is pending)
    pipe(
        source,
        (false, 0.0_f64, false),
        move |(talking, released, pending), chunk, out| {
            let pcm = match chunk {
                Chunk::Audio(p) => p,
                Chunk::Finalize => {
                    out.push_back(Ok(Chunk::Finalize));
                    return Ok(());
                }
            };
            if held() {
                (*talking, *pending) = (true, false);
                out.push_back(Ok(Chunk::Audio(pcm)));
                return Ok(());
            }
            if *talking {
                (*talking, *released, *pending) = (false, clock(), true);
            }
            if *pending && clock() - *released < tail_s {
                out.push_back(Ok(Chunk::Audio(pcm)));
                return Ok(());
            }
            out.push_back(Ok(Chunk::Audio(vec![0; pcm.len()])));
            if std::mem::take(pending) {
                out.push_back(Ok(Chunk::Finalize));
            }
            Ok(())
        },
    )
}

/// One press of `on_demand`: its audio, ending `tail_s` after the release.
pub struct Utterance(mpsc::UnboundedReceiver<Vec<u8>>);

impl Stream for Utterance {
    type Item = Result<Chunk, AudioError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.0
            .poll_recv(cx)
            .map(|c| c.map(|pcm| Ok(Chunk::Audio(pcm))))
    }
}

/// `on_demand`'s timings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnDemand {
    pub preroll_s: f64,
    pub tail_s: f64,
}

impl Default for OnDemand {
    fn default() -> Self {
        OnDemand {
            preroll_s: PREROLL_S,
            tail_s: TAIL_S,
        }
    }
}

/// Push-to-translate that connects only while needed (`session.on_demand`): every press becomes one [`Utterance`],
/// from `preroll_s` before the press to `tail_s` after release, given to `run` one after another. `sent` sees the
/// audio sent, silence for what is not.
pub async fn on_demand<R, F>(
    mut source: Audio,
    held: Held,
    mut run: R,
    opts: OnDemand,
    clock: Clock,
    mut sent: Sent<'_>,
) -> Result<(), AudioError>
where
    R: FnMut(Utterance) -> F,
    F: Future<Output = Result<(), AudioError>>,
{
    let (utterances, mut queued) = mpsc::unbounded_channel::<Utterance>();
    // Runs in this future, not a task: dropped with it when the source ends, as Python cancels its worker.
    let mut worker = pin!(async move {
        while let Some(u) = queued.recv().await {
            run(u).await?;
        }
        Ok::<(), AudioError>(())
    });
    let mut worker_done = false;
    let mut failure: Option<AudioError> = None;
    let mut pre: VecDeque<Vec<u8>> = VecDeque::new();
    let mut pre_len = 0usize;
    let mut cur: Option<mpsc::UnboundedSender<Vec<u8>>> = None;
    let mut released: Option<f64> = None;
    let keep = opts.preroll_s * f64::from(IN_RATE) * 2.0;
    loop {
        let item = tokio::select! {
            biased;
            r = &mut worker, if !worker_done => {
                worker_done = true;
                failure = r.err();
                continue;
            }
            item = source.next() => item,
        };
        let Some(item) = item else { return Ok(()) };
        let pcm = match item? {
            Chunk::Audio(p) if !p.is_empty() => p,
            _ => continue,
        };
        if let Some(e) = failure.take() {
            return Err(e);
        }
        let now = clock();
        if held() {
            let tx = cur.get_or_insert_with(|| {
                let (tx, rx) = mpsc::unbounded_channel();
                for c in pre.drain(..) {
                    let _ = tx.send(c);
                }
                pre_len = 0;
                let _ = utterances.send(Utterance(rx));
                tx
            });
            if let Some(sent) = sent.as_mut() {
                sent(&pcm);
            }
            let _ = tx.send(pcm);
            released = None;
            continue;
        }
        if let Some(tx) = &cur {
            let at = *released.get_or_insert(now);
            if now - at < opts.tail_s {
                if let Some(sent) = sent.as_mut() {
                    sent(&pcm);
                }
                let _ = tx.send(pcm);
                continue;
            }
            // the end of this utterance: Soniox finalizes and the connection closes
            cur = None;
        }
        let n = pcm.len();
        pre_len += n;
        pre.push_back(pcm);
        while let Some(first) = pre.front()
            && (pre_len - first.len()) as f64 >= keep
        {
            pre_len -= first.len();
            pre.pop_front();
        }
        if let Some(sent) = sent.as_mut() {
            sent(&vec![0; n]);
        }
    }
}

/// Scales the audio by `gain`, read at every chunk.
pub fn amplified(source: Audio, gain: Gain) -> Audio {
    pipe(source, (), move |_, chunk, out| {
        let g = gain();
        match chunk {
            Chunk::Audio(p) if (g - 1.0).abs() >= 0.01 => {
                let x = samples(&p)?;
                out.push_back(Ok(Chunk::Audio(bytes(&amplify(&x, g)))));
            }
            other => out.push_back(Ok(other)),
        }
        Ok(())
    })
}

// The next item of a stream passed on unchecked; the stream is kept only while it has not failed.
async fn passed_on(mut src: Audio) -> Option<(Result<Chunk, AudioError>, Option<Audio>)> {
    let item = src.next().await?;
    let src = item.is_ok().then_some(src);
    Some((item, src))
}

async fn ask(check: &Check) -> Result<bool, AudioError> {
    let check = check.clone();
    match tokio::task::spawn_blocking(move || check()).await {
        Ok(answer) => answer,
        Err(e) => Err(e.to_string().into()),
    }
}

// One chunk's level (0..1); a finalize request is no audio.
fn level(chunk: &Chunk) -> Result<f64, AudioError> {
    match chunk {
        Chunk::Audio(p) if !p.is_empty() => Ok(rms16(&samples(p)?) / 32768.0),
        _ => Ok(0.0),
    }
}

// What `with_fallback` and `cable_watch` share: every `every_s`, was the capture silent while an app played?
struct Silence {
    src: Audio,
    check: Check,
    clock: Clock,
    every_s: f64,
    need: u32,
    hits: u32,
    rms: f64,
    last: Option<f64>,
    // the level of the chunk handed on last, judged when the next one is asked for (after Python's `yield`)
    prev: Option<Result<f64, AudioError>>,
}

impl Silence {
    fn new(src: Audio, check: Check, clock: Clock, every_s: f64, need: u32) -> Silence {
        Silence {
            src,
            check,
            clock,
            every_s,
            need,
            hits: 0,
            rms: 0.0,
            last: None,
            prev: None,
        }
    }

    // Python reads the gain and asks the mixer only when a check is due
    async fn judge(&mut self, gain: Option<&Gain>) -> Result<bool, AudioError> {
        let last = *self.last.get_or_insert_with(|| (self.clock)());
        let Some(prev) = self.prev.take() else {
            return Ok(false);
        };
        self.rms = self.rms.max(prev?);
        if (self.clock)() - last < self.every_s {
            return Ok(false);
        }
        let g = gain.map_or(1.0, |g| g());
        let hidden = self.rms * g < CAPTURE_SILENT && ask(&self.check).await?;
        self.hits = if hidden { self.hits + 1 } else { 0 };
        (self.rms, self.last) = (0.0, Some((self.clock)()));
        Ok(self.hits >= self.need)
    }

    async fn next(&mut self) -> Option<Result<Chunk, AudioError>> {
        let item = self.src.next().await?;
        if let Ok(chunk) = &item {
            self.prev = Some(level(chunk));
        }
        Some(item)
    }
}

/// When the capture stays silent (after `gain`) while `app_playing` for `need` checks of `every_s` in a row, ends it
/// and goes on with `fallback` (`session.with_fallback`).
pub fn with_fallback(
    source: Audio,
    app_playing: Check,
    fallback: impl FnOnce() -> Audio + Send + 'static,
    every_s: f64,
    need: u32,
    gain: Option<Gain>,
    clock: Clock,
) -> Audio {
    enum Phase {
        Watching(Silence, Option<Gain>, Box<dyn FnOnce() -> Audio + Send>),
        Fallback(Audio),
        Done,
    }
    let start = Phase::Watching(
        Silence::new(source, app_playing, clock, every_s, need),
        gain,
        Box::new(fallback),
    );
    Box::pin(stream::unfold(start, |phase| async move {
        match phase {
            Phase::Done => None,
            Phase::Fallback(src) => passed_on(src)
                .await
                .map(|(item, src)| (item, src.map_or(Phase::Done, Phase::Fallback))),
            Phase::Watching(mut w, gain, fallback) => {
                match w.judge(gain.as_ref()).await {
                    Err(e) => return Some((Err(e), Phase::Done)),
                    Ok(true) => {
                        drop(w); // the capture is closed before the fallback opens
                        return passed_on(fallback())
                            .await
                            .map(|(item, src)| (item, src.map_or(Phase::Done, Phase::Fallback)));
                    }
                    Ok(false) => {}
                }
                match w.next().await {
                    None => None,
                    Some(Err(e)) => Some((Err(e), Phase::Done)),
                    Some(item) => Some((item, Phase::Watching(w, gain, fallback))),
                }
            }
        }
    }))
}

/// Calls `warn` once when the cable stays silent while some app plays, `need` checks of `every_s` in a row.
pub fn cable_watch(
    source: Audio,
    app_playing: Check,
    warn: impl FnMut() + Send + 'static,
    every_s: f64,
    need: u32,
    clock: Clock,
) -> Audio {
    // (the watch, warn), the watch gone once told
    let start = (
        Some(Silence::new(source, app_playing, clock, every_s, need)),
        warn,
        None::<Audio>,
    );
    Box::pin(stream::unfold(
        start,
        |(mut watch, mut warn, told)| async move {
            if let Some(src) = told {
                let (item, src) = passed_on(src).await?;
                return Some((item, (None, warn, src)));
            }
            let mut w = watch.take()?;
            match w.judge(None).await {
                Err(e) => return Some((Err(e), (None, warn, None))),
                Ok(true) => {
                    warn();
                    let (item, src) = passed_on(w.src).await?;
                    return Some((item, (None, warn, src)));
                }
                Ok(false) => {}
            }
            match w.next().await {
                None => None,
                Some(Err(e)) => Some((Err(e), (None, warn, None))),
                Some(item) => Some((item, (Some(w), warn, None))),
            }
        },
    ))
}

/// Reports the input level (0..1, from −60 dBFS to 0 dBFS) about every `every_s`.
pub fn metered(
    source: Audio,
    mut report: impl FnMut(f64) + Send + 'static,
    every_s: f64,
    clock: Clock,
) -> Audio {
    // (the loudest level since the last report, when it was)
    pipe(
        source,
        (0.0_f64, 0.0_f64),
        move |(peak, last), chunk, out| {
            if let Chunk::Audio(p) = &chunk
                && !p.is_empty()
            {
                let x = samples(p)?;
                let rms = if x.is_empty() { 0.0 } else { rms16(&x) };
                let level =
                    ((20.0 * (rms.max(1.0) / 32768.0).log10() + 60.0) / 60.0).clamp(0.0, 1.0);
                *peak = peak.max(level);
                let now = clock();
                if now - *last >= every_s {
                    report(*peak);
                    (*peak, *last) = (0.0, now);
                }
            }
            out.push_back(Ok(chunk));
            Ok(())
        },
    )
}

/// The capture threads of a run that still hold their device.
#[derive(Clone, Default)]
pub(super) struct Captures(Arc<(Mutex<usize>, Condvar)>);

/// One capture thread counted in [`Captures`] until it ends, panicking or not.
struct Counted(Captures);

impl Drop for Counted {
    fn drop(&mut self) {
        let (n, cv) = &*(self.0).0;
        *n.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        cv.notify_all();
    }
}

impl Captures {
    fn count(&self) -> Counted {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        Counted(self.clone())
    }

    /// Blocks until every capture thread has closed its device, at most `limit`.
    pub(super) fn wait(&self, limit: Duration) {
        let (n, cv) = &*self.0;
        let until = Instant::now() + limit;
        let mut open = n.lock().unwrap_or_else(PoisonError::into_inner);
        while *open > 0 {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            open = cv
                .wait_timeout(open, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// A platform capture as the session's audio, opened on a thread of its own when the stream is first polled and read
/// there; dropping the stream ends that thread after its current read, which closes the device (`captures` says when).
pub(super) fn captured(
    platform: Arc<dyn AudioCapture>,
    source: CaptureSource,
    captures: &Captures,
) -> Audio {
    let (tx, rx) = mpsc::channel::<Result<Chunk, AudioError>>(4);
    let captures = captures.clone();
    Box::pin(stream::unfold(
        (Some((platform, source, tx, captures)), rx),
        |(start, mut rx)| async move {
            if let Some((platform, source, tx, captures)) = start {
                let counted = captures.count();
                let spawned = thread::Builder::new()
                    .name("capture".into())
                    .spawn(move || {
                        let _counted = counted;
                        read_capture(&*platform, &source, &tx);
                    });
                if let Err(e) = spawned {
                    return Some((Err(e.into()), (None, rx)));
                }
            }
            rx.recv().await.map(|item| (item, (None, rx)))
        },
    ))
}

fn read_capture(
    platform: &dyn AudioCapture,
    source: &CaptureSource,
    tx: &mpsc::Sender<Result<Chunk, AudioError>>,
) {
    let mut capture = match platform.capture(source, IN_RATE) {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.blocking_send(Err(e.into()));
            return;
        }
    };
    loop {
        let item = capture.read().map(Chunk::Audio).map_err(AudioError::from);
        let failed = item.is_err();
        if tx.blocking_send(item).is_err() || failed {
            return;
        }
    }
}

/// `echo.cancel_echo`: our voice, as `reference` says the player played it, subtracted from a loopback capture.
pub(super) fn cancel_echo(source: Audio, reference: Arc<Reference>, clock: Clock) -> Audio {
    pipe(
        source,
        CancelEcho::new(CancelParams::default()),
        move |cancel, chunk, out| {
            if let Chunk::Audio(p) = &chunk
                && !p.is_empty()
            {
                let x = samples(p)?;
                let y = cancel.process(&x, &reference, clock());
                out.push_back(Ok(Chunk::Audio(bytes(&y))));
                return Ok(());
            }
            out.push_back(Ok(chunk));
            Ok(())
        },
    )
}
