//! The first run's cable check (`mt_desktop::cable`, F-60): read from the device list only, on fake devices.

use std::sync::Mutex;

use mt_desktop::cable::{CableStatus, status};
use mt_platform::fake::FakeAudio;
use mt_platform::{
    AudioCapture, Capture, CaptureKind, CaptureSource, DeviceKind, Devices, InputStream,
    PlatformError,
};

/// A device list and nothing else: any other call fails the test.
struct ListOnly {
    devices: Result<Devices, PlatformError>,
    calls: Mutex<u32>,
}

impl AudioCapture for ListOnly {
    fn supports(&self, _: CaptureKind) -> bool {
        panic!("only devices() may be called")
    }
    fn devices(&self) -> mt_platform::Result<Devices> {
        *self.calls.lock().unwrap() += 1;
        self.devices.clone()
    }
    fn device_name(&self, _: DeviceKind, _: Option<&str>) -> mt_platform::Result<String> {
        panic!("only devices() may be called")
    }
    fn running_apps(&self) -> mt_platform::Result<Vec<String>> {
        panic!("only devices() may be called")
    }
    fn capture(&self, _: &CaptureSource, _: u32) -> mt_platform::Result<Box<dyn Capture>> {
        panic!("only devices() may be called")
    }
    fn input(&self, _: Option<&str>) -> mt_platform::Result<Box<dyn InputStream>> {
        panic!("only devices() may be called")
    }
}

fn list(mic: &[&str], out: &[&str]) -> ListOnly {
    ListOnly {
        devices: Ok(Devices {
            mic: mic.iter().map(|s| s.to_string()).collect(),
            loopback: vec![],
            out: out.iter().map(|s| s.to_string()).collect(),
        }),
        calls: Mutex::new(0),
    }
}

#[test]
fn cable_status_from_the_device_list() {
    let both = list(
        &[
            "Microphone (Realtek Audio)",
            "CABLE Output (VB-Audio Virtual Cable)",
        ],
        &[
            "Speakers (Realtek Audio)",
            "CABLE Input (VB-Audio Virtual Cable)",
        ],
    );
    assert_eq!(
        status(&both),
        CableStatus::Found {
            play: "CABLE Input (VB-Audio Virtual Cable)".into(),
            record: "CABLE Output (VB-Audio Virtual Cable)".into(),
        }
    );
    assert_eq!(*both.calls.lock().unwrap(), 1);
    let json = serde_json::to_value(status(&both)).unwrap();
    assert_eq!(json["state"], "found");
    assert_eq!(json["record"], "CABLE Output (VB-Audio Virtual Cable)");

    let play_only = list(
        &["Microphone (Realtek Audio)"],
        &["CABLE Input (VB-Audio Virtual Cable)"],
    );
    assert_eq!(status(&play_only), CableStatus::Missing);
    let none = list(
        &["Microphone (Realtek Audio)"],
        &["Speakers (Realtek Audio)"],
    );
    assert_eq!(status(&none), CableStatus::Missing);
    assert_eq!(
        serde_json::to_value(CableStatus::Missing).unwrap()["state"],
        "missing"
    );

    let failing = ListOnly {
        devices: Err(PlatformError::Failed(
            "WASAPI: 0x88890008 secret-ish detail".into(),
        )),
        calls: Mutex::new(0),
    };
    let got = status(&failing);
    let CableStatus::Error { message } = &got else {
        panic!("{got:?}")
    };
    assert_eq!(*message, "Không đọc được danh sách thiết bị âm thanh.");
    assert!(!serde_json::to_string(&got).unwrap().contains("0x8889"));

    // the replay's fictional devices have the cable
    let fake = FakeAudio::new(Devices {
        mic: vec!["CABLE Output (VB-Audio Virtual Cable)".into()],
        loopback: vec![],
        out: vec!["CABLE Input (VB-Audio Virtual Cable)".into()],
    });
    assert!(matches!(status(&fake), CableStatus::Found { .. }));
    assert!(fake.opened().is_empty());
}
