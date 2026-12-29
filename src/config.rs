use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// Všechny vstupy a dotykové zóny DualSense pro vizuální výběr maker (ve stylu Steam Input)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DualSenseInputId {
    // Levá strana
    L2Full,
    L2Soft,
    L1,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    LeftStickMove,
    L3,

    // Střed a Touchpad (dotyk + klik)
    TouchLeftTouch,
    TouchCenterTouch,
    TouchRightTouch,
    TouchLeftClick,
    TouchCenterClick,
    TouchRightClick,
    Create,
    Options,
    PsButton,
    MicMute,

    // Pravá strana
    R2Full,
    R2Soft,
    R1,
    Triangle,
    Square,
    Circle,
    Cross,
    RightStickMove,
    R3,
}

impl DualSenseInputId {
    pub fn label_cz(self) -> &'static str {
        match self {
            Self::L2Full => "L2 (Plný stisk)",
            Self::L2Soft => "L2 (Jemný stisk)",
            Self::L1 => "L1",
            Self::DpadUp => "Šipka nahoru",
            Self::DpadDown => "Šipka dolů",
            Self::DpadLeft => "Šipka doleva",
            Self::DpadRight => "Šipka doprava",
            Self::LeftStickMove => "Levý stick (pohyb)",
            Self::L3 => "L3 (Klik sticku)",
            Self::TouchLeftTouch => "Dotek levého trackpadu",
            Self::TouchCenterTouch => "Dotek středu trackpadu",
            Self::TouchRightTouch => "Dotek pravého trackpadu",
            Self::TouchLeftClick => "Klik levého trackpadu",
            Self::TouchCenterClick => "Klik středu trackpadu",
            Self::TouchRightClick => "Klik pravého trackpadu",
            Self::Create => "Create / Share",
            Self::Options => "Options",
            Self::PsButton => "PS tlačítko",
            Self::MicMute => "Mute",
            Self::R2Full => "R2 (Plný)",
            Self::R2Soft => "R2 (Jemný)",
            Self::R1 => "R1",
            Self::Triangle => "Trojúhelník",
            Self::Square => "Čtvereček",
            Self::Circle => "Kolečko",
            Self::Cross => "Křížek (X)",
            Self::RightStickMove => "Pravý stick",
            Self::R3 => "R3",
        }
    }

    pub fn short_badge(self) -> &'static str {
        match self {
            Self::L2Full => "L2!",
            Self::L2Soft => "L2",
            Self::L1 => "L1",
            Self::DpadUp => "D-Nah",
            Self::DpadDown => "D-Dol",
            Self::DpadLeft => "D-Lev",
            Self::DpadRight => "D-Prav",
            Self::LeftStickMove => "LS",
            Self::L3 => "L3",
            Self::TouchLeftTouch => "TP-L",
            Self::TouchCenterTouch => "TP-S",
            Self::TouchRightTouch => "TP-P",
            Self::TouchLeftClick => "TPK-L",
            Self::TouchCenterClick => "TPK-S",
            Self::TouchRightClick => "TPK-P",
            Self::Create => "CRT",
            Self::Options => "OPT",
            Self::PsButton => "PS",
            Self::MicMute => "MUTE",
            Self::R2Full => "R2!",
            Self::R2Soft => "R2",
            Self::R1 => "R1",
            Self::Triangle => "Troj.",
            Self::Square => "Čtv.",
            Self::Circle => "O",
            Self::Cross => "X",
            Self::RightStickMove => "RS",
            Self::R3 => "R3",
        }
    }

    pub const ALL: &'static [DualSenseInputId] = &[
        Self::L2Full,
        Self::L2Soft,
        Self::L1,
        Self::DpadUp,
        Self::DpadDown,
        Self::DpadLeft,
        Self::DpadRight,
        Self::LeftStickMove,
        Self::L3,
        Self::TouchLeftTouch,
        Self::TouchCenterTouch,
        Self::TouchRightTouch,
        Self::TouchLeftClick,
        Self::TouchCenterClick,
        Self::TouchRightClick,
        Self::Create,
        Self::Options,
        Self::PsButton,
        Self::MicMute,
        Self::R2Full,
        Self::R2Soft,
        Self::R1,
        Self::Triangle,
        Self::Square,
        Self::Circle,
        Self::Cross,
        Self::RightStickMove,
        Self::R3,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GyroClutchMode {
    /// Gyro je neustále zapnuté; vybraná tlačítka ho při držení dočasně potlačí (pro přechycení rukou)
    SuppressWhileHeld,
    /// Gyro snímá pouze tehdy, když držíš vybrané tlačítko/dotyk
    EnableWhileHeld,
    /// Stisk vybraného tlačítka přepne gyro zapnuto/vypnuto
    ToggleOnPress,
}

impl GyroClutchMode {
    pub fn label_cz(self) -> &'static str {
        match self {
            Self::SuppressWhileHeld => "Potlačit gyro při držení (Gyro spojka / přechycení)",
            Self::EnableWhileHeld => "Zapnout gyro jen při držení",
            Self::ToggleOnPress => "Přepnout gyro stiskem (Zap/Vyp)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SteeringScaleMode {
    /// Přesná 1:1 synchronizace úhlu s volantem ve hře (1° v ruce = 1° v ACC, doraz na Max. úhlu)
    OneToOneWithGame,
    /// Plný rejd kol namapovaný na Max. úhel (100 % vytočení kol na Max. úhlu – ve hře se točí rychleji)
    FullLockMapped,
}

impl Default for SteeringScaleMode {
    fn default() -> Self {
        Self::OneToOneWithGame
    }
}

impl SteeringScaleMode {
    pub fn label_cz(self) -> &'static str {
        match self {
            Self::OneToOneWithGame => {
                "1:1 Synchronizace s volantem ve hře (1° v ruce = přesně 1° v ACC)"
            }
            Self::FullLockMapped => {
                "Plný rejd kol na Max. úhlu (ve hře se volant otáčí více než ruce)"
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SteeringConfig {
    /// Maximální rozsah otáčení volantu (výchozí 360° = ±180° pro pohodlné řízení bez přechytávání)
    pub max_angle_deg: f32,
    /// Režim převodu úhlu do hry (výchozí 1:1 synchronizace proti Steer Locku 900° v ACC)
    pub scale_mode: SteeringScaleMode,
    /// Nastavený Steer Lock přímo v menu hry ACC (standardně 900° pro přesnou 1:1 shodu u všech vozů)
    pub in_game_steer_lock_deg: f32,
    /// Zastavit výstup volantu na nastaveném Max. úhlu současně s vibrací Soft-Lock dorazu
    pub clamp_output_at_max_angle: bool,
    /// Automaticky převzít reálný zámek volantu podle GT3/GT4 auta v ACC
    pub auto_lock_from_car: bool,
    /// Mrtvá zóna kolem středu ve stupních
    pub deadzone_deg: f32,
    /// Křivka citlivosti kolem středu (1.0 = čistě lineární 1:1)
    pub linearity_gamma: f32,
    /// Mezní frekvence Biquad filtru akcelerometru pro odrušení vibrací rukojetí
    pub accel_lowpass_hz: f32,
    /// Síla gravitační korekce proti driftu gyra na 3D kouli
    pub sphere_gravity_gain: f32,
    /// Kombinace tlačítek pro okamžité vycentrování volantu (všechna vybraná naráz = makro)
    pub recenter_macro: Vec<DualSenseInputId>,
    /// Při vycentrování zároveň uložit aktuální sklon (pitch) držení ovladače
    pub recenter_updates_pitch: bool,
    /// Tlačítka pro ovládání/potlačení gyra (každé ze seznamu aktivuje režim stejně jako ve Steamu)
    pub gyro_clutch_buttons: Vec<DualSenseInputId>,
    pub gyro_clutch_mode: GyroClutchMode,
}

impl Default for SteeringConfig {
    fn default() -> Self {
        Self {
            max_angle_deg: 360.0,
            scale_mode: SteeringScaleMode::OneToOneWithGame,
            in_game_steer_lock_deg: 900.0,
            clamp_output_at_max_angle: true,
            auto_lock_from_car: false,
            deadzone_deg: 0.4,
            linearity_gamma: 1.0,
            accel_lowpass_hz: 15.0,
            sphere_gravity_gain: 0.65,
            recenter_macro: vec![DualSenseInputId::MicMute],
            recenter_updates_pitch: true,
            gyro_clutch_buttons: vec![DualSenseInputId::TouchRightTouch],
            gyro_clutch_mode: GyroClutchMode::SuppressWhileHeld,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetGameMode {
    /// Automaticky přepne podle právě běžící hry (Quickdrive vs. ACC)
    Auto,
    /// Vynutit Assetto Corsa Competizione
    Acc,
    /// Vynutit Quickdrive
    Quickdrive,
}

impl Default for TargetGameMode {
    fn default() -> Self {
        Self::Auto
    }
}

impl TargetGameMode {
    pub const ALL: &'static [TargetGameMode] = &[Self::Auto, Self::Acc, Self::Quickdrive];

    pub fn label_cz(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Acc => "ACC",
            Self::Quickdrive => "Quickdrive",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputBackendMode {
    /// Primární 16-bit DirectInput FFB virtuální volant vJoy #1
    VJoyWheel,
    /// Záložní nativní emulace Myš + Klávesnice (Win32 SendInput)
    MouseKeyboard,
}

impl Default for OutputBackendMode {
    fn default() -> Self {
        Self::VJoyWheel
    }
}

impl OutputBackendMode {
    pub fn label_cz(self) -> &'static str {
        match self {
            Self::VJoyWheel => "Volant (vJoy)",
            Self::MouseKeyboard => "Myš + Klávesnice",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MappingConfig {
    /// Výstupní režim profilu (vJoy FFB volant vs. záložní Myš + Klávesnice)
    pub output_mode: OutputBackendMode,
    /// Citlivost emulace myši v pixelech na 1° otočení volantu (pro záložní režim v Quickdrive)
    pub mouse_sensitivity_px_per_deg: f32,
    /// Omezit injektování myši a kláves pouze na aktivní okno hry (nikdy nezasahuje do našeho UI)
    pub mouse_restrict_to_game_window: bool,
    /// Podřazení (výchozí Šipka dolů – levý palec bez puštění brzdy L2)
    pub shift_down: DualSenseInputId,
    /// Přeřazení nahoru (výchozí Křížek X – pravý palec bez puštění plynu R2)
    pub shift_up: DualSenseInputId,
    /// Zapnout Touchpad jako 4-zónový Button Box (náhrada za D-Pad pro MFD v ACC)
    pub touchpad_button_box_enabled: bool,
    /// Vyžadovat fyzické promáčknutí touchpadu pro sepnutí zóny Button Boxu
    pub touchpad_require_click: bool,
}

impl Default for MappingConfig {
    fn default() -> Self {
        Self {
            output_mode: OutputBackendMode::VJoyWheel,
            mouse_sensitivity_px_per_deg: 14.0,
            mouse_restrict_to_game_window: true,
            shift_down: DualSenseInputId::DpadDown,
            shift_up: DualSenseInputId::Cross,
            touchpad_button_box_enabled: true,
            touchpad_require_click: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TriggerSafetyConfig {
    /// 10-zónová křivka odporu brzdy L2 (0.0 ..= 1.0 před aplikací bezpečnostního stropu)
    pub brake_curve: [f32; 10],
    /// 10-zónová křivka odporu plynu R2 (0.0 ..= 1.0)
    pub throttle_curve: [f32; 10],
    /// Aktivovat efekt rychlého zpětného kopání („pistole“) na L2 při zásahu ABS
    pub abs_effect_enabled: bool,
    pub abs_frequency_hz: u8,
    pub abs_strength_pct: f32,
    /// Aktivovat chvění plynu R2 při prokluzu kol / zásahu kontroly trakce (TC)
    pub tc_slip_effect_enabled: bool,
    pub tc_frequency_hz: u8,
    pub tc_strength_pct: f32,

    // --- Bezpečnostní a chladicí prvky pro dlouhou životnost motůrků ---
    /// Maximální povolený výkon motůrku triggeru v % (např. 65 %)
    pub max_motor_power_pct: f32,
    /// 1. pásmo podržení (např. >= 70 % stisku -> po 1.0 s klesne na 45 %)
    pub hold_zone1_press_pct: f32,
    pub hold_zone1_delay_sec: f32,
    pub hold_zone1_reduced_pct: f32,
    /// 2. pásmo hlubokého podržení (např. >= 80 % stisku -> po 0.6 s klesne ještě níže na 30 %)
    pub hold_zone2_press_pct: f32,
    pub hold_zone2_delay_sec: f32,
    pub hold_zone2_reduced_pct: f32,
    /// Rychlost plynulého poklesu síly (v % za sekundu), aby nedošlo k cuknutí při brzdění
    pub decay_slew_rate_pct_per_sec: f32,
    /// Ochranný polštář na krajích dráhy (např. 4 % -> na 0..4 % a 96..100 % nulová síla šneku)
    pub end_stop_cushion_pct: f32,
    /// Virtuální tepelná pojistka vinutí (při přehřátí nad 80 % dočasně utlumí odpor)
    pub thermal_fuse_enabled: bool,
    /// Automaticky uvolnit triggery na 0 % v menu, pauze nebo při stání v boxech
    pub auto_park_when_stationary: bool,
}

impl Default for TriggerSafetyConfig {
    fn default() -> Self {
        Self {
            // Progresivní hydraulická GT3 brzda (s volnými kraji pro šetrnost k převodům)
            brake_curve: [0.05, 0.22, 0.35, 0.48, 0.62, 0.76, 0.88, 0.96, 1.00, 0.35],
            // Lehká vratná pružina plynového pedálu
            throttle_curve: [0.05, 0.16, 0.20, 0.24, 0.28, 0.32, 0.36, 0.40, 0.44, 0.20],
            abs_effect_enabled: true,
            abs_frequency_hz: 38,
            abs_strength_pct: 62.0,
            tc_slip_effect_enabled: true,
            tc_frequency_hz: 26,
            tc_strength_pct: 48.0,

            max_motor_power_pct: 65.0,
            hold_zone1_press_pct: 70.0,
            hold_zone1_delay_sec: 1.0,
            hold_zone1_reduced_pct: 45.0,
            hold_zone2_press_pct: 80.0,
            hold_zone2_delay_sec: 0.6,
            hold_zone2_reduced_pct: 28.0,
            decay_slew_rate_pct_per_sec: 35.0,
            end_stop_cushion_pct: 4.0,
            thermal_fuse_enabled: true,
            auto_park_when_stationary: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HapticsConfig {
    pub master_gain: f32,
    /// Vibrace při dosažení maximálního úhlu natočení volantu (Soft-Lock doraz)
    pub soft_lock_gain: f32,
    /// Přejezd obrubníků (asymetricky levá/pravá rukojeť)
    pub kerb_gain: f32,
    /// Smyk pneumatik v rukojetích
    pub slip_gain: f32,
    /// Krátký mechanický ráz při přeřazení
    pub shift_kick_gain: f32,
    /// Jemné vrnění motoru
    pub engine_texture_gain: f32,
}

impl Default for HapticsConfig {
    fn default() -> Self {
        Self {
            master_gain: 0.85,
            soft_lock_gain: 1.00,
            kerb_gain: 0.85,
            slip_gain: 0.70,
            shift_kick_gain: 0.65,
            engine_texture_gain: 0.12,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LedConfig {
    pub side_rgb_enabled: bool,
    pub player_5_leds_enabled: bool,
    pub rpm_on_side_rgb: bool,
    pub rpm_on_5_leds_left_to_right: bool,
    /// Od kolika % max otáček začíná zelené rozsvěcení
    pub rpm_green_start_pct: f32,
    /// Od kolika % max otáček bliká shift-light (omezovač)
    pub rpm_shift_blink_pct: f32,
    /// Červené blikání při aktivním ABS
    pub abs_red_blink_enabled: bool,
    /// Fialové svícení bočních LED při smyku kol
    pub slip_purple_enabled: bool,
    pub slip_trigger_threshold: f32,
    /// Traťové vlajky s kontrastním oddělením (Bílá -> Žlutá/Modrá -> Bílá)
    pub track_flags_contrast_enabled: bool,
    pub brightness_pct: f32,
}

impl Default for LedConfig {
    fn default() -> Self {
        Self {
            side_rgb_enabled: true,
            player_5_leds_enabled: true,
            rpm_on_side_rgb: true,
            rpm_on_5_leds_left_to_right: true,
            rpm_green_start_pct: 68.0,
            rpm_shift_blink_pct: 96.0,
            abs_red_blink_enabled: true,
            slip_purple_enabled: true,
            slip_trigger_threshold: 0.35,
            track_flags_contrast_enabled: true,
            brightness_pct: 90.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiThemePreset {
    SoftGraphiteBlue,
    CarbonAmber,
    ObsidianMono,
    DaylightAluminum,
}

impl Default for UiThemePreset {
    fn default() -> Self {
        Self::SoftGraphiteBlue
    }
}

impl UiThemePreset {
    pub const ALL: &'static [UiThemePreset] = &[
        Self::SoftGraphiteBlue,
        Self::CarbonAmber,
        Self::ObsidianMono,
        Self::DaylightAluminum,
    ];

    pub fn label_cz(self) -> &'static str {
        match self {
            Self::SoftGraphiteBlue => "Grafit & Modrá",
            Self::CarbonAmber => "Karbon & Jantar",
            Self::ObsidianMono => "Obsidián (Mono)",
            Self::DaylightAluminum => "Světlý Hliník",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::SoftGraphiteBlue => Self::CarbonAmber,
            Self::CarbonAmber => Self::ObsidianMono,
            Self::ObsidianMono => Self::DaylightAluminum,
            Self::DaylightAluminum => Self::SoftGraphiteBlue,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CornerStyle {
    /// Hranaté 90° rohy
    Sharp,
    /// Klasické G1 kruhové zaoblení (tečné napojení s konstantní křivostí 1/R)
    G1,
    /// Spojité G2 zaoblení (superelipsa / squircle s nulovým skokem křivosti)
    G2,
}

impl Default for CornerStyle {
    fn default() -> Self {
        Self::G2
    }
}

impl CornerStyle {
    pub const ALL: &'static [CornerStyle] = &[Self::Sharp, Self::G1, Self::G2];

    pub fn title_cz(self) -> &'static str {
        match self {
            Self::Sharp => "Hranaté",
            Self::G1 => "G1",
            Self::G2 => "G2",
        }
    }

    pub fn subtitle_cz(self) -> &'static str {
        match self {
            Self::Sharp => "Ostré 90°",
            Self::G1 => "Kruhové",
            Self::G2 => "Spojité",
        }
    }
}

/// Zpětná kompatibilita pro starší konfigurace (v2.6–v2.7)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProfileGameTag {
    Acc,
    Quickdrive,
    Automobilista2,
    F1_25,
}

impl ProfileGameTag {
    pub fn to_catalog_id(self) -> &'static str {
        match self {
            Self::Acc => "acc",
            Self::Quickdrive => "quickdrive",
            Self::Automobilista2 => "automobilista_2",
            Self::F1_25 => "f1_25",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemConfig {
    /// Číslo vJoy zařízení ve Windows (standardně 1)
    pub vjoy_device_id: u32,
    /// Aktivně vybraná cílová hra (vždy Auto)
    pub target_game: TargetGameMode,
    /// Seznam ID her z katalogu, pro které už byl jednou vytvořen výchozí profil (aby se po ručním smazání nevnucoval znovu)
    pub seeded_game_ids: Vec<String>,
    /// Preferovaný (naposledy zvolený) název profilu pro každé ID hry z katalogu
    pub preferred_profiles_by_game: BTreeMap<String, String>,
    /// Zpětná kompatibilita se staršími poli v2.6–v2.7
    pub quickdrive_profile_seeded: bool,
    pub ams2_f125_profiles_seeded: bool,
    pub preferred_acc_profile: String,
    pub preferred_quickdrive_profile: String,
    pub preferred_ams2_profile: String,
    pub preferred_f1_25_profile: String,
    /// Při spuštění automaticky stáhnout a nainstalovat chybějící ovladače vJoy + HidHide
    pub auto_install_drivers_on_startup: bool,
    /// Automaticky skrýt fyzický DualSense přes HidHide proti duplikaci ve hře
    pub auto_hidhide_cloak: bool,
    /// Automaticky zapnout Shared Memory v ACC (broadcasting.json)
    pub auto_configure_acc_telemetry: bool,
    /// Automaticky nastavit v ACC controls.json Steer Lock na 900° (pro 1:1 synchronizaci volantu)
    pub auto_sync_acc_steer_lock: bool,
    /// Beta: Automatické přepínání režimu Volant / telemetrie v otevřených konfiguracích her a FFB trezor profilů volantu
    pub beta_auto_wheel_config: bool,
    /// Jednorázová migrace v2.8.2 pro plný 100% rozsah osy X v Automobilista 2 / Project CARS 2
    pub ams2_full_lock_migrated_v282: bool,
    /// Při spuštění tiše na pozadí zkontrolovat dostupnost nové verze na GitHubu
    pub auto_check_updates_on_startup: bool,
    /// Při křížku minimalizovat do System Tray místo ukončení, pokud běží hra
    pub close_to_tray_while_racing: bool,
    /// Zdroj aktualizací (výchozí GitHub repozitář FFB_DualSense nebo přímá URL na manifest.json)
    pub updater_endpoint: String,
    pub active_profile_name: String,
    /// Vybraný vizuální design aplikace (4 barevná schémata)
    pub ui_theme: UiThemePreset,
    /// Zpětná kompatibilita se starší volbou G2
    pub use_g2_rounding: bool,
    /// Styl rohů celého rozhraní: Hranaté / G1 (kruhové) / G2 (spojitá křivost)
    pub corner_style: CornerStyle,
    /// Měřítko a vektorová ostrost UI (1.0 = 100 %, 1.10 = 110 %, 1.25 = 125 %)
    pub ui_scale: f32,
}

impl Default for SystemConfig {
    fn default() -> Self {
        Self {
            vjoy_device_id: 1,
            target_game: TargetGameMode::Auto,
            seeded_game_ids: vec!["acc".to_string()],
            preferred_profiles_by_game: BTreeMap::new(),
            quickdrive_profile_seeded: false,
            ams2_f125_profiles_seeded: false,
            preferred_acc_profile: "ACC – Výchozí".to_string(),
            preferred_quickdrive_profile: "Quickdrive (260°)".to_string(),
            preferred_ams2_profile: "Automobilista 2 (540°)".to_string(),
            preferred_f1_25_profile: "F1 25 (360°)".to_string(),
            auto_install_drivers_on_startup: true,
            auto_hidhide_cloak: true,
            auto_configure_acc_telemetry: true,
            auto_sync_acc_steer_lock: true,
            beta_auto_wheel_config: true,
            ams2_full_lock_migrated_v282: false,
            auto_check_updates_on_startup: true,
            close_to_tray_while_racing: false,
            updater_endpoint: crate::updater::DEFAULT_GITHUB_REPO_URL.to_string(),
            active_profile_name: "ACC – Výchozí".to_string(),
            ui_theme: UiThemePreset::SoftGraphiteBlue,
            use_g2_rounding: true,
            corner_style: CornerStyle::G2,
            ui_scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedProfile {
    pub name: String,
    /// Parametrické ID hry z katalogu (`games_builtin.json` / `custom_games.json`), např. `"acc"`, `"quickdrive"`, `"automobilista_2"`, `"f1_25"`
    pub game_id: Option<String>,
    /// Zpětná kompatibilita se starším polem z v2.6–v2.7
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_tag: Option<ProfileGameTag>,
    pub steering: SteeringConfig,
    pub mapping: MappingConfig,
    pub triggers: TriggerSafetyConfig,
    pub haptics: HapticsConfig,
    pub leds: LedConfig,
}

impl Default for SavedProfile {
    fn default() -> Self {
        Self {
            name: "ACC – Výchozí".to_string(),
            game_id: Some("acc".to_string()),
            game_tag: None,
            steering: SteeringConfig::default(),
            mapping: MappingConfig::default(),
            triggers: TriggerSafetyConfig::default(),
            haptics: HapticsConfig::default(),
            leds: LedConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub steering: SteeringConfig,
    pub mapping: MappingConfig,
    pub triggers: TriggerSafetyConfig,
    pub haptics: HapticsConfig,
    pub leds: LedConfig,
    pub system: SystemConfig,
    pub profiles: Vec<SavedProfile>,
    pub active_profile_index: usize,
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        if let Some(proj) = ProjectDirs::from("cz", "DualSenseFFB", "DualSenseFFBStudioV2") {
            let dir = proj.config_dir();
            let _ = fs::create_dir_all(dir);
            dir.join("config_v2.json")
        } else {
            PathBuf::from("config_v2.json")
        }
    }

    fn migrate_legacy_fields(&mut self, catalog: &crate::game_catalog::GameCatalog) {
        if self.system.updater_endpoint.trim().is_empty()
            || self
                .system
                .updater_endpoint
                .contains("gierczakjirka/Dualsence-ForceFeedback")
        {
            self.system.updater_endpoint = crate::updater::DEFAULT_GITHUB_REPO_URL.to_string();
        }

        if self.system.quickdrive_profile_seeded
            && !self
                .system
                .seeded_game_ids
                .iter()
                .any(|id| id == "quickdrive")
        {
            self.system.seeded_game_ids.push("quickdrive".to_string());
        }
        if self.system.ams2_f125_profiles_seeded {
            for id in ["automobilista_2", "f1_25"] {
                if !self.system.seeded_game_ids.iter().any(|s| s == id) {
                    self.system.seeded_game_ids.push(id.to_string());
                }
            }
        }

        for (id, legacy_pref) in [
            ("acc", self.system.preferred_acc_profile.clone()),
            ("quickdrive", self.system.preferred_quickdrive_profile.clone()),
            ("automobilista_2", self.system.preferred_ams2_profile.clone()),
            ("f1_25", self.system.preferred_f1_25_profile.clone()),
        ] {
            if !legacy_pref.trim().is_empty()
                && !self.system.preferred_profiles_by_game.contains_key(id)
            {
                self.system
                    .preferred_profiles_by_game
                    .insert(id.to_string(), legacy_pref);
            }
        }

        for p in &mut self.profiles {
            if p.game_id.is_none() {
                if let Some(tag) = p.game_tag.take() {
                    p.game_id = Some(tag.to_catalog_id().to_string());
                } else {
                    p.game_id = catalog.infer_game_id_from_profile_name(&p.name);
                }
            } else {
                p.game_tag = None;
            }
            if let Some(ref gid) = p.game_id {
                if !self
                    .system
                    .seeded_game_ids
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(gid))
                {
                    self.system.seeded_game_ids.push(gid.clone());
                }
            }
        }

        if !self.system.ams2_full_lock_migrated_v282 {
            self.system.ams2_full_lock_migrated_v282 = true;
            let mut active_updated = false;
            for (idx, p) in self.profiles.iter_mut().enumerate() {
                let is_madness = p
                    .game_id
                    .as_deref()
                    .map(|id| {
                        id.eq_ignore_ascii_case("automobilista_2")
                            || id.eq_ignore_ascii_case("project_cars_2")
                    })
                    .unwrap_or(false);
                if is_madness && (p.steering.in_game_steer_lock_deg - 900.0).abs() < 1.0 {
                    p.steering.in_game_steer_lock_deg = 540.0;
                    p.steering.scale_mode = SteeringScaleMode::FullLockMapped;
                    if idx == self.active_profile_index {
                        active_updated = true;
                    }
                }
            }
            if active_updated {
                self.apply_selected_slot_to_active();
            }
        }
    }

    pub fn ensure_profiles_initialized(&mut self) {
        let catalog = crate::game_catalog::GameCatalog::load_builtin_only();
        self.ensure_profiles_initialized_with_catalog(&catalog);
    }

    pub fn ensure_profiles_initialized_with_catalog(
        &mut self,
        catalog: &crate::game_catalog::GameCatalog,
    ) {
        if self.profiles.is_empty() {
            let base_name = if self.system.active_profile_name.trim().is_empty() {
                "ACC – Výchozí".to_string()
            } else {
                self.system.active_profile_name.clone()
            };
            self.profiles.push(SavedProfile {
                name: base_name.clone(),
                game_id: Some("acc".to_string()),
                game_tag: None,
                steering: self.steering.clone(),
                mapping: self.mapping.clone(),
                triggers: self.triggers.clone(),
                haptics: self.haptics.clone(),
                leds: self.leds.clone(),
            });

            // Na čisté instalaci vytvoříme jen základní sadu pro ACC (`seed_always`),
            // ostatní hry z katalogu (18+ her) se vytvoří automaticky až při jejich nalezení na Steamu nebo při spuštění,
            // aby levý sloupec nebyl zahlcený cizími profily!
            let mut wet = SavedProfile {
                name: "ACC – Mokro".to_string(),
                game_id: Some("acc".to_string()),
                game_tag: None,
                steering: self.steering.clone(),
                mapping: self.mapping.clone(),
                triggers: self.triggers.clone(),
                haptics: self.haptics.clone(),
                leds: self.leds.clone(),
            };
            wet.steering.max_angle_deg = 420.0;
            wet.triggers.max_motor_power_pct = 52.0;
            wet.triggers.brake_curve =
                [0.04, 0.14, 0.24, 0.34, 0.46, 0.58, 0.68, 0.76, 0.82, 0.25];
            wet.haptics.master_gain = 0.75;
            self.profiles.push(wet);

            let mut gt4 = SavedProfile {
                name: "GT4".to_string(),
                game_id: Some("acc".to_string()),
                game_tag: None,
                steering: self.steering.clone(),
                mapping: self.mapping.clone(),
                triggers: self.triggers.clone(),
                haptics: self.haptics.clone(),
                leds: self.leds.clone(),
            };
            gt4.steering.max_angle_deg = 540.0;
            gt4.triggers.max_motor_power_pct = 60.0;
            self.profiles.push(gt4);

            for g in &catalog.games {
                if g.seed_always && !self.system.seeded_game_ids.iter().any(|s| s == &g.id) {
                    self.system.seeded_game_ids.push(g.id.clone());
                }
            }

            self.active_profile_index = 0;
            self.system.active_profile_name = base_name;
        }

        self.migrate_legacy_fields(catalog);

        if self.active_profile_index >= self.profiles.len() {
            self.active_profile_index = 0;
            self.apply_selected_slot_to_active();
        }
    }

    /// Automaticky vytvoří výchozí profil pro ty hry z katalogu, které aplikace poprvé najde nainstalované na Steamu nebo spuštěné.
    /// Pokud si uživatel profil později smaže, díky `seeded_game_ids` se už znovu nevnutí.
    pub fn seed_profiles_for_game_ids(
        &mut self,
        catalog: &crate::game_catalog::GameCatalog,
        detected_game_ids: &[String],
    ) -> bool {
        let mut added_any = false;
        for gid in detected_game_ids {
            let already_seeded = self
                .system
                .seeded_game_ids
                .iter()
                .any(|s| s.eq_ignore_ascii_case(gid));
            if already_seeded {
                continue;
            }
            let Some(def) = catalog.by_id(gid) else {
                continue;
            };
            self.system.seeded_game_ids.push(def.id.clone());

            let already_has_profile = self.profiles.iter().any(|p| {
                p.game_id
                    .as_deref()
                    .map(|id| id.eq_ignore_ascii_case(&def.id))
                    .unwrap_or(false)
            });
            if !already_has_profile {
                let new_prof = def.build_default_saved_profile();
                self.system
                    .preferred_profiles_by_game
                    .entry(def.id.clone())
                    .or_insert_with(|| new_prof.name.clone());
                self.profiles.push(new_prof);
                added_any = true;
            }
        }
        added_any
    }

    pub fn active_profile_game_id(
        &self,
        catalog: &crate::game_catalog::GameCatalog,
    ) -> Option<String> {
        self.profiles.get(self.active_profile_index).and_then(|p| {
            p.game_id
                .clone()
                .or_else(|| catalog.infer_game_id_from_profile_name(&p.name))
        })
    }

    fn remember_preferred_profile_for_slot(
        &mut self,
        index: usize,
        catalog: &crate::game_catalog::GameCatalog,
    ) {
        if let Some(slot) = self.profiles.get(index) {
            let gid = slot
                .game_id
                .clone()
                .or_else(|| catalog.infer_game_id_from_profile_name(&slot.name));
            if let Some(id) = gid {
                self.system
                    .preferred_profiles_by_game
                    .insert(id.to_ascii_lowercase(), slot.name.clone());
            }
        }
    }

    /// Automaticky vytvoří (při prvním spuštění dané hry) a přepne na odpovídající profil libovolné hry z katalogu
    pub fn auto_select_profile_for_game_id(
        &mut self,
        catalog: &crate::game_catalog::GameCatalog,
        game_id: &str,
    ) -> usize {
        self.sync_active_to_profiles();
        let gid_norm = game_id.to_ascii_lowercase();
        let _ = self.seed_profiles_for_game_ids(catalog, &[gid_norm.clone()]);

        if self
            .active_profile_game_id(catalog)
            .as_deref()
            .map(|s| s.eq_ignore_ascii_case(&gid_norm))
            .unwrap_or(false)
        {
            self.remember_preferred_profile_for_slot(self.active_profile_index, catalog);
            return self.active_profile_index;
        }

        let preferred_name = self
            .system
            .preferred_profiles_by_game
            .get(&gid_norm)
            .cloned();

        let target_idx = preferred_name
            .as_deref()
            .and_then(|pref| {
                self.profiles.iter().position(|p| {
                    let p_gid = p
                        .game_id
                        .clone()
                        .or_else(|| catalog.infer_game_id_from_profile_name(&p.name));
                    p.name.eq_ignore_ascii_case(pref)
                        && (p_gid
                            .as_deref()
                            .map(|s| s.eq_ignore_ascii_case(&gid_norm))
                            .unwrap_or(true))
                })
            })
            .or_else(|| {
                self.profiles.iter().position(|p| {
                    p.game_id
                        .clone()
                        .or_else(|| catalog.infer_game_id_from_profile_name(&p.name))
                        .as_deref()
                        .map(|s| s.eq_ignore_ascii_case(&gid_norm))
                        .unwrap_or(false)
                })
            });

        if let Some(idx) = target_idx {
            if idx != self.active_profile_index {
                self.active_profile_index = idx;
                self.apply_selected_slot_to_active();
            }
            self.remember_preferred_profile_for_slot(idx, catalog);
        }
        self.active_profile_index
    }

    pub fn sync_active_to_profiles(&mut self) {
        self.ensure_profiles_initialized();
        if let Some(slot) = self.profiles.get_mut(self.active_profile_index) {
            slot.steering = self.steering.clone();
            slot.mapping = self.mapping.clone();
            slot.triggers = self.triggers.clone();
            slot.haptics = self.haptics.clone();
            slot.leds = self.leds.clone();
            self.system.active_profile_name = slot.name.clone();
        }
    }

    fn apply_selected_slot_to_active(&mut self) {
        if let Some(slot) = self.profiles.get(self.active_profile_index) {
            self.steering = slot.steering.clone();
            self.mapping = slot.mapping.clone();
            self.triggers = slot.triggers.clone();
            self.haptics = slot.haptics.clone();
            self.leds = slot.leds.clone();
            self.system.active_profile_name = slot.name.clone();
        }
    }

    pub fn select_profile_or_sync_current(&mut self) {
        if self.active_profile_index >= self.profiles.len() {
            self.active_profile_index = 0;
        }
        self.apply_selected_slot_to_active();
    }

    pub fn select_profile(&mut self, index: usize) -> bool {
        self.sync_active_to_profiles();
        if index < self.profiles.len() && index != self.active_profile_index {
            let catalog = crate::game_catalog::GameCatalog::load_builtin_only();
            self.active_profile_index = index;
            self.apply_selected_slot_to_active();
            self.remember_preferred_profile_for_slot(index, &catalog);
            true
        } else {
            false
        }
    }

    pub fn add_profile_from_current(&mut self, name: String) -> usize {
        self.sync_active_to_profiles();
        let catalog = crate::game_catalog::GameCatalog::load_builtin_only();
        let trimmed = name.trim();
        let final_name = if trimmed.is_empty() {
            format!("Profil {}", self.profiles.len() + 1)
        } else {
            trimmed.to_string()
        };
        let inferred_id = catalog
            .infer_game_id_from_profile_name(&final_name)
            .or_else(|| self.active_profile_game_id(&catalog));

        self.profiles.push(SavedProfile {
            name: final_name.clone(),
            game_id: inferred_id,
            game_tag: None,
            steering: self.steering.clone(),
            mapping: self.mapping.clone(),
            triggers: self.triggers.clone(),
            haptics: self.haptics.clone(),
            leds: self.leds.clone(),
        });
        self.active_profile_index = self.profiles.len() - 1;
        self.system.active_profile_name = final_name;
        self.remember_preferred_profile_for_slot(self.active_profile_index, &catalog);
        self.active_profile_index
    }

    /// Přidá jeden importovaný profil do seznamu (pokud název už existuje, připojí ` (Import)`, aby nikdy nepřepsal stávající profil)
    pub fn import_single_profile(&mut self, mut imported: SavedProfile) -> String {
        self.sync_active_to_profiles();
        let catalog = crate::game_catalog::GameCatalog::load_builtin_only();

        let base_name = if imported.name.trim().is_empty() {
            "Importovaný profil".to_string()
        } else {
            imported.name.trim().to_string()
        };

        let mut candidate = base_name.clone();
        let mut suffix_num = 1usize;
        while self
            .profiles
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(&candidate))
        {
            candidate = if suffix_num == 1 {
                format!("{base_name} (Import)")
            } else {
                format!("{base_name} (Import {suffix_num})")
            };
            suffix_num += 1;
        }
        imported.name = candidate.clone();
        if imported.game_id.is_none() {
            if let Some(tag) = imported.game_tag.take() {
                imported.game_id = Some(tag.to_catalog_id().to_string());
            } else {
                imported.game_id = catalog.infer_game_id_from_profile_name(&imported.name);
            }
        } else {
            imported.game_tag = None;
        }

        self.profiles.push(imported);
        self.active_profile_index = self.profiles.len() - 1;
        self.apply_selected_slot_to_active();
        self.remember_preferred_profile_for_slot(self.active_profile_index, &catalog);
        candidate
    }

    pub fn delete_profile(&mut self, index: usize) -> bool {
        if self.profiles.len() <= 1 || index >= self.profiles.len() {
            return false;
        }
        self.sync_active_to_profiles();
        self.profiles.remove(index);
        if self.active_profile_index >= self.profiles.len() {
            self.active_profile_index = self.profiles.len() - 1;
        } else if index < self.active_profile_index {
            self.active_profile_index -= 1;
        }
        self.apply_selected_slot_to_active();
        true
    }

    pub fn load_or_default() -> Self {
        let catalog = crate::game_catalog::GameCatalog::load();
        let installed_steam_ids = catalog.scan_installed_steam_game_ids();
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<Self>(&raw) {
                cfg.ensure_profiles_initialized_with_catalog(&catalog);
                let seeded = cfg.seed_profiles_for_game_ids(&catalog, &installed_steam_ids);
                cfg.apply_selected_slot_to_active();
                cfg.system.target_game = TargetGameMode::Auto;
                if seeded {
                    let _ = cfg.save();
                }
                return cfg;
            }
        }
        let mut cfg = Self::default();
        cfg.ensure_profiles_initialized_with_catalog(&catalog);
        let _ = cfg.seed_profiles_for_game_ids(&catalog, &installed_steam_ids);
        cfg.apply_selected_slot_to_active();
        let _ = cfg.save();
        cfg
    }

    pub fn save(&mut self) -> Result<(), String> {
        self.sync_active_to_profiles();
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, json).map_err(|e| e.to_string())
    }

    /// Rychlé presety křivek brzdy pro testování v UI
    pub fn apply_brake_preset(&mut self, preset: BrakeCurvePreset) {
        self.triggers.brake_curve = match preset {
            BrakeCurvePreset::Gt3Hydraulic => {
                [0.05, 0.22, 0.35, 0.48, 0.62, 0.76, 0.88, 0.96, 1.00, 0.35]
            }
            BrakeCurvePreset::Linear => {
                [0.05, 0.15, 0.26, 0.37, 0.48, 0.59, 0.70, 0.81, 0.92, 0.30]
            }
            BrakeCurvePreset::LoadCellTwoStage => {
                [0.05, 0.14, 0.20, 0.32, 0.58, 0.82, 0.95, 1.00, 1.00, 0.35]
            }
            BrakeCurvePreset::SoftEndurance => {
                [0.04, 0.12, 0.20, 0.28, 0.38, 0.48, 0.58, 0.68, 0.75, 0.25]
            }
        };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrakeCurvePreset {
    Gt3Hydraulic,
    Linear,
    LoadCellTwoStage,
    SoftEndurance,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_catalog::GameCatalog;

    #[test]
    fn test_clean_install_only_seeds_acc_then_seeds_detected_games_on_demand() {
        let cat = GameCatalog::load_builtin_only();
        let mut cfg = AppConfig::default();
        cfg.ensure_profiles_initialized_with_catalog(&cat);

        // Čistá instalace vytvoří jen 3 profily ACC (levý sloupec není zahlcen 18 hrami!)
        assert_eq!(cfg.profiles.len(), 3);
        assert_eq!(cfg.active_profile_index, 0);

        // Jakmile Steam skener najde nainstalovaný Quickdrive a F1 25, vytvoří se jejich výchozí profily:
        let added = cfg.seed_profiles_for_game_ids(
            &cat,
            &["quickdrive".to_string(), "f1_25".to_string()],
        );
        assert!(added);
        assert_eq!(cfg.profiles.len(), 5);
        assert_eq!(cfg.profiles[3].name, "Quickdrive (260°)");
        assert_eq!(cfg.profiles[4].name, "F1 25 (360°)");

        // Pokud uživatel profil F1 25 ručně smaže, při dalším skenu už se znovu nevnutí:
        assert!(cfg.delete_profile(4));
        assert_eq!(cfg.profiles.len(), 4);
        let added_again = cfg.seed_profiles_for_game_ids(&cat, &["f1_25".to_string()]);
        assert!(!added_again);
        assert_eq!(cfg.profiles.len(), 4);
    }

    #[test]
    fn test_auto_select_profile_across_parametric_catalog_games() {
        let cat = GameCatalog::load_builtin_only();
        let mut cfg = AppConfig::default();
        cfg.ensure_profiles_initialized_with_catalog(&cat);

        // Uživatel na stole vybere "ACC – Mokro" (index 1) -> zapamatuje se jako preferovaný profil pro "acc"
        assert!(cfg.select_profile(1));

        // Poprvé spustí BeamNG.drive -> automaticky se vytvoří a přepne profil "BeamNG.drive (540°)"
        let beam_idx = cfg.auto_select_profile_for_game_id(&cat, "beamng_drive");
        assert_eq!(cfg.profiles[beam_idx].name, "BeamNG.drive (540°)");
        assert_eq!(cfg.steering.max_angle_deg, 540.0);

        // Poprvé spustí ETS2 -> automaticky se vytvoří a přepne profil "ETS2 (720°)"
        let ets_idx = cfg.auto_select_profile_for_game_id(&cat, "ets2");
        assert_eq!(cfg.profiles[ets_idx].name, "ETS2 (720°)");
        assert_eq!(cfg.steering.max_angle_deg, 720.0);

        // Vrátí se do ACC -> automaticky se přepne zpět na jeho oblíbené "ACC – Mokro" (420°)
        let acc_idx = cfg.auto_select_profile_for_game_id(&cat, "acc");
        assert_eq!(acc_idx, 1);
        assert_eq!(cfg.system.active_profile_name, "ACC – Mokro");
        assert_eq!(cfg.steering.max_angle_deg, 420.0);
    }
}
