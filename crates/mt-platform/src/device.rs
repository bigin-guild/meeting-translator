//! How a device spec picks a device and how the ends of a virtual cable pair up (`mt/audio.py`).

use std::sync::LazyLock;

use mt_core::text::{is_space, strip};
use regex::Regex;

use crate::{DeviceKind, Devices, PlatformError, Result};

/// Words in a device name that make it a virtual cable a meeting app can use as its mic (`app.is_virtual_mic`).
pub const VIRTUAL_MIC_WORDS: [&str; 4] = ["cable", "virtual", "voicemeeter", "vb-audio"];

// Python's `\w` for `\b`: Rust's `\w` also takes combining marks (gotcha python-rust-text-parity).
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{L}\p{N}_]$").unwrap());

/// One endpoint as PortAudio's WASAPI host lists it; a loopback endpoint records what an output device plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub index: usize,
    pub name: String,
    pub inputs: u16,
    pub outputs: u16,
    pub loopback: bool,
    pub rate: u32,
}

/// The endpoints of a machine and the indexes of its default input and output devices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceTable {
    pub endpoints: Vec<Endpoint>,
    pub default_input: Option<usize>,
    pub default_output: Option<usize>,
}

fn failed(message: String) -> PlatformError {
    PlatformError::Failed(message)
}

impl DeviceTable {
    /// Names by kind, each default device first (`audio.devices`).
    pub fn devices(&self) -> Devices {
        let mut out = Devices::default();
        for d in &self.endpoints {
            let list = if d.loopback {
                &mut out.loopback
            } else if d.inputs > 0 {
                &mut out.mic
            } else {
                &mut out.out
            };
            if Some(d.index) == self.default_input || Some(d.index) == self.default_output {
                list.insert(0, d.name.clone());
            } else {
                list.push(d.name.clone());
            }
        }
        out
    }

    fn at(&self, index: Option<usize>) -> Option<&Endpoint> {
        index.and_then(|i| self.endpoints.iter().find(|d| d.index == i))
    }

    /// The device a spec means (`audio.find_device`): none for the default, an index, or part of a name.
    pub fn find(&self, kind: DeviceKind, spec: Option<&str>) -> Result<&Endpoint> {
        let k = kind.as_str();
        let cands: Vec<&Endpoint> = self
            .endpoints
            .iter()
            .filter(|d| match kind {
                DeviceKind::Loopback => d.loopback,
                DeviceKind::Mic => d.inputs > 0 && !d.loopback,
                DeviceKind::Out => d.outputs > 0,
            })
            .collect();
        if let Some(s) = spec.filter(|s| !s.is_empty()) {
            if s.bytes().all(|b| b.is_ascii_digit()) {
                let index = s.parse::<usize>().ok();
                return cands
                    .into_iter()
                    .find(|d| Some(d.index) == index)
                    .ok_or_else(|| {
                        failed(format!(
                            "Device #{s} is not a WASAPI '{k}' device. Run: python main.py devices"
                        ))
                    });
            }
            let names: Vec<&str> = cands.iter().map(|d| d.name.as_str()).collect();
            return best_match(&names, s).map(|i| cands[i]).ok_or_else(|| {
                failed(format!(
                    "No '{k}' device matching '{s}'. Run: python main.py devices"
                ))
            });
        }
        let none = || failed(format!("No '{k}' device."));
        match kind {
            DeviceKind::Mic => self.at(self.default_input).ok_or_else(none),
            DeviceKind::Out => self.at(self.default_output).ok_or_else(none),
            DeviceKind::Loopback => self
                .at(self.default_output)
                .and_then(|speakers| cands.into_iter().find(|d| d.name.contains(&speakers.name)))
                .ok_or_else(|| failed("No loopback device found for the default speakers.".into())),
        }
    }

    /// The name of the device a spec means, `"speakers"` being the default (`audio.device_name`).
    pub fn device_name(&self, kind: DeviceKind, spec: Option<&str>) -> Result<String> {
        let spec = spec.filter(|s| *s != "speakers");
        Ok(self.find(kind, spec)?.name.clone())
    }
}

/// Index of the name a saved spec means: the same name, else one starting with it, else one containing it,
/// ignoring case.
pub fn best_match<S: AsRef<str>>(names: &[S], spec: &str) -> Option<usize> {
    let s = spec.to_lowercase();
    let low: Vec<String> = names.iter().map(|n| n.as_ref().to_lowercase()).collect();
    let tests: [&dyn Fn(&str) -> bool; 3] =
        [&|n| n == s, &|n| n.starts_with(&s), &|n| n.contains(&s)];
    tests
        .iter()
        .find_map(|test| low.iter().position(|n| test(n)))
}

fn is_word(c: char) -> bool {
    WORD.is_match(c.encode_utf8(&mut [0; 4]))
}

// Python's `\b<word>\b` around text[start..end].
fn bounded(text: &str, start: usize, end: usize) -> bool {
    !text[..start].chars().next_back().is_some_and(is_word)
        && !text[end..].chars().next().is_some_and(is_word)
}

fn whole_words<'a>(text: &'a str, word: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
    text.match_indices(word)
        .map(|(i, m)| (i, i + m.len()))
        .filter(|&(a, b)| bounded(text, a, b))
}

/// One key for both ends of a cable: the lowercased name without the words "input" and "output".
pub fn cable_key(name: &str) -> String {
    let low = name.to_lowercase();
    let mut hits: Vec<(usize, usize)> = whole_words(&low, "input")
        .chain(whole_words(&low, "output"))
        .collect();
    hits.sort_unstable();
    let mut cut = String::with_capacity(low.len());
    let mut last = 0;
    for (a, b) in hits {
        cut.push_str(&low[last..a]);
        cut.push(' ');
        last = b;
    }
    cut.push_str(&low[last..]);
    cut.split(is_space)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The playback end of the cable whose recording end is `name`: its first whole word "Output" becomes "Input".
pub fn cable_input(name: &str) -> String {
    match whole_words(name, "Output").next() {
        Some((a, b)) => format!("{}Input{}", &name[..a], &name[b..]),
        None => name.to_string(),
    }
}

/// The recording end, among `mics`, of the cable whose playback end `play_end` (a saved spec) means among `outs`.
pub fn cable_mic<S: AsRef<str>>(outs: &[S], mics: &[S], play_end: &str) -> Result<String> {
    let end = best_match(outs, play_end).map_or(play_end, |i| outs[i].as_ref());
    let key = cable_key(end);
    mics.iter()
        .map(AsRef::as_ref)
        .find(|m| cable_key(m) == key)
        .map(str::to_string)
        .ok_or_else(|| failed(format!("không thấy đầu thu (micro) của cáp “{play_end}”")))
}

/// A loopback device records this output device (`session.same_device`).
pub fn same_device(loopback: &str, out: &str) -> bool {
    strip(&loopback.replace(" [Loopback]", "")) == strip(out)
}

/// The device is a virtual cable, not real speakers or a mic.
pub fn is_virtual_mic(name: &str) -> bool {
    let low = name.to_lowercase();
    VIRTUAL_MIC_WORDS.iter().any(|w| low.contains(w))
}
