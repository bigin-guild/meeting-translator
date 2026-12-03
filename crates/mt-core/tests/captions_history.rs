//! `Captions::lines` takes any history, as Python's `max(0, history) + 1` does.

use mt_core::captions::Captions;
use mt_core::events::Event;

#[test]
fn unbounded_history_with_nobody_speaking_returns_every_pair() {
    let mut c = Captions::new(3);
    for s in ["One.", " Two.", " Three.", " Four."] {
        c.feed(&Event::Same(s.into()), 1.0);
    }
    c.feed(&Event::Endpoint, 2.0);
    let dst: Vec<String> = c
        .lines(usize::MAX, false)
        .into_iter()
        .map(|l| l.dst)
        .collect();
    assert_eq!(dst, ["Two.", "Three.", "Four."]);
}
