//! A hook may change the player's hooks while it runs, as Python's attribute assignments allow.

use mt_dsp::{Monotonic, Pacing, Player, Sink};
use std::io;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Discard;

impl Sink for Discard {
    fn write(&mut self, _: &[i16]) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn hooks_that_replace_hooks_do_not_stop_the_voice() {
    let clock: Monotonic = Arc::new(|| 0.0);
    let (p, run) = Player::new(8000, 8000, 2, Pacing::default(), Box::new(Discard), clock).unwrap();
    p.set_overlap(true);
    let calls = Arc::new(Mutex::new(Vec::<&str>::new()));
    let (me, c) = (p.clone(), calls.clone());
    p.set_recorder(Some(Box::new(move |_: &[i16]| {
        c.lock().unwrap().push("recorder");
        me.set_recorder(None);
    })));
    let (me, c) = (p.clone(), calls.clone());
    p.set_on_played(Some(Box::new(move |_: usize, _: f64, _: f64| {
        c.lock().unwrap().push("played");
        let c2 = c.clone();
        me.set_on_played(Some(Box::new(move |_: usize, _: f64, _: f64| {
            c2.lock().unwrap().push("played again")
        })));
    })));
    let (me, c) = (p.clone(), calls.clone());
    p.set_echo_ref(Some(Box::new(move |_: &[i16], _: u32| {
        c.lock().unwrap().push("echo");
        me.set_echo_ref(None);
    })));
    for k in [0, 1, 0] {
        p.start_sentence(k);
        p.write(&[1000; 400], k);
        p.end_sentence(k);
    }
    p.close(true);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(run.run().is_ok()).unwrap());
    let ok = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("playback stuck: a hook changing the hooks deadlocked it");
    assert!(ok);
    let calls = calls.lock().unwrap();
    let count = |what| calls.iter().filter(|&&c| c == what).count();
    assert_eq!(count("recorder"), 1, "removed by itself: {calls:?}");
    assert_eq!(count("echo"), 1, "removed by itself: {calls:?}");
    assert_eq!(count("played"), 1, "replaced by itself: {calls:?}");
    assert_eq!(
        count("played again"),
        2,
        "the replacement reports the rest: {calls:?}"
    );
}
