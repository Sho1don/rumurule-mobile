//! The tile has no webview, so the window leaves it a self-contained config in the app data directory; everything else is native.

#[cfg(target_os = "android")]
use std::fs;

use serde::Serialize;
use tauri::{AppHandle, State};

#[cfg(target_os = "android")]
use tauri::Manager;

#[cfg(target_os = "android")]
use rumurule_core::config::{HTTP_PORT, SOCKS_PORT};

use crate::commands::profiles::Profiles;
#[cfg(target_os = "android")]
use crate::commands::profiles::config_for;
use crate::commands::settings::SettingsStore;
use crate::xray::Status;

/// The tile session in the same shape the window uses for its own.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TileStatus {
    #[serde(flatten)]
    pub status: Status,
    pub id: Option<String>,
    pub name: Option<String>,
}

/// Write (or remove) the profile the tile connects to.
#[tauri::command]
pub fn tile_prepare(
    app: AppHandle,
    profiles: State<'_, Profiles>,
    settings: State<'_, SettingsStore>,
    id: Option<String>,
) -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, profiles, settings, id);
        Ok(())
    }

    #[cfg(target_os = "android")]
    {
        let dir = app
            .path()
            .app_local_data_dir()
            .map_err(|error| format!("cannot resolve the data directory: {error}"))?;
        let path = dir.join(crate::headless::TILE_FILE);

        let Some(id) = id else {
            let _ = fs::remove_file(path);
            return Ok(());
        };

        let entry = profiles
            .entry(&id)
            .ok_or_else(|| format!("unknown profile {id}"))?;
        let snapshot = settings.snapshot();
        let config = config_for(&entry, &snapshot)?;
        // No proxy settings on the tile: local proxy config, FakeDNS removed.
        let config = rumurule_core::config::proxy_config(&config);
        let name = if entry.profile.name.trim().is_empty() {
            entry.profile.server.clone()
        } else {
            entry.profile.name.clone()
        };

        fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let body = serde_json::json!({
            "id": entry.id,
            "name": name,
            "config": config,
        });
        let body = serde_json::to_vec_pretty(&body).map_err(|error| error.to_string())?;
        fs::write(path, body).map_err(|error| error.to_string())
    }
}

/// The tile-owned session, if one is running.
#[tauri::command]
pub fn tile_status() -> Option<TileStatus> {
    #[cfg(not(target_os = "android"))]
    {
        None
    }

    #[cfg(target_os = "android")]
    {
        let headless = crate::headless::status();
        if !headless.running {
            return None;
        }
        Some(TileStatus {
            status: Status {
                running: true,
                pid: headless.pid,
                socks_port: SOCKS_PORT,
                http_port: HTTP_PORT,
                binary: None,
                mode: "proxy".into(),
                interface: None,
                since: headless.since,
            },
            id: headless.id,
            name: headless.name,
        })
    }
}
