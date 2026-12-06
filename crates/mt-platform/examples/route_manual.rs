//! Manual check of the Windows router, run only by a person at the machine: it changes other apps'
//! real speaker and mic settings. Never run by `cargo test` or an agent.
//!
//! `cargo run -p mt-platform --example route_manual -- show | route <device> [--mic] | restore [--mic] | recover [--mic]`
//!
//! The restore files are the app's own (`%APPDATA%\MeetingTranslator`), so the Python app recovers what this left.

#[cfg(windows)]
fn main() {
    use mt_platform::router::{Flow, MIC_ROUTE_BACKUP, ROUTE_BACKUP, RouteOs};
    use mt_platform::{AppRouter, WinRouteOs, WinRouter};

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mic = args.iter().any(|a| a == "--mic");
    let args: Vec<&str> = args
        .iter()
        .filter(|a| *a != "--mic")
        .map(String::as_str)
        .collect();
    let (flow, name, only) = if mic {
        let apps: Vec<&str> = mt_platform::process::MEETING_APPS
            .iter()
            .map(|(exe, _)| *exe)
            .collect();
        (Flow::Capture, MIC_ROUTE_BACKUP, Some(apps))
    } else {
        (Flow::Render, ROUTE_BACKUP, None)
    };
    let backup = mt_core::settings::path().map(|p| p.with_file_name(name));
    let mut router = WinRouter::new(backup.clone(), flow, only.as_deref());
    let result = match args.as_slice() {
        ["show"] => {
            println!("supported: {}", router.supported());
            println!("restore file: {backup:?}");
            for flow in [Flow::Render, Flow::Capture] {
                match WinRouteOs.endpoints(flow) {
                    Ok(eps) => eps
                        .iter()
                        .for_each(|(n, id)| println!("{flow:?}  {n}  {id}")),
                    Err(e) => println!("{flow:?}: {e}"),
                }
            }
            Ok(())
        }
        ["route", device] => router.route(device, &[]).map(|sent| {
            println!("sent: {sent:?}; press Enter to put them back (or kill this process)");
            let _ = std::io::stdin().read_line(&mut String::new());
            println!("back: {:?}", router.restore());
        }),
        // a new process holds nothing in memory: both read the restore file
        ["restore" | "recover"] => router.recover(),
        _ => {
            eprintln!(
                "usage: route_manual show | route <device> [--mic] | restore [--mic] | recover [--mic]"
            );
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("route_manual: Windows only");
}
