use std::error::Error;

use mt_platform::{
    AppRouter, AppVolume, AudioCapture, AudioOutput, Capture, CaptureKind, CaptureSource,
    DeviceKind, HotkeyRegistration, Hotkeys, KeyStore, NotSupported, OutputStream, PlatformError,
    Result, VirtualMic,
};

fn send_sync<T: ?Sized + Send + Sync>() {}
fn send<T: ?Sized + Send>() {}

fn refused<T>(r: Result<T>, what: &str) {
    match r {
        Err(PlatformError::Unsupported(w)) => assert_eq!(w, what),
        Err(e) => panic!("{what}: expected Unsupported, got {e:?}"),
        Ok(_) => panic!("{what}: expected Unsupported, got Ok"),
    }
}

#[test]
fn every_trait_reports_unsupported() {
    send_sync::<dyn AudioCapture>();
    send_sync::<dyn AudioOutput>();
    send_sync::<dyn KeyStore>();
    send_sync::<dyn Hotkeys>();
    send_sync::<dyn VirtualMic>();
    send::<dyn AppRouter>();
    send::<dyn AppVolume>();
    send::<dyn Capture>();
    send::<dyn OutputStream>();
    send::<dyn HotkeyRegistration>();

    let capture: &dyn AudioCapture = &NotSupported;
    for kind in [
        CaptureKind::Mic,
        CaptureKind::Loopback,
        CaptureKind::System,
        CaptureKind::App,
    ] {
        assert!(!capture.supports(kind));
    }
    refused(capture.devices(), "AudioCapture");
    refused(capture.device_name(DeviceKind::Mic, None), "AudioCapture");
    refused(
        capture.device_name(DeviceKind::Out, Some("x")),
        "AudioCapture",
    );
    refused(capture.running_apps(), "AudioCapture");
    for source in [
        CaptureSource::Mic(None),
        CaptureSource::Loopback(Some("Speakers".into())),
        CaptureSource::System,
        CaptureSource::App("zoom.exe".into()),
    ] {
        refused(capture.capture(&source, 16000), "AudioCapture");
    }

    let output: &dyn AudioOutput = &NotSupported;
    refused(output.output(None), "AudioOutput");
    refused(output.output(Some("CABLE Input")), "AudioOutput");

    let mut router: Box<dyn AppRouter> = Box::new(NotSupported);
    assert!(!router.supported());
    assert!(!router.pending());
    refused(router.route("CABLE Input", &["zoom.exe"]), "AppRouter");
    refused(router.restore(), "AppRouter");
    refused(router.recover(), "AppRouter");

    let mut volume: Box<dyn AppVolume> = Box::new(NotSupported);
    assert!(!volume.pending());
    assert_eq!(volume.level(), 1.0);
    refused(volume.apply(0.3, &|_| true), "AppVolume");
    refused(volume.restore(), "AppVolume");
    refused(volume.recover(), "AppVolume");
    refused(volume.peaks(), "AppVolume");
    refused(volume.app_pids("zoom.exe"), "AppVolume");
    refused(volume.app_levels("CABLE Input", &["zoom.exe"]), "AppVolume");

    let keys: &dyn KeyStore = &NotSupported;
    refused(keys.get("SONIOX_API_KEY"), "KeyStore");
    refused(keys.put("SONIOX_API_KEY", "fake-value"), "KeyStore");

    let hotkeys: &dyn Hotkeys = &NotSupported;
    refused(
        hotkeys.register(vec![(
            "Ctrl+Alt+S".to_string(),
            Box::new(|| {}) as mt_platform::Callback,
        )]),
        "Hotkeys",
    );
    refused(hotkeys.key_down("RCTRL"), "Hotkeys");

    let cables: &dyn VirtualMic = &NotSupported;
    assert!(!cables.is_virtual("CABLE Input"));
    refused(cables.cable_key("CABLE Input"), "VirtualMic");
    refused(cables.cable_input("CABLE Output"), "VirtualMic");
    refused(cables.cable_mic("CABLE Input"), "VirtualMic");
}

#[test]
fn error_kinds_and_messages() {
    let no = PlatformError::Unsupported("AppRouter");
    let failed = PlatformError::Failed("không thấy thiết bị phát “X”".into());
    assert!(no.is_unsupported());
    assert!(!failed.is_unsupported());
    assert_eq!(
        no.to_string(),
        "AppRouter: không hỗ trợ trên hệ điều hành này"
    );
    assert_eq!(failed.to_string(), "không thấy thiết bị phát “X”");

    let boxed: Box<dyn Error + Send + Sync> = Box::new(no.clone());
    assert_eq!(boxed.to_string(), no.to_string());
    let back = boxed.downcast::<PlatformError>().expect("a PlatformError");
    assert!(back.is_unsupported());
}
