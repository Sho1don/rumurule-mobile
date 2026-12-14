# RumuRule Mobile - project status

Last updated: 2026-12-14. Scope: Android client only; the Linux client lives in `Sho1don/rumurule`.

## Overall

| Area | Status | Notes |
| --- | --- | --- |
| Release | 1.0.1 | Signed APK on GitHub Releases (`v1.0.1`) |
| Connection | Works | `VpnService` without root, Xray core as the app user, userspace tun bridge, IPv4 route (IPv6 is not tunneled yet) |
| Subscriptions | Works | VLESS, VMess, Trojan, Shadowsocks, Hysteria2 links, subscription URLs, JSON configs, panel status block, HWID |
| Per-app filter | Works | Only / Bypass modes, searchable app list |
| Split tunneling | Works | Domains, IPs, CIDR subnets and geo lists in Bypass or Only mode; applied on the next connection |
| Latency | Works | HTTP via the server, TCP handshake, system ICMP |
| Quick Settings tile | Works | Connect and disconnect without opening the window; shares the same core and bridge |
| Interface | Works | Material You color, light/dark/system theme, Russian and English, dock animation |
| Updates | Works | One GitHub Releases lookup per launch; dialog per version, opens the APK in the browser |

## Architecture

- `crates/core` - Rust core shared with the desktop client: link parsing, Xray configs, subscriptions, settings store.
- `src-tauri` - Tauri commands, Xray lifecycle, proxy probes, headless tile session (`headless.rs`), tun bridge (`bridge.rs`), Android VPN handle (`vpn.rs`).
- `src-tauri/gen/android/app/src/main/java/slop/rumurule/` - `RumuVpnService`, `VpnPlugin`, `VpnTileService`, `NativeSession` JNI bridge.
- `ui` - plain ES modules over DOM, no framework.

## Tests

- 71 tests in `rumurule-core` plus 13 in `src-tauri` (84 total), run with `cargo test`; none are ignored.
- The Kotlin side (service, tile, plugin) and the tun bridge have no automated tests yet; they are checked on a device.

## Known limitations

- Without root the app cannot hide the fact that a VPN interface exists.
- ICMP does not pass through the userspace bridge; TCP and UDP do. Latency checks over HTTP/TCP go through the bridge, ICMP uses the system ping.
- Settings and servers are stored as JSON; history in SQLite is a later step.
- No CI; builds and device checks are run manually.

## Next steps

- Automated tests for the Android service and bridge.
- More unit coverage around the tile session and app filter.
- Desktop-only leftovers (`helper/`, `packaging/`, tray/tun modules) are kept for the shared crate and are not used on Android.
