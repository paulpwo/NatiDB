//! NatiDB core: all logic, no Tauri dependency.
//!
//! `Core` is the single object the command layer holds. Each area adds its commands as
//! `impl Core` blocks inside its own module, so units never touch each other's files.

pub mod ai;
pub mod error;
pub mod files;
pub mod history;
pub mod model;
pub mod paths;
pub mod redis;
pub mod secrets;
pub mod session;
pub mod sql;
pub mod store;
pub mod themes;
pub mod tls;
pub mod tunnel;

pub use error::{AppError, CoreError, CoreResult};
pub use paths::AppPaths;

/// Application core: paths plus one service per area.
pub struct Core {
    pub paths: AppPaths,
    pub store: store::ConnectionStore,
    pub secrets: secrets::SecretStore,
    pub sessions: session::SessionManager,
    pub files: files::FileService,
    pub themes: themes::ThemeService,
    pub history: history::HistoryService,
    pub ai: ai::AiService,
}

impl Core {
    pub fn new(paths: AppPaths) -> Self {
        Core {
            store: store::ConnectionStore::new(&paths),
            secrets: secrets::SecretStore::new(),
            sessions: session::SessionManager::new(),
            files: files::FileService::new(&paths),
            themes: themes::ThemeService::new(&paths),
            history: history::HistoryService::new(&paths),
            ai: ai::AiService::default(),
            paths,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_builds_from_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let core = Core::new(AppPaths::new(tmp.path().join("c"), tmp.path().join("d")));
        assert!(core.paths.scripts_dir.ends_with("scripts"));
    }
}
