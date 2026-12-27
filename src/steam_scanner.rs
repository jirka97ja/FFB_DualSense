use directories::UserDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const ACC_STEAM_APP_ID: u32 = 805550;
pub const ACC_EXE_NAME: &str = "AC2-Win64-Shipping.exe";

pub const QUICKDRIVE_STEAM_APP_ID: u32 = 5643690;
pub const QUICKDRIVE_EXE_NAME: &str = "Quickdrive.exe";

pub const AMS2_STEAM_APP_ID: u32 = 1066890;
pub const AMS2_EXE_AVX_NAME: &str = "AMS2AVX.exe";
pub const AMS2_EXE_STD_NAME: &str = "AMS2.exe";

pub const F1_25_STEAM_APP_ID: u32 = 3059520;
pub const F1_25_EXE_NAME: &str = "F1_25.exe";
pub const F1_25_EXE_DX12_NAME: &str = "F1_25_dx12.exe";

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SupportedGame {
    #[default]
    Acc,
    Quickdrive,
    Automobilista2,
    F1_25,
}

#[allow(dead_code)]
impl SupportedGame {
    pub const ALL: &'static [SupportedGame] = &[
        Self::Acc,
        Self::Quickdrive,
        Self::Automobilista2,
        Self::F1_25,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Acc => "Assetto Corsa Competizione",
            Self::Quickdrive => "Quickdrive",
            Self::Automobilista2 => "Automobilista 2",
            Self::F1_25 => "F1 25",
        }
    }

    pub fn short_title(self) -> &'static str {
        match self {
            Self::Acc => "ACC",
            Self::Quickdrive => "Quickdrive",
            Self::Automobilista2 => "AMS2",
            Self::F1_25 => "F1 25",
        }
    }

    pub fn app_id(self) -> u32 {
        match self {
            Self::Acc => ACC_STEAM_APP_ID,
            Self::Quickdrive => QUICKDRIVE_STEAM_APP_ID,
            Self::Automobilista2 => AMS2_STEAM_APP_ID,
            Self::F1_25 => F1_25_STEAM_APP_ID,
        }
    }

    pub fn exe_names(self) -> &'static [&'static str] {
        match self {
            Self::Acc => &[ACC_EXE_NAME],
            Self::Quickdrive => &[QUICKDRIVE_EXE_NAME],
            Self::Automobilista2 => &[AMS2_EXE_AVX_NAME, AMS2_EXE_STD_NAME],
            Self::F1_25 => &[F1_25_EXE_NAME, F1_25_EXE_DX12_NAME],
        }
    }

    pub fn default_folder_name(self) -> &'static str {
        match self {
            Self::Acc => "Assetto Corsa Competizione",
            Self::Quickdrive => "Quickdrive",
            Self::Automobilista2 => "Automobilista 2",
            Self::F1_25 => "F1 25",
        }
    }

    /// Pouze Godot 4 / SDL GameControllerDB hra Quickdrive vyžaduje osu Y zamčenou na středu 16384 a pedály na Z/Rz.
    /// Ostatní simulátory (ACC, Automobilista 2, F1 25, ...) používají standardní DirectInput volant (X = řízení, Y = plyn, Rz = brzda).
    pub fn uses_godot_sdl_vjoy_layout(self) -> bool {
        matches!(self, Self::Quickdrive)
    }
}

#[derive(Debug, Clone, Default)]
pub struct DetectedGameInfo {
    pub app_id: u32,
    pub name: String,
    pub installed: bool,
    pub install_dir: Option<PathBuf>,
    pub steam_root: Option<PathBuf>,
    pub steam_input_conflict_warning: bool,
    pub acc_telemetry_configured: bool,
    pub acc_broadcasting_path: Option<PathBuf>,
    pub acc_controls_path: Option<PathBuf>,
    pub detected_acc_steer_lock: Option<f32>,
    pub detected_acc_steer_scale: Option<f32>,
}

/// Přečte instalační cestu ke Steamu z Windows Registru nebo standardních cest
pub fn find_steam_root() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(reg_path) = read_steam_path_from_registry() {
            if reg_path.exists() {
                return Some(reg_path);
            }
        }
    }

    let candidates = [
        r"C:\Program Files (x86)\Steam",
        r"C:\Program Files\Steam",
        r"D:\Steam",
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

#[cfg(windows)]
fn read_steam_path_from_registry() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
    };

    unsafe {
        let subkey: Vec<u16> = "Software\\Valve\\Steam\0".encode_utf16().collect();
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }

        let val_name: Vec<u16> = "SteamPath\0".encode_utf16().collect();
        let mut buf = [0u16; 520];
        let mut byte_len = (buf.len() * 2) as u32;
        let mut reg_type = 0u32;

        let res = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            &mut reg_type,
            buf.as_mut_ptr() as *mut u8,
            &mut byte_len,
        );
        RegCloseKey(hkey);

        if res == 0 && reg_type == REG_SZ {
            let u16_len = (byte_len as usize / 2).saturating_sub(1);
            let s = String::from_utf16_lossy(&buf[..u16_len])
                .trim_end_matches('\0')
                .replace('/', "\\");
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    None
}

/// Zparsuje Valve VDF soubor `libraryfolders.vdf` a vrátí všechny Steam knihovny na všech discích
pub fn parse_library_folders_vdf(vdf_content: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in vdf_content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("\"path\"") {
            if let Some(val) = extract_quoted_value(rest) {
                let unescaped = val.replace("\\\\", "\\");
                paths.push(PathBuf::from(unescaped));
            }
        }
    }
    paths
}

/// Zparsuje `appmanifest_<appid>.acf` a vrátí název hry a `installdir`
pub fn parse_app_manifest_acf(acf_content: &str) -> (Option<String>, Option<String>) {
    let mut name = None;
    let mut install_dir = None;
    for line in acf_content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("\"name\"") {
            name = extract_quoted_value(rest);
        } else if let Some(rest) = trimmed.strip_prefix("\"installdir\"") {
            install_dir = extract_quoted_value(rest);
        }
    }
    (name, install_dir)
}

fn extract_quoted_value(s: &str) -> Option<String> {
    let start = s.find('"')? + 1;
    let end = s[start..].find('"')? + start;
    Some(s[start..end].to_string())
}

fn collect_steam_libraries(steam_root: &Path) -> Vec<PathBuf> {
    let mut libraries = vec![steam_root.to_path_buf()];
    let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(vdf_raw) = fs::read_to_string(&vdf_path) {
        for lib in parse_library_folders_vdf(&vdf_raw) {
            if !libraries.contains(&lib) {
                libraries.push(lib);
            }
        }
    }
    libraries
}

/// Obecný skener libovolné podporované Steam hry (škálovatelný pro libovolný počet her)
pub fn scan_game_installation(game: SupportedGame) -> DetectedGameInfo {
    let steam_root = find_steam_root();
    let libraries = steam_root
        .as_deref()
        .map(collect_steam_libraries)
        .unwrap_or_default();
    scan_game_with_libraries(game, steam_root, &libraries)
}

fn scan_game_with_libraries(
    game: SupportedGame,
    steam_root: Option<PathBuf>,
    libraries: &[PathBuf],
) -> DetectedGameInfo {
    let app_id = game.app_id();
    let mut info = DetectedGameInfo {
        app_id,
        name: game.title().to_string(),
        installed: false,
        install_dir: None,
        steam_root,
        acc_broadcasting_path: if game == SupportedGame::Acc {
            find_acc_broadcasting_json_path()
        } else {
            None
        },
        acc_controls_path: if game == SupportedGame::Acc {
            find_acc_controls_json_path()
        } else {
            None
        },
        ..Default::default()
    };

    if let Some(ref sroot) = info.steam_root {
        let manifest_name = format!("appmanifest_{app_id}.acf");
        for lib in libraries {
            let steamapps = lib.join("steamapps");
            let manifest_path = steamapps.join(&manifest_name);
            if let Ok(acf_raw) = fs::read_to_string(&manifest_path) {
                let (parsed_name, install_sub) = parse_app_manifest_acf(&acf_raw);
                if let Some(n) = parsed_name {
                    info.name = n;
                }
                let sub = install_sub.unwrap_or_else(|| game.default_folder_name().to_string());
                let full_dir = steamapps.join("common").join(sub);
                info.installed = true;
                info.install_dir = Some(full_dir);
                break;
            }
            let fallback_dir = steamapps.join("common").join(game.default_folder_name());
            if game
                .exe_names()
                .iter()
                .any(|exe| fallback_dir.join(exe).exists())
            {
                info.installed = true;
                info.install_dir = Some(fallback_dir);
                break;
            }
        }

        info.steam_input_conflict_warning = check_steam_input_override_for_appid(sroot, app_id);
    }

    if game == SupportedGame::Acc {
        if let Some(ref bpath) = info.acc_broadcasting_path {
            info.acc_telemetry_configured = is_acc_telemetry_enabled(bpath);
        }
        if let Some(ref cpath) = info.acc_controls_path {
            let (lock, scale) = read_acc_controls_steer_settings(cpath);
            info.detected_acc_steer_lock = lock;
            info.detected_acc_steer_scale = scale;
        }
    }

    info
}

/// Zjistí stav Assetto Corsa Competizione ze Steamu i konfigurace telemetrie a řízení v Dokumentech
pub fn scan_acc_installation() -> DetectedGameInfo {
    scan_game_installation(SupportedGame::Acc)
}

/// Zjistí stav hry Quickdrive (Steam AppID 5643690) ze všech knihoven Steamu
pub fn scan_quickdrive_installation() -> DetectedGameInfo {
    scan_game_installation(SupportedGame::Quickdrive)
}

fn check_steam_input_override_for_appid(steam_root: &Path, app_id: u32) -> bool {
    let userdata = steam_root.join("userdata");
    let Ok(entries) = fs::read_dir(userdata) else {
        return false;
    };
    let needle = format!("\"{app_id}\"");
    for entry in entries.flatten() {
        let localcfg = entry.path().join("config").join("localconfig.vdf");
        if let Ok(txt) = fs::read_to_string(localcfg) {
            if let Some(idx) = txt.find(&needle) {
                let slice_end = (idx + 600).min(txt.len());
                let snippet = &txt[idx..slice_end];
                if snippet.contains("\"UseSteamControllerConfig\"\t\t\"2\"") {
                    return true;
                }
            }
        }
    }
    false
}

pub fn find_acc_broadcasting_json_path() -> Option<PathBuf> {
    let user_dirs = UserDirs::new()?;
    let docs = user_dirs.document_dir()?;
    Some(
        docs.join("Assetto Corsa Competizione")
            .join("Config")
            .join("broadcasting.json"),
    )
}

pub fn find_acc_controls_json_path() -> Option<PathBuf> {
    let user_dirs = UserDirs::new()?;
    let docs = user_dirs.document_dir()?;
    Some(
        docs.join("Assetto Corsa Competizione")
            .join("Config")
            .join("controls.json"),
    )
}

fn read_text_with_encoding(path: &Path) -> Option<(String, bool)> {
    let bytes = fs::read(path).ok()?;
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let txt = String::from_utf16_lossy(&u16s)
            .trim_matches('\0')
            .to_string();
        Some((txt, true))
    } else {
        let txt = String::from_utf8(bytes)
            .ok()?
            .trim_start_matches('\u{feff}')
            .to_string();
        Some((txt, false))
    }
}

fn write_text_preserving_encoding(path: &Path, text: &str, utf16le_bom: bool) -> Result<(), String> {
    if utf16le_bom {
        let mut out = Vec::with_capacity(2 + text.len() * 2);
        out.extend_from_slice(&[0xFF, 0xFE]);
        for code in text.encode_utf16() {
            out.extend_from_slice(&code.to_le_bytes());
        }
        fs::write(path, out).map_err(|e| e.to_string())
    } else {
        fs::write(path, text.as_bytes()).map_err(|e| e.to_string())
    }
}

fn find_json_f32_recursive(val: &serde_json::Value, target_key: &str) -> Option<f32> {
    match val {
        serde_json::Value::Object(map) => {
            if let Some(v) = map.get(target_key) {
                if let Some(f) = v.as_f64() {
                    return Some(f as f32);
                }
            }
            for child in map.values() {
                if let Some(found) = find_json_f32_recursive(child, target_key) {
                    return Some(found);
                }
            }
            None
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                if let Some(found) = find_json_f32_recursive(item, target_key) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn set_json_key_recursive(
    val: &mut serde_json::Value,
    target_key: &str,
    new_val: &serde_json::Value,
) -> usize {
    let mut updated = 0;
    match val {
        serde_json::Value::Object(map) => {
            if let Some(slot) = map.get_mut(target_key) {
                *slot = new_val.clone();
                updated += 1;
            }
            for child in map.values_mut() {
                updated += set_json_key_recursive(child, target_key, new_val);
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                updated += set_json_key_recursive(item, target_key, new_val);
            }
        }
        _ => {}
    }
    updated
}

/// Přečte `steerLock` (ve stupních, standardně 900) a `steerScale` z `controls.json` v ACC
pub fn read_acc_controls_steer_settings(cpath: &Path) -> (Option<f32>, Option<f32>) {
    let Some((txt, _)) = read_text_with_encoding(cpath) else {
        return (None, None);
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) else {
        return (None, None);
    };
    let lock = find_json_f32_recursive(&val, "steerLock").filter(|&d| (90.0..=2160.0).contains(&d));
    let scale = find_json_f32_recursive(&val, "steerScale").filter(|&s| (0.1..=5.0).contains(&s));
    (lock, scale)
}

/// Nastaví v souboru `controls.json` hodnoty `steerLock = 900`, `steerScale = 1.0`, `steerLinearity = 1.0`
/// při plném zachování všech nabindovaných tlačítek, os i původního kódování souboru (UTF-16LE / UTF-8).
pub fn sync_acc_controls_steer_lock_900_at(cpath: &Path) -> Result<(), String> {
    let (txt, is_utf16le) = read_text_with_encoding(cpath).ok_or_else(|| {
        "Soubor controls.json v Dokumentech ACC zatím neexistuje (nejprve v ACC jednou ulož nastavení Controls).".to_string()
    })?;

    let mut root: serde_json::Value = serde_json::from_str(&txt)
        .map_err(|e| format!("Nelze přečíst ACC controls.json: {e}"))?;

    let count_lock = set_json_key_recursive(&mut root, "steerLock", &serde_json::json!(900));
    let _ = set_json_key_recursive(&mut root, "steerScale", &serde_json::json!(1.0));
    let _ = set_json_key_recursive(&mut root, "steerLinearity", &serde_json::json!(1.0));

    if count_lock == 0 {
        return Err("V controls.json nebyla nalezena položka steerLock (přepni v ACC ovládání na Wheel a ulož).".to_string());
    }

    let formatted = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    write_text_preserving_encoding(cpath, &formatted, is_utf16le)
}

pub fn sync_acc_controls_steer_lock_900() -> Result<PathBuf, String> {
    let cpath = find_acc_controls_json_path()
        .ok_or_else(|| "Nelze najít složku Dokumenty pro konfiguraci ACC.".to_string())?;
    sync_acc_controls_steer_lock_900_at(&cpath)?;
    Ok(cpath)
}

pub fn is_acc_telemetry_enabled(bpath: &Path) -> bool {
    let Some((txt, _)) = read_text_with_encoding(bpath) else {
        return false;
    };
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
        let port_ok = val
            .get("updListenerPort")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            > 0;
        let shm_ok = val
            .get("enableSharedMemory")
            .and_then(|v| v.as_i64())
            .unwrap_or(1)
            >= 1;
        return port_ok && shm_ok;
    }
    false
}

/// Automaticky zapne telemetrii a Shared Memory v ACC (`Dokumenty/Assetto Corsa Competizione/Config/broadcasting.json`)
pub fn ensure_acc_telemetry_enabled() -> Result<PathBuf, String> {
    let bpath = find_acc_broadcasting_json_path()
        .ok_or_else(|| "Nelze najít složku Dokumenty pro konfiguraci ACC.".to_string())?;

    if let Some(parent) = bpath.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let (mut json_obj, is_utf16le) = if let Some((existing, utf16)) = read_text_with_encoding(&bpath) {
        (
            serde_json::from_str::<serde_json::Value>(&existing)
                .unwrap_or_else(|_| serde_json::json!({})),
            utf16,
        )
    } else {
        (serde_json::json!({}), false)
    };

    if !json_obj.is_object() {
        json_obj = serde_json::json!({});
    }
    if let Some(map) = json_obj.as_object_mut() {
        map.entry("updListenerPort")
            .or_insert_with(|| serde_json::json!(9000));
        map.entry("connectionPassword")
            .or_insert_with(|| serde_json::json!("asd"));
        map.entry("commandPassword")
            .or_insert_with(|| serde_json::json!(""));
        map.insert("enableSharedMemory".to_string(), serde_json::json!(1));
    }

    let formatted = serde_json::to_string_pretty(&json_obj).map_err(|e| e.to_string())?;
    write_text_preserving_encoding(&bpath, &formatted, is_utf16le)?;
    Ok(bpath)
}

/// SDL GameControllerDB přepis pro `vJoy Device` (VID 0x1234, PID 0xBEAD):
/// V Godot 4 / SDL má výchozí záznam `vJoy Device` triggery jen jako digitální tlačítka (`lefttrigger:b11,righttrigger:b12`)
/// a osy `Z` (`a2`) + `Rz` (`a5`) úplně zahazuje. Tento přepis zapne plné 16-bitové analogové pedály (`lefttrigger:a2` = Brzda L2,
/// `righttrigger:a5` = Plyn R2) a zachová osu `Y` (`a1` = `lefty`) čistě vycentrovanou bez skrolování menu.
pub const VJOY_SDL_GUID: &str = "0300000034120000adbe000000000000";
pub const VJOY_SDL_ANALOG_TRIGGERS_MAPPING: &str = "0300000034120000adbe000000000000,vJoy Device,a:b0,b:b1,x:b2,y:b3,start:b4,dpup:b5,dpdown:b6,dpleft:b7,dpright:b8,leftshoulder:b9,rightshoulder:b10,leftstick:b13,rightstick:b14,back:b15,guide:b16,leftx:a0,lefty:a1,lefttrigger:a2,rightx:a3,righty:a4,righttrigger:a5,platform:Windows,";

pub fn merge_sdl_gamecontrollerconfig(existing: Option<&str>) -> String {
    let mut lines: Vec<&str> = Vec::new();
    if let Some(raw) = existing {
        for line in raw.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() && !trimmed.starts_with(VJOY_SDL_GUID) {
                lines.push(trimmed);
            }
        }
    }
    lines.push(VJOY_SDL_ANALOG_TRIGGERS_MAPPING);
    lines.join("\n")
}

/// Nastaví `SDL_GAMECONTROLLERCONFIG` a `SDL_JOYSTICK_HIDAPI_PS5=0` pro aktuální proces i do `HKCU\Environment`,
/// aby Godot 4 (`Quickdrive.exe`) četl výhradně 16-bitové analogové pedály `L2` (`a2`) a `R2` (`a5`) na `vJoy Device`
/// a nepřebíral přímý přístup k fyzickému PS5 DualSense přes interní SDL HIDAPI driver.
pub fn ensure_vjoy_sdl_analog_triggers_env() -> String {
    #[cfg(windows)]
    {
        let reg_existing = read_hkcu_env_var("SDL_GAMECONTROLLERCONFIG");
        let base = reg_existing
            .clone()
            .or_else(|| std::env::var("SDL_GAMECONTROLLERCONFIG").ok());
        let merged = merge_sdl_gamecontrollerconfig(base.as_deref());
        std::env::set_var("SDL_GAMECONTROLLERCONFIG", &merged);
        std::env::set_var("SDL_JOYSTICK_HIDAPI_PS5", "0");
        std::env::set_var("SDL_JOYSTICK_HIDAPI_PS4", "0");

        let mut changed = false;
        if reg_existing.as_deref() != Some(merged.as_str()) {
            write_hkcu_env_var_raw("SDL_GAMECONTROLLERCONFIG", &merged);
            changed = true;
        }
        if read_hkcu_env_var("SDL_JOYSTICK_HIDAPI_PS5").as_deref() != Some("0") {
            write_hkcu_env_var_raw("SDL_JOYSTICK_HIDAPI_PS5", "0");
            changed = true;
        }
        if read_hkcu_env_var("SDL_JOYSTICK_HIDAPI_PS4").as_deref() != Some("0") {
            write_hkcu_env_var_raw("SDL_JOYSTICK_HIDAPI_PS4", "0");
            changed = true;
        }
        if changed {
            broadcast_env_change();
        }
        merged
    }
    #[cfg(not(windows))]
    {
        let existing = std::env::var("SDL_GAMECONTROLLERCONFIG").ok();
        let merged = merge_sdl_gamecontrollerconfig(existing.as_deref());
        std::env::set_var("SDL_GAMECONTROLLERCONFIG", &merged);
        std::env::set_var("SDL_JOYSTICK_HIDAPI_PS5", "0");
        std::env::set_var("SDL_JOYSTICK_HIDAPI_PS4", "0");
        merged
    }
}

#[cfg(windows)]
fn read_hkcu_env_var(name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        REG_EXPAND_SZ, REG_SZ,
    };

    unsafe {
        let subkey: Vec<u16> = "Environment\0".encode_utf16().collect();
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }

        let val_name: Vec<u16> = format!("{name}\0").encode_utf16().collect();
        let mut buf = vec![0u16; 2048];
        let mut byte_len = (buf.len() * 2) as u32;
        let mut reg_type = 0u32;
        let res = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            &mut reg_type,
            buf.as_mut_ptr() as *mut u8,
            &mut byte_len,
        );
        RegCloseKey(hkey);

        if res == 0 && (reg_type == REG_SZ || reg_type == REG_EXPAND_SZ) && byte_len >= 2 {
            let u16_len = (byte_len as usize / 2).saturating_sub(1);
            let s = String::from_utf16_lossy(&buf[..u16_len])
                .trim_end_matches('\0')
                .to_string();
            return Some(s);
        }
    }
    None
}

#[cfg(windows)]
fn write_hkcu_env_var_raw(name: &str, value: &str) {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ,
    };

    unsafe {
        let subkey: Vec<u16> = "Environment\0".encode_utf16().collect();
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        ) == 0
        {
            let val_name: Vec<u16> = format!("{name}\0").encode_utf16().collect();
            let val_wide: Vec<u16> = format!("{value}\0").encode_utf16().collect();
            let _ = RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                val_wide.as_ptr() as *const u8,
                (val_wide.len() * 2) as u32,
            );
            RegCloseKey(hkey);
        }
    }
}

#[cfg(windows)]
fn broadcast_env_change() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };

    unsafe {
        let env_param: Vec<u16> = "Environment\0".encode_utf16().collect();
        let mut result: usize = 0;
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            env_param.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            120,
            &mut result,
        );
    }
}

#[cfg(windows)]
fn is_steam_client_running() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return false;
        }
        let mut entry: PROCESSENTRY32W = core::mem::zeroed();
        entry.dwSize = core::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if exe.eq_ignore_ascii_case("steam.exe") {
                    found = true;
                    break;
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Spustí vybranou hru (ACC nebo Quickdrive) bez cmd.exe či konzole.
/// U Quickdrive předá `SDL_GAMECONTROLLERCONFIG` přímo procesu `Quickdrive.exe` (s `SteamAppId=5643690`),
/// takže 16-bitové analogové pedály L2/R2 fungují okamžitě i bez restartu běžícího Steamu!
pub fn launch_game_via_steam(game: SupportedGame) -> Result<(), String> {
    let sdl_cfg = ensure_vjoy_sdl_analog_triggers_env();

    #[cfg(windows)]
    {
        if game == SupportedGame::Quickdrive && is_steam_client_running() {
            let qd_info = scan_quickdrive_installation();
            if let Some(ref dir) = qd_info.install_dir {
                let exe_path = dir.join(QUICKDRIVE_EXE_NAME);
                if exe_path.exists() {
                    let app_id_str = QUICKDRIVE_STEAM_APP_ID.to_string();
                    if std::process::Command::new(&exe_path)
                        .current_dir(dir)
                        .env("SDL_GAMECONTROLLERCONFIG", &sdl_cfg)
                        .env("SteamAppId", &app_id_str)
                        .env("SteamGameId", &app_id_str)
                        .spawn()
                        .is_ok()
                    {
                        return Ok(());
                    }
                }
            }
        }

        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let url: Vec<u16> = format!("steam://rungameid/{}\0", game.app_id())
            .encode_utf16()
            .collect();
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                url.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            ) as isize
        };
        if rc > 32 {
            Ok(())
        } else {
            Err(format!("Nelze otevřít Steam URI (kód {rc})."))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (game, sdl_cfg);
        Err("Spouštění přes Steam je dostupné na Windows.".to_string())
    }
}

pub fn launch_acc_via_steam() -> Result<(), String> {
    launch_game_via_steam(SupportedGame::Acc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_merge_sdl_gamecontrollerconfig_preserves_other_controllers() {
        let existing = "030000005e0400008e02000000000000,Xbox 360 Controller,a:b0,platform:Windows,\n0300000034120000adbe000000000000,vJoy Device,old:b11,platform:Windows,";
        let merged = merge_sdl_gamecontrollerconfig(Some(existing));
        assert!(merged.contains("030000005e0400008e02000000000000,Xbox 360 Controller"));
        assert!(!merged.contains("old:b11"));
        assert!(merged.contains("lefttrigger:a2"));
        assert!(merged.contains("righttrigger:a5"));
    }

    #[test]
    fn test_parse_vdf_and_acf() {
        let sample_vdf = r#"
"libraryfolders"
{
    "0"
    {
        "path"      "C:\\Program Files (x86)\\Steam"
    }
    "1"
    {
        "path"      "D:\\SteamLibrary"
    }
}
"#;
        let libs = parse_library_folders_vdf(sample_vdf);
        assert_eq!(libs.len(), 2);
        assert_eq!(libs[1], PathBuf::from(r"D:\SteamLibrary"));

        let sample_acf = r#"
"AppState"
{
    "appid"     "805550"
    "name"      "Assetto Corsa Competizione"
    "installdir" "Assetto Corsa Competizione"
}
"#;
        let (name, dir) = parse_app_manifest_acf(sample_acf);
        assert_eq!(name.as_deref(), Some("Assetto Corsa Competizione"));
        assert_eq!(dir.as_deref(), Some("Assetto Corsa Competizione"));
    }

    #[test]
    fn test_acc_controls_json_utf16le_steer_lock_sync() {
        let tmp = std::env::temp_dir().join("test_acc_controls_utf16.json");
        let sample = r#"{
  "raceCommand": { "axes": [] },
  "advancedOptions": {
    "steerLock": 360,
    "steerScale": 1.25,
    "steerLinearity": 1.4
  }
}"#;
        write_text_preserving_encoding(&tmp, sample, true).unwrap();
        let (lock_before, scale_before) = read_acc_controls_steer_settings(&tmp);
        assert_eq!(lock_before, Some(360.0));
        assert_eq!(scale_before, Some(1.25));

        sync_acc_controls_steer_lock_900_at(&tmp).unwrap();

        let raw_bytes = fs::read(&tmp).unwrap();
        assert!(raw_bytes.starts_with(&[0xFF, 0xFE]), "UTF-16LE BOM must be preserved");

        let (lock_after, scale_after) = read_acc_controls_steer_settings(&tmp);
        assert_eq!(lock_after, Some(900.0));
        assert_eq!(scale_after, Some(1.0));
        let _ = fs::remove_file(&tmp);
    }
}
