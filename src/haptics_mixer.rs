use crate::config::HapticsConfig;

#[derive(Debug, Clone, Copy, Default)]
pub struct HapticsOutput {
    pub left_heavy: u8,
    pub right_light: u8,
    pub left_pct: f32,
    pub right_pct: f32,
}

pub struct HapticsMixer {
    prev_gear: i32,
    shift_kick_timer: f32,
    recenter_pulse_timer: f32,
    kerb_phase: f32,
}

impl HapticsMixer {
    pub fn new() -> Self {
        Self {
            prev_gear: 1,
            shift_kick_timer: 0.0,
            recenter_pulse_timer: 0.0,
            kerb_phase: 0.0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        over_lock_left: f32,
        over_lock_right: f32,
        recentered_just_now: bool,
        kerb_left: f32,
        kerb_right: f32,
        max_wheel_slip: f32,
        gear: i32,
        rpm_ratio: f32,
        speed_kmh: f32,
        in_menu_or_parked: bool,
        emergency_stop: bool,
        cfg: &HapticsConfig,
        dt: f32,
    ) -> HapticsOutput {
        if emergency_stop {
            self.shift_kick_timer = 0.0;
            self.recenter_pulse_timer = 0.0;
            return HapticsOutput::default();
        }

        if recentered_just_now {
            self.recenter_pulse_timer = 0.045;
        }

        if gear != self.prev_gear && gear > 0 && self.prev_gear > 0 && !in_menu_or_parked {
            self.shift_kick_timer = 0.045;
        }
        self.prev_gear = gear;

        // 1. Soft-Lock ukazatel maximálního úhlu (funguje i na stole při testování volantu!)
        let mut left = over_lock_left.clamp(0.0, 1.0) * cfg.soft_lock_gain;
        let mut right = over_lock_right.clamp(0.0, 1.0) * cfg.soft_lock_gain;

        // Potvrzovací ťuknutí při Quick Recenter
        if self.recenter_pulse_timer > 0.0 {
            self.recenter_pulse_timer = (self.recenter_pulse_timer - dt).max(0.0);
            left = left.max(0.45);
            right = right.max(0.45);
        }

        if !in_menu_or_parked {
            // 2. Asymetrické obrubníky modulované rychlostí jízdy přes lamely obrubníku
            let kerb_freq = (8.0 + speed_kmh * 0.18).clamp(8.0, 48.0);
            self.kerb_phase = (self.kerb_phase + kerb_freq * dt) % 1.0;
            let saw_mod = if self.kerb_phase < 0.55 { 1.0 } else { 0.35 };

            left += kerb_left.clamp(0.0, 1.0) * saw_mod * cfg.kerb_gain;
            right += kerb_right.clamp(0.0, 1.0) * saw_mod * cfg.kerb_gain;

            // 3. Smyk pneumatik (jemné drhnutí v pravém motoru + hlubší odezva podvozku v levém)
            if max_wheel_slip > 0.22 {
                let slip_norm = ((max_wheel_slip - 0.22) / 0.95).clamp(0.0, 1.0);
                right += slip_norm * cfg.slip_gain * 0.90;
                left += slip_norm * slip_norm * cfg.slip_gain * 0.55;
            }

            // 4. Kopnutí při přeřazení
            if self.shift_kick_timer > 0.0 {
                self.shift_kick_timer = (self.shift_kick_timer - dt).max(0.0);
                left += 0.75 * cfg.shift_kick_gain;
                right += 0.40 * cfg.shift_kick_gain;
            }

            // 5. Jemná textura motoru blízko omezovače
            if rpm_ratio > 0.85 {
                let eng = ((rpm_ratio - 0.85) / 0.15).clamp(0.0, 1.0) * cfg.engine_texture_gain;
                right += eng;
            }
        }

        let l_final = (left * cfg.master_gain).clamp(0.0, 1.0);
        let r_final = (right * cfg.master_gain).clamp(0.0, 1.0);

        HapticsOutput {
            left_heavy: (l_final * 255.0).round() as u8,
            right_light: (r_final * 255.0).round() as u8,
            left_pct: l_final * 100.0,
            right_pct: r_final * 100.0,
        }
    }
}
