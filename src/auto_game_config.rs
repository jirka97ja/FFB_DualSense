use crate::game_catalog::GameDefinition;
use directories::{ProjectDirs, UserDirs};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn ensure_backup_once(path: &Path) {
    if !path.exists() {
        return;
    }
    let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let bak = path.with_file_name(format!("{fname}.dsffb_bak"));
    if !bak.exists() {
        let _ = fs::copy(path, bak);
    }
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

fn write_text_preserving_encoding(
    path: &Path,
    text: &str,
    utf16le_bom: bool,
) -> Result<(), String> {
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

fn patch_acc_json_value_recursive(val: &mut serde_json::Value) -> bool {
    let mut changed = false;
    match val {
        serde_json::Value::Object(map) => {
            if let Some(mode_slot) = map.get_mut("carControllerMode") {
                if let Some(cur) = mode_slot.as_i64() {
                    if cur != 0 {
                        *mode_slot = serde_json::json!(0);
                        changed = true;
                    }
                }
            }

            let is_vjoy_device = map
                .get("productName")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    map.get("device")
                        .and_then(|d| d.get("productName"))
                        .and_then(|v| v.as_str())
                })
                .map(|name| name.to_ascii_lowercase().contains("vjoy"))
                .unwrap_or(false);

            if is_vjoy_device {
                if let Some(serde_json::Value::Array(axis_list)) =
                    map.get_mut("raceCommandAxisList")
                {
                    for entry in axis_list {
                        let Some(entry_obj) = entry.as_object_mut() else {
                            continue;
                        };
                        let cmd_code = entry_obj
                            .get("code")
                            .or_else(|| entry_obj.get("command"))
                            .or_else(|| entry_obj.get("raceCommand"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        let cur_axis = entry_obj
                            .get("axisIndex")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(-1);

                        // Migrace staré osy Y (axisIndex 1, v v2.8.1+ zamknuté na středu 16384 proti skrolování menu)
                        // na sjednocené osy vJoy #1: X = 0 (Volant), Z = 2 (Brzda L2), Rz = 5 (Plyn R2).
                        if cmd_code == "gas" && cur_axis == 1 {
                            entry_obj.insert("axisIndex".to_string(), serde_json::json!(5));
                            changed = true;
                        } else if cmd_code == "brake" && cur_axis == 1 {
                            entry_obj.insert("axisIndex".to_string(), serde_json::json!(2));
                            changed = true;
                        } else if cmd_code == "steer" && cur_axis != 0 && cur_axis >= 0 {
                            entry_obj.insert("axisIndex".to_string(), serde_json::json!(0));
                            changed = true;
                        }
                    }
                }
            }

            for child in map.values_mut() {
                if patch_acc_json_value_recursive(child) {
                    changed = true;
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                if patch_acc_json_value_recursive(item) {
                    changed = true;
                }
            }
        }
        _ => {}
    }
    changed
}

/// Přepne ACC `controls.json` z Keyboard / Gamepad na `Wheel` (`carControllerMode = 0`)
/// a případně opraví staré mapování plynu na ose Y (`axisIndex 1 -> 5 Rz`).
pub fn patch_acc_controls_json_at(cpath: &Path) -> Result<bool, String> {
    if !cpath.exists() {
        return Ok(false);
    }
    let Some((txt, is_utf16le)) = read_text_with_encoding(cpath) else {
        return Ok(false);
    };
    let mut root: serde_json::Value =
        serde_json::from_str(&txt).map_err(|e| format!("ACC controls.json: {e}"))?;

    if !patch_acc_json_value_recursive(&mut root) {
        return Ok(false);
    }

    ensure_backup_once(cpath);
    let formatted = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    write_text_preserving_encoding(cpath, &formatted, is_utf16le)?;
    Ok(true)
}

/// Přepne původní Assetto Corsa `Dokumenty/Assetto Corsa/cfg/controls.ini` z `KEYBOARD`/`X360` na `WHEEL`.
pub fn patch_ac_controls_ini_at(inipath: &Path) -> Result<bool, String> {
    if !inipath.exists() {
        return Ok(false);
    }
    let raw = fs::read_to_string(inipath).map_err(|e| e.to_string())?;
    let uses_crlf = raw.contains("\r\n");
    let mut changed = false;
    let mut out_lines = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("INPUT_METHOD=") {
            let norm = val.trim().to_ascii_uppercase();
            if norm == "KEYBOARD" || norm == "X360" || norm == "GAMEPAD" || norm == "MOUSE" {
                out_lines.push("INPUT_METHOD=WHEEL".to_string());
                changed = true;
                continue;
            }
        }
        out_lines.push(line.to_string());
    }

    if !changed {
        return Ok(false);
    }

    ensure_backup_once(inipath);
    let sep = if uses_crlf { "\r\n" } else { "\n" };
    let mut joined = out_lines.join(sep);
    if raw.ends_with('\n') {
        joined.push_str(sep);
    }
    fs::write(inipath, joined.as_bytes()).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Automaticky povolí lokální UDP telemetrii (`127.0.0.1:20777`) v Codemasters `hardware_settings_config.xml` (DiRT Rally 2.0 / DiRT 4).
pub fn patch_codemasters_udp_xml_at(xmlpath: &Path) -> Result<bool, String> {
    if !xmlpath.exists() {
        return Ok(false);
    }
    let raw = fs::read_to_string(xmlpath).map_err(|e| e.to_string())?;
    if !raw.contains("<udp") || !raw.contains("enabled=\"false\"") {
        return Ok(false);
    }

    let uses_crlf = raw.contains("\r\n");
    let mut changed = false;
    let mut out_lines = Vec::new();
    for line in raw.lines() {
        if line.contains("<udp") && line.contains("enabled=\"false\"") {
            out_lines.push(line.replacen("enabled=\"false\"", "enabled=\"true\"", 1));
            changed = true;
        } else {
            out_lines.push(line.to_string());
        }
    }

    if !changed {
        return Ok(false);
    }
    ensure_backup_once(xmlpath);
    let sep = if uses_crlf { "\r\n" } else { "\n" };
    let mut joined = out_lines.join(sep);
    if raw.ends_with('\n') {
        joined.push_str(sep);
    }
    fs::write(xmlpath, joined.as_bytes()).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Automaticky zapne UDP paket v EA SPORTS WRC (`Dokumenty/My Games/WRC/telemetry/config.json`).
pub fn patch_ea_wrc_telemetry_json_at(cfgpath: &Path) -> Result<bool, String> {
    if !cfgpath.exists() {
        return Ok(false);
    }
    let raw = fs::read_to_string(cfgpath).map_err(|e| e.to_string())?;
    let mut root: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("EA WRC config.json: {e}"))?;

    let mut changed = false;
    if let Some(packets) = root
        .get_mut("udp")
        .and_then(|u| u.get_mut("packets"))
        .and_then(|p| p.as_array_mut())
    {
        for pkt in packets {
            if let Some(obj) = pkt.as_object_mut() {
                let is_local = obj
                    .get("ip")
                    .and_then(|v| v.as_str())
                    .map(|ip| ip == "127.0.0.1" || ip == "localhost")
                    .unwrap_or(false);
                if is_local
                    && obj
                        .get("bEnabled")
                        .and_then(|v| v.as_bool())
                        .map(|b| !b)
                        .unwrap_or(false)
                {
                    obj.insert("bEnabled".to_string(), serde_json::json!(true));
                    changed = true;
                }
            }
        }
    }

    if !changed {
        return Ok(false);
    }
    ensure_backup_once(cfgpath);
    let formatted = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    fs::write(cfgpath, formatted.as_bytes()).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Trezor FFB-ověřených binárních profilů volantu (`wheel_vault/`) + automatický přepínač otevřených herních konfigurací (Beta).
///
/// U her s šifrovaným binárním profilem (`Automobilista 2`, `Project CARS 2`, `WRC 8/9/10/Generations`) nelze
/// bezpečně generovat binární `.sav` od nuly. Jakmile však uživatel ve hře jednou přepne `Keyboard -> Wheel`
/// (což se 100% potvrdí příchozími DirectInput FFB pakety na `vJoy #1`), tento strážce si binární `.sav` uloží
/// do `wheel_vault/<game_id>/` a při každém dalším startu (pokud hra zrovna neběží a profil se mezitím resetoval
/// zpět na klávesnici po updatu nebo odpojení USB) jej automaticky obnoví!
pub struct AutoGameWheelGuardian {
    docs_dir: Option<PathBuf>,
    vault_root: Option<PathBuf>,
    active_session_game_id: Option<String>,
    active_session_game_title: String,
    active_session_start_ffb_packets: u64,
    active_session_saw_ffb: bool,
    live_snapshot_timer_sec: f32,
    pending_post_exit_capture: Option<(String, String, f32)>,
    last_captured_hashes: BTreeMap<PathBuf, u64>,
}

impl Default for AutoGameWheelGuardian {
    fn default() -> Self {
        Self::new()
    }
}

impl AutoGameWheelGuardian {
    pub fn new() -> Self {
        let docs_dir = UserDirs::new()
            .and_then(|u| u.document_dir().map(|p| p.to_path_buf()));
        let vault_root = ProjectDirs::from("cz", "DualSenseFFB", "DualSenseFFBStudioV2")
            .map(|p| p.config_dir().join("wheel_vault"));
        Self::with_paths(docs_dir, vault_root)
    }

    pub fn with_paths(docs_dir: Option<PathBuf>, vault_root: Option<PathBuf>) -> Self {
        Self {
            docs_dir,
            vault_root,
            active_session_game_id: None,
            active_session_game_title: String::new(),
            active_session_start_ffb_packets: 0,
            active_session_saw_ffb: false,
            live_snapshot_timer_sec: 3.0,
            pending_post_exit_capture: None,
            last_captured_hashes: BTreeMap::new(),
        }
    }

    /// Provede počáteční automatické přepnutí na Volant / telemetrii a obnovu FFB trezoru pro hry, které právě neběží.
    pub fn run_startup_maintenance(&mut self, running_game_id: Option<&str>) -> Vec<String> {
        let mut notices = Vec::new();
        let Some(docs) = self.docs_dir.clone() else {
            return notices;
        };

        let is_running = |gid: &str| {
            running_game_id
                .map(|r| r.eq_ignore_ascii_case(gid))
                .unwrap_or(false)
        };

        if !is_running("acc") {
            let acc_controls = docs
                .join("Assetto Corsa Competizione")
                .join("Config")
                .join("controls.json");
            if let Ok(true) = patch_acc_controls_json_at(&acc_controls) {
                notices.push(
                    "Beta Auto-Volant: ACC přepnuto do režimu Volant (controls.json).".to_string(),
                );
            }
        }

        if !is_running("assetto_corsa") {
            let ac_ini = docs
                .join("Assetto Corsa")
                .join("cfg")
                .join("controls.ini");
            if let Ok(true) = patch_ac_controls_ini_at(&ac_ini) {
                notices.push(
                    "Beta Auto-Volant: Assetto Corsa přepnuta na INPUT_METHOD=WHEEL.".to_string(),
                );
            }
        }

        for (gid, folder, title) in [
            ("dirt_rally_2", "DiRT Rally 2.0", "DiRT Rally 2.0"),
            ("dirt_4", "DiRT 4", "DiRT 4"),
        ] {
            if !is_running(gid) {
                let xml = docs
                    .join("My Games")
                    .join(folder)
                    .join("hardwaresettings")
                    .join("hardware_settings_config.xml");
                if let Ok(true) = patch_codemasters_udp_xml_at(&xml) {
                    notices.push(format!(
                        "Beta Auto-Volant: Povolena UDP telemetrie pro {title}."
                    ));
                }
            }
        }

        if !is_running("ea_wrc") {
            let wrc_json = docs
                .join("My Games")
                .join("WRC")
                .join("telemetry")
                .join("config.json");
            if let Ok(true) = patch_ea_wrc_telemetry_json_at(&wrc_json) {
                notices.push("Beta Auto-Volant: Povolena UDP telemetrie pro EA SPORTS WRC.".to_string());
            }
        }

        for (gid, title) in Self::vault_supported_games() {
            if !is_running(gid) && self.restore_vault_for_game(gid) > 0 {
                notices.push(format!(
                    "Beta Auto-Volant: Obnoven uložený profil volantu pro {title}."
                ));
            }
        }

        notices
    }

    /// Pravidelný lehký tik z 250 Hz smyčky (provádí diskové operace pouze při spuštění/ukončení hry nebo 1× za 3 s během FFB).
    pub fn tick(
        &mut self,
        running_game: Option<&GameDefinition>,
        total_ffb_packets: u64,
        enabled: bool,
        dt: f32,
    ) -> Option<String> {
        if !enabled {
            self.active_session_game_id = None;
            self.active_session_saw_ffb = false;
            self.pending_post_exit_capture = None;
            return None;
        }

        let mut notice: Option<String> = None;

        // Dokončení zálohy FFB profilu krátce po ukončení hry (až hra dopíše svůj .sav na disk)
        if let Some((exit_gid, exit_title, mut delay)) = self.pending_post_exit_capture.take() {
            let restarted = running_game
                .map(|g| g.id.eq_ignore_ascii_case(&exit_gid))
                .unwrap_or(false);
            if !restarted {
                delay -= dt;
                if delay <= 0.0 {
                    if self.capture_vault_for_game(&exit_gid) > 0 {
                        notice = Some(format!(
                            "Beta Auto-Volant: Uložen ověřený profil volantu pro {exit_title}."
                        ));
                    }
                } else {
                    self.pending_post_exit_capture = Some((exit_gid, exit_title, delay));
                }
            }
        }

        let cur_id = running_game.map(|g| g.id.as_str());
        let prev_id = self.active_session_game_id.as_deref();

        if cur_id != prev_id {
            // Předchozí hra právě skončila
            if let Some(ended_gid) = self.active_session_game_id.take() {
                if self.active_session_saw_ffb && Self::is_vault_game(&ended_gid) {
                    let ended_title = std::mem::take(&mut self.active_session_game_title);
                    self.pending_post_exit_capture = Some((ended_gid, ended_title, 0.35));
                }
                self.active_session_saw_ffb = false;
            }

            // Nová hra právě naběhla
            if let Some(g) = running_game {
                self.active_session_game_id = Some(g.id.clone());
                self.active_session_game_title = g.title.clone();
                self.active_session_start_ffb_packets = total_ffb_packets;
                self.active_session_saw_ffb = false;
                self.live_snapshot_timer_sec = 3.0;
            }
            return notice;
        }

        // Během spuštěné hry sledujeme, zda hra posílá DirectInput FFB pakety (= je přepnutá na Volant!)
        if let Some(ref gid) = self.active_session_game_id.clone() {
            if total_ffb_packets > self.active_session_start_ffb_packets {
                self.active_session_saw_ffb = true;
            }

            if self.active_session_saw_ffb && Self::is_vault_game(gid) {
                self.live_snapshot_timer_sec -= dt;
                if self.live_snapshot_timer_sec <= 0.0 {
                    self.live_snapshot_timer_sec = 3.5;
                    let _ = self.capture_vault_for_game(gid);
                }
            }
        }

        notice
    }

    fn vault_supported_games() -> &'static [(&'static str, &'static str)] {
        &[
            ("automobilista_2", "Automobilista 2"),
            ("project_cars_2", "Project CARS 2"),
            ("wrc_8", "WRC 8"),
            ("wrc_9", "WRC 9"),
            ("wrc_10", "WRC 10"),
            ("wrc_generations", "WRC Generations"),
        ]
    }

    fn is_vault_game(game_id: &str) -> bool {
        Self::vault_supported_games()
            .iter()
            .any(|(id, _)| id.eq_ignore_ascii_case(game_id))
    }

    /// Najde všechny soubory nastavení ovladače dané hry relativně vůči `Dokumenty`.
    fn collect_live_controller_files(&self, game_id: &str) -> Vec<(PathBuf, PathBuf)> {
        let mut results = Vec::new();
        let Some(ref docs) = self.docs_dir else {
            return results;
        };

        if game_id.eq_ignore_ascii_case("automobilista_2")
            || game_id.eq_ignore_ascii_case("project_cars_2")
        {
            let (top_folder, inner_folder) = if game_id.eq_ignore_ascii_case("automobilista_2") {
                ("Automobilista 2", "automobilista 2")
            } else {
                ("Project CARS 2", "project cars 2")
            };
            let savegame_dir = docs.join(top_folder).join("savegame");
            let Ok(slots) = fs::read_dir(&savegame_dir) else {
                return results;
            };
            for slot in slots.flatten() {
                let prof_dir = slot.path().join(inner_folder).join("profiles");
                let Ok(files) = fs::read_dir(&prof_dir) else {
                    continue;
                };
                for f in files.flatten() {
                    let path = f.path();
                    if !path.is_file() {
                        continue;
                    }
                    let fname = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if fname.contains("controllersettings") && fname.ends_with(".sav") {
                        if let Ok(rel) = path.strip_prefix(docs) {
                            results.push((rel.to_path_buf(), path));
                        }
                    }
                }
            }
        } else {
            let folder_opt = match game_id.to_ascii_lowercase().as_str() {
                "wrc_8" => Some("WRC 8"),
                "wrc_9" => Some("WRC 9"),
                "wrc_10" => Some("WRC 10"),
                "wrc_generations" => Some("WRC Generations"),
                _ => None,
            };
            if let Some(wrc_folder) = folder_opt {
                let base = docs.join("My Games").join(wrc_folder);
                Self::collect_wrc_input_files_recursive(docs, &base, 0, &mut results);
            }
        }

        results
    }

    fn collect_wrc_input_files_recursive(
        docs: &Path,
        dir: &Path,
        depth: usize,
        out: &mut Vec<(PathBuf, PathBuf)>,
    ) {
        if depth > 3 || !dir.exists() {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                Self::collect_wrc_input_files_recursive(docs, &p, depth + 1, out);
            } else if p.is_file() {
                let fname = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if fname.ends_with(".dsffb_bak") {
                    continue;
                }
                let ext_ok = fname.ends_with(".cfg")
                    || fname.ends_with(".json")
                    || fname.ends_with(".sav")
                    || fname.ends_with(".ini")
                    || fname.ends_with(".xml");
                let name_ok = fname.contains("input")
                    || fname.contains("control")
                    || fname.contains("device")
                    || fname.contains("pad")
                    || fname.contains("settings");
                let size_ok = fs::metadata(&p)
                    .map(|m| m.len() > 0 && m.len() <= 2 * 1024 * 1024)
                    .unwrap_or(false);
                if ext_ok && name_ok && size_ok {
                    if let Ok(rel) = p.strip_prefix(docs) {
                        out.push((rel.to_path_buf(), p));
                    }
                }
            }
        }
    }

    /// Zazálohuje aktuální (FFB-ověřené) soubory ovladače dané hry do `wheel_vault/<game_id>/`.
    pub fn capture_vault_for_game(&mut self, game_id: &str) -> usize {
        let Some(ref vault_root) = self.vault_root else {
            return 0;
        };
        let game_vault = vault_root.join(game_id.to_ascii_lowercase());
        let files = self.collect_live_controller_files(game_id);
        let mut saved_count = 0;

        for (rel, live_path) in files {
            let Ok(bytes) = fs::read(&live_path) else {
                continue;
            };
            if bytes.is_empty() {
                continue;
            }
            let h = fnv1a_64(&bytes);
            if self.last_captured_hashes.get(&live_path).copied() == Some(h) {
                continue;
            }
            let dest = game_vault.join(&rel);
            if let Some(parent) = dest.parent() {
                if fs::create_dir_all(parent).is_err() {
                    continue;
                }
            }
            if fs::write(&dest, &bytes).is_ok() {
                self.last_captured_hashes.insert(live_path, h);
                saved_count += 1;
            }
        }
        saved_count
    }

    /// Obnoví dříve uložený FFB-ověřený profil volantu z `wheel_vault/<game_id>/`, pokud se živý soubor na disku liší.
    pub fn restore_vault_for_game(&mut self, game_id: &str) -> usize {
        let (Some(ref docs), Some(ref vault_root)) = (&self.docs_dir, &self.vault_root) else {
            return 0;
        };
        let game_vault = vault_root.join(game_id.to_ascii_lowercase());
        if !game_vault.exists() {
            return 0;
        }
        let mut vault_files = Vec::new();
        Self::walk_vault_files(&game_vault, &game_vault, &mut vault_files);

        let mut restored = 0;
        for (rel, vault_file) in vault_files {
            let Ok(vault_bytes) = fs::read(&vault_file) else {
                continue;
            };
            if vault_bytes.is_empty() {
                continue;
            }
            let live_target = docs.join(&rel);
            let live_same = fs::read(&live_target)
                .map(|b| fnv1a_64(&b) == fnv1a_64(&vault_bytes))
                .unwrap_or(false);
            if live_same {
                continue;
            }
            if let Some(parent) = live_target.parent() {
                if !parent.exists() {
                    continue;
                }
            }
            ensure_backup_once(&live_target);
            if fs::write(&live_target, &vault_bytes).is_ok() {
                self.last_captured_hashes
                    .insert(live_target, fnv1a_64(&vault_bytes));
                restored += 1;
            }
        }
        restored
    }

    fn walk_vault_files(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, PathBuf)>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                Self::walk_vault_files(root, &p, out);
            } else if p.is_file() {
                if let Ok(rel) = p.strip_prefix(root) {
                    out.push((rel.to_path_buf(), p));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dsffb_autowheel_{tag}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_patch_acc_controls_switches_keyboard_to_wheel_and_migrates_vjoy_y_axis() {
        let tmp = unique_temp_dir("acc");
        let cpath = tmp.join("controls.json");
        let sample = serde_json::json!({
            "carControllerMode": 2,
            "commandSettings": {
                "steerLock": 900,
                "commandDevices": [
                    {
                        "device": { "productName": "vJoy Device" },
                        "raceCommandAxisList": [
                            { "code": "Steer", "axisIndex": 0 },
                            { "code": "Gas", "axisIndex": 1 },
                            { "code": "Brake", "axisIndex": 2 }
                        ]
                    }
                ]
            }
        });
        fs::write(&cpath, serde_json::to_string_pretty(&sample).unwrap()).unwrap();

        let changed = patch_acc_controls_json_at(&cpath).unwrap();
        assert!(changed);
        assert!(tmp.join("controls.json.dsffb_bak").exists());

        let parsed: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&cpath).unwrap()).unwrap();
        assert_eq!(parsed["carControllerMode"].as_i64(), Some(0));
        let axes = parsed["commandSettings"]["commandDevices"][0]["raceCommandAxisList"]
            .as_array()
            .unwrap();
        assert_eq!(axes[1]["code"].as_str(), Some("Gas"));
        assert_eq!(axes[1]["axisIndex"].as_i64(), Some(5)); // Rz

        // Druhé spuštění na již opraveném souboru nic nepřepisuje
        assert!(!patch_acc_controls_json_at(&cpath).unwrap());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_patch_ac_controls_ini_switches_keyboard_to_wheel() {
        let tmp = unique_temp_dir("ac");
        let inipath = tmp.join("controls.ini");
        fs::write(&inipath, "[HEADER]\r\nINPUT_METHOD=KEYBOARD\r\n\r\n[STEER]\r\nJOY=0\r\n")
            .unwrap();

        assert!(patch_ac_controls_ini_at(&inipath).unwrap());
        let updated = fs::read_to_string(&inipath).unwrap();
        assert!(updated.contains("INPUT_METHOD=WHEEL\r\n"));
        assert!(tmp.join("controls.ini.dsffb_bak").exists());
        assert!(!patch_ac_controls_ini_at(&inipath).unwrap());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_ffb_verified_wheel_vault_saves_only_after_ffb_and_restores_on_reset() {
        let tmp = unique_temp_dir("vault");
        let docs = tmp.join("Documents");
        let vault = tmp.join("Vault");
        let ams2_prof = docs
            .join("Automobilista 2")
            .join("savegame")
            .join("123456")
            .join("automobilista 2")
            .join("profiles");
        fs::create_dir_all(&ams2_prof).unwrap();
        let sav_path = ams2_prof.join("default.controllersettings.v1.03.sav");

        // 1) Hráč má v AMS2 zatím Keyboard (žádné FFB pakety) -> trezor NESMÍ uložit Keyboard .sav!
        let keyboard_bytes = b"AMS2_BINARY_KEYBOARD_MODE_V103";
        fs::write(&sav_path, keyboard_bytes).unwrap();

        let catalog = crate::game_catalog::GameCatalog::load_builtin_only();
        let ams2_def = catalog.by_id("automobilista_2").unwrap().clone();
        let mut guardian = AutoGameWheelGuardian::with_paths(Some(docs.clone()), Some(vault.clone()));

        let _ = guardian.tick(Some(&ams2_def), 10, true, 0.5);
        let _ = guardian.tick(None, 10, true, 0.5);
        let _ = guardian.tick(None, 10, true, 0.5);
        assert!(!vault.join("automobilista_2").exists());

        // 2) Hráč přepne v AMS2 na Custom Wheel -> přijdou FFB pakety (10 -> 240) a hra uloží Wheel .sav
        let wheel_bytes = b"AMS2_BINARY_CUSTOM_WHEEL_VJOY_FFB_V103";
        fs::write(&sav_path, wheel_bytes).unwrap();
        let _ = guardian.tick(Some(&ams2_def), 10, true, 0.5);
        let _ = guardian.tick(Some(&ams2_def), 240, true, 0.5); // FFB potvrzeno!
        let _ = guardian.tick(None, 240, true, 0.1); // AMS2 ukončena
        let msg = guardian.tick(None, 240, true, 0.5); // doběhne 0.35s post-exit záloha
        assert!(msg.is_some());
        assert!(vault.join("automobilista_2").exists());

        // 3) Update hry nebo spuštění bez vJoy přepíše .sav zpět na Keyboard -> Guardian jej před startem obnoví!
        fs::write(&sav_path, keyboard_bytes).unwrap();
        let notices = guardian.run_startup_maintenance(None);
        assert!(notices.iter().any(|n| n.contains("Automobilista 2")));
        assert_eq!(fs::read(&sav_path).unwrap(), wheel_bytes);

        let _ = fs::remove_dir_all(&tmp);
    }
}
