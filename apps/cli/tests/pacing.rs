//! The `Player`'s pacing from `--max-speed` and `--max-lag`, as `audio.Player(spec, max_speed=…, max_lag=…)`.

#[path = "../src/voice.rs"]
#[allow(dead_code)]
mod voice;

use mt_dsp::Pacing;

#[test]
fn pacing_is_max_speed_and_max_lag() {
    assert_eq!(
        voice::pacing(1.2, 5.0),
        Pacing {
            target_lag: 0.0,
            max_speed: 1.2,
            max_lag: 5.0,
        }
    );
    assert_eq!(voice::pacing(1.0, 0.0), Pacing::default());
}
