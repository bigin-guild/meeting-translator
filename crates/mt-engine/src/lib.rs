//! Session orchestration and network engines, ported from the Python `mt` modules.

mod api_key;
pub mod key_check;
pub mod linetrans;
pub mod llm;
pub mod mishear;
#[cfg(feature = "openai")]
pub mod openai_rt;
pub mod proxy;
pub mod session;
pub mod soniox;
pub mod summary;

pub use api_key::ApiKey;

// `tungstenite` traces the handshake (the API key) and every frame: no build profile may raise the `log` cap.
const _: () = assert!(log::STATIC_MAX_LEVEL as usize <= log::LevelFilter::Info as usize);
