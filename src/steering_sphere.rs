use crate::config::{GyroClutchMode, SteeringConfig, SteeringScaleMode};
use crate::hid_dualsense::DualSenseInputState;

/// 2. řádový Butterworth Biquad dolní propust pro odfiltrování vibrací rukojetí z akcelerometru
#[derive(Debug, Clone, Copy)]
pub struct BiquadLowPass {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
    initialized: bool,
}

impl BiquadLowPass {
    pub fn new(cutoff_hz: f32, sample_rate_hz: f32) -> Self {
        let mut s = Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
            initialized: false,
        };
        s.reconfigure(cutoff_hz, sample_rate_hz);
        s
    }

    pub fn reconfigure(&mut self, cutoff_hz: f32, sample_rate_hz: f32) {
        let fs = sample_rate_hz.max(50.0);
        let fc = cutoff_hz.clamp(2.0, fs * 0.45);
        let k = (std::f32::consts::PI * fc / fs).tan();
        let norm = 1.0 / (1.0 + std::f32::consts::SQRT_2 * k + k * k);
        self.b0 = k * k * norm;
        self.b1 = 2.0 * self.b0;
        self.b2 = self.b0;
        self.a1 = 2.0 * (k * k - 1.0) * norm;
        self.a2 = (1.0 - std::f32::consts::SQRT_2 * k + k * k) * norm;
    }

    pub fn process(&mut self, x: f32) -> f32 {
        if !self.initialized {
            self.z1 = x * (1.0 - self.b0);
            self.z2 = x * (1.0 - self.b0 - self.b1 + self.a1);
            self.initialized = true;
            return x;
        }
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(v: [f32; 3]) -> ([f32; 3], f32) {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-5 {
        ([v[0] / len, v[1] / len, v[2] / len], len)
    } else {
        ([0.0, 1.0, 0.0], 0.0)
    }
}

/// Zabalí úhel do intervalu [-180°, +180°] pro víceotáčkovou fázovou synchronizaci
pub fn wrap_deg_180(mut deg: f32) -> f32 {
    while deg > 180.0 {
        deg -= 360.0;
    }
    while deg < -180.0 {
        deg += 360.0;
    }
    deg
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SteeringTelemetryOut {
    /// Surový spojitý úhel na 3D kouli (může být klidně ±540° bez skoku u 180°)
    pub raw_sphere_angle_deg: f32,
    /// Efektivní úhel volantu po započtení Gyro spojky (ve stupních)
    pub wheel_angle_deg: f32,
    /// Výsledný úhel volantu v kokpitu hry ve stupních (pro kontrolu 1:1 synchronizace)
    pub estimated_in_game_angle_deg: f32,
    /// Normalizovaný výstup pro vJoy (-1.0 = plný levý rejd .. +1.0 = plný pravý rejd)
    pub normalized_steer: f32,
    /// Aktuální sklon (pitch) držení ovladače ve stupních (pro zobrazení v UI)
    pub pitch_tilt_deg: f32,
    /// Je právě aktivní Gyro spojka / potlačení gyra?
    pub clutch_suppressed: bool,
    /// Byl právě proveden Quick Recenter (pro 35ms potvrzovací ťuknutí do rukojeti)
    pub recentered_just_now: bool,
    /// Poměr překročení maximálního úhlu (0.0 = v rozsahu, > 0.0 = na Soft-Lock dorazu)
    pub over_lock_ratio_left: f32,
    pub over_lock_ratio_right: f32,
}

/// Výpočetní jádro volantu na 3D jednotkové kouli (S²) s víceotáčkovým unwrappingem a kompenzací sklonu
pub struct SphereSteeringEngine {
    accel_filters: [BiquadLowPass; 3],
    last_cutoff_hz: f32,
    last_ts_us: Option<u64>,

    // Ortonormální báze roviny volantu v souřadnicích DualSense:
    // r_axis = směr "doprava (3 hodiny)", u_axis = směr "nahoru (12 hodin)", s_axis = osa hřídele volantu k řidiči
    r_axis: [f32; 3],
    u_axis: [f32; 3],
    s_axis: [f32; 3],
    has_calibrated_basis: bool,

    /// Spojitý víceotáčkový úhel fyzického ovladače (stupně, neomezeno ±180°)
    physical_unwrapped_deg: f32,
    /// Posun způsobený přechycením přes Gyro spojku (Ratcheting offset)
    clutch_offset_deg: f32,
    /// Zmražený výstupní úhel během držení Gyro spojky
    frozen_wheel_deg: f32,

    was_recenter_pressed: bool,
    was_toggle_pressed: bool,
    toggle_gyro_enabled: bool,
    was_suppressed: bool,
}

impl SphereSteeringEngine {
    pub fn new() -> Self {
        let f = BiquadLowPass::new(15.0, 250.0);
        Self {
            accel_filters: [f, f, f],
            last_cutoff_hz: 15.0,
            last_ts_us: None,
            // Výchozí 45° GT3 držení (X doprava, hřídel volantu šikmo mezi Y a Z)
            r_axis: [1.0, 0.0, 0.0],
            u_axis: [0.0, 0.70710677, -0.70710677],
            s_axis: [0.0, 0.70710677, 0.70710677],
            has_calibrated_basis: false,
            physical_unwrapped_deg: 0.0,
            clutch_offset_deg: 0.0,
            frozen_wheel_deg: 0.0,
            was_recenter_pressed: false,
            was_toggle_pressed: false,
            toggle_gyro_enabled: true,
            was_suppressed: false,
        }
    }

    /// Zkalibruje rovinu volantu na 3D kouli podle aktuálního sklonu (pitch) držení a vynuluje střed
    pub fn calibrate_center(&mut self, accel_g: [f32; 3], update_pitch_basis: bool) {
        if update_pitch_basis {
            let (up_vec, mag) = norm3(accel_g);
            if mag > 0.3 {
                // Osa X ovladače míří z levé rukojeti do pravé rukojeti
                let ex = [1.0, 0.0, 0.0];
                let (s_candidate, s_len) = norm3(cross3(ex, up_vec));
                if s_len > 0.25 {
                    let (u_candidate, _) = norm3(cross3(s_candidate, ex));
                    let (r_candidate, _) = norm3(cross3(u_candidate, s_candidate));
                    self.r_axis = r_candidate;
                    self.u_axis = u_candidate;
                    self.s_axis = s_candidate;
                    self.has_calibrated_basis = true;
                }
            }
        }
        self.physical_unwrapped_deg = 0.0;
        self.clutch_offset_deg = 0.0;
        self.frozen_wheel_deg = 0.0;
    }

    pub fn reset_timestamp(&mut self) {
        self.last_ts_us = None;
    }

    pub fn update(
        &mut self,
        input: &DualSenseInputState,
        cfg: &SteeringConfig,
        effective_max_angle_deg: f32,
        active_in_game_steer_lock_deg: f32,
        fallback_dt_sec: f32,
    ) -> SteeringTelemetryOut {
        // 1. Přepočet filtrů při změně mezní frekvence v UI
        if (cfg.accel_lowpass_hz - self.last_cutoff_hz).abs() > 0.1 {
            for flt in &mut self.accel_filters {
                flt.reconfigure(cfg.accel_lowpass_hz, 250.0);
            }
            self.last_cutoff_hz = cfg.accel_lowpass_hz;
        }

        // 2. Přesný časový krok ze 3MHz interního časovače DualSense
        let dt = if let Some(prev_us) = self.last_ts_us {
            if input.sensor_timestamp_us > prev_us {
                let diff_s = (input.sensor_timestamp_us - prev_us) as f32 * 1e-6;
                if (0.0002..=0.05).contains(&diff_s) {
                    diff_s
                } else {
                    fallback_dt_sec
                }
            } else {
                fallback_dt_sec
            }
        } else {
            fallback_dt_sec
        };
        self.last_ts_us = Some(input.sensor_timestamp_us);

        // 3. Odfiltrování vibrací motůrků z akcelerometru
        let a_filt = [
            self.accel_filters[0].process(input.accel_g[0]),
            self.accel_filters[1].process(input.accel_g[1]),
            self.accel_filters[2].process(input.accel_g[2]),
        ];

        if !self.has_calibrated_basis {
            self.calibrate_center(a_filt, true);
        }

        // 4. Vyhodnocení makra pro Rychlé vycentrování (všechna tlačítka v makru současně)
        let recenter_pressed = !cfg.recenter_macro.is_empty()
            && cfg
                .recenter_macro
                .iter()
                .all(|&btn| input.is_input_active(btn));

        let mut recentered_just_now = false;
        if recenter_pressed && !self.was_recenter_pressed {
            self.calibrate_center(a_filt, cfg.recenter_updates_pitch);
            recentered_just_now = true;
        }
        self.was_recenter_pressed = recenter_pressed;

        // 5. Projekce úhlové rychlosti gyra na osu hřídele volantu (otočení doprava = kladný úhel)
        let omega_steer_dps = -dot3(input.gyro_dps, self.s_axis);
        let mut predicted_deg = self.physical_unwrapped_deg + omega_steer_dps * dt;

        // 6. Projekce gravitace na rovinu volantu na 3D kouli (nezávislá na změně sklonu/pitch!)
        let (_, a_mag) = norm3(a_filt);
        let ar = dot3(a_filt, self.r_axis);
        let au = dot3(a_filt, self.u_axis);
        let a_s = dot3(a_filt, self.s_axis);
        let plane_mag = (ar * ar + au * au).sqrt();

        // Sklon držení ovladače pro vizualizaci v UI (90° = svisle jako F1 volant, 0° = vodorovně na stole)
        let pitch_tilt_deg = if a_mag > 0.1 {
            (plane_mag / a_mag).clamp(0.0, 1.0).asin().to_degrees()
        } else {
            45.0
        };

        // Fázově uzamčená gravitační korekce bez skoku u ±180° (funguje pro 360°, 540°, 900°+)
        let accel_trust = (1.0 - ((a_mag - 1.0).abs() / 0.35)).clamp(0.0, 1.0);
        let tilt_visibility = if a_mag > 0.2 {
            ((plane_mag / a_mag) - 0.18).clamp(0.0, 1.0)
        } else {
            0.0
        };

        if accel_trust > 0.05 && tilt_visibility > 0.05 {
            // Při rychlém otáčení volantem věříme 0ms gyroskopu (aby 15Hz filtr akcelerometru nezpůsobil fázové zpoždění)
            let calm_factor = (1.0 - (omega_steer_dps.abs() / 35.0)).clamp(0.02, 1.0);
            // Při otočení doprava o +θ míří pravá rukojeť (r_axis) dolů, takže vektor "nahoru" má ar < 0 -> atan2(-ar, au) = +θ
            let grav_wrapped_deg = (-ar).atan2(au).to_degrees();
            let phase_error_deg = wrap_deg_180(grav_wrapped_deg - predicted_deg);
            let alpha = (cfg.sphere_gravity_gain
                * accel_trust
                * tilt_visibility
                * calm_factor
                * dt
                * 4.0)
                .clamp(0.0, 0.15);
            predicted_deg += alpha * phase_error_deg;
        }
        let _ = a_s; // Složka ve směru hřídele volantu nese čistě změnu sklonu a záměrně neovlivňuje řízení

        self.physical_unwrapped_deg = predicted_deg;

        // 7. Gyro spojka / potlačení gyra (ve stylu Steam Input screenshotu)
        let any_clutch_btn = !cfg.gyro_clutch_buttons.is_empty()
            && cfg
                .gyro_clutch_buttons
                .iter()
                .any(|&btn| input.is_input_active(btn));

        let suppressed = if cfg.gyro_clutch_buttons.is_empty() {
            false
        } else {
            match cfg.gyro_clutch_mode {
                GyroClutchMode::SuppressWhileHeld => any_clutch_btn,
                GyroClutchMode::EnableWhileHeld => !any_clutch_btn,
                GyroClutchMode::ToggleOnPress => {
                    if any_clutch_btn && !self.was_toggle_pressed {
                        self.toggle_gyro_enabled = !self.toggle_gyro_enabled;
                    }
                    self.was_toggle_pressed = any_clutch_btn;
                    !self.toggle_gyro_enabled
                }
            }
        };

        let wheel_angle_deg = if suppressed {
            if !self.was_suppressed {
                self.frozen_wheel_deg = self.physical_unwrapped_deg - self.clutch_offset_deg;
            }
            // Průběžně posouváme offset, aby po puštění spojky volant plynule navázal bez cuknutí
            self.clutch_offset_deg = self.physical_unwrapped_deg - self.frozen_wheel_deg;
            self.frozen_wheel_deg
        } else {
            self.physical_unwrapped_deg - self.clutch_offset_deg
        };
        self.was_suppressed = suppressed;

        // 8. Přepočet na rozsah volantu, 1:1 synchronizaci s ACC, mrtvou zónu, linearitu a Soft-Lock dorazy
        let half_soft_lock = (effective_max_angle_deg.max(90.0)) * 0.5;
        let raw_abs = wheel_angle_deg.abs();

        let clamped_wheel_deg = if cfg.clamp_output_at_max_angle {
            wheel_angle_deg.clamp(-half_soft_lock, half_soft_lock)
        } else {
            wheel_angle_deg
        };

        let abs_angle = clamped_wheel_deg.abs();
        let sign = clamped_wheel_deg.signum();
        let dz = cfg.deadzone_deg.clamp(0.0, 15.0);
        let gamma = cfg.linearity_gamma.clamp(0.5, 2.5);

        let effective_deg = if abs_angle <= dz {
            0.0
        } else if abs_angle <= half_soft_lock {
            let t = ((abs_angle - dz) / (half_soft_lock - dz).max(1.0)).clamp(0.0, 1.0);
            t.powf(gamma) * half_soft_lock
        } else {
            abs_angle
        };

        // V režimu 1:1 Synchronizace (jako Moza Pit House / SimPro Manager) škálujeme osu vJoy proti
        // Steer Locku nastavenému ve hře (např. 900° -> ±450°), takže otočení rukou o 45° otočí
        // volant v kokpitu ACC přesně o 45° u každého GT3/GT4 vozu!
        let in_game_half_range = (active_in_game_steer_lock_deg
            .max(effective_max_angle_deg)
            .max(90.0))
            * 0.5;

        let axis_half_range = match cfg.scale_mode {
            SteeringScaleMode::OneToOneWithGame => in_game_half_range,
            SteeringScaleMode::FullLockMapped => half_soft_lock,
        };

        let normalized_steer = ((effective_deg / axis_half_range).clamp(0.0, 1.0) * sign).clamp(-1.0, 1.0);
        let estimated_in_game_angle_deg = normalized_steer * in_game_half_range;

        // Soft-Lock náběh od 94 % maximálního natočení rukou (vibrace dorazu v rukojetích)
        let lock_start = half_soft_lock * 0.94;
        let over_ratio = if raw_abs > lock_start {
            ((raw_abs - lock_start) / (half_soft_lock * 0.12).max(2.0)).clamp(0.0, 1.0)
        } else {
            0.0
        };

        SteeringTelemetryOut {
            raw_sphere_angle_deg: self.physical_unwrapped_deg,
            wheel_angle_deg,
            estimated_in_game_angle_deg,
            normalized_steer,
            pitch_tilt_deg,
            clutch_suppressed: suppressed,
            recentered_just_now,
            over_lock_ratio_left: if wheel_angle_deg < 0.0 { over_ratio } else { 0.0 },
            over_lock_ratio_right: if wheel_angle_deg > 0.0 { over_ratio } else { 0.0 },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DualSenseInputId;

    #[test]
    fn test_multi_turn_beyond_180_no_flip() {
        let mut engine = SphereSteeringEngine::new();
        let mut cfg = SteeringConfig::default();
        cfg.max_angle_deg = 900.0; // ±450°
        cfg.deadzone_deg = 0.0;

        // Ovladač svisle: up = (0, 0, -1), takže hřídel s_axis = (0, 1, 0)
        let mut state = DualSenseInputState::default();
        state.accel_g = [0.0, 0.0, -1.0];
        engine.calibrate_center(state.accel_g, true);

        // Otáčíme plynule doprava na +240° (za hranici 180°!) rychlostí 240°/s po dobu 1.0 s (250 kroků po 4 ms)
        let dt = 0.004;
        for step in 1..=250 {
            let angle_rad = (step as f32 * 240.0 * dt).to_radians();
            // Vektor nahoru v souřadnicích ovladače při otočení o +angle_rad
            state.accel_g = [-angle_rad.sin(), 0.0, -angle_rad.cos()];
            state.gyro_dps = [0.0, -240.0, 0.0];
            state.sensor_timestamp_us = step * 4000;
            let out = engine.update(&state, &cfg, 900.0, 900.0, dt);
            if step == 250 {
                // Musí být plynule okolo +240°, nikoliv přeskočené na -120°!
                assert!(
                    (out.wheel_angle_deg - 240.0).abs() < 3.0,
                    "Expected ~240 deg, got {}",
                    out.wheel_angle_deg
                );
            }
        }
    }

    #[test]
    fn test_one_to_one_acc_900_sync() {
        let mut engine = SphereSteeringEngine::new();
        let mut cfg = SteeringConfig::default();
        cfg.max_angle_deg = 360.0; // ±180° v ruce
        cfg.in_game_steer_lock_deg = 900.0; // ±450° v ACC
        cfg.scale_mode = SteeringScaleMode::OneToOneWithGame;
        cfg.deadzone_deg = 0.0;
        cfg.linearity_gamma = 1.0;

        let mut state = DualSenseInputState::default();
        state.accel_g = [0.0, 0.0, -1.0];
        engine.calibrate_center(state.accel_g, true);

        // Otočíme fyzický DualSense přesně o +90° (90 kroků po 10 ms při 90°/s)
        state.gyro_dps = [0.0, -90.0, 0.0];
        let mut out = SteeringTelemetryOut::default();
        for step in 1..=100 {
            let a = (step as f32 * 0.9_f32).to_radians();
            state.accel_g = [-a.sin(), 0.0, -a.cos()];
            state.sensor_timestamp_us = step * 10_000;
            out = engine.update(&state, &cfg, 360.0, 900.0, 0.01);
        }

        // 90° / 450° = +0.20 na ose vJoy -> v ACC (Steer Lock 900°) se volant otočí přesně o +90.0°!
        assert!(
            (out.normalized_steer - 0.20).abs() < 0.015,
            "Expected ~0.20 normalized vJoy steer for 90 deg in 900 deg ACC, got {}",
            out.normalized_steer
        );
        assert!(
            (out.estimated_in_game_angle_deg - out.wheel_angle_deg).abs() < 0.5,
            "Physical ({}) and in-game ({}) angles must match 1:1!",
            out.wheel_angle_deg,
            out.estimated_in_game_angle_deg
        );
    }

    #[test]
    fn test_pitch_tilt_does_not_cause_false_steering() {
        let mut engine = SphereSteeringEngine::new();
        let cfg = SteeringConfig::default();
        let mut state = DualSenseInputState::default();
        state.accel_g = [0.0, 0.707, -0.707]; // 45° sklon
        engine.calibrate_center(state.accel_g, true);

        // Změníme sklon rukou na 70° bez otočení volantu do stran (rotace kolem osy X)
        for step in 1..=50 {
            state.accel_g = [0.0, 0.342, -0.940];
            state.gyro_dps = [30.0, 0.0, 0.0]; // čistý pitch kolem X
            state.sensor_timestamp_us = step * 4000;
            let out = engine.update(&state, &cfg, 360.0, 900.0, 0.004);
            assert!(
                out.wheel_angle_deg.abs() < 0.01,
                "Pitch caused false steering: {}",
                out.wheel_angle_deg
            );
        }
    }

    #[test]
    fn test_gyro_clutch_ratcheting_via_right_touchpad() {
        let mut engine = SphereSteeringEngine::new();
        let mut cfg = SteeringConfig::default();
        cfg.gyro_clutch_buttons = vec![DualSenseInputId::TouchRightTouch];
        cfg.gyro_clutch_mode = GyroClutchMode::SuppressWhileHeld;

        let mut state = DualSenseInputState::default();
        state.accel_g = [0.0, 0.0, -1.0];
        engine.calibrate_center(state.accel_g, true);

        // Otočíme na +90°
        state.gyro_dps = [0.0, -90.0, 0.0];
        for step in 1..=100 {
            let a = (step as f32 * 0.9_f32).to_radians();
            state.accel_g = [-a.sin(), 0.0, -a.cos()];
            state.sensor_timestamp_us = step * 10_000;
            engine.update(&state, &cfg, 360.0, 900.0, 0.01);
        }

        // Přiložíme prst na pravou část touchpadu (Gyro spojka) a vrátíme ruce na 0°
        state.touch[0].active = true;
        state.touch[0].x = 1600; // pravá třetina (>= 1280)
        state.gyro_dps = [0.0, 90.0, 0.0];
        let mut out = SteeringTelemetryOut::default();
        for step in 101..=200 {
            let a = ((200 - step) as f32 * 0.9_f32).to_radians();
            state.accel_g = [-a.sin(), 0.0, -a.cos()];
            state.sensor_timestamp_us = step * 10_000;
            out = engine.update(&state, &cfg, 360.0, 900.0, 0.01);
        }
        assert!(out.clutch_suppressed);
        assert!(
            (out.wheel_angle_deg - 90.0).abs() < 3.0,
            "Wheel should stay frozen near 90 deg while clutch held, got {}",
            out.wheel_angle_deg
        );
    }
}
