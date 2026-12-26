# Twitch Stream Queue PC (Pure Rust + WebView2)

A lightweight **100% Rust + WebView2 (Tauri 2)** desktop app with **zero Node.js, npm, React, TypeScript, or bundler required**. It monitors your Twitch channels, embeds both Twitch login and the stream player inside the main window, supports **VOD Catch-Up & Saved Streams**, and **completely destroys the player WebView2 when idle (0 MB viewer RAM)**.

## Download Installer

- **Latest Stable Installer:** https://github.com/DEADALWAYS-4545/Twitch-stream-trigger-PC/releases/latest/download/TwitchStreamQueuePC-Setup.exe
- **All Releases (Stable & Beta):** https://github.com/DEADALWAYS-4545/Twitch-stream-trigger-PC/releases

## Auto-Update System

- Built-in **GitHub Releases API updater** (`Settings -> Updates & Data`) pre-configured for `DEADALWAYS-4545/Twitch-stream-trigger-PC`.
- Supports **Stable** and **Beta** channels with SemVer comparison and **SHA-256 verification** before applying.
- **Update & Restart** downloads the installer, verifies its SHA-256 digest, runs Inno Setup silently (with UAC elevation if installed in `Program Files`), preserves all user data in `%APPDATA%\com.twitchstreamqueue.pc\`, and relaunches the app.
- Update diagnostics are logged to `%LOCALAPPDATA%\TwitchStreamQueuePC\update.log`.

## Release Pipeline

- Push to **`main`** → GitHub Actions automatically builds and publishes a **Beta** pre-release (`vX.Y.(Z+1)-beta.<run>`).
- Push tag **`vX.Y.Z`** → GitHub Actions automatically builds and publishes a **Stable** release as `latest`.

## Run & Build Locally

```powershell
cargo test                           # Run Rust unit tests
cargo run                            # Run in dev mode
.\scripts\build-installer.ps1        # Build release binary + Inno Setup 6 installer in dist\
```
