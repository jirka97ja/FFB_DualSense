use crate::config::LedConfig;
use crate::hid_dualsense::DualSenseInputState;
use crate::led_engine::TrackFlag;
use crate::telemetry_acc::TelemetryFrame;
use crate::vjoy_ffb::{QuickdriveTelemetrySynthesizer, VJoyFfbSnapshot};
use std::net::UdpSocket;
use std::time::Instant;

pub const F1_DEFAULT_UDP_PORT: u16 = 20777;
const HEADER_LEN: usize = 29;

const PACKET_ID_EVENT: u8 = 3;
const PACKET_ID_CAR_TELEMETRY: u8 = 6;
const PACKET_ID_CAR_STATUS: u8 = 7;
const PACKET_ID_MOTION_EX: u8 = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum F1TelemetrySource {
    #[default]
    Waiting,
    Udp20777,
    DirectInputFfbFallback,
}

impl F1TelemetrySource {
    pub fn label_cz(self) -> &'static str {
        match self {
            Self::Waiting => "Čeká (UDP 20777 / FFB)",
            Self::Udp20777 => "Živá (UDP 20777)",
            Self::DirectInputFfbFallback => "Živá (DirectInput FFB)",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct F1PacketHeader {
    packet_format: u16,
    packet_id: u8,
    player_car_index: usize,
}

#[derive(Debug, Clone)]
pub struct F1UdpState {
    pub speed_kmh: f32,
    pub throttle: f32,
    pub brake: f32,
    pub gear: i32,
    pub engine_rpm: i32,
    pub max_rpm: i32,
    pub rev_lights_pct: u8,
    pub surface_type: [u8; 4], // Pořadí kol v F1 UDP: 0=RL, 1=RR, 2=FL, 3=FR
    pub wheel_slip_ratio: [f32; 4],
    pub wheel_slip_angle: [f32; 4],
    pub suspension_velocity: [f32; 4],
    pub abs_assist_on: bool,
    pub tc_assist: u8,
    pub fia_flag: TrackFlag,
    pub chequered_hold_sec: f32,
    pub last_packet_at: Option<Instant>,
}

impl Default for F1UdpState {
    fn default() -> Self {
        Self {
            speed_kmh: 0.0,
            throttle: 0.0,
            brake: 0.0,
            gear: 0,
            engine_rpm: 0,
            max_rpm: 12_500,
            rev_lights_pct: 0,
            surface_type: [0; 4],
            wheel_slip_ratio: [0.0; 4],
            wheel_slip_angle: [0.0; 4],
            suspension_velocity: [0.0; 4],
            abs_assist_on: false,
            tc_assist: 0,
            fia_flag: TrackFlag::None,
            chequered_hold_sec: 0.0,
            last_packet_at: None,
        }
    }
}

#[inline]
fn read_u16_le(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn read_f32_le(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn parse_header(packet: &[u8]) -> Option<F1PacketHeader> {
    if packet.len() < HEADER_LEN {
        return None;
    }
    let packet_format = read_u16_le(packet, 0);
    if !(2023..=2027).contains(&packet_format) {
        return None;
    }
    let packet_id = packet[6];
    let player_car_index = usize::from(packet[27]);
    let max_cars = if packet_format >= 2026 { 24 } else { 22 };
    if player_car_index >= max_cars {
        return None;
    }
    Some(F1PacketHeader {
        packet_format,
        packet_id,
        player_car_index,
    })
}

fn surface_kerb_gain(surface: u8) -> f32 {
    match surface {
        1 => 0.90,       // Rumble strip (obrubník)
        9 | 11 => 0.72,  // Cobblestone / Ridged
        4 | 6 | 7 => 0.42, // Gravel / Sand / Grass
        _ => 0.0,
    }
}

/// Zpracuje jeden příchozí Little-Endian UDP paket z EA SPORTS F1 25 (formát 2023/2024/2025 i 2026 Season Pack)
pub fn apply_f1_udp_packet(state: &mut F1UdpState, packet: &[u8], now: Instant) -> bool {
    let Some(hdr) = parse_header(packet) else {
        return false;
    };

    match hdr.packet_id {
        PACKET_ID_CAR_TELEMETRY => {
            let stride = if hdr.packet_format >= 2026 { 59 } else { 60 };
            let off = HEADER_LEN + hdr.player_car_index * stride;
            if packet.len() < off + stride {
                return false;
            }
            let c = &packet[off..off + stride];
            state.speed_kmh = f32::from(read_u16_le(c, 0));
            let thr = read_f32_le(c, 2);
            let brk = read_f32_le(c, 10);
            state.throttle = if thr.is_finite() { thr.clamp(0.0, 1.0) } else { 0.0 };
            state.brake = if brk.is_finite() { brk.clamp(0.0, 1.0) } else { 0.0 };
            state.gear = i32::from(c[15] as i8);
            state.engine_rpm = i32::from(read_u16_le(c, 16));
            state.rev_lights_pct = c[19].min(100);
            let surf_off = if hdr.packet_format >= 2026 { 55 } else { 56 };
            state.surface_type.copy_from_slice(&c[surf_off..surf_off + 4]);
            state.last_packet_at = Some(now);
            true
        }
        PACKET_ID_CAR_STATUS => {
            let cars = if hdr.packet_format >= 2026 { 24 } else { 22 };
            let payload_len = packet.len().saturating_sub(HEADER_LEN);
            let stride = if payload_len >= cars * 55 && payload_len % cars == 0 {
                payload_len / cars
            } else {
                55
            };
            let off = HEADER_LEN + hdr.player_car_index * stride;
            if packet.len() < off + 29 {
                return false;
            }
            let c = &packet[off..];
            state.tc_assist = c[0];
            state.abs_assist_on = c[1] != 0;
            let max_rpm = i32::from(read_u16_le(c, 17));
            if max_rpm > 4000 {
                state.max_rpm = max_rpm;
            }
            let fia = c[28] as i8;
            state.fia_flag = match fia {
                2 => TrackFlag::Blue,
                3 => TrackFlag::Yellow,
                _ => TrackFlag::None,
            };
            state.last_packet_at = Some(now);
            true
        }
        PACKET_ID_MOTION_EX => {
            // PacketMotionExData obsahuje data výhradně pro hráčův monopost hned od bajtu 29
            // 29..45: suspensionPosition[4]
            // 45..61: suspensionVelocity[4]
            // 93..109: wheelSlipRatio[4]
            // 109..125: wheelSlipAngle[4]
            if packet.len() < 125 {
                return false;
            }
            for i in 0..4 {
                let sv = read_f32_le(packet, 45 + i * 4);
                let sr = read_f32_le(packet, 93 + i * 4);
                let sa = read_f32_le(packet, 109 + i * 4);
                state.suspension_velocity[i] = if sv.is_finite() { sv } else { 0.0 };
                state.wheel_slip_ratio[i] = if sr.is_finite() { sr } else { 0.0 };
                state.wheel_slip_angle[i] = if sa.is_finite() { sa } else { 0.0 };
            }
            state.last_packet_at = Some(now);
            true
        }
        PACKET_ID_EVENT => {
            if packet.len() >= HEADER_LEN + 4 {
                let code = &packet[HEADER_LEN..HEADER_LEN + 4];
                if code == b"CHQF" {
                    state.chequered_hold_sec = 6.0;
                } else if code == b"RDFL" {
                    state.fia_flag = TrackFlag::Yellow;
                }
                return true;
            }
            false
        }
        _ => false,
    }
}

/// Převede aktuální stav F1 25 UDP telemetrie na jednotný `TelemetryFrame`
pub fn build_f1_telemetry_frame(
    state: &F1UdpState,
    ffb: &VJoyFfbSnapshot,
    led_cfg: &LedConfig,
) -> TelemetryFrame {
    let in_menu_or_parked =
        state.speed_kmh < 1.5 && state.throttle < 0.04 && state.brake < 0.04 && state.gear == 0;

    // Pokud F1 25 posílá m_revLightsPercent (0..100 %), mapujeme jej plynule do pásma rpm_green_start..rpm_shift_blink,
    // aby LEDky na DualSense přesně kopírovaly volant monopostu F1; jinak použijeme přímé engineRPM / maxRPM.
    let max_rpm = state.max_rpm.max(10_500);
    let rpm = if state.rev_lights_pct > 0 {
        let start = (led_cfg.rpm_green_start_pct / 100.0).clamp(0.45, 0.90);
        let blink = (led_cfg.rpm_shift_blink_pct / 100.0).clamp(start + 0.05, 0.995);
        let frac = start + (f32::from(state.rev_lights_pct) / 100.0) * (blink - start + 0.015);
        ((frac * max_rpm as f32).round() as i32).clamp(0, max_rpm)
    } else {
        state.engine_rpm.clamp(0, max_rpm)
    };

    // Pořadí kol v F1 25 UDP je: 0 = RL (levé zadní), 1 = RR (pravé zadní), 2 = FL (levé přední), 3 = FR (pravé přední)!
    let front_lock_slip = (-state.wheel_slip_ratio[2]).max(-state.wheel_slip_ratio[3]);
    let rear_spin_slip = state.wheel_slip_ratio[0].max(state.wheel_slip_ratio[1]);
    let abs_active = state.speed_kmh > 18.0
        && state.brake > 0.55
        && (front_lock_slip > 0.16 || (state.abs_assist_on && state.brake > 0.86));

    let rear_wheelspin = state.throttle > 0.30 && rear_spin_slip > 0.20;
    let tc_active = state.tc_assist > 0 && rear_wheelspin;

    let max_long_slip = state
        .wheel_slip_ratio
        .iter()
        .map(|s| (s.abs() * 1.45).clamp(0.0, 1.4))
        .fold(0.0_f32, f32::max);
    let max_lat_slip = state
        .wheel_slip_angle
        .iter()
        .map(|a| (a.abs() / 0.24).clamp(0.0, 1.4))
        .fold(0.0_f32, f32::max);
    let max_wheel_slip = max_long_slip.max(max_lat_slip);

    // Levá kola = 0 (RL), 2 (FL); Pravá kola = 1 (RR), 3 (FR)
    let speed_factor = (state.speed_kmh / 65.0).clamp(0.18, 1.0);
    let surf_l = surface_kerb_gain(state.surface_type[0])
        .max(surface_kerb_gain(state.surface_type[2]))
        * speed_factor;
    let surf_r = surface_kerb_gain(state.surface_type[1])
        .max(surface_kerb_gain(state.surface_type[3]))
        * speed_factor;

    let susp_l = (state.suspension_velocity[0]
        .abs()
        .max(state.suspension_velocity[2].abs())
        / 0.65)
        .clamp(0.0, 1.0);
    let susp_r = (state.suspension_velocity[1]
        .abs()
        .max(state.suspension_velocity[3].abs())
        / 0.65)
        .clamp(0.0, 1.0);

    let ffb_sine = if ffb.active_recently {
        (ffb.sine_mag * 0.85).clamp(0.0, 0.85)
    } else {
        0.0
    };

    let kerb_left = (surf_l * (0.72 + 0.28 * susp_l))
        .max(if surf_l > 0.1 { ffb_sine } else { 0.0 })
        .clamp(0.0, 1.0);
    let kerb_right = (surf_r * (0.72 + 0.28 * susp_r))
        .max(if surf_r > 0.1 { ffb_sine } else { 0.0 })
        .clamp(0.0, 1.0);

    let flag = if state.chequered_hold_sec > 0.0 {
        TrackFlag::Checkered
    } else {
        state.fia_flag
    };

    TelemetryFrame {
        acc_process_running: true,
        shared_memory_connected: true,
        is_live_on_track: !in_menu_or_parked,
        in_menu_or_parked,
        car_model: "F1 25".to_string(),
        track_name: String::new(),
        car_real_steer_lock_deg: Some(360.0),
        speed_kmh: state.speed_kmh,
        rpm,
        max_rpm,
        gear: state.gear,
        abs_active,
        tc_active,
        rear_slip_or_tc: rear_wheelspin,
        max_wheel_slip,
        kerb_left,
        kerb_right,
        flag,
    }
}

pub struct F1TelemetryReader {
    socket: Option<UdpSocket>,
    bound_port: u16,
    bind_cooldown: f32,
    state: F1UdpState,
    fallback_synth: QuickdriveTelemetrySynthesizer,
}

impl Default for F1TelemetryReader {
    fn default() -> Self {
        Self::new()
    }
}

impl F1TelemetryReader {
    pub fn new() -> Self {
        Self {
            socket: None,
            bound_port: 0,
            bind_cooldown: 0.0,
            state: F1UdpState::default(),
            fallback_synth: QuickdriveTelemetrySynthesizer::new(),
        }
    }

    pub fn poll(
        &mut self,
        f1_running: bool,
        udp_port: u16,
        ffb: &VJoyFfbSnapshot,
        input: &DualSenseInputState,
        normalized_steer: f32,
        use_mouse_kb: bool,
        led_cfg: &LedConfig,
        dt: f32,
    ) -> (TelemetryFrame, F1TelemetrySource) {
        if !f1_running {
            if self.socket.is_some() {
                self.socket = None;
                self.bound_port = 0;
                self.state = F1UdpState::default();
            }
            self.bind_cooldown = 0.0;
            return (TelemetryFrame::default(), F1TelemetrySource::Waiting);
        }

        if self.state.chequered_hold_sec > 0.0 {
            self.state.chequered_hold_sec = (self.state.chequered_hold_sec - dt).max(0.0);
        }

        let target_port = if udp_port == 0 {
            F1_DEFAULT_UDP_PORT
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
            let mut buf = [0u8; 2048];
            for _ in 0..32 {
                match sock.recv_from(&mut buf) {
                    Ok((len, _)) => {
                        apply_f1_udp_packet(&mut self.state, &buf[..len], now);
                    }
                    Err(_) => break,
                }
            }
        }

        let udp_fresh = self
            .state
            .last_packet_at
            .map(|t| now.duration_since(t).as_secs_f32() <= 1.8)
            .unwrap_or(false);

        if udp_fresh {
            let frame = build_f1_telemetry_frame(&self.state, ffb, led_cfg);
            return (frame, F1TelemetrySource::Udp20777);
        }

        // Záložní režim (když v F1 25 ještě není zapnuté UDP Telemetry na portu 20777):
        // plynule využije živý DirectInput Force Feedback z vJoy + syntézu otáček.
        let (fallback_frame, _) = self.fallback_synth.step(
            ffb,
            input,
            normalized_steer,
            f1_running,
            use_mouse_kb,
            led_cfg,
            dt,
        );
        let src = if ffb.active_recently && !use_mouse_kb {
            F1TelemetrySource::DirectInputFfbFallback
        } else {
            F1TelemetrySource::Waiting
        };
        (fallback_frame, src)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_f1_2025_header(buf: &mut [u8], packet_id: u8, player_idx: u8) {
        buf[0..2].copy_from_slice(&2025u16.to_le_bytes());
        buf[2] = 25;
        buf[3] = 1;
        buf[4] = 0;
        buf[5] = 1;
        buf[6] = packet_id;
        buf[27] = player_idx;
        buf[28] = 255;
    }

    #[test]
    fn test_f1_25_udp_telemetry_status_and_motion_ex_parsing() {
        let mut st = F1UdpState::default();
        let now = Instant::now();
        let player_idx = 3usize;

        // 1. PacketCarTelemetryData (ID 6, oficiální velikost 1352 bajtů pro F1 25)
        let mut telem_pkt = vec![0u8; 1352];
        write_f1_2025_header(&mut telem_pkt, PACKET_ID_CAR_TELEMETRY, player_idx as u8);
        let off = HEADER_LEN + player_idx * 60;
        telem_pkt[off..off + 2].copy_from_slice(&298u16.to_le_bytes()); // 298 km/h
        telem_pkt[off + 2..off + 6].copy_from_slice(&1.0f32.to_le_bytes()); // plný plyn
        telem_pkt[off + 15] = 7u8; // 7. rychlostní stupeň
        telem_pkt[off + 16..off + 18].copy_from_slice(&11_850u16.to_le_bytes());
        telem_pkt[off + 19] = 85; // 85 % rev lights
        telem_pkt[off + 56 + 1] = 1; // RR (pravé zadní kolo) na Rumble Strip obrubníku!
        assert!(apply_f1_udp_packet(&mut st, &telem_pkt, now));

        // 2. PacketCarStatusData (ID 7, oficiální velikost 1239 bajtů pro F1 25)
        let mut status_pkt = vec![0u8; 1239];
        write_f1_2025_header(&mut status_pkt, PACKET_ID_CAR_STATUS, player_idx as u8);
        let soff = HEADER_LEN + player_idx * 55;
        status_pkt[soff + 1] = 1; // ABS zapnuto
        status_pkt[soff + 17..soff + 19].copy_from_slice(&12_600u16.to_le_bytes()); // maxRPM
        status_pkt[soff + 28] = 2; // Modrá FIA vlajka
        assert!(apply_f1_udp_packet(&mut st, &status_pkt, now));

        // 3. PacketMotionExData (ID 13, oficiální velikost 273 bajtů pro F1 25)
        let mut mex_pkt = vec![0u8; 273];
        write_f1_2025_header(&mut mex_pkt, PACKET_ID_MOTION_EX, player_idx as u8);
        mex_pkt[45 + 4..45 + 8].copy_from_slice(&0.5f32.to_le_bytes()); // RR suspension velocity
        mex_pkt[93..97].copy_from_slice(&0.28f32.to_le_bytes()); // RL wheel slip ratio > 0.20 -> wheelspin
        assert!(apply_f1_udp_packet(&mut st, &mex_pkt, now));

        let frame = build_f1_telemetry_frame(&st, &VJoyFfbSnapshot::default(), &LedConfig::default());
        assert!((frame.speed_kmh - 298.0).abs() < 0.1);
        assert_eq!(frame.gear, 7);
        assert_eq!(frame.max_rpm, 12_600);
        assert!(frame.rpm > 11_000);
        assert!(frame.rear_slip_or_tc);
        assert_eq!(frame.kerb_left, 0.0);
        assert!(frame.kerb_right > 0.70, "Pravý obrubník musí vibrovat vpravo");
        assert_eq!(frame.flag, TrackFlag::Blue);
    }
}
