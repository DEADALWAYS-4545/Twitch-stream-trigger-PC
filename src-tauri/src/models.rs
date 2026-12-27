use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn now_epoch_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn next_id(prefix: &str) -> String {
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{seq}", now_epoch_millis())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LiveStatus {
    Live,
    Offline,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelOrigin {
    Manual,
    Followed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamKind {
    Live,
    #[serde(rename = "VOD")]
    Vod,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwitchAccount {
    pub user_id: String,
    pub login: String,
    pub display_name: String,
    #[serde(default)]
    pub profile_image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at_epoch_seconds: u64,
    #[serde(default)]
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitoredChannel {
    pub id: String,
    pub broadcaster_id: String,
    pub login_name: String,
    pub display_name: String,
    pub priority: i32,
    pub enabled: bool,
    pub duration_override_minutes: Option<u32>,
    pub live_status: LiveStatus,
    #[serde(default)]
    pub stream_title: Option<String>,
    #[serde(default)]
    pub stream_id: Option<String>,
    pub origin: ChannelOrigin,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VodItem {
    pub id: String,
    pub broadcaster_id: String,
    pub broadcaster_name: String,
    pub broadcaster_login: String,
    pub title: String,
    pub duration: String,
    pub url: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedStream {
    pub id: String,
    pub kind: StreamKind,
    pub broadcaster_id: String,
    pub broadcaster_name: String,
    pub broadcaster_login: String,
    pub title: String,
    pub url: String,
    pub saved_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueEntry {
    pub id: String,
    pub kind: StreamKind,
    pub broadcaster_id: String,
    pub broadcaster_name: String,
    pub broadcaster_login: String,
    pub title: String,
    pub url: String,
    pub duration_minutes: u32,
    pub source_id: String,
}

pub const TWENTY_FOUR_HOURS_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamEventType {
    Started,
    Ended,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamEvent {
    pub id: String,
    pub broadcaster_id: String,
    pub broadcaster_name: String,
    pub broadcaster_login: String,
    pub title: String,
    pub event_type: StreamEventType,
    pub at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub broadcaster_name: String,
    pub title: String,
    pub kind: StreamKind,
    pub reason: String,
    pub at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub twitch_client_id: String,
    #[serde(default = "default_redirect_uri")]
    pub redirect_uri: String,
    #[serde(default = "default_duration_minutes")]
    pub default_duration_minutes: u32,
    #[serde(default = "default_poll_seconds")]
    pub polling_interval_seconds: u32,
    #[serde(default = "default_true")]
    pub auto_start_queue: bool,
    #[serde(default)]
    pub auto_play_catch_up_vods: bool,
    #[serde(default = "default_true")]
    pub destroy_viewer_when_idle: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default = "default_true")]
    pub auto_collect_missed_vods: bool,
    #[serde(default = "default_github_repo")]
    pub github_repo: String,
    #[serde(default)]
    pub github_token: String,
    #[serde(default)]
    pub beta_channel: bool,
}

pub fn default_github_repo() -> String {
    "DEADALWAYS-4545/Twitch-stream-trigger-PC".to_string()
}

pub fn default_redirect_uri() -> String {
    "http://localhost:17563/callback".to_string()
}

fn default_duration_minutes() -> u32 {
    15
}
fn default_poll_seconds() -> u32 {
    60
}
fn default_true() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            twitch_client_id: String::new(),
            redirect_uri: default_redirect_uri(),
            default_duration_minutes: default_duration_minutes(),
            polling_interval_seconds: default_poll_seconds(),
            auto_start_queue: true,
            auto_play_catch_up_vods: false,
            destroy_viewer_when_idle: true,
            close_to_tray: true,
            auto_collect_missed_vods: true,
            github_repo: default_github_repo(),
            github_token: String::new(),
            beta_channel: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCodePrompt {
    pub user_code: String,
    pub verification_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfoDto {
    pub version: String,
    pub asset_name: String,
    pub download_url: String,
    pub expected_sha256: Option<String>,
    pub prerelease: bool,
    #[serde(default)]
    pub release_notes: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedData {
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(default)]
    pub tokens: Option<StoredTokens>,
    #[serde(default)]
    pub channels: Vec<MonitoredChannel>,
    #[serde(default)]
    pub saved_streams: Vec<SavedStream>,
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
    #[serde(default)]
    pub vod_queue: Vec<QueueEntry>,
    #[serde(default)]
    pub dismissed_source_ids: Vec<String>,
    #[serde(default)]
    pub stream_events: Vec<StreamEvent>,
    #[serde(default)]
    pub monitoring: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub app_version: String,
    pub settings: AppSettings,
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
    pub viewer_open: bool,
    pub login_open: bool,
    pub monitoring: bool,
    pub device_code: Option<DeviceCodePrompt>,
    pub status_msg: String,
    pub update_info: Option<UpdateInfoDto>,
}
