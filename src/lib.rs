//! Quasar's workspace model and Antigravity protocol adapter.
pub mod acp;
pub mod model;
#[cfg(feature = "storage")]
pub mod store;

pub mod cli;
