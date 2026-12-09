use std::collections::{BTreeMap, BTreeSet};

use crate::{
    AppRouter, AppVolume, AudioCapture, AudioOutput, Callback, Capture, CaptureKind, CaptureSource,
    DeviceKind, Devices, HotkeyRegistration, Hotkeys, InputStream, KeyStore, OutputStream,
    PlatformError, Result, VirtualMic,
};

/// Every trait on a platform without the capability: each call is refused with [`PlatformError::Unsupported`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NotSupported;

fn no<T>(what: &'static str) -> Result<T> {
    Err(PlatformError::Unsupported(what))
}

impl AudioCapture for NotSupported {
    fn supports(&self, _: CaptureKind) -> bool {
        false
    }
    fn devices(&self) -> Result<Devices> {
        no("AudioCapture")
    }
    fn device_name(&self, _: DeviceKind, _: Option<&str>) -> Result<String> {
        no("AudioCapture")
    }
    fn running_apps(&self) -> Result<Vec<String>> {
        no("AudioCapture")
    }
    fn capture(&self, _: &CaptureSource, _: u32) -> Result<Box<dyn Capture>> {
        no("AudioCapture")
    }
    fn input(&self, _: Option<&str>) -> Result<Box<dyn InputStream>> {
        no("AudioCapture")
    }
}

impl AudioOutput for NotSupported {
    fn output(&self, _: Option<&str>) -> Result<Box<dyn OutputStream>> {
        no("AudioOutput")
    }
    fn default_output(&self) -> Result<String> {
        no("AudioOutput")
    }
}

impl AppRouter for NotSupported {
    fn supported(&self) -> bool {
        false
    }
    fn route(&mut self, _: &str, _: &[&str]) -> Result<Vec<String>> {
        no("AppRouter")
    }
    fn restore(&mut self) -> Result<Vec<String>> {
        no("AppRouter")
    }
    fn pending(&self) -> bool {
        false
    }
    fn recover(&mut self) -> Result<()> {
        no("AppRouter")
    }
}

impl AppVolume for NotSupported {
    fn apply(&mut self, _: f64, _: &dyn Fn(u32) -> bool) -> Result<()> {
        no("AppVolume")
    }
    fn restore(&mut self) -> Result<()> {
        no("AppVolume")
    }
    fn pending(&self) -> bool {
        false
    }
    fn level(&self) -> f64 {
        1.0
    }
    fn recover(&mut self) -> Result<()> {
        no("AppVolume")
    }
    fn peaks(&self) -> Result<BTreeMap<u32, f64>> {
        no("AppVolume")
    }
    fn app_pids(&self, _: &str) -> Result<BTreeSet<u32>> {
        no("AppVolume")
    }
    fn app_levels(&self, _: &str, _: &[&str]) -> Result<BTreeMap<String, f64>> {
        no("AppVolume")
    }
}

impl KeyStore for NotSupported {
    fn get(&self, _: &str) -> Result<Option<String>> {
        no("KeyStore")
    }
    fn put(&self, _: &str, _: &str) -> Result<()> {
        no("KeyStore")
    }
}

impl Hotkeys for NotSupported {
    fn register(&self, _: Vec<(String, Callback)>) -> Result<Box<dyn HotkeyRegistration>> {
        no("Hotkeys")
    }
    fn key_down(&self, _: &str) -> Result<bool> {
        no("Hotkeys")
    }
}

impl VirtualMic for NotSupported {
    fn is_virtual(&self, _: &str) -> bool {
        false
    }
    fn cable_key(&self, _: &str) -> Result<String> {
        no("VirtualMic")
    }
    fn cable_input(&self, _: &str) -> Result<String> {
        no("VirtualMic")
    }
    fn cable_mic(&self, _: &str) -> Result<String> {
        no("VirtualMic")
    }
}

impl crate::ProxySettings for NotSupported {
    fn internet_settings(&self) -> Option<mt_core::proxy::InternetSettings> {
        None
    }
}
