//! The `.env` beside the executable (`main.load_env`), read with the parser the desktop app shares.

use std::path::PathBuf;

pub use mt_core::dotenv::load;

/// The `.env` beside the executable, as `main.py` reads the one beside itself.
pub fn beside_exe() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name(".env"))
}
