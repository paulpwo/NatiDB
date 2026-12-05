//! Tauri command layer: one file per area, each a thin async delegate to `natidb_core::Core`.

pub mod ai;
pub mod connections;
pub mod files;
pub mod history;
pub mod meta;
pub mod query;
pub mod redis;
pub mod themes;
