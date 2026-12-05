//! `cable_watch` (the silent-cable part of tests/app_test.py's `test_cable_relay`), `app_playing`,
//! `cable_level_notes` (the notes part of `test_app_router`) and `follow_default`, on `FakeVolume` and `FakeAudio`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{StreamExt, stream};
use mt_engine::session::{
    APP_AUDIBLE, Audio, Check, Clock, QUIET_APP, app_playing, cable_level_notes, cable_watch,
    follow_default,
};
use mt_engine::soniox::client::{AudioError, Chunk};
use mt_platform::fake::{FakeAudio, FakeVolume};
use mt_platform::{AppVolume, Devices, Relay};

const CABLE: &str = "Hi-Fi Cable Output (VB-Audio Hi-Fi Cable)";
const CABLE_IN: &str = "Hi-Fi Cable Input (VB-Audio Hi-Fi Cable)";

async fn watch(playing: bool) -> (usize, usize) {
    let t = Arc::new(Mutex::new(1000.0));
    let read = t.clone();
    let clock: Clock = Arc::new(move || *read.lock().unwrap());
    // 1/64 s per chunk, checks every 1/32 s: exact in binary
    let src: Audio = Box::pin(stream::iter(0..30).map(move |i| {
        *t.lock().unwrap() = 1000.0 + f64::from(i) / 64.0;
        Ok::<Chunk, AudioError>(Chunk::Audio(vec![0; 320]))
    }));
    let check: Check = Arc::new(move || Ok(playing));
    let told = Arc::new(AtomicUsize::new(0));
    let tell = told.clone();
    let out: Vec<_> = cable_watch(
        src,
        check,
        move || {
            tell.fetch_add(1, Ordering::SeqCst);
        },
        1.0 / 32.0,
        3,
        clock,
    )
    .collect()
    .await;
    assert!(
        out.iter()
            .all(|c| c.as_ref().unwrap() == &Chunk::Audio(vec![0; 320]))
    );
    (told.load(Ordering::SeqCst), out.len())
}

#[tokio::test]
async fn cable_watch_says_a_silent_cable_once() {
    assert_eq!(
        watch(true).await,
        (1, 30),
        "silent cable, something plays elsewhere: said once"
    );
    assert_eq!(
        watch(false).await,
        (0, 30),
        "nothing plays anywhere: nothing to say"
    );

    assert_eq!(APP_AUDIBLE, 0.03);
    let me = std::process::id();
    let fake = FakeVolume::new(me);
    fake.add_session(me, "meeting-translator.exe", "Speakers", 1.0, 0.9);
    fake.add_session(41, "ms-teams.exe", "Speakers", 1.0, 0.03);
    fake.add_session(42, "chrome.exe", "Speakers", 1.0, 0.0);
    let volume: Arc<Mutex<dyn AppVolume>> = Arc::new(Mutex::new(fake.clone()));
    let teams = app_playing(volume.clone(), Some("ms-teams.exe"));
    let any = app_playing(volume.clone(), None);
    assert!(
        !teams().unwrap(),
        "a peak of exactly APP_AUDIBLE is not audible"
    );
    assert!(!any().unwrap(), "our own sound does not count");
    fake.add_session(43, "chrome.exe", "Speakers", 1.0, 0.031);
    assert!(any().unwrap());
    assert!(
        !teams().unwrap(),
        "another app's sound does not count for Teams"
    );
    assert!(app_playing(volume, Some("Chrome.exe"))().unwrap());
}

fn fake_audio() -> FakeAudio {
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
    let fake = FakeAudio::new(Devices {
        mic: names(&["Mic Array (Test Audio)", CABLE]),
        loopback: Vec::new(),
        out: names(&[
            "Speakers (BOYA)",
            "Headphones (MDR)",
            "Broken (X)",
            CABLE_IN,
        ]),
    });
    fake.set_input_format(48000, 2);
    fake.set_output_format(48000, 2);
    fake
}

#[tokio::test(start_paused = true)]
async fn cable_notes_and_follow_default() {
    assert_eq!(QUIET_APP, 0.5);
    let fake = FakeVolume::new(std::process::id());
    fake.add_session(41, "ms-teams.exe", CABLE_IN, 0.3, 0.0);
    fake.add_session(42, "chrome.exe", CABLE_IN, 0.8, 0.0);
    fake.add_session(43, "zoom.exe", CABLE_IN, 0.2, 0.0);
    fake.add_session(44, "slack.exe", "Speakers (BOYA)", 0.1, 0.0);
    assert_eq!(
        cable_level_notes(CABLE, Some(0.3), &fake),
        [
            "Âm lượng của app trong Volume Mixer của Windows đang ở 30%, làm tiếng cuộc họp nhỏ đi: đã đưa về 100%.",
            "Microsoft Teams đang phát vào cáp ở 30% nên tiếng cuộc họp nhỏ: kéo Microsoft Teams lên 100% trong \
             Volume Mixer của Windows và thanh âm lượng loa trong Teams (mũi tên cạnh nút Mic).",
            "Zoom đang phát vào cáp ở 20% nên tiếng cuộc họp nhỏ: kéo Zoom lên 100% trong Volume Mixer của Windows.",
        ]
    );
    assert!(
        cable_level_notes(CABLE, Some(0.125), &fake)[0].contains("đang ở 12%,"),
        "Python's round: halves to even"
    );
    let loud = FakeVolume::new(std::process::id());
    loud.add_session(41, "ms-teams.exe", CABLE_IN, 0.9, 0.0);
    loud.add_session(42, "chrome.exe", CABLE_IN, 0.5, 0.0);
    assert!(
        cable_level_notes(CABLE, None, &loud).is_empty(),
        "nothing to say"
    );

    let audio = fake_audio();
    audio.refuse("Broken (X)");
    audio.set_default_output("Speakers (BOYA)");
    let relay = Arc::new(
        Relay::open(
            Arc::new(audio.clone()),
            CABLE,
            None,
            Arc::new(|| 0.0),
            Arc::new(|| Some(0.3)),
        )
        .unwrap(),
    );
    audio.set_default_output("Headphones (MDR)");
    let warnings: Arc<Mutex<Vec<String>>> = Arc::default();
    let w = warnings.clone();
    let script = async {
        tokio::time::sleep(Duration::from_millis(2500)).await;
        audio.set_default_output("AirPods (new)");
        tokio::time::sleep(Duration::from_millis(2000)).await;
        audio.set_default_output("Broken (X)");
        tokio::time::sleep(Duration::from_millis(2000)).await;
    };
    tokio::select! {
        _ = follow_default(relay.clone(), move |m| w.lock().unwrap().push(m), 2.0) => panic!("it keeps running"),
        _ = script => {}
    }
    let got = warnings.lock().unwrap().clone();
    assert_eq!(got.len(), 4, "{got:?}");
    assert_eq!(
        got[0],
        "Tiếng gốc chuyển sang phát ra “Headphones (MDR)” (thiết bị mặc định mới của Windows)."
    );
    assert_eq!(
        got[1],
        "Âm lượng của app trên “Headphones (MDR)” trong Volume Mixer đang ở 30%: đã đưa về 100%."
    );
    assert_eq!(
        got[2],
        "Windows vừa chọn “AirPods (new)” làm thiết bị phát mặc định nhưng app chưa thấy thiết bị này (kết nối sau \
         khi app mở): tiếng gốc vẫn phát ra “Headphones (MDR)”. Thoát hẳn app rồi mở lại để dùng “AirPods (new)”."
    );
    assert!(
        got[3].starts_with("Không phát được tiếng gốc ra thiết bị mặc định mới (")
            && got[3].ends_with("), vẫn phát ra “Headphones (MDR)”. Chọn hẳn loa / tai nghe ở mục “Phát giọng dịch vào” (tab Thiết bị)."),
        "{}",
        got[3]
    );
    relay.close();
}
