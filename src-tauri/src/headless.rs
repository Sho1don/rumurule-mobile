//! A session started from the Quick Settings tile: reads the config the UI left, starts the core and hands the interface to the same bridge, so the window can adopt it later.

use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::Path,
    process::{Child, Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tauri::Manager;

/// Written by the UI whenever the target server changes.
pub(crate) const TILE_FILE: &str = "tile.json";
/// Separate from the window's config file, so the two never overwrite each other.
const CONFIG_FILE: &str = "xray-tile.json";

#[derive(Deserialize)]
struct Tile {
    id: String,
    name: String,
    config: serde_json::Value,
}

struct Session {
    child: Child,
    since: u64,
    id: String,
    name: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeadlessStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub since: Option<u64>,
    pub id: Option<String>,
    pub name: Option<String>,
}

#[derive(Serialize)]
struct Reply {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<HeadlessStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl Reply {
    fn ok(status: HeadlessStatus) -> Self {
        Self {
            ok: true,
            status: Some(status),
            id: None,
            name: None,
            error: None,
        }
    }

    fn error(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            status: None,
            id: None,
            name: None,
            error: Some(message.into()),
        }
    }
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
/// The Tauri handle, present while the window's runtime is alive.
static APP: Mutex<Option<tauri::AppHandle>> = Mutex::new(None);

/// Remember the window's handle so the tile can stop a window-owned session.
pub fn set_app(app: tauri::AppHandle) {
    if let Ok(mut slot) = APP.lock() {
        *slot = Some(app);
    }
}

/// Stop a window-owned session, leaving the interface to the service; possible only while the Tauri runtime is alive, so a tile with no handle opens the app instead.
pub fn stop_window() -> bool {
    log::info!("tile: stopping the window session");
    let app = match APP.lock() {
        Ok(slot) => slot.clone(),
        Err(_) => None,
    };
    let Some(app) = app else {
        log::warn!("tile: no window handle");
        return false;
    };
    stop();
    crate::bridge::stop();
    if let Some(xray) = app.try_state::<crate::xray::XrayManager>() {
        let _ = xray.stop();
    }
    true
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

fn read_tile(files: &Path) -> Result<Tile, String> {
    let path = files.join(TILE_FILE);
    let body = fs::read_to_string(&path)
        .map_err(|_| "open RumuRule and select a server first".to_string())?;
    serde_json::from_str(&body).map_err(|error| format!("tile config: {error}"))
}

/// Forward output without flooding logcat: a long tunnel writes a line per request.
fn stream<R: Read + Send + 'static>(reader: R) {
    thread::spawn(move || {
        for line in BufReader::new(reader).lines().map_while(Result::ok) {
            log::debug!("xray: {line}");
        }
    });
}

fn stop_locked(slot: &mut Option<Session>) {
    if let Some(mut session) = slot.take() {
        crate::bridge::stop();
        let _ = session.child.kill();
        let _ = session.child.wait();
    }
}

/// Stop the headless session; the caller closes the interface.
pub fn stop() {
    if let Ok(mut slot) = SESSION.lock() {
        stop_locked(&mut slot);
    }
}

/// Start the prepared tile profile; the descriptor is duplicated by the service and becomes the bridge's, and a failure before the bridge starts closes it.
pub fn start(files: &Path, libs: &Path, fd: i32) -> Result<HeadlessStatus, String> {
    stop();

    // A window-owned session has its own bridge and core; let it end rather than start a second Xray on the same ports.
    for _ in 0..25 {
        if !crate::bridge::alive() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    if crate::bridge::alive() {
        unsafe { libc::close(fd) };
        return Err("disconnect the session in RumuRule first".into());
    }

    let tile = match read_tile(files) {
        Ok(tile) => tile,
        Err(error) => {
            unsafe { libc::close(fd) };
            return Err(error);
        }
    };

    let binary = libs.join("libxray.so");
    if !binary.is_file() {
        unsafe { libc::close(fd) };
        return Err("the bundled core was not found".into());
    }

    let assets = files.join("xray");
    if !assets.join("geosite.dat").is_file() {
        unsafe { libc::close(fd) };
        return Err("open RumuRule once to prepare the core data".into());
    }

    let config_path = files.join(CONFIG_FILE);
    let body = match serde_json::to_vec_pretty(&tile.config) {
        Ok(body) => body,
        Err(error) => {
            unsafe { libc::close(fd) };
            return Err(format!("tile config: {error}"));
        }
    };
    if let Err(error) = fs::write(&config_path, body) {
        unsafe { libc::close(fd) };
        return Err(format!("cannot write the tile config: {error}"));
    }

    log::info!("tile: starting {} ({})", tile.name, tile.id);
    let mut child = match Command::new(&binary)
        .arg("run")
        .arg("-c")
        .arg(&config_path)
        .env("XRAY_LOCATION_ASSET", &assets)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            unsafe { libc::close(fd) };
            return Err(format!("cannot start the core: {error}"));
        }
    };

    if let Some(stdout) = child.stdout.take() {
        stream(stdout);
    }
    if let Some(stderr) = child.stderr.take() {
        stream(stderr);
    }

    // A config error or port conflict shows up here, before the interface routes traffic into a dead bridge.
    for _ in 0..10 {
        thread::sleep(Duration::from_millis(80));
        if let Ok(Some(code)) = child.try_wait() {
            unsafe { libc::close(fd) };
            return Err(format!("the core exited immediately ({code})"));
        }
    }

    if let Err(error) = crate::bridge::start_headless(fd, crate::bridge::MTU) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }

    let status = HeadlessStatus {
        running: true,
        pid: Some(child.id()),
        since: Some(now_millis()),
        id: Some(tile.id.clone()),
        name: Some(tile.name.clone()),
    };
    if let Ok(mut slot) = SESSION.lock() {
        *slot = Some(Session {
            child,
            since: status.since.unwrap_or_default(),
            id: tile.id,
            name: tile.name,
        });
    }
    Ok(status)
}

/// Current headless state; a dead core or bridge closes the session.
pub fn status() -> HeadlessStatus {
    let mut slot = match SESSION.lock() {
        Ok(slot) => slot,
        Err(_) => {
            return HeadlessStatus {
                running: false,
                pid: None,
                since: None,
                id: None,
                name: None,
            };
        }
    };

    let dead = match slot.as_mut() {
        None => true,
        Some(session) => match session.child.try_wait() {
            Ok(Some(_)) | Err(_) => true,
            Ok(None) => !crate::bridge::alive(),
        },
    };
    if dead {
        stop_locked(&mut slot);
        return HeadlessStatus {
            running: false,
            pid: None,
            since: None,
            id: None,
            name: None,
        };
    }

    let Some(session) = slot.as_ref() else {
        return HeadlessStatus {
            running: false,
            pid: None,
            since: None,
            id: None,
            name: None,
        };
    };
    HeadlessStatus {
        running: true,
        pid: Some(session.child.id()),
        since: Some(session.since),
        id: Some(session.id.clone()),
        name: Some(session.name.clone()),
    }
}

/// The profile the tile would connect to, prepared by the window.
fn prepared(files: &Path) -> Reply {
    match read_tile(files) {
        Ok(tile) => Reply {
            ok: true,
            status: None,
            id: Some(tile.id),
            name: Some(tile.name),
            error: None,
        },
        Err(error) => Reply::error(error),
    }
}

fn text(env: &mut jni::JNIEnv, value: &jni::objects::JString) -> Result<String, String> {
    env.get_string(value)
        .map(Into::into)
        .map_err(|error| error.to_string())
}

fn reply(env: &mut jni::JNIEnv, value: &Reply) -> jni::sys::jstring {
    let body = serde_json::to_string(value).unwrap_or_else(|_| "{\"ok\":false}".into());
    env.new_string(body)
        .map(|string| string.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_slop_rumurule_NativeSession_start(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    files: jni::objects::JString,
    libs: jni::objects::JString,
    fd: jni::sys::jint,
) -> jni::sys::jstring {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("RumuRule"),
    );
    let paths = text(&mut env, &files)
        .and_then(|files| text(&mut env, &libs).map(|libs| (files, libs)));
    let value = match paths {
        Ok((files, libs)) => match start(Path::new(&files), Path::new(&libs), fd) {
            Ok(status) => Reply::ok(status),
            Err(error) => Reply::error(error),
        },
        Err(error) => {
            unsafe { libc::close(fd) };
            Reply::error(error)
        }
    };
    reply(&mut env, &value)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_slop_rumurule_NativeSession_stop(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
) -> jni::sys::jstring {
    stop();
    reply(
        &mut env,
        &Reply {
            ok: true,
            status: None,
            id: None,
            name: None,
            error: None,
        },
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_slop_rumurule_NativeSession_stopWindow(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
) -> jni::sys::jstring {
    let stopped = stop_window();
    let value = if stopped {
        Reply {
            ok: true,
            status: None,
            id: None,
            name: None,
            error: None,
        }
    } else {
        Reply::error("the window session is not running")
    };
    reply(&mut env, &value)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_slop_rumurule_NativeSession_status(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
) -> jni::sys::jstring {
    let status = status();
    let value = if status.running {
        Reply::ok(status)
    } else {
        Reply {
            ok: true,
            status: Some(status),
            id: None,
            name: None,
            error: None,
        }
    };
    reply(&mut env, &value)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_slop_rumurule_NativeSession_prepared(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    files: jni::objects::JString,
) -> jni::sys::jstring {
    let value = match text(&mut env, &files) {
        Ok(files) => prepared(Path::new(&files)),
        Err(error) => Reply::error(error),
    };
    reply(&mut env, &value)
}
