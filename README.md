<img src="examples/icon.png" width="96" alt="RumuRule">

# RumuRule Mobile

[Русский](README_ru.md) | **English**

> Android client for RumuRule: Xray behind the system VPN, no root required.

## Install

Download the latest APK from [Releases](https://github.com/Sho1don/rumurule-mobile/releases/latest) and open it on the phone.

Android 7.0+ (SDK 24). The first install asks for the "install unknown apps" permission for whichever app opens the file.

Every release is signed with the same key, so a new version installs over the current one and keeps its servers and settings.

## What it does

- Imports `vless://`, `vmess://`, `trojan://`, `ss://` and `hysteria2://` links, or a subscription URL. Both link lists (plain or base64) and JSON configs are accepted.
- Keeps the panel's own subscription block: status, announcement, traffic and expiry, when the panel sends them.
- Refreshes saved subscriptions on launch and every 30 minutes while the app process is alive; automatic refresh can be turned off in Settings.
- Per-app filter: send only the chosen apps through the tunnel, or everything except them.
- Split tunneling by domain, IP address or CIDR, in **Bypass** or **Only** mode.
- Latency checks: an HTTP request through the server, a TCP handshake, or system ICMP.
- Material You color from the wallpaper, light/dark/system themes, English and Russian.
- Quick Settings tile: connect and disconnect without opening the app.
- Checks GitHub for a newer release, downloads and verifies the APK in-app, and opens the system installer; the release page stays as a fallback.

## How it connects

Android hands `VpnService` a tun file descriptor, and nothing in the kernel forwards those packets. The app runs the Xray core as its own user, serves the local SOCKS5/HTTP ports, and a small userspace bridge turns tun packets into proxy connections.

## Data

Servers, subscriptions and settings live in the app's private storage. HWID is on by default because some panels bind a subscription to one device; it can be reset or switched off in **About**. Server addresses stay hidden until **Show server addresses** is enabled.

## Build

Requirements, the pinned core assets and the Android project are described in [BUILD-ANDROID.md](BUILD-ANDROID.md).

## Desktop

The Linux client lives in [Sho1don/rumurule](https://github.com/Sho1don/rumurule). (Windows client soon)

## License

GNU Affero General Public License v3.0 only. See [LICENSE](LICENSE) and [NOTICE](NOTICE).