//! An error ends `with_fallback` after its switch and `cable_watch` after its warning, an empty exe is any app but
//! us, and a cancelled `Cancel` stays cancelled.

use std::sync::{Arc, Mutex};

use futures_util::{StreamExt, stream};
use mt_engine::session::{Audio, Cancel, Check, Clock, app_playing, cable_watch, with_fallback};
use mt_engine::soniox::client::{AudioError, Chunk};
use mt_platform::AppVolume;
use mt_platform::fake::FakeVolume;

fn clock_of(t: &Arc<Mutex<f64>>) -> Clock {
    let read = t.clone();
    Arc::new(move || *read.lock().unwrap())
}

// Silent chunks 1/64 s apart on the clock `t`, then an error, then audio again.
fn silent_then_error(t: Arc<Mutex<f64>>, n: usize) -> Audio {
    let mut items: Vec<Result<Chunk, AudioError>> =
        (0..n).map(|_| Ok(Chunk::Audio(vec![0; 320]))).collect();
    items.push(Err("device lost".into()));
    items.push(Ok(Chunk::Audio(vec![9; 320])));
    Box::pin(
        stream::iter(items.into_iter().enumerate()).map(move |(i, item)| {
            *t.lock().unwrap() = 1000.0 + i as f64 / 64.0;
            item
        }),
    )
}

async fn after_error(source: Audio) -> Vec<String> {
    source
        .map(|item| match item {
            Ok(Chunk::Audio(p)) => format!("audio {}", p[0]),
            Ok(Chunk::Finalize) => "finalize".into(),
            Err(e) => format!("error {e}"),
        })
        .collect()
        .await
}

#[tokio::test]
async fn an_error_of_the_fallback_ends_with_fallback() {
    let t = Arc::new(Mutex::new(1000.0));
    let playing: Check = Arc::new(|| Ok(true));
    let ft = Arc::new(Mutex::new(2000.0));
    let fallback = move || silent_then_error(ft, 2);
    let tt = t.clone();
    let src: Audio = Box::pin(stream::iter(0..40).map(move |i| {
        *tt.lock().unwrap() = 1000.0 + f64::from(i) / 64.0;
        Ok(Chunk::Audio(vec![0; 320]))
    }));
    let out = after_error(with_fallback(
        src,
        playing,
        fallback,
        1.0 / 16.0,
        1,
        None,
        clock_of(&t),
    ))
    .await;
    assert_eq!(
        out.last().map(String::as_str),
        Some("error device lost"),
        "{out:?}"
    );
}

#[tokio::test]
async fn an_error_after_the_warning_ends_cable_watch() {
    let t = Arc::new(Mutex::new(1000.0));
    let told = Arc::new(Mutex::new(0));
    let tell = told.clone();
    let out = after_error(cable_watch(
        silent_then_error(t.clone(), 6),
        Arc::new(|| Ok(true)),
        move || *tell.lock().unwrap() += 1,
        1.0 / 32.0,
        1,
        clock_of(&t),
    ))
    .await;
    assert_eq!(*told.lock().unwrap(), 1);
    assert_eq!(out.len(), 7, "{out:?}");
    assert_eq!(out[6], "error device lost");
}

#[tokio::test]
async fn an_empty_exe_is_any_app_but_us() {
    let fake = FakeVolume::new(std::process::id());
    fake.add_session(41, "chrome.exe", "Speakers", 1.0, 0.5);
    let volume: Arc<Mutex<dyn AppVolume>> = Arc::new(Mutex::new(fake));
    assert!(app_playing(volume, Some(""))().unwrap());
}

#[tokio::test]
async fn a_cancelled_cancel_stays_cancelled() {
    let stopped = Cancel::new();
    stopped.cancel();
    assert_eq!(stopped.run(async { 1 }).await, None, "the first run");
    assert_eq!(stopped.run(async { 2 }).await, None, "and every later one");
}
