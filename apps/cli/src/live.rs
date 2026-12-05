//! `audio.capture`: a mic or the speakers' loopback as the engine's audio, opened when the engine first asks for it.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use futures_util::{Stream, stream};
use mt_engine::soniox::client::{AudioError, Chunk};
use mt_platform::{AudioCapture, CaptureSource};
use tokio::sync::mpsc;

use crate::devices::for_cli;

/// Why the audio stopped, as the run prints it: a device that does not open in `mt/audio.py`'s words alone, as
/// main.py's `SystemExit`; any other audio error prefixed `mt-cli:`. Kept because the engine may lose the error once
/// the server answers its close, where main.py's exception still ends the run.
pub type Failed = Arc<Mutex<Option<String>>>;

/// Keeps the first reason and gives the error for the stream.
fn fail(failed: &Failed, message: String) -> AudioError {
    failed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert(message.clone());
    message.into()
}

/// The capture, opened on a thread of its own at the first poll and read there; dropping the stream ends that thread
/// after its current read, which closes the device.
pub fn capture(
    platform: Arc<dyn AudioCapture>,
    source: CaptureSource,
    rate: u32,
    failed: Failed,
) -> impl Stream<Item = Result<Chunk, AudioError>> + Send {
    let (tx, rx) = mpsc::channel::<Result<Chunk, AudioError>>(4);
    let start = Some((platform, source, tx, failed.clone()));
    stream::unfold(
        (start, Some(rx), failed),
        move |(start, rx, failed)| async move {
            let mut rx = rx?;
            if let Some((platform, source, tx, kept)) = start {
                let spawned = thread::Builder::new()
                    .name("capture".into())
                    .spawn(move || read(&*platform, &source, rate, &tx, &kept));
                if let Err(e) = spawned {
                    let e = fail(&failed, format!("mt-cli: {e}"));
                    return Some((Err(e), (None, None, failed)));
                }
            }
            match rx.recv().await {
                // after an error the stream ends there
                Some(Err(e)) => Some((Err(e), (None, None, failed))),
                Some(item) => Some((item, (None, Some(rx), failed))),
                // a device never runs out: the thread died without a word (a panic)
                None => {
                    let e = fail(&failed, "mt-cli: the capture stopped".into());
                    Some((Err(e), (None, None, failed)))
                }
            }
        },
    )
}

fn read(
    platform: &dyn AudioCapture,
    source: &CaptureSource,
    rate: u32,
    tx: &mpsc::Sender<Result<Chunk, AudioError>>,
    failed: &Failed,
) {
    let mut capture = match platform.capture(source, rate) {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.blocking_send(Err(fail(failed, for_cli(&e.to_string()))));
            return;
        }
    };
    loop {
        let item = capture
            .read()
            .map(Chunk::Audio)
            .map_err(|e| fail(failed, format!("mt-cli: {e}")));
        let stop = item.is_err();
        if tx.blocking_send(item).is_err() || stop {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;
    use mt_platform::{Capture, CaptureKind, Devices, InputStream, PlatformError};

    use super::*;

    /// A device that opens, then fails its first read, or panics in it.
    struct Breaks {
        panics: bool,
    }

    struct Broken {
        panics: bool,
    }

    impl Capture for Broken {
        fn read(&mut self) -> mt_platform::Result<Vec<u8>> {
            assert!(!self.panics, "a capture that panics");
            Err(PlatformError::Failed("the device went away".into()))
        }
    }

    impl AudioCapture for Breaks {
        fn supports(&self, _: CaptureKind) -> bool {
            true
        }
        fn devices(&self) -> mt_platform::Result<Devices> {
            Ok(Devices::default())
        }
        fn device_name(
            &self,
            _: mt_platform::DeviceKind,
            _: Option<&str>,
        ) -> mt_platform::Result<String> {
            Ok(String::new())
        }
        fn running_apps(&self) -> mt_platform::Result<Vec<String>> {
            Ok(Vec::new())
        }
        fn capture(&self, _: &CaptureSource, _: u32) -> mt_platform::Result<Box<dyn Capture>> {
            Ok(Box::new(Broken {
                panics: self.panics,
            }))
        }
        fn input(&self, _: Option<&str>) -> mt_platform::Result<Box<dyn InputStream>> {
            Err(PlatformError::Unsupported("AudioCapture"))
        }
    }

    #[tokio::test]
    async fn a_read_that_fails_is_kept_for_the_run_to_report() {
        let failed = Failed::default();
        let audio = capture(
            Arc::new(Breaks { panics: false }),
            CaptureSource::Mic(None),
            16000,
            failed.clone(),
        );
        let items: Vec<_> = audio.collect().await;
        assert!(
            matches!(items.as_slice(), [Err(_)]),
            "{} items",
            items.len()
        );
        // the engine may lose the error to the server's close: the run still ends with it, as main.py's traceback
        assert_eq!(
            failed.lock().unwrap().as_deref(),
            Some("mt-cli: the device went away")
        );
    }

    /// Live audio never ends of itself: a capture thread that dies (a panic) ends the run with a failure, not as if the
    /// audio were over.
    #[tokio::test]
    async fn a_capture_that_stops_is_a_failure() {
        let failed = Failed::default();
        let audio = capture(
            Arc::new(Breaks { panics: true }),
            CaptureSource::Mic(None),
            16000,
            failed.clone(),
        );
        let items: Vec<_> = audio.collect().await;
        assert!(
            matches!(items.as_slice(), [Err(_)]),
            "{} items",
            items.len()
        );
        assert_eq!(
            failed.lock().unwrap().as_deref(),
            Some("mt-cli: the capture stopped")
        );
    }
}
