use crate::config::LedConfig;
use crate::hid_dualsense::DualSenseInputState;
use crate::led_engine::TrackFlag;
use crate::telemetry_acc::TelemetryFrame;
use crate::vjoy_ffb::{QuickdriveTelemetrySynthesizer, VJoyFfbSnapshot};
use std::net::UdpSocket;
use std::time::Instant;

pub const DEFAULT_OUTGAUGE_PORT: u16 = 4444;

const DL_SHIFT: u32 = 1 << 0;
const DL_TC: u32 = 1 << 4;
const DL_ABS: u32 = 1 << 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutGaugeTelemetrySource {
    #[default]
    Waiting,
    OutGaugeUdp,
    DirectInputFfbFallback,
}

impl OutGaugeTelemetrySource {
    pub fn label_cz(self) -> &'static str {
        match self {
            Self::Waiting => "Čeká (OutGauge / FFB)",
            Self::OutGaugeUdp => "Živá (OutGauge UDP)",
            Self::DirectInputFfbFallback => "Živá (DirectInput FFB)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct OutGaugeState {
    pub speed_kmh: f32,
    pub rpm: i32,
    pub learned_max_rpm: i32,
    pub gear: i32,
    pub throttle: f32,
    pub brake: f32,
    pub shift_light: bool,
    pub tc_active: bool,
    pub abs_active: bool,
    pub last_packet_at: Option<Instant>,
}

impl Default for OutGaugeState {
    fn default() -> Self {
        Self {
            speed_kmh: 0.0,
            rpm: 0,
            learned_max_rpm: 7000,
            gear: 0,
            throttle: 0.0,
            brake: 0.0,
            shift_light: false,
            tc_active: false,
            abs_active: false,
            last_packet_at: None,
        }
    }
}

#[inline]
fn read_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn read_f32_le(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Zpracuje 92/96bajtový Little-Endian OutGauge UDP paket (BeamNG.drive / Live for Speed)
pub fn apply_outgauge_packet(state: &mut OutGaugeState, packet: &[u8], now: Instant) -> bool {
    if packet.len() < 92 {
        return false;
    }

    // Offsety standardní C-struktury OutGaugePack:
    // 0..4: time (u32), 4..8: car (char[4]), 8..10: flags (u16), 10: gear (u8: 0=R, 1=N, 2=1st...), 11: plid (u8)
    // 12..16: speed (f32 m/s), 16..20: rpm (f32), ... 44..48: dashLights (u32), 48..52: showLights (u32)
    // 52..56: throttle (f32), 56..60: brake (f32), 60..64: clutch (f32)
    let raw_gear = packet[10];
    let gear = match raw_gear {
        0 => -1,
        1 => 0,
        g => i32::from(g) - 1,
    };

    let spd_ms = read_f32_le(packet, 12);
    let rpm_f = read_f32_le(packet, 16);
    if !spd_ms.is_finite() || !rpm_f.is_finite() {
        return false;
    }

    let show_lights = read_u32_le(packet, 48);
    let thr = read_f32_le(packet, 52);
    let brk = read_f32_le(packet, 56);

    state.speed_kmh = (spd_ms * 3.6).max(0.0);
    state.rpm = (rpm_f.round() as i32).max(0);
    if state.rpm > state.learned_max_rpm && state.rpm < 22_000 {
        state.learned_max_rpm = state.rpm;
    }
    state.gear = gear;
    state.throttle = if thr.is_finite() { thr.clamp(0.0, 1.0) } else { 0.0 };
    state.brake = if brk.is_finite() { brk.clamp(0.0, 1.0) } else { 0.0 };
    state.shift_light = (show_lights & DL_SHIFT) != 0;
    state.tc_active = (show_lights & DL_TC) != 0;
    state.abs_active = (show_lights & DL_ABS) != 0;
    state.last_packet_at = Some(now);
    true
}

pub fn build_outgauge_telemetry_frame(
    state: &OutGaugeState,
    ffb: &VJoyFfbSnapshot,
) -> TelemetryFrame {
    let in_menu_or_parked =
        state.speed_kmh < 1.5 && state.throttle < 0.04 && state.brake < 0.04 && state.gear == 0;
    let max_rpm = state.learned_max_rpm.max(4500);
    let rpm = if state.shift_light {
        max_rpm
    } else {
        state.rpm.clamp(0, max_rpm)
    };

    let ffb_kerb = if ffb.active_recently {
        (ffb.sine_mag * 0.90).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let ffb_slip = if ffb.active_recently && state.speed_kmh > 20.0 {
        (ffb.constant_force.abs() * 0.55).clamp(0.0, 0.9)
    } else {
        0.0
    };

    TelemetryFrame {
        acc_process_running: true,
        shared_memory_connected: true,
        is_live_on_track: !in_menu_or_parked,
        in_menu_or_parked,
        car_model: "OutGauge".to_string(),
        track_name: String::new(),
        car_real_steer_lock_deg: None,
        speed_kmh: state.speed_kmh,
        rpm,
        max_rpm,
        gear: state.gear,
        abs_active: state.abs_active,
        tc_active: state.tc_active,
        rear_slip_or_tc: state.tc_active,
        max_wheel_slip: if state.tc_active { 0.72 } else { ffb_slip },
        kerb_left: ffb_kerb,
        kerb_right: ffb_kerb,
        flag: TrackFlag::None,
    }
}

pub struct OutGaugeTelemetryReader {
    socket: Option<UdpSocket>,
    bound_port: u16,
    bind_cooldown: f32,
    state: OutGaugeState,
    fallback_synth: QuickdriveTelemetrySynthesizer,
}

impl Default for OutGaugeTelemetryReader {
    fn default() -> Self {
        Self::new()
    }
}

impl OutGaugeTelemetryReader {
    pub fn new() -> Self {
        Self {
            socket: None,
            bound_port: 0,
            bind_cooldown: 0.0,
            state: OutGaugeState::default(),
            fallback_synth: QuickdriveTelemetrySynthesizer::new(),
        }
    }

    pub fn poll(
        &mut self,
        game_running: bool,
        udp_port: u16,
        ffb: &VJoyFfbSnapshot,
        input: &DualSenseInputState,
        normalized_steer: f32,
        use_mouse_kb: bool,
        led_cfg: &LedConfig,
        dt: f32,
    ) -> (TelemetryFrame, OutGaugeTelemetrySource) {
        if !game_running {
            if self.socket.is_some() {
                self.socket = None;
                self.bound_port = 0;
                self.state = OutGaugeState::default();
            }
            self.bind_cooldown = 0.0;
            return (TelemetryFrame::default(), OutGaugeTelemetrySource::Waiting);
        }

        let target_port = if udp_port == 0 {
            DEFAULT_OUTGAUGE_PORT
        } else {
            udp_port
        };

        if self.socket.is_some() && self.bound_port != target_port {
            self.socket = None;
            self.bound_port = 0;
        }

        if self.socket.is_none() {
            self.bind_cooldown -= dt;
            if self.bind_cooldown <= 0.0 {
                self.bind_cooldown = 2.0;
                if let Ok(sock) = UdpSocket::bind(("0.0.0.0", target_port)) {
                    let _ = sock.set_nonblocking(true);
                    self.bound_port = target_port;
                    self.socket = Some(sock);
                }
            }
        }

        let now = Instant::now();
        if let Some(ref sock) = self.socket {
            let mut buf = [0u8; 256];
            for _ in 0..32 {
                match sock.recv_from(&mut buf) {
                    Ok((len, _)) => {
                        apply_outgauge_packet(&mut self.state, &buf[..len], now);
                    }
                    Err(_) => break,
                }
            }
        }

        let fresh = self
            .state
            .last_packet_at
            .map(|t| now.duration_since(t).as_secs_f32() <= 1.8)
            .unwrap_or(false);

        if fresh {
            return (
                build_outgauge_telemetry_frame(&self.state, ffb),
                OutGaugeTelemetrySource::OutGaugeUdp,
            );
        }

        let (fallback, _) = self.fallback_synth.step(
            ffb,
            input,
            normalized_steer,
            game_running,
            use_mouse_kb,
            led_cfg,
            dt,
        );
        let src = if ffb.active_recently && !use_mouse_kb {
            OutGaugeTelemetrySource::DirectInputFfbFallback
        } else {
            OutGaugeTelemetrySource::Waiting
        };
        (fallback, src)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_outgauge_packet_parsing() {
        let mut pkt = [0u8; 96];
        pkt[4..8].copy_from_slice(b"beam");
        pkt[10] = 4; // OutGauge 4 => 3. rychlostní stupeň
        pkt[12..16].copy_from_slice(&30.0f32.to_le_bytes()); // 108 km/h
        pkt[16..20].copy_from_slice(&6450.0f32.to_le_bytes()); // 6450 RPM
        pkt[48..52].copy_from_slice(&(DL_ABS | DL_TC).to_le_bytes());
        pkt[52..56].copy_from_slice(&0.75f32.to_le_bytes());

        let mut st = OutGaugeState::default();
        assert!(apply_outgauge_packet(&mut st, &pkt, Instant::now()));
        let frame = build_outgauge_telemetry_frame(&st, &VJoyFfbSnapshot::default());
        assert_eq!(frame.gear, 3);
        assert!((frame.speed_kmh - 108.0).abs() < 0.1);
        assert_eq!(frame.rpm, 6450);
        assert!(frame.abs_active);
        assert!(frame.tc_active);
    }
}
