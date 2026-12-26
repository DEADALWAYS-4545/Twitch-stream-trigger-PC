use serde::{Deserialize, Serialize};
#[cfg(test)]
use sha2::{Digest, Sha256};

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

#[cfg(test)]
pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{:02x}", b)).collect()
}

#[cfg(test)]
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
}

pub async fn check_github_release(
    repo: &str,
    current_version: &str,
    beta_channel: bool,
) -> Result<Option<UpdateInfo>, String> {
    let clean = repo.trim().trim_start_matches("https://github.com/").trim_end_matches('/');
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
    let resp = client
        .get(&url)
        .header("Accept", "application/json")
        .header("User-Agent", format!("TwitchStreamQueuePC/{current_version}"))
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {}", resp.status().as_u16()));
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
        let asset = r.assets.iter().find(|a| {
            let l = a.name.to_ascii_lowercase();
            l.contains("setup") && l.ends_with(".exe")
        }).or_else(|| r.assets.iter().find(|a| a.name.to_ascii_lowercase().ends_with(".exe")));
        let Some(asset) = asset else {
            continue;
        };
        if !asset.browser_download_url.starts_with("https://") {
            continue;
        }
        let info = UpdateInfo {
            version: format!("{}.{}.{}{}", ver.major, ver.minor, ver.patch, ver.prerelease.as_deref().map(|p| format!("-{p}")).unwrap_or_default()),
            asset_name: asset.name.clone(),
            download_url: asset.browser_download_url.clone(),
            expected_sha256: r.body.as_deref().and_then(parse_expected_sha256),
            prerelease: r.prerelease,
        };
        if best.as_ref().map(|(bv, _)| ver.is_newer_than(bv)).unwrap_or(true) {
            best = Some((ver, info));
        }
    }

    Ok(best.map(|(_, info)| info))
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
}
