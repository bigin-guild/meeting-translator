use std::collections::{HashSet, VecDeque};

use mt_core::echoguard::words;
use mt_core::events::Event;

use super::Clock;

/// After our voice ends, what the capture still hears of it is not the meeting.
pub const SELF_ECHO_TAIL_S: f64 = 1.5;
/// How long a sentence our voice read can still come back as an echo.
pub const SELF_ECHO_KEEP_S: f64 = 15.0;
/// Words: what is left of our voice comes back as a "Vâng." / "Dạ." more than as its words.
pub const SELF_ECHO_SHORT: usize = 2;
/// Share of a longer phrase's words our voice just read for it to be our own voice.
pub const SELF_ECHO_SHARE: f64 = 0.6;

// Python's deque(maxlen=50)
const SPOKEN_MAX: usize = 50;

/// Is `text`, heard in the target language while our voice plays, our own voice and not the meeting? Only a scrap
/// of a word or two, or a phrase most of whose words our voice just read (`spoken`, the sentences it read lately).
pub fn self_echo(text: &str, spoken: &[String]) -> bool {
    let said = words(text);
    if said.len() <= SELF_ECHO_SHORT {
        return true;
    }
    let read: HashSet<String> = spoken.iter().flat_map(|s| words(s)).collect();
    let known = said.iter().filter(|w| read.contains(*w)).count();
    known as f64 >= SELF_ECHO_SHARE * said.len() as f64
}

fn boundary(event: &Event) -> bool {
    matches!(
        event,
        Event::Src(_)
            | Event::Dst(_)
            | Event::Endpoint
            | Event::Fin
            | Event::Pause(_)
            | Event::Speaker(_)
            | Event::Target(..)
    )
}

/// The listen direction's speech in the target language while our voice plays on the device it captures, judged a
/// whole phrase at a time: final `same` words heard then are held until the next boundary, and the phrase goes on
/// as `same`, or as `same_echo` (raw log only) when it is our own voice.
pub struct SelfEchoFilter {
    held: Vec<String>,
    // (clock time, sentence) our voice began reading
    spoken: VecDeque<(f64, String)>,
    clock: Clock,
}

impl SelfEchoFilter {
    pub fn new(clock: Clock) -> SelfEchoFilter {
        SelfEchoFilter {
            held: Vec::new(),
            spoken: VecDeque::new(),
            clock,
        }
    }

    /// Our voice began reading `sentence`.
    pub fn read(&mut self, sentence: &str) {
        if self.spoken.len() == SPOKEN_MAX {
            self.spoken.pop_front();
        }
        self.spoken
            .push_back(((self.clock)(), sentence.to_string()));
    }

    fn recent(&mut self) -> Vec<String> {
        while let Some((at, _)) = self.spoken.front() {
            if (self.clock)() - at > SELF_ECHO_KEEP_S {
                self.spoken.pop_front();
            } else {
                break;
            }
        }
        self.spoken.iter().map(|(_, s)| s.clone()).collect()
    }

    fn judge(&mut self, text: String, kept: fn(String) -> Event) -> Event {
        if self_echo(&text, &self.recent()) {
            Event::SameEcho(text)
        } else {
            kept(text)
        }
    }

    /// The held phrase, judged.
    pub fn flush(&mut self) -> Vec<Event> {
        if self.held.is_empty() {
            return Vec::new();
        }
        let text = std::mem::take(&mut self.held).concat();
        vec![self.judge(text, Event::Same)]
    }

    /// What to pass on for one event, in order. `hearing`: our voice plays (or just did) on the device the capture
    /// listens to.
    pub fn feed(&mut self, event: Event, hearing: bool) -> Vec<Event> {
        match event {
            Event::Same(text) if hearing || !self.held.is_empty() => {
                self.held.push(text);
                Vec::new()
            }
            // the unstable tail: already the whole phrase so far
            Event::SamePartial(text) if hearing => vec![self.judge(text, Event::SamePartial)],
            event => {
                let mut out = if boundary(&event) {
                    self.flush()
                } else {
                    Vec::new()
                };
                out.push(event);
                out
            }
        }
    }
}
