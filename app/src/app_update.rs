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
    // Straight to this system's installer when the release has one; else the release page.
    let names = v["assets"].as_array().into_iter().flatten().filter_map(|a| Some((a["name"].as_str()?, a["browser_download_url"].as_str()?)));
    let url = installer(names, std::env::consts::OS, std::env::consts::ARCH)
        .or(v["html_url"].as_str())
        .unwrap_or_default()
        .to_owned();
    Ok(newer(&tag, env!("CARGO_PKG_VERSION")).then_some(Available { version: tag, url }))
}

/// The release file a reader on this system installs: the Windows setup program, the macOS disk
/// image for their chip, or the Linux AppImage (names as the packaging scripts write them).
fn installer<'a>(assets: impl Iterator<Item = (&'a str, &'a str)>, os: &str, arch: &str) -> Option<&'a str> {
    let ending = match (os, arch) {
        ("windows", "x86_64") => "-windows-x64-setup.exe",
        ("macos", "aarch64") => "-macos-arm64.dmg",
        ("macos", "x86_64") => "-macos-x86_64.dmg",
        ("linux", "x86_64") => "-x86_64.AppImage",
        _ => return None,
    };
    assets.into_iter().find(|(name, url)| name.ends_with(ending) && url.starts_with("https://github.com/")).map(|(_, url)| url)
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

    #[test]
    fn each_system_gets_its_own_installer() {
        let base = "https://github.com/o/r/releases/download/v1.4.0/";
        let names = ["Inkreel-v1.4-x86_64.AppImage", "Inkreel-1.4.0-windows-x64-setup.exe", "Inkreel-1.4.0-macos-arm64.dmg", "Inkreel-1.4.0-macos-arm64.dmg.sha256"];
        let urls: Vec<String> = names.iter().map(|n| format!("{base}{n}")).collect();
        let pick = |os, arch| super::installer(names.iter().copied().zip(urls.iter().map(String::as_str)), os, arch);
        assert_eq!(pick("windows", "x86_64"), Some(urls[1].as_str()));
        assert_eq!(pick("macos", "aarch64"), Some(urls[2].as_str()));
        assert_eq!(pick("linux", "x86_64"), Some(urls[0].as_str()));
        // No Intel Mac image in this release: fall back to the release page.
        assert_eq!(pick("macos", "x86_64"), None);
        assert_eq!(super::installer([("x-windows-x64-setup.exe", "http://elsewhere/x.exe")].into_iter(), "windows", "x86_64"), None);
    }
}
