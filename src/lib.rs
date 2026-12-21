//! Quasar's workspace model, embedded storage, and Antigravity CLI adapter.
pub mod cli;
pub mod codex_import;
pub mod diagnostics;
pub mod format;
pub mod model;
#[cfg(feature = "storage")]
pub mod store;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD_VERSION: &str = env!("QUASAR_BUILD_VERSION");
