use crate::config::LedConfig;
use crate::hid_dualsense::DualSenseInputState;
use crate::led_engine::TrackFlag;
use crate::telemetry_acc::TelemetryFrame;
use crate::vjoy_ffb::{QuickdriveTelemetrySynthesizer, VJoyFfbSnapshot};

const STRING_LENGTH_MAX: usize = 64;
const STORED_PARTICIPANTS_MAX: usize = 64;
const TYRE_MAX: usize = 4;
const VEC_MAX: usize = 3;

const GAME_INGAME_PLAYING: u32 = 2;
const GAME_INGAME_INMENU_TIME_TICKING: u32 = 4;

const CAR_TCS: u32 = 1 << 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ams2TelemetrySource {
    #[default]
    Waiting,
    SharedMemory,
    DirectInputFfbFallback,
}

impl Ams2TelemetrySource {
    pub fn label_cz(self) -> &'static str {
        match self {
            Self::Waiting => "Čeká na jízdu",
            Self::SharedMemory => "Živá (Shared Memory)",
            Self::DirectInputFfbFallback => "Živá (DirectInput FFB)",
        }
    }
}

/// Přesná C-struktura `ParticipantInfo` z `SharedMemory.h` (Madness Engine / Project CARS 2 / Automobilista 2)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Ams2ParticipantInfo {
    pub m_is_active: bool,
    pub m_name: [u8; STRING_LENGTH_MAX],
    pub m_world_position: [f32; VEC_MAX],
    pub m_current_lap_distance: f32,
    pub m_race_position: u32,
    pub m_laps_completed: u32,
    pub m_current_lap: u32,
    pub m_current_sector: i32,
}

/// Prefix oficiální struktury `$pcars2$` `SharedMemory` (verze 8..=15+ v Automobilista 2).
/// Obsahuje všechna pole až po `mSuspensionVelocity`, takže je 100% dopředně kompatibilní.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Pcars2SharedMemoryPrefix {
    pub m_version: u32,
    pub m_build_version_number: u32,
    pub m_game_state: u32,
    pub m_session_state: u32,
    pub m_race_state: u32,

    pub m_viewed_participant_index: i32,
    pub m_num_participants: i32,
    pub m_participant_info: [Ams2ParticipantInfo; STORED_PARTICIPANTS_MAX],

    pub m_unfiltered_throttle: f32,
    pub m_unfiltered_brake: f32,
    pub m_unfiltered_steering: f32,
    pub m_unfiltered_clutch: f32,

    pub m_car_name: [u8; STRING_LENGTH_MAX],
    pub m_car_class_name: [u8; STRING_LENGTH_MAX],

    pub m_laps_in_event: u32,
    pub m_track_location: [u8; STRING_LENGTH_MAX],
    pub m_track_variation: [u8; STRING_LENGTH_MAX],
    pub m_track_length: f32,

    pub m_num_sectors: i32,
    pub m_lap_invalidated: bool,
    pub m_best_lap_time: f32,
    pub m_last_lap_time: f32,
    pub m_current_time: f32,
    pub m_split_time_ahead: f32,
    pub m_split_time_behind: f32,
    pub m_split_time: f32,
    pub m_event_time_remaining: f32,
    pub m_personal_fastest_lap_time: f32,
    pub m_world_fastest_lap_time: f32,
    pub m_current_sector1_time: f32,
    pub m_current_sector2_time: f32,
    pub m_current_sector3_time: f32,
    pub m_fastest_sector1_time: f32,
    pub m_fastest_sector2_time: f32,
    pub m_fastest_sector3_time: f32,
    pub m_personal_fastest_sector1_time: f32,
    pub m_personal_fastest_sector2_time: f32,
    pub m_personal_fastest_sector3_time: f32,
    pub m_world_fastest_sector1_time: f32,
    pub m_world_fastest_sector2_time: f32,
    pub m_world_fastest_sector3_time: f32,

    pub m_highest_flag_colour: u32,
    pub m_highest_flag_reason: u32,

    pub m_pit_mode: u32,
    pub m_pit_schedule: u32,

    pub m_car_flags: u32,
    pub m_oil_temp_celsius: f32,
    pub m_oil_pressure_kpa: f32,
    pub m_water_temp_celsius: f32,
    pub m_water_pressure_kpa: f32,
    pub m_fuel_pressure_kpa: f32,
    pub m_fuel_level: f32,
    pub m_fuel_capacity: f32,
    pub m_speed: f32,
    pub m_rpm: f32,
    pub m_max_rpm: f32,
    pub m_brake: f32,
    pub m_throttle: f32,
    pub m_clutch: f32,
    pub m_steering: f32,
    pub m_gear: i32,
    pub m_num_gears: i32,
    pub m_odometer_km: f32,
    pub m_anti_lock_active: bool,
    pub m_last_opponent_collision_index: i32,
    pub m_last_opponent_collision_magnitude: f32,
    pub m_boost_active: bool,
    pub m_boost_amount: f32,

    pub m_orientation: [f32; VEC_MAX],
    pub m_local_velocity: [f32; VEC_MAX],
    pub m_world_velocity: [f32; VEC_MAX],
    pub m_angular_velocity: [f32; VEC_MAX],
    pub m_local_acceleration: [f32; VEC_MAX],
    pub m_world_acceleration: [f32; VEC_MAX],
    pub m_extents_centre: [f32; VEC_MAX],

    pub m_tyre_flags: [u32; TYRE_MAX],
    pub m_terrain: [u32; TYRE_MAX],
    pub m_tyre_y: [f32; TYRE_MAX],
    pub m_tyre_rps: [f32; TYRE_MAX],
    pub m_tyre_slip_speed: [f32; TYRE_MAX],
    pub m_tyre_temp: [f32; TYRE_MAX],
    pub m_tyre_grip: [f32; TYRE_MAX],
    pub m_tyre_height_above_ground: [f32; TYRE_MAX],
    pub m_tyre_lateral_stiffness: [f32; TYRE_MAX],
    pub m_tyre_wear: [f32; TYRE_MAX],
    pub m_brake_damage: [f32; TYRE_MAX],
    pub m_suspension_damage: [f32; TYRE_MAX],
    pub m_brake_temp_celsius: [f32; TYRE_MAX],
    pub m_tyre_tread_temp: [f32; TYRE_MAX],
    pub m_tyre_layer_temp: [f32; TYRE_MAX],
    pub m_tyre_carcass_temp: [f32; TYRE_MAX],
    pub m_tyre_rim_temp: [f32; TYRE_MAX],
    pub m_tyre_internal_air_temp: [f32; TYRE_MAX],

    pub m_crash_state: u32,
    pub m_aero_damage: f32,
    pub m_engine_damage: f32,

    pub m_ambient_temperature: f32,
    pub m_track_temperature: f32,
    pub m_rain_density: f32,
    pub m_wind_speed: f32,
    pub m_wind_direction_x: f32,
    pub m_wind_direction_y: f32,
    pub m_cloud_brightness: f32,

    // PCars2 / AMS2 v8+ rozšíření
    pub m_sequence_number: u32,
    pub m_wheel_local_position_y: [f32; TYRE_MAX],
    pub m_suspension_travel: [f32; TYRE_MAX],
    pub m_suspension_velocity: [f32; TYRE_MAX],
}

fn decode_cstr_bytes(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}

fn terrain_kerb_intensity(terrain_id: u32) -> f32 {
    match terrain_id {
        // TERRAIN_RUMBLE_STRIPS, TERRAIN_EXIT_RUMBLE_STRIPS, TERRAIN_B1RUMBLES, TERRAIN_B2RUMBLES
        10 | 25 | 40 | 41 => 0.88,
        // TERRAIN_DRAINS, TERRAIN_COBBLES, TERRAIN_BUMPYCOBBLES, TERRAIN_ILLEGAL_STRIP
        11 | 29 | 37 | 47 | 49 => 0.72,
        // TERRAIN_GRASSY_BERMS, TERRAIN_GRAVEL, TERRAIN_BUMPY_GRAVEL, TERRAIN_ASTROTURF
        6 | 8 | 9 | 32 => 0.42,
        _ => 0.0,
    }
}

/// Převede snímek `$pcars2$` Shared Memory (Automobilista 2) na jednotný `TelemetryFrame`
pub fn parse_ams2_shared_memory(
    shm: &Pcars2SharedMemoryPrefix,
    ffb: &VJoyFfbSnapshot,
) -> Option<TelemetryFrame> {
    if shm.m_version < 5 || shm.m_game_state == 0 {
        return None;
    }

    let is_live = shm.m_game_state == GAME_INGAME_PLAYING
        || shm.m_game_state == GAME_INGAME_INMENU_TIME_TICKING;
    let speed_kmh = if shm.m_speed.is_finite() {
        (shm.m_speed * 3.6).max(0.0)
    } else {
        0.0
    };
    let in_menu_or_parked = shm.m_game_state != GAME_INGAME_PLAYING
        || (speed_kmh < 1.5 && shm.m_throttle < 0.05 && shm.m_brake < 0.05);

    let max_rpm = if shm.m_max_rpm.is_finite() && shm.m_max_rpm > 1000.0 {
        shm.m_max_rpm.round() as i32
    } else {
        8000
    };
    let rpm = if shm.m_rpm.is_finite() {
        (shm.m_rpm.round() as i32).clamp(0, max_rpm + 1500)
    } else {
        0
    };

    // Výpočet podélného a příčného skluzu kol (0=FL, 1=FR, 2=RL, 3=RR)
    let car_ms = shm.m_speed.max(0.0);
    let approx_wheel_radius = 0.33_f32;
    let mut wheel_slip = [0.0_f32; 4];
    for i in 0..4 {
        let rps = if shm.m_tyre_rps[i].is_finite() {
            shm.m_tyre_rps[i].abs()
        } else {
            0.0
        };
        let wheel_ms = rps * 2.0 * std::f32::consts::PI * approx_wheel_radius;
        let long_diff = if car_ms > 3.0 {
            ((wheel_ms - car_ms).abs() / car_ms.max(4.0)).clamp(0.0, 1.5)
        } else if wheel_ms > 5.5 && shm.m_throttle > 0.35 {
            ((wheel_ms - car_ms) / 14.0).clamp(0.0, 1.2)
        } else {
            0.0
        };
        let legacy_slip = if shm.m_tyre_slip_speed[i].is_finite() {
            (shm.m_tyre_slip_speed[i].abs() / 16.0).clamp(0.0, 1.2)
        } else {
            0.0
        };
        wheel_slip[i] = long_diff.max(legacy_slip);
    }

    // Příčný smyk z lokální rychlosti X vůči dopředné rychlosti
    let lat_vel = if shm.m_local_velocity[0].is_finite() {
        shm.m_local_velocity[0].abs()
    } else {
        0.0
    };
    let lat_slip = if car_ms > 6.0 {
        ((lat_vel / car_ms) * 2.4).clamp(0.0, 1.2)
    } else {
        0.0
    };

    let rear_slip = wheel_slip[2].max(wheel_slip[3]);
    let max_wheel_slip = wheel_slip
        .iter()
        .copied()
        .fold(lat_slip, f32::max)
        .clamp(0.0, 1.5);

    let front_locked = car_ms > 6.0
        && shm.m_brake > 0.45
        && (wheel_slip[0] > 0.28 || wheel_slip[1] > 0.28);
    let abs_active = is_live && (shm.m_anti_lock_active || front_locked);

    let rear_wheelspin = shm.m_throttle > 0.30 && rear_slip > 0.34;
    let tc_equipped = (shm.m_car_flags & CAR_TCS) != 0;
    let tc_active = is_live && tc_equipped && rear_wheelspin;

    // Obrubníky L (kola 0, 2) a P (kola 1, 3) z materiálu povrchu + rychlosti propružení + FFB
    let speed_factor = (speed_kmh / 55.0).clamp(0.18, 1.0);
    let terr_l = terrain_kerb_intensity(shm.m_terrain[0])
        .max(terrain_kerb_intensity(shm.m_terrain[2]))
        * speed_factor;
    let terr_r = terrain_kerb_intensity(shm.m_terrain[1])
        .max(terrain_kerb_intensity(shm.m_terrain[3]))
        * speed_factor;

    let susp_l = (shm.m_suspension_velocity[0]
        .abs()
        .max(shm.m_suspension_velocity[2].abs())
        / 0.55)
        .clamp(0.0, 1.0);
    let susp_r = (shm.m_suspension_velocity[1]
        .abs()
        .max(shm.m_suspension_velocity[3].abs())
        / 0.55)
        .clamp(0.0, 1.0);

    let ffb_sine = if ffb.active_recently {
        (ffb.sine_mag * 0.85).clamp(0.0, 0.85)
    } else {
        0.0
    };

    let kerb_left = if is_live {
        (terr_l * (0.72 + 0.28 * susp_l))
            .max(if terr_l > 0.1 { ffb_sine } else { 0.0 })
            .clamp(0.0, 1.0)
    } else {
        0.0
    };
    let kerb_right = if is_live {
        (terr_r * (0.72 + 0.28 * susp_r))
            .max(if terr_r > 0.1 { ffb_sine } else { 0.0 })
            .clamp(0.0, 1.0)
    } else {
        0.0
    };

    let flag = match shm.m_highest_flag_colour {
        2 => TrackFlag::Blue,
        3 | 4 => TrackFlag::White,
        6 | 7 => TrackFlag::Yellow,
        11 => TrackFlag::Checkered,
        _ => TrackFlag::None,
    };

    Some(TelemetryFrame {
        acc_process_running: true,
        shared_memory_connected: true,
        is_live_on_track: is_live,
        in_menu_or_parked,
        car_model: decode_cstr_bytes(&shm.m_car_name),
        track_name: decode_cstr_bytes(&shm.m_track_location),
        car_real_steer_lock_deg: None,
        speed_kmh,
        rpm,
        max_rpm,
        gear: shm.m_gear,
        abs_active,
        tc_active,
        rear_slip_or_tc: is_live && rear_wheelspin,
        max_wheel_slip: if is_live { max_wheel_slip } else { 0.0 },
        kerb_left,
        kerb_right,
        flag,
    })
}

#[cfg(windows)]
struct Win32Ams2Mapping {
    handle: windows_sys::Win32::Foundation::HANDLE,
    ptr: *const Pcars2SharedMemoryPrefix,
}

#[cfg(windows)]
unsafe impl Send for Win32Ams2Mapping {}

#[cfg(windows)]
impl Win32Ams2Mapping {
    fn try_open() -> Option<Self> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Memory::{
            MapViewOfFile, OpenFileMappingW, FILE_MAP_READ,
        };

        for name in ["$pcars2$\0", "Local\\$pcars2$\0"] {
            let wide: Vec<u16> = name.encode_utf16().collect();
            unsafe {
                let h = OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr());
                if h.is_null() {
                    continue;
                }
                let view = MapViewOfFile(
                    h,
                    FILE_MAP_READ,
                    0,
                    0,
                    core::mem::size_of::<Pcars2SharedMemoryPrefix>(),
                );
                if view.Value.is_null() {
                    let _ = CloseHandle(h);
                    continue;
                }
                return Some(Self {
                    handle: h,
                    ptr: view.Value as *const Pcars2SharedMemoryPrefix,
                });
            }
        }
        None
    }

    fn read_consistent(&self) -> Option<Pcars2SharedMemoryPrefix> {
        if self.ptr.is_null() {
            return None;
        }
        for _ in 0..3 {
            let snap = unsafe { core::ptr::read_volatile(self.ptr) };
            if (snap.m_sequence_number & 1) == 0 {
                let seq_after =
                    unsafe { core::ptr::read_volatile(&(*self.ptr).m_sequence_number) };
                if seq_after == snap.m_sequence_number {
                    return Some(snap);
                }
            }
        }
        Some(unsafe { core::ptr::read_volatile(self.ptr) })
    }
}

#[cfg(windows)]
impl Drop for Win32Ams2Mapping {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Memory::{UnmapViewOfFile, MEMORY_MAPPED_VIEW_ADDRESS};
        unsafe {
            if !self.ptr.is_null() {
                let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: self.ptr as *mut _,
                });
            }
            if !self.handle.is_null() {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

pub struct Ams2TelemetryReader {
    #[cfg(windows)]
    mapping: Option<Win32Ams2Mapping>,
    #[cfg(windows)]
    reopen_cooldown: f32,
    fallback_synth: QuickdriveTelemetrySynthesizer,
}

impl Default for Ams2TelemetryReader {
    fn default() -> Self {
        Self::new()
    }
}

impl Ams2TelemetryReader {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            mapping: None,
            #[cfg(windows)]
            reopen_cooldown: 0.0,
            fallback_synth: QuickdriveTelemetrySynthesizer::new(),
        }
    }

    pub fn poll(
        &mut self,
        ams2_running: bool,
        ffb: &VJoyFfbSnapshot,
        input: &DualSenseInputState,
        normalized_steer: f32,
        use_mouse_kb: bool,
        led_cfg: &LedConfig,
        dt: f32,
    ) -> (TelemetryFrame, Ams2TelemetrySource) {
        if !ams2_running {
            #[cfg(windows)]
            {
                self.mapping = None;
                self.reopen_cooldown = 0.0;
            }
            return (TelemetryFrame::default(), Ams2TelemetrySource::Waiting);
        }

        #[cfg(windows)]
        {
            if self.mapping.is_none() {
                self.reopen_cooldown -= dt;
                if self.reopen_cooldown <= 0.0 {
                    self.reopen_cooldown = 1.0;
                    self.mapping = Win32Ams2Mapping::try_open();
                }
            }
            if let Some(ref map) = self.mapping {
                if let Some(raw) = map.read_consistent() {
                    if let Some(frame) = parse_ams2_shared_memory(&raw, ffb) {
                        return (frame, Ams2TelemetrySource::SharedMemory);
                    }
                }
            }
        }

        // Záložní režim (když v AMS2 ještě není zapnuté Shared Memory = Project CARS 2):
        // plynule využije živý DirectInput Force Feedback z vJoy + syntézu otáček.
        let (fallback_frame, _) = self.fallback_synth.step(
            ffb,
            input,
            normalized_steer,
            ams2_running,
            use_mouse_kb,
            led_cfg,
            dt,
        );
        let src = if ffb.active_recently && !use_mouse_kb {
            Ams2TelemetrySource::DirectInputFfbFallback
        } else {
            Ams2TelemetrySource::Waiting
        };
        (fallback_frame, src)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ams2_participant_info_layout_and_shared_memory_parsing() {
        assert_eq!(core::mem::size_of::<Ams2ParticipantInfo>(), 100);

        let mut shm: Pcars2SharedMemoryPrefix = unsafe { core::mem::zeroed() };
        shm.m_version = 14;
        shm.m_game_state = GAME_INGAME_PLAYING;
        shm.m_car_name[..15].copy_from_slice(b"Porsche 992 GT3");
        shm.m_track_location[..10].copy_from_slice(b"Interlagos");
        shm.m_speed = 50.0; // 180 km/h
        shm.m_rpm = 7200.0;
        shm.m_max_rpm = 8500.0;
        shm.m_gear = 4;
        shm.m_throttle = 0.85;
        shm.m_anti_lock_active = true;
        shm.m_terrain[0] = 10; // TERRAIN_RUMBLE_STRIPS na levém předním kole
        shm.m_suspension_velocity[0] = 0.40;
        shm.m_highest_flag_colour = 6; // Yellow flag

        let frame = parse_ams2_shared_memory(&shm, &VJoyFfbSnapshot::default())
            .expect("Validní AMS2 SharedMemory snímek");
        assert!(frame.shared_memory_connected);
        assert!(frame.is_live_on_track);
        assert!(!frame.in_menu_or_parked);
        assert_eq!(frame.car_model, "Porsche 992 GT3");
        assert_eq!(frame.track_name, "Interlagos");
        assert!((frame.speed_kmh - 180.0).abs() < 0.1);
        assert_eq!(frame.rpm, 7200);
        assert_eq!(frame.max_rpm, 8500);
        assert_eq!(frame.gear, 4);
        assert!(frame.abs_active);
        assert!(frame.kerb_left > 0.65);
        assert_eq!(frame.kerb_right, 0.0);
        assert_eq!(frame.flag, TrackFlag::Yellow);
    }
}
