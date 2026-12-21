use crate::led_engine::TrackFlag;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default)]
pub struct TelemetryFrame {
    pub acc_process_running: bool,
    pub shared_memory_connected: bool,
    pub is_live_on_track: bool,
    pub in_menu_or_parked: bool,
    pub car_model: String,
    pub track_name: String,
    /// Reálný maximální rejd volantu daného vozu v ACC (např. 480° McLaren, 800° Ferrari 296)
    pub car_real_steer_lock_deg: Option<f32>,

    pub speed_kmh: f32,
    pub rpm: i32,
    pub max_rpm: i32,
    /// Převodový stupeň (-1 = R, 0 = N, 1..=6 = rychlosti)
    pub gear: i32,
    pub abs_active: bool,
    pub tc_active: bool,
    pub rear_slip_or_tc: bool,
    pub max_wheel_slip: f32,
    pub kerb_left: f32,
    pub kerb_right: f32,
    pub flag: TrackFlag,
}

/// Vestavěný Demo Simulátor telemetrie (umožňuje v UI otestovat otáčky, smyk, ABS i vlajky bez zapnuté hry)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DemoTelemetrySimulator {
    pub enabled: bool,
    pub auto_race_loop: bool,
    pub manual_rpm_pct: f32,
    pub force_abs: bool,
    pub force_slip: bool,
    pub force_rear_wheelspin: bool,
    pub force_kerb_left: bool,
    pub force_kerb_right: bool,
    pub manual_flag: TrackFlag,
    phase_sec: f32,
}

impl Default for DemoTelemetrySimulator {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_race_loop: true,
            manual_rpm_pct: 75.0,
            force_abs: false,
            force_slip: false,
            force_rear_wheelspin: false,
            force_kerb_left: false,
            force_kerb_right: false,
            manual_flag: TrackFlag::None,
            phase_sec: 0.0,
        }
    }
}

impl DemoTelemetrySimulator {
    pub fn step(&mut self, dt: f32) -> TelemetryFrame {
        self.phase_sec = (self.phase_sec + dt) % 16.0;
        let max_rpm = 8250;

        if self.auto_race_loop {
            // 16s realistický okruhový cyklus:
            // 0..8s akcelerace přes kvalty 2 -> 3 -> 4 -> 5, 8..11s tvrdé brzdění s ABS,
            // 11..13.5s průjezd zatáčkou na obrubníku + lehký smyk, 13.5..16s výjezd s TC
            let t = self.phase_sec;
            let (gear, rpm_pct, speed, auto_abs, auto_slip, auto_tc, kl, kr) = if t < 8.0 {
                let g = 2 + (t / 2.0) as i32;
                let sub = (t % 2.0) / 2.0;
                (
                    g,
                    68.0 + sub * 31.0,
                    95.0 + t * 21.0,
                    false,
                    0.10,
                    false,
                    0.0,
                    0.0,
                )
            } else if t < 11.0 {
                let b = (t - 8.0) / 3.0;
                let gear_down = 5 - (b * 3.0) as i32;
                (
                    gear_down.max(2),
                    88.0 - b * 18.0,
                    260.0 - b * 165.0,
                    true,
                    0.20,
                    false,
                    0.0,
                    0.0,
                )
            } else if t < 13.5 {
                (2, 74.0, 98.0, false, 0.58, false, 0.75, 0.0)
            } else {
                let e = (t - 13.5) / 2.5;
                (
                    3,
                    76.0 + e * 22.0,
                    105.0 + e * 55.0,
                    false,
                    0.30,
                    true,
                    0.0,
                    0.65,
                )
            };

            TelemetryFrame {
                acc_process_running: true,
                shared_memory_connected: true,
                is_live_on_track: true,
                in_menu_or_parked: false,
                car_model: "ferrari_296_gt3 (DEMO)".to_string(),
                track_name: "Autodromo Nazionale Monza".to_string(),
                car_real_steer_lock_deg: Some(800.0),
                speed_kmh: speed,
                rpm: ((rpm_pct / 100.0) * max_rpm as f32) as i32,
                max_rpm,
                gear,
                abs_active: auto_abs || self.force_abs,
                tc_active: auto_tc || self.force_rear_wheelspin,
                rear_slip_or_tc: auto_tc || self.force_rear_wheelspin,
                max_wheel_slip: if self.force_slip { 0.72 } else { auto_slip },
                kerb_left: if self.force_kerb_left { 0.85 } else { kl },
                kerb_right: if self.force_kerb_right { 0.85 } else { kr },
                flag: self.manual_flag,
            }
        } else {
            let rpm = ((self.manual_rpm_pct / 100.0) * max_rpm as f32) as i32;
            TelemetryFrame {
                acc_process_running: true,
                shared_memory_connected: true,
                is_live_on_track: true,
                in_menu_or_parked: false,
                car_model: "porsche_992_gt3_r (DEMO)".to_string(),
                track_name: "Circuit de Spa-Francorchamps".to_string(),
                car_real_steer_lock_deg: Some(800.0),
                speed_kmh: 145.0,
                rpm,
                max_rpm,
                gear: 3,
                abs_active: self.force_abs,
                tc_active: self.force_rear_wheelspin,
                rear_slip_or_tc: self.force_rear_wheelspin,
                max_wheel_slip: if self.force_slip { 0.70 } else { 0.08 },
                kerb_left: if self.force_kerb_left { 0.85 } else { 0.0 },
                kerb_right: if self.force_kerb_right { 0.85 } else { 0.0 },
                flag: self.manual_flag,
            }
        }
    }
}

/// Databáze reálného maximálního natočení volantu pro vozy v Assetto Corsa Competizione
pub fn lookup_acc_car_steer_lock(car_model: &str) -> Option<f32> {
    let m = car_model.to_ascii_lowercase();
    if m.contains("ferrari_296") || m.contains("porsche_992") || m.contains("porsche_991") {
        Some(800.0)
    } else if m.contains("ferrari_488") || m.contains("mclaren_720s") || m.contains("mclaren_650s")
    {
        Some(480.0)
    } else if m.contains("bmw_m4_gt3") {
        Some(516.0)
    } else if m.contains("bmw_m6_gt3") {
        Some(565.0)
    } else if m.contains("lamborghini_huracan") || m.contains("audi_r8") {
        Some(620.0)
    } else if m.contains("amr_v8") || m.contains("mercedes_amg") || m.contains("bentley") {
        Some(640.0)
    } else if m.contains("honda_nsx") || m.contains("lexus_rc_f") || m.contains("ford_mustang") {
        Some(620.0)
    } else {
        None
    }
}

// =====================================================================
// Kunos Assetto Corsa Competizione Shared Memory C-struktury (#pragma pack(4))
// =====================================================================

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
struct SPageFilePhysics {
    packet_id: i32,
    gas: f32,
    brake: f32,
    fuel: f32,
    gear: i32,
    rpms: i32,
    steer_angle: f32,
    speed_kmh: f32,
    velocity: [f32; 3],
    acc_g: [f32; 3],
    wheel_slip: [f32; 4],
    wheel_load: [f32; 4],
    wheels_pressure: [f32; 4],
    wheel_angular_speed: [f32; 4],
    tyre_wear: [f32; 4],
    tyre_dirty_level: [f32; 4],
    tyre_core_temperature: [f32; 4],
    camber_rad: [f32; 4],
    suspension_travel: [f32; 4],
    drs: f32,
    tc: f32,
    heading: f32,
    pitch: f32,
    roll: f32,
    cg_height: f32,
    car_damage: [f32; 5],
    number_of_tyres_out: i32,
    pit_limiter_on: i32,
    abs: f32,
    kers_charge: f32,
    kers_input: f32,
    auto_shifter_on: i32,
    ride_height: [f32; 2],
    turbo_boost: f32,
    ballast: f32,
    air_density: f32,
    air_temp: f32,
    road_temp: f32,
    local_angular_vel: [f32; 3],
    final_ff: f32,
    performance_meter: f32,
    engine_brake: i32,
    ers_recovery_level: i32,
    ers_power_level: i32,
    ers_heat_charging: i32,
    ers_is_charging: i32,
    kers_current_kj: f32,
    drs_available: i32,
    drs_enabled: i32,
    brake_temp: [f32; 4],
    clutch: f32,
    tyre_temp_i: [f32; 4],
    tyre_temp_m: [f32; 4],
    tyre_temp_o: [f32; 4],
    is_ai_controlled: i32,
    tyre_contact_point: [[f32; 3]; 4],
    tyre_contact_normal: [[f32; 3]; 4],
    tyre_contact_heading: [[f32; 3]; 4],
    brake_bias: f32,
    local_velocity: [f32; 3],
    p2p_activations: i32,
    p2p_status: i32,
    current_max_rpm: i32,
    mz: [f32; 4],
    fx: [f32; 4],
    fy: [f32; 4],
    slip_ratio: [f32; 4],
    slip_angle: [f32; 4],
    tc_in_action: i32,
    abs_in_action: i32,
    suspension_damage: [f32; 4],
    tyre_temp: [f32; 4],
    water_temp: f32,
    brake_pressure: [f32; 4],
    front_brake_compound: i32,
    rear_brake_compound: i32,
    pad_life: [f32; 4],
    disc_life: [f32; 4],
    ignition_on: i32,
    starter_engine_on: i32,
    is_engine_running: i32,
    kerb_vibration: f32,
    slip_vibrations: f32,
    g_vibrations: f32,
    abs_vibrations: f32,
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
struct SPageFileGraphic {
    packet_id: i32,
    status: i32, // 0=OFF, 1=REPLAY, 2=LIVE, 3=PAUSE
    session: i32,
    current_time: [u16; 15],
    last_time: [u16; 15],
    best_time: [u16; 15],
    split: [u16; 15],
    completed_laps: i32,
    position: i32,
    i_current_time: i32,
    i_last_time: i32,
    i_best_time: i32,
    session_time_left: f32,
    distance_traveled: f32,
    is_in_pit: i32,
    current_sector_index: i32,
    last_sector_time: i32,
    number_of_laps: i32,
    tyre_compound: [u16; 33],
    replay_time_multiplier: f32,
    normalized_car_position: f32,
    active_cars: i32,
    car_coordinates: [[f32; 3]; 60],
    car_id: [i32; 60],
    player_car_id: i32,
    penalty_time: f32,
    flag: i32, // 0=NO_FLAG, 1=BLUE, 2=YELLOW, 3=BLACK, 4=WHITE, 5=CHECKERED
    penalty: i32,
    ideal_line_on: i32,
    is_in_pit_lane: i32,
    surface_grip: f32,
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
struct SPageFileStatic {
    sm_version: [u16; 15],
    ac_version: [u16; 15],
    number_of_sessions: i32,
    num_cars: i32,
    car_model: [u16; 33],
    track: [u16; 33],
    player_name: [u16; 33],
    player_surname: [u16; 33],
    player_nick: [u16; 33],
    sector_count: i32,
    max_torque: f32,
    max_power: f32,
    max_rpm: i32,
}

fn decode_wchar_slice(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

pub struct AccTelemetryReader {
    prev_susp_travel: [f32; 4],
    process_check_timer: f32,
    cached_process_running: bool,
    #[cfg(windows)]
    shm_handles: Option<WinShmHandles>,
}

#[cfg(windows)]
struct WinShmHandles {
    h_phys: windows_sys::Win32::Foundation::HANDLE,
    p_phys: *const SPageFilePhysics,
    h_gfx: windows_sys::Win32::Foundation::HANDLE,
    p_gfx: *const SPageFileGraphic,
    h_stat: windows_sys::Win32::Foundation::HANDLE,
    p_stat: *const SPageFileStatic,
}

#[cfg(windows)]
unsafe impl Send for WinShmHandles {}

#[cfg(windows)]
impl Drop for WinShmHandles {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Memory::{UnmapViewOfFile, MEMORY_MAPPED_VIEW_ADDRESS};
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.p_phys as *mut _,
            });
            let _ = CloseHandle(self.h_phys);
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.p_gfx as *mut _,
            });
            let _ = CloseHandle(self.h_gfx);
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.p_stat as *mut _,
            });
            let _ = CloseHandle(self.h_stat);
        }
    }
}

impl AccTelemetryReader {
    pub fn new() -> Self {
        Self {
            prev_susp_travel: [0.0; 4],
            process_check_timer: 0.0,
            cached_process_running: false,
            #[cfg(windows)]
            shm_handles: None,
        }
    }

    pub fn poll_with_process_flag(&mut self, acc_running: bool, dt: f32) -> TelemetryFrame {
        self.cached_process_running = acc_running;
        #[cfg(windows)]
        if !self.cached_process_running {
            self.shm_handles = None;
        }

        #[cfg(windows)]
        {
            if self.cached_process_running {
                if self.shm_handles.is_none() {
                    self.shm_handles = Self::try_open_shm();
                }
                if let Some(ref handles) = self.shm_handles {
                    if let Some(frame) =
                        Self::read_consistent_frame(handles, &mut self.prev_susp_travel, dt)
                    {
                        return frame;
                    }
                }
            }
        }

        let _ = (&mut self.prev_susp_travel, decode_wchar_slice, dt);
        let _ = core::mem::size_of::<SPageFilePhysics>();
        let _ = core::mem::size_of::<SPageFileGraphic>();
        let _ = core::mem::size_of::<SPageFileStatic>();

        TelemetryFrame {
            acc_process_running: self.cached_process_running,
            shared_memory_connected: false,
            is_live_on_track: false,
            in_menu_or_parked: true,
            ..Default::default()
        }
    }

    pub fn poll(&mut self, dt: f32) -> TelemetryFrame {
        self.process_check_timer -= dt;
        if self.process_check_timer <= 0.0 {
            self.process_check_timer = 1.5;
            self.cached_process_running = is_acc_process_running();
        }
        self.poll_with_process_flag(self.cached_process_running, dt)
    }

    #[cfg(windows)]
    fn try_open_shm() -> Option<WinShmHandles> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Memory::{
            MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ,
            MEMORY_MAPPED_VIEW_ADDRESS,
        };

        unsafe fn open_one<T>(name: &str) -> Option<(windows_sys::Win32::Foundation::HANDLE, *const T)> {
            let wide: Vec<u16> = format!("{name}\0").encode_utf16().collect();
            let h = OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr());
            if h.is_null() {
                return None;
            }
            let view = MapViewOfFile(h, FILE_MAP_READ, 0, 0, core::mem::size_of::<T>());
            if view.Value.is_null() {
                let _ = CloseHandle(h);
                return None;
            }
            Some((h, view.Value as *const T))
        }

        unsafe {
            let (h_phys, p_phys) = open_one::<SPageFilePhysics>("Local\\acpmf_physics")?;
            let Some((h_gfx, p_gfx)) = open_one::<SPageFileGraphic>("Local\\acpmf_graphics") else {
                let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: p_phys as *mut _,
                });
                let _ = CloseHandle(h_phys);
                return None;
            };
            let Some((h_stat, p_stat)) = open_one::<SPageFileStatic>("Local\\acpmf_static") else {
                let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: p_phys as *mut _,
                });
                let _ = CloseHandle(h_phys);
                let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: p_gfx as *mut _,
                });
                let _ = CloseHandle(h_gfx);
                return None;
            };

            Some(WinShmHandles {
                h_phys,
                p_phys,
                h_gfx,
                p_gfx,
                h_stat,
                p_stat,
            })
        }
    }

    #[cfg(windows)]
    fn read_consistent_frame(
        h: &WinShmHandles,
        prev_susp: &mut [f32; 4],
        dt: f32,
    ) -> Option<TelemetryFrame> {
        // Dvojité čtení proti roztrženému snímku uprostřed zápisu hry
        let mut phys: SPageFilePhysics = unsafe { core::ptr::read_volatile(h.p_phys) };
        for _ in 0..3 {
            let phys2: SPageFilePhysics = unsafe { core::ptr::read_volatile(h.p_phys) };
            let id1 = phys.packet_id;
            let id2 = phys2.packet_id;
            if id1 == id2 {
                phys = phys2;
                break;
            }
            phys = phys2;
        }
        let gfx: SPageFileGraphic = unsafe { core::ptr::read_volatile(h.p_gfx) };
        let stat: SPageFileStatic = unsafe { core::ptr::read_volatile(h.p_stat) };

        let car_raw = stat.car_model;
        let track_raw = stat.track;
        let car_model = decode_wchar_slice(&car_raw);
        let track_name = decode_wchar_slice(&track_raw);
        let car_lock = lookup_acc_car_steer_lock(&car_model);

        let status = gfx.status;
        let is_live = status == 2; // AC_LIVE == 2
        let speed_kmh = phys.speed_kmh.max(0.0);
        // Triggery necháváme aktivní i v garáži/nastavení Controls, uvolníme je jen při pauze (AC_PAUSE == 3)
        let in_menu_or_parked = status == 3;

        let max_rpm = if phys.current_max_rpm > 1000 {
            phys.current_max_rpm
        } else if stat.max_rpm > 1000 {
            stat.max_rpm
        } else {
            8000
        };

        // V Kunos Shared Memory: 0 = R, 1 = N, 2 = 1. stupeň ...
        let gear = phys.gear - 1;

        let slip = phys.wheel_slip;
        let max_wheel_slip = slip
            .iter()
            .copied()
            .fold(0.0_f32, f32::max)
            .max(phys.slip_vibrations);

        let rear_slip = slip[2].max(slip[3]);
        let tc_active = phys.tc_in_action > 0;
        let abs_active = phys.abs_in_action > 0 || phys.abs_vibrations > 0.08;

        // Asymetrická detekce obrubníku z rychlosti propružení L (kola 0,2) vs P (kola 1,3) + nativního kerbVibration
        let susp = phys.suspension_travel;
        let inv_dt = (1.0 / dt.max(0.001)).min(500.0);
        let vel_l = ((susp[0] - prev_susp[0]).abs().max((susp[2] - prev_susp[2]).abs())) * inv_dt;
        let vel_r = ((susp[1] - prev_susp[1]).abs().max((susp[3] - prev_susp[3]).abs())) * inv_dt;
        *prev_susp = susp;

        let native_kerb = phys.kerb_vibration.clamp(0.0, 1.0);
        let total_vel = (vel_l + vel_r).max(0.001);
        let left_share = (vel_l / total_vel).clamp(0.2, 1.0);
        let right_share = (vel_r / total_vel).clamp(0.2, 1.0);

        let kerb_left = (native_kerb * left_share * 1.35).clamp(0.0, 1.0);
        let kerb_right = (native_kerb * right_share * 1.35).clamp(0.0, 1.0);

        let flag = match gfx.flag {
            1 => TrackFlag::Blue,
            2 => TrackFlag::Yellow,
            4 => TrackFlag::White,
            5 => TrackFlag::Checkered,
            _ => TrackFlag::None,
        };

        Some(TelemetryFrame {
            acc_process_running: true,
            shared_memory_connected: true,
            is_live_on_track: is_live,
            in_menu_or_parked,
            car_model,
            track_name,
            car_real_steer_lock_deg: car_lock,
            speed_kmh,
            rpm: phys.rpms.max(0),
            max_rpm,
            gear,
            abs_active,
            tc_active,
            rear_slip_or_tc: tc_active || (phys.gas > 0.25 && rear_slip > 0.45),
            max_wheel_slip,
            kerb_left,
            kerb_right,
            flag,
        })
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunningGamesStatus {
    pub acc_running: bool,
    pub quickdrive_running: bool,
    pub ams2_running: bool,
    pub f1_25_running: bool,
}

#[allow(dead_code)]
impl RunningGamesStatus {
    pub fn is_running(&self, game: crate::steam_scanner::SupportedGame) -> bool {
        use crate::steam_scanner::SupportedGame;
        match game {
            SupportedGame::Acc => self.acc_running,
            SupportedGame::Quickdrive => self.quickdrive_running,
            SupportedGame::Automobilista2 => self.ams2_running,
            SupportedGame::F1_25 => self.f1_25_running,
        }
    }

    pub fn set_running(&mut self, game: crate::steam_scanner::SupportedGame) {
        use crate::steam_scanner::SupportedGame;
        match game {
            SupportedGame::Acc => self.acc_running = true,
            SupportedGame::Quickdrive => self.quickdrive_running = true,
            SupportedGame::Automobilista2 => self.ams2_running = true,
            SupportedGame::F1_25 => self.f1_25_running = true,
        }
    }

    pub fn primary_running_game(&self) -> Option<crate::steam_scanner::SupportedGame> {
        use crate::steam_scanner::SupportedGame;
        if self.quickdrive_running {
            Some(SupportedGame::Quickdrive)
        } else if self.f1_25_running {
            Some(SupportedGame::F1_25)
        } else if self.ams2_running {
            Some(SupportedGame::Automobilista2)
        } else if self.acc_running {
            Some(SupportedGame::Acc)
        } else {
            None
        }
    }
}

/// Jediným průchodem seznamu procesů Windows zjistí, která podporovaná hra právě běží
pub fn detect_running_games() -> RunningGamesStatus {
    #[cfg(windows)]
    {
        use crate::steam_scanner::SupportedGame;
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        };

        let mut status = RunningGamesStatus::default();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return status;
            }
            let mut entry: PROCESSENTRY32W = core::mem::zeroed();
            entry.dwSize = core::mem::size_of::<PROCESSENTRY32W>() as u32;

            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let name = decode_wchar_slice(&entry.szExeFile);
                    for &game in SupportedGame::ALL {
                        if !status.is_running(game)
                            && game
                                .exe_names()
                                .iter()
                                .any(|exe| name.eq_ignore_ascii_case(exe))
                        {
                            status.set_running(game);
                        }
                    }
                    if SupportedGame::ALL.iter().all(|&g| status.is_running(g)) {
                        break;
                    }
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        status
    }
    #[cfg(not(windows))]
    {
        RunningGamesStatus::default()
    }
}

pub fn is_acc_process_running() -> bool {
    detect_running_games().acc_running
}
