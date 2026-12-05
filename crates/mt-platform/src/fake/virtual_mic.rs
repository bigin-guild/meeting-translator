use super::find;
use crate::{PlatformError, Result, VirtualMic};

/// Installed cables, each a (playback end, recording end) pair of device names.
#[derive(Clone, Debug, Default)]
pub struct FakeVirtualMic {
    cables: Vec<(String, String)>,
}

impl FakeVirtualMic {
    pub fn new(cables: &[(&str, &str)]) -> Self {
        FakeVirtualMic {
            cables: cables
                .iter()
                .map(|(p, r)| (p.to_string(), r.to_string()))
                .collect(),
        }
    }

    /// The cable one of whose ends (playback, recording or either) a spec means, as device specs resolve.
    fn cable(&self, spec: &str, play: bool, record: bool) -> Option<&(String, String)> {
        if spec.is_empty() {
            return None;
        }
        let ends: Vec<&String> = self
            .cables
            .iter()
            .flat_map(|(p, r)| [play.then_some(p), record.then_some(r)])
            .flatten()
            .collect();
        let end = find(ends.iter().copied(), spec)?;
        self.cables.iter().find(|(p, r)| p == end || r == end)
    }
}

impl VirtualMic for FakeVirtualMic {
    fn is_virtual(&self, device: &str) -> bool {
        self.cable(device, true, true).is_some()
    }

    fn cable_key(&self, name: &str) -> Result<String> {
        Ok(self
            .cable(name, true, true)
            .map_or_else(|| name.to_lowercase(), |(p, _)| format!("cable {p}")))
    }

    fn cable_input(&self, recording_end: &str) -> Result<String> {
        Ok(self
            .cable(recording_end, false, true)
            .map_or_else(|| recording_end.to_string(), |(p, _)| p.clone()))
    }

    fn cable_mic(&self, play_end: &str) -> Result<String> {
        self.cable(play_end, true, false)
            .map(|(_, r)| r.clone())
            .ok_or_else(|| {
                PlatformError::Failed(format!("không thấy đầu thu (micro) của cáp “{play_end}”"))
            })
    }
}
