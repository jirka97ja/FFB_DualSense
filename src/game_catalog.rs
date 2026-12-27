use crate::config::{OutputBackendMode, SavedProfile, SteeringScaleMode};
use crate::steam_scanner::{find_steam_root, parse_app_manifest_acf, parse_library_folders_vdf};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const BUILTIN_GAMES_JSON: &str = include_str!("../assets/games_builtin.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VJoyAxisLayout {
    /// Standardní 16-bit DirectInput závodní volant bez skrolování menu (X = řízení, Y/Rx/Ry = 16384 střed, Z = brzda L2, Rz = plyn R2)
    #[default]
    #[serde(rename = "directinput_wheel")]
    DirectInputWheel,
    /// Godot 4 / SDL GameControllerDB rozložení (X = řízení, Y/Rx/Ry = 16384 střed, Z = brzda L2, Rz = plyn R2, tlačítka b0..b16)
    #[serde(rename = "godot_sdl_triggers")]
    GodotSdlTriggers,
    /// Záložní nativní emulace Myš + Klávesnice
    #[serde(rename = "mouse_kb")]
    MouseKeyboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TelemetryDriverKind {
    /// Univerzální DirectInput Force Feedback přes vJoy + adaptivní syntéza otáček
    #[default]
    #[serde(rename = "directinput_ffb")]
    DirectInputFfb,
    /// Kunos Shared Memory (`Local\acpmf_*`: ACC, Assetto Corsa, AC EVO) + FFB záloha
    #[serde(rename = "kunos_shm")]
    KunosShm,
    /// Madness Engine `$pcars2$` Shared Memory (Automobilista 2, Project CARS 2) + FFB záloha
    #[serde(rename = "madness_shm")]
    MadnessShm,
    /// EA / Codemasters F1 UDP telemetrie (výchozí port 20777: F1 25, F1 24, F1 23) + FFB záloha
    #[serde(rename = "codemasters_f1_udp")]
    CodemastersF1Udp,
    /// OutGauge UDP telemetrie (výchozí port 4444: BeamNG.drive, Live for Speed) + FFB záloha
    #[serde(rename = "outgauge_udp")]
    OutGaugeUdp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CatalogScaleMode {
    #[default]
    #[serde(rename = "one_to_one")]
    OneToOne,
    #[serde(rename = "full_lock")]
    FullLock,
}

impl CatalogScaleMode {
    pub fn to_steering_scale_mode(self) -> SteeringScaleMode {
        match self {
            Self::OneToOne => SteeringScaleMode::OneToOneWithGame,
            Self::FullLock => SteeringScaleMode::FullLockMapped,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefaultProfileTemplate {
    pub name: String,
    pub max_angle_deg: f32,
    pub in_game_steer_lock_deg: f32,
    #[serde(default)]
    pub scale_mode: CatalogScaleMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameDefinition {
    pub id: String,
    pub title: String,
    pub short_title: String,
    #[serde(default)]
    pub steam_app_id: Option<u32>,
    #[serde(default)]
    pub install_folder: Option<String>,
    pub executables: Vec<String>,
    #[serde(default)]
    pub vjoy_layout: VJoyAxisLayout,
    #[serde(default)]
    pub telemetry_driver: TelemetryDriverKind,
    #[serde(default)]
    pub udp_port: Option<u16>,
    #[serde(default)]
    pub seed_always: bool,
    pub default_profile: DefaultProfileTemplate,
}

impl GameDefinition {
    pub fn uses_godot_sdl_vjoy_layout(&self) -> bool {
        self.vjoy_layout == VJoyAxisLayout::GodotSdlTriggers
    }

    pub fn build_default_saved_profile(&self) -> SavedProfile {
        let mut p = SavedProfile {
            name: self.default_profile.name.clone(),
            game_id: Some(self.id.clone()),
            game_tag: None,
            ..SavedProfile::default()
        };
        p.steering.max_angle_deg = self.default_profile.max_angle_deg.clamp(90.0, 1080.0);
        p.steering.in_game_steer_lock_deg = self
            .default_profile
            .in_game_steer_lock_deg
            .clamp(90.0, 1080.0);
        p.steering.scale_mode = self.default_profile.scale_mode.to_steering_scale_mode();
        p.mapping.output_mode = if self.vjoy_layout == VJoyAxisLayout::MouseKeyboard {
            OutputBackendMode::MouseKeyboard
        } else {
            OutputBackendMode::VJoyWheel
        };
        if self.telemetry_driver == TelemetryDriverKind::CodemastersF1Udp {
            p.leds.rpm_green_start_pct = 72.0;
            p.leds.rpm_shift_blink_pct = 96.5;
        }
        p
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GameCatalogFile {
    #[serde(default = "default_schema_ver")]
    pub schema_version: u32,
    #[serde(default)]
    pub games: Vec<GameDefinition>,
}

fn default_schema_ver() -> u32 {
    1
}

#[derive(Debug, Clone)]
pub struct GameCatalog {
    pub games: Vec<GameDefinition>,
    pub custom_games_count: usize,
}

impl Default for GameCatalog {
    fn default() -> Self {
        Self::load_builtin_only()
    }
}

impl GameCatalog {
    pub fn custom_games_path() -> PathBuf {
        if let Some(proj) = ProjectDirs::from("cz", "DualSenseFFB", "DualSenseFFBStudioV2") {
            let dir = proj.config_dir();
            let _ = fs::create_dir_all(dir);
            dir.join("custom_games.json")
        } else {
            PathBuf::from("custom_games.json")
        }
    }

    pub fn load_builtin_only() -> Self {
        let parsed: GameCatalogFile = serde_json::from_str(BUILTIN_GAMES_JSON)
            .expect("Vestavěný katalog assets/games_builtin.json musí být validní JSON");
        Self {
            games: parsed.games,
            custom_games_count: 0,
        }
    }

    /// Načte vestavěný katalog `games_builtin.json` a sloučí jej s volitelným `custom_games.json` v AppData
    pub fn load() -> Self {
        let mut catalog = Self::load_builtin_only();
        let custom_path = Self::custom_games_path();
        if !custom_path.exists() {
            let template = "{\n  \"schema_version\": 1,\n  \"games\": []\n}\n";
            let _ = fs::write(&custom_path, template);
            return catalog;
        }

        if let Ok(raw) = fs::read_to_string(&custom_path) {
            catalog.merge_custom_json_str(&raw);
        }
        catalog
    }

    pub fn merge_custom_json_str(&mut self, raw_json: &str) {
        if let Ok(custom) = serde_json::from_str::<GameCatalogFile>(raw_json) {
            for entry in custom.games {
                if entry.id.trim().is_empty() || entry.executables.is_empty() {
                    continue;
                }
                if let Some(existing) = self
                    .games
                    .iter_mut()
                    .find(|g| g.id.eq_ignore_ascii_case(&entry.id))
                {
                    *existing = entry;
                } else {
                    self.games.push(entry);
                    self.custom_games_count += 1;
                }
            }
        }
    }

    pub fn by_id(&self, id: &str) -> Option<&GameDefinition> {
        self.games.iter().find(|g| g.id.eq_ignore_ascii_case(id))
    }

    pub fn match_process_exe(&self, exe_name: &str) -> Option<&GameDefinition> {
        self.games.iter().find(|g| {
            g.executables
                .iter()
                .any(|e| e.eq_ignore_ascii_case(exe_name))
        })
    }

    pub fn infer_game_id_from_profile_name(&self, profile_name: &str) -> Option<String> {
        let low = profile_name.trim().to_ascii_lowercase();
        if low.is_empty() {
            return None;
        }
        if low == "gt4" || low.contains("gt3") || low.starts_with("acc") {
            return Some("acc".to_string());
        }
        for g in &self.games {
            let title_low = g.title.to_ascii_lowercase();
            let short_low = g.short_title.to_ascii_lowercase();
            let id_low = g.id.to_ascii_lowercase();
            if low.contains(&title_low)
                || (short_low.len() >= 3 && low.contains(&short_low))
                || (short_low.len() == 2 && (low == short_low || low.starts_with(&format!("{short_low} "))))
                || low.contains(&id_low)
            {
                return Some(g.id.clone());
            }
        }
        None
    }

    /// Jediným průchodem všech Steam knihoven zjistí ID všech her z katalogu, které má uživatel nainstalované
    pub fn scan_installed_steam_game_ids(&self) -> Vec<String> {
        let Some(steam_root) = find_steam_root() else {
            return Vec::new();
        };
        self.scan_installed_in_steam_root(&steam_root)
    }

    pub fn scan_installed_in_steam_root(&self, steam_root: &Path) -> Vec<String> {
        let mut libraries = vec![steam_root.to_path_buf()];
        let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(vdf_raw) = fs::read_to_string(&vdf_path) {
            for lib in parse_library_folders_vdf(&vdf_raw) {
                if !libraries.contains(&lib) {
                    libraries.push(lib);
                }
            }
        }

        let mut installed_ids = Vec::new();
        for game in &self.games {
            let mut found = false;
            for lib in &libraries {
                let steamapps = lib.join("steamapps");
                if let Some(app_id) = game.steam_app_id {
                    let manifest = steamapps.join(format!("appmanifest_{app_id}.acf"));
                    if let Ok(acf) = fs::read_to_string(&manifest) {
                        let (_name, _dir) = parse_app_manifest_acf(&acf);
                        found = true;
                        break;
                    }
                }
                if let Some(ref folder) = game.install_folder {
                    let dir = steamapps.join("common").join(folder);
                    if game.executables.iter().any(|exe| dir.join(exe).exists()) {
                        found = true;
                        break;
                    }
                }
            }
            if found {
                installed_ids.push(game.id.clone());
            }
        }
        installed_ids
    }

    /// Jediným průchodem seznamu procesů Windows zjistí, která hra z katalogu právě běží (a zda běží ACC)
    pub fn detect_running_game(&self) -> (Option<GameDefinition>, bool) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
            use windows_sys::Win32::System::Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            };

            let mut matched: Option<GameDefinition> = None;
            let mut acc_running = false;

            unsafe {
                let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
                if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                    return (None, false);
                }
                let mut entry: PROCESSENTRY32W = core::mem::zeroed();
                entry.dwSize = core::mem::size_of::<PROCESSENTRY32W>() as u32;

                if Process32FirstW(snap, &mut entry) != 0 {
                    loop {
                        let end = entry
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(entry.szExeFile.len());
                        let exe_name = String::from_utf16_lossy(&entry.szExeFile[..end]);

                        if let Some(def) = self.match_process_exe(&exe_name) {
                            if def.id == "acc" {
                                acc_running = true;
                            }
                            // Pokud běží jiná hra vedle ACC nebo první nalezená hra, uložíme ji
                            if matched.is_none() || def.id != "acc" {
                                matched = Some(def.clone());
                            }
                        }

                        if Process32NextW(snap, &mut entry) == 0 {
                            break;
                        }
                    }
                }
                let _ = CloseHandle(snap);
            }
            (matched, acc_running)
        }
        #[cfg(not(windows))]
        {
            (None, false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_catalog_loads_all_18_games_and_matches_exes() {
        let mut cat = GameCatalog::load_builtin_only();
        assert!(cat.games.len() >= 18);

        let qd = cat
            .match_process_exe("quickdrive.exe")
            .expect("Quickdrive musí být v katalogu");
        assert_eq!(qd.id, "quickdrive");
        assert!(qd.uses_godot_sdl_vjoy_layout());

        let ams2 = cat
            .match_process_exe("AMS2AVX.exe")
            .expect("AMS2 musí být v katalogu");
        assert_eq!(ams2.id, "automobilista_2");
        assert_eq!(ams2.telemetry_driver, TelemetryDriverKind::MadnessShm);

        let f1 = cat
            .match_process_exe("F1_25.exe")
            .expect("F1 25 musí být v katalogu");
        assert_eq!(f1.id, "f1_25");
        assert_eq!(f1.udp_port, Some(20777));

        let beam = cat
            .match_process_exe("BeamNG.drive.x64.exe")
            .expect("BeamNG musí být v katalogu");
        assert_eq!(beam.telemetry_driver, TelemetryDriverKind::OutGaugeUdp);

        // Test přidání uživatelské hry přes custom_games.json
        let custom_json = r#"{
            "schema_version": 1,
            "games": [
                {
                    "id": "my_custom_sim",
                    "title": "My Custom Rally",
                    "short_title": "CustomRally",
                    "executables": ["CustomRally64.exe"],
                    "vjoy_layout": "directinput_wheel",
                    "telemetry_driver": "directinput_ffb",
                    "default_profile": {
                        "name": "Custom Rally (540°)",
                        "max_angle_deg": 540.0,
                        "in_game_steer_lock_deg": 540.0,
                        "scale_mode": "full_lock"
                    }
                }
            ]
        }"#;
        cat.merge_custom_json_str(custom_json);
        assert_eq!(cat.custom_games_count, 1);
        let custom = cat
            .match_process_exe("customrally64.exe")
            .expect("Vlastní hra z custom_games.json musí být rozpoznána");
        let prof = custom.build_default_saved_profile();
        assert_eq!(prof.name, "Custom Rally (540°)");
        assert_eq!(prof.game_id.as_deref(), Some("my_custom_sim"));
        assert_eq!(prof.steering.max_angle_deg, 540.0);
    }
}
