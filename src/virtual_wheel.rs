use crate::config::{MappingConfig, OutputBackendMode};
use crate::hid_dualsense::DualSenseInputState;
#[cfg(windows)]
use crate::vjoy_ffb::{register_vjoy_ffb_helpers, vjoy_ffb_gen_callback, VJoyFfbHelperFns};
#[cfg(windows)]
use core::ffi::c_void;

// Sjednocené rozložení 6 os vJoy #1 bez skrolování menu ve VŠECH hrách (ACC, Automobilista 2, Quickdrive, F1 25, ...):
// - Osa X  (0x30): Volant / řízení (1..32768, střed 16384)
// - Osa Y  (0x31): PEVNĚ 16384 (0.0 střed) -> ŽÁDNÁ hra (AMS2, ACC, Quickdrive, F1) nikdy sama neskroluje v menu!
// - Osa Z  (0x32): 16-bit Analogová Brzda L2 (1..32768)
// - Osa Rx (0x33): PEVNĚ 16384 (0.0 střed) -> odolné proti driftu pravé páčky
// - Osa Ry (0x34): PEVNĚ 16384 (0.0 střed) -> odolné proti driftu pravé páčky
// - Osa Rz (0x35): 16-bit Analogový Plyn R2 (1..32768)
const HID_USAGE_X: u32 = 0x30;
const HID_USAGE_Y: u32 = 0x31;
const HID_USAGE_Z: u32 = 0x32;
const HID_USAGE_RX: u32 = 0x33;
const HID_USAGE_RY: u32 = 0x34;
const HID_USAGE_RZ: u32 = 0x35;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindHelperTarget {
    SteeringAxis,
    SteerLeftAxis,
    SteerRightAxis,
    ThrottleAxis,
    BrakeAxis,
    ShiftDownBtn,
    ShiftUpBtn,
    TouchpadTopLeft,
    TouchpadTopRight,
    TouchpadBottomLeft,
    TouchpadBottomRight,
}

impl BindHelperTarget {
    pub fn label_cz(self) -> &'static str {
        match self {
            Self::SteeringAxis => "Volant (Osa X)",
            Self::SteerLeftAxis => "Zatočit doleva (Osa X -)",
            Self::SteerRightAxis => "Zatočit doprava (Osa X +)",
            Self::ThrottleAxis => "Plyn (R2 -> Osa Rz)",
            Self::BrakeAxis => "Brzda (L2 -> Osa Z)",
            Self::ShiftDownBtn => "Podřazení (Button 1)",
            Self::ShiftUpBtn => "Řazení nahoru (Button 2)",
            Self::TouchpadTopLeft => "Touchpad LH (Button 17)",
            Self::TouchpadTopRight => "Touchpad PH (Button 18)",
            Self::TouchpadBottomLeft => "Touchpad LD (Button 19)",
            Self::TouchpadBottomRight => "Touchpad PD (Button 20)",
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BindHelperStatus {
    pub active_target: Option<BindHelperTarget>,
    /// > 0 = odpočet na přepnutí do okna hry, <= 0 = probíhá automatický pohyb osy
    pub countdown_sec: f32,
    pub pulse_remaining_sec: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct VirtualWheelFrame {
    pub axis_x_steer: i32,    // 1..=32768 (16384 = střed)
    pub axis_y_throttle: i32, // 1..=32768 (logická hodnota plynu pro telemetrii/UI)
    pub axis_rz_brake: i32,   // 1..=32768 (logická hodnota brzdy pro telemetrii/UI)
    pub hw_axis_y: i32,       // Skutečně odeslaná hodnota na HID_USAGE_Y (vždy 16384)
    pub hw_axis_z: i32,       // Skutečně odeslaná hodnota na HID_USAGE_Z (Brzda L2)
    pub hw_axis_rz: i32,      // Skutečně odeslaná hodnota na HID_USAGE_RZ (Plyn R2)
    pub buttons_mask: u32,    // bity 0..23 -> vJoy Button 1..24
}

pub struct VirtualWheelBackend {
    device_id: u32,
    pub driver_installed: bool,
    pub acquired: bool,
    pub ffb_supported: bool,
    pub status_text: String,
    last_buttons_mask: u32,
    bind_helper: BindHelperStatus,
    #[cfg(windows)]
    ffb_cb_registered: bool,
    #[cfg(windows)]
    vjoy_lib: Option<VJoyDynamicApi>,
}

#[cfg(windows)]
struct VJoyDynamicApi {
    _lib: libloading::Library,
    vjoy_enabled: unsafe extern "C" fn() -> i32,
    acquire_vjd: unsafe extern "C" fn(u32) -> i32,
    relinquish_vjd: unsafe extern "C" fn(u32),
    reset_vjd: unsafe extern "C" fn(u32) -> i32,
    set_axis: unsafe extern "C" fn(i32, u32, u32) -> i32,
    set_btn: unsafe extern "C" fn(i32, u32, u8) -> i32,
    set_disc_pov: Option<unsafe extern "C" fn(i32, u32, u8) -> i32>,
    set_cont_pov: Option<unsafe extern "C" fn(u32, u32, u8) -> i32>,
    is_device_ffb: Option<unsafe extern "C" fn(u32) -> i32>,
    ffb_start: Option<unsafe extern "C" fn(u32) -> i32>,
    ffb_register_gen_cb:
        Option<unsafe extern "C" fn(unsafe extern "system" fn(*mut c_void, *mut c_void), *mut c_void)>,
    ffb_helpers: Option<VJoyFfbHelperFns>,
}

impl VirtualWheelBackend {
    pub fn new(device_id: u32) -> Self {
        let mut s = Self {
            device_id: device_id.max(1),
            driver_installed: false,
            acquired: false,
            ffb_supported: false,
            status_text: "Hledám ovladač vJoy...".to_string(),
            last_buttons_mask: 0,
            bind_helper: BindHelperStatus::default(),
            #[cfg(windows)]
            ffb_cb_registered: false,
            #[cfg(windows)]
            vjoy_lib: None,
        };
        s.try_connect(device_id);
        s
    }

    /// Po rekonfiguraci vJoy (např. zapnutí `-e all` Force Feedbacku) čistě uvolní a znovu převezme zařízení
    pub fn reconnect_after_reconfig(&mut self, device_id: u32) -> bool {
        #[cfg(windows)]
        if self.acquired {
            if let Some(ref api) = self.vjoy_lib {
                unsafe {
                    let _ = (api.reset_vjd)(self.device_id);
                    (api.relinquish_vjd)(self.device_id);
                }
            }
            self.acquired = false;
        }
        self.try_connect(device_id)
    }

    #[cfg(windows)]
    unsafe fn reset_neutral_axes_and_povs(api: &VJoyDynamicApi, dev_id: u32) {
        let _ = (api.set_axis)(16384, dev_id, HID_USAGE_X);
        let _ = (api.set_axis)(16384, dev_id, HID_USAGE_Y);
        let _ = (api.set_axis)(1, dev_id, HID_USAGE_Z);
        let _ = (api.set_axis)(16384, dev_id, HID_USAGE_RX);
        let _ = (api.set_axis)(16384, dev_id, HID_USAGE_RY);
        let _ = (api.set_axis)(1, dev_id, HID_USAGE_RZ);
        // Vynulovat případné POV kloboučky na -1 (neutrál), aby nikdy negenerovaly 0° = Šipka nahoru!
        for pov in 1..=4u8 {
            if let Some(set_disc) = api.set_disc_pov {
                let _ = set_disc(-1, dev_id, pov);
            }
            if let Some(set_cont) = api.set_cont_pov {
                let _ = set_cont(u32::MAX, dev_id, pov);
            }
        }
    }

    pub fn try_connect(&mut self, device_id: u32) -> bool {
        let prev_id = self.device_id;
        self.device_id = device_id.max(1);
        #[cfg(windows)]
        {
            if prev_id != self.device_id && self.acquired {
                if let Some(ref api) = self.vjoy_lib {
                    unsafe {
                        let _ = (api.reset_vjd)(prev_id);
                        (api.relinquish_vjd)(prev_id);
                    }
                }
                self.acquired = false;
            }

            if self.vjoy_lib.is_none() {
                let candidates = [
                    r"C:\Program Files\vJoy\x64\vJoyInterface.dll",
                    r"C:\Program Files (x86)\vJoy\x64\vJoyInterface.dll",
                    "vJoyInterface.dll",
                ];
                for path in candidates {
                    if let Ok(lib) = unsafe { libloading::Library::new(path) } {
                        let loaded = unsafe {
                            (|| -> Result<VJoyDynamicApi, libloading::Error> {
                                let vjoy_enabled = *lib.get(b"vJoyEnabled\0")?;
                                let acquire_vjd = *lib.get(b"AcquireVJD\0")?;
                                let relinquish_vjd = *lib.get(b"RelinquishVJD\0")?;
                                let reset_vjd = *lib.get(b"ResetVJD\0")?;
                                let set_axis = *lib.get(b"SetAxis\0")?;
                                let set_btn = *lib.get(b"SetBtn\0")?;
                                let set_disc_pov = lib.get(b"SetDiscPov\0").ok().map(|s| *s);
                                let set_cont_pov = lib.get(b"SetContPov\0").ok().map(|s| *s);

                                let is_device_ffb = lib.get(b"IsDeviceFfb\0").ok().map(|s| *s);
                                let ffb_start = lib.get(b"FfbStart\0").ok().map(|s| *s);
                                let ffb_register_gen_cb =
                                    lib.get(b"FfbRegisterGenCB\0").ok().map(|s| *s);

                                let ffb_helpers = (|| -> Option<VJoyFfbHelperFns> {
                                    Some(VJoyFfbHelperFns {
                                        ffb_h_device_id: *lib.get(b"Ffb_h_DeviceID\0").ok()?,
                                        ffb_h_ebi: *lib.get(b"Ffb_h_EBI\0").ok()?,
                                        ffb_h_eff_new: *lib.get(b"Ffb_h_EffNew\0").ok()?,
                                        ffb_h_eff_report: *lib.get(b"Ffb_h_Eff_Report\0").ok()?,
                                        ffb_h_eff_cond: *lib.get(b"Ffb_h_Eff_Cond\0").ok()?,
                                        ffb_h_eff_period: *lib.get(b"Ffb_h_Eff_Period\0").ok()?,
                                        ffb_h_eff_constant: lib
                                            .get(b"Ffb_h_Eff_Constant\0")
                                            .ok()
                                            .map(|s| *s),
                                        ffb_h_eff_ramp: lib
                                            .get(b"Ffb_h_Eff_Ramp\0")
                                            .ok()
                                            .map(|s| *s),
                                        ffb_h_eff_op: *lib.get(b"Ffb_h_EffOp\0").ok()?,
                                        ffb_h_dev_ctrl: *lib.get(b"Ffb_h_DevCtrl\0").ok()?,
                                        ffb_h_dev_gain: *lib.get(b"Ffb_h_DevGain\0").ok()?,
                                    })
                                })();

                                Ok(VJoyDynamicApi {
                                    _lib: lib,
                                    vjoy_enabled,
                                    acquire_vjd,
                                    relinquish_vjd,
                                    reset_vjd,
                                    set_axis,
                                    set_btn,
                                    set_disc_pov,
                                    set_cont_pov,
                                    is_device_ffb,
                                    ffb_start,
                                    ffb_register_gen_cb,
                                    ffb_helpers,
                                })
                            })()
                        };
                        if let Ok(api) = loaded {
                            self.vjoy_lib = Some(api);
                            break;
                        }
                    }
                }
            }

            if let Some(ref api) = self.vjoy_lib {
                self.driver_installed = true;
                unsafe {
                    if (api.vjoy_enabled)() == 0 {
                        self.acquired = false;
                        self.ffb_supported = false;
                        self.status_text =
                            "vJoy je nainstalován, ale je vypnutý ve vJoyConf.".to_string();
                        return false;
                    }

                    self.ffb_supported = api
                        .is_device_ffb
                        .map(|f| f(self.device_id) != 0)
                        .unwrap_or(false);

                    if !self.acquired {
                        if (api.acquire_vjd)(self.device_id) != 0 {
                            let _ = (api.reset_vjd)(self.device_id);
                            Self::reset_neutral_axes_and_povs(api, self.device_id);
                            self.acquired = true;
                            self.last_buttons_mask = 0;
                        } else {
                            self.status_text = format!(
                                "Nelze převzít vJoy #{} (zkontroluj vJoyConf nebo jiné běžící okno).",
                                self.device_id
                            );
                        }
                    }

                    if self.acquired {
                        if let Some(start_ffb) = api.ffb_start {
                            let _ = start_ffb(self.device_id);
                        }
                        register_vjoy_ffb_helpers(self.device_id, api.ffb_helpers);
                        if !self.ffb_cb_registered {
                            if let Some(reg_cb) = api.ffb_register_gen_cb {
                                reg_cb(vjoy_ffb_gen_callback, core::ptr::null_mut());
                                self.ffb_cb_registered = true;
                            }
                        }
                        self.status_text = if self.ffb_supported {
                            format!(
                                "Aktivní: vJoy Zařízení #{} (DirectInput 16-bit FFB Volant)",
                                self.device_id
                            )
                        } else {
                            format!(
                                "Aktivní: vJoy Zařízení #{} (bez FFB – klikni na Aktivovat FFB)",
                                self.device_id
                            )
                        };
                    }
                }
                return self.acquired;
            } else {
                self.driver_installed = false;
                self.acquired = false;
                self.ffb_supported = false;
                self.status_text =
                    "vJoyInterface.dll nenalezen – nainstaluj ovladač vJoy (Nastavení)."
                        .to_string();
                return false;
            }
        }

        #[cfg(not(windows))]
        {
            let _ = prev_id;
            self.status_text = "Simulovaný výstup vJoy (mimo Windows)".to_string();
            false
        }
    }

    pub fn start_bind_helper(&mut self, target: BindHelperTarget) {
        self.bind_helper = BindHelperStatus {
            active_target: Some(target),
            countdown_sec: 3.5,
            pulse_remaining_sec: 2.0,
        };
    }

    pub fn cancel_bind_helper(&mut self) {
        self.bind_helper = BindHelperStatus::default();
    }

    pub fn bind_helper_status(&self) -> BindHelperStatus {
        self.bind_helper
    }

    pub fn update_and_send(
        &mut self,
        use_godot_sdl_layout: bool,
        normalized_steer: f32,
        input: &DualSenseInputState,
        mapping: &MappingConfig,
        dt: f32,
    ) -> VirtualWheelFrame {
        let mut steer_val = ((normalized_steer.clamp(-1.0, 1.0) * 0.5 + 0.5) * 32767.0 + 1.0)
            .round()
            .clamp(1.0, 32768.0) as i32;
        let mut throttle_val =
            (input.r2.clamp(0.0, 1.0) * 32767.0 + 1.0).round().clamp(1.0, 32768.0) as i32;
        let mut brake_val =
            (input.l2.clamp(0.0, 1.0) * 32767.0 + 1.0).round().clamp(1.0, 32768.0) as i32;

        let mut mask: u32 = 0;
        let mut set_btn_bit = |btn_1based: u32, cond: bool| {
            if cond && (1..=24).contains(&btn_1based) {
                mask |= 1u32 << (btn_1based - 1);
            }
        };

        if !use_godot_sdl_layout {
            // Standardní 16-bit DirectInput závodní volant (ACC, Automobilista 2, F1 25, BeamNG, ETS2, ...):
            // Button 1 = Podřazení, Button 2 = Řazení nahoru
            set_btn_bit(1, input.is_input_active(mapping.shift_down));
            set_btn_bit(2, input.is_input_active(mapping.shift_up));
            set_btn_bit(3, input.square);
            set_btn_bit(4, input.circle);
            set_btn_bit(5, input.triangle);
            set_btn_bit(6, input.l1);
            set_btn_bit(7, input.r1);
            set_btn_bit(8, input.l3);
            set_btn_bit(9, input.r3);
            set_btn_bit(10, input.options);
            set_btn_bit(11, input.create);
            set_btn_bit(
                12,
                input.dpad_up && mapping.shift_down != crate::config::DualSenseInputId::DpadUp,
            );
            set_btn_bit(
                13,
                input.dpad_left
                    && mapping.shift_down != crate::config::DualSenseInputId::DpadLeft,
            );
            set_btn_bit(
                14,
                input.dpad_right
                    && mapping.shift_down != crate::config::DualSenseInputId::DpadRight,
            );
            set_btn_bit(
                15,
                input.cross && mapping.shift_up != crate::config::DualSenseInputId::Cross,
            );
            set_btn_bit(
                16,
                input.dpad_down
                    && mapping.shift_down != crate::config::DualSenseInputId::DpadDown,
            );

            if mapping.touchpad_button_box_enabled {
                if let Some(quad) = input.touchpad_quadrant(mapping.touchpad_require_click) {
                    set_btn_bit(17 + quad as u32, true);
                }
            }
        } else {
            // Tlačítkové mapování pro Godot 4 (Quickdrive) + SDL GameControllerDB `vJoy Device` (b0..b16):
            set_btn_bit(1, input.cross); // b0 = A (potvrdit v menu)
            set_btn_bit(2, input.circle); // b1 = B (zpět v menu)
            set_btn_bit(3, input.square); // b2 = X
            set_btn_bit(4, input.triangle); // b3 = Y (rychlý restart v Quickdrive)
            set_btn_bit(5, input.options); // b4 = Start (menu / pauza)
            set_btn_bit(6, input.dpad_up); // b5 = D-Pad Up
            set_btn_bit(7, input.dpad_down); // b6 = D-Pad Down
            set_btn_bit(8, input.dpad_left); // b7 = D-Pad Left
            set_btn_bit(9, input.dpad_right); // b8 = D-Pad Right
            set_btn_bit(10, input.l1); // b9 = Left Shoulder (podřazení)
            set_btn_bit(11, input.r1); // b10 = Right Shoulder (řazení nahoru)
            set_btn_bit(12, input.l2 > 0.08); // b11 = záložní Left Trigger (Brzda bez SDL override)
            set_btn_bit(13, input.r2 > 0.08); // b12 = záložní Right Trigger (Plyn bez SDL override)
            set_btn_bit(14, input.l3); // b13 = L3
            set_btn_bit(15, input.r3); // b14 = R3
            set_btn_bit(16, input.create); // b15 = Back / Select

            if mapping.touchpad_button_box_enabled {
                if let Some(quad) = input.touchpad_quadrant(mapping.touchpad_require_click) {
                    set_btn_bit(18 + quad as u32, true);
                }
            }
        }

        // Sjednocené osy pro VŠECHNY hry i plochu:
        // Y, Rx, Ry jsou VŽDY zamknuté na středu 16384 (0.0), takže žádné menu (AMS2, ACC, Quickdrive, F1) nikdy neskroluje!
        let hw_y = 16384;
        let mut hw_z = brake_val;
        let hw_rx = 16384;
        let hw_ry = 16384;
        let mut hw_rz = throttle_val;

        // Pokud je aktivní záložní režim Myš + Klávesnice, držíme celý vJoy v neutrálu proti dvojímu řízení
        if mapping.output_mode == OutputBackendMode::MouseKeyboard
            && self.bind_helper.active_target.is_none()
        {
            steer_val = 16384;
            throttle_val = 1;
            brake_val = 1;
            hw_z = 1;
            hw_rz = 1;
            mask = 0;
        }

        // Axis Bind Helper – během aktivního bindování zmrazí vše ostatní a čistě pohne jen vybranou osou/tlačítkem
        if let Some(target) = self.bind_helper.active_target {
            if self.bind_helper.countdown_sec > 0.0 {
                self.bind_helper.countdown_sec = (self.bind_helper.countdown_sec - dt).max(0.0);
                steer_val = 16384;
                throttle_val = 1;
                brake_val = 1;
                hw_z = 1;
                hw_rz = 1;
                mask = 0;
            } else if self.bind_helper.pulse_remaining_sec > 0.0 {
                self.bind_helper.pulse_remaining_sec =
                    (self.bind_helper.pulse_remaining_sec - dt).max(0.0);
                let progress = 1.0 - (self.bind_helper.pulse_remaining_sec / 2.0);
                let wave = (progress * std::f32::consts::PI).sin();

                steer_val = 16384;
                throttle_val = 1;
                brake_val = 1;
                hw_z = 1;
                hw_rz = 1;
                mask = 0;

                match target {
                    BindHelperTarget::SteeringAxis => {
                        steer_val = (16384.0 + wave * 16300.0).round().clamp(1.0, 32768.0) as i32;
                    }
                    BindHelperTarget::SteerLeftAxis => {
                        steer_val = (16384.0 - wave * 16383.0).round().clamp(1.0, 32768.0) as i32;
                    }
                    BindHelperTarget::SteerRightAxis => {
                        steer_val = (16384.0 + wave * 16383.0).round().clamp(1.0, 32768.0) as i32;
                    }
                    BindHelperTarget::ThrottleAxis => {
                        throttle_val = (1.0 + wave * 32767.0).round().clamp(1.0, 32768.0) as i32;
                        hw_rz = throttle_val;
                    }
                    BindHelperTarget::BrakeAxis => {
                        brake_val = (1.0 + wave * 32767.0).round().clamp(1.0, 32768.0) as i32;
                        hw_z = brake_val;
                    }
                    BindHelperTarget::ShiftDownBtn => mask = 1 << 0,
                    BindHelperTarget::ShiftUpBtn => mask = 1 << 1,
                    BindHelperTarget::TouchpadTopLeft => mask = 1 << 16,
                    BindHelperTarget::TouchpadTopRight => mask = 1 << 17,
                    BindHelperTarget::TouchpadBottomLeft => mask = 1 << 18,
                    BindHelperTarget::TouchpadBottomRight => mask = 1 << 19,
                }
            } else {
                self.bind_helper.active_target = None;
            }
        }

        #[cfg(windows)]
        if self.acquired {
            if let Some(ref api) = self.vjoy_lib {
                unsafe {
                    let _ = (api.set_axis)(steer_val, self.device_id, HID_USAGE_X);
                    let _ = (api.set_axis)(hw_y, self.device_id, HID_USAGE_Y);
                    let _ = (api.set_axis)(hw_z, self.device_id, HID_USAGE_Z);
                    let _ = (api.set_axis)(hw_rx, self.device_id, HID_USAGE_RX);
                    let _ = (api.set_axis)(hw_ry, self.device_id, HID_USAGE_RY);
                    let _ = (api.set_axis)(hw_rz, self.device_id, HID_USAGE_RZ);

                    let diff = mask ^ self.last_buttons_mask;
                    if diff != 0 {
                        for btn_idx in 0..24u8 {
                            if (diff & (1u32 << btn_idx)) != 0 {
                                let pressed = i32::from((mask & (1u32 << btn_idx)) != 0);
                                let _ = (api.set_btn)(pressed, self.device_id, btn_idx + 1);
                            }
                        }
                        self.last_buttons_mask = mask;
                    }
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (
                HID_USAGE_X,
                HID_USAGE_Y,
                HID_USAGE_Z,
                HID_USAGE_RX,
                HID_USAGE_RY,
                HID_USAGE_RZ,
                hw_rx,
                hw_ry,
            );
            self.last_buttons_mask = mask;
        }

        VirtualWheelFrame {
            axis_x_steer: steer_val,
            axis_y_throttle: throttle_val,
            axis_rz_brake: brake_val,
            hw_axis_y: hw_y,
            hw_axis_z: hw_z,
            hw_axis_rz: hw_rz,
            buttons_mask: mask,
        }
    }
}

#[cfg(windows)]
impl Drop for VirtualWheelBackend {
    fn drop(&mut self) {
        register_vjoy_ffb_helpers(self.device_id, None);
        if self.acquired {
            if let Some(ref api) = self.vjoy_lib {
                unsafe {
                    let _ = (api.reset_vjd)(self.device_id);
                    Self::reset_neutral_axes_and_povs(api, self.device_id);
                    (api.relinquish_vjd)(self.device_id);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unified_zero_scroll_axes_across_all_games() {
        let mut vw = VirtualWheelBackend::new(1);
        let mapping = MappingConfig::default();

        // 1. V klidu (R2 = 0, L2 = 0): Osa Y MUSÍ být 16384 (0.0) jak v Quickdrive, tak v ACC / Automobilista 2!
        let idle_ds = DualSenseInputState {
            connected: true,
            ..Default::default()
        };
        let qd_idle = vw.update_and_send(true, 0.0, &idle_ds, &mapping, 0.004);
        assert_eq!(qd_idle.hw_axis_y, 16384);
        assert_eq!(qd_idle.hw_axis_z, 1);
        assert_eq!(qd_idle.hw_axis_rz, 1);

        let sim_idle = vw.update_and_send(false, 0.0, &idle_ds, &mapping, 0.004);
        assert_eq!(
            sim_idle.hw_axis_y, 16384,
            "Osa Y musí být 16384 i v ACC a Automobilista 2, aby menu nikdy neskrolovalo!"
        );
        assert_eq!(sim_idle.hw_axis_z, 1);
        assert_eq!(sim_idle.hw_axis_rz, 1);

        // 2. Plný plyn (R2 = 1.0) a poloviční brzda (L2 = 0.5): Rz = Plyn (32768), Z = Brzda (~16385), Y = 16384
        let drive_ds = DualSenseInputState {
            connected: true,
            r2: 1.0,
            l2: 0.5,
            ..Default::default()
        };
        for godot_mode in [true, false] {
            let f = vw.update_and_send(godot_mode, 0.0, &drive_ds, &mapping, 0.004);
            assert_eq!(f.hw_axis_y, 16384);
            assert_eq!(f.hw_axis_rz, 32768);
            assert!((f.hw_axis_z - 16385).abs() <= 2);
        }
    }
}
