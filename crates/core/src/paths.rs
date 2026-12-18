use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub releases_dir: PathBuf,
    pub cache_covers_dir: PathBuf,
    pub cache_pages_dir: PathBuf,
    pub cache_manifests_dir: PathBuf,
    pub webview_dir: PathBuf,
    pub catalog_db_path: PathBuf,
    pub user_db_path: PathBuf,
    pub legacy_db_path: PathBuf,
}

impl AppPaths {
    /// Resolve portable paths:
    /// 1. `ARCHIVEREADER_DATA_DIR` env var if set and non-empty.
    /// 2. If running from a Cargo target dir inside the repo (an ancestor has `Cargo.toml` and `client/`): `<workspace_root>/data`.
    /// 3. Otherwise (portable release mode): `<exe_dir>/data`.
    pub fn resolve() -> Self {
        let data_dir = resolve_data_dir();
        Self::from_data_dir(data_dir)
    }

    pub fn from_data_dir(data_dir: PathBuf) -> Self {
        Self {
            releases_dir: data_dir.join("releases"),
            cache_covers_dir: data_dir.join("cache").join("covers"),
            cache_pages_dir: data_dir.join("cache").join("pages"),
            cache_manifests_dir: data_dir.join("cache").join("manifests"),
            webview_dir: data_dir.join("webview"),
            catalog_db_path: data_dir.join("catalog.db"),
            user_db_path: data_dir.join("user.db"),
            legacy_db_path: data_dir.join("archive.db"),
            data_dir,
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            &self.data_dir,
            &self.releases_dir,
            &self.cache_covers_dir,
            &self.cache_pages_dir,
            &self.cache_manifests_dir,
            &self.webview_dir,
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

fn resolve_data_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("ARCHIVEREADER_DATA_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            // Check if we're running out of a Cargo `target/debug` or `target/release` inside the repo
            if let Some(workspace_root) = find_workspace_root(exe_dir) {
                return workspace_root.join("data");
            }
            return exe_dir.join("data");
        }
    }

    PathBuf::from("data")
}

fn find_workspace_root(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    while let Some(dir) = cur {
        if dir.join("Cargo.toml").is_file() && dir.join("client").is_dir() {
            return Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    None
}
