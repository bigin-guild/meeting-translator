//! `Player.max_speed` changed while the player plays (`Session.set_catch_up`), with a device that drops what it gets.

use std::io;
use std::sync::{Arc, Mutex};

use mt_dsp::{Pacing, Player, Sink};

const RATE: u32 = 24000;

struct Nowhere;

impl Sink for Nowhere {
    fn write(&mut self, _: &[i16]) -> io::Result<()> {
        Ok(())
    }
}

// tests/pace_test.py's tone(): 8000 · sin(2π·hz·t), cut toward zero
fn tone(seconds: f64) -> Vec<i16> {
    let n = (f64::from(RATE) * seconds) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(RATE);
            (8000.0 * (2.0 * std::f64::consts::PI * 220.0 * t).sin()) as i16
        })
        .collect()
}

fn sentence(p: &Player) {
    p.start_sentence(0);
    p.write(&tone(3.0), 0);
    p.end_sentence(0);
}

/// The first sentence plays at `first`; when it starts, the speed becomes `then` and two more sentences come. The tempo
/// of each sentence played.
fn play(first: f64, then: f64) -> Vec<f64> {
    let (p, run) = Player::new(
        RATE,
        RATE,
        1,
        Pacing::default(),
        Box::new(Nowhere),
        Arc::new(|| 0.0),
    )
    .expect("a player");
    p.set_max_speed(first);
    let tempos = Arc::new(Mutex::new(Vec::new()));
    let (seen, more) = (tempos.clone(), p.clone());
    p.set_on_played(Some(Box::new(move |_, tempo, _| {
        let mut seen = seen.lock().unwrap();
        seen.push(tempo);
        if seen.len() == 1 {
            more.set_max_speed(then);
            sentence(&more);
            sentence(&more);
            more.close(true);
        }
    })));
    sentence(&p);
    run.run().expect("played");
    tempos.lock().unwrap().clone()
}

#[test]
fn player_max_speed_read_at_each_sentence() {
    assert_eq!(play(1.0, 1.3), [1.0, 1.3, 1.3], "caught up from then on");
    assert_eq!(play(1.3, 1.0), [1.3, 1.0, 1.0], "pacing off from then on");
}
