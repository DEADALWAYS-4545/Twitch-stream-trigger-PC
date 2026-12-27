use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

pub const DEFAULT_GITHUB_REPO: &str = "DEADALWAYS-4545/Twitch-stream-trigger-PC";

fn update_log_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("TEMP"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("TwitchStreamQueuePC").join("update.log")
}

pub fn log_update(stage: &str, message: &str) {
    let path = update_log_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{ts}] [{stage}] {message}");
    }
}

fn ps_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Option<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let cleaned = raw
            .trim()
            .trim_start_matches('v')
            .trim_start_matches('V')
            .split('+')
            .next()?;
        let mut split = cleaned.splitn(2, '-');
        let core = split.next()?;
        let prerelease = split.next().filter(|s| !s.is_empty()).map(str::to_string);
        let nums: Vec<u64> = core
            .split('.')
            .map(|p| p.parse::<u64>().ok())
            .collect::<Option<Vec<_>>>()?;
        if nums.len() != 3 {
            return None;
        }
        Some(Self {
            major: nums[0],
            minor: nums[1],
            patch: nums[2],
            prerelease,
        })
    }

    pub fn is_newer_than(&self, other: &Self) -> bool {
        self.cmp_semver(other) == std::cmp::Ordering::Greater
    }

    fn cmp_semver(&self, other: &Self) -> std::cmp::Ordering {
        let core_cmp = (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        if core_cmp != std::cmp::Ordering::Equal {
            return core_cmp;
        }
        match (&self.prerelease, &other.prerelease) {
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some(a), Some(b)) => {
                let pa: Vec<&str> = a.split('.').collect();
                let pb: Vec<&str> = b.split('.').collect();
                for (sa, sb) in pa.iter().zip(pb.iter()) {
                    let ord = match (sa.parse::<u64>(), sb.parse::<u64>()) {
                        (Ok(na), Ok(nb)) => na.cmp(&nb),
                        (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                        (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                        (Err(_), Err(_)) => sa.cmp(sb),
                    };
                    if ord != std::cmp::Ordering::Equal {
                        return ord;
                    }
                }
                pa.len().cmp(&pb.len())
            }
        }
    }
}

pub fn parse_expected_sha256(body: &str) -> Option<String> {
    for line in body.lines() {
        if line.to_ascii_lowercase().contains("sha256") {
            let token = line
                .split(|c: char| !c.is_ascii_hexdigit())
                .find(|seg| seg.len() == 64);
            if let Some(hex) = token {
                return Some(hex.to_ascii_lowercase());
            }
        }
    }
    None
}

pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{:02x}", b)).collect()
}

pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> bool {
    expected_hex.len() == 64
        && expected_hex.chars().all(|c| c.is_ascii_hexdigit())
        && compute_sha256_hex(bytes).eq_ignore_ascii_case(expected_hex)
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub version: String,
    pub asset_name: String,
    pub download_url: String,
    pub expected_sha256: Option<String>,
    pub prerelease: bool,
    pub release_notes: String,
}

fn clean_release_notes(body: Option<&str>) -> String {
    let Some(raw) = body else {
        return String::new();
    };
    raw.lines()
        .filter(|line| {
            let l = line.trim().to_ascii_lowercase();
            !l.starts_with("sha256") && !l.starts_with("sha-256")
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn normalize_repo(raw: &str) -> String {
    let s = raw
        .trim()
        .trim_start_matches("https://github.com/")
        .trim_start_matches("http://github.com/")
        .trim_end_matches('/');
    let s = s.strip_suffix("/releases/latest").unwrap_or(s);
    let s = s.strip_suffix("/releases").unwrap_or(s);
    let s = s.strip_suffix(".git").unwrap_or(s);
    s.trim_end_matches('/').to_string()
}

fn select_setup_asset(assets: &[GitHubAsset], is_arm64: bool) -> Option<&GitHubAsset> {
    let matches_arch = |name: &str| {
        let l = name.to_ascii_lowercase();
        let has_arm = l.contains("arm64") || l.contains("aarch64");
        if is_arm64 { has_arm } else { !has_arm }
    };
    assets
        .iter()
        .find(|a| {
            let l = a.name.to_ascii_lowercase();
            l.contains("setup") && l.ends_with(".exe") && matches_arch(&a.name)
        })
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe") && matches_arch(&a.name))
        })
}

fn parse_expected_sha256_for_arch(body: &str, is_arm64: bool) -> Option<String> {
    for line in body.lines() {
        let lower = line.to_ascii_lowercase();
        let is_arm_line = lower.contains("arm64") || lower.contains("aarch64");
        if lower.contains("sha256") && (is_arm64 == is_arm_line) {
            if let Some(hex) = line
                .split(|c: char| !c.is_ascii_hexdigit())
                .find(|seg| seg.len() == 64)
            {
                return Some(hex.to_ascii_lowercase());
            }
        }
    }
    if !is_arm64 {
        return parse_expected_sha256(body);
    }
    None
}

pub async fn check_github_release(
    repo: &str,
    current_version: &str,
    beta_channel: bool,
    token: Option<&str>,
) -> Result<Option<UpdateInfo>, String> {
    let clean = normalize_repo(repo);
    if clean.split('/').count() != 2 || clean.is_empty() {
        return Err("Enter GitHub repository as owner/repo.".into());
    }
    let current = SemVer::parse(current_version)
        .ok_or_else(|| format!("Invalid current version: {current_version}"))?;

    let url = if beta_channel {
        format!("https://api.github.com/repos/{clean}/releases?per_page=20")
    } else {
        format!("https://api.github.com/repos/{clean}/releases/latest")
    };

    let client = reqwest::Client::new();
    let mut req = client
        .get(&url)
        .header("Accept", "application/json")
        .header("User-Agent", format!("TwitchStreamQueuePC/{current_version}"));
    let auth_token = token.map(str::trim).filter(|t| !t.is_empty());
    if let Some(t) = auth_token {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let resp = req.send().await.map_err(|e| format!("Network error: {e}"))?;

    let status = resp.status().as_u16();
    if status == 404 {
        if !beta_channel {
            let repo_url = format!("https://api.github.com/repos/{clean}");
            let mut repo_req = client
                .get(&repo_url)
                .header("Accept", "application/json")
                .header("User-Agent", format!("TwitchStreamQueuePC/{current_version}"));
            if let Some(t) = auth_token {
                repo_req = repo_req.header("Authorization", format!("Bearer {t}"));
            }
            if let Ok(r) = repo_req.send().await {
                if r.status().is_success() {
                    return Ok(None);
                }
            }
        }
        return Err(
            "GitHub returned HTTP 404 — repository is private or has no accessible release. Make the repo Public or add a GitHub Token in Settings → Updates & Data."
                .into(),
        );
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {status}"));
    }

    let releases: Vec<GitHubRelease> = if beta_channel {
        resp.json().await.map_err(|e| e.to_string())?
    } else {
        vec![resp.json().await.map_err(|e| e.to_string())?]
    };

    let mut best: Option<(SemVer, UpdateInfo)> = None;
    for r in releases {
        if r.draft || (!beta_channel && r.prerelease) {
            continue;
        }
        let Some(ver) = SemVer::parse(&r.tag_name) else {
            continue;
        };
        if !ver.is_newer_than(&current) {
            continue;
        }
        let is_arm64 = cfg!(target_arch = "aarch64");
        let Some(asset) = select_setup_asset(&r.assets, is_arm64) else {
            continue;
        };
        if !asset.browser_download_url.starts_with("https://") {
            continue;
        }
        let info = UpdateInfo {
            version: format!("{}.{}.{}{}", ver.major, ver.minor, ver.patch, ver.prerelease.as_deref().map(|p| format!("-{p}")).unwrap_or_default()),
            asset_name: asset.name.clone(),
            download_url: asset.browser_download_url.clone(),
            expected_sha256: r
                .body
                .as_deref()
                .and_then(|b| parse_expected_sha256_for_arch(b, is_arm64)),
            prerelease: r.prerelease,
            release_notes: clean_release_notes(r.body.as_deref()),
        };
        if best.as_ref().map(|(bv, _)| ver.is_newer_than(bv)).unwrap_or(true) {
            best = Some((ver, info));
        }
    }

    Ok(best.map(|(_, info)| info))
}

pub async fn download_and_launch_update(
    download_url: &str,
    asset_name: &str,
    expected_sha256: Option<&str>,
    current_version: &str,
    token: Option<&str>,
) -> Result<(), String> {
    if !download_url.starts_with("https://") {
        return Err("Refusing non-HTTPS update URL.".into());
    }
    log_update("DOWNLOAD", &format!("Downloading {download_url}"));

    let client = reqwest::Client::new();
    let mut req = client
        .get(download_url)
        .header("User-Agent", format!("TwitchStreamQueuePC/{current_version}"));
    if let Some(t) = token.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| {
            log_update("DOWNLOAD", &format!("Failed: {e}"));
            format!("Download failed: {e}")
        })?;

    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        log_update("DOWNLOAD", &format!("HTTP {code}"));
        return Err(format!("Download failed (HTTP {code})."));
    }

    let bytes = resp.bytes().await.map_err(|e| format!("Read error: {e}"))?;
    log_update("VERIFY", &format!("Downloaded {} bytes", bytes.len()));

    if let Some(expected) = expected_sha256 {
        if !verify_sha256(&bytes, expected) {
            log_update("VERIFY", "SHA-256 mismatch — aborting update");
            return Err("SHA-256 checksum mismatch! Update cancelled for safety.".into());
        }
        log_update("VERIFY", "SHA-256 verified OK");
    } else {
        log_update("VERIFY", "No SHA-256 digest present in release notes");
    }

    let update_dir = std::env::temp_dir().join("TwitchStreamQueuePC_Update");
    fs::create_dir_all(&update_dir).map_err(|e| format!("Temp dir error: {e}"))?;

    let safe_name: String = asset_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let file_name = if safe_name.to_ascii_lowercase().ends_with(".exe") {
        safe_name
    } else {
        "TwitchStreamQueuePC-Setup.exe".to_string()
    };
    let installer_path = update_dir.join(&file_name);
    fs::write(&installer_path, &bytes).map_err(|e| format!("Write installer error: {e}"))?;

    let current_exe = std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {e}"))?;
    let current_pid = std::process::id();
    let lower_name = file_name.to_ascii_lowercase();
    let is_setup = lower_name.contains("setup") || lower_name.contains("installer");
    let log_path = update_log_path();

    let script_path = update_dir.join("apply_update.ps1");
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
$log = {log}
$pidToWait = {pid}
$installer = {installer}
$currentExe = {current_exe}
$isSetup = ${is_setup}

function Log([string]$m) {{
    Add-Content -Path $log -Value "[$((Get-Date).ToUniversalTime().ToString('o'))] [APPLY] $m"
}}

try {{
    Log "Waiting for PID $pidToWait to exit..."
    $proc = Get-Process -Id $pidToWait -ErrorAction SilentlyContinue
    if ($proc) {{
        $null = $proc.WaitForExit(20000)
    }}
    Start-Sleep -Milliseconds 500

    if ($isSetup) {{
        $argsList = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /CLOSEAPPLICATIONS /APPUPDATE=1'
        $needsUac = $currentExe.ToLower().Contains('\program files\') -or $currentExe.ToLower().Contains('\program files (x86)\')
        if ($needsUac) {{
            Log "Running setup with UAC elevation..."
            Start-Process -FilePath $installer -ArgumentList $argsList -Verb RunAs -Wait
        }} else {{
            Log "Running setup silently..."
            Start-Process -FilePath $installer -ArgumentList $argsList -Wait
        }}
    }} else {{
        Log "Replacing portable executable..."
        $old = "$currentExe.old"
        if (Test-Path $old) {{ Remove-Item $old -Force -ErrorAction SilentlyContinue }}
        Move-Item -Path $currentExe -Destination $old -Force
        Move-Item -Path $installer -Destination $currentExe -Force
        Start-Process -FilePath $currentExe
    }}
    Log "Update applied successfully."
}} catch {{
    Log "Update failed: $($_.Exception.Message)"
    Add-Type -AssemblyName System.Windows.Forms -ErrorAction SilentlyContinue
    [System.Windows.Forms.MessageBox]::Show(
        "Update failed:`n$($_.Exception.Message)`n`nSee log: $log",
        "Twitch Stream Queue PC Update"
    ) | Out-Null
}}
"#,
        log = ps_single_quote(&log_path.to_string_lossy()),
        pid = current_pid,
        installer = ps_single_quote(&installer_path.to_string_lossy()),
        current_exe = ps_single_quote(&current_exe.to_string_lossy()),
        is_setup = if is_setup { "true" } else { "false" },
    );
    fs::write(&script_path, script).map_err(|e| format!("Failed to write update helper: {e}"))?;

    log_update("APPLY", "Spawning detached apply_update.ps1 and exiting");
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
            &script_path.to_string_lossy(),
        ])
        .spawn()
        .map_err(|e| format!("Failed to launch updater helper: {e}"))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_orders_beta_and_stable() {
        let b1 = SemVer::parse("v0.1.1-beta.1").unwrap();
        let b2 = SemVer::parse("0.1.1-beta.2").unwrap();
        let b10 = SemVer::parse("0.1.1-beta.10").unwrap();
        let stable = SemVer::parse("0.1.1").unwrap();
        assert!(b2.is_newer_than(&b1));
        assert!(b10.is_newer_than(&b2));
        assert!(stable.is_newer_than(&b10));
        assert!(!b10.is_newer_than(&stable));
    }

    #[test]
    fn sha256_parse_and_verify() {
        let data = b"twitch stream queue pc";
        let hash = compute_sha256_hex(data);
        let notes = format!("Release\nSHA256: {hash}\nDone");
        assert_eq!(parse_expected_sha256(&notes), Some(hash.clone()));
        assert!(verify_sha256(data, &hash));
        assert!(!verify_sha256(b"tampered", &hash));
    }

    #[test]
    fn selects_matching_arch_setup_asset() {
        let assets = vec![
            GitHubAsset {
                name: "TwitchStreamQueuePC-Setup-0.1.2-beta.10-arm64.exe".into(),
                browser_download_url: "https://example.com/arm64.exe".into(),
            },
            GitHubAsset {
                name: "TwitchStreamQueuePC-Setup-0.1.2-beta.10.exe".into(),
                browser_download_url: "https://example.com/x64.exe".into(),
            },
        ];
        assert_eq!(
            select_setup_asset(&assets, false).unwrap().name,
            "TwitchStreamQueuePC-Setup-0.1.2-beta.10.exe"
        );
        assert_eq!(
            select_setup_asset(&assets, true).unwrap().name,
            "TwitchStreamQueuePC-Setup-0.1.2-beta.10-arm64.exe"
        );
    }
}
