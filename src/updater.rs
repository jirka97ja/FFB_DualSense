use serde::Deserialize;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

pub const CURRENT_APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_GITHUB_REPO_URL: &str = "https://github.com/jirka97ja/FFB_DualSense.git";

#[derive(Debug, Clone)]
pub enum UpdateCheckState {
    Idle,
    Checking,
    UpToDate {
        current_version: String,
    },
    UpdateAvailable {
        latest_version: String,
        release_notes: String,
        installer_url: String,
    },
    Downloading,
    ReadyToInstall {
        installer_path: PathBuf,
    },
    Error(String),
}

impl Default for UpdateCheckState {
    fn default() -> Self {
        Self::Idle
    }
}

#[derive(Debug, Deserialize)]
struct GithubReleaseJson {
    tag_name: String,
    body: Option<String>,
    assets: Vec<GithubAssetJson>,
}

#[derive(Debug, Deserialize)]
struct GithubAssetJson {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct CustomManifestJson {
    version: String,
    notes: Option<String>,
    installer_url: String,
}

/// Převede libovolný GitHub zápis (`https://github.com/jirka97ja/FFB_DualSense.git`,
/// `github:jirka97ja/FFB_DualSense`, `https://api.github.com/repos/jirka97ja/FFB_DualSense/releases/latest`)
/// na dvojici `(owner, repo)`.
pub fn parse_github_owner_repo(endpoint: &str) -> Option<(String, String)> {
    let trimmed = endpoint.trim().trim_end_matches('/');
    let rest = if let Some(r) = trimmed.strip_prefix("github:") {
        r.trim()
    } else if let Some(idx) = trimmed.find("api.github.com/repos/") {
        &trimmed[idx + "api.github.com/repos/".len()..]
    } else if let Some(idx) = trimmed.find("github.com/") {
        &trimmed[idx + "github.com/".len()..]
    } else {
        return None;
    };

    let mut parts = rest.split('/').filter(|s| !s.is_empty());
    let owner = parts.next()?.trim();
    let raw_repo = parts.next()?.trim();
    let repo = raw_repo.strip_suffix(".git").unwrap_or(raw_repo);
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

/// Ruční kontrola aktualizací po kliknutí na tlačítko „Zkontrolovat“
pub fn check_for_updates_blocking(endpoint: &str) -> UpdateCheckState {
    check_for_updates_with_mode(endpoint, false)
}

/// Kontrola aktualizací (při `silent_auto_check == true` tiše ignoruje síťové chyby/offline stav)
pub fn check_for_updates_with_mode(endpoint: &str, silent_auto_check: bool) -> UpdateCheckState {
    let trimmed = endpoint.trim();
    if trimmed.is_empty() {
        return if silent_auto_check {
            UpdateCheckState::Idle
        } else {
            UpdateCheckState::Error("Není zadán zdroj aktualizací.".to_string())
        };
    }

    let parsed = if let Some((owner, repo)) = parse_github_owner_repo(trimmed) {
        fetch_github_release_for_repo(&owner, &repo)
    } else {
        fetch_custom_manifest(trimmed)
    };

    match parsed {
        Ok(Some((latest_ver, notes, download_url))) => {
            if is_version_newer(&latest_ver, CURRENT_APP_VERSION) {
                UpdateCheckState::UpdateAvailable {
                    latest_version: latest_ver,
                    release_notes: notes,
                    installer_url: download_url,
                }
            } else {
                UpdateCheckState::UpToDate {
                    current_version: CURRENT_APP_VERSION.to_string(),
                }
            }
        }
        Ok(None) => UpdateCheckState::UpToDate {
            current_version: CURRENT_APP_VERSION.to_string(),
        },
        Err(e) => {
            if silent_auto_check {
                UpdateCheckState::Idle
            } else {
                UpdateCheckState::Error(e)
            }
        }
    }
}

fn fetch_github_release_for_repo(
    owner: &str,
    repo: &str,
) -> Result<Option<(String, String, String)>, String> {
    let api_url = format!("https://api.github.com/repos/{owner}/{repo}/releases/latest");
    let resp = match ureq::get(&api_url)
        .set("User-Agent", "DualSenseFFBStudioV2-Updater")
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(404, _)) => {
            // 404 na /releases/latest znamená buď: (a) repo je veřejné, ale ještě v něm není vydaný první Release -> jsme aktuální,
            // nebo (b) repo vůbec neexistuje / je nastavené jako Private.
            let repo_url = format!("https://api.github.com/repos/{owner}/{repo}");
            return match ureq::get(&repo_url)
                .set("User-Agent", "DualSenseFFBStudioV2-Updater")
                .set("Accept", "application/vnd.github+json")
                .call()
            {
                Ok(_) => Ok(None),
                Err(ureq::Error::Status(404, _)) => Err(
                    "GitHub repozitář je zatím soukromý nebo prázdný (nastav jej na Public)."
                        .to_string(),
                ),
                Err(e) => Err(format!("Nelze ověřit GitHub repozitář ({e})")),
            };
        }
        Err(e) => return Err(format!("Nelze načíst GitHub Releases ({e})")),
    };

    let rel: GithubReleaseJson = resp
        .into_json()
        .map_err(|e| format!("Neplatná odpověď GitHub API: {e}"))?;

    let clean_ver = rel.tag_name.trim_start_matches('v').to_string();
    if !is_version_newer(&clean_ver, CURRENT_APP_VERSION) {
        return Ok(None);
    }

    let body_text = rel.body.unwrap_or_default();
    let asset_url = rel
        .assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".exe") && n.contains("setup")
        })
        .or_else(|| {
            rel.assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        })
        .map(|a| a.browser_download_url.clone())
        .or_else(|| extract_exe_url_from_text(&body_text))
        .unwrap_or_else(|| {
            format!(
                "https://github.com/{owner}/{repo}/raw/releases-bin/DualSenseFFB_v{clean_ver}_Setup.exe"
            )
        });

    Ok(Some((clean_ver, body_text, asset_url)))
}

pub fn extract_exe_url_from_text(text: &str) -> Option<String> {
    let mut candidates: Vec<String> = Vec::new();
    for token in text.split(|c: char| {
        c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'')
    }) {
        let t = token.trim_end_matches(&['.', ',', ';'][..]);
        if t.starts_with("https://") && t.to_ascii_lowercase().ends_with(".exe") {
            candidates.push(t.to_string());
        }
    }
    candidates
        .iter()
        .find(|u| u.to_ascii_lowercase().contains("setup"))
        .cloned()
        .or_else(|| candidates.into_iter().next())
}

fn fetch_custom_manifest(url: &str) -> Result<Option<(String, String, String)>, String> {
    let resp = ureq::get(url)
        .set("User-Agent", "DualSenseFFBStudioV2-Updater")
        .call()
        .map_err(|e| format!("Nelze stáhnout manifest aktualizací ({e})"))?;

    let man: CustomManifestJson = resp
        .into_json()
        .map_err(|e| format!("Chybný JSON manifest: {e}"))?;

    Ok(Some((
        man.version.trim_start_matches('v').to_string(),
        man.notes.unwrap_or_default(),
        man.installer_url,
    )))
}

/// Stáhne `.exe` instalátor nové verze do dočasné složky se zachováním verze v názvu souboru
pub fn download_installer_blocking(url: &str) -> Result<PathBuf, String> {
    let resp = ureq::get(url)
        .set("User-Agent", "DualSenseFFBStudioV2-Updater")
        .call()
        .map_err(|e| format!("Stahování selhalo: {e}"))?;

    let url_filename = url
        .split('?')
        .next()
        .and_then(|u| u.rsplit('/').next())
        .filter(|name| {
            name.to_ascii_lowercase().ends_with(".exe")
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        })
        .unwrap_or("DualSenseFFB_Update_Setup.exe");

    let dest = std::env::temp_dir().join(url_filename);
    let mut reader = resp.into_reader();
    let mut file = File::create(&dest).map_err(|e| e.to_string())?;
    std::io::copy(&mut reader, &mut file).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;
    Ok(dest)
}

/// Spustí stažený custom grafický instalátor přes Win32 ShellExecuteW (podporuje UAC manifest bez chyby 740)
pub fn launch_installer_and_exit(installer_path: &PathBuf) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let file: Vec<u16> = format!("{}\0", installer_path.display())
            .encode_utf16()
            .collect();
        let params: Vec<u16> = "--silent-update\0".encode_utf16().collect();
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                params.as_ptr(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            ) as isize
        };
        if rc > 32 {
            Ok(())
        } else {
            Err(format!("Nelze spustit instalátor aktualizace (kód {rc})."))
        }
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new(installer_path)
            .arg("--silent-update")
            .spawn()
            .map_err(|e| format!("Nelze spustit instalátor: {e}"))?;
        Ok(())
    }
}

pub fn is_version_newer(candidate: &str, current: &str) -> bool {
    let parse_parts = |v: &str| -> Vec<u32> {
        v.trim_start_matches('v')
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<u32>().ok())
            .collect()
    };
    let cand = parse_parts(candidate);
    let curr = parse_parts(current);
    for i in 0..cand.len().max(curr.len()) {
        let a = cand.get(i).copied().unwrap_or(0);
        let b = curr.get(i).copied().unwrap_or(0);
        if a > b {
            return true;
        } else if a < b {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert!(is_version_newer("2.1.0", "2.0.0"));
        assert!(is_version_newer("v2.0.1", "2.0.0"));
        assert!(!is_version_newer("2.0.0", "2.0.0"));
        assert!(!is_version_newer("1.9.9", "2.0.0"));
    }

    #[test]
    fn test_parse_github_owner_repo_variants() {
        assert_eq!(
            parse_github_owner_repo("https://github.com/jirka97ja/FFB_DualSense.git"),
            Some(("jirka97ja".to_string(), "FFB_DualSense".to_string()))
        );
        assert_eq!(
            parse_github_owner_repo("https://github.com/jirka97ja/FFB_DualSense/"),
            Some(("jirka97ja".to_string(), "FFB_DualSense".to_string()))
        );
        assert_eq!(
            parse_github_owner_repo("github:jirka97ja/FFB_DualSense"),
            Some(("jirka97ja".to_string(), "FFB_DualSense".to_string()))
        );
        assert_eq!(
            parse_github_owner_repo(
                "https://api.github.com/repos/jirka97ja/FFB_DualSense/releases/latest"
            ),
            Some(("jirka97ja".to_string(), "FFB_DualSense".to_string()))
        );
        assert_eq!(
            parse_github_owner_repo("https://example.com/manifest.json"),
            None
        );
    }

    #[test]
    fn test_extract_exe_url_from_release_body_fallback() {
        let md = "Stažení instalátoru: [DualSenseFFB_v2.8.1_Setup.exe](https://github.com/jirka97ja/FFB_DualSense/raw/releases-bin/DualSenseFFB_v2.8.1_Setup.exe)";
        assert_eq!(
            extract_exe_url_from_text(md),
            Some("https://github.com/jirka97ja/FFB_DualSense/raw/releases-bin/DualSenseFFB_v2.8.1_Setup.exe".to_string())
        );
    }
}
