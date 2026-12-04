//! The meeting apps' mic moved to the cable and back, your own voice into the cable while the Speak direction is not
//! running, and the language keys (`app.py` `_mic_routing_wanted`, `_update_routing`, `_route_done`,
//! `_idle_voice_target`, `_update_idle_voice`, `pick_speak_lang`; tests/app_test.py's
//! `test_mic_routing_kept_while_paused` and the own-voice part of `test_gui_smoke`), on the platform fakes only: no
//! real app's mic, device or routing is touched.

use std::sync::{Arc, Mutex};

use mt_dsp::OwnVoice;
use mt_engine::session::{
    IdleVoice, LangPick, LangSwitch, MicRouting, Platform, Speaking, pick_speak_lang,
};
use mt_platform::fake::{FakeAudio, FakeRouter, FakeVirtualMic, FakeVolume};
use mt_platform::process::MEETING_APPS;
use mt_platform::{AppRouter, AppVolume, Devices, NotSupported, VirtualMic};

const ME: &str = "meeting-translator.exe";
const MIC: &str = "Microphone (Fictional Audio)";
const SPEAKERS: &str = "Speakers (Fictional Audio)";
const CABLE_IN: &str = "CABLE Input (VB-Audio Virtual Cable)";
const CABLE_OUT: &str = "CABLE Output (VB-Audio Virtual Cable)";

fn cables() -> Arc<dyn VirtualMic> {
    Arc::new(FakeVirtualMic::new(&[(CABLE_IN, CABLE_OUT)]))
}

/// The recording side's router: only the meeting apps may be moved. Teams and Chrome run on the real mic, a
/// recorder that is not a meeting app too.
fn mic_router() -> FakeRouter {
    let only: Vec<&str> = MEETING_APPS.iter().map(|(exe, _)| *exe).collect();
    let r = FakeRouter::new(&[MIC, CABLE_OUT], ME, Some(&only));
    r.run_app("ms-teams.exe", MIC, false);
    r.run_app("chrome.exe", MIC, false);
    r.run_app("obs64.exe", MIC, true);
    r
}

fn translating() -> Speaking<'static> {
    Speaking {
        active: true,
        paused: false,
        enabled: true,
        voice_out: "CABLE Input",
        device: "",
        state: "on",
        mode: "always",
        dst: "en",
        mic_auto: true,
    }
}

fn on_cable(r: &FakeRouter) -> bool {
    r.device_of("ms-teams.exe").as_deref() == Some(CABLE_OUT)
        && r.device_of("chrome.exe").as_deref() == Some(CABLE_OUT)
}

fn on_mic(r: &FakeRouter) -> bool {
    r.device_of("ms-teams.exe").as_deref() == Some(MIC)
        && r.device_of("chrome.exe").as_deref() == Some(MIC)
}

const MOVED: &str = "Đã chuyển micro của Google Chrome (Meet…), Microsoft Teams sang cáp ảo để người khác nghe giọng \
                     dịch. Cuộc gọi đang diễn ra có thể cần tắt rồi bật lại micro (hoặc vào lại cuộc họp / tải lại \
                     trang) mới nhận.";

#[test]
fn mic_routing_kept_while_paused() {
    let r = mic_router();
    let mut m = MicRouting::new(Box::new(r.clone()), cables());
    assert_eq!(
        m.update(&translating(), 10.0, true),
        Some(Ok(MOVED.to_string()))
    );
    assert!(on_cable(&r));
    assert_eq!(
        r.device_of("obs64.exe").as_deref(),
        Some(MIC),
        "only meeting apps"
    );
    // what toggle_pause sets: your own voice goes into the cable meanwhile, so the apps stay on it
    let paused = Speaking {
        active: false,
        paused: true,
        state: "off",
        ..translating()
    };
    assert_eq!(m.update(&paused, 20.0, true), None);
    assert!(
        on_cable(&r) && r.pending(),
        "a pause keeps the mic on the cable"
    );
    let stopped = Speaking {
        paused: false,
        ..paused
    };
    assert_eq!(m.update(&stopped, 30.0, true), None);
    assert!(on_mic(&r), "a full stop puts the real mic back");
    assert!(!r.pending(), "nothing left in the restore file");
}

#[test]
fn mic_routing_only_into_a_cable() {
    let cases = [
        Speaking {
            voice_out: SPEAKERS,
            ..translating()
        },
        Speaking {
            voice_out: "none",
            ..translating()
        },
        Speaking {
            mic_auto: false,
            ..translating()
        },
        Speaking {
            enabled: false,
            ..translating()
        },
    ];
    for s in cases {
        let r = mic_router();
        let mut m = MicRouting::new(Box::new(r.clone()), cables());
        assert_eq!(m.update(&s, 10.0, true), None, "{s:?}");
        assert!(on_mic(&r) && !r.pending(), "{s:?}");
    }
    let mut none = MicRouting::new(Box::new(NotSupported), cables());
    assert_eq!(none.update(&translating(), 10.0, true), None);

    // at most one move every 2 s unless forced: an app started meanwhile is moved at the next one
    let r = mic_router();
    let mut m = MicRouting::new(Box::new(r.clone()), cables());
    assert!(m.update(&translating(), 10.0, false).is_some());
    r.run_app("zoom.exe", MIC, false);
    assert_eq!(m.update(&translating(), 11.0, false), None);
    assert_eq!(r.device_of("zoom.exe").as_deref(), Some(MIC));
    let note = m.update(&translating(), 12.0, false);
    assert!(
        matches!(&note, Some(Ok(t)) if t.starts_with("Đã chuyển micro của Zoom sang cáp ảo")),
        "{note:?}"
    );
    assert_eq!(r.device_of("zoom.exe").as_deref(), Some(CABLE_OUT));
    // quit: every meeting app back on its own mic
    let mut back = m.restore().unwrap();
    back.sort();
    assert_eq!(back, ["chrome.exe", "ms-teams.exe", "zoom.exe"]);
    assert!(on_mic(&r) && !r.pending());

    // a run that crashed left Teams on the cable: put back when made
    let r = mic_router();
    r.run_app("ms-teams.exe", CABLE_OUT, false);
    r.crashed_with(&[("ms-teams.exe", MIC)]);
    let _m = MicRouting::new(Box::new(r.clone()), cables());
    assert_eq!(r.device_of("ms-teams.exe").as_deref(), Some(MIC));
}

#[test]
fn mic_route_failure_is_said_once() {
    let r = mic_router();
    let mut m = MicRouting::new(Box::new(r.clone()), cables());
    let s = Speaking {
        voice_out: "Voicemeeter Input",
        ..translating()
    };
    let failed = "Không tự chuyển được micro của ứng dụng họp sang cáp ảo (không thấy đầu thu (micro) của cáp \
                  “Voicemeeter Input”). Hãy tự chọn micro “Voicemeeter Output” trong ứng dụng họp (Teams: Cài đặt → \
                  Thiết bị → Micro; trình duyệt: biểu tượng micro trên thanh địa chỉ).";
    assert_eq!(m.update(&s, 10.0, true), Some(Err(failed.to_string())));
    assert_eq!(m.update(&s, 20.0, true), None, "not again for that cable");
    m.retry();
    assert_eq!(m.update(&s, 30.0, true), Some(Err(failed.to_string())));
    // another cable is tried at once
    assert_eq!(
        m.update(&translating(), 40.0, true),
        Some(Ok(MOVED.to_string()))
    );
    // a router that refuses
    let refusing = FakeRouter::new(&[MIC], ME, None);
    refusing.run_app("ms-teams.exe", MIC, false);
    let mut m = MicRouting::new(Box::new(refusing), cables());
    let note = m.update(&translating(), 10.0, true);
    assert!(
        matches!(&note, Some(Err(t)) if t.starts_with("Không tự chuyển được micro của ứng dụng họp sang cáp ảo (")
            && t.contains("Hãy tự chọn micro “CABLE Output”")),
        "{note:?}"
    );
}

fn idle() -> IdleVoice {
    let audio = FakeAudio::new(Devices {
        mic: vec![MIC.into()],
        loopback: vec![],
        out: vec![SPEAKERS.into(), CABLE_IN.into()],
    });
    let volume: Arc<Mutex<dyn AppVolume>> = Arc::new(Mutex::new(FakeVolume::new(1)));
    let platform = Platform::new(Arc::new(audio), volume, Arc::new(|| None));
    IdleVoice::new(
        platform,
        Arc::new(Mutex::new(OwnVoice::default())),
        Arc::new(|| 0.0),
    )
}

#[test]
fn own_voice_into_the_cable_while_speak_is_not_running() {
    let mut v = idle();
    let not_started = Speaking {
        active: false,
        state: "off",
        ..translating()
    };
    // not translating your voice yet: the meeting, listening to the cable, hears you as you are
    assert_eq!(v.update(&not_started, false), None);
    assert_eq!(v.names(), Some((MIC, CABLE_IN)));
    // real speakers: never your own voice in the room
    let speakers = Speaking {
        voice_out: SPEAKERS,
        ..not_started
    };
    assert_eq!(v.update(&speakers, false), None);
    assert_eq!(v.names(), None);
    assert_eq!(v.update(&not_started, false), None);
    assert_eq!(v.names(), Some((MIC, CABLE_IN)));
    // the Speak direction takes over
    let starting = Speaking {
        active: true,
        state: "starting",
        ..not_started
    };
    assert_eq!(v.update(&starting, false), None);
    assert_eq!(v.names(), None);
    let on = Speaking {
        state: "on",
        ..starting
    };
    assert_eq!(v.update(&on, true), None);
    assert_eq!(v.names(), None);
    // it stopped or failed: back to your own voice
    let failed = Speaking {
        state: "error",
        ..starting
    };
    assert_eq!(v.update(&failed, false), None);
    assert_eq!(v.names(), Some((MIC, CABLE_IN)));
    assert_eq!(v.update(&on, true), None);
    assert_eq!(v.names(), None);
    // "Nói" switched off while running: your own voice as well
    let off = Speaking {
        enabled: false,
        ..on
    };
    assert_eq!(v.update(&off, true), None);
    assert_eq!(v.names(), Some((MIC, CABLE_IN)));
    // the Speak direction starts: closed before it opens the cable, opened again when it wants it
    v.close();
    assert_eq!(v.names(), None);
    assert_eq!(v.update(&off, true), None);
    assert_eq!(v.names(), Some((MIC, CABLE_IN)));
    // a chosen mic
    let chosen = Speaking {
        device: "Microphone",
        ..off
    };
    assert_eq!(v.update(&chosen, true), None);
    assert_eq!(v.names(), Some((MIC, CABLE_IN)));
}

#[test]
fn own_voice_cable_that_does_not_open() {
    let mut v = idle();
    let s = Speaking {
        active: false,
        state: "off",
        voice_out: "Voicemeeter Input",
        ..translating()
    };
    let note = v.update(&s, false);
    assert!(
        matches!(&note, Some(t) if t.starts_with("Không chuyển được giọng thật vào Voicemeeter Input: ")),
        "{note:?}"
    );
    assert_eq!(v.names(), None);
    assert_eq!(v.update(&s, false), None, "said once for that cable");
    let cable = Speaking {
        voice_out: "CABLE Input",
        ..s
    };
    assert_eq!(v.update(&cable, false), None);
    assert_eq!(v.names(), Some((MIC, CABLE_IN)));
}

fn pick(s: &Speaking, running: bool, code: &str) -> Result<LangPick, String> {
    pick_speak_lang(s, running, code, "Ctrl+Alt+2")
}

#[test]
fn language_key() {
    let s = translating();
    assert_eq!(
        pick(&s, true, ""),
        Err(
            "Chưa chọn ngôn ngữ cho phím Ctrl+Alt+2 (tab Họp, thẻ Nói, mục “Phím đổi ngôn ngữ”)."
                .to_string()
        )
    );
    assert_eq!(
        pick(&s, true, "en"),
        Ok(LangPick {
            switch: LangSwitch::Same,
            text: "Lời bạn đang được dịch sang Tiếng Anh.".into()
        })
    );
    // running: the direction moves to the new language on its own, nothing restarts
    assert_eq!(
        pick(&s, true, "ja"),
        Ok(LangPick {
            switch: LangSwitch::Live,
            text: "Lời bạn được dịch sang Tiếng Nhật.".into()
        })
    );
    let key = Speaking { mode: "key", ..s };
    assert_eq!(pick(&key, true, "ko").unwrap().switch, LangSwitch::Live);
    // a code without a name is shown as it is
    assert_eq!(
        pick(&s, true, "pt").unwrap().text,
        "Lời bạn được dịch sang pt."
    );
    // real voice: no connection to move, the setting changes
    let real = Speaking { mode: "real", ..s };
    assert_eq!(
        pick(&real, true, "ja"),
        Ok(LangPick {
            switch: LangSwitch::Restart,
            text: "Lời bạn được dịch sang Tiếng Nhật. Đang dùng giọng thật: Ctrl+Alt+V để bật giọng dịch."
                .into()
        })
    );
    assert_eq!(
        pick(&real, true, "en").unwrap().text,
        "Lời bạn đang được dịch sang Tiếng Anh. Đang dùng giọng thật: Ctrl+Alt+V để bật giọng dịch."
    );
    // not translating, or Nói off
    let stopped = Speaking {
        active: false,
        state: "off",
        ..s
    };
    assert_eq!(
        pick(&stopped, false, "ja"),
        Ok(LangPick {
            switch: LangSwitch::Restart,
            text: "Lời bạn được dịch sang Tiếng Nhật. Chiều Nói đang tắt.".into()
        })
    );
    let off = Speaking {
        enabled: false,
        ..s
    };
    assert_eq!(
        pick(&off, false, "ja").unwrap().text,
        "Lời bạn được dịch sang Tiếng Nhật. Chiều Nói đang tắt."
    );
    // translating but the run has not started yet (or failed): restarted in the new language
    assert_eq!(pick(&s, false, "ja").unwrap().switch, LangSwitch::Restart);
}
