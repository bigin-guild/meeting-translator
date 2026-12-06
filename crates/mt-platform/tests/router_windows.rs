//! The Windows side of the router, read only: endpoints, ids and our own process's per-app device. Nothing here calls
//! `set_output`, so no device, route or file of this machine changes.
#![cfg(windows)]

use mt_platform::router::{self, Flow, RouteOs};
use mt_platform::{PlatformError, Wasapi, WinRouteOs};

#[test]
fn endpoints_and_ids_read_only() {
    let os = WinRouteOs;
    let outputs = os.endpoints(Flow::Render).expect("output endpoints");
    let inputs = os.endpoints(Flow::Capture).expect("input endpoints");
    if outputs.is_empty() {
        eprintln!("SKIP endpoints_and_ids_read_only: no output device on this machine");
        return;
    }
    assert!(os.supported(), "this machine's Windows has per-app devices");
    let table = Wasapi.table().expect("C24's device list");
    for d in table.endpoints.iter().filter(|d| !d.loopback) {
        let list = if d.outputs > 0 { &outputs } else { &inputs };
        assert!(
            list.iter().any(|(name, _)| *name == d.name),
            "{} missing from endpoints",
            d.name
        );
    }
    for (flow, list) in [(Flow::Render, &outputs), (Flow::Capture, &inputs)] {
        for (name, id) in list.iter() {
            assert!(id.starts_with('{'), "{name}: {id}");
            assert_eq!(router::endpoint_id(list, name, flow).as_ref(), Ok(id));
        }
        if let Some((name, _)) = list.first() {
            let part = name.to_uppercase();
            let part = &part[..part.char_indices().nth(4).map_or(part.len(), |(i, _)| i)];
            assert!(router::endpoint_id(list, part, flow).is_ok(), "{part}");
        }
    }
    assert_eq!(
        router::endpoint_id(&outputs, "no such device ×", Flow::Render),
        Err(PlatformError::Failed(
            "không thấy thiết bị phát “no such device ×”".into()
        ))
    );
    for flow in [Flow::Render, Flow::Capture] {
        match os.get_output(std::process::id(), flow) {
            Ok(id) => assert!(id.is_empty() || id.starts_with('{'), "{id}"),
            Err(PlatformError::Failed(e)) => assert!(e.contains("HRESULT 0x"), "{e}"),
            Err(e) => panic!("{e:?}"),
        }
    }
    let _ = os.session_pids(Flow::Render).expect("render sessions");
    let _ = os.session_pids(Flow::Capture).expect("capture sessions");
}
