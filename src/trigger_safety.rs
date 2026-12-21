use crate::config::TriggerSafetyConfig;
use crate::hid_dualsense::TriggerHardwareCommand;

#[derive(Debug, Clone, Copy, Default)]
pub struct SingleTriggerRuntimeStatus {
    /// Aktuální povolený strop výkonu po započtení Hold-Decay a tepelné pojistky (v %)
    pub current_power_cap_pct: f32,
    /// Odhadované tepelné zatížení vinutí motůrku (0..100 %)
    pub estimated_heat_pct: f32,
    /// Doba nepřetržitého držení ve vysokém stisku (s)
    pub high_hold_timer_sec: f32,
    /// Je právě aktivní snížení výkonu (Hold-Decay nebo Thermal Throttle)?
    pub protection_throttling: bool,
    /// Je právě aktivní telemetrický pulzní efekt (ABS na L2 / Prokluz kol na R2)?
    pub telemetry_pulse_active: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TriggerSafetyOutput {
    pub l2_cmd: TriggerHardwareCommand,
    pub r2_cmd: TriggerHardwareCommand,
    pub l2_status: SingleTriggerRuntimeStatus,
    pub r2_status: SingleTriggerRuntimeStatus,
}

#[derive(Debug, Clone)]
struct ChannelState {
    hold_zone1_sec: f32,
    hold_zone2_sec: f32,
    smoothed_cap_pct: f32,
    heat_pct: f32,
}

impl Default for ChannelState {
    fn default() -> Self {
        Self {
            hold_zone1_sec: 0.0,
            hold_zone2_sec: 0.0,
            smoothed_cap_pct: 65.0,
            heat_pct: 0.0,
        }
    }
}

pub struct TriggerSafetyEngine {
    l2_state: ChannelState,
    r2_state: ChannelState,
}

impl TriggerSafetyEngine {
    pub fn new() -> Self {
        Self {
            l2_state: ChannelState::default(),
            r2_state: ChannelState::default(),
        }
    }

    pub fn reset_all(&mut self, max_pct: f32) {
        self.l2_state = ChannelState {
            smoothed_cap_pct: max_pct,
            ..Default::default()
        };
        self.r2_state = ChannelState {
            smoothed_cap_pct: max_pct,
            ..Default::default()
        };
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        l2_pos: f32,
        r2_pos: f32,
        abs_active: bool,
        rear_slip_or_tc_active: bool,
        in_menu_or_parked: bool,
        emergency_stop: bool,
        cfg: &TriggerSafetyConfig,
        dt: f32,
    ) -> TriggerSafetyOutput {
        if emergency_stop || (cfg.auto_park_when_stationary && in_menu_or_parked) {
            // Chladnutí během stání v boxech nebo v menu
            Self::cool_down_only(&mut self.l2_state, cfg.max_motor_power_pct, dt);
            Self::cool_down_only(&mut self.r2_state, cfg.max_motor_power_pct, dt);
            return TriggerSafetyOutput {
                l2_cmd: TriggerHardwareCommand::Off,
                r2_cmd: TriggerHardwareCommand::Off,
                l2_status: SingleTriggerRuntimeStatus {
                    current_power_cap_pct: 0.0,
                    estimated_heat_pct: self.l2_state.heat_pct,
                    high_hold_timer_sec: 0.0,
                    protection_throttling: false,
                    telemetry_pulse_active: false,
                },
                r2_status: SingleTriggerRuntimeStatus {
                    current_power_cap_pct: 0.0,
                    estimated_heat_pct: self.r2_state.heat_pct,
                    high_hold_timer_sec: 0.0,
                    protection_throttling: false,
                    telemetry_pulse_active: false,
                },
            };
        }

        let (l2_cmd, l2_status) = Self::process_channel(
            &mut self.l2_state,
            l2_pos,
            &cfg.brake_curve,
            cfg.abs_effect_enabled && abs_active && l2_pos > 0.06,
            cfg.abs_frequency_hz,
            cfg.abs_strength_pct,
            cfg,
            dt,
        );

        let (r2_cmd, r2_status) = Self::process_channel(
            &mut self.r2_state,
            r2_pos,
            &cfg.throttle_curve,
            cfg.tc_slip_effect_enabled && rear_slip_or_tc_active && r2_pos > 0.08,
            cfg.tc_frequency_hz,
            cfg.tc_strength_pct,
            cfg,
            dt,
        );

        TriggerSafetyOutput {
            l2_cmd,
            r2_cmd,
            l2_status,
            r2_status,
        }
    }

    fn cool_down_only(st: &mut ChannelState, max_pct: f32, dt: f32) {
        st.hold_zone1_sec = 0.0;
        st.hold_zone2_sec = 0.0;
        st.smoothed_cap_pct = max_pct;
        st.heat_pct = (st.heat_pct - 14.0 * dt).max(0.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn process_channel(
        st: &mut ChannelState,
        pos_01: f32,
        curve_10: &[f32; 10],
        pulse_active: bool,
        pulse_freq_hz: u8,
        pulse_strength_pct: f32,
        cfg: &TriggerSafetyConfig,
        dt: f32,
    ) -> (TriggerHardwareCommand, SingleTriggerRuntimeStatus) {
        let press_pct = (pos_01 * 100.0).clamp(0.0, 100.0);
        let max_cap = cfg.max_motor_power_pct.clamp(0.0, 100.0);

        // 1. Časovače držení ve vysokém stisku (>= 70 % a >= 80 %)
        if press_pct >= cfg.hold_zone2_press_pct {
            st.hold_zone2_sec += dt;
            st.hold_zone1_sec += dt;
        } else if press_pct >= cfg.hold_zone1_press_pct {
            st.hold_zone1_sec += dt;
            st.hold_zone2_sec = (st.hold_zone2_sec - dt * 2.0).max(0.0);
        } else {
            st.hold_zone1_sec = (st.hold_zone1_sec - dt * 2.5).max(0.0);
            st.hold_zone2_sec = (st.hold_zone2_sec - dt * 3.0).max(0.0);
        }

        // 2. Výpočet cílového stropu výkonu dle doby držení
        let mut target_cap_pct = max_cap;
        let mut throttling = false;

        if st.hold_zone2_sec >= cfg.hold_zone2_delay_sec {
            target_cap_pct = target_cap_pct.min(cfg.hold_zone2_reduced_pct.min(max_cap));
            throttling = true;
        } else if st.hold_zone1_sec >= cfg.hold_zone1_delay_sec {
            target_cap_pct = target_cap_pct.min(cfg.hold_zone1_reduced_pct.min(max_cap));
            throttling = true;
        }

        // 3. Plynulá rampa (Slew-Rate Limiter), aby prst při trail-brakingu necuknul skokem
        let max_step = cfg.decay_slew_rate_pct_per_sec.max(10.0) * dt;
        if st.smoothed_cap_pct > target_cap_pct {
            st.smoothed_cap_pct = (st.smoothed_cap_pct - max_step).max(target_cap_pct);
        } else if st.smoothed_cap_pct < target_cap_pct {
            st.smoothed_cap_pct = (st.smoothed_cap_pct + max_step * 1.5).min(target_cap_pct);
        }

        // 4. Virtuální tepelný model vinutí (I²R zahřívání při držení pod odporem vs. chladnutí)
        let active_load = if press_pct > cfg.end_stop_cushion_pct {
            (st.smoothed_cap_pct / 100.0) * (0.4 + 0.6 * pos_01)
        } else {
            0.0
        };
        let heat_gain = active_load * active_load * 11.5 * dt;
        let cooling = (4.5 + 0.09 * st.heat_pct) * dt;
        st.heat_pct = (st.heat_pct + heat_gain - cooling).clamp(0.0, 100.0);

        let thermal_scale = if cfg.thermal_fuse_enabled && st.heat_pct > 75.0 {
            throttling = true;
            // Mezi 75 % a 100 % teploty plynule utlumí sílu až na 50 %
            (1.0 - ((st.heat_pct - 75.0) / 25.0) * 0.50).clamp(0.45, 1.0)
        } else {
            1.0
        };

        let effective_cap_01 = (st.smoothed_cap_pct / 100.0 * thermal_scale).clamp(0.0, 1.0);

        // 5. Ochrana koncových dorazů (End-Stop Cushion na začátku a na úplném dorazu)
        let cushion = cfg.end_stop_cushion_pct.clamp(0.0, 15.0);
        if press_pct > (100.0 - cushion) && !pulse_active {
            // Na úplném mechanickém dorazu uvolníme tlak na šnek
            return (
                TriggerHardwareCommand::Off,
                SingleTriggerRuntimeStatus {
                    current_power_cap_pct: effective_cap_01 * 100.0,
                    estimated_heat_pct: st.heat_pct,
                    high_hold_timer_sec: st.hold_zone1_sec.max(st.hold_zone2_sec),
                    protection_throttling: throttling,
                    telemetry_pulse_active: false,
                },
            );
        }

        // 6. Sestavení příkazu: buď ABS / TC pulzní vibrace („pistole“), nebo 10-zónová křivka odporu
        let cmd = if pulse_active {
            let amp_01 = ((pulse_strength_pct / 100.0).min(effective_cap_01)).clamp(0.0, 1.0);
            let discrete_amp = (amp_01 * 8.0).round() as u8;
            let mut amps = [discrete_amp; 10];
            if cushion >= 2.0 {
                amps[0] = 0; // Volný začátek dráhy
            }
            TriggerHardwareCommand::Vibration10Zone {
                amplitudes: amps,
                frequency_hz: pulse_freq_hz.clamp(8, 65),
            }
        } else {
            let mut strengths = [0u8; 10];
            for (i, &zone_val) in curve_10.iter().enumerate() {
                // Krajní zóny chráníme dle nastavení End-Stop Cushion
                if (i == 0 && cushion >= 4.0) || (i == 9 && cushion >= 4.0) {
                    strengths[i] = 0;
                    continue;
                }
                let scaled_01 = (zone_val.clamp(0.0, 1.0) * effective_cap_01).clamp(0.0, 1.0);
                strengths[i] = (scaled_01 * 8.0).round() as u8;
            }
            TriggerHardwareCommand::Feedback10Zone(strengths)
        };

        (
            cmd,
            SingleTriggerRuntimeStatus {
                current_power_cap_pct: effective_cap_01 * 100.0,
                estimated_heat_pct: st.heat_pct,
                high_hold_timer_sec: st.hold_zone1_sec.max(st.hold_zone2_sec),
                protection_throttling: throttling,
                telemetry_pulse_active: pulse_active,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hold_decay_at_70_and_80_percent() {
        let mut eng = TriggerSafetyEngine::new();
        let cfg = TriggerSafetyConfig::default(); // max 65 %, >=70 % po 1s -> 45 %, >=80 % po 0.6s -> 28 %
        eng.reset_all(cfg.max_motor_power_pct);

        // Držíme 74 % po dobu 2.0 s -> strop musí plynule klesnout z 65 % na 45 %
        let mut out = TriggerSafetyOutput::default();
        for _ in 0..200 {
            out = eng.update(0.74, 0.0, false, false, false, false, &cfg, 0.01);
        }
        assert!(out.l2_status.protection_throttling);
        assert!(
            (out.l2_status.current_power_cap_pct - 45.0).abs() < 1.0,
            "Expected ~45 %, got {}",
            out.l2_status.current_power_cap_pct
        );

        // Přitlačíme na 85 % po dobu další 1.5 s -> klesne ještě níž na ~28 %
        for _ in 0..150 {
            out = eng.update(0.85, 0.0, false, false, false, false, &cfg, 0.01);
        }
        assert!(
            (out.l2_status.current_power_cap_pct - 28.0).abs() < 1.5,
            "Expected ~28 %, got {}",
            out.l2_status.current_power_cap_pct
        );
    }

    #[test]
    fn test_abs_switches_l2_to_pistol_vibration() {
        let mut eng = TriggerSafetyEngine::new();
        let cfg = TriggerSafetyConfig::default();
        eng.reset_all(cfg.max_motor_power_pct);

        let out = eng.update(0.55, 0.0, true, false, false, false, &cfg, 0.01);
        assert!(out.l2_status.telemetry_pulse_active);
        assert!(matches!(
            out.l2_cmd,
            TriggerHardwareCommand::Vibration10Zone { .. }
        ));
    }
}
