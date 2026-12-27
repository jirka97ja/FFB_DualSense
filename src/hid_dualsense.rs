use crate::config::DualSenseInputId;
use hidapi::{HidApi, HidDevice};

pub const DS_VENDOR_ID: u16 = 0x054C;
pub const DS_PRODUCT_ID: u16 = 0x0CE6;
pub const DS_EDGE_PRODUCT_ID: u16 = 0x0DF2;

pub const DS_INPUT_REPORT_USB: u8 = 0x01;
pub const DS_INPUT_REPORT_USB_SIZE: usize = 64;
pub const DS_OUTPUT_REPORT_USB: u8 = 0x02;
pub const DS_OUTPUT_REPORT_USB_SIZE: usize = 63;
pub const DS_FEATURE_REPORT_CALIBRATION: u8 = 0x05;
pub const DS_FEATURE_REPORT_CALIBRATION_SIZE: usize = 41;

pub const TRIGGER_MODE_OFF: u8 = 0x05;
pub const TRIGGER_MODE_FEEDBACK_10ZONE: u8 = 0x21;
pub const TRIGGER_MODE_VIBRATION_10ZONE: u8 = 0x26;

// Valid flags (Sony DualSense USB Output Report 0x02)
const VALID_FLAG0_COMPATIBLE_VIBRATION: u8 = 1 << 0;
const VALID_FLAG0_HAPTICS_SELECT: u8 = 1 << 1;
const VALID_FLAG0_RIGHT_TRIGGER_ENABLE: u8 = 1 << 2;
const VALID_FLAG0_LEFT_TRIGGER_ENABLE: u8 = 1 << 3;

const VALID_FLAG1_MIC_MUTE_LED_ENABLE: u8 = 1 << 0;
const VALID_FLAG1_LIGHTBAR_ENABLE: u8 = 1 << 2;
const VALID_FLAG1_RELEASE_LEDS: u8 = 1 << 3;
const VALID_FLAG1_PLAYER_LEDS_ENABLE: u8 = 1 << 4;

const VALID_FLAG2_LIGHTBAR_SETUP_ENABLE: u8 = 1 << 1;
const VALID_FLAG2_COMPATIBLE_VIBRATION2: u8 = 1 << 2;

const LIGHTBAR_SETUP_LIGHT_OUT: u8 = 1 << 1;
const PLAYER_LEDS_INSTANT_FADE_BYPASS: u8 = 1 << 5;

#[derive(Debug, Clone, Copy, Default)]
pub struct TouchFinger {
    pub active: bool,
    pub id: u8,
    pub x: u16, // 0..1919
    pub y: u16, // 0..1079
}

#[derive(Debug, Clone, Copy)]
pub struct ImuCalibration {
    pub gyro_bias: [f32; 3],
    pub gyro_scale_dps: [f32; 3], // násobitel z raw do deg/s
    pub accel_scale_g: f32,
}

impl Default for ImuCalibration {
    fn default() -> Self {
        // Nominální citlivost BMI055/BMI323 v DualSense: ±2000 deg/s -> 16.384 LSB/(deg/s), ±4g -> 8192 LSB/g
        let s = 1.0 / 16.384;
        Self {
            gyro_bias: [0.0; 3],
            gyro_scale_dps: [s, s, s],
            accel_scale_g: 1.0 / 8192.0,
        }
    }
}

impl ImuCalibration {
    pub fn from_feature_report_05(buf: &[u8]) -> Option<Self> {
        if buf.len() < DS_FEATURE_REPORT_CALIBRATION_SIZE || buf[0] != DS_FEATURE_REPORT_CALIBRATION
        {
            return None;
        }
        let i16_at = |idx: usize| i16::from_le_bytes([buf[idx], buf[idx + 1]]) as f32;
        let pitch_bias = i16_at(1);
        let yaw_bias = i16_at(3);
        let roll_bias = i16_at(5);

        let pitch_plus = i16_at(7);
        let pitch_minus = i16_at(9);
        let yaw_plus = i16_at(11);
        let yaw_minus = i16_at(13);
        let roll_plus = i16_at(15);
        let roll_minus = i16_at(17);

        let speed_plus = i16_at(19);
        let speed_minus = i16_at(21);
        let speed_2x = speed_plus + speed_minus;

        let d_pitch = (pitch_plus - pitch_minus).abs();
        let d_yaw = (yaw_plus - yaw_minus).abs();
        let d_roll = (roll_plus - roll_minus).abs();

        if speed_2x < 100.0 || d_pitch < 1000.0 || d_yaw < 1000.0 || d_roll < 1000.0 {
            return None;
        }

        Some(Self {
            gyro_bias: [pitch_bias, yaw_bias, roll_bias],
            gyro_scale_dps: [speed_2x / d_pitch, speed_2x / d_yaw, speed_2x / d_roll],
            accel_scale_g: 1.0 / 8192.0,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DualSenseInputState {
    pub connected: bool,
    pub is_edge: bool,
    pub lx: f32, // -1.0 ..= 1.0
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
    pub l2: f32, // 0.0 ..= 1.0 (Brzda)
    pub r2: f32, // 0.0 ..= 1.0 (Plyn)

    // Tlačítka
    pub dpad_up: bool,
    pub dpad_down: bool,
    pub dpad_left: bool,
    pub dpad_right: bool,
    pub square: bool,
    pub cross: bool,
    pub circle: bool,
    pub triangle: bool,
    pub l1: bool,
    pub r1: bool,
    pub l3: bool,
    pub r3: bool,
    pub create: bool,
    pub options: bool,
    pub ps: bool,
    pub touchpad_click: bool,
    pub mic_mute: bool,

    // Senzory v kalibrovaných jednotkách
    pub gyro_dps: [f32; 3], // [pitch_x, yaw_y, roll_z] ve stupních/s
    pub accel_g: [f32; 3],  // [ax, ay, az] v násobcích g
    pub sensor_timestamp_us: u64,

    // Touchpad (až 2 prsty)
    pub touch: [TouchFinger; 2],

    // Baterie
    pub battery_pct: u8,
    pub battery_charging: bool,
}

impl Default for DualSenseInputState {
    fn default() -> Self {
        Self {
            connected: false,
            is_edge: false,
            lx: 0.0,
            ly: 0.0,
            rx: 0.0,
            ry: 0.0,
            l2: 0.0,
            r2: 0.0,
            dpad_up: false,
            dpad_down: false,
            dpad_left: false,
            dpad_right: false,
            square: false,
            cross: false,
            circle: false,
            triangle: false,
            l1: false,
            r1: false,
            l3: false,
            r3: false,
            create: false,
            options: false,
            ps: false,
            touchpad_click: false,
            mic_mute: false,
            gyro_dps: [0.0; 3],
            accel_g: [0.0, 1.0, 0.0],
            sensor_timestamp_us: 0,
            touch: [TouchFinger::default(); 2],
            battery_pct: 100,
            battery_charging: false,
        }
    }
}

impl DualSenseInputState {
    /// Vyhodnotí, zda je daný virtuální/fyzický vstup ze Steam-stylu selektoru právě aktivní
    pub fn is_input_active(&self, id: DualSenseInputId) -> bool {
        let primary_touch = self.touch[0];
        let tx = primary_touch.x;
        let touching = primary_touch.active;

        match id {
            DualSenseInputId::L2Full => self.l2 >= 0.85,
            DualSenseInputId::L2Soft => self.l2 >= 0.15,
            DualSenseInputId::L1 => self.l1,
            DualSenseInputId::DpadUp => self.dpad_up,
            DualSenseInputId::DpadDown => self.dpad_down,
            DualSenseInputId::DpadLeft => self.dpad_left,
            DualSenseInputId::DpadRight => self.dpad_right,
            DualSenseInputId::LeftStickMove => self.lx.hypot(self.ly) > 0.35,
            DualSenseInputId::L3 => self.l3,
            DualSenseInputId::TouchLeftTouch => touching && tx < 640,
            DualSenseInputId::TouchCenterTouch => touching && (640..1280).contains(&tx),
            DualSenseInputId::TouchRightTouch => touching && tx >= 1280,
            DualSenseInputId::TouchLeftClick => self.touchpad_click && touching && tx < 640,
            DualSenseInputId::TouchCenterClick => {
                self.touchpad_click && (!touching || (640..1280).contains(&tx))
            }
            DualSenseInputId::TouchRightClick => self.touchpad_click && touching && tx >= 1280,
            DualSenseInputId::Create => self.create,
            DualSenseInputId::Options => self.options,
            DualSenseInputId::PsButton => self.ps,
            DualSenseInputId::MicMute => self.mic_mute,
            DualSenseInputId::R2Full => self.r2 >= 0.85,
            DualSenseInputId::R2Soft => self.r2 >= 0.15,
            DualSenseInputId::R1 => self.r1,
            DualSenseInputId::Triangle => self.triangle,
            DualSenseInputId::Square => self.square,
            DualSenseInputId::Circle => self.circle,
            DualSenseInputId::Cross => self.cross,
            DualSenseInputId::RightStickMove => self.rx.hypot(self.ry) > 0.35,
            DualSenseInputId::R3 => self.r3,
        }
    }

    /// 4-zónový Touchpad Button Box (Levý horní, Pravý horní, Levý dolní, Pravý dolní)
    pub fn touchpad_quadrant(&self, require_click: bool) -> Option<usize> {
        let f = self.touch[0];
        if !f.active {
            return None;
        }
        if require_click && !self.touchpad_click {
            return None;
        }
        let right = usize::from(f.x >= 960);
        let bottom = usize::from(f.y >= 540);
        Some(bottom * 2 + right) // 0 = TL, 1 = TR, 2 = BL, 3 = BR
    }
}

/// Hardwarový efekt pro jeden adaptivní trigger (11 bajtů: 1 bajt mode + 10 bajtů parametrů)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerHardwareCommand {
    /// Volný chod (0 % odpor, bezpečný parkovací režim 0x05)
    Off,
    /// 10-zónová křivka odporu (každá zóna 0..=8, kde 0 = vypnuto v dané zóně)
    Feedback10Zone([u8; 10]),
    /// Vysokofrekvenční pulzní vibrace (pro ABS kopání na L2 a prokluz kol / TC na R2)
    Vibration10Zone { amplitudes: [u8; 10], frequency_hz: u8 },
}

impl Default for TriggerHardwareCommand {
    fn default() -> Self {
        Self::Off
    }
}

impl TriggerHardwareCommand {
    pub fn encode_11_bytes(&self) -> [u8; 11] {
        let mut out = [0u8; 11];
        match *self {
            Self::Off => {
                out[0] = TRIGGER_MODE_OFF;
            }
            Self::Feedback10Zone(strengths) => {
                if strengths.iter().all(|&s| s == 0) {
                    out[0] = TRIGGER_MODE_OFF;
                    return out;
                }
                let mut active_zones: u16 = 0;
                let mut force_zones: u32 = 0;
                for (i, &s) in strengths.iter().enumerate() {
                    let clamped = s.min(8);
                    if clamped > 0 {
                        let val = u32::from((clamped - 1) & 0x07);
                        force_zones |= val << (3 * i);
                        active_zones |= 1u16 << i;
                    }
                }
                out[0] = TRIGGER_MODE_FEEDBACK_10ZONE;
                out[1] = (active_zones & 0xFF) as u8;
                out[2] = ((active_zones >> 8) & 0xFF) as u8;
                out[3] = (force_zones & 0xFF) as u8;
                out[4] = ((force_zones >> 8) & 0xFF) as u8;
                out[5] = ((force_zones >> 16) & 0xFF) as u8;
                out[6] = ((force_zones >> 24) & 0xFF) as u8;
            }
            Self::Vibration10Zone {
                amplitudes,
                frequency_hz,
            } => {
                if frequency_hz == 0 || amplitudes.iter().all(|&a| a == 0) {
                    out[0] = TRIGGER_MODE_OFF;
                    return out;
                }
                let mut active_zones: u16 = 0;
                let mut amp_zones: u32 = 0;
                for (i, &a) in amplitudes.iter().enumerate() {
                    let clamped = a.min(8);
                    if clamped > 0 {
                        let val = u32::from((clamped - 1) & 0x07);
                        amp_zones |= val << (3 * i);
                        active_zones |= 1u16 << i;
                    }
                }
                out[0] = TRIGGER_MODE_VIBRATION_10ZONE;
                out[1] = (active_zones & 0xFF) as u8;
                out[2] = ((active_zones >> 8) & 0xFF) as u8;
                out[3] = (amp_zones & 0xFF) as u8;
                out[4] = ((amp_zones >> 8) & 0xFF) as u8;
                out[5] = ((amp_zones >> 16) & 0xFF) as u8;
                out[6] = ((amp_zones >> 24) & 0xFF) as u8;
                out[9] = frequency_hz;
            }
        }
        out
    }
}

/// Kompletní výstupní rámec do DualSense (uchovává ucelený stav, aby aktualizace LED nevynulovala triggery)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DualSenseOutputFrame {
    pub rumble_left_heavy: u8,
    pub rumble_right_light: u8,
    pub left_trigger_l2: TriggerHardwareCommand,
    pub right_trigger_r2: TriggerHardwareCommand,
    pub rgb: [u8; 3],
    /// 5 bílých LED pod touchpadem (bit 0 = úplně vlevo .. bit 4 = úplně vpravo)
    pub player_leds_mask_5bit: u8,
    /// Oranžová LED v tlačítku Mute (0 = vypnuto, 1 = svítí, 2 = pulzuje)
    pub mute_led_mode: u8,
}

impl Default for DualSenseOutputFrame {
    fn default() -> Self {
        Self {
            rumble_left_heavy: 0,
            rumble_right_light: 0,
            left_trigger_l2: TriggerHardwareCommand::Off,
            right_trigger_r2: TriggerHardwareCommand::Off,
            rgb: [0, 140, 255],
            player_leds_mask_5bit: 0,
            mute_led_mode: 0,
        }
    }
}

impl DualSenseOutputFrame {
    /// Sestaví 63-bajtový USB HID Output Report 0x02 pro DualSense
    pub fn build_usb_report(&self, initialize_lightbar_setup: bool) -> [u8; DS_OUTPUT_REPORT_USB_SIZE] {
        let mut buf = [0u8; DS_OUTPUT_REPORT_USB_SIZE];
        buf[0] = DS_OUTPUT_REPORT_USB;

        // common začíná na buf[1]
        buf[1] = VALID_FLAG0_COMPATIBLE_VIBRATION
            | VALID_FLAG0_HAPTICS_SELECT
            | VALID_FLAG0_RIGHT_TRIGGER_ENABLE
            | VALID_FLAG0_LEFT_TRIGGER_ENABLE;

        buf[2] = VALID_FLAG1_MIC_MUTE_LED_ENABLE
            | VALID_FLAG1_LIGHTBAR_ENABLE
            | VALID_FLAG1_PLAYER_LEDS_ENABLE;

        buf[3] = self.rumble_right_light;
        buf[4] = self.rumble_left_heavy;
        buf[9] = self.mute_led_mode.min(2);

        // R2 trigger: common[10..=20] -> buf[11..=21]
        let r2_bytes = self.right_trigger_r2.encode_11_bytes();
        buf[11..22].copy_from_slice(&r2_bytes);

        // L2 trigger: common[21..=31] -> buf[22..=32]
        let l2_bytes = self.left_trigger_l2.encode_11_bytes();
        buf[22..33].copy_from_slice(&l2_bytes);

        // valid_flag2: common[38] -> buf[39]
        buf[39] = VALID_FLAG2_COMPATIBLE_VIBRATION2
            | if initialize_lightbar_setup {
                VALID_FLAG2_LIGHTBAR_SETUP_ENABLE
            } else {
                0
            };

        if initialize_lightbar_setup {
            // lightbar_setup: common[41] -> buf[42]
            buf[42] = LIGHTBAR_SETUP_LIGHT_OUT;
        }

        // player_leds: common[43] -> buf[44] (bit 5 = okamžitá odezva bez zpožděného stmívání!)
        buf[44] = (self.player_leds_mask_5bit & 0x1F) | PLAYER_LEDS_INSTANT_FADE_BYPASS;

        // RGB lightbar: common[44..=46] -> buf[45..=47]
        buf[45] = self.rgb[0];
        buf[46] = self.rgb[1];
        buf[47] = self.rgb[2];

        buf
    }

    /// Bezpečnostní nulovací paket (uvolní triggery, vypne vibrace a vrátí kontrolu nad LED)
    pub fn build_safe_zero_usb_report() -> [u8; DS_OUTPUT_REPORT_USB_SIZE] {
        let mut buf = [0u8; DS_OUTPUT_REPORT_USB_SIZE];
        buf[0] = DS_OUTPUT_REPORT_USB;
        buf[1] = VALID_FLAG0_COMPATIBLE_VIBRATION
            | VALID_FLAG0_HAPTICS_SELECT
            | VALID_FLAG0_RIGHT_TRIGGER_ENABLE
            | VALID_FLAG0_LEFT_TRIGGER_ENABLE;
        buf[2] = VALID_FLAG1_MIC_MUTE_LED_ENABLE
            | VALID_FLAG1_RELEASE_LEDS
            | VALID_FLAG1_PLAYER_LEDS_ENABLE;
        buf[3] = 0;
        buf[4] = 0;
        buf[9] = 0;
        buf[11] = TRIGGER_MODE_OFF;
        buf[22] = TRIGGER_MODE_OFF;
        buf[39] = VALID_FLAG2_COMPATIBLE_VIBRATION2;
        buf[44] = PLAYER_LEDS_INSTANT_FADE_BYPASS;
        buf
    }
}

/// Zpracuje 64-bajtový USB Input Report 0x01 z DualSense
pub fn parse_usb_input_report(
    data: &[u8],
    calib: &ImuCalibration,
    is_edge: bool,
) -> Option<DualSenseInputState> {
    if data.len() < DS_INPUT_REPORT_USB_SIZE || data[0] != DS_INPUT_REPORT_USB {
        return None;
    }
    let p = &data[1..]; // dualsense_input_report payload

    let norm_stick = |v: u8| ((f32::from(v) - 127.5) / 127.5).clamp(-1.0, 1.0);
    let lx = norm_stick(p[0]);
    let ly = norm_stick(p[1]);
    let rx = norm_stick(p[2]);
    let ry = norm_stick(p[3]);
    let l2 = (f32::from(p[4]) / 255.0).clamp(0.0, 1.0);
    let r2 = (f32::from(p[5]) / 255.0).clamp(0.0, 1.0);

    let b0 = p[7];
    let hat = b0 & 0x0F;
    let dpad_up = matches!(hat, 0 | 1 | 7);
    let dpad_right = matches!(hat, 1 | 2 | 3);
    let dpad_down = matches!(hat, 3 | 4 | 5);
    let dpad_left = matches!(hat, 5 | 6 | 7);

    let square = (b0 & 0x10) != 0;
    let cross = (b0 & 0x20) != 0;
    let circle = (b0 & 0x40) != 0;
    let triangle = (b0 & 0x80) != 0;

    let b1 = p[8];
    let l1 = (b1 & 0x01) != 0;
    let r1 = (b1 & 0x02) != 0;
    let create = (b1 & 0x10) != 0;
    let options = (b1 & 0x20) != 0;
    let l3 = (b1 & 0x40) != 0;
    let r3 = (b1 & 0x80) != 0;

    let b2 = p[9];
    let ps = (b2 & 0x01) != 0;
    let touchpad_click = (b2 & 0x02) != 0;
    let mic_mute = (b2 & 0x04) != 0;

    let raw_gx = i16::from_le_bytes([p[15], p[16]]) as f32;
    let raw_gy = i16::from_le_bytes([p[17], p[18]]) as f32;
    let raw_gz = i16::from_le_bytes([p[19], p[20]]) as f32;

    let raw_ax = i16::from_le_bytes([p[21], p[22]]) as f32;
    let raw_ay = i16::from_le_bytes([p[23], p[24]]) as f32;
    let raw_az = i16::from_le_bytes([p[25], p[26]]) as f32;

    let raw_ts = u32::from_le_bytes([p[27], p[28], p[29], p[30]]);
    // Interní hodiny DualSense tikají po 1/3 mikrosekundy (3 MHz)
    let sensor_timestamp_us = u64::from(raw_ts) / 3;

    let gyro_dps = [
        (raw_gx - calib.gyro_bias[0]) * calib.gyro_scale_dps[0],
        (raw_gy - calib.gyro_bias[1]) * calib.gyro_scale_dps[1],
        (raw_gz - calib.gyro_bias[2]) * calib.gyro_scale_dps[2],
    ];
    let accel_g = [
        raw_ax * calib.accel_scale_g,
        raw_ay * calib.accel_scale_g,
        raw_az * calib.accel_scale_g,
    ];

    let parse_touch = |tp: &[u8]| -> TouchFinger {
        let active = (tp[0] & 0x80) == 0;
        let id = tp[0] & 0x7F;
        let x = u16::from(tp[1]) | (u16::from(tp[2] & 0x0F) << 8);
        let y = (u16::from(tp[2] >> 4) & 0x0F) | (u16::from(tp[3]) << 4);
        TouchFinger { active, id, x, y }
    };
    let touch = [parse_touch(&p[32..36]), parse_touch(&p[36..40])];

    let status = p[52];
    let bat_raw = status & 0x0F;
    let charging_state = (status >> 4) & 0x0F;
    let battery_pct = if charging_state == 0x02 {
        100
    } else {
        (bat_raw.saturating_mul(10).saturating_add(5)).min(100)
    };
    let battery_charging = matches!(charging_state, 0x01 | 0x02);

    Some(DualSenseInputState {
        connected: true,
        is_edge,
        lx,
        ly,
        rx,
        ry,
        l2,
        r2,
        dpad_up,
        dpad_down,
        dpad_left,
        dpad_right,
        square,
        cross,
        circle,
        triangle,
        l1,
        r1,
        l3,
        r3,
        create,
        options,
        ps,
        touchpad_click,
        mic_mute,
        gyro_dps,
        accel_g,
        sensor_timestamp_us,
        touch,
        battery_pct,
        battery_charging,
    })
}

/// Správce USB HID spojení s fyzickým DualSense (včetně automatického zotavení a Safe-Exit Drop pojistky)
pub struct DualSenseUsbManager {
    api: Option<HidApi>,
    device: Option<HidDevice>,
    calib: ImuCalibration,
    is_edge: bool,
    pub device_path: Option<String>,
    last_sent_frame: Option<DualSenseOutputFrame>,
    last_trigger_write: std::time::Instant,
    needs_lightbar_init: bool,
}

impl DualSenseUsbManager {
    pub fn new() -> Self {
        let api = HidApi::new().ok();
        Self {
            api,
            device: None,
            calib: ImuCalibration::default(),
            is_edge: false,
            device_path: None,
            last_sent_frame: None,
            last_trigger_write: std::time::Instant::now(),
            needs_lightbar_init: true,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.device.is_some()
    }

    pub fn disconnect(&mut self) {
        self.device = None;
        self.last_sent_frame = None;
    }

    /// Pokusí se najít a otevřít DualSense přes USB
    pub fn try_connect(&mut self) -> bool {
        if self.device.is_some() {
            return true;
        }
        if self.api.is_none() {
            self.api = HidApi::new().ok();
        }
        let Some(api) = self.api.as_mut() else {
            return false;
        };
        let _ = api.refresh_devices();

        let found = api.device_list().find(|info| {
            info.vendor_id() == DS_VENDOR_ID
                && (info.product_id() == DS_PRODUCT_ID || info.product_id() == DS_EDGE_PRODUCT_ID)
                && info.interface_number() != -1 // USB rozhraní
        });

        let Some(info) = found else {
            return false;
        };

        let is_edge = info.product_id() == DS_EDGE_PRODUCT_ID;
        let path_cstr = info.path().to_owned();
        let path_str = info.path().to_string_lossy().into_owned();

        if let Ok(dev) = api.open_path(&path_cstr) {
            let _ = dev.set_blocking_mode(false);

            // Pokus o přečtení tovární kalibrace gyra (Feature Report 0x05)
            let mut cal_buf = [0u8; DS_FEATURE_REPORT_CALIBRATION_SIZE];
            cal_buf[0] = DS_FEATURE_REPORT_CALIBRATION;
            if let Ok(len) = dev.get_feature_report(&mut cal_buf) {
                if let Some(cal) = ImuCalibration::from_feature_report_05(&cal_buf[..len]) {
                    self.calib = cal;
                }
            }

            self.device = Some(dev);
            self.is_edge = is_edge;
            self.device_path = Some(path_str);
            self.last_sent_frame = None;
            self.needs_lightbar_init = true;
            return true;
        }
        false
    }

    /// Přečte nejnovější dostupný USB paket (vyprázdní frontu, aby byla nulová latence)
    pub fn poll_latest_input(&mut self) -> Option<DualSenseInputState> {
        let dev = self.device.as_ref()?;
        let mut buf = [0u8; 78];
        let mut latest_valid: Option<[u8; DS_INPUT_REPORT_USB_SIZE]> = None;

        loop {
            match dev.read(&mut buf) {
                Ok(n) if n >= DS_INPUT_REPORT_USB_SIZE && buf[0] == DS_INPUT_REPORT_USB => {
                    let mut arr = [0u8; DS_INPUT_REPORT_USB_SIZE];
                    arr.copy_from_slice(&buf[..DS_INPUT_REPORT_USB_SIZE]);
                    latest_valid = Some(arr);
                }
                Ok(0) => break,
                Ok(_) => break,
                Err(_) => {
                    // Odpojení kabelu -> bezpečně uzavřít a čekat na opětovné připojení
                    self.device = None;
                    self.device_path = None;
                    return None;
                }
            }
        }

        latest_valid.and_then(|raw| parse_usb_input_report(&raw, &self.calib, self.is_edge))
    }

    /// Odešle výstupní HID paket s chytrým rate-limiterem (šetří kontrolér ovladače)
    pub fn send_output(&mut self, frame: &DualSenseOutputFrame) {
        let Some(dev) = self.device.as_ref() else {
            return;
        };

        let now = std::time::Instant::now();
        let changed = self.last_sent_frame.as_ref() != Some(frame);
        // Neposíláme duplicitní pakety a limitujeme zápis na max ~100 Hz (10 ms)
        if !changed && !self.needs_lightbar_init {
            return;
        }
        if now.duration_since(self.last_trigger_write).as_millis() < 10 && !self.needs_lightbar_init
        {
            return;
        }

        let report = frame.build_usb_report(self.needs_lightbar_init);
        if dev.write(&report).is_ok() {
            self.needs_lightbar_init = false;
            self.last_sent_frame = Some(*frame);
            self.last_trigger_write = now;
        } else {
            self.device = None;
            self.device_path = None;
        }
    }

    /// Okamžité nouzové uvolnění všech motorů a triggerů (Safe-Exit / Emergency STOP)
    pub fn send_emergency_zero(&mut self) {
        if let Some(dev) = self.device.as_ref() {
            let zero = DualSenseOutputFrame::build_safe_zero_usb_report();
            let _ = dev.write(&zero);
            self.last_sent_frame = None;
        }
    }
}

impl Drop for DualSenseUsbManager {
    fn drop(&mut self) {
        self.send_emergency_zero();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_10_zone_feedback_packing() {
        let cmd = TriggerHardwareCommand::Feedback10Zone([0, 2, 4, 6, 8, 8, 8, 8, 8, 0]);
        let bytes = cmd.encode_11_bytes();
        assert_eq!(bytes[0], TRIGGER_MODE_FEEDBACK_10ZONE);
        // Zóna 0 a 9 jsou vypnuté (0), zóny 1..=8 aktivní -> maska 0b01_1111_1110 = 0x01FE
        let active_mask = u16::from_le_bytes([bytes[1], bytes[2]]);
        assert_eq!(active_mask, 0x01FE);
    }

    #[test]
    fn test_vibration_abs_packing() {
        let cmd = TriggerHardwareCommand::Vibration10Zone {
            amplitudes: [0, 6, 6, 6, 6, 6, 6, 6, 6, 0],
            frequency_hz: 38,
        };
        let bytes = cmd.encode_11_bytes();
        assert_eq!(bytes[0], TRIGGER_MODE_VIBRATION_10ZONE);
        assert_eq!(bytes[9], 38);
    }

    #[test]
    fn test_safe_zero_report_releases_triggers_and_motors() {
        let rep = DualSenseOutputFrame::build_safe_zero_usb_report();
        assert_eq!(rep[0], DS_OUTPUT_REPORT_USB);
        assert_eq!(rep[3], 0);
        assert_eq!(rep[4], 0);
        assert_eq!(rep[11], TRIGGER_MODE_OFF);
        assert_eq!(rep[22], TRIGGER_MODE_OFF);
    }
}
