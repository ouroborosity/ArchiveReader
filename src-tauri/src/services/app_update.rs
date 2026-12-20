use crate::user_db::UserDb;
use reqwest::header::{ACCEPT, USER_AGENT};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use tokio::sync::Mutex;

pub const RELEASES_LATEST_URL: &str =
    "https://github.com/ouroborosity/ArchiveReader/releases/latest";
pub const DOWNLOAD_BASE_URL: &str =
    "https://github.com/ouroborosity/ArchiveReader/releases/download";
pub const RELEASE_TAG_BASE_URL: &str =
    "https://github.com/ouroborosity/ArchiveReader/releases/tag";
pub const WINDOWS_ASSET_NAME: &str = "ArchiveReader-windows-x64-portable.zip";
pub const ANDROID_ASSET_NAME: &str = "ArchiveReader-android-arm64.apk";

const CACHE_KEY_JSON: &str = "app_update_cached_json";
const CACHE_KEY_CHECKED_AT: &str = "app_update_checked_at";
const CACHE_TTL_MS: i64 = 6 * 60 * 60 * 1000;

fn user_agent() -> String {
    format!(
        "ArchiveReader/{} (https://github.com/ouroborosity/ArchiveReader)",
        env!("CARGO_PKG_VERSION")
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub tag_name: String,
    pub update_available: bool,
    pub platform: String,
    pub can_self_update: bool,
    pub download_url: String,
    pub release_url: String,
    pub checked_at: i64,
    #[serde(default)]
    pub cached: bool,
}

#[derive(Debug)]
pub enum InstallError {
    BadRequest(String),
    Failed(String),
}

#[derive(Debug, Deserialize)]
struct LatestReleaseResponse {
    tag_name: String,
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim();
    let without_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let core = without_v
        .split(['-', '+'])
        .next()
        .unwrap_or(without_v)
        .trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, remote: &str) -> bool {
    match (parse_semver(current), parse_semver(remote)) {
        (Some(cur), Some(rem)) => rem > cur,
        _ => false,
    }
}

pub fn normalize_version_label(tag_name: &str) -> String {
    let trimmed = tag_name.trim();
    trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed)
        .to_string()
}

pub fn detect_platform() -> &'static str {
    if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "other"
    }
}

pub fn is_running_in_cargo_target(exe_path: &Path) -> bool {
    let mut cur = exe_path.parent();
    while let Some(dir) = cur {
        if let Some(name) = dir.file_name().and_then(|n| n.to_str()) {
            if name.eq_ignore_ascii_case("target") {
                if let Some(parent) = dir.parent() {
                    if parent.join("Cargo.toml").is_file() {
                        return true;
                    }
                }
            }
        }
        cur = dir.parent();
    }
    false
}

pub fn can_self_update_now() -> bool {
    if !cfg!(target_os = "windows") {
        return false;
    }
    match std::env::current_exe() {
        Ok(exe_path) => !is_running_in_cargo_target(&exe_path),
        Err(_) => false,
    }
}

pub fn build_asset_urls(tag_name: &str) -> (String, String) {
    let encoded_tag = urlencoding::encode(tag_name.trim());
    let windows_url = format!("{DOWNLOAD_BASE_URL}/{encoded_tag}/{WINDOWS_ASSET_NAME}");
    let android_url = format!("{DOWNLOAD_BASE_URL}/{encoded_tag}/{ANDROID_ASSET_NAME}");
    (windows_url, android_url)
}

pub fn build_release_url(tag_name: &str) -> String {
    let encoded_tag = urlencoding::encode(tag_name.trim());
    format!("{RELEASE_TAG_BASE_URL}/{encoded_tag}")
}

pub fn select_download_url(tag_name: &str, platform: &str) -> String {
    let (windows_url, android_url) = build_asset_urls(tag_name);
    match platform {
        "android" => android_url,
        "windows" => windows_url,
        _ => build_release_url(tag_name),
    }
}

/// Rejects any zip entry path that could escape the extraction root (zip-slip).
pub fn is_safe_zip_entry_name(name: &str) -> bool {
    if name.is_empty() || name.contains('\0') {
        return false;
    }
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') {
        return false;
    }
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    for component in normalized.split('/') {
        if component == ".." {
            return false;
        }
    }
    true
}

pub struct AppUpdateService {
    install_lock: Mutex<()>,
}

impl AppUpdateService {
    pub fn new() -> Self {
        Self {
            install_lock: Mutex::new(()),
        }
    }

    fn build_info(tag_name: &str, checked_at: i64, cached: bool) -> AppUpdateInfo {
        let current_version = env!("CARGO_PKG_VERSION").to_string();
        let latest_version = normalize_version_label(tag_name);
        let platform = detect_platform().to_string();
        let can_self_update = can_self_update_now();
        let update_available = is_newer_version(&current_version, tag_name);
        let download_url = select_download_url(tag_name, &platform);
        let release_url = build_release_url(tag_name);

        AppUpdateInfo {
            current_version,
            latest_version,
            tag_name: tag_name.trim().to_string(),
            update_available,
            platform,
            can_self_update,
            download_url,
            release_url,
            checked_at,
            cached,
        }
    }

    pub fn read_cached(&self, user_db: &UserDb, now_ms: i64) -> Option<AppUpdateInfo> {
        let checked_at = user_db
            .get_app_setting(CACHE_KEY_CHECKED_AT)?
            .trim()
            .parse::<i64>()
            .ok()?;
        if now_ms.saturating_sub(checked_at) > CACHE_TTL_MS {
            return None;
        }
        let raw_json = user_db.get_app_setting(CACHE_KEY_JSON)?;
        let cached: AppUpdateInfo = serde_json::from_str(&raw_json).ok()?;
        if cached.tag_name.trim().is_empty() {
            return None;
        }
        Some(Self::build_info(&cached.tag_name, checked_at, true))
    }

    pub async fn check_for_update(
        &self,
        client: &Client,
        user_db: &UserDb,
        force: bool,
    ) -> Result<AppUpdateInfo, String> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        if !force {
            if let Some(cached) = self.read_cached(user_db, now_ms) {
                return Ok(cached);
            }
        }

        let res = client
            .get(RELEASES_LATEST_URL)
            .header(ACCEPT, "application/json")
            .header(USER_AGENT, user_agent())
            .send()
            .await
            .map_err(|e| format!("Failed to check for updates: {e}"))?;

        if !res.status().is_success() {
            return Err(format!(
                "Update check failed with HTTP {}",
                res.status().as_u16()
            ));
        }

        let release: LatestReleaseResponse = res
            .json()
            .await
            .map_err(|e| format!("Failed to parse latest release response: {e}"))?;

        let tag_name = release.tag_name.trim().to_string();
        if tag_name.is_empty() || parse_semver(&tag_name).is_none() {
            return Err(format!("Unexpected release tag format: '{tag_name}'"));
        }

        let info = Self::build_info(&tag_name, now_ms, false);
        if let Ok(serialized) = serde_json::to_string(&info) {
            user_db.set_app_setting(CACHE_KEY_JSON, &serialized);
            user_db.set_app_setting(CACHE_KEY_CHECKED_AT, &now_ms.to_string());
        }

        Ok(info)
    }

    #[cfg(not(target_os = "windows"))]
    pub async fn install_windows_update(
        &self,
        _client: &Client,
        _user_db: &UserDb,
    ) -> Result<Value, InstallError> {
        Err(InstallError::BadRequest(
            "Self-update is only supported on portable Windows builds.".to_string(),
        ))
    }

    #[cfg(target_os = "windows")]
    pub async fn install_windows_update(
        &self,
        client: &Client,
        user_db: &UserDb,
    ) -> Result<Value, InstallError> {
        use std::fs::{self, File};
        use std::io::Write;
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;

        if !can_self_update_now() {
            return Err(InstallError::BadRequest(
                "Self-update is disabled when running from a Cargo target/ directory.".to_string(),
            ));
        }

        let _guard = self.install_lock.try_lock().map_err(|_| {
            InstallError::BadRequest("An app update is already in progress.".to_string())
        })?;

        let info = self
            .check_for_update(client, user_db, false)
            .await
            .map_err(InstallError::Failed)?;

        if !info.update_available {
            return Err(InstallError::BadRequest(
                "ArchiveReader is already up to date.".to_string(),
            ));
        }

        let exe_path = std::env::current_exe()
            .map_err(|e| InstallError::Failed(format!("Unable to resolve executable path: {e}")))?;
        let exe_dir = exe_path
            .parent()
            .ok_or_else(|| InstallError::Failed("Unable to resolve executable directory.".to_string()))?
            .to_path_buf();

        let (windows_zip_url, _) = build_asset_urls(&info.tag_name);
        let stage_dir = exe_dir.join("data").join("update-stage");
        let zip_path = stage_dir.join("update.zip");
        let extract_dir = stage_dir.join("extracted");

        if stage_dir.exists() {
            let _ = fs::remove_dir_all(&stage_dir);
        }
        fs::create_dir_all(&extract_dir)
            .map_err(|e| InstallError::Failed(format!("Failed to create update staging dir: {e}")))?;

        let mut res = match client
            .get(&windows_zip_url)
            .header(USER_AGENT, user_agent())
            .timeout(std::time::Duration::from_secs(180))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let _ = fs::remove_dir_all(&stage_dir);
                return Err(InstallError::Failed(format!(
                    "Failed to download update package: {e}"
                )));
            }
        };

        if !res.status().is_success() {
            let status = res.status().as_u16();
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(InstallError::Failed(format!(
                "Update download failed with HTTP {status}"
            )));
        }

        let mut zip_file = File::create(&zip_path)
            .map_err(|e| InstallError::Failed(format!("Failed to create staged zip file: {e}")))?;
        while let Some(chunk) = res
            .chunk()
            .await
            .map_err(|e| InstallError::Failed(format!("Error reading update download stream: {e}")))?
        {
            zip_file
                .write_all(&chunk)
                .map_err(|e| InstallError::Failed(format!("Failed to write update package: {e}")))?;
        }
        zip_file
            .flush()
            .map_err(|e| InstallError::Failed(format!("Failed to flush update package: {e}")))?;
        drop(zip_file);

        let zip_path_clone = zip_path.clone();
        let extract_dir_clone = extract_dir.clone();
        tokio::task::spawn_blocking(move || extract_zip_safely(&zip_path_clone, &extract_dir_clone))
            .await
            .map_err(|e| InstallError::Failed(format!("Extraction task failed: {e}")))?
            .map_err(InstallError::Failed)?;

        let extracted_exe = find_extracted_file(&extract_dir, "ArchiveReader.exe").ok_or_else(|| {
            InstallError::Failed("Downloaded archive does not contain ArchiveReader.exe.".to_string())
        })?;
        let exe_meta = fs::metadata(&extracted_exe)
            .map_err(|e| InstallError::Failed(format!("Unable to stat extracted ArchiveReader.exe: {e}")))?;
        if exe_meta.len() == 0 {
            return Err(InstallError::Failed(
                "Extracted ArchiveReader.exe is empty.".to_string(),
            ));
        }

        let extracted_loader = extracted_exe
            .parent()
            .map(|p| p.join("WebView2Loader.dll"))
            .filter(|p| p.is_file());

        let target_exe = exe_dir.join("ArchiveReader.exe");
        let target_loader = exe_dir.join("WebView2Loader.dll");
        let cmd_path = stage_dir.join("apply-update.cmd");

        let script = build_windows_updater_script(
            &extracted_exe,
            &target_exe,
            extracted_loader.as_deref(),
            &target_loader,
            &stage_dir,
        );

        fs::write(&cmd_path, script)
            .map_err(|e| InstallError::Failed(format!("Failed to write updater script: {e}")))?;

        Command::new("cmd.exe")
            .args(["/C", &cmd_path.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
            .map_err(|e| InstallError::Failed(format!("Failed to launch updater script: {e}")))?;

        Ok(json!({ "restarting": true }))
    }
}

#[cfg(target_os = "windows")]
fn extract_zip_safely(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    use std::fs::{self, File};
    use std::io;
    use zip::ZipArchive;

    let file = File::open(zip_path).map_err(|e| format!("Failed to open update zip: {e}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("Invalid update zip archive: {e}"))?;

    let canonical_dest = dest_dir
        .canonicalize()
        .map_err(|e| format!("Failed to canonicalize staging directory: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed to read zip entry #{i}: {e}"))?;
        let raw_name = entry.name().to_string();

        if !is_safe_zip_entry_name(&raw_name) {
            return Err(format!("Unsafe zip entry path rejected: '{raw_name}'"));
        }

        let rel_path = Path::new(&raw_name);
        let out_path = dest_dir.join(rel_path);

        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Failed to create directory '{}': {e}", out_path.display()))?;
            let canonical_out = out_path
                .canonicalize()
                .map_err(|e| format!("Failed to validate extracted dir: {e}"))?;
            if !canonical_out.starts_with(&canonical_dest) {
                return Err(format!("Unsafe zip directory path rejected: '{raw_name}'"));
            }
            continue;
        }

        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create parent dir '{}': {e}", parent.display()))?;
            let canonical_parent = parent
                .canonicalize()
                .map_err(|e| format!("Failed to validate extracted parent dir: {e}"))?;
            if !canonical_parent.starts_with(&canonical_dest) {
                return Err(format!("Unsafe zip entry parent rejected: '{raw_name}'"));
            }
        }

        let mut out_file = File::create(&out_path)
            .map_err(|e| format!("Failed to create file '{}': {e}", out_path.display()))?;
        io::copy(&mut entry, &mut out_file)
            .map_err(|e| format!("Failed to extract '{}': {e}", raw_name))?;
    }

    Ok(())
}

#[cfg(target_os = "windows")]
fn find_extracted_file(root: &Path, filename: &str) -> Option<std::path::PathBuf> {
    let direct = root.join(filename);
    if direct.is_file() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let nested = p.join(filename);
            if nested.is_file() {
                return Some(nested);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn escape_batch_value(value: &str) -> String {
    value
        .replace('\r', "")
        .replace('\n', "")
        .replace('"', "")
        .replace('%', "%%")
}

#[cfg(target_os = "windows")]
fn build_windows_updater_script(
    extracted_exe: &Path,
    target_exe: &Path,
    extracted_loader: Option<&Path>,
    target_loader: &Path,
    stage_dir: &Path,
) -> String {
    let src_exe = escape_batch_value(&extracted_exe.to_string_lossy());
    let dst_exe = escape_batch_value(&target_exe.to_string_lossy());
    let stage = escape_batch_value(&stage_dir.to_string_lossy());

    let loader_line = if let Some(loader) = extracted_loader {
        format!(
            "copy /Y \"{}\" \"{}\" >nul 2>&1\r\n",
            escape_batch_value(&loader.to_string_lossy()),
            escape_batch_value(&target_loader.to_string_lossy())
        )
    } else {
        String::new()
    };

    format!(
        "@echo off\r\n\
setlocal\r\n\
set \"SRC_EXE={src_exe}\"\r\n\
set \"DST_EXE={dst_exe}\"\r\n\
set \"STAGE_DIR={stage}\"\r\n\
set /a TRIES=0\r\n\
:WAIT_LOOP\r\n\
ping -n 2 127.0.0.1 >nul\r\n\
copy /Y \"%SRC_EXE%\" \"%DST_EXE%\" >nul 2>&1\r\n\
if %ERRORLEVEL% EQU 0 goto COPIED\r\n\
set /a TRIES+=1\r\n\
if %TRIES% LSS 30 goto WAIT_LOOP\r\n\
goto CLEANUP\r\n\
:COPIED\r\n\
{loader_line}\
start \"\" \"%DST_EXE%\"\r\n\
:CLEANUP\r\n\
start /b \"\" cmd.exe /c \"ping -n 2 127.0.0.1 >nul & rmdir /s /q \"%STAGE_DIR%\"\"\r\n\
exit /b 0\r\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(parse_semver("1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver("V0.10.2"), Some((0, 10, 2)));
        assert_eq!(parse_semver("v1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse_semver("1.2.3+build.42"), Some((1, 2, 3)));
        assert_eq!(parse_semver("invalid"), None);
        assert_eq!(parse_semver("1.2"), None);
        assert_eq!(parse_semver("1.2.3.4"), None);

        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.9", "v0.2.0"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("1.2.3", "v1.2.3"));
        assert!(!is_newer_version("1.2.4", "v1.2.3"));
        assert!(!is_newer_version("1.2.3", "not-a-tag"));
    }

    #[test]
    fn platform_asset_urls_are_well_formed() {
        let (win, android) = build_asset_urls("v1.2.3");
        assert_eq!(
            win,
            "https://github.com/ouroborosity/ArchiveReader/releases/download/v1.2.3/ArchiveReader-windows-x64-portable.zip"
        );
        assert_eq!(
            android,
            "https://github.com/ouroborosity/ArchiveReader/releases/download/v1.2.3/ArchiveReader-android-arm64.apk"
        );
        assert_eq!(select_download_url("v1.2.3", "windows"), win);
        assert_eq!(select_download_url("v1.2.3", "android"), android);
        assert_eq!(
            select_download_url("v1.2.3", "other"),
            "https://github.com/ouroborosity/ArchiveReader/releases/tag/v1.2.3"
        );
    }

    #[test]
    fn zip_slip_path_safety_rejects_traversal_and_absolute_paths() {
        assert!(is_safe_zip_entry_name("ArchiveReader.exe"));
        assert!(is_safe_zip_entry_name("ArchiveReader/ArchiveReader.exe"));
        assert!(is_safe_zip_entry_name("subdir/WebView2Loader.dll"));

        assert!(!is_safe_zip_entry_name(""));
        assert!(!is_safe_zip_entry_name("../ArchiveReader.exe"));
        assert!(!is_safe_zip_entry_name("..\\ArchiveReader.exe"));
        assert!(!is_safe_zip_entry_name("sub/../../evil.exe"));
        assert!(!is_safe_zip_entry_name("sub\\..\\..\\evil.exe"));
        assert!(!is_safe_zip_entry_name("/etc/passwd"));
        assert!(!is_safe_zip_entry_name("\\Windows\\System32\\cmd.exe"));
        assert!(!is_safe_zip_entry_name("C:\\Windows\\evil.exe"));
        assert!(!is_safe_zip_entry_name("C:/Windows/evil.exe"));
        assert!(!is_safe_zip_entry_name("foo\0bar"));
    }

    #[test]
    fn cargo_target_detection() {
        let temp_root = std::env::temp_dir().join(format!(
            "ar_target_detect_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let fake_exe = temp_root.join("target").join("debug").join("ArchiveReader.exe");
        std::fs::create_dir_all(fake_exe.parent().unwrap()).unwrap();
        std::fs::write(temp_root.join("Cargo.toml"), "[package]\nname='test'\n").unwrap();

        assert!(is_running_in_cargo_target(&fake_exe));

        let portable_exe = temp_root.join("portable").join("ArchiveReader.exe");
        std::fs::create_dir_all(portable_exe.parent().unwrap()).unwrap();
        assert!(!is_running_in_cargo_target(&portable_exe));

        let _ = std::fs::remove_dir_all(&temp_root);
    }
}
