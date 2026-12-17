use std::io::Read;
use std::{env, fs, process::Command};

use serde_json::Value;

const REPO: &str = "evanxdsouza/orpheagent";
// the biggest binary so far is ~2.5 MB; this only stops a runaway download
const MAX_DOWNLOAD: u64 = 64 * 1024 * 1024;

/// Name of the release file for this machine, as the release workflow uploads it.
fn asset(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("orpheagent-aarch64-apple-darwin"),
        ("macos", "x86_64") => Some("orpheagent-x86_64-apple-darwin"),
        ("linux", "x86_64") => Some("orpheagent-x86_64-unknown-linux-gnu"),
        ("windows", "x86_64") => Some("orpheagent-x86_64-pc-windows-msvc.exe"),
        _ => None,
    }
}

pub fn update() -> Result<String, String> {
    let current = env!("CARGO_PKG_VERSION");
    let Some(name) = asset(env::consts::OS, env::consts::ARCH) else {
        return Err(format!(
            "no prebuilt orpheagent for {} {}; with Rust: cargo install --git https://github.com/{REPO}",
            env::consts::OS,
            env::consts::ARCH
        ));
    };

    let latest: Value = ureq::get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .call()
        .map_err(|e| format!("couldn't check for updates: {e}"))?
        .into_json()
        .map_err(|e| e.to_string())?;
    let tag = latest["tag_name"].as_str().ok_or("GitHub's answer had no release tag")?;
    if tag.trim_start_matches('v') == current {
        return Ok(format!("already on the latest, v{current}"));
    }

    let mut fresh = Vec::new();
    ureq::get(&format!("https://github.com/{REPO}/releases/download/{tag}/{name}"))
        .call()
        .map_err(|e| format!("couldn't download {tag}: {e}"))?
        .into_reader()
        .take(MAX_DOWNLOAD)
        .read_to_end(&mut fresh)
        .map_err(|e| format!("download of {tag} broke off: {e}"))?;

    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let staged = exe.with_extension("new");
    fs::write(&staged, &fresh).map_err(|e| format!("can't write next to {}: {e}", exe.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    // a half-downloaded or wrong binary must never replace a working one
    let runs = Command::new(&staged).arg("--help").output().is_ok_and(|o| o.status.success());
    if !runs {
        let _ = fs::remove_file(&staged); // best effort: the error below is what matters
        return Err(format!("the {tag} download doesn't run here, so nothing was changed"));
    }

    // Windows won't overwrite a running exe but will rename it, so park the old one first.
    #[cfg(windows)]
    {
        let parked = exe.with_extension("old");
        let _ = fs::remove_file(&parked); // left over from the last update, if any
        fs::rename(&exe, &parked).map_err(|e| e.to_string())?;
    }
    fs::rename(&staged, &exe).map_err(|e| format!("can't replace {}: {e}", exe.display()))?;
    Ok(format!("updated v{current} -> {tag}"))
}

#[cfg(test)]
mod tests {
    use super::asset;

    #[test]
    fn every_released_platform_has_an_asset_and_others_bail() {
        assert_eq!(asset("macos", "aarch64"), Some("orpheagent-aarch64-apple-darwin"));
        assert_eq!(asset("windows", "x86_64"), Some("orpheagent-x86_64-pc-windows-msvc.exe"));
        assert_eq!(asset("linux", "aarch64"), None);
    }
}
