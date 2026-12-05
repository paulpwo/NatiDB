//! Filesystem locations used by the app.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    /// SQL scripts live here, one folder per connection.
    pub scripts_dir: PathBuf,
    /// User theme JSON files.
    pub themes_dir: PathBuf,
}

impl AppPaths {
    /// Derives every location from the two roots the host resolved.
    pub fn new(config_dir: impl Into<PathBuf>, data_dir: impl Into<PathBuf>) -> Self {
        let config_dir = config_dir.into();
        let data_dir = data_dir.into();
        AppPaths {
            scripts_dir: data_dir.join("scripts"),
            themes_dir: config_dir.join("themes"),
            config_dir,
            data_dir,
        }
    }

    /// Creates the directories that must exist before any unit writes into them.
    pub fn ensure(&self) -> std::io::Result<()> {
        for dir in [
            &self.config_dir,
            &self.data_dir,
            &self.scripts_dir,
            &self.themes_dir,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn connections_file(&self) -> PathBuf {
        self.config_dir.join("connections.json")
    }

    pub fn workspace_file(&self) -> PathBuf {
        self.data_dir.join("workspace.json")
    }

    pub fn history_dir(&self) -> PathBuf {
        self.data_dir.join("history")
    }

    pub fn is_inside_scripts(&self, p: &Path) -> bool {
        p.starts_with(&self.scripts_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_subdirs_and_creates_them() {
        let tmp = tempfile::tempdir().unwrap();
        let p = AppPaths::new(tmp.path().join("cfg"), tmp.path().join("data"));
        assert_eq!(p.scripts_dir, tmp.path().join("data/scripts"));
        assert_eq!(p.themes_dir, tmp.path().join("cfg/themes"));
        p.ensure().unwrap();
        assert!(p.scripts_dir.is_dir() && p.themes_dir.is_dir());
        assert!(p.is_inside_scripts(&p.scripts_dir.join("a/b.sql")));
    }
}
