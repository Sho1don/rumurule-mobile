# Android build

The phone app shares the Rust core and the `ui/` frontend with the desktop client; Tauri wraps them in an Android project with a native VPN service and a Quick Settings tile.

## Requirements

- Rust (stable) with the `aarch64-linux-android` target
- Android SDK with build tools and NDK `27.2.12479018`
- JDK 21
- Tauri CLI 2.x (`cargo tauri` or `npm i -g @tauri-apps/cli`)

## Core assets

The Xray binary and its geo data are not stored in git; one script pins the release and verifies its checksum:

```sh
scripts/fetch-android-assets.sh
```

Android may execute binaries only from the native library directory, so the next script packs the core as `libxray.so` and the geo data as two more libraries:

```sh
scripts/android-assets.sh
```

## Build

```sh
export ANDROID_HOME=$HOME/Android/Sdk
export ANDROID_SDK_ROOT=$ANDROID_HOME
export NDK_HOME=$ANDROID_HOME/ndk/27.2.12479018
export JAVA_HOME=/usr/lib/jvm/java-21-openjdk
tauri android build --debug --apk --target aarch64
```

The APK lands in `src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`.

## Release build

Drop `--debug` to build the unsigned release APK, then sign it with the release key that lives outside the repository (`~/.config/rumurule/rumurule-release.p12` and `keystore.properties`, overridable with `RUMURULE_KEYSTORE` and `RUMURULE_KEYSTORE_PROPS`):

```sh
tauri android build --apk --target aarch64
scripts/sign-release.sh \
  src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk \
  rumurule-mobile-1.0.1.apk
```

The script aligns the APK, signs it and writes a `.sha256` file next to it. Every release must use the same key, otherwise Android refuses to install it over the previous version. The debug APK is signed with the local debug key, so it cannot be installed over a release build without uninstalling first.

## Native code

Hand-written Kotlin lives in `src-tauri/gen/android/app/src/main/java/slop/rumurule/`: the VPN service, the Quick Settings tile and the JNI bridge.

The rest of `gen/android` is the Tauri-generated project; `tauri android init` can recreate it, but it would drop those files, so they are tracked here.

The manifest adds `QS_TILE_PREFERENCES`, so a long tap on the tile opens the app instead of the system App info page.

Native libraries are linked with 16 KB page alignment (`.cargo/config.toml`), which Android 15+ devices with 16 KB memory pages require.
