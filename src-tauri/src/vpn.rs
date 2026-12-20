//! The system VPN session on Android: the core serves the local proxy ports and this module keeps a VPN interface open so Android reports the session.

#[cfg(target_os = "android")]
use serde::{Deserialize, Serialize};
#[cfg(target_os = "android")]
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
#[cfg(target_os = "android")]
use tauri::{AppHandle, Manager, Runtime};

/// The descriptor the service hands over for the bridge to read.
#[cfg(target_os = "android")]
#[derive(Deserialize)]
struct Interface {
    fd: i32,
}

/// Handle to the Kotlin plugin that owns the service and its consent dialog.
#[cfg(target_os = "android")]
pub struct Vpn<R: Runtime>(PluginHandle<R>);

#[cfg(target_os = "android")]
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("rumu-vpn")
        .setup(|app, api| {
            // Send the bridge's `log` output to logcat, so a failed session explains itself on the device.
            android_logger::init_once(
                android_logger::Config::default()
                    .with_max_level(log::LevelFilter::Info)
                    .with_tag("RumuRule"),
            );
            let handle = api.register_android_plugin("slop.rumurule", "VpnPlugin")?;
            app.manage(Vpn(handle));
            Ok(())
        })
        .build()
}

// Without root, apps that look for a VPN interface still find one; hiding it would need root.
/// Opens the interface, asking for consent on first use; returns a duplicate of the descriptor, which the caller owns and the bridge closes.
#[cfg(target_os = "android")]
pub fn start(app: &AppHandle) -> Result<i32, String> {
    app.state::<Vpn<tauri::Wry>>()
        .0
        .run_mobile_plugin::<Interface>("start", ())
        .map(|interface| interface.fd)
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "android")]
pub fn stop(app: &AppHandle) {
    match app
        .state::<Vpn<tauri::Wry>>()
        .0
        .run_mobile_plugin::<serde_json::Value>("stop", ())
    {
        Ok(_) => log::info!("[vpn] stop requested"),
        Err(error) => log::error!("[vpn] stop failed: {error}"),
    }
}

/// Accent and night mode read from the Android theme.
#[cfg(target_os = "android")]
#[derive(Deserialize)]
pub struct AndroidTheme {
    pub accent: String,
    pub dark: bool,
}

#[cfg(target_os = "android")]
#[derive(Serialize)]
struct OpenArgs<'a> {
    url: &'a str,
}

#[cfg(target_os = "android")]
#[derive(Deserialize, Default)]
pub struct DeviceInfo {
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub release: String,
    #[serde(default)]
    pub sdk: u32,
}

#[cfg(target_os = "android")]
pub fn device(app: &AppHandle) -> Result<DeviceInfo, String> {
    app.state::<Vpn<tauri::Wry>>()
        .0
        .run_mobile_plugin::<DeviceInfo>("device", ())
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "android")]
#[derive(Serialize)]
struct BarsArgs {
    dark: bool,
}

#[cfg(target_os = "android")]
pub fn bars(app: &AppHandle, dark: bool) -> Result<(), String> {
    app.state::<Vpn<tauri::Wry>>()
        .0
        .run_mobile_plugin::<serde_json::Value>("bars", BarsArgs { dark })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "android")]
pub fn open(app: &AppHandle, url: &str) -> Result<(), String> {
    app.state::<Vpn<tauri::Wry>>()
        .0
        .run_mobile_plugin::<serde_json::Value>("open", OpenArgs { url })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "android")]
#[derive(Serialize)]
struct InstallArgs<'a> {
    path: &'a str,
}

#[cfg(target_os = "android")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallOutcome {
    #[serde(default)]
    needs_permission: bool,
}

/// Open the system package installer for a verified update; true means the user must allow unknown app sources first.
#[cfg(target_os = "android")]
pub fn install_update(app: &AppHandle, path: &str) -> Result<bool, String> {
    app.state::<Vpn<tauri::Wry>>()
        .0
        .run_mobile_plugin::<InstallOutcome>("install", InstallArgs { path })
        .map(|outcome| outcome.needs_permission)
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "android")]
pub fn theme(app: &AppHandle) -> Result<AndroidTheme, String> {
    app.state::<Vpn<tauri::Wry>>()
        .0
        .run_mobile_plugin::<AndroidTheme>("theme", ())
        .map_err(|error| error.to_string())
}

/// Launchable apps the per-app filter can list on this phone.
#[cfg(target_os = "android")]
#[derive(Deserialize)]
struct AppList {
    apps: Vec<crate::commands::apps::AppEntry>,
}

#[cfg(target_os = "android")]
pub fn apps(app: &AppHandle) -> Result<Vec<crate::commands::apps::AppEntry>, String> {
    app.state::<Vpn<tauri::Wry>>()
        .0
        .run_mobile_plugin::<AppList>("apps", ())
        .map(|list| list.apps)
        .map_err(|error| error.to_string())
}

/// Other platforms tunnel through the helper and own no VPN interface.
#[cfg(not(target_os = "android"))]
#[allow(dead_code)]
pub fn start(_app: &tauri::AppHandle) -> Result<i32, String> {
    Err("the system VPN interface exists on Android only".into())
}

#[cfg(not(target_os = "android"))]
pub fn stop(_app: &tauri::AppHandle) {}
