//! The meeting apps' mic while the Speak direction plays into a cable: moved to the cable's recording end while
//! translating (paused too) and put back on a full stop (`app.py` `_mic_routing_wanted`, `_update_routing`'s Speak
//! job, `_route_done`); and your own voice passed straight into the cable while the Speak direction is not running
//! (`_idle_voice_target`, `_update_idle_voice`). The platform's `AppRouter` backs each change up before it makes it;
//! this side only says when.

use std::sync::{Arc, Mutex};

use mt_dsp::OwnVoice;
use mt_platform::device::is_virtual_mic;
use mt_platform::process::MEETING_APPS;
use mt_platform::{AppRouter, Passthrough, VirtualMic};

use super::routing::ROUTE_EVERY_S;
use super::{Clock, Platform};

/// The app's side of the Speak direction now, as `app.py` reads it at every poll.
#[derive(Clone, Copy, Debug)]
pub struct Speaking<'a> {
    /// Translating (not stopped, not paused).
    pub active: bool,
    pub paused: bool,
    /// The Speak direction is switched on.
    pub enabled: bool,
    /// `speak.voice_out`: where the translated voice plays (a cable's playback end, speakers or `"none"`).
    pub voice_out: &'a str,
    /// `speak.device`: your mic (`""`: the default).
    pub device: &'a str,
    /// The direction's state: `"starting"`, `"on"`, `"off"` or `"error"`.
    pub state: &'a str,
    /// `speak.mode`: `"always"`, `"key"` or `"real"`.
    pub mode: &'a str,
    /// `speak.dst`: the language your words are translated into.
    pub dst: &'a str,
    /// Move the meeting apps' mic to the cable by themselves (`mic_auto`).
    pub mic_auto: bool,
}

/// Moves the meeting apps' mic to the cable and back (`App.mic_router`).
pub struct MicRouting {
    router: Box<dyn AppRouter>,
    cables: Arc<dyn VirtualMic>,
    at: Option<f64>,
    failed: String,
}

impl MicRouting {
    /// `router` moves only the meeting apps' recording side; `cables` finds a cable's recording end. Puts back what a
    /// run that crashed left on the cable (its restore file); a failure is ignored as at Python's launch.
    pub fn new(mut router: Box<dyn AppRouter>, cables: Arc<dyn VirtualMic>) -> MicRouting {
        let _ = router.recover();
        MicRouting {
            router,
            cables,
            at: None,
            failed: String::new(),
        }
    }

    /// Called at every poll and, `force`d, when the voice's device or the automatic choice changes. Returns the note
    /// to show: `Ok` the apps moved, `Err` a move that failed (not tried again for that cable until
    /// [`MicRouting::retry`]).
    pub fn update(
        &mut self,
        s: &Speaking,
        now: f64,
        force: bool,
    ) -> Option<Result<String, String>> {
        if !force && self.at.is_some_and(|t| now - t < ROUTE_EVERY_S) {
            return None;
        }
        self.at = Some(now);
        let cable = self.wanted(s);
        if !cable.is_empty() && self.failed != cable {
            let also: Vec<&str> = MEETING_APPS.iter().map(|(exe, _)| *exe).collect();
            let moved = self
                .cables
                .cable_mic(&cable)
                .and_then(|mic| self.router.route(&mic, &also));
            return match moved {
                Err(e) => {
                    let mic = cable.replacen("Input", "Output", 1);
                    let note = format!(
                        "Không tự chuyển được micro của ứng dụng họp sang cáp ảo ({e}). Hãy tự chọn micro “{mic}” \
                         trong ứng dụng họp (Teams: Cài đặt → Thiết bị → Micro; trình duyệt: biểu tượng micro trên \
                         thanh địa chỉ)."
                    );
                    self.failed = cable;
                    Some(Err(note))
                }
                Ok(sent) if !sent.is_empty() => {
                    let names: Vec<&str> = sent
                        .iter()
                        .map(|e| {
                            MEETING_APPS
                                .iter()
                                .find(|(exe, _)| exe == e)
                                .map_or(e.as_str(), |(_, name)| name)
                        })
                        .collect();
                    Some(Ok(format!(
                        "Đã chuyển micro của {} sang cáp ảo để người khác nghe giọng dịch. Cuộc gọi đang diễn ra có \
                         thể cần tắt rồi bật lại micro (hoặc vào lại cuộc họp / tải lại trang) mới nhận.",
                        names.join(", ")
                    )))
                }
                Ok(_) => None,
            };
        }
        if cable.is_empty() && self.router.pending() {
            // a failed restore stays pending and is tried again at the next update
            let _ = self.router.restore();
        }
        None
    }

    /// The cable's playback end whose recording end the meeting apps should use as their mic now ("": none). While
    /// translating with Speak on, paused too: your own voice goes into the same cable then, and a call's mic moved
    /// back and forth would only reach the streams opened after it.
    fn wanted(&self, s: &Speaking) -> String {
        if (s.active || s.paused)
            && s.enabled
            && s.mic_auto
            && is_virtual_mic(s.voice_out)
            && self.router.supported()
        {
            s.voice_out.to_string()
        } else {
            String::new()
        }
    }

    /// The voice's device or the automatic choice was chosen again: a cable that failed is tried again.
    pub fn retry(&mut self) {
        self.failed.clear();
    }

    /// Every meeting app put back on its own mic (quit); one not running is put back when it runs again.
    pub fn restore(&mut self) -> mt_platform::Result<Vec<String>> {
        self.router.restore()
    }
}

/// Your own voice into the cable while the Speak direction is not running (not started, switched off or failed): the
/// meeting app listens to the cable and would otherwise hear silence (`App._update_idle_voice`).
pub struct IdleVoice {
    platform: Platform,
    own: Arc<Mutex<OwnVoice>>,
    clock: Clock,
    target: Option<(Option<String>, String)>,
    open: Option<Passthrough>,
}

impl IdleVoice {
    /// `own` is the app's own-voice settings, read live by every passthrough.
    pub fn new(platform: Platform, own: Arc<Mutex<OwnVoice>>, clock: Clock) -> IdleVoice {
        IdleVoice {
            platform,
            own,
            clock,
            target: None,
            open: None,
        }
    }

    /// Called at every poll; `running` is `Session::running(Speak)`. Opens or closes the passthrough when the
    /// (mic, cable) it should use changed; returns the error note when it cannot open.
    pub fn update(&mut self, s: &Speaking, running: bool) -> Option<String> {
        let target = Self::target(s, running);
        if target == self.target {
            return None;
        }
        self.close();
        self.target = target;
        let (mic, out) = self.target.as_ref()?;
        match self
            .platform
            .passthrough(mic.as_deref(), out, self.own.clone(), self.clock.clone())
        {
            Ok(p) => {
                self.open = Some(p);
                None
            }
            Err(e) => Some(format!("Không chuyển được giọng thật vào {out}: {e}")),
        }
    }

    /// (mic, cable) to pass your own voice through, or `None` while the Speak direction runs (or starts) and when its
    /// voice goes to real speakers, where your own voice would only echo in the room.
    fn target(s: &Speaking, running: bool) -> Option<(Option<String>, String)> {
        let speak_running = s.active && s.enabled && (s.state == "starting" || running);
        if speak_running || !is_virtual_mic(s.voice_out) {
            return None;
        }
        let mic = (!s.device.is_empty()).then(|| s.device.to_string());
        Some((mic, s.voice_out.to_string()))
    }

    /// The Speak direction takes the cable over (it starts): closed now, opened again at the next update that wants
    /// it.
    pub fn close(&mut self) {
        self.target = None;
        if let Some(p) = self.open.take() {
            p.close();
        }
    }

    /// The (mic, output) device names of the passthrough open now.
    pub fn names(&self) -> Option<(&str, &str)> {
        self.open.as_ref().map(Passthrough::names)
    }
}
