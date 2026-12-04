//! Which voice reads which meeting speaker, and voice names as Soniox knows them, ported from `mt/soniox.py`.

use crate::fillers::lower;
use crate::text::strip;

/// A speaker's or a voice's gender, as `mt.pitch` tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gender {
    M,
    F,
}

impl Gender {
    pub fn as_str(self) -> &'static str {
        match self {
            Gender::M => "m",
            Gender::F => "f",
        }
    }
}

/// Voices handed to the 2nd, 3rd... speaker, women and men in turn so neighbours sound apart.
pub const SPEAKER_VOICES: [&str; 8] = [
    "Maya", "Daniel", "Nina", "Owen", "Grace", "Noah", "Claire", "Jack",
];

/// Soniox's built-in voices; anything else must be a cloned voice's ID (a UUID).
pub const BUILTIN_VOICES: [&str; 28] = [
    "Maya", "Daniel", "Noah", "Nina", "Emma", "Jack", "Adrian", "Claire", "Grace", "Owen", "Mina",
    "Kenji", "Rafael", "Mateo", "Lucia", "Sofia", "Oliver", "Arthur", "Isla", "Victoria", "Cooper",
    "Mason", "Ruby", "Elise", "Arjun", "Rohan", "Priya", "Meera",
];

use Gender::{F, M};

/// Each built-in voice's gender, in the order of Python's dict.
pub const VOICE_GENDER: [(&str, Gender); 28] = [
    ("Daniel", M),
    ("Noah", M),
    ("Jack", M),
    ("Adrian", M),
    ("Owen", M),
    ("Kenji", M),
    ("Rafael", M),
    ("Mateo", M),
    ("Oliver", M),
    ("Arthur", M),
    ("Cooper", M),
    ("Mason", M),
    ("Arjun", M),
    ("Rohan", M),
    ("Maya", F),
    ("Nina", F),
    ("Emma", F),
    ("Claire", F),
    ("Grace", F),
    ("Mina", F),
    ("Lucia", F),
    ("Sofia", F),
    ("Isla", F),
    ("Victoria", F),
    ("Ruby", F),
    ("Elise", F),
    ("Priya", F),
    ("Meera", F),
];

/// Voices by gender, for when the chosen list runs out of that kind.
pub const GENDER_VOICES: [(Gender, [&str; 8]); 2] = [
    (
        M,
        [
            "Daniel", "Owen", "Noah", "Jack", "Adrian", "Oliver", "Arthur", "Mason",
        ],
    ),
    (
        F,
        [
            "Maya", "Nina", "Grace", "Claire", "Emma", "Isla", "Ruby", "Victoria",
        ],
    ),
];

/// A built-in voice's gender; `None` for any other name, matched with its exact case.
pub fn voice_gender(voice: &str) -> Option<Gender> {
    VOICE_GENDER
        .iter()
        .find(|(v, _)| *v == voice)
        .map(|&(_, g)| g)
}

fn gender_voices(gender: Gender) -> &'static [&'static str; 8] {
    &GENDER_VOICES
        .iter()
        .find(|(g, _)| *g == gender)
        .expect("both genders are listed")
        .1
}

/// `"Daniel, Maya"` → `["Daniel", "Maya"]`: the voices for speaker 1, 2... in that order.
pub fn voice_list(text: &str) -> Vec<&str> {
    text.split([',', ';'])
        .map(strip)
        .filter(|v| !v.is_empty())
        .collect()
}

fn is_uuid(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// The voice as Soniox knows it (`maya` → `Maya`, a cloned voice's ID as is), `None` if there is no such voice.
pub fn check_voice(name: &str) -> Option<String> {
    let wanted = lower(name);
    BUILTIN_VOICES
        .iter()
        .find(|v| v.to_ascii_lowercase() == wanted)
        .map(|v| (*v).to_owned())
        .or_else(|| is_uuid(name).then(|| name.to_owned()))
}

/// Which voice reads which speaker over one Soniox connection (speaker numbers are only stable within one).
///
/// The first speaker heard gets the first chosen voice, the next ones the rest of the list, then the pool, a voice
/// nobody has first. With a gender the voice is one of that kind, and a speaker given a voice before their gender
/// was known moves to one of the right kind once it is.
#[derive(Clone, Debug)]
pub struct Voices {
    order: Vec<String>,
    of: Vec<(String, String)>,
    alt: Vec<(String, String)>,
}

impl Voices {
    /// `voices` is one voice or a list (`"Daniel, Maya"`), with `SPEAKER_VOICES` as the pool.
    pub fn new(voices: &str) -> Self {
        Self::with_pool(voices, &SPEAKER_VOICES)
    }

    pub fn with_pool(voices: &str, pool: &[&str]) -> Self {
        let mut chosen = voice_list(voices);
        if chosen.is_empty() {
            chosen.push("Adrian");
        }
        let mut order: Vec<String> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for v in chosen.into_iter().chain(pool.iter().copied()) {
            let key = lower(v);
            if !seen.contains(&key) {
                seen.push(key);
                order.push(v.to_owned());
            }
        }
        Self {
            order,
            of: Vec::new(),
            alt: Vec::new(),
        }
    }

    /// The voices in the order speakers get them.
    pub fn order(&self) -> &[String] {
        &self.order
    }

    /// The voice when no speaker is known: the first chosen.
    pub fn main(&self) -> &str {
        &self.order[0]
    }

    /// Each speaker's voice, in the order they were first given one.
    pub fn of(&self) -> &[(String, String)] {
        &self.of
    }

    /// The one-sentence voices `other_kind` handed out, keyed `"<speaker>:<gender>"`.
    pub fn alt(&self) -> &[(String, String)] {
        &self.alt
    }

    pub fn voice_of(&self, speaker: &str) -> Option<&str> {
        lookup(&self.of, speaker)
    }

    fn pick(&self, speaker: &str, candidates: &[String]) -> String {
        let taken = |v: &String| {
            self.of.iter().any(|(s, x)| s != speaker && x == v)
                || self.alt.iter().any(|(_, x)| x == v)
        };
        match candidates.iter().find(|v| !taken(v)) {
            Some(v) => v.clone(),
            None => candidates[self.of.len() % candidates.len()].clone(),
        }
    }

    fn of_kind(&self, gender: Gender) -> Vec<String> {
        let mut kind: Vec<String> = self
            .order
            .iter()
            .filter(|v| voice_gender(v) == Some(gender))
            .cloned()
            .collect();
        for v in gender_voices(gender) {
            if !kind.iter().any(|k| k == v) {
                kind.push((*v).to_owned());
            }
        }
        kind
    }

    /// The speaker's voice (`None`: the main one); with their gender, one of that kind.
    pub fn get(&mut self, speaker: Option<&str>, gender: Option<Gender>) -> String {
        let Some(speaker) = speaker else {
            return self.main().to_owned();
        };
        let cur = lookup(&self.of, speaker).map(str::to_owned);
        let Some(gender) = gender else {
            if let Some(cur) = cur {
                return cur;
            }
            let v = self.pick(speaker, &self.order);
            set(&mut self.of, speaker, &v);
            return v;
        };
        // a voice of unknown gender (a cloned voice's ID) fits either: kept
        if let Some(cur) = cur
            && voice_gender(&cur).is_none_or(|g| g == gender)
        {
            return cur;
        }
        let v = self.pick(speaker, &self.of_kind(gender));
        set(&mut self.of, speaker, &v);
        v
    }

    /// A voice of `gender` for one sentence of a speaker whose own voice is of the other kind (two people filed
    /// under one speaker): always the same one for that speaker, one nobody else uses if any is free.
    pub fn other_kind(&mut self, speaker: Option<&str>, gender: Gender) -> String {
        let key = format!("{}:{}", speaker.unwrap_or("None"), gender.as_str());
        if let Some(v) = lookup(&self.alt, &key) {
            return v.to_owned();
        }
        let kind = self.of_kind(gender);
        let taken = |v: &String| self.of.iter().chain(&self.alt).any(|(_, x)| x == v);
        let v = match kind.iter().find(|v| !taken(v)) {
            Some(v) => v.clone(),
            None => kind[self.alt.len() % kind.len()].clone(),
        };
        self.alt.push((key, v.clone()));
        v
    }
}

fn lookup<'a>(map: &'a [(String, String)], key: &str) -> Option<&'a str> {
    map.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn set(map: &mut Vec<(String, String)>, key: &str, value: &str) {
    match map.iter_mut().find(|(k, _)| k == key) {
        Some(entry) => entry.1 = value.to_owned(),
        None => map.push((key.to_owned(), value.to_owned())),
    }
}
