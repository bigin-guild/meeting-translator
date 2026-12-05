//! Review fixes of `Passthrough` and `Relay`: the device buffer they play into, and outputs at odd rates.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mt_dsp::OwnVoice;
use mt_platform::fake::FakeAudio;
use mt_platform::{Devices, Passthrough, Relay};

fn fake() -> FakeAudio {
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
    FakeAudio::new(Devices {
        mic: names(&["Mic Array (Test Audio)", "CABLE Output (Test Cable)"]),
        loopback: Vec::new(),
        out: names(&["Speakers (Test Audio)"]),
    })
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "timed out waiting: {what}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn an_output_under_100_hz_still_plays() {
    let fake = fake();
    fake.set_output_format(50, 1);
    let pt = Passthrough::open(
        &fake,
        None,
        None,
        Arc::new(|| false),
        1.0,
        Arc::new(Mutex::new(OwnVoice::default())),
        Arc::new(|| 0.0),
    )
    .unwrap();
    until("the passthrough writes frames", || {
        !fake.played("Speakers (Test Audio)").is_empty()
    });
    pt.close();
    let n = fake.played("Speakers (Test Audio)").len();
    let relay = Relay::open(
        Arc::new(fake.clone()),
        "CABLE Output",
        None,
        Arc::new(|| 1.0),
        Arc::new(|| None),
    )
    .unwrap();
    until("the relay writes frames", || {
        fake.played("Speakers (Test Audio)").len() > n
    });
    relay.close();
}

#[cfg(windows)]
#[test]
fn live_output_keeps_a_short_device_buffer() {
    use std::io::Write;

    use mt_platform::{AudioOutput, Wasapi};
    let Ok(mut out) = Wasapi.live_output(None) else {
        let _ = writeln!(
            std::io::stderr(),
            "SKIP live_output_keeps_a_short_device_buffer: no output device"
        );
        return;
    };
    let (rate, channels) = (out.rate() as usize, usize::from(out.channels()));
    let block = vec![0i16; rate / 100 * channels];
    let start = Instant::now();
    for _ in 0..30 {
        out.write(&block).unwrap();
    }
    // 300 ms of silence: with a 100 ms device buffer the writes return after about 200 ms, with a short one after
    // nearly all of it has played
    let took = start.elapsed();
    assert!(
        took >= Duration::from_millis(250),
        "the device took {took:?} of 300 ms ahead"
    );
}

#[test]
fn a_pipe_hears_what_is_fed_after_it_opened() {
    let fake = fake();
    fake.set_input_format(48000, 1);
    fake.set_output_format(48000, 1);
    let pt = Passthrough::open(
        &fake,
        None,
        None,
        Arc::new(|| false),
        1.0,
        Arc::new(Mutex::new(OwnVoice {
            volume: 1.0,
            auto_level: false,
            reduce_room: false,
        })),
        Arc::new(|| 0.0),
    )
    .unwrap();
    thread::sleep(Duration::from_millis(50));
    for _ in 0..5 {
        fake.feed_input("Mic Array (Test Audio)", vec![8000; 480]);
    }
    until("the voice fed after opening is played", || {
        fake.played("Speakers (Test Audio)").contains(&7999)
    });
    pt.close();
}
