# Twitch Stream Queue PC `v2.1.1` (Pure Rust + WebView2)

A lightweight **100% Rust + WebView2 (Tauri 2)** desktop app with **zero Node.js, npm, React, TypeScript, or bundler required**. It monitors your Twitch channels, plays live streams and VODs inside the main window, and **completely destroys the player WebView when idle (0 MB viewer RAM)**.

## What's New in v2.1.1

- **Architecture-aware auto-updater:** Automatically selects the matching **Windows x64** or **ARM64** installer and verifies its matching SHA-256 digest.
- **Exact in-app version stamping:** CI stamps the real release version into `Cargo.toml` and `tauri.conf.json` before compiling, and properly marks Beta releases as pre-releases.
- **Watch buttons:** Direct **Watch** buttons on live channels and recent VODs (replaces Save).
- **Smooth Notification Center:** Click anywhere outside to close, zero flicker/reload, and shrinks the embedded player side-by-side instead of hiding behind WebView2.
- **Faster CI builds:** Rust build caching (`Swatinem/rust-cache@v2`), prebuilt `tauri-cli`, and x64-only Beta builds on `main` (all 3 platforms on `v*.*.*` Stable tags).

## Download Installers

- **Windows x64 (Latest Stable):** https://github.com/DEADALWAYS-4545/Twitch-stream-trigger-PC/releases/latest/download/TwitchStreamQueuePC-Setup.exe
- **Windows ARM64 (Latest Stable):** https://github.com/DEADALWAYS-4545/Twitch-stream-trigger-PC/releases/latest/download/TwitchStreamQueuePC-Setup-arm64.exe
- **Linux x64 (`.deb` / `.AppImage`) & All Releases (Stable & Beta):** https://github.com/DEADALWAYS-4545/Twitch-stream-trigger-PC/releases

## Key Features

- **In-App Stream Player (0 MB Idle RAM):** Plays streams and VODs inside the main window as an embedded child WebView, and closes it automatically when idle.
- **Normal Browser Sign-In:**
  - **Stay Signed In (Recommended):** Twitch OAuth 2.0 Device Code Grant (`RFC 8628`) in your default browser with automatic token refresh.
  - **Browser Redirect (~4h):** Local loopback redirect (`http://127.0.0.1:17563/callback`) using your default browser (no `client_secret` required).
- **Close to System Tray:** Clicking **X** hides the app to the system tray (optional toggle in **Settings → Playback**). Minimizing sends it to the taskbar. Automatically restores and focuses when a live stream starts.
- **Persistent Skip / Stop:** Skipping or stopping a stream remembers it across app restarts — it only plays again if you manually click **Watch**.
- **VOD Watch List & Last 24 Hours Log:** Queue and skip individual VODs, track stream **Started / Ended** events over the last 24 hours, and filter playback history (**Completed**, **Skipped**, **Stopped**, **Stream Ended**).
- **Right-Corner Notification Center:** Non-intrusive toast popups + bell menu with no layout jumping.

## Twitch Login Setup

See [docs/TWITCH_LOGIN.md](docs/TWITCH_LOGIN.md) for the step-by-step guide to creating a Twitch Public Client ID, configuring the redirect URL, and choosing between **Stay Signed In (Device Code)** and **Browser Redirect (~4h)**.

## Auto-Update System

- Built-in **GitHub Releases API updater** (`Settings → Updates`) pre-configured for `DEADALWAYS-4545/Twitch-stream-trigger-PC`.
- Supports **Stable** and **Beta** channels, SemVer comparison, **What's added** release notes, and **SHA-256 verification**.
- Optional read-only **GitHub Token** field if you keep the repository private.
- **Update & Restart** downloads the installer, verifies SHA-256, runs Inno Setup silently (with UAC elevation if installed in `Program Files`), preserves all user data in `%APPDATA%\com.twitchstreamqueue.pc\`, and relaunches cleanly.
- Update diagnostics are logged to `%LOCALAPPDATA%\TwitchStreamQueuePC\update.log`.

## Release Pipeline

- Push to **`main`** → GitHub Actions automatically builds and publishes a **Beta** pre-release (`vX.Y.(Z+1)-beta.<run>`) for **Windows x64**, **Windows ARM64**, and **Linux x64**.
- Push tag **`vX.Y.Z`** → GitHub Actions automatically publishes a **Stable** release as `latest`.

## Run & Build Locally

```powershell
cargo test                                      # Run Rust unit tests
cargo run                                       # Run in dev mode
.\scripts\build-installer.ps1 -Arch x64         # Build Windows x64 installer in dist\
.\scripts\build-installer.ps1 -Arch arm64       # Build Windows ARM64 installer in dist\
```

