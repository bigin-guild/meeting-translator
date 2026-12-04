use std::sync::{Arc, Mutex};

use mt_core::events::{Event, Num};
use mt_engine::session::{Clock, SELF_ECHO_KEEP_S, SelfEchoFilter, self_echo};

fn clock() -> (Arc<Mutex<f64>>, Clock) {
    let now = Arc::new(Mutex::new(100.0));
    let n = Arc::clone(&now);
    (now, Arc::new(move || *n.lock().unwrap()))
}

fn same(s: &str) -> Event {
    Event::Same(s.to_string())
}

fn echo(s: &str) -> Event {
    Event::SameEcho(s.to_string())
}

#[test]
fn self_echo_keeps_the_meeting() {
    let read = vec![
        "Chúng ta sẽ ra mắt sản phẩm vào tháng sau.".to_string(),
        "Báo cáo đã sẵn sàng.".to_string(),
    ];
    assert!(self_echo("Vâng.", &read));
    assert!(self_echo("Dạ vâng", &read));
    assert!(self_echo("", &read));
    assert!(
        self_echo("ra mắt sản phẩm vào tháng sau", &read),
        "our sentence, heard back"
    );
    assert!(self_echo("báo cáo đã sẵn sàng rồi", &read), "4 of 5 words");
    assert!(
        !self_echo("Tôi nghĩ chúng ta nên hoãn lại một tuần.", &read),
        "someone in the meeting"
    );
    assert!(!self_echo("Anh gửi lại file giúp em nhé", &[]));
}

#[test]
fn self_echo_filter_judges_phrases() {
    let (_, clock) = clock();
    let mut f = SelfEchoFilter::new(clock);
    f.read("Chúng ta sẽ ra mắt sản phẩm vào tháng sau.");
    let mut out = Vec::new();
    for tok in [
        "Tôi", " nghĩ", " chúng", " ta", " nên", " hoãn", " lại", " một", " tuần.",
    ] {
        out.extend(f.feed(same(tok), true));
    }
    assert!(out.is_empty(), "held, not dropped");
    out.extend(f.feed(Event::Endpoint, false));
    assert_eq!(
        out,
        vec![
            same("Tôi nghĩ chúng ta nên hoãn lại một tuần."),
            Event::Endpoint
        ]
    );

    // our own voice heard back, token by token: dropped as one phrase
    let mut out = Vec::new();
    for tok in ["ra", " mắt", " sản", " phẩm"] {
        out.extend(f.feed(same(tok), true));
    }
    out.extend(f.feed(Event::Pause(Num::Int(700)), false));
    assert_eq!(
        out,
        vec![echo("ra mắt sản phẩm"), Event::Pause(Num::Int(700))]
    );

    let mut out = f.feed(same("Vâng."), true);
    out.extend(f.feed(Event::Src("Next".into()), false));
    assert_eq!(out, vec![echo("Vâng."), Event::Src("Next".into())]);

    // the voice's own events never flush what is held; without our voice nothing is held
    assert!(f.feed(same("Dạ"), true).is_empty());
    let audio = Event::Audio {
        track: 0,
        pcm: b"x".to_vec(),
    };
    assert_eq!(f.feed(audio.clone(), false), vec![audio]);
    assert!(
        f.feed(same(" được"), false).is_empty(),
        "goes on with the held phrase"
    );
    assert_eq!(f.feed(Event::Fin, false)[0], echo("Dạ được"));
    assert_eq!(f.feed(same("Okay"), false), vec![same("Okay")]);
    assert_eq!(
        f.feed(Event::SamePartial("Vâng".into()), true),
        vec![echo("Vâng")]
    );
    assert_eq!(
        f.feed(Event::SamePartial("Tôi nghĩ chúng ta nên".into()), true),
        vec![Event::SamePartial("Tôi nghĩ chúng ta nên".into())]
    );
    for boundary in [
        Event::Dst("x".into()),
        Event::Speaker("1".into()),
        Event::Target("en".into(), "vi".into()),
    ] {
        f.feed(same("ra mắt"), true);
        assert_eq!(
            f.feed(boundary.clone(), false),
            vec![echo("ra mắt"), boundary]
        );
    }
}

#[test]
fn old_sentences_no_longer_count() {
    let (now, clock) = clock();
    let mut f = SelfEchoFilter::new(clock);
    f.read("Chúng ta sẽ ra mắt sản phẩm vào tháng sau.");
    *now.lock().unwrap() += SELF_ECHO_KEEP_S;
    f.feed(same("ra mắt sản phẩm"), true);
    assert_eq!(f.flush(), vec![echo("ra mắt sản phẩm")], "still recent");
    *now.lock().unwrap() += 0.01;
    f.feed(same("ra mắt sản phẩm"), true);
    assert_eq!(f.flush(), vec![same("ra mắt sản phẩm")], "too old");
    assert!(f.flush().is_empty());
}
