use crate::config::{AppConfig, SavedProfile};
use crate::updater::CURRENT_APP_VERSION;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "export_kind", rename_all = "snake_case")]
pub enum DsffbExportPackage {
    FullConfig {
        app_version: String,
        config: AppConfig,
    },
    SingleProfile {
        app_version: String,
        profile: SavedProfile,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportOutcome {
    FullBackupRestored { profile_count: usize },
    SingleProfileAdded { profile_name: String },
}

pub fn serialize_full_backup(cfg: &mut AppConfig) -> Result<String, String> {
    cfg.sync_active_to_profiles();
    let pkg = DsffbExportPackage::FullConfig {
        app_version: CURRENT_APP_VERSION.to_string(),
        config: cfg.clone(),
    };
    serde_json::to_string_pretty(&pkg).map_err(|e| e.to_string())
}

pub fn serialize_active_profile(cfg: &mut AppConfig) -> Result<String, String> {
    cfg.sync_active_to_profiles();
    let prof = cfg
        .profiles
        .get(cfg.active_profile_index)
        .cloned()
        .ok_or_else(|| "Žádný aktivní profil k exportu.".to_string())?;
    let pkg = DsffbExportPackage::SingleProfile {
        app_version: CURRENT_APP_VERSION.to_string(),
        profile: prof,
    };
    serde_json::to_string_pretty(&pkg).map_err(|e| e.to_string())
}

pub fn export_full_backup_to_file(cfg: &mut AppConfig, path: &Path) -> Result<(), String> {
    let json = serialize_full_backup(cfg)?;
    fs::write(path, json).map_err(|e| format!("Nelze uložit zálohu: {e}"))
}

pub fn export_active_profile_to_file(cfg: &mut AppConfig, path: &Path) -> Result<String, String> {
    let json = serialize_active_profile(cfg)?;
    let name = cfg.system.active_profile_name.clone();
    fs::write(path, json).map_err(|e| format!("Nelze uložit profil: {e}"))?;
    Ok(name)
}

/// Chytrý import: automaticky rozpozná buď zabalenou kompletní zálohu, zabalený samostatný profil,
/// nebo přímý soubor `config_v2.json` / samostatný JSON profilu.
pub fn apply_imported_json_str(cfg: &mut AppConfig, raw_json: &str) -> Result<ImportOutcome, String> {
    if let Ok(pkg) = serde_json::from_str::<DsffbExportPackage>(raw_json) {
        return match pkg {
            DsffbExportPackage::FullConfig { mut config, .. } => {
                config.ensure_profiles_initialized();
                config.select_profile_or_sync_current();
                let count = config.profiles.len();
                *cfg = config;
                Ok(ImportOutcome::FullBackupRestored {
                    profile_count: count,
                })
            }
            DsffbExportPackage::SingleProfile { profile, .. } => {
                let added_name = cfg.import_single_profile(profile);
                Ok(ImportOutcome::SingleProfileAdded {
                    profile_name: added_name,
                })
            }
        };
    }

    // Zpětná kompatibilita: uživatel vybral přímo surový `config_v2.json`
    let val: serde_json::Value =
        serde_json::from_str(raw_json).map_err(|e| format!("Neplatný JSON soubor: {e}"))?;

    if val.get("profiles").is_some() && val.get("system").is_some() {
        let mut imported_cfg: AppConfig =
            serde_json::from_str(raw_json).map_err(|e| format!("Chyba čtení zálohy: {e}"))?;
        imported_cfg.ensure_profiles_initialized();
        imported_cfg.select_profile_or_sync_current();
        let count = imported_cfg.profiles.len();
        *cfg = imported_cfg;
        return Ok(ImportOutcome::FullBackupRestored {
            profile_count: count,
        });
    }

    if val.get("name").is_some() && val.get("steering").is_some() {
        let imported_prof: SavedProfile =
            serde_json::from_str(raw_json).map_err(|e| format!("Chyba čtení profilu: {e}"))?;
        let added_name = cfg.import_single_profile(imported_prof);
        return Ok(ImportOutcome::SingleProfileAdded {
            profile_name: added_name,
        });
    }

    Err("Soubor neobsahuje platný profil ani zálohu DualSense FFB.".to_string())
}

pub fn import_from_file(cfg: &mut AppConfig, path: &Path) -> Result<ImportOutcome, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("Nelze přečíst soubor: {e}"))?;
    apply_imported_json_str(cfg, &raw)
}

pub fn sanitize_filename_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else if c.is_whitespace() {
                '_'
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '_' || c == '-');
    if trimmed.is_empty() {
        "Profil".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Nativní Win32 dialog „Uložit jako…“ (`comdlg32.dll`, 0 % PowerShellu)
pub fn pick_save_json_path(default_filename: &str, title_cz: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Controls::Dialogs::{
            GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
            OPENFILENAMEW,
        };

        let filter: Vec<u16> =
            "DualSense FFB JSON (*.json)\0*.json\0Všechny soubory (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title_w: Vec<u16> = format!("{title_cz}\0").encode_utf16().collect();
        let def_ext: Vec<u16> = "json\0".encode_utf16().collect();

        let mut file_buf = [0u16; 520];
        for (i, ch) in default_filename.encode_utf16().take(500).enumerate() {
            file_buf[i] = ch;
        }

        let mut ofn: OPENFILENAMEW = unsafe { core::mem::zeroed() };
        ofn.lStructSize = core::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = file_buf.as_mut_ptr();
        ofn.nMaxFile = file_buf.len() as u32;
        ofn.lpstrTitle = title_w.as_ptr();
        ofn.lpstrDefExt = def_ext.as_ptr();
        ofn.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

        let ok = unsafe { GetSaveFileNameW(&mut ofn) };
        if ok != 0 {
            let end = file_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(file_buf.len());
            let s = String::from_utf16_lossy(&file_buf[..end]);
            if !s.trim().is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = title_cz;
        Some(std::env::temp_dir().join(default_filename))
    }
}

/// Nativní Win32 dialog „Otevřít soubor…“ (`comdlg32.dll`, 0 % PowerShellu)
pub fn pick_open_json_path(title_cz: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Controls::Dialogs::{
            GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
            OPENFILENAMEW,
        };

        let filter: Vec<u16> =
            "DualSense FFB JSON (*.json)\0*.json\0Všechny soubory (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title_w: Vec<u16> = format!("{title_cz}\0").encode_utf16().collect();
        let mut file_buf = [0u16; 520];

        let mut ofn: OPENFILENAMEW = unsafe { core::mem::zeroed() };
        ofn.lStructSize = core::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = file_buf.as_mut_ptr();
        ofn.nMaxFile = file_buf.len() as u32;
        ofn.lpstrTitle = title_w.as_ptr();
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok != 0 {
            let end = file_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(file_buf.len());
            let s = String::from_utf16_lossy(&file_buf[..end]);
            if !s.trim().is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = title_cz;
        None
    }
}

/// Otevře složku konfigurace (`config_v2.json` a `custom_games.json`) v Průzkumníku Windows přes `ShellExecuteW`
pub fn open_config_folder_in_explorer() -> Result<(), String> {
    let dir = AppConfig::config_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let _ = fs::create_dir_all(&dir);

    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = format!("{}\0", dir.display()).encode_utf16().collect();
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            ) as isize
        };
        if rc > 32 {
            Ok(())
        } else {
            Err(format!("Nelze otevřít složku (kód {rc})."))
        }
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_export_and_import_single_profile_and_full_backup() {
        let mut cfg = AppConfig::default();
        cfg.ensure_profiles_initialized();
        cfg.steering.max_angle_deg = 480.0;

        // 1. Export aktivního profilu ("ACC – Výchozí") a import do jiné konfigurace (nesmí přepsat existující, přidá "(Import)")
        let single_json = serialize_active_profile(&mut cfg).expect("Serializace profilu");
        let mut target_cfg = AppConfig::default();
        target_cfg.ensure_profiles_initialized();
        let before_len = target_cfg.profiles.len();

        let res = apply_imported_json_str(&mut target_cfg, &single_json).expect("Import profilu");
        assert!(matches!(res, ImportOutcome::SingleProfileAdded { .. }));
        assert_eq!(target_cfg.profiles.len(), before_len + 1);
        assert_eq!(target_cfg.steering.max_angle_deg, 480.0);
        assert!(target_cfg.system.active_profile_name.contains("(Import)"));

        // 2. Export kompletní zálohy a obnova
        let full_json = serialize_full_backup(&mut target_cfg).expect("Serializace celé zálohy");
        let mut blank = AppConfig::default();
        let res_full =
            apply_imported_json_str(&mut blank, &full_json).expect("Import celé zálohy");
        assert_eq!(
            res_full,
            ImportOutcome::FullBackupRestored {
                profile_count: before_len + 1
            }
        );
        assert_eq!(blank.steering.max_angle_deg, 480.0);
    }
}
