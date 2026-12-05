//! `main.py devices`: the WASAPI endpoints as `audio.list_devices` prints them.

use std::fmt::Write;

use mt_platform::device::DeviceTable;

/// The table printed in index order: index, kind, rate and name, a `*` after each default device, then the hint.
pub fn listing(table: &DeviceTable) -> String {
    let mut out = format!("{:>4}  {:<9} {:>6}  name\n", "idx", "kind", "rate");
    let mut endpoints: Vec<_> = table.endpoints.iter().collect();
    endpoints.sort_by_key(|d| d.index);
    for d in endpoints {
        let kind = if d.loopback {
            "loopback"
        } else if d.inputs > 0 {
            "mic"
        } else {
            "out"
        };
        let default = [table.default_input, table.default_output].contains(&Some(d.index));
        let mark = if default { " *" } else { "" };
        let _ = writeln!(
            out,
            "{:>4}  {kind:<9} {:>6}  {}{mark}",
            d.index, d.rate, d.name
        );
    }
    out.push_str(
        "\n* = default device. Pass idx or part of the name to --device / --mic / --out.\n",
    );
    out
}

/// A device message of `mt/audio.py`, its hint naming this program's command.
pub fn for_cli(message: &str) -> String {
    message.replace("Run: python main.py devices", "Run: mt-cli devices")
}
