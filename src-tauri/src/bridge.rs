//! Userspace side of the tun device: a `VpnService` only hands over an fd and nothing forwards its packets, so TCP becomes SOCKS5 to the core and DNS is answered from a virtual pool until the session opens.

/// Interface MTU, matched by the service that creates it.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub const MTU: u16 = 1500;

#[cfg(target_os = "android")]
mod android {
    use std::sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    };

    use tokio_util::sync::CancellationToken;
    use tun2proxy::Args;

    /// The means to stop the running bridge, when one is up.
    static BRIDGE: Mutex<Option<CancellationToken>> = Mutex::new(None);
    /// Whether the packet path is currently running.
    static ALIVE: AtomicBool = AtomicBool::new(false);
    /// Distinguishes a stopping bridge from the one that replaced it.
    static GENERATION: AtomicU64 = AtomicU64::new(0);

    /// `fd` is duplicated by the caller and closed here; `on_end` fires when the bridge stops on its own, which is how the UI closes an interface that would otherwise blackhole traffic.
    fn run(fd: i32, mtu: u16, on_end: Box<dyn FnOnce() + Send>) -> Result<(), String> {
        let mut slot = BRIDGE
            .lock()
            .map_err(|_| "tun bridge is poisoned".to_string())?;
        if slot.is_some() {
            drop(slot);
            // The caller hands over a fresh descriptor it expects the bridge to own; close it instead of leaking it while the existing bridge keeps running.
            unsafe { libc::close(fd) };
            return Err("the tun bridge is already running".into());
        }

        log::info!("tun: bridging fd {fd} with mtu {mtu}");
        let proxy = format!("socks5://127.0.0.1:{}", rumurule_core::config::SOCKS_PORT);
        let mut args = match <Args as clap::Parser>::try_parse_from([
            "rumurule-tun",
            "--proxy",
            proxy.as_str(),
            "--dns",
            "virtual",
        ]) {
            Ok(args) => args,
            Err(error) => {
                drop(slot);
                unsafe { libc::close(fd) };
                return Err(error.to_string());
            }
        };
        args.tun_fd(Some(fd));
        args.close_fd_on_drop(true);

        let stop = CancellationToken::new();
        *slot = Some(stop.clone());
        drop(slot);
        let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        ALIVE.store(true, Ordering::SeqCst);

        if let Err(error) = std::thread::Builder::new()
            .name("tun2socks".into())
            .spawn(move || {
                match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => {
                        match runtime.block_on(tun2proxy::general_run_async(args, mtu, false, stop)) {
                            Ok(sessions) => log::info!("tun: bridge ended, {sessions} sessions"),
                            Err(error) => log::error!("tun: bridge failed: {error}"),
                        }
                    }
                    Err(error) => log::error!("tun: no runtime: {error}"),
                }
                // A stopping bridge must not clear the flag of the bridge that already replaced it; a bridge that ended on its own gives up the slot, so the next connect can start a fresh one.
                if GENERATION.load(Ordering::SeqCst) == generation {
                    ALIVE.store(false, Ordering::SeqCst);
                    if let Ok(mut slot) = BRIDGE.lock() {
                        slot.take();
                    }
                    on_end();
                }
            })
        {
            ALIVE.store(false, Ordering::SeqCst);
            if let Ok(mut slot) = BRIDGE.lock() {
                *slot = None;
            }
            return Err(format!("cannot start the bridge thread: {error}"));
        }
        Ok(())
    }

    /// Start the bridge for a session owned by the app window.
    pub fn start(app: tauri::AppHandle, fd: i32, mtu: u16) -> Result<(), String> {
        // No bridge means every packet is dropped and the network looks dead; close it so apps fall back to the phone connection.
        run(fd, mtu, Box::new(move || crate::vpn::stop(&app)))
    }

    /// Start the bridge for a session owned by the tile service.
    pub fn start_headless(fd: i32, mtu: u16) -> Result<(), String> {
        run(fd, mtu, Box::new(|| {}))
    }

    /// Whether packets are currently moving through the bridge.
    pub fn alive() -> bool {
        ALIVE.load(Ordering::SeqCst)
    }

    /// Ask the bridge to stop; the interface itself is closed by the service.
    pub fn stop() {
        match BRIDGE.lock() {
            Ok(mut slot) => {
                if let Some(stop) = slot.take() {
                    stop.cancel();
                }
            }
            Err(_) => log::warn!("tun: bridge is poisoned"),
        }
    }
}

#[cfg(target_os = "android")]
pub use android::{alive, start, start_headless, stop};

/// Other platforms route with the helper and need no bridge of their own.
#[cfg(not(target_os = "android"))]
#[allow(dead_code)]
pub fn start(_app: &tauri::AppHandle, _fd: i32, _mtu: u16) -> Result<(), String> {
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub fn stop() {}

#[cfg(not(target_os = "android"))]
#[allow(dead_code)]
pub fn alive() -> bool {
    false
}
