//! "Qua cáp ảo": the playing apps and the running meeting apps sent into the cable while the Listen direction runs,
//! and put back otherwise (`app.py` `_routing_wanted`, `_update_routing`'s Listen job, `_route_done`). The platform's
//! `AppRouter` backs each change up before it makes it; this side only says when.

use mt_platform::AppRouter;
use mt_platform::device::cable_input;
use mt_platform::process::MEETING_APPS;

use super::Listening;

/// At most one route or restore this often, unless forced.
pub const ROUTE_EVERY_S: f64 = 2.0;

/// Moves the apps into the cable and back (`App.router`).
pub struct Routing {
    router: Box<dyn AppRouter>,
    at: Option<f64>,
    failed: String,
}

impl Routing {
    /// Puts back what a run that crashed left in the cable (its restore file); a failure is ignored as at Python's
    /// launch.
    pub fn new(mut router: Box<dyn AppRouter>) -> Routing {
        let _ = router.recover();
        Routing {
            router,
            at: None,
            failed: String::new(),
        }
    }

    /// The cable's playback end the apps should play into now ("": none): only while the direction really runs, or
    /// a run that failed (no relay plays the cable on) would leave the apps in a cable nobody hears.
    fn wanted(&self, l: &Listening) -> String {
        match l.source.strip_prefix("cable:") {
            Some(device)
                if l.active
                    && !l.paused
                    && l.enabled
                    && matches!(l.state, "starting" | "on")
                    && l.cable_auto
                    && self.router.supported() =>
            {
                cable_input(device)
            }
            _ => String::new(),
        }
    }

    /// Called at every poll and, `force`d, on source change. Returns the note to show: `Ok` what was sent, `Err` a
    /// route that failed (not tried again for that cable until [`Routing::retry`]).
    pub fn update(
        &mut self,
        l: &Listening,
        now: f64,
        force: bool,
    ) -> Option<Result<String, String>> {
        if !force && self.at.is_some_and(|t| now - t < ROUTE_EVERY_S) {
            return None;
        }
        self.at = Some(now);
        let cable = self.wanted(l);
        if !cable.is_empty() && self.failed != cable {
            let also: Vec<&str> = MEETING_APPS.iter().map(|(exe, _)| *exe).collect();
            return match self.router.route(&cable, &also) {
                Err(e) => {
                    let note = format!(
                        "Không tự chuyển được âm thanh vào cáp ({e}). Hãy tự chọn đầu ra “{cable}” cho ứng dụng họp \
                         / trình duyệt (Teams: Cài đặt → Thiết bị → Loa; trình duyệt: Bộ trộn âm lượng của Windows)."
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
                        "Đã chuyển âm thanh của {} vào cáp ảo. Ứng dụng đang phát dở có thể cần tạm dừng rồi phát lại \
                         (hoặc tải lại trang) mới vào cáp.",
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

    /// The source or the automatic routing was chosen again: a cable that failed is tried again.
    pub fn retry(&mut self) {
        self.failed.clear();
    }

    /// Every app sent put back (quit); one not running is put back when it runs again.
    pub fn restore(&mut self) -> mt_platform::Result<Vec<String>> {
        self.router.restore()
    }
}
