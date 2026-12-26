# Twitch Stream Queue PC (Pure Rust + WebView2)

A lightweight **100% Rust + WebView2 (Tauri 2)** desktop app with **zero Node.js, npm, React, TypeScript, or bundler required**. It monitors your Twitch channels, auto-plays live streams in a dedicated viewer window, supports **VOD Catch-Up & Saved Streams**, and **completely destroys the Twitch WebView2 process when idle (0 MB viewer RAM)**.

## Architecture

- **Pure-Rust backend (`src-tauri/src/`)**:
  - `models.rs` — Data types and snapshot structures
  - `store.rs` — Atomic JSON persistence at `%APPDATA%\com.twitchstreamqueue.pc\state.json`
  - `twitch.rs` — Official Twitch OAuth 2.0 Device Code Grant (`RFC 8628`), token refresh, and Helix API client
  - `state.rs` — `AppManager` state machine, 1-second session timer loop, live polling loop, VOD catch-up queue, and viewer WebView2 lifecycle (`destroy()` when idle)
  - `updater.rs` — GitHub Releases API updater (Stable & Beta channels, SemVer, SHA-256 verification)
  - `lib.rs` — Tauri builder & IPC command handlers
- **Zero-build WebView UI (`ui/`)**: Static `index.html`, `styles.css`, and `app.js` embedded directly into the Rust binary. No business logic, no API calls, no timers, and no `localStorage`.

## Run & Build Commands

Only the **Rust toolchain** (and Windows WebView2 runtime) is needed:

```powershell
cargo run               # Run the app directly from the project root
cargo test              # Run unit tests
cargo build --release   # Build the release binary
```

To produce a Windows installer (`.exe`), you can optionally install `tauri-cli` (`cargo install tauri-cli`) and run `cargo tauri build`.
