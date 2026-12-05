//! The cases of tests/app_test.py's `test_finalize_on_pause`, `test_push_to_talk`, `test_on_demand`, `test_metered`
//! and `test_hidden_stream_fallback` on fake sources and clocks.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{StreamExt, stream};
use mt_engine::session::{
    APP_AUDIBLE, Audio, CAPTURE_SILENT, Check, Clock, OnDemand, SILENT_HINT_S, SILENT_LEVEL,
    SilenceHint, Utterance, amplified, finalize_on_pause, mark_finalize, metered, on_demand,
    push_to_talk, with_fallback,
};
use mt_engine::soniox::client::{AudioError, Chunk};

fn pcm(samples: &[i16]) -> Vec<u8> {
    samples.iter().flat_map(|s| s.to_le_bytes()).collect()
}

fn tone(amp: i16, n: usize) -> Vec<u8> {
    pcm(&vec![amp; n])
}

/// A clock the source moves: chunk `i` is handed on at `t0 + i * step`.
fn fake_clock() -> (Arc<Mutex<f64>>, Clock) {
    let t = Arc::new(Mutex::new(1000.0));
    let read = t.clone();
    (t, Arc::new(move || *read.lock().unwrap()))
}

fn timed(chunks: Vec<Chunk>, t: Arc<Mutex<f64>>, step: f64) -> Audio {
    let t0 = *t.lock().unwrap();
    Box::pin(
        stream::iter(chunks.into_iter().enumerate()).map(move |(i, c)| {
            *t.lock().unwrap() = t0 + i as f64 * step;
            Ok::<Chunk, AudioError>(c)
        }),
    )
}

async fn all(source: Audio) -> Vec<Chunk> {
    source.map(|c| c.expect("no error")).collect().await
}

#[tokio::test]
async fn finalize_on_pause_closes_a_phrase_once() {
    let loud = Chunk::Audio(tone(3000, 1600));
    let quiet = Chunk::Audio(vec![0; 3200]);
    let mut chunks = vec![quiet.clone(); 5];
    chunks.extend(vec![loud.clone(); 5]);
    chunks.extend(vec![quiet.clone(); 8]);
    chunks.extend(vec![loud.clone(); 2]);
    chunks.extend(vec![quiet.clone(); 2]);
    let input = chunks.clone();
    let out = all(finalize_on_pause(
        Box::pin(stream::iter(chunks.into_iter().map(Ok))),
        0.3,
        200.0,
    ))
    .await;
    let marks: Vec<usize> = (0..out.len())
        .filter(|&i| out[i] == Chunk::Finalize)
        .collect();
    assert_eq!(
        marks,
        [13],
        "3 quiet chunks after the first speech; the 2nd pause is too short"
    );
    let audio: Vec<Chunk> = out.into_iter().filter(|c| *c != Chunk::Finalize).collect();
    assert_eq!(audio, input, "the audio passes untouched");

    let silence = all(finalize_on_pause(
        Box::pin(stream::iter(vec![quiet.clone(); 10]).map(Ok)),
        0.3,
        200.0,
    ))
    .await;
    assert!(
        !silence.contains(&Chunk::Finalize),
        "silence before any speech"
    );

    let odd = finalize_on_pause(
        Box::pin(stream::iter(vec![
            Ok(loud),
            Ok(Chunk::Audio(vec![1, 2, 3])),
        ])),
        0.3,
        200.0,
    );
    let items: Vec<_> = odd.collect().await;
    let err = items.last().unwrap().as_ref().unwrap_err();
    assert_eq!(
        err.to_string(),
        "buffer size must be a multiple of element size"
    );
}

#[tokio::test]
async fn mark_finalize_reports_each_finalize() {
    let n = Arc::new(AtomicUsize::new(0));
    let seen = n.clone();
    let chunks = vec![
        Chunk::Audio(vec![1, 0]),
        Chunk::Finalize,
        Chunk::Audio(vec![2, 0]),
        Chunk::Finalize,
    ];
    let out = all(mark_finalize(
        Box::pin(stream::iter(chunks.clone().into_iter().map(Ok))),
        move || {
            seen.fetch_add(1, Ordering::SeqCst);
        },
    ))
    .await;
    assert_eq!(out, chunks);
    assert_eq!(n.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn push_to_talk_passes_only_while_held() {
    let (t, clock) = fake_clock();
    let pattern = [false, true, true, false, false, false, false, false];
    let held = Arc::new(AtomicBool::new(false));
    let h = held.clone();
    let t0 = *t.lock().unwrap();
    let tt = t.clone();
    let src: Audio = Box::pin(
        stream::iter(pattern.into_iter().enumerate()).map(move |(i, on)| {
            *tt.lock().unwrap() = t0 + i as f64 * 0.1;
            h.store(on, Ordering::SeqCst);
            Ok(Chunk::Audio(tone(1, 1600)))
        }),
    );
    let read = held.clone();
    let out = all(push_to_talk(
        src,
        Arc::new(move || read.load(Ordering::SeqCst)),
        0.15,
        clock,
    ))
    .await;
    let silent = Chunk::Audio(vec![0; 3200]);
    let real = Chunk::Audio(tone(1, 1600));
    assert_eq!(
        out,
        [
            silent.clone(),
            real.clone(),
            real.clone(),
            real.clone(),
            real,
            silent.clone(),
            Chunk::Finalize,
            silent.clone(),
            silent,
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn on_demand_connects_per_press() {
    let start = tokio::time::Instant::now();
    let clock: Clock = Arc::new(move || 1000.0 + start.elapsed().as_secs_f64());
    let pattern: Vec<bool> = [
        vec![false; 5],
        vec![true; 3],
        vec![false; 6],
        vec![true; 2],
        vec![false; 4],
    ]
    .concat();
    let held = Arc::new(AtomicBool::new(false));
    let h = held.clone();
    let src: Audio = Box::pin(stream::unfold(0usize, move |i| {
        let h = h.clone();
        let on = pattern.get(i).copied();
        async move {
            let on = on?;
            if i > 0 {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            h.store(on, Ordering::SeqCst);
            Some((Ok(Chunk::Audio(vec![(i + 1) as u8; 3200])), i + 1))
        }
    }));
    let got: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let active = Arc::new(AtomicUsize::new(0));
    let (g, a) = (got.clone(), active.clone());
    let run = move |u: Utterance| {
        let (g, a) = (g.clone(), a.clone());
        async move {
            assert_eq!(
                a.fetch_add(1, Ordering::SeqCst),
                0,
                "utterances run one at a time"
            );
            let firsts: Vec<u8> = u
                .map(|c| match c.unwrap() {
                    Chunk::Audio(p) => p[0],
                    Chunk::Finalize => panic!("no finalize in an utterance"),
                })
                .collect()
                .await;
            g.lock().unwrap().push(firsts);
            tokio::time::sleep(Duration::from_millis(50)).await;
            a.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        }
    };
    let mut sent: Vec<Vec<u8>> = Vec::new();
    let mut record = |c: &[u8]| sent.push(c.to_vec());
    let read = held.clone();
    let opts = OnDemand {
        preroll_s: 0.2,
        tail_s: 0.25,
    };
    on_demand(
        src,
        Arc::new(move || read.load(Ordering::SeqCst)),
        run,
        opts,
        clock,
        Some(&mut record),
    )
    .await
    .unwrap();
    let got = got.lock().unwrap().clone();
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(&got[0][..2], [4, 5], "the preroll: {:?}", got[0]);
    for c in [6, 7, 8, 9, 10, 11] {
        assert!(got[0].contains(&c), "{c} in {:?}", got[0]);
    }
    assert!(!got[0].contains(&12), "{:?}", got[0]);
    assert!(
        got[1].contains(&15) && got[1].contains(&16) && !got[1].contains(&1),
        "{:?}",
        got[1]
    );
    assert_eq!(sent.len(), 20);
    assert!(
        sent[..5].iter().all(|c| c.iter().all(|&b| b == 0)),
        "idle audio is not recorded as sent"
    );
    assert!(sent[5].iter().all(|&b| b == 6));

    let fail = |_u: Utterance| async { Err::<(), AudioError>("broken".into()) };
    let chunks = vec![Chunk::Audio(vec![1; 3200]); 3];
    let err = on_demand(
        Box::pin(stream::iter(chunks).map(Ok)),
        Arc::new(|| true),
        fail,
        OnDemand::default(),
        Arc::new(|| 1000.0),
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(err.to_string(), "broken");
}

#[tokio::test]
async fn amplified_reads_the_gain_per_chunk() {
    let gains = Arc::new(Mutex::new(vec![1.005, 2.0, 0.5, 4.0, 3.0]));
    let g = gains.clone();
    let gain = Arc::new(move || g.lock().unwrap().remove(0));
    let chunks = vec![
        Chunk::Audio(pcm(&[1000, -1000])),
        Chunk::Audio(pcm(&[1000, -1000])),
        Chunk::Audio(pcm(&[1001, -1001])),
        Chunk::Audio(pcm(&[20000, -20000])),
        Chunk::Finalize,
    ];
    let out = all(amplified(
        Box::pin(stream::iter(chunks.into_iter().map(Ok))),
        gain,
    ))
    .await;
    assert_eq!(
        out,
        [
            Chunk::Audio(pcm(&[1000, -1000])),
            Chunk::Audio(pcm(&[2000, -2000])),
            Chunk::Audio(pcm(&[500, -500])),
            Chunk::Audio(pcm(&[32767, -32768])),
            Chunk::Finalize,
        ]
    );
}

async fn fallback_run(amp: i16, playing: bool, gain: Option<f64>, n: usize) -> (Vec<Chunk>, usize) {
    let (t, clock) = fake_clock();
    let asked = Arc::new(AtomicUsize::new(0));
    let a = asked.clone();
    let check: Check = Arc::new(move || {
        a.fetch_add(1, Ordering::SeqCst);
        Ok(playing)
    });
    // 1/64 s per chunk and checks every 1/16 s: exact in binary, so the check falls on every 4th chunk
    let src = timed(vec![Chunk::Audio(tone(amp, 160)); n], t, 1.0 / 64.0);
    let fallback =
        || -> Audio { Box::pin(stream::iter(vec![Chunk::Audio(b"FALLBACK".to_vec()); 3]).map(Ok)) };
    let gain = gain.map(|g| -> mt_engine::session::Gain { Arc::new(move || g) });
    let out = all(with_fallback(
        src,
        check,
        fallback,
        1.0 / 16.0,
        3,
        gain,
        clock,
    ))
    .await;
    (out, asked.load(Ordering::SeqCst))
}

#[tokio::test]
async fn with_fallback_switches_on_a_hidden_stream() {
    assert_eq!(CAPTURE_SILENT, 0.001);
    assert_eq!(APP_AUDIBLE, 0.03);
    let tag = Chunk::Audio(b"FALLBACK".to_vec());
    let (out, _) = fallback_run(0, true, None, 40).await;
    assert!(
        out.len() < 40 && out[out.len() - 3..] == [tag.clone(), tag.clone(), tag.clone()],
        "{}",
        out.len()
    );
    assert_eq!(
        out.len() - 3,
        13,
        "3 checks in a row: switched right after the 13th chunk"
    );
    assert!(
        !fallback_run(0, false, None, 40).await.0.contains(&tag),
        "meeting quiet: nothing to fix"
    );
    let (out, asked) = fallback_run(3000, true, None, 40).await;
    assert!(!out.contains(&tag), "capture hears it");
    assert_eq!(
        asked, 0,
        "the mixer is asked only when the capture is silent"
    );
    assert!(
        !fallback_run(33, true, Some(4.0), 40).await.0.contains(&tag),
        "a quiet passage of an app turned down"
    );
    assert!(
        fallback_run(0, true, Some(4.0), 40).await.0.contains(&tag),
        "really silent: still hidden"
    );
    let (out, _) = fallback_run(0, true, None, 10).await;
    assert_eq!(
        out.len(),
        10,
        "a capture that ends by itself never starts the fallback"
    );
}

#[tokio::test]
async fn metered_reports_levels_and_silence_hint() {
    let (t, clock) = fake_clock();
    let chunks: Vec<Chunk> = [0, 3000, 30000]
        .iter()
        .map(|&a| Chunk::Audio(tone(a, 1600)))
        .collect();
    let levels: Arc<Mutex<Vec<f64>>> = Arc::default();
    let l = levels.clone();
    let src = timed(chunks.clone(), t.clone(), 0.12);
    let out = all(metered(
        src,
        move |v| l.lock().unwrap().push(v),
        0.1,
        clock.clone(),
    ))
    .await;
    assert_eq!(out, chunks);
    let lv = levels.lock().unwrap().clone();
    assert!(
        lv.len() == 3 && lv[0] == 0.0 && 0.5 < lv[1] && lv[1] < 0.8 && lv[2] > 0.95,
        "{lv:?}"
    );

    let levels: Arc<Mutex<Vec<f64>>> = Arc::default();
    let l = levels.clone();
    let src = timed(vec![Chunk::Audio(tone(30000, 160)); 5], t, 0.02);
    all(metered(src, move |v| l.lock().unwrap().push(v), 0.1, clock)).await;
    assert_eq!(levels.lock().unwrap().len(), 1, "at most once per every_s");

    assert_eq!((SILENT_LEVEL, SILENT_HINT_S), (0.2, 12.0));
    let mut hint = SilenceHint::start(100.0);
    assert!(!hint.level(0.1, 105.0));
    assert!(!hint.due(111.9), "not before 12 s");
    assert!(hint.due(112.0));
    assert!(!hint.due(130.0), "once");
    assert!(hint.level(0.2, 131.0), "sound is back: the stale hint goes");
    assert!(!hint.level(0.5, 132.0));
    assert!(!hint.due(142.0), "12 s from the sound");
    assert!(hint.due(144.0));
}
