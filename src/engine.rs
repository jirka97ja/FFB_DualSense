use crate::auto_game_config::AutoGameWheelGuardian;
use crate::config::{AppConfig, OutputBackendMode, SteeringScaleMode};
use crate::game_catalog::{
    CatalogScaleMode, DefaultProfileTemplate, GameCatalog, GameDefinition, TelemetryDriverKind,
    VJoyAxisLayout,
};
use crate::haptics_mixer::{HapticsMixer, HapticsOutput};
use crate::hid_dualsense::{DualSenseInputState, DualSenseOutputFrame, DualSenseUsbManager};
use crate::hidhide::HidHideGuard;
use crate::led_engine::{LedOutputState, TelemetryLedEngine, TrackFlag};
use crate::mouse_kb_output::MouseKeyboardBackend;
use crate::steam_scanner::{
    ensure_acc_telemetry_enabled, ensure_vjoy_sdl_analog_triggers_env, scan_acc_installation,
    scan_quickdrive_installation, sync_acc_controls_steer_lock_900, DetectedGameInfo,
};
use crate::steering_sphere::{SphereSteeringEngine, SteeringTelemetryOut};
use crate::telemetry_acc::{
    is_acc_process_running, AccTelemetryReader, DemoTelemetrySimulator, TelemetryFrame,
};
use crate::telemetry_ams2::{Ams2TelemetryReader, Ams2TelemetrySource};
use crate::telemetry_f1::{F1TelemetryReader, F1TelemetrySource, F1_DEFAULT_UDP_PORT};
use crate::telemetry_outgauge::{
    OutGaugeTelemetryReader, OutGaugeTelemetrySource, DEFAULT_OUTGAUGE_PORT,
};
use crate::trigger_safety::{TriggerSafetyEngine, TriggerSafetyOutput};
use crate::virtual_wheel::{
    BindHelperStatus, BindHelperTarget, VirtualWheelBackend, VirtualWheelFrame,
};
use crate::vjoy_ffb::{
    read_vjoy_ffb_snapshot, QuickdriveRpmSource, QuickdriveTelemetrySynthesizer,
};

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub enum EngineCommand {
    UpdateConfig(Box<AppConfig>),
    UpdateDemoSim(DemoTelemetrySimulator),
    StopDemoImmediate,
    CalibrateCenterNow { update_pitch: bool },
    TriggerFlagPreview(TrackFlag),
    StartBindHelper(BindHelperTarget),
    CancelBindHelper,
    RefreshSteamAndDrivers,
    ReconnectVJoyAfterReconfig,
    SetHidHideCloak(bool),
    ConfigureAccTelemetryNow,
    SyncAccSteerLock900Now,
    ShutdownSafe,
}

#[derive(Debug, Clone)]
pub struct SharedEngineSnapshot {
    pub dualsense: DualSenseInputState,
    pub steering: SteeringTelemetryOut,
    pub effective_max_angle_deg: f32,
    pub active_in_game_steer_lock_deg: f32,
    pub telemetry: TelemetryFrame,
    pub triggers: TriggerSafetyOutput,
    pub haptics: HapticsOutput,
    pub leds: LedOutputState,
    pub vjoy_frame: VirtualWheelFrame,
    pub vjoy_installed: bool,
    pub vjoy_acquired: bool,
    pub vjoy_ffb_supported: bool,
    pub vjoy_ffb_active: bool,
    pub vjoy_status: String,
    pub bind_helper: BindHelperStatus,
    pub hidhide_installed: bool,
    pub hidhide_cloaked: bool,
    pub hidhide_status: String,
    /// Automaticky rozpoznaná běžící hra z parametrického katalogu (`None` = "Nic právě nehraješ")
    pub displayed_game: Option<GameDefinition>,
    pub active_game_def: Option<GameDefinition>,
    pub acc_running: bool,
    pub catalog_total_games: usize,
    pub catalog_custom_games: usize,
    pub live_telemetry_status_cz: String,
    pub auto_profile_switch_gen: u64,
    pub auto_profile_index: usize,
    pub auto_switched_game_id: Option<String>,
    pub acc_game_info: DetectedGameInfo,
    pub quickdrive_game_info: DetectedGameInfo,
    pub quickdrive_rpm_source: QuickdriveRpmSource,
    pub ams2_telemetry_source: Ams2TelemetrySource,
    pub f1_telemetry_source: F1TelemetrySource,
    pub outgauge_telemetry_source: OutGaugeTelemetrySource,
    pub mouse_kb_active: bool,
    pub loop_rate_hz: f32,
    pub last_notice: Option<String>,
    /// Historie pro živý graf v sekci Ochrana (L2 teplo %, L2 strop %)
    pub history_l2_heat: VecDeque<f32>,
    pub history_l2_cap: VecDeque<f32>,
}

impl Default for SharedEngineSnapshot {
    fn default() -> Self {
        Self {
            dualsense: DualSenseInputState::default(),
            steering: SteeringTelemetryOut::default(),
            effective_max_angle_deg: 360.0,
            active_in_game_steer_lock_deg: 900.0,
            telemetry: TelemetryFrame::default(),
            triggers: TriggerSafetyOutput::default(),
            haptics: HapticsOutput::default(),
            leds: LedOutputState::default(),
            vjoy_frame: VirtualWheelFrame::default(),
            vjoy_installed: false,
            vjoy_acquired: false,
            vjoy_ffb_supported: false,
            vjoy_ffb_active: false,
            vjoy_status: "Inicializace...".to_string(),
            bind_helper: BindHelperStatus::default(),
            hidhide_installed: false,
            hidhide_cloaked: false,
            hidhide_status: "Inicializace...".to_string(),
            displayed_game: None,
            active_game_def: None,
            acc_running: false,
            catalog_total_games: 18,
            catalog_custom_games: 0,
            live_telemetry_status_cz: "Čekám na hru".to_string(),
            auto_profile_switch_gen: 0,
            auto_profile_index: 0,
            auto_switched_game_id: None,
            acc_game_info: DetectedGameInfo::default(),
            quickdrive_game_info: DetectedGameInfo::default(),
            quickdrive_rpm_source: QuickdriveRpmSource::ThrottleFallback,
            ams2_telemetry_source: Ams2TelemetrySource::Waiting,
            f1_telemetry_source: F1TelemetrySource::Waiting,
            outgauge_telemetry_source: OutGaugeTelemetrySource::Waiting,
            mouse_kb_active: false,
            loop_rate_hz: 0.0,
            last_notice: None,
            history_l2_heat: VecDeque::with_capacity(180),
            history_l2_cap: VecDeque::with_capacity(180),
        }
    }
}

pub struct RealtimeEngineHandle {
    pub snapshot: Arc<Mutex<SharedEngineSnapshot>>,
    pub emergency_stop: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    cmd_tx: mpsc::Sender<EngineCommand>,
    join_handle: Option<JoinHandle<()>>,
}

impl RealtimeEngineHandle {
    pub fn spawn(initial_cfg: AppConfig) -> Self {
        let snapshot = Arc::new(Mutex::new(SharedEngineSnapshot::default()));
        let emergency_stop = Arc::new(AtomicBool::new(false));
        let running = Arc::new(AtomicBool::new(true));
        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>();

        let snap_clone = Arc::clone(&snapshot);
        let estop_clone = Arc::clone(&emergency_stop);
        let run_clone = Arc::clone(&running);

        let handle = thread::Builder::new()
            .name("dualsense-ffb-rt-core".to_string())
            .spawn(move || {
                run_realtime_loop(initial_cfg, snap_clone, estop_clone, run_clone, cmd_rx);
            })
            .expect("Nelze spustit real-time vlákno enginu");

        Self {
            snapshot,
            emergency_stop,
            running,
            cmd_tx,
            join_handle: Some(handle),
        }
    }

    pub fn send(&self, cmd: EngineCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn shutdown(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        let _ = self.cmd_tx.send(EngineCommand::ShutdownSafe);
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for RealtimeEngineHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_realtime_loop(
    mut cfg: AppConfig,
    snapshot: Arc<Mutex<SharedEngineSnapshot>>,
    emergency_stop: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    cmd_rx: mpsc::Receiver<EngineCommand>,
) {
    let mut catalog = GameCatalog::load();
    let mut ds_usb = DualSenseUsbManager::new();
    let mut sphere = SphereSteeringEngine::new();
    let mut triggers = TriggerSafetyEngine::new();
    triggers.reset_all(cfg.triggers.max_motor_power_pct);
    let mut haptics = HapticsMixer::new();
    let mut leds = TelemetryLedEngine::new();
    let mut vjoy = VirtualWheelBackend::new(cfg.system.vjoy_device_id);
    let mut mouse_kb = MouseKeyboardBackend::new();
    let mut hidhide = HidHideGuard::new();
    let mut acc_reader = AccTelemetryReader::new();
    let mut ams2_reader = Ams2TelemetryReader::new();
    let mut f1_reader = F1TelemetryReader::new();
    let mut outgauge_reader = OutGaugeTelemetryReader::new();
    let mut qd_synth = QuickdriveTelemetrySynthesizer::new();
    let mut demo_sim = DemoTelemetrySimulator::default();
    let mut wheel_guardian = AutoGameWheelGuardian::new();

    let _ = ensure_vjoy_sdl_analog_triggers_env();
    let mut game_info = scan_acc_installation();
    let mut quickdrive_info = scan_quickdrive_installation();
    let (mut detected_running_game, mut acc_running) = catalog.detect_running_game();
    let mut proc_scan_timer = 0.5_f32;
    let mut notice_msg: Option<String> = None;

    // Automatické zapnutí telemetrie v ACC (broadcasting.json), pokud je ACC nainstalované
    if cfg.system.auto_configure_acc_telemetry
        && game_info.installed
        && !game_info.acc_telemetry_configured
    {
        if ensure_acc_telemetry_enabled().is_ok() {
            game_info.acc_telemetry_configured = true;
            notice_msg =
                Some("Telemetrie ACC (broadcasting.json) byla automaticky povolena.".to_string());
        }
    }

    // Automatické srovnání Steer Lock v ACC controls.json na 900° (pokud ACC neběží), aby 1:1 synchronizace seděla hned
    if cfg.system.auto_sync_acc_steer_lock && !acc_running {
        let needs_lock_fix = game_info
            .detected_acc_steer_lock
            .map(|l| (l - 900.0).abs() > 1.0)
            .unwrap_or(false)
            || game_info
                .detected_acc_steer_scale
                .map(|s| (s - 1.0).abs() > 0.01)
                .unwrap_or(false);
        if needs_lock_fix && sync_acc_controls_steer_lock_900().is_ok() {
            game_info.detected_acc_steer_lock = Some(900.0);
            game_info.detected_acc_steer_scale = Some(1.0);
            cfg.steering.in_game_steer_lock_deg = 900.0;
            notice_msg = Some(
                "ACC controls.json byl automaticky srovnán na 900° pro přesnou 1:1 synchronizaci volantu."
                    .to_string(),
            );
        }
    }

    // Beta: Automatické přepnutí otevřených konfigurací her na Volant a obnova uložených FFB profilů z trezoru
    if cfg.system.beta_auto_wheel_config {
        let startup_running_id = detected_running_game.as_ref().map(|g| g.id.as_str());
        let auto_notices = wheel_guardian.run_startup_maintenance(startup_running_id);
        if let Some(last) = auto_notices.last() {
            notice_msg = Some(last.clone());
        }
    }

    let mut last_detected_game_id: Option<String> = None;
    let mut auto_profile_switch_gen: u64 = 0;
    let mut auto_profile_index: usize = cfg.active_profile_index;
    let mut auto_switched_game_id: Option<String> = None;

    let mut current_ds_state = DualSenseInputState::default();
    let mut reconnect_timer = 0.0_f32;
    let mut graph_sample_timer = 0.0_f32;
    let mut last_tick = Instant::now();
    let mut smoothed_hz = 250.0_f32;
    let mut was_ds_connected = false;
    let mut auto_cloak_verified_for_session = false;

    while running.load(Ordering::Relaxed) {
        let now = Instant::now();
        let dt = now
            .duration_since(last_tick)
            .as_secs_f32()
            .clamp(0.0005, 0.05);
        last_tick = now;
        smoothed_hz = smoothed_hz * 0.96 + (1.0 / dt) * 0.04;

        // 1. Zpracování příkazů z UI bez blokování
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                EngineCommand::UpdateConfig(new_cfg) => {
                    if new_cfg.system.vjoy_device_id != cfg.system.vjoy_device_id {
                        vjoy.try_connect(new_cfg.system.vjoy_device_id);
                    }
                    if new_cfg.mapping.output_mode != OutputBackendMode::MouseKeyboard {
                        mouse_kb.release_all_if_needed();
                    }
                    auto_profile_index = new_cfg.active_profile_index;
                    cfg = *new_cfg;
                }
                EngineCommand::UpdateDemoSim(sim) => {
                    let was_on = demo_sim.enabled;
                    demo_sim = sim;
                    if was_on && !demo_sim.enabled {
                        leds = TelemetryLedEngine::new();
                        haptics = HapticsMixer::new();
                        triggers.reset_all(cfg.triggers.max_motor_power_pct);
                    }
                }
                EngineCommand::StopDemoImmediate => {
                    demo_sim = DemoTelemetrySimulator::default();
                    leds = TelemetryLedEngine::new();
                    haptics = HapticsMixer::new();
                    triggers.reset_all(cfg.triggers.max_motor_power_pct);
                }
                EngineCommand::CalibrateCenterNow { update_pitch } => {
                    sphere.calibrate_center(current_ds_state.accel_g, update_pitch);
                    notice_msg =
                        Some("Volant vycentrován na 0° (uložen aktuální sklon držení).".to_string());
                }
                EngineCommand::TriggerFlagPreview(flag) => {
                    leds.trigger_flag_preview(flag);
                }
                EngineCommand::StartBindHelper(target) => {
                    vjoy.start_bind_helper(target);
                }
                EngineCommand::CancelBindHelper => {
                    vjoy.cancel_bind_helper();
                }
                EngineCommand::RefreshSteamAndDrivers => {
                    catalog = GameCatalog::load();
                    game_info = scan_acc_installation();
                    quickdrive_info = scan_quickdrive_installation();
                    let (det, acc_run) = catalog.detect_running_game();
                    detected_running_game = det;
                    acc_running = acc_run;
                    hidhide.refresh_installation_status();
                    vjoy.try_connect(cfg.system.vjoy_device_id);
                    notice_msg =
                        Some("Katalog her, vJoy a HidHide byly aktualizovány.".to_string());
                }
                EngineCommand::ReconnectVJoyAfterReconfig => {
                    game_info = scan_acc_installation();
                    quickdrive_info = scan_quickdrive_installation();
                    vjoy.reconnect_after_reconfig(cfg.system.vjoy_device_id);
                    notice_msg = if vjoy.ffb_supported {
                        Some("DirectInput Force Feedback na vJoy #1 je aktivní.".to_string())
                    } else {
                        Some("vJoy #1 bylo znovu připojeno.".to_string())
                    };
                }
                EngineCommand::SetHidHideCloak(enable) => {
                    if enable {
                        auto_cloak_verified_for_session = true;
                        let dev_path = ds_usb.device_path.clone();
                        ds_usb.disconnect();
                        match hidhide.enable_dualsense_cloak(dev_path.as_deref(), true) {
                            Ok(()) => {
                                notice_msg = Some(
                                    "HidHide: Fyzický DualSense skryt před hrami i Steamem."
                                        .to_string(),
                                );
                            }
                            Err(e) => {
                                notice_msg = Some(format!("HidHide: {e}"));
                            }
                        }
                        reconnect_timer = 0.25;
                    } else {
                        hidhide.disable_cloak();
                        notice_msg = Some("HidHide: Skrytí DualSense vypnuto.".to_string());
                    }
                }
                EngineCommand::ConfigureAccTelemetryNow => match ensure_acc_telemetry_enabled() {
                    Ok(path) => {
                        game_info.acc_telemetry_configured = true;
                        game_info.acc_broadcasting_path = Some(path.clone());
                        notice_msg = Some(format!("ACC telemetrie povolena v {}", path.display()));
                    }
                    Err(e) => {
                        notice_msg = Some(format!("Chyba zápisu broadcasting.json: {e}"));
                    }
                },
                EngineCommand::SyncAccSteerLock900Now => {
                    if is_acc_process_running() {
                        notice_msg = Some(
                            "ACC právě běží – nastav v ACC 'Options -> Controls -> Steer Lock' na 900° (nebo vypni ACC a klikni znovu)."
                                .to_string(),
                        );
                    } else {
                        match sync_acc_controls_steer_lock_900() {
                            Ok(path) => {
                                game_info.detected_acc_steer_lock = Some(900.0);
                                game_info.detected_acc_steer_scale = Some(1.0);
                                notice_msg = Some(format!(
                                    "ACC Steer Lock nastaven na 900° (1:1 synchronizace) v {}",
                                    path.display()
                                ));
                            }
                            Err(e) => {
                                notice_msg = Some(e);
                            }
                        }
                    }
                }
                EngineCommand::ShutdownSafe => {
                    mouse_kb.release_all_if_needed();
                    ds_usb.send_emergency_zero();
                    return;
                }
            }
        }

        // 2. Jediný lehký průchod detekce všech her z parametrického katalogu (každých 0.5 s)
        proc_scan_timer -= dt;
        if proc_scan_timer <= 0.0 {
            proc_scan_timer = 0.5;
            let (det, acc_run) = catalog.detect_running_game();
            detected_running_game = det;
            acc_running = acc_run;
        }

        let current_detected_id = detected_running_game.as_ref().map(|g| g.id.clone());
        if current_detected_id != last_detected_game_id {
            last_detected_game_id.clone_from(&current_detected_id);
            if let Some(ref g) = detected_running_game {
                let prev_idx = cfg.active_profile_index;
                let prev_len = cfg.profiles.len();
                let new_idx = cfg.auto_select_profile_for_game_id(&catalog, &g.id);
                if cfg.mapping.output_mode != OutputBackendMode::MouseKeyboard {
                    mouse_kb.release_all_if_needed();
                }
                auto_profile_switch_gen = auto_profile_switch_gen.wrapping_add(1);
                auto_profile_index = new_idx;
                auto_switched_game_id = Some(g.id.clone());
                notice_msg = Some(if new_idx != prev_idx || cfg.profiles.len() != prev_len {
                    format!(
                        "Rozpoznána hra {} · přepnut profil {}",
                        g.title, cfg.system.active_profile_name
                    )
                } else {
                    format!("Rozpoznána hra {}", g.title)
                });
            }
        }

        let vjoy_ffb_snap = read_vjoy_ffb_snapshot();
        let use_mouse_kb = cfg.mapping.output_mode == OutputBackendMode::MouseKeyboard;

        if let Some(vault_msg) = wheel_guardian.tick(
            detected_running_game.as_ref(),
            vjoy_ffb_snap.packets_received,
            cfg.system.beta_auto_wheel_config,
            dt,
        ) {
            notice_msg = Some(vault_msg);
        }

        let selected_profile_def = cfg
            .active_profile_game_id(&catalog)
            .and_then(|id| catalog.by_id(&id).cloned());

        // 100% automatické zobrazení spuštěné hry (`None` = "Nic právě nehraješ").
        // Pokud na vJoy #1 aktivně tečou DirectInput FFB pakety i z hry, která zatím není v katalogu,
        // okamžitě ji oživíme jako "Aktivní FFB hra", aby vždy fungovaly LEDky, vibrace i triggery!
        let displayed_game: Option<GameDefinition> = detected_running_game.clone().or_else(|| {
            if vjoy_ffb_snap.active_recently && !use_mouse_kb {
                let inherited_layout = selected_profile_def
                    .as_ref()
                    .map(|d| d.vjoy_layout)
                    .unwrap_or(VJoyAxisLayout::DirectInputWheel);
                Some(GameDefinition {
                    id: "generic_ffb".to_string(),
                    title: "Aktivní FFB hra".to_string(),
                    short_title: "FFB".to_string(),
                    steam_app_id: None,
                    install_folder: None,
                    executables: Vec::new(),
                    vjoy_layout: inherited_layout,
                    telemetry_driver: TelemetryDriverKind::DirectInputFfb,
                    udp_port: None,
                    seed_always: false,
                    default_profile: DefaultProfileTemplate {
                        name: cfg.system.active_profile_name.clone(),
                        max_angle_deg: cfg.steering.max_angle_deg,
                        in_game_steer_lock_deg: cfg.steering.in_game_steer_lock_deg,
                        scale_mode: CatalogScaleMode::FullLock,
                    },
                })
            } else {
                None
            }
        });

        // Když žádná hra neběží, výstupní mapování vJoy odpovídá zvolenému profilu v levé liště
        let active_def: GameDefinition = displayed_game
            .clone()
            .or(selected_profile_def)
            .or_else(|| catalog.by_id("acc").cloned())
            .unwrap_or_else(|| catalog.games[0].clone());

        let active_game_is_running = displayed_game
            .as_ref()
            .map(|g| g.id.eq_ignore_ascii_case(&active_def.id))
            .unwrap_or(false);

        // 3. Připojení a čtení USB DualSense + automatická kontrola skrytí daného USB portu v HidHide
        if !ds_usb.is_connected() {
            reconnect_timer -= dt;
            if reconnect_timer <= 0.0 {
                reconnect_timer = 1.0;
                if ds_usb.try_connect() {
                    sphere.reset_timestamp();
                }
            }
        }

        if ds_usb.is_connected() && !auto_cloak_verified_for_session {
            auto_cloak_verified_for_session = true;
            if cfg.system.auto_hidhide_cloak && hidhide.is_installed {
                let dev_path = ds_usb.device_path.clone();
                if !hidhide.verify_device_protected(dev_path.as_deref()) {
                    ds_usb.disconnect();
                    if let Err(e) = hidhide.enable_dualsense_cloak(dev_path.as_deref(), false) {
                        notice_msg = Some(format!("HidHide: {e}"));
                    }
                    reconnect_timer = 0.25;
                }
            }
        }

        if let Some(fresh) = ds_usb.poll_latest_input() {
            current_ds_state = fresh;
            was_ds_connected = true;
        } else if !ds_usb.is_connected() && was_ds_connected {
            current_ds_state = DualSenseInputState::default();
            was_ds_connected = false;
            auto_cloak_verified_for_session = false;
        }

        // Uvolnění neaktivních SHM / UDP socketů, jakmile daný ovladač telemetrie neběží
        if active_def.telemetry_driver != TelemetryDriverKind::MadnessShm || !active_game_is_running
        {
            let _ = ams2_reader.poll(
                false,
                &vjoy_ffb_snap,
                &current_ds_state,
                0.0,
                use_mouse_kb,
                &cfg.leds,
                dt,
            );
        }
        if active_def.telemetry_driver != TelemetryDriverKind::CodemastersF1Udp
            || !active_game_is_running
        {
            let _ = f1_reader.poll(
                false,
                F1_DEFAULT_UDP_PORT,
                &vjoy_ffb_snap,
                &current_ds_state,
                0.0,
                use_mouse_kb,
                &cfg.leds,
                dt,
            );
        }
        if active_def.telemetry_driver != TelemetryDriverKind::OutGaugeUdp
            || !active_game_is_running
        {
            let _ = outgauge_reader.poll(
                false,
                DEFAULT_OUTGAUGE_PORT,
                &vjoy_ffb_snap,
                &current_ds_state,
                0.0,
                use_mouse_kb,
                &cfg.leds,
                dt,
            );
        }

        // 4. Parametrické čtení telemetrie a výpočet 3D orientace volantu na kouli
        let mut qd_rpm_src = QuickdriveRpmSource::ThrottleFallback;
        let mut ams2_telem_src = Ams2TelemetrySource::Waiting;
        let mut f1_telem_src = F1TelemetrySource::Waiting;
        let mut outgauge_telem_src = OutGaugeTelemetrySource::Waiting;
        let live_telemetry_status_cz: String;

        let (telemetry, effective_max_angle, active_in_game_steer_lock, steer_out) =
            if demo_sim.enabled {
                let t = demo_sim.step(dt);
                let eff_max = if cfg.steering.auto_lock_from_car {
                    t.car_real_steer_lock_deg.unwrap_or(cfg.steering.max_angle_deg)
                } else {
                    cfg.steering.max_angle_deg
                };
                let lock = cfg.steering.in_game_steer_lock_deg;
                let st = if current_ds_state.connected {
                    sphere.update(&current_ds_state, &cfg.steering, eff_max, lock, dt)
                } else {
                    SteeringTelemetryOut::default()
                };
                live_telemetry_status_cz = "Demo simulace".to_string();
                (t, eff_max, lock, st)
            } else {
                match active_def.telemetry_driver {
                    TelemetryDriverKind::KunosShm => {
                        let mut t = acc_reader.poll_with_process_flag(active_game_is_running, dt);
                        let eff_max = if cfg.steering.auto_lock_from_car {
                            t.car_real_steer_lock_deg.unwrap_or(cfg.steering.max_angle_deg)
                        } else {
                            cfg.steering.max_angle_deg
                        };
                        let lock = if t.shared_memory_connected && active_def.id == "acc" {
                            let base = game_info
                                .detected_acc_steer_lock
                                .unwrap_or(cfg.steering.in_game_steer_lock_deg);
                            let car_min = t.car_real_steer_lock_deg.unwrap_or(0.0);
                            base.max(car_min)
                        } else {
                            match cfg.steering.scale_mode {
                                SteeringScaleMode::OneToOneWithGame => {
                                    cfg.steering.in_game_steer_lock_deg.max(eff_max)
                                }
                                SteeringScaleMode::FullLockMapped => eff_max,
                            }
                        };
                        let st = if current_ds_state.connected {
                            sphere.update(&current_ds_state, &cfg.steering, eff_max, lock, dt)
                        } else {
                            SteeringTelemetryOut::default()
                        };

                        if t.shared_memory_connected {
                            live_telemetry_status_cz = "Živá (Shared Memory)".to_string();
                        } else if active_game_is_running && vjoy_ffb_snap.active_recently && !use_mouse_kb {
                            let (ffb_t, src) = qd_synth.step(
                                &vjoy_ffb_snap,
                                &current_ds_state,
                                st.normalized_steer,
                                true,
                                use_mouse_kb,
                                &cfg.leds,
                                dt,
                            );
                            t = ffb_t;
                            qd_rpm_src = src;
                            live_telemetry_status_cz = "Živá (DirectInput FFB)".to_string();
                        } else {
                            live_telemetry_status_cz = "Hra běží".to_string();
                        }
                        (t, eff_max, lock, st)
                    }
                    TelemetryDriverKind::MadnessShm => {
                        let eff_max = cfg.steering.max_angle_deg;
                        let lock = match cfg.steering.scale_mode {
                            SteeringScaleMode::OneToOneWithGame => {
                                cfg.steering.in_game_steer_lock_deg.max(eff_max)
                            }
                            SteeringScaleMode::FullLockMapped => eff_max,
                        };
                        let st = if current_ds_state.connected {
                            sphere.update(&current_ds_state, &cfg.steering, eff_max, lock, dt)
                        } else {
                            SteeringTelemetryOut::default()
                        };
                        let (t, src) = ams2_reader.poll(
                            active_game_is_running,
                            &vjoy_ffb_snap,
                            &current_ds_state,
                            st.normalized_steer,
                            use_mouse_kb,
                            &cfg.leds,
                            dt,
                        );
                        ams2_telem_src = src;
                        live_telemetry_status_cz = if use_mouse_kb {
                            "Emulace".to_string()
                        } else {
                            src.label_cz().to_string()
                        };
                        (t, eff_max, lock, st)
                    }
                    TelemetryDriverKind::CodemastersF1Udp => {
                        let eff_max = cfg.steering.max_angle_deg;
                        let base_lock = active_def
                            .default_profile
                            .in_game_steer_lock_deg
                            .max(cfg.steering.in_game_steer_lock_deg.min(360.0));
                        let lock = match cfg.steering.scale_mode {
                            SteeringScaleMode::OneToOneWithGame => base_lock.max(eff_max),
                            SteeringScaleMode::FullLockMapped => eff_max,
                        };
                        let st = if current_ds_state.connected {
                            sphere.update(&current_ds_state, &cfg.steering, eff_max, lock, dt)
                        } else {
                            SteeringTelemetryOut::default()
                        };
                        let port = active_def.udp_port.unwrap_or(F1_DEFAULT_UDP_PORT);
                        let (t, src) = f1_reader.poll(
                            active_game_is_running,
                            port,
                            &vjoy_ffb_snap,
                            &current_ds_state,
                            st.normalized_steer,
                            use_mouse_kb,
                            &cfg.leds,
                            dt,
                        );
                        f1_telem_src = src;
                        live_telemetry_status_cz = if use_mouse_kb {
                            "Emulace".to_string()
                        } else {
                            src.label_cz().to_string()
                        };
                        (t, eff_max, lock, st)
                    }
                    TelemetryDriverKind::OutGaugeUdp => {
                        let eff_max = cfg.steering.max_angle_deg;
                        let lock = match cfg.steering.scale_mode {
                            SteeringScaleMode::OneToOneWithGame => {
                                cfg.steering.in_game_steer_lock_deg.max(eff_max)
                            }
                            SteeringScaleMode::FullLockMapped => eff_max,
                        };
                        let st = if current_ds_state.connected {
                            sphere.update(&current_ds_state, &cfg.steering, eff_max, lock, dt)
                        } else {
                            SteeringTelemetryOut::default()
                        };
                        let port = active_def.udp_port.unwrap_or(DEFAULT_OUTGAUGE_PORT);
                        let (t, src) = outgauge_reader.poll(
                            active_game_is_running,
                            port,
                            &vjoy_ffb_snap,
                            &current_ds_state,
                            st.normalized_steer,
                            use_mouse_kb,
                            &cfg.leds,
                            dt,
                        );
                        outgauge_telem_src = src;
                        live_telemetry_status_cz = if use_mouse_kb {
                            "Emulace".to_string()
                        } else {
                            src.label_cz().to_string()
                        };
                        (t, eff_max, lock, st)
                    }
                    TelemetryDriverKind::DirectInputFfb => {
                        let eff_max = cfg.steering.max_angle_deg;
                        let lock = match cfg.steering.scale_mode {
                            SteeringScaleMode::OneToOneWithGame => {
                                cfg.steering.in_game_steer_lock_deg.max(eff_max)
                            }
                            SteeringScaleMode::FullLockMapped => eff_max,
                        };
                        let st = if current_ds_state.connected {
                            sphere.update(&current_ds_state, &cfg.steering, eff_max, lock, dt)
                        } else {
                            SteeringTelemetryOut::default()
                        };
                        let (t, src) = qd_synth.step(
                            &vjoy_ffb_snap,
                            &current_ds_state,
                            st.normalized_steer,
                            active_game_is_running,
                            use_mouse_kb,
                            &cfg.leds,
                            dt,
                        );
                        qd_rpm_src = src;
                        live_telemetry_status_cz = if use_mouse_kb {
                            "Emulace".to_string()
                        } else if vjoy_ffb_snap.active_recently {
                            "Živá (DirectInput FFB)".to_string()
                        } else if vjoy.ffb_supported && vjoy.acquired {
                            "Připraveno (FFB)".to_string()
                        } else if vjoy.driver_installed {
                            "vJoy bez FFB".to_string()
                        } else {
                            "Chybí vJoy".to_string()
                        };
                        (t, eff_max, lock, st)
                    }
                }
            };

        let estop = emergency_stop.load(Ordering::Relaxed);

        // 5. Odeslání výstupu (primárně 16-bit FFB volant vJoy s rozložením dle katalogu, nebo záložně Win32 Myš + Klávesnice)
        let vjoy_frame = vjoy.update_and_send(
            active_def.uses_godot_sdl_vjoy_layout(),
            steer_out.normalized_steer,
            &current_ds_state,
            &cfg.mapping,
            dt,
        );
        mouse_kb.update_and_send(
            use_mouse_kb && !estop,
            steer_out.wheel_angle_deg,
            steer_out.clutch_suppressed,
            steer_out.recentered_just_now,
            &current_ds_state,
            &cfg.mapping,
            dt,
        );

        // 6. Výpočet adaptivních triggerů a tepelné ochrany motůrků
        let park_triggers = telemetry.acc_process_running && telemetry.in_menu_or_parked;
        let trig_out = triggers.update(
            current_ds_state.l2,
            current_ds_state.r2,
            telemetry.abs_active,
            telemetry.rear_slip_or_tc,
            park_triggers,
            estop,
            &cfg.triggers,
            dt,
        );

        // 7. Výpočet vibrací v rukojetích (Soft-Lock + obrubníky/FFB Sine + smyk + přeřazení)
        let rpm_ratio = if telemetry.max_rpm > 500 {
            telemetry.rpm as f32 / telemetry.max_rpm as f32
        } else {
            0.0
        };
        let haptics_out = haptics.update(
            steer_out.over_lock_ratio_left,
            steer_out.over_lock_ratio_right,
            steer_out.recentered_just_now,
            telemetry.kerb_left,
            telemetry.kerb_right,
            telemetry.max_wheel_slip,
            telemetry.gear,
            rpm_ratio,
            telemetry.speed_kmh,
            !telemetry.is_live_on_track,
            estop,
            &cfg.haptics,
            dt,
        );

        // 8. Výpočet telemetrických LEDek (2× boční RGB + 5× spodní bílé LED)
        let led_out = leds.update(
            telemetry.rpm,
            telemetry.max_rpm,
            telemetry.abs_active,
            telemetry.max_wheel_slip,
            telemetry.flag,
            &cfg.leds,
            dt,
        );

        // 9. Odeslání uceleného HID Output paketu do DualSense
        if estop {
            ds_usb.send_emergency_zero();
        } else if current_ds_state.connected {
            let mute_led = if steer_out.clutch_suppressed { 1 } else { 0 };
            let out_frame = DualSenseOutputFrame {
                rumble_left_heavy: haptics_out.left_heavy,
                rumble_right_light: haptics_out.right_light,
                left_trigger_l2: trig_out.l2_cmd,
                right_trigger_r2: trig_out.r2_cmd,
                rgb: led_out.side_rgb,
                player_leds_mask_5bit: led_out.player_leds_mask_5bit,
                mute_led_mode: mute_led,
            };
            ds_usb.send_output(&out_frame);
        }

        // 10. Aktualizace sdíleného snímku pro 60 FPS GUI
        graph_sample_timer += dt;
        let record_graph = graph_sample_timer >= 0.10;
        if record_graph {
            graph_sample_timer = 0.0;
        }

        if let Ok(mut guard) = snapshot.try_lock() {
            guard.dualsense = current_ds_state;
            guard.steering = steer_out;
            guard.effective_max_angle_deg = effective_max_angle;
            guard.active_in_game_steer_lock_deg = active_in_game_steer_lock;
            guard.telemetry = telemetry;
            guard.triggers = trig_out;
            guard.haptics = haptics_out;
            guard.leds = led_out;
            guard.vjoy_frame = vjoy_frame;
            guard.vjoy_installed = vjoy.driver_installed;
            guard.vjoy_acquired = vjoy.acquired;
            guard.vjoy_ffb_supported = vjoy.ffb_supported;
            guard.vjoy_ffb_active = vjoy_ffb_snap.active_recently;
            guard.vjoy_status.clone_from(&vjoy.status_text);
            guard.bind_helper = vjoy.bind_helper_status();
            guard.hidhide_installed = hidhide.is_installed;
            guard.hidhide_cloaked = hidhide.is_cloaking_active;
            guard.hidhide_status.clone_from(&hidhide.status_message);
            guard.displayed_game = displayed_game;
            guard.active_game_def = Some(active_def);
            guard.acc_running = acc_running;
            guard.catalog_total_games = catalog.games.len();
            guard.catalog_custom_games = catalog.custom_games_count;
            guard.live_telemetry_status_cz = live_telemetry_status_cz;
            guard.auto_profile_switch_gen = auto_profile_switch_gen;
            guard.auto_profile_index = auto_profile_index;
            guard
                .auto_switched_game_id
                .clone_from(&auto_switched_game_id);
            guard.acc_game_info = game_info.clone();
            guard.quickdrive_game_info = quickdrive_info.clone();
            guard.quickdrive_rpm_source = qd_rpm_src;
            guard.ams2_telemetry_source = ams2_telem_src;
            guard.f1_telemetry_source = f1_telem_src;
            guard.outgauge_telemetry_source = outgauge_telem_src;
            guard.mouse_kb_active = mouse_kb.actively_injecting;
            guard.loop_rate_hz = smoothed_hz;
            if let Some(msg) = notice_msg.take() {
                guard.last_notice = Some(msg);
            }
            if record_graph {
                if guard.history_l2_heat.len() >= 180 {
                    guard.history_l2_heat.pop_front();
                }
                if guard.history_l2_cap.len() >= 180 {
                    guard.history_l2_cap.pop_front();
                }
                guard
                    .history_l2_heat
                    .push_back(trig_out.l2_status.estimated_heat_pct);
                guard
                    .history_l2_cap
                    .push_back(trig_out.l2_status.current_power_cap_pct);
            }
        }

        let elapsed = now.elapsed();
        if elapsed < Duration::from_millis(4) {
            thread::sleep(Duration::from_millis(4) - elapsed);
        }
    }

    mouse_kb.release_all_if_needed();
    ds_usb.send_emergency_zero();
}
