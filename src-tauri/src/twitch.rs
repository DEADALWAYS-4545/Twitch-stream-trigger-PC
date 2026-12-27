use crate::models::{
    next_id, now_epoch_secs, ChannelOrigin, LiveStatus, MonitoredChannel, StoredTokens,
    TwitchAccount, VodItem,
};
use reqwest::Client;
use serde_json::Value;
use std::collections::HashMap;

pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub interval: u64,
}

pub enum DevicePollResult {
    Ok(StoredTokens),
    Pending,
    SlowDown,
    Denied,
    Expired,
}

#[derive(Debug, Clone)]
pub struct LiveStreamInfo {
    pub id: String,
    pub title: String,
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = &input[i + 1..i + 3];
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn build_implicit_auth_url(client_id: &str, redirect_uri: &str, state: &str) -> String {
    format!(
        "https://id.twitch.tv/oauth2/authorize?response_type=token&client_id={}&redirect_uri={}&scope={}&state={}",
        url_encode(client_id.trim()),
        url_encode(redirect_uri.trim()),
        url_encode("user:read:follows"),
        url_encode(state)
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum RedirectOutcome {
    Token {
        access_token: String,
        scopes: Vec<String>,
    },
    Error(String),
}

fn parse_kv_pairs(s: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in s.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.insert(url_decode(k), url_decode(v));
    }
    map
}

/// Checks whether `nav_url` is an OAuth callback for `redirect_uri`.
/// Returns `None` for normal Twitch login/consent pages so navigation continues.
pub fn parse_oauth_redirect(
    nav_url: &str,
    redirect_uri: &str,
    expected_state: &str,
) -> Option<RedirectOutcome> {
    let base = redirect_uri.trim().trim_end_matches('/');
    let matches_prefix = nav_url == base
        || nav_url.starts_with(&format!("{base}/"))
        || nav_url.starts_with(&format!("{base}?"))
        || nav_url.starts_with(&format!("{base}#"));
    if !matches_prefix {
        return None;
    }

    let (without_frag, frag) = nav_url.split_once('#').unwrap_or((nav_url, ""));
    let (_, query) = without_frag.split_once('?').unwrap_or((without_frag, ""));

    let mut params = parse_kv_pairs(query);
    if !frag.is_empty() {
        for (k, v) in parse_kv_pairs(frag) {
            params.insert(k, v);
        }
    }

    if let Some(err) = params.get("error") {
        let desc = params
            .get("error_description")
            .cloned()
            .unwrap_or_else(|| err.clone());
        return Some(RedirectOutcome::Error(format!("Twitch sign-in failed: {desc}")));
    }

    let Some(token) = params.get("access_token").filter(|t| !t.is_empty()) else {
        return Some(RedirectOutcome::Error(
            "Redirect did not include an access token.".into(),
        ));
    };

    if params.get("state").map(String::as_str) != Some(expected_state) {
        return Some(RedirectOutcome::Error(
            "Security state mismatch during Twitch sign-in.".into(),
        ));
    }

    let scopes = params
        .get("scope")
        .map(|s| s.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        .unwrap_or_else(|| vec!["user:read:follows".into()]);

    Some(RedirectOutcome::Token {
        access_token: token.clone(),
        scopes,
    })
}

pub fn extract_login(input: &str) -> Option<String> {
    let mut s = input.trim().trim_end_matches('/');
    for prefix in ["https://", "http://", "HTTPS://", "HTTP://"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
    }
    for prefix in ["www.", "m.", "WWW.", "M."] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
    }
    if s.len() >= 10 && s[..10].eq_ignore_ascii_case("twitch.tv/") {
        s = &s[10..];
    }
    let clean = s.split('/').next()?.split('?').next()?.trim();
    if (2..=25).contains(&clean.len())
        && clean.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        Some(clean.to_ascii_lowercase())
    } else {
        None
    }
}

pub fn is_allowed_twitch_url(url: &str) -> bool {
    url.starts_with("https://www.twitch.tv/") || url.starts_with("https://twitch.tv/")
}

pub async fn request_device_code(
    client: &Client,
    client_id: &str,
) -> Result<DeviceCodeResponse, String> {
    let form = [
        ("client_id", client_id.trim()),
        ("scopes", "user:read:follows"),
    ];
    let resp = client
        .post("https://id.twitch.tv/oauth2/device")
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;

    let status = resp.status().as_u16();
    let body: Value = resp.json().await.unwrap_or_else(|_| Value::Null);
    if status != 200 {
        return Err(format!(
            "Device code failed (HTTP {status}). Check your Public Client ID."
        ));
    }

    let device_code = body["device_code"]
        .as_str()
        .ok_or("Missing device_code in Twitch response")?
        .to_string();
    let user_code = body["user_code"]
        .as_str()
        .ok_or("Missing user_code in Twitch response")?
        .to_string();
    let verification_uri = body["verification_uri"]
        .as_str()
        .ok_or("Missing verification_uri in Twitch response")?
        .to_string();
    let interval = body["interval"].as_u64().unwrap_or(5).max(5);

    Ok(DeviceCodeResponse {
        device_code,
        user_code,
        verification_uri,
        interval,
    })
}

pub async fn poll_device_token(
    client: &Client,
    client_id: &str,
    device_code: &str,
) -> Result<DevicePollResult, String> {
    let form = [
        ("client_id", client_id.trim()),
        ("scopes", "user:read:follows"),
        ("device_code", device_code),
        (
            "grant_type",
            "urn:ietf:params:oauth:grant-type:device_code",
        ),
    ];
    let resp = client
        .post("https://id.twitch.tv/oauth2/token")
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;

    let status = resp.status().as_u16();
    let body: Value = resp.json().await.unwrap_or_else(|_| Value::Null);
    if status == 200 {
        let expires_in = body["expires_in"].as_u64().unwrap_or(14400);
        let scopes = body["scope"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| vec!["user:read:follows".into()]);
        return Ok(DevicePollResult::Ok(StoredTokens {
            access_token: body["access_token"].as_str().unwrap_or("").to_string(),
            refresh_token: body["refresh_token"].as_str().unwrap_or("").to_string(),
            expires_at_epoch_seconds: now_epoch_secs() + expires_in,
            scopes,
        }));
    }

    let msg = body["message"].as_str().unwrap_or("").to_ascii_lowercase();
    if msg.contains("authorization_pending") {
        Ok(DevicePollResult::Pending)
    } else if msg.contains("slow_down") {
        Ok(DevicePollResult::SlowDown)
    } else if msg.contains("access_denied") {
        Ok(DevicePollResult::Denied)
    } else if msg.contains("expired") || msg.contains("invalid device code") {
        Ok(DevicePollResult::Expired)
    } else if msg.is_empty() {
        Err(format!("Polling error (HTTP {status})"))
    } else {
        Err(msg)
    }
}

pub async fn refresh_tokens(
    client: &Client,
    client_id: &str,
    refresh_token: &str,
) -> Option<StoredTokens> {
    let form = [
        ("client_id", client_id.trim()),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
    ];
    let resp = client
        .post("https://id.twitch.tv/oauth2/token")
        .form(&form)
        .send()
        .await
        .ok()?;
    if resp.status().as_u16() != 200 {
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    let expires_in = body["expires_in"].as_u64().unwrap_or(14400);
    let scopes = body["scope"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(StoredTokens {
        access_token: body["access_token"].as_str()?.to_string(),
        refresh_token: body["refresh_token"].as_str()?.to_string(),
        expires_at_epoch_seconds: now_epoch_secs() + expires_in,
        scopes,
    })
}

async fn helix_get(
    client: &Client,
    url: &str,
    client_id: &str,
    access_token: &str,
) -> Result<(u16, Value), String> {
    if !url.starts_with("https://api.twitch.tv/helix/") {
        return Err("Only official Twitch Helix HTTPS endpoints are permitted.".into());
    }
    let resp = client
        .get(url)
        .header("Client-Id", client_id.trim())
        .header("Authorization", format!("Bearer {access_token}"))
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;
    let status = resp.status().as_u16();
    let body: Value = resp.json().await.unwrap_or_else(|_| Value::Null);
    Ok((status, body))
}

pub async fn validate_token_full(
    client: &Client,
    client_id: &str,
    access_token: &str,
) -> Option<(TwitchAccount, u64)> {
    let val = client
        .get("https://id.twitch.tv/oauth2/validate")
        .header("Authorization", format!("OAuth {access_token}"))
        .send()
        .await
        .ok()?;
    if val.status().as_u16() != 200 {
        return None;
    }
    let val_body: Value = val.json().await.ok()?;
    let expires_in = val_body["expires_in"].as_u64().unwrap_or(14400);
    let fallback_user_id = val_body["user_id"].as_str().unwrap_or("").to_string();
    let fallback_login = val_body["login"].as_str().unwrap_or("").to_string();

    let profile = helix_get(
        client,
        "https://api.twitch.tv/helix/users",
        client_id,
        access_token,
    )
    .await
    .ok();
    let u = profile
        .as_ref()
        .and_then(|(_, body)| body["data"].as_array())
        .and_then(|arr| arr.first());

    let account = TwitchAccount {
        user_id: u
            .and_then(|x| x["id"].as_str())
            .map(str::to_string)
            .unwrap_or(fallback_user_id),
        login: u
            .and_then(|x| x["login"].as_str())
            .map(str::to_string)
            .unwrap_or_else(|| fallback_login.clone()),
        display_name: u
            .and_then(|x| x["display_name"].as_str())
            .map(str::to_string)
            .unwrap_or(fallback_login),
        profile_image_url: u
            .and_then(|x| x["profile_image_url"].as_str())
            .map(str::to_string),
    };
    Some((account, expires_in))
}

pub async fn validate_and_fetch_account(
    client: &Client,
    client_id: &str,
    access_token: &str,
) -> Option<TwitchAccount> {
    validate_token_full(client, client_id, access_token)
        .await
        .map(|(acc, _)| acc)
}

pub async fn fetch_user_by_login(
    client: &Client,
    client_id: &str,
    access_token: &str,
    login: &str,
) -> Result<MonitoredChannel, String> {
    let url = format!(
        "https://api.twitch.tv/helix/users?login={}",
        url_encode(login)
    );
    let (status, body) = helix_get(client, &url, client_id, access_token).await?;
    if status != 200 {
        return Err(format!("Helix error (HTTP {status})"));
    }
    let u = body["data"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| format!("Channel '{login}' not found on Twitch."))?;
    Ok(MonitoredChannel {
        id: next_id("ch"),
        broadcaster_id: u["id"].as_str().unwrap_or("").to_string(),
        login_name: u["login"].as_str().unwrap_or(login).to_string(),
        display_name: u["display_name"].as_str().unwrap_or(login).to_string(),
        priority: 3,
        enabled: true,
        duration_override_minutes: None,
        live_status: LiveStatus::Unknown,
        stream_title: None,
        stream_id: None,
        origin: ChannelOrigin::Manual,
    })
}

pub async fn fetch_followed_channels(
    client: &Client,
    client_id: &str,
    access_token: &str,
    user_id: &str,
) -> Result<Vec<MonitoredChannel>, String> {
    let mut out = Vec::new();
    let mut cursor = String::new();
    loop {
        let mut url = format!(
            "https://api.twitch.tv/helix/channels/followed?user_id={}&first=100",
            url_encode(user_id)
        );
        if !cursor.is_empty() {
            url.push_str(&format!("&after={}", url_encode(&cursor)));
        }
        let (status, body) = helix_get(client, &url, client_id, access_token).await?;
        if status != 200 {
            return Err(format!("Failed to import followed channels (HTTP {status})"));
        }
        if let Some(arr) = body["data"].as_array() {
            for c in arr {
                out.push(MonitoredChannel {
                    id: next_id("ch"),
                    broadcaster_id: c["broadcaster_id"].as_str().unwrap_or("").to_string(),
                    login_name: c["broadcaster_login"].as_str().unwrap_or("").to_string(),
                    display_name: c["broadcaster_name"].as_str().unwrap_or("").to_string(),
                    priority: 2,
                    enabled: true,
                    duration_override_minutes: None,
                    live_status: LiveStatus::Unknown,
                    stream_title: None,
                    stream_id: None,
                    origin: ChannelOrigin::Followed,
                });
            }
        }
        cursor = body["pagination"]["cursor"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if cursor.is_empty() {
            break;
        }
    }
    Ok(out)
}

pub async fn fetch_live_streams_by_ids(
    client: &Client,
    client_id: &str,
    access_token: &str,
    broadcaster_ids: &[String],
) -> Result<HashMap<String, LiveStreamInfo>, String> {
    let mut map = HashMap::new();
    for chunk in broadcaster_ids.chunks(100) {
        let qs = chunk
            .iter()
            .map(|id| format!("user_id={}", url_encode(id)))
            .collect::<Vec<_>>()
            .join("&");
        let url = format!("https://api.twitch.tv/helix/streams?{qs}&first=100");
        let (status, body) = helix_get(client, &url, client_id, access_token).await?;
        if status != 200 {
            return Err(format!("Helix streams failed (HTTP {status})"));
        }
        if let Some(arr) = body["data"].as_array() {
            for s in arr {
                if let (Some(uid), Some(id)) = (s["user_id"].as_str(), s["id"].as_str()) {
                    map.insert(
                        uid.to_string(),
                        LiveStreamInfo {
                            id: id.to_string(),
                            title: s["title"].as_str().unwrap_or("").to_string(),
                        },
                    );
                }
            }
        }
    }
    Ok(map)
}

/// Parses a Twitch RFC 3339 timestamp like "2026-12-27T14:30:00Z" into Unix epoch seconds.
pub fn parse_rfc3339_to_epoch_secs(ts: &str) -> Option<u64> {
    let s = ts.trim().strip_suffix('Z')?;
    let (date, time) = s.split_once('T')?;
    let mut dp = date.split('-');
    let y: i64 = dp.next()?.parse().ok()?;
    let m: u32 = dp.next()?.parse().ok()?;
    let d: u32 = dp.next()?.parse().ok()?;
    let time_core = time.split('.').next()?;
    let mut tp = time_core.split(':');
    let hh: u64 = tp.next()?.parse().ok()?;
    let mm: u64 = tp.next()?.parse().ok()?;
    let ss: u64 = tp.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's civil-from-days inverse algorithm (days since 1970-01-01)
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + (doe as i64) - 719468;
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86400 + hh * 3600 + mm * 60 + ss)
}

pub async fn fetch_recent_vods(
    client: &Client,
    client_id: &str,
    access_token: &str,
    broadcaster_id: &str,
    broadcaster_name: &str,
    broadcaster_login: &str,
    count: u32,
) -> Result<Vec<VodItem>, String> {
    let first = count.clamp(1, 100);
    let url = format!(
        "https://api.twitch.tv/helix/videos?user_id={}&type=archive&first={first}",
        url_encode(broadcaster_id)
    );
    let (status, body) = helix_get(client, &url, client_id, access_token).await?;
    if status != 200 {
        return Err(format!("VOD fetch failed (HTTP {status})"));
    }
    let items = body["data"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|v| {
                    let id = v["id"].as_str().unwrap_or("").to_string();
                    let url = v["url"]
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("https://www.twitch.tv/videos/{id}"));
                    VodItem {
                        id,
                        broadcaster_id: broadcaster_id.to_string(),
                        broadcaster_name: broadcaster_name.to_string(),
                        broadcaster_login: broadcaster_login.to_string(),
                        title: v["title"].as_str().unwrap_or("Untitled VOD").to_string(),
                        duration: v["duration"].as_str().unwrap_or("").to_string(),
                        url,
                        created_at: v["created_at"].as_str().unwrap_or("").to_string(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_login_handles_urls_and_handles() {
        assert_eq!(
            extract_login("https://www.twitch.tv/Shroud/videos?filter=archives"),
            Some("shroud".into())
        );
        assert_eq!(extract_login("twitch.tv/foo_bar"), Some("foo_bar".into()));
        assert_eq!(extract_login("valid_user123"), Some("valid_user123".into()));
        assert_eq!(extract_login("a"), None);
        assert_eq!(extract_login("bad name!"), None);
    }

    #[test]
    fn twitch_url_guard_allows_only_official_hosts() {
        assert!(is_allowed_twitch_url("https://www.twitch.tv/shroud"));
        assert!(is_allowed_twitch_url("https://twitch.tv/videos/123"));
        assert!(!is_allowed_twitch_url("https://evil.example/twitch.tv"));
        assert!(!is_allowed_twitch_url("http://www.twitch.tv/shroud"));
    }

    #[test]
    fn oauth_redirect_parses_token_error_and_state_mismatch() {
        let cb = "http://localhost:17563/callback";
        let auth = build_implicit_auth_url("abc123", cb, "st-99");
        assert!(auth.contains("response_type=token"));
        assert!(auth.contains("client_id=abc123"));
        assert!(auth.contains("state=st-99"));

        assert!(parse_oauth_redirect("https://id.twitch.tv/oauth2/authorize", cb, "st-99").is_none());

        assert_eq!(
            parse_oauth_redirect(
                "http://localhost:17563/callback#access_token=tok_xyz&scope=user%3Aread%3Afollows&state=st-99&token_type=bearer",
                cb,
                "st-99"
            ),
            Some(RedirectOutcome::Token {
                access_token: "tok_xyz".into(),
                scopes: vec!["user:read:follows".into()],
            })
        );

        assert!(matches!(
            parse_oauth_redirect(
                "http://localhost:17563/callback#access_token=tok_xyz&state=wrong",
                cb,
                "st-99"
            ),
            Some(RedirectOutcome::Error(_))
        ));

        assert!(matches!(
            parse_oauth_redirect(
                "http://localhost:17563/callback?error=access_denied&error_description=User+denied",
                cb,
                "st-99"
            ),
            Some(RedirectOutcome::Error(msg)) if msg.contains("User denied")
        ));
    }
}
