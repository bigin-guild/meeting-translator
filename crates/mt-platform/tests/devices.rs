//! The device rules the Python golden cannot record: a machine without a default device, and the virtual-mic words.

use mt_platform::device::{DeviceTable, Endpoint, is_virtual_mic};
use mt_platform::fake::FakeAudio;
use mt_platform::{AudioOutput, DeviceKind, Devices, NotSupported, PlatformError};

fn endpoint(index: usize, name: &str, inputs: u16, outputs: u16, loopback: bool) -> Endpoint {
    Endpoint {
        index,
        name: name.to_string(),
        inputs,
        outputs,
        loopback,
        rate: 48000,
    }
}

fn failed(e: PlatformError) -> String {
    match e {
        PlatformError::Failed(m) => m,
        other => panic!("not Failed: {other:?}"),
    }
}

#[test]
fn missing_default_devices_are_refused() {
    let t = DeviceTable {
        endpoints: vec![
            endpoint(0, "Speakers (Orrin)", 0, 2, false),
            endpoint(1, "Speakers (Orrin) [Loopback]", 2, 0, true),
        ],
        default_input: None,
        default_output: None,
    };
    assert_eq!(
        failed(t.find(DeviceKind::Mic, None).unwrap_err()),
        "No 'mic' device."
    );
    assert_eq!(
        failed(t.find(DeviceKind::Out, None).unwrap_err()),
        "No 'out' device."
    );
    assert_eq!(
        failed(t.find(DeviceKind::Loopback, None).unwrap_err()),
        "No loopback device found for the default speakers."
    );
    assert_eq!(t.devices().mic, Vec::<String>::new());
    assert_eq!(t.devices().out, vec!["Speakers (Orrin)".to_string()]);
    assert_eq!(
        t.find(DeviceKind::Out, Some("orrin")).unwrap().name,
        "Speakers (Orrin)"
    );
    let gone = DeviceTable {
        default_output: Some(7),
        ..t
    };
    assert_eq!(
        failed(gone.find(DeviceKind::Out, None).unwrap_err()),
        "No 'out' device."
    );
}

#[test]
fn virtual_mic_words() {
    for name in [
        "CABLE Input (VB-Audio Virtual Cable)",
        "Voicemeeter Input (VB-Audio Voicemeeter VAIO)",
        "Hi-Fi Cable Input",
        "Line 1 (Virtual Audio Cable)",
        "Speakers (vb-audio Point)",
    ] {
        assert!(is_virtual_mic(name), "{name}");
    }
    for name in ["Speakers (Nimbus USB Audio)", "Headphones (Kestrel BT)", ""] {
        assert!(!is_virtual_mic(name), "{name}");
    }
}

#[test]
fn default_output_follows_the_devices() {
    let fake = FakeAudio::new(Devices {
        out: vec!["Speakers (Orrin)".into(), "Headphones (Kestrel)".into()],
        ..Devices::default()
    });
    assert_eq!(fake.default_output().unwrap(), "Speakers (Orrin)");
    fake.set_devices(Devices {
        out: vec!["Headphones (Kestrel)".into(), "Speakers (Orrin)".into()],
        ..Devices::default()
    });
    assert_eq!(fake.default_output().unwrap(), "Headphones (Kestrel)");
    fake.set_devices(Devices::default());
    assert_eq!(fake.default_output().unwrap(), "");
    assert_eq!(
        NotSupported.default_output(),
        Err(PlatformError::Unsupported("AudioOutput"))
    );
}
