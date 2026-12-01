//! App update check: on launch, ask GitHub Releases whether a newer Inkreel exists and show a
//! banner. It never downloads or installs anything, and can be turned off in Settings.

use serde_json::Value;

/// `owner/repo` on GitHub. `None` until the project has a public repository.
pub const RELEASES_REPO: Option<&str> = Some("crqzyexprees/inkreel");
pub const CHECK_KEY: &str = "check_app_updates";

#[derive(Clone, Debug)]
pub struct Available {
    pub version: String,
    pub url: String,
}

pub async fn check() -> Result<Option<Available>, String> {
    let Some(repo) = RELEASES_REPO else { return Ok(None) };
    let http = reqwest::Client::builder()
        .user_agent(concat!("Inkreel/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = http
        .get(format!("https://api.github.com/repos/{repo}/releases/latest"))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let v: Value = resp.json().await.map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or_default().trim_start_matches('v').to_owned();
    let url = v["html_url"].as_str().unwrap_or_default().to_owned();
    Ok(newer(&tag, env!("CARGO_PKG_VERSION")).then_some(Available { version: tag, url }))
}

/// Is `a` a newer version than `b`? (Numeric dot-separated; pre-release suffixes ignored.)
pub fn newer(a: &str, b: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.split(['-', '+']).next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect()
    };
    let (a, b) = (parse(a), parse(b));
    if a.iter().all(|x| *x == 0) {
        return false;
    }
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_order() {
        assert!(super::newer("0.2.0", "0.1.9"));
        assert!(super::newer("1.0", "0.9.9"));
        assert!(!super::newer("0.1.0", "0.1.0"));
        assert!(!super::newer("0.1.0-beta", "0.1.0"));
        assert!(!super::newer("", "0.1.0"));
    }
}
