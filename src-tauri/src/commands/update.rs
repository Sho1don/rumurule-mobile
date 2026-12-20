//! The latest published release, so the app can offer an update instead of waiting for a store.

use std::{
    cmp::Ordering,
    fs,
    io::Write,
    path::PathBuf,
    time::Duration,
};

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};
use url::Url;

/// Progress event emitted while a release APK is downloading.
pub const PROGRESS_EVENT: &str = "update-progress";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub apk_url: Option<String>,
    pub sha256_url: Option<String>,
}

/// Each platform has its own repository and its own release list.
fn releases_url() -> &'static str {
    if cfg!(target_os = "android") {
        "https://api.github.com/repos/Sho1don/rumurule-mobile/releases"
    } else {
        "https://api.github.com/repos/Sho1don/rumurule/releases"
    }
}

#[tauri::command]
pub async fn update_check(app: tauri::AppHandle) -> Option<UpdateInfo> {
    let current = app.package_info().version.to_string();
    let releases: serde_json::Value = reqwest::Client::builder()
        .user_agent("RumuRule")
        .timeout(std::time::Duration::from_secs(6))
        .build()
        .ok()?
        .get(releases_url())
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;

    let release = pick_release(&releases)?;
    let version = release.get("tag_name")?.as_str()?.trim_start_matches('v');
    if !is_newer(version, &current) {
        return None;
    }

    let (apk_url, sha256_url) = if cfg!(target_os = "android") {
        release_assets(release)
    } else {
        // Linux packages differ per distribution: the release page is the safe target.
        (None, None)
    };

    Some(UpdateInfo {
        version: version.to_string(),
        url: release.get("html_url")?.as_str()?.to_string(),
        apk_url,
        sha256_url,
    })
}

fn asset_url(asset: &serde_json::Value) -> Option<String> {
    asset
        .get("browser_download_url")
        .and_then(|value| value.as_str())
        .map(str::to_string)
}

/// Android update needs the APK and the checksum list next to it.
fn release_assets(release: &serde_json::Value) -> (Option<String>, Option<String>) {
    let Some(assets) = release.get("assets").and_then(|value| value.as_array()) else {
        return (None, None);
    };
    let apk_url = assets
        .iter()
        .find(|asset| {
            asset
                .get("name")
                .and_then(|value| value.as_str())
                .is_some_and(|name| name.ends_with(".apk"))
        })
        .and_then(asset_url);
    let sha256_url = assets
        .iter()
        .find(|asset| {
            asset
                .get("name")
                .and_then(|value| value.as_str())
                .is_some_and(|name| {
                    let lower = name.to_ascii_lowercase();
                    name == "SHA256SUMS" || lower.ends_with(".sha256") || lower == "sha256sums"
                })
        })
        .and_then(asset_url);
    (apk_url, sha256_url)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateProgress {
    version: String,
    downloaded: u64,
    total: Option<u64>,
    percent: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadedUpdate {
    pub path: String,
    pub file_name: String,
    pub size: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallOutcome {
    pub needs_permission: bool,
}

fn update_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("cannot resolve cache dir: {error}"))?
        .join("updates");
    fs::create_dir_all(&dir).map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    #[cfg(unix)]
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("cannot protect {}: {error}", dir.display()))?;
    Ok(dir)
}

fn update_file_name(url: &str, version: &str) -> String {
    let from_url = Url::parse(url).ok().and_then(|parsed| {
        parsed.path_segments().and_then(|mut segments| {
            segments.next_back().and_then(|name| {
                (name.ends_with(".apk")
                    && !name.starts_with('.')
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')))
                .then(|| name.to_string())
            })
        })
    });
    from_url.unwrap_or_else(|| {
        let safe: String = version
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            .collect();
        format!(
            "rumurule-mobile-{}.apk",
            if safe.is_empty() { "update" } else { &safe }
        )
    })
}

/// Match the release checksum list line for this APK.
fn parse_checksum(body: &str, file_name: &str) -> Option<String> {
    let mut fallback = None;
    for line in body.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let name = parts.next().unwrap_or("").trim_start_matches('*');
        let hash = hash.to_ascii_lowercase();
        if name == file_name || name.rsplit('/').next() == Some(file_name) {
            return Some(hash);
        }
        if name.is_empty() && fallback.is_none() {
            fallback = Some(hash);
        }
    }
    fallback
}

async fn expected_checksum(
    client: &reqwest::Client,
    url: &str,
    file_name: &str,
) -> Result<String, String> {
    let body = client
        .get(url)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|error| format!("cannot fetch checksum: {error}"))?
        .error_for_status()
        .map_err(|error| format!("checksum request failed: {error}"))?
        .text()
        .await
        .map_err(|error| format!("cannot read checksum: {error}"))?;
    parse_checksum(&body, file_name)
        .ok_or_else(|| "release checksum does not cover this update".to_string())
}

fn emit_progress(app: &AppHandle, version: &str, downloaded: u64, total: Option<u64>) {
    let percent = total.filter(|total| *total > 0).map(|total| {
        (downloaded as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
    });
    let _ = app.emit(
        PROGRESS_EVENT,
        UpdateProgress {
            version: version.to_string(),
            downloaded,
            total,
            percent,
        },
    );
}

/// Download and verify a newer APK into the app cache, ready for the system installer.
#[tauri::command]
pub async fn update_download(
    app: AppHandle,
    url: String,
    checksum: String,
    version: String,
) -> Result<DownloadedUpdate, String> {
    let client = reqwest::Client::builder()
        .user_agent("RumuRule")
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|error| format!("cannot create download client: {error}"))?;
    let file_name = update_file_name(&url, &version);
    let expected = expected_checksum(&client, &checksum, &file_name).await?;
    let mut response = client
        .get(&url)
        .send()
        .await
        .map_err(|error| format!("cannot download update: {error}"))?
        .error_for_status()
        .map_err(|error| format!("download failed: {error}"))?;
    let total = response.content_length();
    let dir = update_dir(&app)?;
    let path = dir.join(&file_name);
    let part = dir.join(format!("{file_name}.part"));
    let _ = fs::remove_file(&part);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options
        .open(&part)
        .map_err(|error| format!("cannot create {}: {error}", part.display()))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;
    let mut last_emit = 0u64;
    let result: Result<(), String> = async {
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| format!("download interrupted: {error}"))?
        {
            file.write_all(&chunk)
                .map_err(|error| format!("cannot write update: {error}"))?;
            hasher.update(&chunk);
            downloaded += chunk.len() as u64;
            if total == Some(downloaded) || downloaded - last_emit >= 256 * 1024 {
                last_emit = downloaded;
                emit_progress(&app, &version, downloaded, total);
            }
        }
        file.sync_all()
            .map_err(|error| format!("cannot save update: {error}"))?;
        Ok(())
    }
    .await;
    if let Err(error) = result {
        let _ = fs::remove_file(&part);
        return Err(error);
    }
    drop(file);
    let actual = format!("{:x}", hasher.finalize());
    if actual != expected {
        let _ = fs::remove_file(&part);
        return Err("downloaded file checksum does not match the release".into());
    }
    if path.exists() {
        fs::remove_file(&path)
            .map_err(|error| format!("cannot replace {}: {error}", path.display()))?;
    }
    fs::rename(&part, &path)
        .map_err(|error| format!("cannot finish update: {error}"))?;
    emit_progress(&app, &version, downloaded, total.or(Some(downloaded)));
    Ok(DownloadedUpdate {
        path: path.to_string_lossy().into_owned(),
        file_name,
        size: downloaded,
    })
}

/// Hand a verified update in the app cache to the Android package installer.
#[tauri::command]
pub async fn update_install(app: AppHandle, path: String) -> Result<InstallOutcome, String> {
    let dir = update_dir(&app)?;
    let candidate = PathBuf::from(&path)
        .canonicalize()
        .map_err(|error| format!("update file is missing: {error}"))?;
    let dir = dir
        .canonicalize()
        .map_err(|error| format!("cannot resolve update dir: {error}"))?;
    if !candidate.starts_with(&dir)
        || candidate.extension().and_then(|ext| ext.to_str()) != Some("apk")
    {
        return Err("invalid update file".into());
    }
    #[cfg(target_os = "android")]
    {
        let path = candidate.to_string_lossy().into_owned();
        crate::vpn::install_update(&app, &path).map(|needs_permission| InstallOutcome { needs_permission })
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, candidate, dir);
        Err("in-app installation is available on Android only".into())
    }
}

/// Newest first; drafts and pre-releases are skipped so only stable releases
/// are offered. A pre-release build still sees the next stable release.
fn pick_release(releases: &serde_json::Value) -> Option<&serde_json::Value> {
    releases.as_array()?.iter().find(|release| {
        release.get("draft").and_then(|draft| draft.as_bool()) != Some(true)
            && release.get("prerelease").and_then(|pre| pre.as_bool()) != Some(true)
            && release
                .get("tag_name")
                .and_then(|tag| tag.as_str())
                .is_none_or(|tag| !is_prerelease(tag))
    })
}

fn is_prerelease(tag: &str) -> bool {
    let without_build = tag.trim_start_matches('v').split('+').next().unwrap_or("");
    without_build.contains('-')
}

#[derive(Debug, PartialEq, Eq)]
struct Version<'a> {
    core: [u64; 3],
    pre: Option<Vec<&'a str>>,
}

fn parse_version(text: &str) -> Version<'_> {
    let text = text.trim().trim_start_matches('v');
    let without_build = text.split('+').next().unwrap_or("");
    let (core, pre) = match without_build.split_once('-') {
        Some((core, pre)) if !pre.is_empty() => (core, Some(pre.split('.').collect())),
        Some((core, _)) => (core, None),
        None => (without_build, None),
    };
    let mut parts = core.split('.').map(|part| part.parse::<u64>().unwrap_or(0));
    Version {
        core: [
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        ],
        pre,
    }
}

fn compare_identifier(latest: &str, current: &str) -> Ordering {
    match (latest.parse::<u64>(), current.parse::<u64>()) {
        (Ok(latest), Ok(current)) => latest.cmp(&current),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => latest.cmp(current),
    }
}

fn compare_prerelease(latest: &[&str], current: &[&str]) -> Ordering {
    for (new, old) in latest.iter().zip(current) {
        let ordering = compare_identifier(new, old);
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    latest.len().cmp(&current.len())
}

fn is_newer(latest: &str, current: &str) -> bool {
    let latest = parse_version(latest);
    let current = parse_version(current);
    if latest.core != current.core {
        return latest.core > current.core;
    }
    match (latest.pre.as_deref(), current.pre.as_deref()) {
        (None, None) | (Some(_), None) => false,
        (None, Some(_)) => true,
        (Some(new), Some(old)) => compare_prerelease(new, old) == Ordering::Greater,
    }
}

#[cfg(test)]
mod tests {
    use super::{is_newer, parse_checksum, pick_release, release_assets, update_file_name};

    const HASH: &str = "e95b417b1b096de916805a07325b6261cfed8465969f317f235a32d6a3f665e7";

    #[test]
    fn checksum_matches_the_apk_name() {
        let body = format!("{HASH}  rumurule-mobile-1.0.2.apk\n");
        assert_eq!(
            parse_checksum(&body, "rumurule-mobile-1.0.2.apk").as_deref(),
            Some(HASH)
        );
        assert_eq!(
            parse_checksum(&body, "rumurule-mobile-1.0.3.apk"),
            None
        );
    }

    #[test]
    fn checksum_accepts_binary_marker_and_other_name() {
        let body = format!("{} *other.apk\n", HASH.to_ascii_uppercase());
        assert_eq!(parse_checksum(&body, "other.apk").as_deref(), Some(HASH));
    }

    #[test]
    fn update_file_name_stays_in_the_cache() {
        assert_eq!(
            update_file_name(
                "https://example.com/releases/rumurule-mobile-1.0.2.apk?download=1",
                "1.0.2"
            ),
            "rumurule-mobile-1.0.2.apk"
        );
        assert_eq!(
            update_file_name("https://example.com/download?id=1", "1.0.2"),
            "rumurule-mobile-1.0.2.apk"
        );
        assert_eq!(
            update_file_name("https://example.com/../evil.apk", "../evil"),
            "evil.apk"
        );
        assert_eq!(
            update_file_name("https://example.com/download?id=1", "../evil"),
            "rumurule-mobile-..evil.apk"
        );
    }

    #[test]
    fn release_assets_find_apk_and_checksum() {
        let release = serde_json::json!({
            "assets": [
                { "name": "SHA256SUMS", "browser_download_url": "https://example.com/SHA256SUMS" },
                { "name": "rumurule-mobile-1.0.2.apk", "browser_download_url": "https://example.com/app.apk" }
            ]
        });
        let (apk, sum) = release_assets(&release);
        assert_eq!(apk.as_deref(), Some("https://example.com/app.apk"));
        assert_eq!(sum.as_deref(), Some("https://example.com/SHA256SUMS"));
        let (apk, sum) = release_assets(&serde_json::json!({ "assets": [] }));
        assert!(apk.is_none() && sum.is_none());
    }

    #[test]
    fn newer_patch_wins() {
        assert!(is_newer("v1.0.1", "1.0.0"));
    }

    #[test]
    fn minor_beats_patch() {
        assert!(is_newer("1.1", "1.0.9"));
    }

    #[test]
    fn same_version_is_not_newer() {
        assert!(!is_newer("v1.0", "1.0.0"));
    }

    #[test]
    fn older_is_not_newer() {
        assert!(!is_newer("0.9.4", "1.0.0"));
    }

    #[test]
    fn a_bigger_patch_does_not_beat_a_bigger_minor() {
        assert!(!is_newer("1.0.9", "1.1.0"));
    }

    #[test]
    fn suffix_is_not_newer_than_the_release() {
        assert!(!is_newer("1.0.0-beta.1", "1.0.0"));
        assert!(is_newer("1.0.0", "1.0.0-beta.1"));
    }

    #[test]
    fn pre_release_updates_to_the_final_release() {
        assert!(is_newer("v1.0.1", "1.0.1-pre"));
        assert!(!is_newer("1.0.1-pre", "1.0.1"));
    }

    #[test]
    fn pre_release_identifiers_follow_semver() {
        assert!(is_newer("1.0.1-pre.2", "1.0.1-pre"));
        assert!(!is_newer("1.0.1-pre", "1.0.1-pre.2"));
        assert!(is_newer("1.0.1-pre.10", "1.0.1-pre.2"));
        assert!(!is_newer("1.0.1-pre.2", "1.0.1-pre.rc"));
        assert!(is_newer("1.0.1-pre.rc", "1.0.1-pre.2"));
        assert!(is_newer("1.0.1-rc", "1.0.1-pre"));
    }

    #[test]
    fn build_metadata_is_ignored() {
        assert!(!is_newer("1.0.1+build.7", "1.0.1"));
    }

    #[test]
    fn drafts_are_skipped() {
        let releases = serde_json::json!([
            { "tag_name": "v2.0.0", "draft": true, "prerelease": false },
            { "tag_name": "v1.5.0", "draft": false, "prerelease": false }
        ]);
        assert_eq!(pick_release(&releases).unwrap()["tag_name"], "v1.5.0");
    }

    #[test]
    fn pre_releases_are_skipped() {
        let releases = serde_json::json!([
            { "tag_name": "v1.0.1-pre", "draft": false, "prerelease": true },
            { "tag_name": "v1.0.0", "draft": false, "prerelease": false }
        ]);
        assert_eq!(pick_release(&releases).unwrap()["tag_name"], "v1.0.0");

        let unflagged = serde_json::json!([
            { "tag_name": "v1.0.1-pre", "draft": false, "prerelease": false },
            { "tag_name": "v1.0.0", "draft": false, "prerelease": false }
        ]);
        assert_eq!(pick_release(&unflagged).unwrap()["tag_name"], "v1.0.0");
    }

    #[test]
    fn empty_list_has_no_release() {
        assert!(pick_release(&serde_json::json!([])).is_none());
    }
}
