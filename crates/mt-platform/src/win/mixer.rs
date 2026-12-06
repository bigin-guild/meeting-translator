use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use wasapi::{DeviceEnumerator, Direction};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, EDataFlow, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::core::Interface;

use super::{failed, on_com_thread, processes};
use crate::process::Process;
use crate::{AppVolume, Mixer, OriginalVolume, Result, Session, Visit, raise_own};

/// The Windows Volume Mixer: other programs' volume turned down and put back (`volume.OriginalVolume`), with its
/// restore file, and what the mixer meters.
pub struct WinVolume(OriginalVolume<WinMixer>);

impl WinVolume {
    /// `backup`: the restore file (`volume_backup_path`); `None` keeps no file.
    pub fn new(backup: Option<PathBuf>) -> Self {
        WinVolume(OriginalVolume::new(WinMixer, backup))
    }

    /// Our own sessions back to 100 % (`volume.raise_own`): the lowest level one had, or `None`.
    pub fn raise_own() -> Option<f64> {
        raise_own(&WinMixer).ok().flatten()
    }
}

impl AppVolume for WinVolume {
    fn apply(&mut self, level: f64, matches: &dyn Fn(u32) -> bool) -> Result<()> {
        self.0.apply(level, matches)
    }
    fn restore(&mut self) -> Result<()> {
        self.0.restore()
    }
    fn pending(&self) -> bool {
        self.0.pending()
    }
    fn level(&self) -> f64 {
        self.0.level()
    }
    fn recover(&mut self) -> Result<()> {
        self.0.recover()
    }
    fn peaks(&self) -> Result<BTreeMap<u32, f64>> {
        self.0.peaks()
    }
    fn app_pids(&self, exe: &str) -> Result<BTreeSet<u32>> {
        self.0.app_pids(exe)
    }
    fn app_levels(&self, device: &str, exes: &[&str]) -> Result<BTreeMap<String, f64>> {
        self.0.app_levels(device, exes)
    }
}

/// Every call runs on a COM thread of its own (`on_com_thread`), so the caller's thread is never initialized.
pub(crate) struct WinMixer;

struct WinSession(ISimpleAudioVolume);

impl Session for WinSession {
    fn volume(&mut self) -> Result<f64> {
        // SAFETY: a live ISimpleAudioVolume, used on the COM thread that made it.
        unsafe { self.0.GetMasterVolume() }
            .map(f64::from)
            .map_err(failed)
    }

    fn set_volume(&mut self, level: f64) -> Result<()> {
        // SAFETY: as above; no event context.
        unsafe { self.0.SetMasterVolume(level as f32, std::ptr::null()) }.map_err(failed)
    }
}

fn device_id(dev: &IMMDevice) -> windows::core::Result<String> {
    // SAFETY: GetId's string is ours to free, once, after it was copied.
    unsafe {
        let id = dev.GetId()?;
        let out = id.to_string();
        CoTaskMemFree(Some(id.0 as *const _));
        out.map_err(|_| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))
    }
}

/// Each session's pid (0, the system sounds, left out) and its `T` interface, on every active endpoint of `flow` or
/// the one whose id is `device`; a device or session that fails is skipped (Python's `except OSError`). Runs on a
/// COM thread.
pub(super) fn each_session<T: Interface>(
    flow: EDataFlow,
    device: Option<&str>,
    mut f: impl FnMut(u32, T),
) -> Result<()> {
    // SAFETY: every interface below is made and dropped on this thread, inside COM's lifetime.
    unsafe {
        let en: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(failed)?;
        let coll = en
            .EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)
            .map_err(failed)?;
        for i in 0..coll.GetCount().map_err(failed)? {
            let Ok(dev) = coll.Item(i) else { continue };
            if let Some(wanted) = device
                && device_id(&dev).ok().as_deref() != Some(wanted)
            {
                continue;
            }
            let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(sessions) = mgr.GetSessionEnumerator() else {
                continue;
            };
            for j in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(ctl) = sessions.GetSession(j) else {
                    continue;
                };
                let Ok(pid) = ctl
                    .cast::<IAudioSessionControl2>()
                    .and_then(|c| c.GetProcessId())
                else {
                    continue;
                };
                if pid == 0 {
                    continue;
                }
                if let Ok(t) = ctl.cast::<T>() {
                    f(pid, t);
                }
            }
        }
    }
    Ok(())
}

impl Mixer for WinMixer {
    fn own_pid(&self) -> u32 {
        std::process::id()
    }

    fn processes(&self) -> Vec<Process> {
        processes()
    }

    fn outputs(&self) -> Result<Vec<(String, String)>> {
        on_com_thread(|| {
            let en = DeviceEnumerator::new().map_err(failed)?;
            Ok((&en
                .get_device_collection(Direction::Render)
                .map_err(failed)?)
                .into_iter()
                .filter_map(|d| {
                    let d = d.ok()?;
                    Some((d.get_id().ok()?, d.get_friendlyname().ok()?))
                })
                .collect())
        })
    }

    fn sessions(&self, device: Option<&str>, visit: Visit) -> Result<()> {
        on_com_thread(|| {
            each_session(eRender, device, |pid, v: ISimpleAudioVolume| {
                visit(pid, &mut WinSession(v));
            })
        })
    }

    fn peaks(&self) -> Result<BTreeMap<u32, f64>> {
        on_com_thread(|| {
            let mut out = BTreeMap::new();
            each_session(eRender, None, |pid, meter: IAudioMeterInformation| {
                // SAFETY: a live meter, used on the COM thread that made it.
                if let Ok(v) = unsafe { meter.GetPeakValue() } {
                    let p = out.entry(pid).or_insert(0.0);
                    *p = f64::max(*p, f64::from(v));
                }
            })?;
            Ok(out)
        })
    }
}
