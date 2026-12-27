use crate::models::{
    next_id, now_epoch_millis, now_epoch_secs, AppSettings, AppSnapshot, DeviceCodePrompt,
    HistoryEntry, LiveStatus, MonitoredChannel, PersistedData, QueueEntry, SavedStream,
    StoredTokens, StreamEvent, StreamEventType, StreamKind, TwitchAccount, UpdateInfoDto,
    VodItem, TWENTY_FOUR_HOURS_MS,
};
use crate::store::{clear_persisted, load_persisted, save_persisted};
use crate::twitch::{
    build_implicit_auth_url, extract_login, fetch_followed_channels, fetch_live_streams_by_ids,
    fetch_recent_vods, fetch_user_by_login, is_allowed_twitch_url, parse_oauth_redirect,
    parse_rfc3339_to_epoch_secs, poll_device_token, refresh_tokens, request_device_code,
    validate_and_fetch_account, validate_token_full, DevicePollResult, RedirectOutcome,
};
use crate::updater::{check_github_release, download_and_launch_update, DEFAULT_GITHUB_REPO};
use reqwest::Client;
use std::collections::HashSet;
use std::sync::Arc;
use tauri::webview::WebviewBuilder;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Rect, WebviewUrl};
use tokio::sync::Mutex;

pub const MAIN_WINDOW_LABEL: &str = "main";
pub const VIEWER_WINDOW_LABEL: &str = "twitch-viewer";
pub const LOGIN_WINDOW_LABEL: &str = "twitch-login";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct InnerState {
    pub settings: AppSettings,
    pub tokens: Option<StoredTokens>,
    pub account: Option<TwitchAccount>,
    pub channels: Vec<MonitoredChannel>,
    pub saved_streams: Vec<SavedStream>,
    pub history: Vec<HistoryEntry>,
    pub stream_events: Vec<StreamEvent>,
    pub dismissed_source_ids: Vec<String>,
    pub vods: Vec<VodItem>,
    pub live_queue: Vec<QueueEntry>,
    pub vod_queue: Vec<QueueEntry>,
    pub active: Option<QueueEntry>,
    pub elapsed_sec: u32,
    pub timer_running: bool,
    pub monitoring: bool,
    pub device_code: Option<DeviceCodePrompt>,
    pub device_poll_gen: u64,
    pub status_msg: String,
    pub update_info: Option<UpdateInfoDto>,
    pub seen_broadcast_ids: HashSet<String>,
    pub last_poll_epoch_secs: u64,
    pub last_status_notice_epoch_secs: u64,
}

impl InnerState {
    pub fn from_persisted(mut p: PersistedData) -> Self {
        if p.settings.github_repo.trim().is_empty() {
            p.settings.github_repo = DEFAULT_GITHUB_REPO.to_string();
        }
        let cutoff = now_epoch_millis().saturating_sub(TWENTY_FOUR_HOURS_MS);
        p.stream_events.retain(|e| e.at >= cutoff);
        let seen: HashSet<String> = p.dismissed_source_ids.iter().cloned().collect();
        Self {
            settings: p.settings,
            tokens: p.tokens,
            account: None,
            channels: p.channels,
            saved_streams: p.saved_streams,
            history: p.history,
            stream_events: p.stream_events,
            dismissed_source_ids: p.dismissed_source_ids,
            vods: Vec::new(),
            live_queue: Vec::new(),
            vod_queue: p.vod_queue,
            active: None,
            elapsed_sec: 0,
            timer_running: false,
            monitoring: p.monitoring,
            device_code: None,
            device_poll_gen: 0,
            status_msg: String::new(),
            update_info: None,
            seen_broadcast_ids: seen,
            last_poll_epoch_secs: 0,
            last_status_notice_epoch_secs: 0,
        }
    }

    pub fn to_persisted(&self) -> PersistedData {
        let cutoff = now_epoch_millis().saturating_sub(TWENTY_FOUR_HOURS_MS);
        PersistedData {
            settings: self.settings.clone(),
            tokens: self.tokens.clone(),
            channels: self.channels.clone(),
            saved_streams: self.saved_streams.clone(),
            history: self.history.iter().take(50).cloned().collect(),
            vod_queue: self.vod_queue.clone(),
            dismissed_source_ids: self.dismissed_source_ids.iter().take(500).cloned().collect(),
            stream_events: self
                .stream_events
                .iter()
                .filter(|e| e.at >= cutoff)
                .cloned()
                .collect(),
            monitoring: self.monitoring,
        }
    }

    pub fn snapshot(&self, viewer_open: bool, login_open: bool) -> AppSnapshot {
        let cutoff = now_epoch_millis().saturating_sub(TWENTY_FOUR_HOURS_MS);
        AppSnapshot {
            app_version: APP_VERSION.to_string(),
            settings: self.settings.clone(),
            account: self.account.clone(),
            channels: self.channels.clone(),
            saved_streams: self.saved_streams.clone(),
            history: self.history.clone(),
            stream_events: self
                .stream_events
                .iter()
                .filter(|e| e.at >= cutoff)
                .cloned()
                .collect(),
            dismissed_source_ids: self.dismissed_source_ids.clone(),
            vods: self.vods.clone(),
            live_queue: self.live_queue.clone(),
            vod_queue: self.vod_queue.clone(),
            active: self.active.clone(),
            elapsed_sec: self.elapsed_sec,
            timer_running: self.timer_running,
            viewer_open,
            login_open,
            monitoring: self.monitoring,
            device_code: self.device_code.clone(),
            status_msg: self.status_msg.clone(),
            update_info: self.update_info.clone(),
        }
    }

    pub fn dismiss_source(&mut self, source_id: &str) {
        if source_id.is_empty() {
            return;
        }
        self.dismissed_source_ids.retain(|id| id != source_id);
        self.dismissed_source_ids.insert(0, source_id.to_string());
        self.dismissed_source_ids.truncate(500);
        self.seen_broadcast_ids.insert(source_id.to_string());
    }

    pub fn undismiss_source(&mut self, source_id: &str) {
        self.dismissed_source_ids.retain(|id| id != source_id);
    }

    pub fn is_dismissed(&self, source_id: &str) -> bool {
        self.dismissed_source_ids.iter().any(|id| id == source_id)
    }

    pub fn record_stream_event(
        &mut self,
        broadcaster_id: &str,
        broadcaster_name: &str,
        broadcaster_login: &str,
        title: &str,
        event_type: StreamEventType,
        at_ms: u64,
    ) {
        self.stream_events.insert(
            0,
            StreamEvent {
                id: next_id("ev"),
                broadcaster_id: broadcaster_id.to_string(),
                broadcaster_name: broadcaster_name.to_string(),
                broadcaster_login: broadcaster_login.to_string(),
                title: title.to_string(),
                event_type,
                at: at_ms,
            },
        );
        self.prune_stream_events_24h(now_epoch_millis());
    }

    pub fn prune_stream_events_24h(&mut self, now_ms: u64) {
        let cutoff = now_ms.saturating_sub(TWENTY_FOUR_HOURS_MS);
        self.stream_events.retain(|e| e.at >= cutoff);
        // For each streamer, keep only the newest (last) and oldest (first) event — drop middle ones
        let mut by_broadcaster: std::collections::HashMap<String, Vec<StreamEvent>> =
            std::collections::HashMap::new();
        for ev in self.stream_events.drain(..) {
            by_broadcaster
                .entry(ev.broadcaster_id.clone())
                .or_default()
                .push(ev);
        }
        for (_, mut list) in by_broadcaster {
            list.sort_by(|a, b| b.at.cmp(&a.at)); // newest first
            if list.len() > 2 {
                let first_newest = list.first().cloned().unwrap();
                let last_oldest = list.last().cloned().unwrap();
                self.stream_events.push(first_newest);
                self.stream_events.push(last_oldest);
            } else {
                self.stream_events.extend(list);
            }
        }
        self.stream_events.sort_by(|a, b| b.at.cmp(&a.at));
        self.stream_events.truncate(500);
    }

    pub fn push_history(&mut self, entry: &QueueEntry, reason: &str) {
        self.history.insert(
            0,
            HistoryEntry {
                id: next_id("hist"),
                broadcaster_name: entry.broadcaster_name.clone(),
                title: entry.title.clone(),
                kind: entry.kind,
                reason: reason.to_string(),
                at: now_epoch_millis(),
            },
        );
        self.history.truncate(50);
    }

    pub fn pop_next_entry(&mut self) -> Option<QueueEntry> {
        if !self.live_queue.is_empty() {
            return Some(self.live_queue.remove(0));
        }
        if self.settings.auto_play_catch_up_vods && !self.vod_queue.is_empty() {
            if let Some(pos) = self
                .vod_queue
                .iter()
                .position(|v| !self.is_dismissed(&v.source_id))
            {
                return Some(self.vod_queue.remove(pos));
            }
        }
        None
    }
}

#[derive(Clone)]
pub struct AppManager {
    pub inner: Arc<Mutex<InnerState>>,
    pub http: Client,
}

impl AppManager {
    pub fn new() -> Self {
        let persisted = load_persisted();
        Self {
            inner: Arc::new(Mutex::new(InnerState::from_persisted(persisted))),
            http: Client::new(),
        }
    }

    pub async fn persist(&self) {
        let data = self.inner.lock().await.to_persisted();
        let _ = save_persisted(&data);
    }

    pub async fn snapshot(&self, app: &AppHandle) -> AppSnapshot {
        let viewer_open = app.get_webview(VIEWER_WINDOW_LABEL).is_some();
        let login_open = app.get_webview(LOGIN_WINDOW_LABEL).is_some();
        self.inner.lock().await.snapshot(viewer_open, login_open)
    }

    pub async fn emit_state(&self, app: &AppHandle) {
        let snap = self.snapshot(app).await;
        let _ = app.emit("state-updated", snap);
    }

    fn default_slot_rect(app: &AppHandle) -> (LogicalPosition<f64>, LogicalSize<f64>) {
        let top_bar = 58.0;
        if let Some(win) = app.get_window(MAIN_WINDOW_LABEL) {
            if let Ok(inner) = win.inner_size() {
                let scale = win.scale_factor().unwrap_or(1.0);
                let w = (inner.width as f64 / scale).max(320.0);
                let h = ((inner.height as f64 / scale) - top_bar).max(240.0);
                return (LogicalPosition::new(0.0, top_bar), LogicalSize::new(w, h));
            }
        }
        (LogicalPosition::new(0.0, top_bar), LogicalSize::new(1120.0, 700.0))
    }

    pub fn set_embedded_bounds(
        app: &AppHandle,
        label: &str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        visible: bool,
    ) {
        if label != VIEWER_WINDOW_LABEL && label != LOGIN_WINDOW_LABEL {
            return;
        }
        let Some(wv) = app.get_webview(label) else {
            return;
        };
        if !visible || width < 10.0 || height < 10.0 {
            let _ = wv.hide();
            return;
        }
        let rect = Rect {
            position: LogicalPosition::new(x, y).into(),
            size: LogicalSize::new(width, height).into(),
        };
        let _ = wv.set_bounds(rect);
        let _ = wv.show();
    }

    pub fn open_viewer_window(app: &AppHandle, url: &str, _title: &str) -> Result<(), String> {
        if !is_allowed_twitch_url(url) {
            return Err("Only official https://www.twitch.tv/ URLs are permitted.".into());
        }
        let parsed = url.parse().map_err(|e| format!("Invalid URL: {e}"))?;
        if let Some(existing) = app.get_webview(VIEWER_WINDOW_LABEL) {
            existing.navigate(parsed).map_err(|e| e.to_string())?;
            let _ = existing.show();
            return Ok(());
        }
        let main_win = app
            .get_window(MAIN_WINDOW_LABEL)
            .ok_or_else(|| "Main window not found.".to_string())?;
        let (pos, size) = Self::default_slot_rect(app);
        let builder = WebviewBuilder::new(VIEWER_WINDOW_LABEL, WebviewUrl::External(parsed));
        main_win
            .add_child(builder, pos, size)
            .map_err(|e| format!("Failed to embed viewer webview: {e}"))?;
        Ok(())
    }

    pub fn destroy_viewer_window(app: &AppHandle) -> bool {
        if let Some(existing) = app.get_webview(VIEWER_WINDOW_LABEL) {
            let _ = existing.close();
            return true;
        }
        false
    }

    pub fn destroy_login_window(app: &AppHandle) -> bool {
        if let Some(existing) = app.get_webview(LOGIN_WINDOW_LABEL) {
            let _ = existing.close();
            return true;
        }
        false
    }

    fn parse_redirect_port(redirect_uri: &str) -> u16 {
        let after_scheme = redirect_uri
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(redirect_uri);
        let host_port = after_scheme.split('/').next().unwrap_or(after_scheme);
        host_port
            .rsplit_once(':')
            .and_then(|(_, p)| p.parse::<u16>().ok())
            .unwrap_or(17563)
    }

    pub async fn start_redirect_login(&self, app: &AppHandle) {
        let (client_id, redirect_uri) = {
            let st = self.inner.lock().await;
            (
                st.settings.twitch_client_id.trim().to_string(),
                st.settings.redirect_uri.trim().to_string(),
            )
        };
        if client_id.is_empty() {
            let mut st = self.inner.lock().await;
            st.status_msg = "Enter your Twitch Public Client ID first.".into();
            drop(st);
            self.emit_state(app).await;
            return;
        }
        if !redirect_uri.starts_with("http://localhost") && !redirect_uri.starts_with("http://127.0.0.1") {
            let mut st = self.inner.lock().await;
            st.status_msg = "Redirect URI must start with http://localhost or http://127.0.0.1".into();
            drop(st);
            self.emit_state(app).await;
            return;
        }

        let port = Self::parse_redirect_port(&redirect_uri);
        let listener = match std::net::TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => l,
            Err(e) => {
                let mut st = self.inner.lock().await;
                st.status_msg = format!("Could not open local callback port {port}: {e}");
                drop(st);
                self.emit_state(app).await;
                return;
            }
        };
        let _ = listener.set_nonblocking(true);

        Self::destroy_login_window(app);
        let oauth_state = next_id("oauth");
        let auth_url = build_implicit_auth_url(&client_id, &redirect_uri, &oauth_state);

        let gen = {
            let mut st = self.inner.lock().await;
            st.device_poll_gen += 1;
            st.device_code = None;
            st.status_msg = "Complete Twitch sign-in in your browser…".into();
            st.device_poll_gen
        };

        if let Err(e) = tauri_plugin_opener::open_url(&auth_url, None::<&str>) {
            let mut st = self.inner.lock().await;
            st.status_msg = format!("Failed to open browser: {e}");
            drop(st);
            self.emit_state(app).await;
            return;
        }
        self.emit_state(app).await;

        let mgr = self.clone();
        let app_cb = app.clone();
        let cb_redirect = redirect_uri.clone();
        let cb_state = oauth_state.clone();
        let cb_client_id = client_id.clone();

        tauri::async_runtime::spawn(async move {
            use std::io::{Read, Write};
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);

            loop {
                if std::time::Instant::now() >= deadline {
                    let mut st = mgr.inner.lock().await;
                    if st.device_poll_gen == gen {
                        st.status_msg = "Browser sign-in timed out.".into();
                    }
                    drop(st);
                    mgr.emit_state(&app_cb).await;
                    break;
                }
                {
                    let st = mgr.inner.lock().await;
                    if st.device_poll_gen != gen {
                        break;
                    }
                }

                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                        let mut buf = [0u8; 8192];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        if n == 0 {
                            continue;
                        }
                        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                        let first_line = req.lines().next().unwrap_or("");

                        if first_line.starts_with("POST /callback/finish ") {
                            let body = req
                                .split_once("\r\n\r\n")
                                .map(|(_, b)| b.trim().to_string())
                                .unwrap_or_default();
                            let synthetic = format!("{cb_redirect}{body}");
                            let outcome = parse_oauth_redirect(&synthetic, &cb_redirect, &cb_state);

                            let (reply_status, reply_msg) = match outcome {
                                Some(RedirectOutcome::Token { access_token, scopes }) => {
                                    match validate_token_full(&mgr.http, &cb_client_id, &access_token).await {
                                        Some((acc, expires_in)) => {
                                            let login_label = acc.login.clone();
                                            let mins = expires_in / 60;
                                            {
                                                let mut st = mgr.inner.lock().await;
                                                st.tokens = Some(StoredTokens {
                                                    access_token,
                                                    refresh_token: String::new(),
                                                    expires_at_epoch_seconds: now_epoch_secs() + expires_in,
                                                    scopes,
                                                });
                                                st.account = Some(acc);
                                                st.status_msg = format!(
                                                    "Connected as @{login_label} (browser token expires in ~{mins} min — use Device Code for auto-renew)."
                                                );
                                            }
                                            mgr.persist().await;
                                            AppManager::bring_main_window_to_front(&app_cb);
                                            mgr.emit_state(&app_cb).await;
                                            ("200 OK", format!("Signed in as @{login_label}! You can close this tab."))
                                        }
                                        None => {
                                            let mut st = mgr.inner.lock().await;
                                            st.status_msg = "Twitch token validation failed. Check your Client ID.".into();
                                            drop(st);
                                            mgr.emit_state(&app_cb).await;
                                            ("400 Bad Request", "Token validation failed.".to_string())
                                        }
                                    }
                                }
                                Some(RedirectOutcome::Error(msg)) => {
                                    let mut st = mgr.inner.lock().await;
                                    st.status_msg = msg.clone();
                                    drop(st);
                                    mgr.emit_state(&app_cb).await;
                                    ("400 Bad Request", msg)
                                }
                                None => ("400 Bad Request", "Invalid callback payload.".to_string()),
                            };

                            let resp = format!(
                                "HTTP/1.1 {reply_status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply_msg}",
                                reply_msg.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            let _ = stream.flush();
                            break;
                        } else if first_line.starts_with("GET /callback") {
                            let html = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>Twitch Stream Queue PC</title>
<style>body{background:#0f0f12;color:#f3f3f7;font-family:"Segoe UI",system-ui,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}
.card{background:#18181d;border:1px solid #2e2e38;border-radius:14px;padding:28px 34px;text-align:center;max-width:420px}
h2{margin:0 0 8px}p{color:#9a9aa8;font-size:14px;margin:0}</style></head>
<body><div class="card"><h2 id="t">Finishing sign-in…</h2><p id="m">Sending login back to Twitch Stream Queue PC.</p></div>
<script>
(async () => {
  const payload = window.location.hash || window.location.search || "";
  try {
    const res = await fetch("/callback/finish", { method: "POST", body: payload });
    const text = await res.text();
    document.getElementById("t").textContent = res.ok ? "All set!" : "Sign-in failed";
    document.getElementById("m").textContent = text;
    if (res.ok) setTimeout(() => window.close(), 1200);
  } catch (e) {
    document.getElementById("t").textContent = "Could not reach app";
    document.getElementById("m").textContent = String(e);
  }
})();
</script></body></html>"#;
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                                html.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            let _ = stream.flush();
                        } else {
                            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                    }
                    Err(_) => {
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    }
                }
            }
        });
    }

    pub async fn cancel_login(&self, app: &AppHandle) {
        Self::destroy_login_window(app);
        {
            let mut st = self.inner.lock().await;
            st.device_poll_gen += 1;
            st.device_code = None;
            st.status_msg = "Twitch sign-in cancelled.".into();
        }
        self.emit_state(app).await;
    }

    pub fn bring_main_window_to_front(app: &AppHandle) {
        if let Some(win) = app.get_window(MAIN_WINDOW_LABEL) {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
        }
    }

    pub fn minimize_main_window(app: &AppHandle) {
        if let Some(win) = app.get_window(MAIN_WINDOW_LABEL) {
            let _ = win.minimize();
        }
    }

    pub async fn launch_entry(&self, app: &AppHandle, entry: QueueEntry, manual: bool) {
        let url = entry.url.clone();
        let title = format!("{} — Twitch Stream Queue", entry.broadcaster_name);
        let name = entry.broadcaster_name.clone();
        let kind_label = match entry.kind {
            StreamKind::Live => "Live",
            StreamKind::Vod => "VOD",
        };
        {
            let mut st = self.inner.lock().await;
            if manual {
                st.undismiss_source(&entry.source_id);
            }
            st.live_queue.retain(|x| x.id != entry.id);
            st.vod_queue.retain(|x| x.id != entry.id);
            st.active = Some(entry);
            st.elapsed_sec = 0;
            st.timer_running = true;
            st.status_msg = format!("Playing {name} ({kind_label}).");
        }
        // Automatically restore app from taskbar when a stream starts
        Self::bring_main_window_to_front(app);
        if let Err(e) = Self::open_viewer_window(app, &url, &title) {
            let mut st = self.inner.lock().await;
            st.status_msg = format!("Viewer launch error: {e}");
        }
        self.persist().await;
        self.emit_state(app).await;
    }

    pub async fn complete_session(&self, app: &AppHandle, reason: &str) {
        let (next_entry, should_destroy) = {
            let mut st = self.inner.lock().await;
            st.timer_running = false;
            if let Some(active) = st.active.take() {
                if reason == "USER_SKIPPED" || reason == "USER_STOPPED" {
                    st.dismiss_source(&active.source_id);
                }
                st.push_history(&active, reason);
            }
            st.elapsed_sec = 0;
            let next = if reason == "USER_STOPPED" {
                None
            } else {
                st.pop_next_entry()
            };
            let destroy = next.is_none() && st.settings.destroy_viewer_when_idle;
            if destroy {
                st.status_msg = "Player closed to save RAM.".into();
            }
            (next, destroy)
        };
        self.persist().await;
        if let Some(entry) = next_entry {
            self.launch_entry(app, entry, false).await;
        } else {
            if should_destroy {
                Self::destroy_viewer_window(app);
            }
            self.emit_state(app).await;
        }
    }

    pub async fn shut_down_viewer(&self, app: &AppHandle) {
        Self::destroy_viewer_window(app);
        {
            let mut st = self.inner.lock().await;
            st.status_msg = "Viewer WebView destroyed — 0 MB viewer RAM used.".into();
        }
        self.emit_state(app).await;
    }

    pub async fn validate_saved_tokens(&self, app: &AppHandle) {
        let (client_id, tokens) = {
            let st = self.inner.lock().await;
            (st.settings.twitch_client_id.trim().to_string(), st.tokens.clone())
        };
        if client_id.is_empty() {
            return;
        }
        let Some(mut current) = tokens else {
            return;
        };
        if current.expires_at_epoch_seconds.saturating_sub(now_epoch_secs()) < 900 {
            if !current.refresh_token.is_empty() {
                if let Some(rotated) = refresh_tokens(&self.http, &client_id, &current.refresh_token).await {
                    current = rotated.clone();
                    let mut st = self.inner.lock().await;
                    st.tokens = Some(rotated);
                } else {
                    let mut st = self.inner.lock().await;
                    st.tokens = None;
                    st.account = None;
                    drop(st);
                    self.persist().await;
                    self.emit_state(app).await;
                    return;
                }
            }
        }
        let acc = validate_and_fetch_account(&self.http, &client_id, &current.access_token).await;
        {
            let mut st = self.inner.lock().await;
            st.account = acc;
        }
        self.persist().await;
        self.emit_state(app).await;
    }

    pub async fn start_device_login(&self, app: &AppHandle) {
        let client_id = {
            let st = self.inner.lock().await;
            st.settings.twitch_client_id.trim().to_string()
        };
        if client_id.is_empty() {
            let mut st = self.inner.lock().await;
            st.status_msg = "Enter your Twitch Public Client ID first.".into();
            drop(st);
            self.emit_state(app).await;
            return;
        }
        let dc = match request_device_code(&self.http, &client_id).await {
            Ok(dc) => dc,
            Err(e) => {
                let mut st = self.inner.lock().await;
                st.status_msg = e;
                drop(st);
                self.emit_state(app).await;
                return;
            }
        };
        let gen = {
            let mut st = self.inner.lock().await;
            st.device_poll_gen += 1;
            st.device_code = Some(DeviceCodePrompt {
                user_code: dc.user_code.clone(),
                verification_uri: dc.verification_uri.clone(),
            });
            st.status_msg = "Approve in browser — polling Twitch…".into();
            st.device_poll_gen
        };
        let _ = tauri_plugin_opener::open_url(&dc.verification_uri, None::<&str>);
        self.emit_state(app).await;

        let mgr = self.clone();
        let app_clone = app.clone();
        let device_code = dc.device_code;
        let mut interval_secs = dc.interval.max(5);

        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(interval_secs)).await;
                {
                    let st = mgr.inner.lock().await;
                    if st.device_poll_gen != gen || st.device_code.is_none() {
                        break;
                    }
                }
                match poll_device_token(&mgr.http, &client_id, &device_code).await {
                    Ok(DevicePollResult::Ok(tokens)) => {
                        let acc = validate_and_fetch_account(
                            &mgr.http,
                            &client_id,
                            &tokens.access_token,
                        )
                        .await;
                        {
                            let mut st = mgr.inner.lock().await;
                            if st.device_poll_gen != gen {
                                break;
                            }
                            let login_label = acc
                                .as_ref()
                                .map(|a| a.login.clone())
                                .unwrap_or_else(|| "viewer".into());
                            st.tokens = Some(tokens);
                            st.account = acc;
                            st.device_code = None;
                            st.status_msg = format!("Connected as @{login_label}.");
                        }
                        mgr.persist().await;
                        mgr.emit_state(&app_clone).await;
                        break;
                    }
                    Ok(DevicePollResult::Pending) => continue,
                    Ok(DevicePollResult::SlowDown) => {
                        interval_secs += 5;
                    }
                    Ok(DevicePollResult::Denied) => {
                        let mut st = mgr.inner.lock().await;
                        if st.device_poll_gen == gen {
                            st.device_code = None;
                            st.status_msg = "Authorization denied.".into();
                        }
                        drop(st);
                        mgr.emit_state(&app_clone).await;
                        break;
                    }
                    Ok(DevicePollResult::Expired) => {
                        let mut st = mgr.inner.lock().await;
                        if st.device_poll_gen == gen {
                            st.device_code = None;
                            st.status_msg = "Authorization expired.".into();
                        }
                        drop(st);
                        mgr.emit_state(&app_clone).await;
                        break;
                    }
                    Err(e) => {
                        let mut st = mgr.inner.lock().await;
                        if st.device_poll_gen == gen {
                            st.device_code = None;
                            st.status_msg = e;
                        }
                        drop(st);
                        mgr.emit_state(&app_clone).await;
                        break;
                    }
                }
            }
        });
    }

    pub async fn ensure_fresh_token(&self) -> Option<(String, String)> {
        let (client_id, current) = {
            let st = self.inner.lock().await;
            (
                st.settings.twitch_client_id.trim().to_string(),
                st.tokens.clone()?,
            )
        };
        if client_id.is_empty() {
            return None;
        }
        if current.expires_at_epoch_seconds.saturating_sub(now_epoch_secs()) < 600
            && !current.refresh_token.is_empty()
        {
            if let Some(rotated) =
                refresh_tokens(&self.http, &client_id, &current.refresh_token).await
            {
                let access = rotated.access_token.clone();
                {
                    let mut st = self.inner.lock().await;
                    st.tokens = Some(rotated);
                }
                self.persist().await;
                return Some((client_id, access));
            }
        }
        Some((client_id, current.access_token))
    }

    pub async fn refresh_live_statuses(&self, app: &AppHandle) {
        let Some((client_id, access_token)) = self.ensure_fresh_token().await else {
            let mut st = self.inner.lock().await;
            st.status_msg = "Connect Twitch first.".into();
            drop(st);
            self.emit_state(app).await;
            return;
        };
        let enabled_ids = {
            let mut st = self.inner.lock().await;
            let ids: Vec<String> = st
                .channels
                .iter()
                .filter(|c| c.enabled)
                .map(|c| c.broadcaster_id.clone())
                .collect();
            st.last_poll_epoch_secs = now_epoch_secs();
            ids
        };
        if enabled_ids.is_empty() {
            self.emit_state(app).await;
            return;
        }

        let res = fetch_live_streams_by_ids(&self.http, &client_id, &access_token, &enabled_ids).await;
        let active_ended = match res {
            Ok(live_map) => {
                let mut st = self.inner.lock().await;
                let now_ms = now_epoch_millis();
                let mut events_to_record: Vec<(String, String, String, String, StreamEventType)> = Vec::new();
                for ch in &mut st.channels {
                    let prev_status = ch.live_status;
                    let prev_stream_id = ch.stream_id.clone();
                    if let Some(live) = live_map.get(&ch.broadcaster_id) {
                        let newly_started = prev_status != LiveStatus::Live
                            || prev_stream_id.as_deref() != Some(live.id.as_str());
                        if newly_started {
                            events_to_record.push((
                                ch.broadcaster_id.clone(),
                                ch.display_name.clone(),
                                ch.login_name.clone(),
                                if live.title.is_empty() {
                                    "Live Stream".into()
                                } else {
                                    live.title.clone()
                                },
                                StreamEventType::Started,
                            ));
                        }
                        ch.live_status = LiveStatus::Live;
                        ch.stream_title = Some(live.title.clone());
                        ch.stream_id = Some(live.id.clone());
                    } else if ch.enabled {
                        if prev_status == LiveStatus::Live {
                            events_to_record.push((
                                ch.broadcaster_id.clone(),
                                ch.display_name.clone(),
                                ch.login_name.clone(),
                                ch.stream_title.clone().unwrap_or_else(|| "Stream Ended".into()),
                                StreamEventType::Ended,
                            ));
                        }
                        ch.live_status = LiveStatus::Offline;
                        ch.stream_title = None;
                        ch.stream_id = None;
                    }
                }
                for (bid, bname, blogin, title, ev_type) in events_to_record {
                    st.record_stream_event(&bid, &bname, &blogin, &title, ev_type, now_ms);
                }
                let mut prioritized: Vec<MonitoredChannel> =
                    st.channels.iter().filter(|c| c.enabled).cloned().collect();
                prioritized.sort_by(|a, b| b.priority.cmp(&a.priority));

                let default_mins = st.settings.default_duration_minutes;
                for ch in prioritized {
                    let Some(live) = live_map.get(&ch.broadcaster_id) else {
                        continue;
                    };
                    // Never auto-queue a stream the user previously skipped or stopped
                    if st.is_dismissed(&live.id) {
                        continue;
                    }
                    if !st.seen_broadcast_ids.insert(live.id.clone()) {
                        continue;
                    }
                    st.live_queue.push(QueueEntry {
                        id: next_id("q"),
                        kind: StreamKind::Live,
                        broadcaster_id: ch.broadcaster_id,
                        broadcaster_name: ch.display_name,
                        broadcaster_login: ch.login_name.clone(),
                        title: if live.title.is_empty() {
                            "Live Stream".into()
                        } else {
                            live.title.clone()
                        },
                        url: format!("https://www.twitch.tv/{}", ch.login_name),
                        duration_minutes: ch.duration_override_minutes.unwrap_or(default_mins),
                        source_id: live.id.clone(),
                    });
                }
                let ended = matches!(
                    &st.active,
                    Some(a) if a.kind == StreamKind::Live && !live_map.contains_key(&a.broadcaster_id)
                );
                let now_s = now_epoch_secs();
                if now_s.saturating_sub(st.last_status_notice_epoch_secs) >= 300 {
                    st.last_status_notice_epoch_secs = now_s;
                    st.status_msg = format!(
                        "Checked {} channel(s) — {} live.",
                        enabled_ids.len(),
                        live_map.len()
                    );
                }
                ended
            }
            Err(e) => {
                let mut st = self.inner.lock().await;
                for ch in &mut st.channels {
                    ch.live_status = LiveStatus::Unknown;
                }
                st.status_msg = format!("Status check degraded (kept Unknown): {e}");
                false
            }
        };

        if active_ended {
            self.complete_session(app, "BROADCAST_ENDED_DURING_PLAYBACK")
                .await;
        } else {
            self.persist().await;
            self.maybe_auto_start(app).await;
            self.emit_state(app).await;
        }
    }

    pub async fn maybe_auto_start(&self, app: &AppHandle) {
        let viewer_open = app.get_webview(VIEWER_WINDOW_LABEL).is_some();
        let (next, destroy) = {
            let mut st = self.inner.lock().await;
            if !st.monitoring || !st.settings.auto_start_queue || st.active.is_some() {
                return;
            }
            let next = st.pop_next_entry();
            let destroy = next.is_none() && st.settings.destroy_viewer_when_idle && viewer_open;
            (next, destroy)
        };
        if let Some(entry) = next {
            self.launch_entry(app, entry, false).await;
        } else if destroy {
            self.shut_down_viewer(app).await;
        }
    }

    pub async fn add_channel(&self, app: &AppHandle, input: String) {
        let Some(login) = extract_login(&input) else {
            let mut st = self.inner.lock().await;
            st.status_msg = "Enter a valid Twitch login or URL.".into();
            drop(st);
            self.emit_state(app).await;
            return;
        };
        let (client_id, access_token) = {
            let mut st = self.inner.lock().await;
            let Some(ref tokens) = st.tokens else {
                st.status_msg = "Connect Twitch first.".into();
                drop(st);
                self.emit_state(app).await;
                return;
            };
            if st.channels.iter().any(|c| c.login_name == login) {
                st.status_msg = "Channel already added.".into();
                drop(st);
                self.emit_state(app).await;
                return;
            }
            (st.settings.twitch_client_id.trim().to_string(), tokens.access_token.clone())
        };
        match fetch_user_by_login(&self.http, &client_id, &access_token, &login).await {
            Ok(ch) => {
                let name = ch.display_name.clone();
                let mut st = self.inner.lock().await;
                st.channels.push(ch);
                st.status_msg = format!("Added {name}.");
                drop(st);
                self.persist().await;
            }
            Err(e) => {
                let mut st = self.inner.lock().await;
                st.status_msg = e;
            }
        }
        self.emit_state(app).await;
    }

    pub async fn import_followed(&self, app: &AppHandle) {
        let (client_id, access_token, user_id) = {
            let mut st = self.inner.lock().await;
            let (Some(ref tokens), Some(ref acc)) = (&st.tokens, &st.account) else {
                st.status_msg = "Connect Twitch first.".into();
                drop(st);
                self.emit_state(app).await;
                return;
            };
            (
                st.settings.twitch_client_id.trim().to_string(),
                tokens.access_token.clone(),
                acc.user_id.clone(),
            )
        };
        match fetch_followed_channels(&self.http, &client_id, &access_token, &user_id).await {
            Ok(followed) => {
                let mut st = self.inner.lock().await;
                let existing: HashSet<String> =
                    st.channels.iter().map(|c| c.broadcaster_id.clone()).collect();
                let added: Vec<MonitoredChannel> = followed
                    .into_iter()
                    .filter(|c| !existing.contains(&c.broadcaster_id))
                    .map(|mut c| {
                        c.enabled = false;
                        c
                    })
                    .collect();
                let count = added.len();
                st.channels.extend(added);
                st.status_msg = format!("Imported {count} followed channel(s) below (disabled).");
                drop(st);
                self.persist().await;
            }
            Err(e) => {
                let mut st = self.inner.lock().await;
                st.status_msg = e;
            }
        }
        self.emit_state(app).await;
    }

    pub async fn load_channel_vods(&self, app: &AppHandle, channel_id: String, count: u32) -> bool {
        let (client_id, access_token, ch) = {
            let mut st = self.inner.lock().await;
            let Some(ref tokens) = st.tokens else {
                st.status_msg = "Connect Twitch first.".into();
                drop(st);
                self.emit_state(app).await;
                return false;
            };
            let Some(ch) = st.channels.iter().find(|c| c.id == channel_id).cloned() else {
                return false;
            };
            (st.settings.twitch_client_id.trim().to_string(), tokens.access_token.clone(), ch)
        };
        let requested = count.clamp(1, 100);
        match fetch_recent_vods(
            &self.http,
            &client_id,
            &access_token,
            &ch.broadcaster_id,
            &ch.display_name,
            &ch.login_name,
            requested,
        )
        .await
        {
            Ok(list) => {
                let mut st = self.inner.lock().await;
                if list.is_empty() {
                    st.status_msg = format!("No VODs found for {}.", ch.display_name);
                } else {
                    let fetched_count = list.len();
                    for v in list.into_iter().rev() {
                        st.vods.retain(|existing| existing.id != v.id);
                        st.vods.insert(0, v);
                    }
                    st.status_msg = format!(
                        "Added {fetched_count} VOD(s) for {} to VODs tab.",
                        ch.display_name
                    );
                }
                drop(st);
                self.emit_state(app).await;
                true
            }
            Err(e) => {
                let mut st = self.inner.lock().await;
                st.status_msg = e;
                drop(st);
                self.emit_state(app).await;
                false
            }
        }
    }

    pub async fn save_bookmark(
        &self,
        app: &AppHandle,
        kind: StreamKind,
        broadcaster_id: String,
        broadcaster_name: String,
        broadcaster_login: String,
        title: String,
        url: String,
    ) {
        {
            let mut st = self.inner.lock().await;
            if st.saved_streams.iter().any(|s| s.url == url) {
                st.status_msg = "Stream already saved.".into();
                drop(st);
                self.emit_state(app).await;
                return;
            }
            st.saved_streams.insert(
                0,
                SavedStream {
                    id: next_id("saved"),
                    kind,
                    broadcaster_id,
                    broadcaster_name,
                    broadcaster_login,
                    title: title.clone(),
                    url,
                    saved_at: now_epoch_millis(),
                },
            );
            st.status_msg = format!("Saved '{title}' to Catch-Up bookmarks.");
        }
        self.persist().await;
        self.emit_state(app).await;
    }

    pub async fn check_updates(&self, app: &AppHandle) {
        let (repo, token, beta) = {
            let st = self.inner.lock().await;
            let r = if st.settings.github_repo.trim().is_empty() {
                DEFAULT_GITHUB_REPO.to_string()
            } else {
                st.settings.github_repo.clone()
            };
            (r, st.settings.github_token.clone(), st.settings.beta_channel)
        };
        let token_opt = if token.trim().is_empty() {
            None
        } else {
            Some(token.as_str())
        };
        match check_github_release(&repo, APP_VERSION, beta, token_opt).await {
            Ok(info) => {
                let mut st = self.inner.lock().await;
                st.status_msg = match &info {
                    Some(u) => format!("Update available: v{}", u.version),
                    None => "You are up to date.".into(),
                };
                st.update_info = info.map(|u| UpdateInfoDto {
                    version: u.version,
                    asset_name: u.asset_name,
                    download_url: u.download_url,
                    expected_sha256: u.expected_sha256,
                    prerelease: u.prerelease,
                    release_notes: u.release_notes,
                });
            }
            Err(e) => {
                let mut st = self.inner.lock().await;
                st.status_msg = e;
            }
        }
        self.emit_state(app).await;
    }

    pub async fn apply_update(&self, app: &AppHandle) {
        let (info, token) = {
            let mut st = self.inner.lock().await;
            let Some(u) = st.update_info.clone() else {
                st.status_msg = "No update ready. Click Check first.".into();
                drop(st);
                self.emit_state(app).await;
                return;
            };
            st.status_msg = format!("Downloading & verifying v{}…", u.version);
            (u, st.settings.github_token.clone())
        };
        self.emit_state(app).await;

        let token_opt = if token.trim().is_empty() {
            None
        } else {
            Some(token.as_str())
        };
        match download_and_launch_update(
            &info.download_url,
            &info.asset_name,
            info.expected_sha256.as_deref(),
            APP_VERSION,
            token_opt,
        )
        .await
        {
            Ok(()) => {
                Self::destroy_login_window(app);
                Self::destroy_viewer_window(app);
                app.exit(0);
            }
            Err(e) => {
                let mut st = self.inner.lock().await;
                st.status_msg = e;
                drop(st);
                self.emit_state(app).await;
            }
        }
    }

    pub async fn disconnect_twitch(&self, app: &AppHandle) {
        {
            let mut st = self.inner.lock().await;
            st.device_poll_gen += 1;
            st.device_code = None;
            st.tokens = None;
            st.account = None;
            st.monitoring = false;
            st.status_msg = "Disconnected from Twitch.".into();
        }
        Self::destroy_login_window(app);
        Self::destroy_viewer_window(app);
        self.persist().await;
        self.emit_state(app).await;
    }

    pub async fn clear_all_data(&self, app: &AppHandle) {
        clear_persisted();
        {
            let mut st = self.inner.lock().await;
            *st = InnerState::from_persisted(PersistedData::default());
            st.status_msg = "All local data cleared.".into();
        }
        Self::destroy_login_window(app);
        Self::destroy_viewer_window(app);
        self.emit_state(app).await;
    }

    pub async fn collect_missed_vods_24h(&self, app: &AppHandle) {
        let Some((client_id, access_token)) = self.ensure_fresh_token().await else {
            let mut st = self.inner.lock().await;
            st.status_msg = "Connect Twitch first.".into();
            drop(st);
            self.emit_state(app).await;
            return;
        };
        let enabled_channels: Vec<MonitoredChannel> = {
            let st = self.inner.lock().await;
            st.channels.iter().filter(|c| c.enabled).cloned().collect()
        };
        if enabled_channels.is_empty() {
            return;
        }
        let now_s = now_epoch_secs();
        let cutoff_s = now_s.saturating_sub(24 * 60 * 60);
        let mut added_count = 0usize;

        for ch in enabled_channels {
            let Ok(list) = fetch_recent_vods(
                &self.http,
                &client_id,
                &access_token,
                &ch.broadcaster_id,
                &ch.display_name,
                &ch.login_name,
                1,
            )
            .await
            else {
                continue;
            };
            let Some(v) = list.into_iter().next() else {
                continue;
            };
            let created_s = parse_rfc3339_to_epoch_secs(&v.created_at).unwrap_or(0);
            if created_s < cutoff_s {
                continue;
            }
            let created_ms = created_s.saturating_mul(1000);
            let mut st = self.inner.lock().await;
            // Record in Last 24h events if not already present for this broadcaster within ~5 min
            let has_ev = st.stream_events.iter().any(|e| {
                e.broadcaster_id == ch.broadcaster_id
                    && e.event_type == StreamEventType::Started
                    && e.at.abs_diff(created_ms) < 300_000
            });
            if !has_ev {
                st.record_stream_event(
                    &ch.broadcaster_id,
                    &ch.display_name,
                    &ch.login_name,
                    &v.title,
                    StreamEventType::Started,
                    created_ms,
                );
            }
            // Add to VOD watch list unless already queued or previously skipped/watched
            let already_queued = st.vod_queue.iter().any(|q| q.source_id == v.id);
            if !already_queued && !st.is_dismissed(&v.id) {
                let dur = ch
                    .duration_override_minutes
                    .unwrap_or(st.settings.default_duration_minutes);
                st.vod_queue.push(QueueEntry {
                    id: next_id("vq"),
                    kind: StreamKind::Vod,
                    broadcaster_id: v.broadcaster_id,
                    broadcaster_name: v.broadcaster_name,
                    broadcaster_login: v.broadcaster_login,
                    title: v.title,
                    url: v.url,
                    duration_minutes: dur,
                    source_id: v.id,
                });
                added_count += 1;
            }
        }

        {
            let mut st = self.inner.lock().await;
            st.status_msg = if added_count > 0 {
                format!("Added {added_count} missed VOD(s) from the last 24h to VOD Watch List.")
            } else {
                "Checked last 24h — no new missed VODs.".into()
            };
        }
        self.persist().await;
        self.emit_state(app).await;
    }

    pub fn spawn_background_loop(self, app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            self.validate_saved_tokens(&app).await;
            let should_collect = {
                let st = self.inner.lock().await;
                st.settings.auto_collect_missed_vods && st.tokens.is_some()
            };
            if should_collect {
                self.collect_missed_vods_24h(&app).await;
            }
            let mut tick_count: u64 = 0;
            let mut last_viewer_open = app.get_webview(VIEWER_WINDOW_LABEL).is_some();
            let mut last_login_open = app.get_webview(LOGIN_WINDOW_LABEL).is_some();
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                tick_count += 1;

                // 1) Session timer tick
                let mut timer_completed = false;
                let mut ui_dirty = false;
                {
                    let mut st = self.inner.lock().await;
                    if st.timer_running {
                        if let Some(ref active) = st.active {
                            let target = active.duration_minutes.saturating_mul(60);
                            st.elapsed_sec = st.elapsed_sec.saturating_add(1);
                            ui_dirty = true;
                            if st.elapsed_sec >= target {
                                st.elapsed_sec = target;
                                timer_completed = true;
                            }
                        }
                    }
                }
                if timer_completed {
                    self.complete_session(&app, "SESSION_COMPLETED_TIMER").await;
                } else if ui_dirty {
                    self.emit_state(&app).await;
                }

                // 2) Live channel monitoring poll (runs consistently even in system tray)
                let should_poll = {
                    let st = self.inner.lock().await;
                    if st.monitoring
                        && st.tokens.is_some()
                        && !st.settings.twitch_client_id.trim().is_empty()
                    {
                        let interval = st.settings.polling_interval_seconds.max(30) as u64;
                        now_epoch_secs().saturating_sub(st.last_poll_epoch_secs) >= interval
                    } else {
                        false
                    }
                };
                if should_poll {
                    self.refresh_live_statuses(&app).await;
                }

                // 3) Auto-start queue + only emit when embedded webview state changes
                if tick_count % 3 == 0 {
                    self.maybe_auto_start(&app).await;
                    let viewer_open = app.get_webview(VIEWER_WINDOW_LABEL).is_some();
                    let login_open = app.get_webview(LOGIN_WINDOW_LABEL).is_some();
                    if viewer_open != last_viewer_open || login_open != last_login_open {
                        last_viewer_open = viewer_open;
                        last_login_open = login_open;
                        self.emit_state(&app).await;
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(id: &str, kind: StreamKind) -> QueueEntry {
        QueueEntry {
            id: id.into(),
            kind,
            broadcaster_id: "1".into(),
            broadcaster_name: "Streamer".into(),
            broadcaster_login: "streamer".into(),
            title: "Title".into(),
            url: "https://www.twitch.tv/streamer".into(),
            duration_minutes: 15,
            source_id: format!("src-{id}"),
        }
    }

    #[test]
    fn queue_prefers_live_then_optional_vod() {
        let mut st = InnerState::from_persisted(PersistedData::default());
        st.vod_queue.push(sample_entry("v1", StreamKind::Vod));
        // Auto-play VODs defaults to false
        assert!(st.pop_next_entry().is_none());
        // Live always pops first
        st.live_queue.push(sample_entry("l1", StreamKind::Live));
        assert_eq!(st.pop_next_entry().unwrap().id, "l1");
        // Enabling VOD catch-up pops the VOD
        st.settings.auto_play_catch_up_vods = true;
        assert_eq!(st.pop_next_entry().unwrap().id, "v1");
    }

    #[test]
    fn history_is_capped_at_50() {
        let mut st = InnerState::from_persisted(PersistedData::default());
        let entry = sample_entry("e1", StreamKind::Live);
        for i in 0..60 {
            st.push_history(&entry, &format!("R{i}"));
        }
        assert_eq!(st.history.len(), 50);
        assert_eq!(st.history[0].reason, "R59");
    }

    #[test]
    fn dismissed_sources_persist_and_skip_auto_play() {
        let mut st = InnerState::from_persisted(PersistedData::default());
        st.settings.auto_play_catch_up_vods = true;
        st.vod_queue.push(sample_entry("v1", StreamKind::Vod));
        st.vod_queue.push(sample_entry("v2", StreamKind::Vod));
        st.dismiss_source("src-v1");
        let persisted = st.to_persisted();
        let mut restored = InnerState::from_persisted(persisted);
        assert!(restored.is_dismissed("src-v1"));
        assert!(restored.seen_broadcast_ids.contains("src-v1"));
        assert_eq!(restored.pop_next_entry().unwrap().id, "v2");
        restored.undismiss_source("src-v1");
        assert!(!restored.is_dismissed("src-v1"));
    }

    #[test]
    fn stream_events_prune_older_than_24_hours() {
        let mut st = InnerState::from_persisted(PersistedData::default());
        let now = now_epoch_millis();
        st.record_stream_event(
            "1",
            "OldStreamer",
            "old",
            "Old Stream",
            StreamEventType::Started,
            now.saturating_sub(TWENTY_FOUR_HOURS_MS + 60_000),
        );
        st.record_stream_event(
            "2",
            "FreshStreamer",
            "fresh",
            "Fresh Stream",
            StreamEventType::Started,
            now.saturating_sub(3_600_000),
        );
        assert_eq!(st.stream_events.len(), 1);
        assert_eq!(st.stream_events[0].broadcaster_name, "FreshStreamer");
    }
}
