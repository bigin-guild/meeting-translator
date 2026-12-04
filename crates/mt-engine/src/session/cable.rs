use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use mt_platform::device::cable_input;
use mt_platform::process::MEETING_APPS;
use mt_platform::{AppVolume, Followed, PlatformError, Relay};

use super::Check;

/// About −30 dB mixer peak: the app is clearly playing sound.
pub const APP_AUDIBLE: f64 = 0.03;
/// A meeting app's mixer level on the cable below this is said (not changed: it may be the user's own).
pub const QUIET_APP: f64 = 0.5;
pub const FOLLOW_EVERY_S: f64 = 2.0;

// Python's round(v * 100): halves to even
fn percent(v: f64) -> i64 {
    (v * 100.0).round_ties_even() as i64
}

/// The mixer check: is `exe` (`None`: any app but us) audibly playing right now?
pub fn app_playing(volume: Arc<Mutex<dyn AppVolume>>, exe: Option<&str>) -> Check {
    // Python's `if exe`: an empty name is any app but us
    let exe = exe.filter(|e| !e.is_empty()).map(str::to_string);
    let me = std::process::id();
    Arc::new(move || {
        let volume = volume.lock().unwrap_or_else(PoisonError::into_inner);
        let peaks = volume.peaks()?;
        let pids: BTreeSet<u32> = match &exe {
            Some(exe) => volume.app_pids(exe)?,
            None => peaks.keys().copied().filter(|&pid| pid != me).collect(),
        };
        Ok(pids
            .iter()
            .any(|pid| peaks.get(pid).copied().unwrap_or(0.0) > APP_AUDIBLE))
    })
}

/// `cable`: what to tell about the mixer levels on the way from the meeting app to your ears: our own level `raised`
/// back to 100 %, and each meeting app playing into the cable turned down.
pub fn cable_level_notes(cable: &str, raised: Option<f64>, volume: &dyn AppVolume) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(r) = raised {
        out.push(format!(
            "Âm lượng của app trong Volume Mixer của Windows đang ở {}%, làm tiếng cuộc họp nhỏ đi: đã đưa về 100%.",
            percent(r)
        ));
    }
    let exes: Vec<&str> = MEETING_APPS.iter().map(|(exe, _)| *exe).collect();
    let Ok(levels) = volume.app_levels(&cable_input(cable), &exes) else {
        return out;
    };
    for (exe, v) in levels.into_iter().filter(|(_, v)| *v < QUIET_APP) {
        let who = MEETING_APPS
            .iter()
            .find(|(e, _)| *e == exe)
            .map_or(exe.as_str(), |(_, name)| name);
        let teams = if exe.contains("teams") {
            " và thanh âm lượng loa trong Teams (mũi tên cạnh nút Mic)"
        } else {
            ""
        };
        out.push(format!(
            "{who} đang phát vào cáp ở {}% nên tiếng cuộc họp nhỏ: kéo {who} lên 100% trong Volume Mixer của \
             Windows{teams}.",
            percent(v)
        ));
    }
    out
}

/// `cable` on the default device: every `every_s` the original moves to a new default output, and says so.
pub async fn follow_default(relay: Arc<Relay>, mut warn: impl FnMut(String), every_s: f64) {
    loop {
        tokio::time::sleep(Duration::from_secs_f64(every_s)).await;
        let r = relay.clone();
        let res = match tokio::task::spawn_blocking(move || r.follow_default()).await {
            Ok(res) => res,
            Err(e) => Err(PlatformError::Failed(e.to_string())),
        };
        match res {
            Err(e) => warn(format!(
                "Không phát được tiếng gốc ra thiết bị mặc định mới ({e}), vẫn phát ra “{}”. Chọn hẳn loa / tai \
                 nghe ở mục “Phát giọng dịch vào” (tab Thiết bị).",
                relay.names().1
            )),
            Ok(None) => {}
            Ok(Some(Followed::Moved(name))) => {
                warn(format!(
                    "Tiếng gốc chuyển sang phát ra “{name}” (thiết bị mặc định mới của Windows)."
                ));
                if let Some(r) = relay.raised() {
                    warn(format!(
                        "Âm lượng của app trên “{name}” trong Volume Mixer đang ở {}%: đã đưa về 100%.",
                        percent(r)
                    ));
                }
            }
            Ok(Some(Followed::Unknown(name))) => warn(format!(
                "Windows vừa chọn “{name}” làm thiết bị phát mặc định nhưng app chưa thấy thiết bị này (kết nối sau \
                 khi app mở): tiếng gốc vẫn phát ra “{}”. Thoát hẳn app rồi mở lại để dùng “{name}”.",
                relay.names().1
            )),
        }
    }
}
