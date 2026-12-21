use crate::config::LedConfig;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TrackFlag {
    #[default]
    None,
    Yellow,
    Blue,
    White,
    Checkered,
}

impl TrackFlag {
    pub fn label_cz(self) -> &'static str {
        match self {
            Self::None => "Žádná (Zelená trať)",
            Self::Yellow => "Žlutá vlajka (Nebezpečí)",
            Self::Blue => "Modrá vlajka (O kolo rychlejší vůz)",
            Self::White => "Bílá vlajka (Pomalý vůz / Poslední kolo)",
            Self::Checkered => "Šachovnicová vlajka (Cíl)",
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LedOutputState {
    pub side_rgb: [u8; 3],
    pub player_leds_mask_5bit: u8,
    pub player_leds_bools: [bool; 5],
    pub active_mode_label: &'static str,
}

/// Řídicí jednotka telemetrických LEDek (2× boční RGB + 5× spodní bílé LED pod touchpadem)
pub struct TelemetryLedEngine {
    clock_sec: f32,
    last_flag: TrackFlag,
    /// Zbývající čas kontrastní vlajkové sekvence (Bílá -> Barva vlajky -> Bílá -> Barva -> Bílá)
    flag_burst_timer: f32,
    active_burst_flag: TrackFlag,
    flag_repeat_cooldown: f32,
}

impl TelemetryLedEngine {
    pub fn new() -> Self {
        Self {
            clock_sec: 0.0,
            last_flag: TrackFlag::None,
            flag_burst_timer: 0.0,
            active_burst_flag: TrackFlag::None,
            flag_repeat_cooldown: 0.0,
        }
    }

    pub fn trigger_flag_preview(&mut self, flag: TrackFlag) {
        self.active_burst_flag = flag;
        self.flag_burst_timer = 0.85;
    }

    pub fn update(
        &mut self,
        rpm: i32,
        max_rpm: i32,
        abs_active: bool,
        max_slip: f32,
        flag: TrackFlag,
        cfg: &LedConfig,
        dt: f32,
    ) -> LedOutputState {
        self.clock_sec = (self.clock_sec + dt) % 3600.0;

        let rpm_ratio = if max_rpm > 500 {
            (rpm as f32 / max_rpm as f32).clamp(0.0, 1.05)
        } else {
            0.0
        };
        let rpm_pct = rpm_ratio * 100.0;

        // Detekce nové vlajky na trati (spustí kontrastní sekvenci Bílá -> Žlutá/Modrá -> Bílá)
        if cfg.track_flags_contrast_enabled {
            if flag != TrackFlag::None && flag != self.last_flag {
                self.active_burst_flag = flag;
                self.flag_burst_timer = 0.85; // ~0.85 s sekvence s bílými předěly
                self.flag_repeat_cooldown = 4.5;
            } else if flag != TrackFlag::None {
                self.flag_repeat_cooldown -= dt;
                if self.flag_repeat_cooldown <= 0.0 {
                    // Pokud vlajka trvá déle, každých ~4.5 s krátce připomene sekvencí
                    self.active_burst_flag = flag;
                    self.flag_burst_timer = 0.85;
                    self.flag_repeat_cooldown = 4.5;
                }
            } else {
                self.flag_burst_timer = 0.0;
            }
        }
        self.last_flag = flag;

        if self.flag_burst_timer > 0.0 {
            self.flag_burst_timer = (self.flag_burst_timer - dt).max(0.0);
        }

        // --- 1. Boční 2× RGB vedle touchpadu dle priorit ---
        let mut active_mode_label = "Vypnuto";
        let raw_rgb: [u8; 3] = if !cfg.side_rgb_enabled {
            [0, 0, 0]
        } else if cfg.abs_red_blink_enabled && abs_active {
            // Priorita 1: ABS – ostré červené blikání (14 Hz)
            active_mode_label = "ABS (Červený stroboskop)";
            let on = ((self.clock_sec * 14.0).fract()) < 0.55;
            if on { [255, 0, 0] } else { [20, 0, 0] }
        } else if cfg.track_flags_contrast_enabled && self.flag_burst_timer > 0.0 {
            // Priorita 2: Traťová vlajka s bílým kontrastem (Bílá -> Barva -> Bílá -> Barva -> Bílá)
            active_mode_label = "Vlajka (Kontrastní sekvence)";
            let elapsed = 0.85 - self.flag_burst_timer;
            let flag_color = match self.active_burst_flag {
                TrackFlag::Yellow => [255, 195, 0],
                TrackFlag::Blue => [0, 110, 255],
                TrackFlag::White | TrackFlag::Checkered => [255, 255, 255],
                TrackFlag::None => [0, 0, 0],
            };
            // 5 segmentů po 0.17 s: 0=Bílá, 1=Vlajka, 2=Bílá, 3=Vlajka, 4=Bílá
            let seg = ((elapsed / 0.17).floor() as usize).min(4);
            if seg % 2 == 0 {
                [255, 255, 255]
            } else {
                flag_color
            }
        } else if cfg.slip_purple_enabled && max_slip >= cfg.slip_trigger_threshold {
            // Priorita 3: Smyk pneumatik – sytě fialová škálovaná dle míry smyku
            active_mode_label = "Smyk kol (Fialová)";
            let intensity = ((max_slip - cfg.slip_trigger_threshold) / 0.55).clamp(0.62, 1.0);
            [
                (185.0 * intensity) as u8,
                0,
                (255.0 * intensity) as u8,
            ]
        } else if cfg.rpm_on_side_rgb {
            // Priorita 4: Otáčky motoru (Zelená -> Žlutá -> Červená + Shift blikání)
            active_mode_label = "Otáčky motoru (RPM)";
            Self::compute_rpm_rgb(
                rpm_pct,
                cfg.rpm_green_start_pct,
                cfg.rpm_shift_blink_pct,
                self.clock_sec,
            )
        } else {
            [0, 90, 180]
        };

        let bright = (cfg.brightness_pct / 100.0).clamp(0.05, 1.0);
        let side_rgb = [
            (f32::from(raw_rgb[0]) * bright).round() as u8,
            (f32::from(raw_rgb[1]) * bright).round() as u8,
            (f32::from(raw_rgb[2]) * bright).round() as u8,
        ];

        // --- 2. 5× spodní bílé LED pod touchpadem (zleva doprava dle otáček) ---
        let mut mask_5bit = 0u8;
        let mut bools = [false; 5];

        if cfg.player_5_leds_enabled && cfg.rpm_on_5_leds_left_to_right && rpm > 100 {
            let start = cfg.rpm_green_start_pct.clamp(30.0, 92.0);
            let shift = cfg.rpm_shift_blink_pct.clamp(start + 3.0, 100.0);

            if rpm_pct >= shift {
                // Rychlé blikání všech 5 LED na omezovači / shift-pointu
                let blink_on = ((self.clock_sec * 16.0).fract()) < 0.55;
                if blink_on {
                    mask_5bit = 0b11111;
                    bools = [true; 5];
                }
            } else if rpm_pct >= start {
                let norm = ((rpm_pct - start) / (shift - start)).clamp(0.0, 1.0);
                let lit_count = ((norm * 5.0).ceil() as usize).clamp(1, 5);
                for (i, b) in bools.iter_mut().enumerate().take(lit_count) {
                    *b = true;
                    mask_5bit |= 1u8 << i; // bit 0 = levá .. bit 4 = pravá
                }
            }
        }

        LedOutputState {
            side_rgb,
            player_leds_mask_5bit: mask_5bit,
            player_leds_bools: bools,
            active_mode_label,
        }
    }

    fn compute_rpm_rgb(rpm_pct: f32, start_pct: f32, shift_pct: f32, clock_sec: f32) -> [u8; 3] {
        if rpm_pct < 5.0 {
            return [0, 35, 55]; // Klidový stav / volnoběh
        }
        let start = start_pct.clamp(30.0, 92.0);
        let shift = shift_pct.clamp(start + 3.0, 100.0);

        if rpm_pct >= shift {
            let blink = ((clock_sec * 16.0).fract()) < 0.55;
            return if blink { [255, 0, 0] } else { [255, 255, 255] };
        }
        if rpm_pct < start {
            return [0, 160, 40];
        }

        let t = ((rpm_pct - start) / (shift - start)).clamp(0.0, 1.0);
        if t < 0.5 {
            // Zelená (0, 255, 30) -> Žlutá (255, 210, 0)
            let u = t * 2.0;
            [
                (255.0 * u) as u8,
                (255.0 - 45.0 * u) as u8,
                (30.0 * (1.0 - u)) as u8,
            ]
        } else {
            // Žlutá (255, 210, 0) -> Červená (255, 10, 0)
            let u = (t - 0.5) * 2.0;
            [255, (210.0 * (1.0 - u) + 10.0 * u) as u8, 0]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_led_priorities_abs_over_slip_and_5_leds_left_to_right() {
        let mut eng = TelemetryLedEngine::new();
        let cfg = LedConfig {
            brightness_pct: 100.0,
            ..LedConfig::default()
        };

        // 1. Smyk (0.6 > 0.35) bez ABS -> boční RGB musí být fialové, spodních 5 LED ukazuje otáčky (např. 3 z 5)
        let out_slip = eng.update(6800, 8000, false, 0.60, TrackFlag::None, &cfg, 0.01);
        assert!(out_slip.side_rgb[0] > 100 && out_slip.side_rgb[2] > 150 && out_slip.side_rgb[1] == 0);
        assert_eq!(out_slip.player_leds_bools, [true, true, true, true, false]);

        // 2. Sepne ABS -> má vyšší prioritu než smyk -> červené blikání
        let out_abs = eng.update(6800, 8000, true, 0.60, TrackFlag::None, &cfg, 0.01);
        assert!(out_abs.side_rgb[0] >= 20 && out_abs.side_rgb[1] == 0 && out_abs.side_rgb[2] == 0);
    }

    #[test]
    fn test_yellow_flag_starts_with_white_contrast_flash() {
        let mut eng = TelemetryLedEngine::new();
        let cfg = LedConfig {
            brightness_pct: 100.0,
            ..LedConfig::default()
        };

        // První snímek žluté vlajky -> 1. segment = Bílá [255, 255, 255]
        let out1 = eng.update(5000, 8000, false, 0.0, TrackFlag::Yellow, &cfg, 0.02);
        assert_eq!(out1.side_rgb, [255, 255, 255]);

        // Posuneme o 0.20 s -> 2. segment = Žlutá [255, 195, 0]
        let out2 = eng.update(5000, 8000, false, 0.0, TrackFlag::Yellow, &cfg, 0.20);
        assert_eq!(out2.side_rgb, [255, 195, 0]);
    }
}
