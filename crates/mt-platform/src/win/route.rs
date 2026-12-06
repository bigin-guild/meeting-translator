use std::ffi::c_void;
use std::path::PathBuf;

use wasapi::{DeviceEnumerator, Direction};
use windows::Win32::Media::Audio::{EDataFlow, ISimpleAudioVolume, eCapture, eRender};
use windows::core::{GUID, HRESULT, HSTRING, IUnknown, Interface};

use super::mixer::each_session;
use super::{failed, on_com_thread, processes, windows_build};
use crate::process::Process;
use crate::router::{
    self, AUDIO_POLICY_CONFIG, E_MULTIMEDIA, Flow, GET_PERSISTED, RouteOs, Router, SET_PERSISTED,
    SET_ROLES,
};
use crate::{AppRouter, PlatformError, Result};

/// Windows' per-app device setting through the undocumented `Windows.Media.Internal.AudioPolicyConfig`, called by
/// vtable slot as `mt/approute.py` does. Every call runs on a COM thread of its own.
#[derive(Clone, Copy, Debug, Default)]
pub struct WinRouteOs;

/// Other apps' speaker (or mic) sent to one device and put back, with its restore file (`approute.AppRouter`).
pub struct WinRouter(Router<WinRouteOs>);

impl WinRouter {
    /// `backup`: the restore file, [`router::ROUTE_BACKUP`] or [`router::MIC_ROUTE_BACKUP`] in the settings folder
    /// (`None` keeps none); `only`: the exes it may move (`None`: any). Our own exe is never moved.
    pub fn new(backup: Option<PathBuf>, flow: Flow, only: Option<&[&str]>) -> Self {
        let own_exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        WinRouter(Router::new(WinRouteOs, backup, &own_exe, flow, only))
    }
}

impl AppRouter for WinRouter {
    fn supported(&self) -> bool {
        self.0.supported()
    }
    fn route(&mut self, device: &str, also: &[&str]) -> Result<Vec<String>> {
        self.0.route(device, also)
    }
    fn restore(&mut self) -> Result<Vec<String>> {
        self.0.restore()
    }
    fn pending(&self) -> bool {
        self.0.pending()
    }
    fn recover(&mut self) -> Result<()> {
        self.0.recover()
    }
}

type GetPersisted =
    unsafe extern "system" fn(*mut c_void, u32, i32, i32, *mut *mut c_void) -> HRESULT;
type SetPersisted = unsafe extern "system" fn(*mut c_void, u32, i32, i32, *mut c_void) -> HRESULT;

// `proc_capture._check`: a failure as Python words it.
fn check(hr: HRESULT, what: &str) -> Result<()> {
    if hr.is_err() {
        Err(PlatformError::Failed(format!(
            "{what} failed: HRESULT 0x{:08X}",
            hr.0 as u32
        )))
    } else {
        Ok(())
    }
}

fn data_flow(flow: Flow) -> EDataFlow {
    match flow {
        Flow::Render => eRender,
        Flow::Capture => eCapture,
    }
}

// The activation factory as a bare IUnknown: its IID depends on the build, and its methods are called by slot.
fn factory() -> Result<IUnknown> {
    windows::core::link!("api-ms-win-core-winrt-l1-1-0.dll" "system" fn RoGetActivationFactory(activatableclassid: *mut c_void, iid: *const GUID, factory: *mut *mut c_void) -> HRESULT);
    let class = HSTRING::from(AUDIO_POLICY_CONFIG);
    let iid = GUID::from_u128(router::factory_iid(windows_build()));
    let mut f = std::ptr::null_mut();
    // SAFETY: an HSTRING is one handle wide; the class name lives through the call, and a factory it returns is
    // ours to release (IUnknown's drop).
    unsafe {
        check(
            RoGetActivationFactory(std::mem::transmute_copy(&class), &iid, &mut f),
            "RoGetActivationFactory",
        )?;
        if f.is_null() {
            return Err(PlatformError::Failed(
                "RoGetActivationFactory failed: no factory".into(),
            ));
        }
        Ok(IUnknown::from_raw(f))
    }
}

// The function at vtable slot `n` of a COM object.
//
// SAFETY: `obj` is a live COM object whose vtable has more than `n` entries.
unsafe fn slot(obj: &IUnknown, n: usize) -> *const c_void {
    unsafe {
        let vtable = *(obj.as_raw() as *const *const *const c_void);
        *vtable.add(n)
    }
}

impl RouteOs for WinRouteOs {
    fn supported(&self) -> bool {
        router::supported_build(windows_build())
    }

    fn own_pid(&self) -> u32 {
        std::process::id()
    }

    fn processes(&self) -> Vec<Process> {
        processes()
    }

    fn session_pids(&self, flow: Flow) -> Result<Vec<u32>> {
        on_com_thread(|| {
            let mut pids = Vec::new();
            each_session(data_flow(flow), None, |pid, _: ISimpleAudioVolume| {
                pids.push(pid)
            })?;
            Ok(pids)
        })
    }

    fn endpoints(&self, flow: Flow) -> Result<Vec<(String, String)>> {
        let dir = match flow {
            Flow::Render => Direction::Render,
            Flow::Capture => Direction::Capture,
        };
        on_com_thread(|| {
            let en = DeviceEnumerator::new().map_err(failed)?;
            Ok((&en.get_device_collection(dir).map_err(failed)?)
                .into_iter()
                .filter_map(|d| {
                    // a device can vanish while we look at it
                    let d = d.ok()?;
                    let name = d.get_friendlyname().ok().filter(|n| !n.is_empty())?;
                    Some((name, d.get_id().ok()?))
                })
                .collect())
        })
    }

    fn get_output(&self, pid: u32, flow: Flow) -> Result<String> {
        on_com_thread(|| {
            let f = factory()?;
            let mut h: *mut c_void = std::ptr::null_mut();
            // SAFETY: slot 26 of this factory is GetPersistedDefaultAudioEndpoint, as in Python; the HSTRING it returns is
            // ours, freed once by HSTRING's drop.
            unsafe {
                let get: GetPersisted = std::mem::transmute(slot(&f, GET_PERSISTED));
                check(
                    get(f.as_raw(), pid, flow.value(), E_MULTIMEDIA, &mut h),
                    "GetPersistedDefaultAudioEndpoint",
                )?;
                let id: HSTRING = std::mem::transmute(h);
                Ok(router::short_id(&id.to_string_lossy()))
            }
        })
    }

    fn set_output(&mut self, pid: u32, device: &str, flow: Flow) -> Result<()> {
        on_com_thread(|| {
            let f = factory()?;
            // the null HSTRING means "the default device"
            let id = if device.is_empty() {
                HSTRING::new()
            } else {
                HSTRING::from(router::full_id(device, flow))
            };
            // SAFETY: slot 25 of this factory is SetPersistedDefaultAudioEndpoint, as in Python; the id lives through
            // every call and stays ours.
            unsafe {
                let set: SetPersisted = std::mem::transmute(slot(&f, SET_PERSISTED));
                for role in SET_ROLES {
                    check(
                        set(
                            f.as_raw(),
                            pid,
                            flow.value(),
                            role,
                            std::mem::transmute_copy(&id),
                        ),
                        "SetPersistedDefaultAudioEndpoint",
                    )?;
                }
            }
            Ok(())
        })
    }
}
