use crate::config::MappingConfig;
use crate::hid_dualsense::DualSenseInputState;

// Hardwarové PS/2 / DirectInput Set-1 scancody (fungují spolehlivě v Godot 4 i DirectInput hrách)
const SC_ESC: u16 = 0x01;
const SC_W: u16 = 0x11;
const SC_R: u16 = 0x13;
const SC_ENTER: u16 = 0x1C;
const SC_S: u16 = 0x1F;
const SC_UP: u16 = 0x48;
const SC_LEFT: u16 = 0x4B;
const SC_RIGHT: u16 = 0x4D;
const SC_DOWN: u16 = 0x50;

const NUM_VIRTUAL_KEYS: usize = 9;
const KEY_TABLE: [(u16, bool); NUM_VIRTUAL_KEYS] = [
    (SC_W, false),
    (SC_S, false),
    (SC_ENTER, false),
    (SC_ESC, false),
    (SC_R, false),
    (SC_UP, true),
    (SC_DOWN, true),
    (SC_LEFT, true),
    (SC_RIGHT, true),
];

/// Sub-pixelový akumulátor relativního pohybu myši z úhlové změny volantu Δθ (nulový drift při návratu do 0°)
pub fn accumulate_subpixel_mouse_dx(
    delta_wheel_deg: f32,
    sensitivity_px_per_deg: f32,
    residual_px: f32,
) -> (i32, f32) {
    let total = delta_wheel_deg * sensitivity_px_per_deg.clamp(1.0, 80.0) + residual_px;
    let dx = total.trunc() as i32;
    let next_residual = total - (dx as f32);
    (dx, next_residual)
}

/// Záložní nativní výstup Myš + Klávesnice přes Win32 `SendInput` (pro řízení myší + W/S v Quickdrive)
pub struct MouseKeyboardBackend {
    last_wheel_angle_deg: Option<f32>,
    residual_px: f32,
    held_keys: [bool; NUM_VIRTUAL_KEYS],
    fg_check_timer: f32,
    fg_allowed_cached: bool,
    pub actively_injecting: bool,
}

impl Default for MouseKeyboardBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl MouseKeyboardBackend {
    pub fn new() -> Self {
        Self {
            last_wheel_angle_deg: None,
            residual_px: 0.0,
            held_keys: [false; NUM_VIRTUAL_KEYS],
            fg_check_timer: 0.0,
            fg_allowed_cached: false,
            actively_injecting: false,
        }
    }

    pub fn release_all_if_needed(&mut self) {
        for (idx, held) in self.held_keys.iter_mut().enumerate() {
            if *held {
                let (sc, ext) = KEY_TABLE[idx];
                send_scancode_key(sc, ext, false);
                *held = false;
            }
        }
        self.last_wheel_angle_deg = None;
        self.residual_px = 0.0;
        self.actively_injecting = false;
    }

    pub fn update_and_send(
        &mut self,
        enabled: bool,
        wheel_angle_deg: f32,
        clutch_suppressed: bool,
        recentered_just_now: bool,
        input: &DualSenseInputState,
        mapping: &MappingConfig,
        dt: f32,
    ) {
        if !enabled || !input.connected {
            self.release_all_if_needed();
            return;
        }

        // Kontrola aktivního okna v popředí (10× za sekundu):
        // NIKDY neposíláme myš ani klávesy do našeho vlastního okna DualSense FFB Studio!
        self.fg_check_timer -= dt;
        if self.fg_check_timer <= 0.0 {
            self.fg_check_timer = 0.10;
            self.fg_allowed_cached =
                is_foreground_window_allowed(mapping.mouse_restrict_to_game_window);
        }

        if !self.fg_allowed_cached {
            self.release_all_if_needed();
            self.last_wheel_angle_deg = Some(wheel_angle_deg);
            return;
        }

        self.actively_injecting = true;

        // 1. Relativní pohyb myši v ose X podle změny úhlu 3D koule Δθ
        if clutch_suppressed || recentered_just_now {
            // Během držení Gyro spojky (přechycení rukou) nebo vycentrování držíme kurzor v klidu bez skoku
            self.last_wheel_angle_deg = Some(wheel_angle_deg);
            self.residual_px = 0.0;
        } else {
            let prev = self.last_wheel_angle_deg.unwrap_or(wheel_angle_deg);
            self.last_wheel_angle_deg = Some(wheel_angle_deg);
            let delta_deg = wheel_angle_deg - prev;
            if delta_deg.abs() > 0.0001 {
                let (dx, rem) = accumulate_subpixel_mouse_dx(
                    delta_deg,
                    mapping.mouse_sensitivity_px_per_deg,
                    self.residual_px,
                );
                self.residual_px = rem;
                if dx != 0 {
                    send_relative_mouse_x(dx);
                }
            }
        }

        // 2. Klávesy (pouze při změně stavu, žádné zahlcování fronty Windows):
        // R2 -> W (plyn), L2 -> S (brzda/zpátečka), X -> Enter, O/Options -> Esc, Trojúhelník -> R (instant restart)
        let desired: [bool; NUM_VIRTUAL_KEYS] = [
            input.r2 > 0.10,
            input.l2 > 0.10,
            input.cross,
            input.circle || input.options,
            input.triangle,
            input.dpad_up,
            input.dpad_down,
            input.dpad_left,
            input.dpad_right,
        ];

        for i in 0..NUM_VIRTUAL_KEYS {
            if desired[i] != self.held_keys[i] {
                let (sc, ext) = KEY_TABLE[i];
                send_scancode_key(sc, ext, desired[i]);
                self.held_keys[i] = desired[i];
            }
        }
    }
}

impl Drop for MouseKeyboardBackend {
    fn drop(&mut self) {
        self.release_all_if_needed();
    }
}

fn is_foreground_window_allowed(restrict_to_game_window: bool) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };

        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return false;
            }
            let mut fg_pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut fg_pid);
            if fg_pid == 0 || fg_pid == std::process::id() {
                return false;
            }
            if !restrict_to_game_window {
                return true;
            }

            let h_proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, fg_pid);
            if h_proc.is_null() {
                return false;
            }
            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h_proc, 0, buf.as_mut_ptr(), &mut len);
            let _ = CloseHandle(h_proc);
            if ok == 0 || len == 0 {
                return false;
            }

            let full_path = String::from_utf16_lossy(&buf[..len as usize]);
            let exe_name = full_path
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(&full_path);

            exe_name.eq_ignore_ascii_case(crate::steam_scanner::QUICKDRIVE_EXE_NAME)
                || exe_name.eq_ignore_ascii_case(crate::steam_scanner::ACC_EXE_NAME)
        }
    }
    #[cfg(not(windows))]
    {
        let _ = restrict_to_game_window;
        false
    }
}

fn send_relative_mouse_x(dx: i32) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT,
        };
        let inp = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_MOVE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            let _ = SendInput(1, &inp, core::mem::size_of::<INPUT>() as i32);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = dx;
    }
}

fn send_scancode_key(scancode: u16, extended: bool, down: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
            KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE,
        };
        let mut flags = KEYEVENTF_SCANCODE;
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        let inp = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: scancode,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            let _ = SendInput(1, &inp, core::mem::size_of::<INPUT>() as i32);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (scancode, extended, down);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_subpixel_mouse_accumulator_zero_drift_roundtrip() {
        let sens = 14.0_f32;
        let mut res = 0.0_f32;
        let mut sum_dx = 0_i32;

        // Plynulé otočení o +35° po mikro-krocích 0.07° a návrat zpět o -35°
        for _ in 0..500 {
            let (dx, r) = accumulate_subpixel_mouse_dx(0.07, sens, res);
            sum_dx += dx;
            res = r;
        }
        assert_eq!(sum_dx, (35.0 * 14.0) as i32);

        for _ in 0..500 {
            let (dx, r) = accumulate_subpixel_mouse_dx(-0.07, sens, res);
            sum_dx += dx;
            res = r;
        }
        assert_eq!(sum_dx, 0, "Po návratu volantu na 0° musí být součet dx přesně 0 px");
        assert!(res.abs() < 1e-3);
    }
}
