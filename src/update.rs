//! Update check against GitHub releases: newest release tag vs our version,
//! download the "Lumen-Setup-*.exe" asset and run it silently (it closes and restarts the app).

use serde_json::Value;
use std::time::Duration;

/// GitHub "owner/repo" that publishes releases with the installer attached.
pub const REPO: &str = "RicardoFernandes99/lumen";

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub url: String,
}

fn agent(secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(secs)))
        .user_agent(concat!("lumen/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn parse_ver(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches(['v', 'V']).split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect()
}

/// True when `a` is a newer version than `b` ("0.1.10" > "0.1.9").
pub fn newer(a: &str, b: &str) -> bool {
    let (mut x, mut y) = (parse_ver(a), parse_ver(b));
    x.resize(3, 0);
    y.resize(3, 0);
    x > y
}

/// Latest release, if it is newer than this build and has an installer attached.
pub fn check() -> Option<Release> {
    // dev/test: FERRO_FAKE_UPDATE=9.9.9 pretends that version exists (no download URL, so installing fails)
    if let Ok(v) = std::env::var("FERRO_FAKE_UPDATE") {
        return Some(Release { version: v, url: String::new() });
    }
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let mut resp = agent(15).get(&url).header("Accept", "application/vnd.github+json").call().ok()?;
    let v: Value = resp.body_mut().read_json().ok()?;
    let tag = v.get("tag_name")?.as_str()?.to_string();
    if !newer(&tag, env!("CARGO_PKG_VERSION")) {
        return None;
    }
    let asset = v.get("assets")?.as_array()?.iter().find_map(|a| {
        let name = a.get("name")?.as_str()?;
        (name.starts_with("Lumen-Setup") && name.ends_with(".exe")).then(|| a.get("browser_download_url")?.as_str().map(str::to_string))?
    })?;
    Some(Release { version: tag.trim_start_matches('v').to_string(), url: asset })
}

/// Download the installer to %TEMP%; `progress` gets 0..=100 as it comes in.
pub fn download(r: &Release, progress: impl Fn(u8)) -> Result<std::path::PathBuf, String> {
    use std::io::Read;
    let resp = agent(600).get(&r.url).call().map_err(|e| e.to_string())?;
    let total: u64 = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut reader = resp.into_body().into_with_config().limit(300 * 1024 * 1024).reader();
    let mut bytes: Vec<u8> = Vec::with_capacity(total as usize);
    let mut buf = vec![0u8; 256 * 1024];
    let mut last = 255u8;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..n]);
        if total > 0 {
            let pct = ((bytes.len() as u64 * 100) / total).min(100) as u8;
            if pct != last {
                last = pct;
                progress(pct);
            }
        }
    }
    if bytes.len() < 1024 * 1024 || !bytes.starts_with(b"MZ") {
        return Err("the download is not a valid installer".into());
    }
    let path = std::env::temp_dir().join(format!("Lumen-Setup-{}.exe", r.version));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Start the downloaded installer silently; it waits for Lumen to close, then opens it again.
pub fn run(path: &std::path::Path) -> Result<(), String> {
    std::process::Command::new(path)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        use super::newer;
        assert!(newer("v0.1.1", "0.1.0"));
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("0.1.10", "0.1.9"));
        assert!(!newer("v0.1.0", "0.1.0"));
        assert!(!newer("0.0.9", "0.1.0"));
    }
}
