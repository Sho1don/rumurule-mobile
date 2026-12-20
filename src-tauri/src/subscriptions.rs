//! Automatic subscription refresh: on launch and on a schedule, even while the window is destroyed to the tray.

use std::{thread, time::Duration};

use tauri::{AppHandle, Manager};

use crate::commands::profiles::refresh_all;
use crate::commands::settings::SettingsStore;

/// Give the webview time to subscribe to the update event before the launch refresh finishes.
const INITIAL_DELAY: Duration = Duration::from_millis(1500);
const INTERVAL: Duration = Duration::from_secs(30 * 60);

pub fn spawn(app: AppHandle) {
    thread::spawn(move || {
        thread::sleep(INITIAL_DELAY);
        loop {
            if app.state::<SettingsStore>().snapshot().auto_refresh {
                let _ = tauri::async_runtime::block_on(refresh_all(&app));
            }
            thread::sleep(INTERVAL);
        }
    });
}
