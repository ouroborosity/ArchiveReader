use crate::user_db::UserDb;
use archive_core::paths::AppPaths;
use serde::Serialize;
use std::fs::{self, FileTimes, OpenOptions};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Instant, SystemTime};

pub const DEFAULT_COVERS_CACHE_MB: i64 = 250;
pub const DEFAULT_PAGES_CACHE_MB: i64 = 250;
pub const MAX_CACHE_LIMIT_MB: i64 = 10240;

const KEY_COVERS_LIMIT_MB: &str = "cache_covers_limit_mb";
const KEY_PAGES_LIMIT_MB: &str = "cache_pages_limit_mb";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheSettings {
    pub covers_limit_mb: i64,
    pub pages_limit_mb: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheDirStats {
    pub file_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    pub covers: CacheDirStats,
    pub pages: CacheDirStats,
    pub manifests: CacheDirStats,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheKind {
    Covers,
    Pages,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClearTarget {
    Covers,
    Pages,
    Manifests,
    All,
}

struct PruneKindState {
    writes: usize,
    last_prune_at: Instant,
    in_progress: Arc<AtomicBool>,
}

pub struct CacheManager {
    prune_covers: Mutex<PruneKindState>,
    prune_pages: Mutex<PruneKindState>,
    cached_settings: RwLock<Option<CacheSettings>>,
}

impl CacheManager {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            prune_covers: Mutex::new(PruneKindState {
                writes: 0,
                last_prune_at: now,
                in_progress: Arc::new(AtomicBool::new(false)),
            }),
            prune_pages: Mutex::new(PruneKindState {
                writes: 0,
                last_prune_at: now,
                in_progress: Arc::new(AtomicBool::new(false)),
            }),
            cached_settings: RwLock::new(None),
        }
    }

    pub fn get_cache_settings(&self, user_db: &UserDb) -> CacheSettings {
        if let Some(cached) = self
            .cached_settings
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            return cached.clone();
        }
        let covers = user_db
            .get_app_setting(KEY_COVERS_LIMIT_MB)
            .and_then(|s| s.parse::<f64>().ok())
            .map(|n| clamp_limit_mb(n, DEFAULT_COVERS_CACHE_MB))
            .unwrap_or(DEFAULT_COVERS_CACHE_MB);
        let pages = user_db
            .get_app_setting(KEY_PAGES_LIMIT_MB)
            .and_then(|s| s.parse::<f64>().ok())
            .map(|n| clamp_limit_mb(n, DEFAULT_PAGES_CACHE_MB))
            .unwrap_or(DEFAULT_PAGES_CACHE_MB);
        let settings = CacheSettings {
            covers_limit_mb: covers,
            pages_limit_mb: pages,
        };
        *self
            .cached_settings
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some(settings.clone());
        settings
    }

    pub fn save_cache_settings(
        &self,
        user_db: &UserDb,
        paths: &AppPaths,
        covers_limit_mb: Option<f64>,
        pages_limit_mb: Option<f64>,
    ) -> Result<CacheSettings, String> {
        let current = self.get_cache_settings(user_db);
        let next = CacheSettings {
            covers_limit_mb: covers_limit_mb
                .map(|v| clamp_limit_mb(v, current.covers_limit_mb))
                .unwrap_or(current.covers_limit_mb),
            pages_limit_mb: pages_limit_mb
                .map(|v| clamp_limit_mb(v, current.pages_limit_mb))
                .unwrap_or(current.pages_limit_mb),
        };
        user_db.set_app_setting(KEY_COVERS_LIMIT_MB, &next.covers_limit_mb.to_string())?;
        user_db.set_app_setting(KEY_PAGES_LIMIT_MB, &next.pages_limit_mb.to_string())?;
        *self
            .cached_settings
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some(next.clone());
        self.enforce_cache_limits(user_db, paths);
        Ok(next)
    }

    pub fn get_cache_stats(&self, paths: &AppPaths) -> CacheStats {
        let covers = get_dir_stats(&paths.cache_covers_dir);
        let pages = get_dir_stats(&paths.cache_pages_dir);
        let manifests = get_dir_stats(&paths.cache_manifests_dir);
        CacheStats {
            total_bytes: covers.total_bytes + pages.total_bytes + manifests.total_bytes,
            covers,
            pages,
            manifests,
        }
    }

    pub fn enforce_cache_limits(&self, user_db: &UserDb, paths: &AppPaths) {
        let settings = self.get_cache_settings(user_db);
        prune_dir_to_limit(
            &paths.cache_covers_dir,
            (settings.covers_limit_mb.max(0) as u64) * 1024 * 1024,
        );
        prune_dir_to_limit(
            &paths.cache_pages_dir,
            (settings.pages_limit_mb.max(0) as u64) * 1024 * 1024,
        );
    }

    pub fn maybe_prune_async(&self, kind: CacheKind, user_db: &UserDb, paths: &AppPaths) {
        if let Some((dir, max_bytes, flag)) = self.next_prune_target(kind, user_db, paths) {
            tokio::task::spawn_blocking(move || {
                struct ResetFlag(Arc<AtomicBool>);
                impl Drop for ResetFlag {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::Release);
                    }
                }
                let _reset = ResetFlag(flag);
                prune_dir_to_limit(&dir, max_bytes);
            });
        }
    }

    fn next_prune_target(
        &self,
        kind: CacheKind,
        user_db: &UserDb,
        paths: &AppPaths,
    ) -> Option<(std::path::PathBuf, u64, Arc<AtomicBool>)> {
        let flag = {
            let mut state = match kind {
                CacheKind::Covers => self.prune_covers.lock().unwrap_or_else(|e| e.into_inner()),
                CacheKind::Pages => self.prune_pages.lock().unwrap_or_else(|e| e.into_inner()),
            };
            state.writes += 1;
            let elapsed_ok = state.last_prune_at.elapsed().as_secs() >= 30;
            if (state.writes >= 25 || elapsed_ok)
                && state
                    .in_progress
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                state.writes = 0;
                state.last_prune_at = Instant::now();
                Arc::clone(&state.in_progress)
            } else {
                return None;
            }
        };

        let settings = self.get_cache_settings(user_db);
        match kind {
            CacheKind::Covers => Some((
                paths.cache_covers_dir.clone(),
                (settings.covers_limit_mb.max(0) as u64) * 1024 * 1024,
                flag,
            )),
            CacheKind::Pages => Some((
                paths.cache_pages_dir.clone(),
                (settings.pages_limit_mb.max(0) as u64) * 1024 * 1024,
                flag,
            )),
        }
    }

    pub fn clear_cache(&self, target: ClearTarget, paths: &AppPaths) -> (usize, u64) {
        let mut dirs: Vec<&Path> = Vec::new();
        if target == ClearTarget::Covers || target == ClearTarget::All {
            dirs.push(&paths.cache_covers_dir);
        }
        if target == ClearTarget::Pages || target == ClearTarget::All {
            dirs.push(&paths.cache_pages_dir);
        }
        if target == ClearTarget::Manifests || target == ClearTarget::All {
            dirs.push(&paths.cache_manifests_dir);
        }

        let mut deleted_files = 0;
        let mut freed_bytes = 0;
        for dir in dirs {
            let (d, f) = prune_dir_to_limit(dir, 0);
            deleted_files += d;
            freed_bytes += f;
        }
        (deleted_files, freed_bytes)
    }
}

fn clamp_limit_mb(val: f64, fallback: i64) -> i64 {
    if !val.is_finite() {
        return fallback;
    }
    (val.round() as i64).clamp(0, MAX_CACHE_LIMIT_MB)
}

pub fn get_dir_stats(dir: &Path) -> CacheDirStats {
    if !dir.exists() {
        return CacheDirStats {
            file_count: 0,
            total_bytes: 0,
        };
    }
    let mut file_count = 0;
    let mut total_bytes = 0;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    file_count += 1;
                    total_bytes += meta.len();
                }
            }
        }
    }
    CacheDirStats {
        file_count,
        total_bytes,
    }
}

fn set_modified_time(file_path: &Path, time: SystemTime) -> std::io::Result<()> {
    let file = OpenOptions::new().write(true).open(file_path)?;
    file.set_times(FileTimes::new().set_modified(time))
}

pub fn touch_cache_file(file_path: &Path) {
    if let Ok(meta) = fs::metadata(file_path) {
        if let Ok(modified) = meta.modified() {
            if let Ok(age) = SystemTime::now().duration_since(modified) {
                if age.as_secs() > 60 {
                    let _ = set_modified_time(file_path, SystemTime::now());
                }
            }
        }
    }
}

pub fn prune_dir_to_limit(dir: &Path, max_bytes: u64) -> (usize, u64) {
    if !dir.exists() {
        return (0, 0);
    }

    struct FileEntry {
        path: std::path::PathBuf,
        size: u64,
        mtime: SystemTime,
    }

    let mut files: Vec<FileEntry> = Vec::new();
    let mut total_bytes: u64 = 0;

    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    let size = meta.len();
                    let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    files.push(FileEntry {
                        path: entry.path(),
                        size,
                        mtime,
                    });
                    total_bytes += size;
                }
            }
        }
    }

    if max_bytes == 0 {
        let mut deleted = 0;
        let mut freed = 0;
        for f in files {
            if fs::remove_file(&f.path).is_ok() {
                deleted += 1;
                freed += f.size;
            }
        }
        return (deleted, freed);
    }

    if total_bytes <= max_bytes {
        return (0, 0);
    }

    files.sort_by_key(|f| f.mtime);
    let mut deleted = 0;
    let mut freed = 0;
    for f in files {
        if total_bytes <= max_bytes {
            break;
        }
        if fs::remove_file(&f.path).is_ok() {
            total_bytes = total_bytes.saturating_sub(f.size);
            deleted += 1;
            freed += f.size;
        }
    }
    (deleted, freed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn create_file_with_mtime(dir: &Path, name: &str, size: usize, secs_since_epoch: u64) {
        let p = dir.join(name);
        fs::write(&p, vec![0x61u8; size]).unwrap();
        let target = SystemTime::UNIX_EPOCH + Duration::from_secs(secs_since_epoch);
        set_modified_time(&p, target).unwrap();
    }

    fn temp_dir(prefix: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "{prefix}_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or(Duration::ZERO)
                .as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn leaves_files_intact_when_under_limit() {
        let dir = temp_dir("ar_cache_under");
        create_file_with_mtime(&dir, "a.jpg", 100, 1000);
        create_file_with_mtime(&dir, "b.jpg", 150, 2000);

        let res = prune_dir_to_limit(&dir, 300);
        assert_eq!(res, (0, 0));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn evicts_oldest_mtime_files_first_until_within_limit() {
        let dir = temp_dir("ar_cache_evict");
        create_file_with_mtime(&dir, "oldest.jpg", 100, 1000);
        create_file_with_mtime(&dir, "middle.jpg", 100, 2000);
        create_file_with_mtime(&dir, "newest.jpg", 100, 3000);

        let res = prune_dir_to_limit(&dir, 200);
        assert_eq!(res, (1, 100));
        let mut names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(names, vec!["middle.jpg", "newest.jpg"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn deletes_all_files_when_max_bytes_is_zero() {
        let dir = temp_dir("ar_cache_zero");
        create_file_with_mtime(&dir, "a.jpg", 100, 1000);
        create_file_with_mtime(&dir, "b.jpg", 200, 2000);

        let res = prune_dir_to_limit(&dir, 0);
        assert_eq!(res, (2, 300));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
