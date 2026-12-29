use crate::config::LedConfig;
use crate::hid_dualsense::DualSenseInputState;
use crate::led_engine::TrackFlag;
use crate::telemetry_acc::TelemetryFrame;
use core::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

// FFBEType konstanty z oficiálního vjoyinterface.h
pub const ET_NONE: i32 = 0;
pub const ET_CONST: i32 = 1;
pub const ET_RAMP: i32 = 2;
pub const ET_SQR: i32 = 3;
pub const ET_SINE: i32 = 4;
pub const ET_TRNGL: i32 = 5;
pub const ET_STUP: i32 = 6;
pub const ET_STDN: i32 = 7;
pub const ET_SPRNG: i32 = 8;
pub const ET_DMPR: i32 = 9;
pub const ET_INRT: i32 = 10;
pub const ET_FRCTN: i32 = 11;

// FFBOP konstanty
pub const EFF_START: i32 = 1;
pub const EFF_SOLO: i32 = 2;
pub const EFF_STOP: i32 = 3;

// FFB_CTRL konstanty
pub const CTRL_ENACT: i32 = 1;
pub const CTRL_DISACT: i32 = 2;
pub const CTRL_STOPALL: i32 = 3;
pub const CTRL_DEVRST: i32 = 4;
pub const CTRL_DEVPAUSE: i32 = 5;
pub const CTRL_DEVCONT: i32 = 6;

#[repr(C)]
pub struct FfbData {
    pub size: u32,
    pub cmd: u32,
    pub data: *mut u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FfbEffConstant {
    pub effect_block_index: u8,
    pub magnitude: i32, // -10000 ..= 10000 (vJoyInterface.dll vrací záporná čísla jako 16-bit WORD 0..65535)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FfbEffRamp {
    pub effect_block_index: u8,
    pub start: i32, // -10000 ..= 10000 (16-bit WORD two's complement)
    pub end: i32,   // -10000 ..= 10000 (16-bit WORD two's complement)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FfbEffReport {
    pub effect_block_index: u8,
    pub effect_type: i32,
    pub duration: u16, // ms, 0xFFFF = infinite
    pub triger_rpt: u16,
    pub sample_prd: u16,
    pub gain: u8, // 0 ..= 255
    pub triger_btn: u8,
    pub polar: i32,
    pub dir_x_or_polar: u8,
    pub dir_y: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FfbEffOp {
    pub effect_block_index: u8,
    pub effect_op: i32,
    pub loop_count: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FfbEffPeriod {
    pub effect_block_index: u8,
    pub magnitude: u32, // 0 ..= 10000
    pub offset: i32,    // -10000 ..= 10000 (16-bit WORD two's complement)
    pub phase: u32,     // 0 ..= 35999
    pub period: u32,    // ms (0 ..= 32767)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FfbEffCond {
    pub effect_block_index: u8,
    pub is_y: i32,
    pub center_point_offset: i32, // -10000 ..= 10000 (16-bit WORD two's complement)
    pub pos_coeff: i32,           // -10000 ..= 10000 (16-bit WORD two's complement)
    pub neg_coeff: i32,           // -10000 ..= 10000 (16-bit WORD two's complement)
    pub pos_satur: u32,           // 0 ..= 10000
    pub neg_satur: u32,           // 0 ..= 10000
    pub dead_band: i32,           // 0 ..= 1000
}

/// Opraví kódování záporných 16-bit hodnot z `vJoyInterface.dll` (viz `TwosCompWord2Int` v oficiálním `FfbMon.cpp`):
/// `vJoyInterface.dll` nulově rozšiřuje 16-bit signed `WORD` do 32-bit `LONG` (např. `-2000` vrátí jako `+63536`),
/// což dříve ořízlo záporné FFB koeficienty v Quickdrive a WRC 9 na trvalých `+10000` (`100 %`).
pub fn decode_vjoy_signed_ffb(raw: i32) -> i32 {
    let signed = if (32_768..=65_535).contains(&raw) {
        i32::from((raw as u16) as i16)
    } else {
        raw
    };
    signed.clamp(-10_000, 10_000)
}

#[derive(Clone, Copy)]
pub struct VJoyFfbHelperFns {
    pub ffb_h_device_id: unsafe extern "C" fn(*const FfbData, *mut i32) -> u32,
    pub ffb_h_ebi: unsafe extern "C" fn(*const FfbData, *mut i32) -> u32,
    pub ffb_h_eff_new: unsafe extern "C" fn(*const FfbData, *mut i32) -> u32,
    pub ffb_h_eff_report: unsafe extern "C" fn(*const FfbData, *mut FfbEffReport) -> u32,
    pub ffb_h_eff_cond: unsafe extern "C" fn(*const FfbData, *mut FfbEffCond) -> u32,
    pub ffb_h_eff_period: unsafe extern "C" fn(*const FfbData, *mut FfbEffPeriod) -> u32,
    pub ffb_h_eff_constant: Option<unsafe extern "C" fn(*const FfbData, *mut FfbEffConstant) -> u32>,
    pub ffb_h_eff_ramp: Option<unsafe extern "C" fn(*const FfbData, *mut FfbEffRamp) -> u32>,
    pub ffb_h_eff_op: unsafe extern "C" fn(*const FfbData, *mut FfbEffOp) -> u32,
    pub ffb_h_dev_ctrl: unsafe extern "C" fn(*const FfbData, *mut i32) -> u32,
    pub ffb_h_dev_gain: unsafe extern "C" fn(*const FfbData, *mut u8) -> u32,
}

#[derive(Clone, Copy)]
struct FfbEffectSlot {
    effect_type: i32,
    started: bool,
    gain: u8,
    duration_ms: u16,
    cond_center_offset: i32,
    cond_pos_coeff: i32,
    cond_neg_coeff: i32,
    period_mag: u32,
    period_ms: u32,
    const_mag: i32,
    updated_at: Option<Instant>,
}

impl Default for FfbEffectSlot {
    fn default() -> Self {
        Self {
            effect_type: ET_NONE,
            started: false,
            gain: 255,
            duration_ms: 0xFFFF,
            cond_center_offset: 0,
            cond_pos_coeff: 0,
            cond_neg_coeff: 0,
            period_mag: 0,
            period_ms: 0,
            const_mag: 0,
            updated_at: None,
        }
    }
}

struct VJoyFfbReceptor {
    target_device_id: i32,
    helper_fns: Option<VJoyFfbHelperFns>,
    device_gain: u8,
    actuators_enabled: bool,
    device_paused: bool,
    pending_new_effect_type: i32,
    slots: [FfbEffectSlot; 65],
    recent_const_ripple: f32,
    last_ripple_at: Option<Instant>,
    packets_received: u64,
    last_packet_at: Option<Instant>,
}

impl VJoyFfbReceptor {
    fn new() -> Self {
        Self {
            target_device_id: 1,
            helper_fns: None,
            device_gain: 255,
            actuators_enabled: true,
            device_paused: false,
            pending_new_effect_type: ET_NONE,
            slots: [FfbEffectSlot::default(); 65],
            recent_const_ripple: 0.0,
            last_ripple_at: None,
            packets_received: 0,
            last_packet_at: None,
        }
    }

    fn reset_effects(&mut self) {
        self.slots = [FfbEffectSlot::default(); 65];
        self.actuators_enabled = true;
        self.device_paused = false;
        self.pending_new_effect_type = ET_NONE;
        self.recent_const_ripple = 0.0;
    }
}

static GLOBAL_VJOY_FFB_RECEPTOR: OnceLock<Mutex<VJoyFfbReceptor>> = OnceLock::new();

fn receptor_mutex() -> &'static Mutex<VJoyFfbReceptor> {
    GLOBAL_VJOY_FFB_RECEPTOR.get_or_init(|| Mutex::new(VJoyFfbReceptor::new()))
}

pub fn register_vjoy_ffb_helpers(device_id: u32, helpers: Option<VJoyFfbHelperFns>) {
    if let Ok(mut g) = receptor_mutex().lock() {
        g.target_device_id = device_id.max(1) as i32;
        g.helper_fns = helpers;
        if helpers.is_none() {
            g.reset_effects();
        }
    }
}

/// Callback volaný z vlákna `vJoyInterface.dll` při každém DirectInput FFB paketu ze hry
pub unsafe extern "system" fn vjoy_ffb_gen_callback(data: *mut c_void, _user_data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let packet = data as *const FfbData;
    let Ok(mut g) = receptor_mutex().lock() else {
        return;
    };
    let Some(fns) = g.helper_fns else {
        return;
    };

    let mut dev_id: i32 = 0;
    if (fns.ffb_h_device_id)(packet, &mut dev_id) == 0 && dev_id != g.target_device_id {
        return;
    }

    let now = Instant::now();
    g.packets_received = g.packets_received.wrapping_add(1);
    g.last_packet_at = Some(now);

    // 1. Globální ovládání FFB zařízení (Enable/Disable/Reset/StopAll/Pause)
    let mut ctrl: i32 = 0;
    if (fns.ffb_h_dev_ctrl)(packet, &mut ctrl) == 0 {
        match ctrl {
            CTRL_ENACT => g.actuators_enabled = true,
            CTRL_DISACT => g.actuators_enabled = false,
            CTRL_STOPALL => {
                for s in &mut g.slots {
                    s.started = false;
                }
            }
            CTRL_DEVRST => g.reset_effects(),
            CTRL_DEVPAUSE => g.device_paused = true,
            CTRL_DEVCONT => g.device_paused = false,
            _ => {}
        }
    }

    // 2. Globální Device Gain
    let mut dgain: u8 = 255;
    if (fns.ffb_h_dev_gain)(packet, &mut dgain) == 0 {
        g.device_gain = dgain;
    }

    // 3. Vytvoření nového efektu (Create New Effect)
    let mut new_type: i32 = 0;
    if (fns.ffb_h_eff_new)(packet, &mut new_type) == 0 && new_type > 0 {
        let mut ebi: i32 = 0;
        if (fns.ffb_h_ebi)(packet, &mut ebi) == 0 && (1..=64).contains(&ebi) {
            let slot = &mut g.slots[ebi as usize];
            slot.effect_type = new_type;
            slot.updated_at = Some(now);
        } else {
            g.pending_new_effect_type = new_type;
        }
    }

    // 4. Hlavní Set Effect Report (nese typ efektu, délku a zisk)
    let mut rep = FfbEffReport::default();
    if (fns.ffb_h_eff_report)(packet, &mut rep) == 0 {
        let idx = usize::from(rep.effect_block_index);
        if (1..=64).contains(&idx) {
            let pending = g.pending_new_effect_type;
            let mut consume_pending = false;
            {
                let slot = &mut g.slots[idx];
                if rep.effect_type > 0 {
                    slot.effect_type = rep.effect_type;
                } else if slot.effect_type == ET_NONE && pending != ET_NONE {
                    slot.effect_type = pending;
                    consume_pending = true;
                }
                slot.gain = rep.gain;
                slot.duration_ms = rep.duration;
                slot.updated_at = Some(now);
            }
            if consume_pending {
                g.pending_new_effect_type = ET_NONE;
            }
        }
    }

    // 5. Condition Report (Spring / Damper / Inertia / Friction – v Quickdrive RaserForce::want)
    let mut cond = FfbEffCond::default();
    if (fns.ffb_h_eff_cond)(packet, &mut cond) == 0 {
        let idx = usize::from(cond.effect_block_index);
        if (1..=64).contains(&idx) && cond.is_y == 0 {
            let pending = g.pending_new_effect_type;
            let active_ok = g.actuators_enabled && !g.device_paused;
            let mut consume_pending = false;
            let decoded_offset = decode_vjoy_signed_ffb(cond.center_point_offset);
            let decoded_pos = decode_vjoy_signed_ffb(cond.pos_coeff);
            let decoded_neg = decode_vjoy_signed_ffb(cond.neg_coeff);
            {
                let slot = &mut g.slots[idx];
                if slot.effect_type == ET_NONE {
                    if matches!(pending, ET_SPRNG | ET_DMPR | ET_INRT | ET_FRCTN) {
                        slot.effect_type = pending;
                        consume_pending = true;
                    } else if idx == 1 || decoded_offset != 0 {
                        // V Quickdrive je EBI 1 vždy GUID_Spring a EBI 2 GUID_Damper
                        slot.effect_type = ET_SPRNG;
                    } else {
                        slot.effect_type = ET_DMPR;
                    }
                }
                slot.cond_center_offset = decoded_offset;
                slot.cond_pos_coeff = decoded_pos;
                slot.cond_neg_coeff = decoded_neg;
                if active_ok
                    && (slot.cond_pos_coeff != 0
                        || slot.cond_neg_coeff != 0
                        || slot.cond_center_offset != 0)
                {
                    slot.started = true;
                }
                slot.updated_at = Some(now);
            }
            if consume_pending {
                g.pending_new_effect_type = ET_NONE;
            }
        }
    }

    // 6. Periodic Report (Sine / Square / Triangle – obrubníky, štěrk a nárazy)
    let mut per = FfbEffPeriod::default();
    if (fns.ffb_h_eff_period)(packet, &mut per) == 0 {
        let idx = usize::from(per.effect_block_index);
        if (1..=64).contains(&idx) {
            let active_ok = g.actuators_enabled && !g.device_paused;
            let slot = &mut g.slots[idx];
            if slot.effect_type == ET_NONE {
                slot.effect_type = ET_SINE;
            }
            let off_abs = decode_vjoy_signed_ffb(per.offset).unsigned_abs();
            slot.period_mag = per.magnitude.saturating_add(off_abs / 3).min(10_000);
            slot.period_ms = per.period;
            if active_ok && slot.period_mag > 0 {
                slot.started = true;
            }
            slot.updated_at = Some(now);
        }
    }

    // 7. Constant Force Report (hlavní FFB kanál ve WRC 9, DiRT Rally 2.0, AMS2, rFactor 2, BeamNG, ETS2)
    if let Some(h_const) = fns.ffb_h_eff_constant {
        let mut cst = FfbEffConstant::default();
        if h_const(packet, &mut cst) == 0 {
            let idx = usize::from(cst.effect_block_index);
            if (1..=64).contains(&idx) {
                let active_ok = g.actuators_enabled && !g.device_paused;
                let decoded_mag = decode_vjoy_signed_ffb(cst.magnitude);
                let prev_mag = g.slots[idx].const_mag;
                let delta_norm = ((decoded_mag - prev_mag).abs() as f32 / 10_000.0).clamp(0.0, 1.0);
                if active_ok {
                    g.recent_const_ripple =
                        (g.recent_const_ripple * 0.68 + delta_norm * 1.55).clamp(0.0, 1.0);
                    g.last_ripple_at = Some(now);
                }
                let slot = &mut g.slots[idx];
                if slot.effect_type == ET_NONE {
                    slot.effect_type = ET_CONST;
                }
                slot.const_mag = decoded_mag;
                if active_ok && slot.const_mag != 0 {
                    slot.started = true;
                }
                slot.updated_at = Some(now);
            }
        }
    }

    // 7b. Ramp Force Report
    if let Some(h_ramp) = fns.ffb_h_eff_ramp {
        let mut rmp = FfbEffRamp::default();
        if h_ramp(packet, &mut rmp) == 0 {
            let idx = usize::from(rmp.effect_block_index);
            if (1..=64).contains(&idx) {
                let active_ok = g.actuators_enabled && !g.device_paused;
                let avg_mag =
                    (decode_vjoy_signed_ffb(rmp.start) + decode_vjoy_signed_ffb(rmp.end)) / 2;
                let slot = &mut g.slots[idx];
                if slot.effect_type == ET_NONE {
                    slot.effect_type = ET_RAMP;
                }
                slot.const_mag = avg_mag;
                if active_ok && avg_mag != 0 {
                    slot.started = true;
                }
                slot.updated_at = Some(now);
            }
        }
    }

    // 8. Start / Solo / Stop operace efektu
    let mut op = FfbEffOp::default();
    if (fns.ffb_h_eff_op)(packet, &mut op) == 0 {
        let idx = usize::from(op.effect_block_index);
        if (1..=64).contains(&idx) {
            match op.effect_op {
                EFF_START => {
                    g.slots[idx].started = true;
                    g.slots[idx].updated_at = Some(now);
                }
                EFF_SOLO => {
                    for (i, s) in g.slots.iter_mut().enumerate() {
                        s.started = i == idx;
                    }
                    g.slots[idx].updated_at = Some(now);
                }
                EFF_STOP => {
                    g.slots[idx].started = false;
                }
                _ => {}
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct VJoyFfbSnapshot {
    pub packets_received: u64,
    pub active_recently: bool,
    pub spring_stiffness: f32,
    pub spring_offset: f32,
    pub damper_coeff: f32,
    pub sine_mag: f32,
    pub sine_hz: f32,
    pub constant_force: f32,
    pub constant_ripple: f32,
}

pub fn read_vjoy_ffb_snapshot() -> VJoyFfbSnapshot {
    let Ok(g) = receptor_mutex().lock() else {
        return VJoyFfbSnapshot::default();
    };
    let now = Instant::now();
    let recent = g
        .last_packet_at
        .map(|t| now.duration_since(t).as_secs_f32() <= 2.5)
        .unwrap_or(false);

    if !recent || !g.actuators_enabled || g.device_paused {
        return VJoyFfbSnapshot {
            packets_received: g.packets_received,
            active_recently: false,
            ..Default::default()
        };
    }

    let dev_gain = (f32::from(g.device_gain) / 255.0).clamp(0.05, 1.0);
    let mut spring_stiff = 0.0_f32;
    let mut spring_off = 0.0_f32;
    let mut damper = 0.0_f32;
    let mut sine_mag = 0.0_f32;
    let mut sine_hz = 0.0_f32;
    let mut const_f = 0.0_f32;

    for slot in g.slots.iter().skip(1) {
        if !slot.started {
            continue;
        }
        if slot.duration_ms > 0 && slot.duration_ms != 0xFFFF {
            if let Some(t0) = slot.updated_at {
                if now.duration_since(t0).as_millis() > u128::from(slot.duration_ms) + 80 {
                    continue;
                }
            }
        }
        let eff_gain = (f32::from(if slot.gain == 0 { 255 } else { slot.gain }) / 255.0) * dev_gain;

        match slot.effect_type {
            ET_SPRNG => {
                let coeff = ((slot.cond_pos_coeff.abs() + slot.cond_neg_coeff.abs()) as f32 * 0.5)
                    / 10_000.0;
                spring_stiff = spring_stiff.max((coeff * eff_gain).clamp(0.0, 1.0));
                let off = (slot.cond_center_offset as f32 / 10_000.0).clamp(-1.0, 1.0);
                if off.abs() > spring_off.abs() {
                    spring_off = off;
                }
            }
            ET_DMPR | ET_FRCTN | ET_INRT => {
                let coeff = ((slot.cond_pos_coeff.abs() + slot.cond_neg_coeff.abs()) as f32 * 0.5)
                    / 10_000.0;
                damper = damper.max((coeff * eff_gain).clamp(0.0, 1.0));
            }
            ET_SINE | ET_SQR | ET_TRNGL | ET_STUP | ET_STDN => {
                let m = ((slot.period_mag as f32 / 10_000.0) * eff_gain).clamp(0.0, 1.0);
                if m >= sine_mag {
                    sine_mag = m;
                    if slot.period_ms > 0 {
                        sine_hz = (1000.0 / slot.period_ms as f32).clamp(1.0, 250.0);
                    }
                }
            }
            ET_CONST | ET_RAMP => {
                let c = ((slot.const_mag as f32 / 10_000.0) * eff_gain).clamp(-1.0, 1.0);
                if c.abs() > const_f.abs() {
                    const_f = c;
                }
            }
            _ => {}
        }
    }

    let ripple_decay = g
        .last_ripple_at
        .map(|t| (-now.duration_since(t).as_secs_f32() * 11.0).exp())
        .unwrap_or(0.0);
    let constant_ripple = (g.recent_const_ripple * ripple_decay * dev_gain).clamp(0.0, 1.0);

    VJoyFfbSnapshot {
        packets_received: g.packets_received,
        active_recently: true,
        spring_stiffness: spring_stiff,
        spring_offset: spring_off,
        damper_coeff: damper,
        sine_mag,
        sine_hz,
        constant_force: const_f,
        constant_ripple,
    }
}

/// Zdroj výpočtu otáček / LED pro DirectInput FFB hry (Quickdrive, WRC 9, DiRT, ...)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QuickdriveRpmSource {
    /// Záložní výpočet plynulé 6stupňové převodovky podle plynu (R2) a brzdy (L2), když hra neposílá FFB
    #[default]
    ThrottleFallback,
    /// Primární adaptivní výpočet 0..100 % podle živého Force Feedbacku a rychlosti auta ve hře
    CarMaxSpeedFfb,
}

impl QuickdriveRpmSource {
    pub fn label_cz(self) -> &'static str {
        match self {
            Self::CarMaxSpeedFfb => "Max. rychlost auta (FFB)",
            Self::ThrottleFallback => "Virtuální převodovka",
        }
    }
}

/// Univerzální syntetizér telemetrie, otáčkoměru a haptiky z DirectInput Force Feedbacku:
/// - **Quickdrive (9 vozů):** čte rychlost auta přímo z dynamické tuhosti `ET_SPRNG` (po opravě 16-bit two's complement bugu) + adaptuje strop na max. rychlost každého vozu.
/// - **WRC 9 / DiRT / Constant-Force simulátory:** kombinuje reálné FFB síly (`ET_CONST` moment + vysokofrekvenční štěrk/obrubníky `constant_ripple` + nárazy) s 6stupňovou setrvačností vozu.
pub struct QuickdriveTelemetrySynthesizer {
    floor_initialized: bool,
    observed_floor: f32,
    car_peak_signal: f32,
    prev_ffb_sig: f32,
    prev_sine_mag: f32,
    prev_const_ripple: f32,
    full_throttle_plateau_sec: f32,
    smoothed_speed_ratio: f32,
    inertial_car_speed: f32,
    impact_flash_timer: f32,
    prev_triangle: bool,
}

impl Default for QuickdriveTelemetrySynthesizer {
    fn default() -> Self {
        Self::new()
    }
}

impl QuickdriveTelemetrySynthesizer {
    pub fn new() -> Self {
        Self {
            floor_initialized: false,
            observed_floor: 0.0,
            car_peak_signal: 0.0,
            prev_ffb_sig: 0.0,
            prev_sine_mag: 0.0,
            prev_const_ripple: 0.0,
            full_throttle_plateau_sec: 0.0,
            smoothed_speed_ratio: 0.0,
            inertial_car_speed: 0.0,
            impact_flash_timer: 0.0,
            prev_triangle: false,
        }
    }

    pub fn step(
        &mut self,
        ffb: &VJoyFfbSnapshot,
        input: &DualSenseInputState,
        normalized_steer: f32,
        game_or_ffb_running: bool,
        use_mouse_kb: bool,
        led_cfg: &LedConfig,
        dt: f32,
    ) -> (TelemetryFrame, QuickdriveRpmSource) {
        let dt_clamped = dt.clamp(0.0005, 0.1);

        // Okamžitý restart etapy (Trojúhelník -> R / Y) shodí rychlost na 0, ale ponechá naučený strop max. rychlosti vozu
        if input.triangle && !self.prev_triangle {
            self.smoothed_speed_ratio = 0.0;
            self.inertial_car_speed = 0.0;
            self.full_throttle_plateau_sec = 0.0;
        }
        self.prev_triangle = input.triangle;

        let r2 = input.r2.clamp(0.0, 1.0);
        let l2 = input.l2.clamp(0.0, 1.0);
        let ffb_usable = !use_mouse_kb && ffb.active_recently;

        // 1. Fyzikální podélná setrvačnost vozu (0..1 = 0..230 km/h za ~6.5 s přes 6 rychlostních stupňů, nikoliv skok podle pedálu!)
        let ffb_corner_drag = if ffb_usable {
            ffb.constant_force.abs() * 0.10 + ffb.constant_ripple * 0.06
        } else {
            0.0
        };
        let aero_and_rolling_drag =
            0.04 + 0.15 * self.inertial_car_speed * self.inertial_car_speed;
        let brake_decel = l2 * 0.75;
        let engine_push = if l2 < 0.45 {
            r2 * (0.34 - 0.11 * self.inertial_car_speed)
        } else {
            0.0
        };
        let net_accel = engine_push - aero_and_rolling_drag - brake_decel - ffb_corner_drag;
        self.inertial_car_speed =
            (self.inertial_car_speed + net_accel * dt_clamped).clamp(0.0, 1.0);
        if r2 < 0.03 && self.inertial_car_speed < 0.015 {
            self.inertial_car_speed = 0.0;
        }

        // 2. Vyhodnocení živého DirectInput FFB signálu (Quickdrive Spring / Sine Hz + detekce nárazů z Constant Force ve WRC 9)
        let mut raw_ffb_sig = ffb.spring_stiffness;
        if raw_ffb_sig < 0.01 && ffb.sine_mag > 0.02 && ffb.sine_hz > 4.0 {
            raw_ffb_sig = (ffb.sine_hz / 110.0).clamp(0.0, 1.0);
        }

        if ffb_usable {
            if raw_ffb_sig > 0.001 || self.floor_initialized {
                if !self.floor_initialized {
                    self.observed_floor = raw_ffb_sig;
                    self.car_peak_signal = raw_ffb_sig;
                    self.prev_ffb_sig = raw_ffb_sig;
                    self.floor_initialized = true;
                }

                if raw_ffb_sig < self.observed_floor {
                    self.observed_floor = raw_ffb_sig;
                } else if r2 < 0.05 && raw_ffb_sig < self.car_peak_signal - 0.04 {
                    self.observed_floor +=
                        (raw_ffb_sig - self.observed_floor) * (0.18 * dt_clamped);
                }

                if raw_ffb_sig > self.car_peak_signal {
                    let up_alpha = 1.0 - (-dt_clamped * 18.0).exp();
                    self.car_peak_signal += (raw_ffb_sig - self.car_peak_signal) * up_alpha;
                }

                let d_sig = (raw_ffb_sig - self.prev_ffb_sig).abs() / dt_clamped;
                if r2 > 0.85
                    && l2 < 0.05
                    && raw_ffb_sig > self.observed_floor + 0.04
                    && d_sig < 0.08
                {
                    self.full_throttle_plateau_sec += dt_clamped;
                } else {
                    self.full_throttle_plateau_sec =
                        (self.full_throttle_plateau_sec - dt_clamped * 2.0).max(0.0);
                }

                if self.full_throttle_plateau_sec >= 1.8 && raw_ffb_sig < self.car_peak_signal {
                    let down_alpha = 1.0 - (-dt_clamped * 1.8).exp();
                    self.car_peak_signal += (raw_ffb_sig - self.car_peak_signal) * down_alpha;
                }
                self.prev_ffb_sig = raw_ffb_sig;
            }

            // Detekce ostrého nárazu z FFB (prudký skok Sine / Constant Ripple -> okamžité shození rychlosti vozu i bliknutí LED!)
            let sine_jump = ffb.sine_mag - self.prev_sine_mag;
            let ripple_jump = ffb.constant_ripple - self.prev_const_ripple;
            let sudden_crash_drop =
                (self.prev_ffb_sig - raw_ffb_sig) > 0.25 && (ffb.sine_mag > 0.35 || ffb.constant_ripple > 0.45);
            if (sine_jump > 0.42 && ffb.sine_mag > 0.62)
                || (ripple_jump > 0.55 && ffb.constant_ripple > 0.78)
                || sudden_crash_drop
            {
                self.impact_flash_timer = 0.28;
                self.inertial_car_speed *= 0.38;
            }
            self.prev_sine_mag = ffb.sine_mag;
            self.prev_const_ripple = ffb.constant_ripple;
        } else {
            self.prev_sine_mag = 0.0;
            self.prev_const_ripple = 0.0;
        }

        if self.impact_flash_timer > 0.0 {
            self.impact_flash_timer = (self.impact_flash_timer - dt_clamped).max(0.0);
        }

        let span = self.car_peak_signal - self.observed_floor;
        let has_dynamic_spring_speed = ffb_usable && self.floor_initialized && span >= 0.035;
        let has_const_or_periodic_ffb = ffb_usable
            && (ffb.constant_force.abs() > 0.015
                || ffb.constant_ripple > 0.015
                || ffb.sine_mag > 0.015
                || ffb.damper_coeff > 0.015);

        let max_rpm = 8000;
        let (speed_ratio, virtual_gear, led_rpm_pct, rpm_source) = if has_dynamic_spring_speed {
            // Režim A (Quickdrive): přímá 1:1 synchronizace LED s reálnou rychlostí vozu 0..Vmax z FFB Spring tuhosti
            let target_ratio =
                ((raw_ffb_sig - self.observed_floor) / span.max(0.035)).clamp(0.0, 1.0);
            let alpha = if target_ratio < self.smoothed_speed_ratio - 0.18 {
                1.0 - (-dt_clamped * 24.0).exp()
            } else {
                1.0 - (-dt_clamped * 12.0).exp()
            };
            self.smoothed_speed_ratio += (target_ratio - self.smoothed_speed_ratio) * alpha;
            let sr = self.smoothed_speed_ratio.clamp(0.0, 1.0);
            let gear = if sr < 0.02 {
                0
            } else {
                (1 + (sr * 5.2) as i32).clamp(1, 6)
            };
            let pct = speed_ratio_to_led_rpm_pct(
                sr,
                led_cfg.rpm_green_start_pct,
                led_cfg.rpm_shift_blink_pct,
            );
            (sr, gear, pct, QuickdriveRpmSource::CarMaxSpeedFfb)
        } else {
            // Režim B (WRC 9 / Constant-Force FFB hry nebo záloha): 6stupňová převodovka se setrvačností vozu a FFB zátěží
            let ffb_activity_boost = if has_const_or_periodic_ffb {
                (ffb.constant_ripple * 0.16 + ffb.constant_force.abs() * 0.08).clamp(0.0, 0.18)
            } else {
                0.0
            };
            let sr = (self.inertial_car_speed + ffb_activity_boost * self.inertial_car_speed)
                .clamp(0.0, 1.0);
            self.smoothed_speed_ratio = sr;
            let (gear, gear_rpm_ratio) = compute_6speed_gearbox_rpm(sr, r2);
            let pct = speed_ratio_to_led_rpm_pct(
                gear_rpm_ratio,
                led_cfg.rpm_green_start_pct,
                led_cfg.rpm_shift_blink_pct,
            );
            let src = if has_const_or_periodic_ffb {
                QuickdriveRpmSource::CarMaxSpeedFfb
            } else {
                QuickdriveRpmSource::ThrottleFallback
            };
            (sr, gear, pct, src)
        };

        let rpm = ((led_rpm_pct / 100.0) * max_rpm as f32).round() as i32;

        // 3. Převod FFB Sine + Constant Ripple + Constant Force + Spring Offset na obrubníky, štěrk, smyk a ABS
        let (kerb_left, kerb_right, max_wheel_slip) = if ffb_usable {
            let vib_base = (ffb.sine_mag * 1.25
                + ffb.constant_ripple * 1.38
                + ffb.constant_force.abs() * 0.45)
                .clamp(0.0, 1.0);
            let side_bias = if ffb.spring_offset.abs() > 0.04 {
                (ffb.spring_offset * 1.6).clamp(-0.65, 0.65)
            } else if ffb.constant_force.abs() > 0.06 {
                (ffb.constant_force * 1.1).clamp(-0.65, 0.65)
            } else {
                (normalized_steer * 0.35).clamp(-0.35, 0.35)
            };
            let kl = (vib_base * (1.0 - side_bias.max(0.0))).clamp(0.0, 1.0);
            let kr = (vib_base * (1.0 + side_bias.min(0.0))).clamp(0.0, 1.0);
            let const_over_grip = (ffb.constant_force.abs() - 0.42).max(0.0) * 1.15;
            let slip = (ffb.spring_offset.abs() * 1.35
                + ffb.constant_ripple * 0.85
                + const_over_grip
                + ffb.sine_mag * 0.50)
                .clamp(0.0, 1.0);
            (kl, kr, slip)
        } else {
            let synth_slip = if normalized_steer.abs() > 0.58 && speed_ratio > 0.45 {
                ((normalized_steer.abs() - 0.58) * speed_ratio * 1.15).clamp(0.0, 0.75)
            } else {
                0.0
            };
            (0.0, 0.0, synth_slip)
        };

        let hard_braking_abs =
            l2 > 0.76 && (speed_ratio > 0.22 || (ffb_usable && ffb.constant_ripple > 0.20));
        let abs_active = hard_braking_abs || self.impact_flash_timer > 0.0;
        let rear_slip_or_tc = r2 > 0.62 && max_wheel_slip > 0.36;

        let frame = TelemetryFrame {
            acc_process_running: game_or_ffb_running,
            shared_memory_connected: game_or_ffb_running
                && (ffb_usable || speed_ratio > 0.01 || l2 > 0.05),
            is_live_on_track: game_or_ffb_running || ffb_usable,
            in_menu_or_parked: false,
            car_model: "DirectInput FFB".to_string(),
            track_name: String::new(),
            car_real_steer_lock_deg: None,
            speed_kmh: speed_ratio * 235.0,
            rpm,
            max_rpm,
            gear: virtual_gear,
            abs_active,
            tc_active: rear_slip_or_tc,
            rear_slip_or_tc,
            max_wheel_slip,
            kerb_left,
            kerb_right,
            flag: TrackFlag::None,
        };

        (frame, rpm_source)
    }
}

/// Převede normalizovanou rychlost vozu (0..1) v 6stupňové převodovce na `(stupeň 0..6, otáčky daného stupně 0..1)`
fn compute_6speed_gearbox_rpm(speed_01: f32, throttle_01: f32) -> (i32, f32) {
    if speed_01 < 0.012 && throttle_01 < 0.05 {
        return (0, 0.0);
    }
    // Prahové rychlosti přeřazení 1->2->3->4->5->6
    const EDGES: [f32; 7] = [0.0, 0.16, 0.31, 0.47, 0.64, 0.82, 1.0];
    let mut gear = 6usize;
    for g in 1..=6 {
        if speed_01 <= EDGES[g] {
            gear = g;
            break;
        }
    }
    let lo = EDGES[gear - 1];
    let hi = EDGES[gear];
    let in_gear = ((speed_01 - lo) / (hi - lo).max(0.05)).clamp(0.0, 1.0);
    // Po přeřazení otáčky neklesnou na 0, ale na ~38 % pásma dalšího stupně (jako u reálné rally převodovky)
    let base_rpm = if gear == 1 {
        (in_gear * 0.88 + throttle_01 * 0.14).clamp(0.0, 1.0)
    } else {
        (0.36 + in_gear * 0.64).clamp(0.0, 1.0)
    };
    (gear as i32, base_rpm)
}

/// Mapuje normalizovaný poměr rychlosti / otáček (0..1) na celé spektrum LED otáčkoměru:
/// 0 % = klid, 2..18 % = náběh do zelené, 18..96 % = 1 až 5 spodních LED + Zelená->Žlutá->Červená, >= 96 % = blikání.
fn speed_ratio_to_led_rpm_pct(ratio: f32, green_start_pct: f32, shift_blink_pct: f32) -> f32 {
    let r = ratio.clamp(0.0, 1.0);
    if r < 0.02 {
        return 0.0;
    }
    let start = green_start_pct.clamp(30.0, 92.0);
    let shift = shift_blink_pct.clamp(start + 3.0, 99.5);
    if r < 0.18 {
        8.0 + ((r - 0.02) / 0.16) * (start - 8.0)
    } else if r < 0.96 {
        start + ((r - 0.18) / 0.78) * (shift - start)
    } else {
        shift + ((r - 0.96) / 0.04).clamp(0.0, 1.0) * 3.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vjoy_c_abi_struct_sizes() {
        assert_eq!(core::mem::size_of::<FfbEffConstant>(), 8);
        assert_eq!(core::mem::size_of::<FfbEffRamp>(), 12);
        assert_eq!(core::mem::size_of::<FfbEffReport>(), 24);
        assert_eq!(core::mem::size_of::<FfbEffOp>(), 12);
        assert_eq!(core::mem::size_of::<FfbEffPeriod>(), 20);
        assert_eq!(core::mem::size_of::<FfbEffCond>(), 32);
    }

    #[test]
    fn test_decode_vjoy_twos_complement_16bit_bug() {
        // vJoyInterface.dll vrací záporné hodnoty jako zero-extended 16-bit WORD (63536 = -2000)
        assert_eq!(decode_vjoy_signed_ffb(63_536), -2_000);
        assert_eq!(decode_vjoy_signed_ffb(55_536), -10_000);
        assert_eq!(decode_vjoy_signed_ffb(65_535), -1);
        assert_eq!(decode_vjoy_signed_ffb(2_500), 2_500);
        assert_eq!(decode_vjoy_signed_ffb(-2_500), -2_500);
    }

    #[test]
    fn test_per_car_max_speed_adaptation_and_throttle_fallback() {
        let mut synth = QuickdriveTelemetrySynthesizer::new();
        let led_cfg = LedConfig::default();
        let mut ds = DualSenseInputState {
            connected: true,
            r2: 1.0,
            ..Default::default()
        };

        // 1. Bez FFB paketů -> 6stupňová virtuální převodovka se setrvačností (ne skok na 100 % za vteřinu)
        let idle_ffb = VJoyFfbSnapshot::default();
        let mut last_rpm = 0;
        for _ in 0..400 {
            let (frame, src) = synth.step(&idle_ffb, &ds, 0.0, true, false, &led_cfg, 0.025);
            assert_eq!(src, QuickdriveRpmSource::ThrottleFallback);
            last_rpm = frame.rpm;
        }
        assert!(
            last_rpm > 7200,
            "Po rozjezdu na 6. stupeň musí dosáhnout horního pásma LED (rpm={last_rpm})"
        );

        // 2. Živé FFB z rychlého vozu #1 v Quickdrive (strop tuhosti Spring = 0.90)
        let mut ffb = VJoyFfbSnapshot {
            packets_received: 10,
            active_recently: true,
            spring_stiffness: 0.05,
            ..Default::default()
        };
        ds.r2 = 0.0;
        let _ = synth.step(&ffb, &ds, 0.0, true, false, &led_cfg, 0.02);

        // I když držíme plný plyn (R2 = 1.0), pokud auto v Quickdrivu stojí u zdi (spring = 0.05), LED musí zůstat na 0!
        ds.r2 = 1.0;
        let (stuck_frame, stuck_src) =
            synth.step(&ffb, &ds, 0.0, true, false, &led_cfg, 0.02);
        assert_eq!(stuck_src, QuickdriveRpmSource::ThrottleFallback); // span je zatím 0

        ffb.spring_stiffness = 0.90;
        let mut fast_car_top_rpm = 0;
        for _ in 0..40 {
            let (frame, src) = synth.step(&ffb, &ds, 0.0, true, false, &led_cfg, 0.02);
            assert_eq!(src, QuickdriveRpmSource::CarMaxSpeedFfb);
            fast_car_top_rpm = frame.rpm;
        }
        assert!(
            fast_car_top_rpm >= 7680,
            "Rychlé auto na své max. rychlosti (0.90) musí dosáhnout horního pásma LED ({fast_car_top_rpm})"
        );
        let _ = stuck_frame;

        // Když auto narazí a zastaví (spring_stiffness klesne zpět na 0.06), LED spadnou na 0 i při sešlápnutém plynu R2 = 1.0!
        ffb.spring_stiffness = 0.06;
        let mut stopped_rpm = 8000;
        for _ in 0..30 {
            let (frame, src) = synth.step(&ffb, &ds, 0.0, true, false, &led_cfg, 0.02);
            assert_eq!(src, QuickdriveRpmSource::CarMaxSpeedFfb);
            stopped_rpm = frame.rpm;
        }
        assert!(
            stopped_rpm < 1200,
            "V Quickdrivu musí LED klesnout podle rychlosti auta, i když hráč drží plyn R2 ({stopped_rpm})"
        );

        // 3. Přesednutí do pomalejšího auta #2 (max. rychlost dává 0.48) -> adaptace stropu na 100 % stupnice LED
        ffb.spring_stiffness = 0.48;
        let mut slower_car_top_rpm = 0;
        for _ in 0..220 {
            let (frame, src) = synth.step(&ffb, &ds, 0.0, true, false, &led_cfg, 0.02);
            assert_eq!(src, QuickdriveRpmSource::CarMaxSpeedFfb);
            slower_car_top_rpm = frame.rpm;
        }
        assert!(
            slower_car_top_rpm >= 7550,
            "Pomalejší auto se po adaptaci max. rychlosti musí také dostat na plný rozsah LED ({slower_car_top_rpm})"
        );
    }

    #[test]
    fn test_constant_force_wrc9_haptics_and_speed_synthesis() {
        let mut synth = QuickdriveTelemetrySynthesizer::new();
        let led_cfg = LedConfig::default();
        let ds = DualSenseInputState {
            connected: true,
            r2: 0.85,
            ..Default::default()
        };
        // WRC 9 posílá ET_CONST + štěrkové vibrace (constant_ripple), zatímco spring_stiffness je 0
        let wrc_ffb = VJoyFfbSnapshot {
            packets_received: 250,
            active_recently: true,
            constant_force: -0.62,
            constant_ripple: 0.48,
            ..Default::default()
        };
        let mut frame = TelemetryFrame::default();
        let mut src = QuickdriveRpmSource::ThrottleFallback;
        for _ in 0..80 {
            let res = synth.step(&wrc_ffb, &ds, -0.4, false, false, &led_cfg, 0.025);
            frame = res.0;
            src = res.1;
        }
        assert_eq!(src, QuickdriveRpmSource::CarMaxSpeedFfb);
        assert!(frame.is_live_on_track, "Aktivní FFB musí zapnout haptiku i u neznámé hry");
        assert!(frame.kerb_left > 0.35 || frame.kerb_right > 0.35);
        assert!(frame.max_wheel_slip > 0.35);
        assert!(frame.rpm > 3500);
    }
}
