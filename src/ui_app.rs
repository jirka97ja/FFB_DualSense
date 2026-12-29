use crate::config::{
    AppConfig, BrakeCurvePreset, CornerStyle, DualSenseInputId, GyroClutchMode, OutputBackendMode,
    SteeringScaleMode, UiThemePreset,
};
use crate::driver_installer::{
    configure_vjoy_device_elevated, install_missing_drivers_blocking, DriverInstallProgress,
};
use crate::engine::{EngineCommand, RealtimeEngineHandle, SharedEngineSnapshot};
use crate::game_catalog::{GameCatalog, TelemetryDriverKind};
use crate::hid_dualsense::DualSenseInputState;
use crate::led_engine::{LedOutputState, TelemetryLedEngine, TrackFlag};
use crate::profile_io::{
    export_active_profile_to_file, export_full_backup_to_file, import_from_file,
    open_config_folder_in_explorer, pick_open_json_path, pick_save_json_path,
    sanitize_filename_stem, ImportOutcome,
};
use crate::telemetry_acc::DemoTelemetrySimulator;
use crate::ui_widgets::{
    apply_palette_to_egui, draw_clean_curve_editor, draw_clean_led_preview,
    draw_clean_slider_in_rect, draw_clean_wheel_ring, draw_g2_button, draw_gear_icon,
    draw_help_tip, draw_hq_circle, draw_nav_icon, draw_palette_icon, draw_pill_switch,
    draw_vector_win_button, draw_visual_corner_selector, draw_visual_dualsense_picker,
    g2_card_frame, handle_borderless_resize_edges, install_crisp_fonts_and_tessellation,
    lerp_color, paint_rounded_rect, UiPalette, WinCtrlIcon,
};
use crate::updater::{
    check_for_updates_blocking, check_for_updates_with_mode, download_installer_blocking,
    launch_installer_and_exit, UpdateCheckState, CURRENT_APP_VERSION,
};
use crate::virtual_wheel::BindHelperTarget;

use egui::{Align2, Color32, CursorIcon, FontId, Id, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Home,
    Wheel,
    PedalsHaptics,
    Leds,
}

impl NavTab {
    const ALL: &'static [NavTab] = &[
        Self::Home,
        Self::Wheel,
        Self::PedalsHaptics,
        Self::Leds,
    ];

    fn index(self) -> usize {
        match self {
            Self::Home => 0,
            Self::Wheel => 1,
            Self::PedalsHaptics => 2,
            Self::Leds => 3,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Home => "Domů",
            Self::Wheel => "Volant",
            Self::PedalsHaptics => "Pedály & Vibrace",
            Self::Leds => "LED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TriggerEditSubTab {
    BrakeL2,
    ThrottleR2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MacroTargetField {
    ShiftDown,
    ShiftUp,
    QuickRecenter,
    GyroClutch,
}

impl MacroTargetField {
    fn title_cz(self) -> &'static str {
        match self {
            Self::ShiftDown => "Podřazení",
            Self::ShiftUp => "Řazení nahoru",
            Self::QuickRecenter => "Vycentrování volantu",
            Self::GyroClutch => "Gyro spojka",
        }
    }
}

pub struct DualSenseFfbApp {
    cfg: AppConfig,
    game_catalog: GameCatalog,
    applied_theme: UiThemePreset,
    applied_corners: CornerStyle,
    applied_scale: f32,
    demo_sim: DemoTelemetrySimulator,
    engine: RealtimeEngineHandle,

    active_tab: NavTab,
    trigger_subtab: TriggerEditSubTab,
    is_maximized: bool,
    is_mini_mode: bool,

    adv_wheel_open: bool,
    adv_pedals_open: bool,
    adv_leds_open: bool,

    show_demo_modal: bool,
    show_settings_modal: bool,
    macro_picker_target: Option<MacroTargetField>,
    macro_capture_armed: bool,

    adding_profile: bool,
    new_profile_name: String,

    led_preview_rpm_pct: f32,
    led_preview_engine: TelemetryLedEngine,

    last_ui_frame: Instant,
    smoothed_wheel_deg: f32,
    smoothed_l2: f32,
    smoothed_r2: f32,

    updater_state: Arc<Mutex<UpdateCheckState>>,
    driver_install_state: Arc<Mutex<DriverInstallProgress>>,
    startup_ticks: u32,
    auto_driver_check_done: bool,
    startup_update_check_done: bool,
    notified_update_version: Option<String>,
    driver_refresh_sent_after_install: bool,
    last_applied_auto_profile_gen: u64,
    toast_notice: Option<(String, Instant)>,
}

impl DualSenseFfbApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_crisp_fonts_and_tessellation(&cc.egui_ctx);

        let game_catalog = GameCatalog::load();
        let mut cfg = AppConfig::load_or_default();
        if cfg.system.ui_scale < 0.85 || cfg.system.ui_scale > 1.45 {
            cfg.system.ui_scale = 1.0;
        }
        let applied_theme = cfg.system.ui_theme;
        let applied_corners = cfg.system.corner_style;
        let applied_scale = cfg.system.ui_scale;
        let pal = UiPalette::from_preset(applied_theme);
        cc.egui_ctx.set_zoom_factor(applied_scale);
        apply_palette_to_egui(&cc.egui_ctx, &pal, applied_corners);

        let engine = RealtimeEngineHandle::spawn(cfg.clone());

        Self {
            cfg,
            game_catalog,
            applied_theme,
            applied_corners,
            applied_scale,
            demo_sim: DemoTelemetrySimulator::default(),
            engine,
            active_tab: NavTab::Home,
            trigger_subtab: TriggerEditSubTab::BrakeL2,
            is_maximized: false,
            is_mini_mode: false,
            adv_wheel_open: false,
            adv_pedals_open: false,
            adv_leds_open: false,
            show_demo_modal: false,
            show_settings_modal: false,
            macro_picker_target: None,
            macro_capture_armed: false,
            adding_profile: false,
            new_profile_name: String::new(),
            led_preview_rpm_pct: 84.0,
            led_preview_engine: TelemetryLedEngine::new(),
            last_ui_frame: Instant::now(),
            smoothed_wheel_deg: 0.0,
            smoothed_l2: 0.0,
            smoothed_r2: 0.0,
            updater_state: Arc::new(Mutex::new(UpdateCheckState::Idle)),
            driver_install_state: Arc::new(Mutex::new(DriverInstallProgress::Idle)),
            startup_ticks: 0,
            auto_driver_check_done: false,
            startup_update_check_done: false,
            notified_update_version: None,
            driver_refresh_sent_after_install: false,
            last_applied_auto_profile_gen: 0,
            toast_notice: None,
        }
    }

    fn push_cfg(&mut self) {
        let _ = self.cfg.save();
        self.engine
            .send(EngineCommand::UpdateConfig(Box::new(self.cfg.clone())));
    }

    fn push_demo(&mut self) {
        self.engine
            .send(EngineCommand::UpdateDemoSim(self.demo_sim.clone()));
    }

    /// Okamžitě vypne Demo simulaci i všechny vynucené efekty a vlajky
    fn stop_demo_now(&mut self) {
        self.demo_sim = DemoTelemetrySimulator::default();
        self.engine.send(EngineCommand::StopDemoImmediate);
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast_notice = Some((msg.into(), Instant::now()));
    }

    fn toggle_mini_mode(&mut self, ctx: &egui::Context) {
        if self.is_maximized {
            self.is_maximized = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        }
        self.is_mini_mode = !self.is_mini_mode;
        if self.is_mini_mode {
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(Vec2::new(410.0, 168.0)));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(440.0, 174.0)));
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(1060.0, 670.0)));
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(Vec2::new(760.0, 520.0)));
        }
    }

    fn start_driver_installation(&mut self, need_vjoy: bool, need_hidhide: bool) {
        if !need_vjoy && !need_hidhide {
            return;
        }
        let state_arc = Arc::clone(&self.driver_install_state);
        if let Ok(g) = state_arc.lock() {
            if matches!(*g, DriverInstallProgress::Running { .. }) {
                return;
            }
        }
        self.driver_refresh_sent_after_install = false;
        let vjoy_id = self.cfg.system.vjoy_device_id;

        if let Ok(mut g) = state_arc.lock() {
            *g = DriverInstallProgress::Running {
                step_message: "Stahuji a instaluji ovladače...".to_string(),
            };
        }

        std::thread::spawn(move || {
            if let Err(err) = install_missing_drivers_blocking(
                need_vjoy,
                need_hidhide,
                vjoy_id,
                Arc::clone(&state_arc),
            ) {
                if let Ok(mut g) = state_arc.lock() {
                    *g = DriverInstallProgress::Failed(err);
                }
            }
        });
    }

    fn current_macro_input(&self, field: MacroTargetField) -> DualSenseInputId {
        match field {
            MacroTargetField::ShiftDown => self.cfg.mapping.shift_down,
            MacroTargetField::ShiftUp => self.cfg.mapping.shift_up,
            MacroTargetField::QuickRecenter => self
                .cfg
                .steering
                .recenter_macro
                .first()
                .copied()
                .unwrap_or(DualSenseInputId::MicMute),
            MacroTargetField::GyroClutch => self
                .cfg
                .steering
                .gyro_clutch_buttons
                .first()
                .copied()
                .unwrap_or(DualSenseInputId::TouchRightTouch),
        }
    }

    fn assign_macro_input(&mut self, field: MacroTargetField, id: DualSenseInputId) {
        match field {
            MacroTargetField::ShiftDown => self.cfg.mapping.shift_down = id,
            MacroTargetField::ShiftUp => self.cfg.mapping.shift_up = id,
            MacroTargetField::QuickRecenter => self.cfg.steering.recenter_macro = vec![id],
            MacroTargetField::GyroClutch => self.cfg.steering.gyro_clutch_buttons = vec![id],
        }
        self.push_cfg();
    }
}

impl eframe::App for DualSenseFfbApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let pal = UiPalette::from_preset(self.cfg.system.ui_theme);
        if self.applied_theme != self.cfg.system.ui_theme
            || self.applied_corners != self.cfg.system.corner_style
        {
            apply_palette_to_egui(ctx, &pal, self.cfg.system.corner_style);
            self.applied_theme = self.cfg.system.ui_theme;
            self.applied_corners = self.cfg.system.corner_style;
        }
        let target_scale = self.cfg.system.ui_scale.clamp(0.90, 1.35);
        if (self.applied_scale - target_scale).abs() > 0.005 {
            ctx.set_zoom_factor(target_scale);
            self.applied_scale = target_scale;
        }
        let use_g2 = self.cfg.system.corner_style;

        let is_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if let Some(os_max) = ctx.input(|i| i.viewport().maximized) {
            self.is_maximized = os_max;
        }

        ctx.request_repaint_after(if is_minimized {
            Duration::from_millis(250)
        } else {
            Duration::from_millis(16)
        });

        let now = Instant::now();
        let ui_dt = now
            .duration_since(self.last_ui_frame)
            .as_secs_f32()
            .clamp(0.001, 0.1);
        self.last_ui_frame = now;

        let snap: SharedEngineSnapshot = if let Ok(mut guard) = self.engine.snapshot.lock() {
            if let Some(msg) = guard.last_notice.take() {
                self.toast_notice = Some((msg, now));
            }
            guard.clone()
        } else {
            SharedEngineSnapshot::default()
        };

        if snap.auto_profile_switch_gen > self.last_applied_auto_profile_gen {
            self.last_applied_auto_profile_gen = snap.auto_profile_switch_gen;
            if let Some(ref gid) = snap.auto_switched_game_id {
                self.cfg
                    .auto_select_profile_for_game_id(&self.game_catalog, gid);
            } else {
                self.cfg.select_profile(snap.auto_profile_index);
            }
            let _ = self.cfg.save();
        }

        let alpha = (ui_dt * 24.0).clamp(0.0, 1.0);
        self.smoothed_wheel_deg += (snap.steering.wheel_angle_deg - self.smoothed_wheel_deg) * alpha;
        self.smoothed_l2 += (snap.dualsense.l2 - self.smoothed_l2) * alpha;
        self.smoothed_r2 += (snap.dualsense.r2 - self.smoothed_r2) * alpha;

        self.startup_ticks = self.startup_ticks.saturating_add(1);
        if cfg!(windows)
            && self.startup_ticks == 35
            && !self.auto_driver_check_done
            && self.cfg.system.auto_install_drivers_on_startup
        {
            self.auto_driver_check_done = true;
            let miss_vjoy = !snap.vjoy_installed;
            let miss_hidhide = !snap.hidhide_installed;
            if miss_vjoy || miss_hidhide {
                self.start_driver_installation(miss_vjoy, miss_hidhide);
            }
        }

        if !self.startup_update_check_done && self.startup_ticks >= 50 {
            self.startup_update_check_done = true;
            if self.cfg.system.auto_check_updates_on_startup {
                let ep = self.cfg.system.updater_endpoint.clone();
                let st_arc = Arc::clone(&self.updater_state);
                std::thread::spawn(move || {
                    let res = check_for_updates_with_mode(&ep, true);
                    if matches!(
                        res,
                        UpdateCheckState::UpdateAvailable { .. } | UpdateCheckState::UpToDate { .. }
                    ) {
                        if let Ok(mut g) = st_arc.lock() {
                            if matches!(*g, UpdateCheckState::Idle) {
                                *g = res;
                            }
                        }
                    }
                });
            }
        }

        let discovered_update_ver = self.updater_state.lock().ok().and_then(|g| {
            if let UpdateCheckState::UpdateAvailable { ref latest_version, .. } = *g {
                Some(latest_version.clone())
            } else {
                None
            }
        });
        if let Some(ver) = discovered_update_ver {
            if self.notified_update_version.as_deref() != Some(ver.as_str()) {
                self.notified_update_version = Some(ver.clone());
                self.show_toast(format!("Dostupná aktualizace v{ver}"));
            }
        }

        let drv_progress = self
            .driver_install_state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        if let DriverInstallProgress::Completed { ref summary, .. } = drv_progress {
            if !self.driver_refresh_sent_after_install {
                self.driver_refresh_sent_after_install = true;
                self.show_toast(summary.clone());
                self.engine.send(EngineCommand::RefreshSteamAndDrivers);
            }
        }

        // 1. Horní lišta
        let topbar_h = if self.is_mini_mode { 40.0 } else { 48.0 };
        egui::TopBottomPanel::top("clean_top_bar")
            .exact_height(topbar_h)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_topbar)
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                    .inner_margin(egui::Margin::symmetric(
                        14.0,
                        if self.is_mini_mode { 5.0 } else { 7.0 },
                    )),
            )
            .show(ctx, |ui| {
                self.render_top_bar(ui, ctx, &snap, &pal, use_g2);
            });

        if self.is_mini_mode {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::none()
                        .fill(pal.bg_app)
                        .inner_margin(egui::Margin::symmetric(18.0, 14.0)),
                )
                .show(ctx, |ui| {
                    self.render_mini_mode_body(ui, &snap, &pal);
                });
            return;
        }

        // 2. Levý sloupec (4 sekce + Profily)
        egui::SidePanel::left("clean_left_sidebar")
            .resizable(false)
            .exact_width(214.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_sidebar)
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                    .inner_margin(egui::Margin::symmetric(12.0, 14.0)),
            )
            .show(ctx, |ui| {
                self.render_left_sidebar(ui, &pal, use_g2);
            });

        // 3. Hlavní obsahová plocha (s pravým okrajem pro plovoucí scrollbar)
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_app)
                    .inner_margin(egui::Margin {
                        left: 22.0,
                        right: 26.0,
                        top: 20.0,
                        bottom: 20.0,
                    }),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Vnitřní rezerva vpravo, aby plovoucí scrollbar nikdy nezasáhl do karet
                        ui.set_width((ui.available_width() - 6.0).max(200.0));

                        match self.active_tab {
                            NavTab::Home => {
                                self.render_tab_home(ui, &snap, &drv_progress, &pal, use_g2)
                            }
                            NavTab::Wheel => self.render_tab_wheel(ui, &snap, &pal, use_g2),
                            NavTab::PedalsHaptics => {
                                self.render_tab_pedals_haptics(ui, &snap, &pal, use_g2)
                            }
                            NavTab::Leds => self.render_tab_leds(ui, &snap, ui_dt, &pal, use_g2),
                        }
                    });

                if let Some((ref msg, ts)) = self.toast_notice {
                    let age = now.duration_since(ts).as_secs_f32();
                    if age < 3.5 {
                        let fade = ((3.5 - age) / 0.4).clamp(0.0, 1.0);
                        egui::Area::new(Id::new("clean_toast_area"))
                            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -16.0))
                            .interactable(false)
                            .show(ctx, |ui| {
                                let bg = Color32::from_rgba_unmultiplied(
                                    pal.bg_card.r(),
                                    pal.bg_card.g(),
                                    pal.bg_card.b(),
                                    (238.0 * fade) as u8,
                                );
                                g2_card_frame(
                                    ui,
                                    &pal,
                                    use_g2,
                                    9.0,
                                    egui::Margin::symmetric(12.0, 8.0),
                                    bg,
                                    Some(pal.border_card),
                                    |ui| {
                                        ui.label(
                                            RichText::new(msg).size(12.0).color(pal.text_primary),
                                        );
                                    },
                                );
                            });
                    } else {
                        self.toast_notice = None;
                    }
                }
            });

        // 4. Modální okna
        self.render_modals(ctx, &snap, &drv_progress, &pal, use_g2);

        // 5. Změna velikosti okna za všechny hrany i rohy
        handle_borderless_resize_edges(ctx, self.is_maximized, self.is_mini_mode, &pal);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.cfg.save();
        self.engine.shutdown();
    }
}

impl DualSenseFfbApp {
    fn render_top_bar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        snap: &SharedEngineSnapshot,
        pal: &UiPalette,
        use_g2: CornerStyle,
    ) {
        let bar_rect = ui.max_rect();
        let mut buttons_left_x = bar_rect.right();

        ui.horizontal_centered(|ui| {
            ui.label(
                RichText::new("DualSense FFB")
                    .size(if self.is_mini_mode { 13.2 } else { 14.0 })
                    .strong()
                    .color(pal.text_bright),
            );

            if !self.is_mini_mode {
                ui.add_space(10.0);
                let (ds_col, ds_label) = if snap.dualsense.connected {
                    (
                        pal.dot_ok,
                        format!("USB · {} %", snap.dualsense.battery_pct),
                    )
                } else {
                    (pal.text_dim, "Odpojeno".to_string())
                };
                draw_status_dot_text(ui, ds_col, &ds_label, pal);

                ui.add_space(8.0);
                let (game_col, game_label) = if self.demo_sim.enabled {
                    (pal.dot_warn, "Demo běží".to_string())
                } else {
                    match snap.displayed_game {
                        None => (pal.text_dim, "Nic nehraješ".to_string()),
                        Some(ref game) => (pal.dot_ok, format!("{} živě", game.short_title)),
                    }
                };
                draw_status_dot_text(ui, game_col, &game_label, pal);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Vektorové tlačítko Zavřít (×)
                if draw_vector_win_button(ui, WinCtrlIcon::Close, true, pal, use_g2)
                    .on_hover_text("Zavřít")
                    .clicked()
                {
                    let _ = self.cfg.save();
                    self.engine.shutdown();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }

                // Vektorové tlačítko Maximalizovat (□) – pouze v plném režimu
                if !self.is_mini_mode
                    && draw_vector_win_button(
                        ui,
                        WinCtrlIcon::Maximize {
                            is_maximized: self.is_maximized,
                        },
                        true,
                        pal,
                        use_g2,
                    )
                    .on_hover_text("Maximalizovat / Obnovit")
                    .clicked()
                {
                    let next = !self.is_maximized;
                    self.is_maximized = next;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(next));
                }

                // Vektorové tlačítko Minimalizovat (—)
                if draw_vector_win_button(ui, WinCtrlIcon::Minimize, true, pal, use_g2)
                    .on_hover_text("Minimalizovat")
                    .clicked()
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }

                ui.add_space(3.0);
                let sep_top = ui.max_rect().top() + 5.0;
                let sep_bot = ui.max_rect().bottom() - 5.0;
                let sep_x = ui.cursor().right();
                ui.painter().line_segment(
                    [Pos2::new(sep_x, sep_top), Pos2::new(sep_x, sep_bot)],
                    Stroke::new(1.0_f32, pal.border_subtle),
                );
                ui.add_space(6.0);

                if !self.is_mini_mode {
                    // Tlačítko Nastavení (⚙)
                    let (gear_rect, gear_resp) =
                        ui.allocate_exact_size(Vec2::new(30.0, 28.0), Sense::click());
                    let g_fill = if gear_resp.hovered() {
                        pal.bg_btn_hover
                    } else {
                        pal.bg_btn
                    };
                    paint_rounded_rect(ui.painter(), gear_rect, 7.5, g_fill, Stroke::NONE, use_g2);
                    draw_gear_icon(
                        ui.painter(),
                        gear_rect.center(),
                        if gear_resp.hovered() {
                            pal.text_bright
                        } else {
                            pal.text_primary
                        },
                    );
                    if gear_resp.hovered() {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if gear_resp.on_hover_text("Nastavení a vzhled").clicked() {
                        self.show_settings_modal = true;
                    }

                    // Rychlé přepnutí 4 designů jedním klikem
                    let (pal_rect, pal_resp) =
                        ui.allocate_exact_size(Vec2::new(30.0, 28.0), Sense::click());
                    let p_fill = if pal_resp.hovered() {
                        pal.bg_btn_hover
                    } else {
                        pal.bg_btn
                    };
                    paint_rounded_rect(ui.painter(), pal_rect, 7.5, p_fill, Stroke::NONE, use_g2);
                    draw_palette_icon(
                        ui.painter(),
                        pal_rect.center(),
                        pal.accent,
                        if pal_resp.hovered() {
                            pal.text_bright
                        } else {
                            pal.text_primary
                        },
                    );
                    if pal_resp.hovered() {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if pal_resp
                        .on_hover_text(format!(
                            "Přepnout design (nyní: {})",
                            self.cfg.system.ui_theme.label_cz()
                        ))
                        .clicked()
                    {
                        self.cfg.system.ui_theme = self.cfg.system.ui_theme.next();
                        let _ = self.cfg.save();
                    }

                    // Upozornění na dostupnou aktualizaci přímo v horní liště
                    let upd_badge_lbl = self.updater_state.lock().ok().and_then(|g| match &*g {
                        UpdateCheckState::UpdateAvailable { latest_version, .. } => {
                            Some(format!("Aktualizace v{latest_version}"))
                        }
                        UpdateCheckState::ReadyToInstall { .. } => {
                            Some("Instalovat aktualizaci".to_string())
                        }
                        _ => None,
                    });
                    if let Some(badge_txt) = upd_badge_lbl {
                        let bw = (badge_txt.chars().count() as f32 * 6.8 + 18.0).clamp(112.0, 154.0);
                        if draw_g2_button(
                            ui,
                            &badge_txt,
                            Vec2::new(bw, 28.0),
                            true,
                            false,
                            true,
                            pal,
                            use_g2,
                        )
                        .on_hover_text("Otevřít aktualizace v Nastavení")
                        .clicked()
                        {
                            self.show_settings_modal = true;
                        }
                    }
                }

                // Tlačítko Mini / Plné okno
                let mini_lbl = if self.is_mini_mode {
                    "Plné okno"
                } else {
                    "Mini"
                };
                if draw_g2_button(
                    ui,
                    mini_lbl,
                    Vec2::new(if self.is_mini_mode { 76.0 } else { 52.0 }, 28.0),
                    false,
                    self.is_mini_mode,
                    true,
                    pal,
                    use_g2,
                )
                .on_hover_text(if self.is_mini_mode {
                    "Návrat do plného okna"
                } else {
                    "Kompaktní okno na druhý monitor"
                })
                .clicked()
                {
                    self.toggle_mini_mode(ctx);
                }

                if !self.is_mini_mode {
                    // Tlačítko Demo test (pokud Demo běží, 1 klik ho okamžitě zastaví!)
                    let demo_lbl = if self.demo_sim.enabled {
                        "Zastavit Demo"
                    } else {
                        "Demo test"
                    };
                    if draw_g2_button(
                        ui,
                        demo_lbl,
                        Vec2::new(92.0, 28.0),
                        self.demo_sim.enabled,
                        false,
                        true,
                        pal,
                        use_g2,
                    )
                    .clicked()
                    {
                        if self.demo_sim.enabled {
                            self.stop_demo_now();
                            self.show_demo_modal = false;
                        } else {
                            self.show_demo_modal = true;
                        }
                    }

                    if draw_g2_button(
                        ui,
                        "Vycentrovat",
                        Vec2::new(88.0, 28.0),
                        false,
                        false,
                        true,
                        pal,
                        use_g2,
                    )
                    .clicked()
                    {
                        self.engine.send(EngineCommand::CalibrateCenterNow {
                            update_pitch: true,
                        });
                    }
                }

                buttons_left_x = ui.cursor().right();
            });
        });

        // Celá volná plocha horní lišty přetahuje okno mezi monitory
        let drag_width = (buttons_left_x - bar_rect.left() - 6.0).max(60.0);
        let drag_rect = Rect::from_min_size(bar_rect.min, Vec2::new(drag_width, bar_rect.height()));
        let drag_resp = ui.interact(
            drag_rect,
            ui.id().with("full_titlebar_drag_zone"),
            Sense::click_and_drag(),
        );
        if drag_resp.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if !self.is_mini_mode && drag_resp.double_clicked() {
            let next = !self.is_maximized;
            self.is_maximized = next;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(next));
        }
    }

    // OPRAVENÝ MINI REŽIM: dostatečná výška, čisté zarovnání, žádné oříznutí Plyn 0 %
    fn render_mini_mode_body(
        &mut self,
        ui: &mut egui::Ui,
        snap: &SharedEngineSnapshot,
        pal: &UiPalette,
    ) {
        ui.columns(2, |cols| {
            cols[0].horizontal_centered(|ui| {
                draw_clean_wheel_ring(
                    ui,
                    self.smoothed_wheel_deg,
                    snap.steering.estimated_in_game_angle_deg,
                    snap.effective_max_angle_deg,
                    snap.steering.clutch_suppressed,
                    true,
                    pal,
                );
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.add_space(18.0);
                    let deg = self.smoothed_wheel_deg.round() as i32;
                    ui.label(
                        RichText::new(if deg > 0 {
                            format!("+{deg}°")
                        } else {
                            format!("{deg}°")
                        })
                        .size(20.0)
                        .strong()
                        .color(pal.text_bright),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {:.0}°",
                            self.cfg.system.active_profile_name, snap.effective_max_angle_deg
                        ))
                        .size(11.5)
                        .color(pal.text_muted),
                    );
                });
            });

            cols[1].vertical(|ui| {
                ui.add_space(10.0);
                draw_slim_bar(ui, "Brzda", self.smoothed_l2, pal);
                ui.add_space(12.0);
                draw_slim_bar(ui, "Plyn", self.smoothed_r2, pal);
            });
        });
    }

    fn render_left_sidebar(&mut self, ui: &mut egui::Ui, pal: &UiPalette, use_g2: CornerStyle) {
        let item_h = 38.0;
        let item_gap = 4.0;
        let nav_total_h =
            NavTab::ALL.len() as f32 * item_h + (NavTab::ALL.len() - 1) as f32 * item_gap;
        let (nav_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), nav_total_h), Sense::hover());

        let anim_idx = ui.ctx().animate_value_with_time(
            Id::new("sidebar_sliding_pill"),
            self.active_tab.index() as f32,
            0.18,
        );
        let pill_y = nav_rect.top() + anim_idx * (item_h + item_gap);
        let pill_rect = Rect::from_min_size(
            Pos2::new(nav_rect.left(), pill_y),
            Vec2::new(nav_rect.width(), item_h),
        );
        paint_rounded_rect(ui.painter(), pill_rect, 8.5, pal.bg_btn, Stroke::NONE, use_g2);

        for &tab in NavTab::ALL {
            let idx = tab.index();
            let row_y = nav_rect.top() + idx as f32 * (item_h + item_gap);
            let row_rect = Rect::from_min_size(
                Pos2::new(nav_rect.left(), row_y),
                Vec2::new(nav_rect.width(), item_h),
            );
            let resp = ui.interact(row_rect, ui.id().with(("nav_tab", idx)), Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.active_tab = tab;
            }

            let selected = self.active_tab == tab;
            let fg = if selected {
                pal.text_bright
            } else if resp.hovered() {
                pal.text_primary
            } else {
                pal.text_muted
            };

            draw_nav_icon(
                ui.painter(),
                Pos2::new(row_rect.left() + 19.0, row_rect.center().y),
                idx,
                fg,
            );
            ui.painter().text(
                Pos2::new(row_rect.left() + 38.0, row_rect.center().y),
                Align2::LEFT_CENTER,
                tab.title(),
                FontId::proportional(13.2),
                fg,
            );
        }

        ui.add_space(12.0);
        draw_hairline(ui, pal);
        ui.add_space(12.0);

        // Profily v levém sloupci
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("PROFILY")
                    .size(10.8)
                    .strong()
                    .color(pal.text_dim),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if draw_g2_button(
                    ui,
                    "+",
                    Vec2::new(24.0, 22.0),
                    false,
                    false,
                    true,
                    pal,
                    use_g2,
                )
                .on_hover_text("Přidat nový profil")
                .clicked()
                {
                    self.adding_profile = !self.adding_profile;
                    if self.adding_profile {
                        self.new_profile_name.clear();
                    }
                }
            });
        });

        ui.add_space(4.0);

        if self.adding_profile {
            g2_card_frame(
                ui,
                pal,
                use_g2,
                8.5,
                egui::Margin::same(6.0),
                pal.bg_subcard,
                Some(pal.border_card),
                |ui| {
                    ui.horizontal(|ui| {
                        let edit = egui::TextEdit::singleline(&mut self.new_profile_name)
                            .hint_text("Název profilu...")
                            .desired_width(114.0);
                        let resp = ui.add(edit);
                        let enter_pressed =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if draw_g2_button(
                            ui,
                            "OK",
                            Vec2::new(34.0, 24.0),
                            true,
                            false,
                            true,
                            pal,
                            use_g2,
                        )
                        .clicked()
                            || enter_pressed
                        {
                            let name = self.new_profile_name.trim().to_string();
                            if !name.is_empty() {
                                self.cfg.add_profile_from_current(name);
                                self.adding_profile = false;
                                self.push_cfg();
                            }
                        }
                    });
                },
            );
            ui.add_space(4.0);
        }

        let mut switch_to: Option<usize> = None;
        let mut delete_idx: Option<usize> = None;
        let can_delete = self.cfg.profiles.len() > 1;
        let active_idx = self.cfg.active_profile_index;
        let row_h = 32.0_f32;
        let row_gap = 3.0_f32;

        let anim_prof_idx = ui.ctx().animate_value_with_time(
            Id::new("profiles_sliding_pill"),
            active_idx as f32,
            0.16,
        );

        egui::ScrollArea::vertical()
            .id_salt("profiles_sidebar_scroll")
            .drag_to_scroll(false)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = row_gap;
                let list_top = ui.cursor().top();
                let list_left = ui.cursor().left();
                let list_w = ui.available_width();

                if !self.cfg.profiles.is_empty() {
                    let pill_y = list_top + anim_prof_idx * (row_h + row_gap);
                    let pill_rect =
                        Rect::from_min_size(Pos2::new(list_left, pill_y), Vec2::new(list_w, row_h));
                    let fill = Color32::from_rgba_unmultiplied(
                        pal.accent.r(),
                        pal.accent.g(),
                        pal.accent.b(),
                        32,
                    );
                    paint_rounded_rect(ui.painter(), pill_rect, 7.5, fill, Stroke::NONE, use_g2);
                }

                for (idx, prof) in self.cfg.profiles.iter().enumerate() {
                    let is_active = idx == active_idx;
                    let (row_rect, _) =
                        ui.allocate_exact_size(Vec2::new(list_w, row_h), Sense::hover());
                    let del_rect = Rect::from_center_size(
                        Pos2::new(row_rect.right() - 14.0, row_rect.center().y),
                        Vec2::new(22.0, 22.0),
                    );
                    let sel_rect = if can_delete {
                        Rect::from_min_max(
                            row_rect.min,
                            Pos2::new(del_rect.left() - 1.0, row_rect.max.y),
                        )
                    } else {
                        row_rect
                    };

                    let sel_resp = ui.interact(
                        sel_rect,
                        ui.id().with(("profile_sel_row", idx)),
                        Sense::click(),
                    );
                    let del_resp = can_delete.then(|| {
                        ui.interact(
                            del_rect,
                            ui.id().with(("profile_del_btn", idx)),
                            Sense::click(),
                        )
                    });

                    let del_hovered = del_resp.as_ref().map(|r| r.hovered()).unwrap_or(false);
                    let row_hovered = sel_resp.hovered() || del_hovered;

                    if !is_active && row_hovered {
                        paint_rounded_rect(
                            ui.painter(),
                            row_rect,
                            7.5,
                            pal.bg_subcard,
                            Stroke::NONE,
                            use_g2,
                        );
                    }

                    let dot_col = if is_active { pal.accent } else { pal.bg_track };
                    draw_hq_circle(
                        ui.painter(),
                        Pos2::new(row_rect.left() + 12.0, row_rect.center().y),
                        3.0,
                        dot_col,
                        Stroke::NONE,
                    );

                    let text_right_limit = if can_delete && row_hovered {
                        del_rect.left() - 3.0
                    } else {
                        row_rect.right() - 6.0
                    };
                    let text_clip = Rect::from_min_max(
                        row_rect.min,
                        Pos2::new(text_right_limit.max(row_rect.left() + 30.0), row_rect.max.y),
                    );
                    ui.painter().with_clip_rect(text_clip).text(
                        Pos2::new(row_rect.left() + 23.0, row_rect.center().y),
                        Align2::LEFT_CENTER,
                        &prof.name,
                        FontId::proportional(12.3),
                        if is_active {
                            pal.text_bright
                        } else if row_hovered {
                            pal.text_primary
                        } else {
                            pal.text_muted
                        },
                    );

                    // Vektorový křížek pro smazání profilu (žádný chybějící fontový znak!)
                    if can_delete && row_hovered {
                        let xc = del_rect.center();
                        let xcol = if del_hovered {
                            pal.danger_soft
                        } else {
                            pal.text_dim
                        };
                        let xs = Stroke::new(1.35_f32, xcol);
                        ui.painter().line_segment(
                            [Pos2::new(xc.x - 3.2, xc.y - 3.2), Pos2::new(xc.x + 3.2, xc.y + 3.2)],
                            xs,
                        );
                        ui.painter().line_segment(
                            [Pos2::new(xc.x + 3.2, xc.y - 3.2), Pos2::new(xc.x - 3.2, xc.y + 3.2)],
                            xs,
                        );
                    }

                    if row_hovered {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }

                    let del_clicked = del_resp.as_ref().map(|r| r.clicked()).unwrap_or(false);
                    let released_inside_sel = ui.input(|i| {
                        i.pointer.button_released(egui::PointerButton::Primary)
                            && i.pointer
                                .press_origin()
                                .map(|p| sel_rect.contains(p))
                                .unwrap_or(false)
                            && i.pointer
                                .interact_pos()
                                .map(|p| sel_rect.contains(p))
                                .unwrap_or(false)
                    });

                    if del_clicked {
                        delete_idx = Some(idx);
                    } else if sel_resp.clicked() || released_inside_sel {
                        switch_to = Some(idx);
                    }
                }
            });

        if let Some(idx) = delete_idx {
            if self.cfg.delete_profile(idx) {
                self.push_cfg();
                self.show_toast(format!("Profil: {}", self.cfg.system.active_profile_name));
            }
        } else if let Some(idx) = switch_to {
            if self.cfg.select_profile(idx) {
                self.push_cfg();
                self.show_toast(format!(
                    "Profil: {} ({:.0}°)",
                    self.cfg.system.active_profile_name, self.cfg.steering.max_angle_deg
                ));
            }
        }
    }

    // ==================== SEKCE 1: DOMŮ ====================
    fn render_tab_home(
        &mut self,
        ui: &mut egui::Ui,
        snap: &SharedEngineSnapshot,
        drv_progress: &DriverInstallProgress,
        pal: &UiPalette,
        use_g2: CornerStyle,
    ) {
        if cfg!(windows) && !snap.vjoy_installed {
            clean_card(ui, pal, use_g2, |ui| {
                ui.horizontal(|ui| {
                    draw_status_dot_text(
                        ui,
                        pal.dot_warn,
                        "Chybí ovladač virtuálního volantu vJoy",
                        pal,
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let busy = matches!(drv_progress, DriverInstallProgress::Running { .. });
                        let lbl = if busy {
                            "Instaluji..."
                        } else {
                            "Nainstalovat ovladače"
                        };
                        if draw_g2_button(
                            ui,
                            lbl,
                            Vec2::new(155.0, 30.0),
                            true,
                            false,
                            !busy,
                            pal,
                            use_g2,
                        )
                        .clicked()
                        {
                            self.start_driver_installation(
                                !snap.vjoy_installed,
                                !snap.hidhide_installed,
                            );
                        }
                    });
                });
            });
            ui.add_space(14.0);
        }

        ui.columns(2, |cols| {
            clean_card(&mut cols[0], pal, use_g2, |ui| {
                ui.add_space(6.0);
                ui.vertical_centered(|ui| {
                    draw_clean_wheel_ring(
                        ui,
                        self.smoothed_wheel_deg,
                        snap.steering.estimated_in_game_angle_deg,
                        snap.effective_max_angle_deg,
                        snap.steering.clutch_suppressed,
                        false,
                        pal,
                    );
                });
                ui.add_space(16.0);
                draw_hairline(ui, pal);
                ui.add_space(12.0);
                ui.columns(2, |pcols| {
                    draw_slim_bar(&mut pcols[0], "Brzda", self.smoothed_l2, pal);
                    draw_slim_bar(&mut pcols[1], "Plyn", self.smoothed_r2, pal);
                });
                ui.add_space(4.0);
            });

            cols[1].vertical(|ui| {
                let mut activate_vjoy_ffb_clicked = false;

                clean_card(ui, pal, use_g2, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Hra").size(11.5).color(pal.text_dim));
                        if snap.displayed_game.is_some() {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    draw_status_dot_text(ui, pal.live_green, "Živě", pal);
                                },
                            );
                        }
                    });

                    ui.add_space(3.0);

                    let out_txt = match self.cfg.mapping.output_mode {
                        OutputBackendMode::VJoyWheel => {
                            if snap.vjoy_acquired {
                                format!("vJoy #{}", self.cfg.system.vjoy_device_id)
                            } else {
                                "vJoy nepřipojeno".to_string()
                            }
                        }
                        OutputBackendMode::MouseKeyboard => "Myš + Klávesnice".to_string(),
                    };

                    match snap.displayed_game {
                        None => {
                            ui.label(
                                RichText::new("Nic právě nehraješ")
                                    .size(15.5)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.add_space(10.0);

                            kv_row(ui, "Stav", "Čekám na spuštění hry", pal);
                            kv_row(ui, "Profil", "Přepne se automaticky", pal);
                            kv_row(ui, "Výstup", &out_txt, pal);
                        }
                        Some(ref game) => {
                            ui.label(
                                RichText::new(&game.title)
                                    .size(15.5)
                                    .strong()
                                    .color(pal.text_bright),
                            );
                            ui.add_space(10.0);

                            let use_mkb =
                                self.cfg.mapping.output_mode == OutputBackendMode::MouseKeyboard;
                            let sync_txt = match self.cfg.steering.scale_mode {
                                SteeringScaleMode::OneToOneWithGame => {
                                    format!("1:1 ({:.0}°)", snap.active_in_game_steer_lock_deg)
                                }
                                SteeringScaleMode::FullLockMapped => {
                                    format!("Plný rejd ({:.0}°)", snap.effective_max_angle_deg)
                                }
                            };

                            if game.telemetry_driver == TelemetryDriverKind::DirectInputFfb {
                                kv_row(ui, "Zpětná vazba", &snap.live_telemetry_status_cz, pal);
                                kv_row(
                                    ui,
                                    "Otáčky LED",
                                    snap.quickdrive_rpm_source.label_cz(),
                                    pal,
                                );
                            } else {
                                kv_row(ui, "Telemetrie", &snap.live_telemetry_status_cz, pal);
                                kv_row(ui, "Synchronizace", &sync_txt, pal);
                            }

                            kv_row(ui, "Výstup", &out_txt, pal);

                            if cfg!(windows)
                                && !use_mkb
                                && game.id != "acc"
                                && snap.vjoy_installed
                                && !snap.vjoy_ffb_supported
                            {
                                ui.add_space(8.0);
                                let bw = ui.available_width();
                                if draw_g2_button(
                                    ui,
                                    "Aktivovat FFB na vJoy",
                                    Vec2::new(bw, 28.0),
                                    false,
                                    false,
                                    true,
                                    pal,
                                    use_g2,
                                )
                                .clicked()
                                {
                                    activate_vjoy_ffb_clicked = true;
                                }
                            }
                        }
                    }
                });

                if activate_vjoy_ffb_clicked {
                    let dev = self.cfg.system.vjoy_device_id;
                    match configure_vjoy_device_elevated(dev) {
                        Ok(()) => {
                            self.engine.send(EngineCommand::ReconnectVJoyAfterReconfig);
                            self.show_toast("DirectInput Force Feedback na vJoy #1 aktivován.");
                        }
                        Err(e) => self.show_toast(e),
                    }
                }

                ui.add_space(14.0);

                clean_card(ui, pal, use_g2, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Aktivní profil").size(11.5).color(pal.text_dim));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(&self.cfg.system.active_profile_name)
                                    .size(12.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                        });
                    });
                    ui.add_space(8.0);
                    ui.columns(3, |scols| {
                        stat_mini_box(
                            &mut scols[0],
                            "Rozsah",
                            &format!("{:.0}°", self.cfg.steering.max_angle_deg),
                            pal,
                            use_g2,
                        );
                        stat_mini_box(
                            &mut scols[1],
                            "Strop L2",
                            &format!("{:.0} %", self.cfg.triggers.max_motor_power_pct),
                            pal,
                            use_g2,
                        );
                        stat_mini_box(
                            &mut scols[2],
                            "Haptika",
                            &format!("{:.0} %", self.cfg.haptics.master_gain * 100.0),
                            pal,
                            use_g2,
                        );
                    });
                });
            });
        });
    }

    // ==================== SEKCE 2: VOLANT ====================
    fn render_tab_wheel(
        &mut self,
        ui: &mut egui::Ui,
        snap: &SharedEngineSnapshot,
        pal: &UiPalette,
        use_g2: CornerStyle,
    ) {
        let mut changed = false;

        clean_card(ui, pal, use_g2, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Řízení")
                        .size(13.5)
                        .strong()
                        .color(pal.text_bright),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (mode, w) in [
                        (OutputBackendMode::MouseKeyboard, 114.0),
                        (OutputBackendMode::VJoyWheel, 98.0),
                    ] {
                        let active = self.cfg.mapping.output_mode == mode;
                        if draw_g2_button(
                            ui,
                            mode.label_cz(),
                            Vec2::new(w, 25.0),
                            false,
                            active,
                            true,
                            pal,
                            use_g2,
                        )
                        .clicked()
                        {
                            self.cfg.mapping.output_mode = mode;
                            changed = true;
                        }
                    }
                });
            });
            ui.add_space(10.0);

            changed |= labeled_slider_row(
                ui,
                "sl_max_angle",
                "Max. úhel",
                &mut self.cfg.steering.max_angle_deg,
                180.0..=1080.0,
                Some(10.0),
                |v| format!("{v:.0}°"),
                pal,
            );

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for deg in [260.0_f32, 360.0, 540.0, 720.0, 900.0] {
                    let active = (self.cfg.steering.max_angle_deg - deg).abs() < 1.0;
                    if draw_g2_button(
                        ui,
                        &format!("{deg:.0}°"),
                        Vec2::new(54.0, 26.0),
                        false,
                        active,
                        true,
                        pal,
                        use_g2,
                    )
                    .clicked()
                    {
                        self.cfg.steering.max_angle_deg = deg;
                        changed = true;
                    }
                }
            });

            if self.cfg.mapping.output_mode == OutputBackendMode::MouseKeyboard {
                ui.add_space(10.0);
                changed |= labeled_slider_row(
                    ui,
                    "sl_wheel_mouse_sens",
                    "Citlivost myši",
                    &mut self.cfg.mapping.mouse_sensitivity_px_per_deg,
                    2.0..=40.0,
                    Some(0.5),
                    |v| format!("{v:.1} px/°"),
                    pal,
                );
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Synchronizace 1:1")
                        .size(12.5)
                        .color(pal.text_primary),
                );
                draw_help_tip(
                    ui,
                    "Otočení ovladače v ruce odpovídá na stupeň přesně otočení volantu v kokpitu hry.",
                    pal,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut is_1to1 =
                        self.cfg.steering.scale_mode == SteeringScaleMode::OneToOneWithGame;
                    if draw_pill_switch(ui, "sw_sync_1to1", &mut is_1to1, pal) {
                        self.cfg.steering.scale_mode = if is_1to1 {
                            SteeringScaleMode::OneToOneWithGame
                        } else {
                            SteeringScaleMode::FullLockMapped
                        };
                        changed = true;
                    }
                });
            });

            ui.add_space(8.0);
            changed |= labeled_slider_row(
                ui,
                "sl_deadzone",
                "Mrtvá zóna",
                &mut self.cfg.steering.deadzone_deg,
                0.0..=5.0,
                Some(0.1),
                |v| format!("{v:.1}°"),
                pal,
            );
        });

        ui.add_space(14.0);

        clean_card(ui, pal, use_g2, |ui| {
            ui.label(
                RichText::new("Tlačítka & Makra")
                    .size(13.5)
                    .strong()
                    .color(pal.text_bright),
            );
            ui.add_space(8.0);

            let recenter_lbl = self
                .current_macro_input(MacroTargetField::QuickRecenter)
                .label_cz();
            let clutch_lbl = self
                .current_macro_input(MacroTargetField::GyroClutch)
                .label_cz();

            ui.columns(2, |cols| {
                if macro_binding_box(
                    &mut cols[0],
                    "Podřazení",
                    None,
                    self.cfg.mapping.shift_down.label_cz(),
                    pal,
                    use_g2,
                ) {
                    self.macro_picker_target = Some(MacroTargetField::ShiftDown);
                    self.macro_capture_armed = false;
                }
                cols[0].add_space(8.0);
                if macro_binding_box(
                    &mut cols[0],
                    "Vycentrování",
                    Some("Okamžitě srovná střed volantu na 0° a uloží sklon držení."),
                    recenter_lbl,
                    pal,
                    use_g2,
                ) {
                    self.macro_picker_target = Some(MacroTargetField::QuickRecenter);
                    self.macro_capture_armed = false;
                }

                if macro_binding_box(
                    &mut cols[1],
                    "Řazení nahoru",
                    None,
                    self.cfg.mapping.shift_up.label_cz(),
                    pal,
                    use_g2,
                ) {
                    self.macro_picker_target = Some(MacroTargetField::ShiftUp);
                    self.macro_capture_armed = false;
                }
                cols[1].add_space(8.0);
                if macro_binding_box(
                    &mut cols[1],
                    "Gyro spojka",
                    Some("Při podržení dočasně pozastaví gyro pro přechycení rukou."),
                    clutch_lbl,
                    pal,
                    use_g2,
                ) {
                    self.macro_picker_target = Some(MacroTargetField::GyroClutch);
                    self.macro_capture_armed = false;
                }
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Touchpad jako 4 tlačítka")
                        .size(12.5)
                        .color(pal.text_primary),
                );
                draw_help_tip(
                    ui,
                    "Rozdělí kliknutí touchpadu na 4 rohy pro ovládání MFD menu v ACC.",
                    pal,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    changed |= draw_pill_switch(
                        ui,
                        "sw_tp_box",
                        &mut self.cfg.mapping.touchpad_button_box_enabled,
                        pal,
                    );
                });
            });

            ui.add_space(10.0);
            draw_hairline(ui, pal);
            ui.add_space(9.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Rychlé přiřazení os")
                        .size(12.4)
                        .color(pal.text_primary),
                );
                draw_help_tip(
                    ui,
                    "Klikni na osu, během 3.5 s klikni ve hře na políčko přiřazení (např. Steer Left / Throttle v Automobilista 2 nebo WRC 9) a aplikace sama čistě vyšle 100% pohyb osy.",
                    pal,
                );
                if let Some(active_t) = snap.bind_helper.active_target {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if draw_g2_button(
                            ui,
                            "Zrušit",
                            Vec2::new(58.0, 22.0),
                            false,
                            false,
                            true,
                            pal,
                            use_g2,
                        )
                        .clicked()
                        {
                            self.engine.send(EngineCommand::CancelBindHelper);
                        }
                        ui.add_space(6.0);
                        let status_txt = if snap.bind_helper.countdown_sec > 0.0 {
                            format!(
                                "Přepni do hry… {:.1} s",
                                snap.bind_helper.countdown_sec
                            )
                        } else {
                            format!("Vysílám {}", active_t.label_cz())
                        };
                        ui.label(RichText::new(status_txt).size(11.6).color(pal.accent));
                    });
                }
            });

            ui.add_space(6.0);
            ui.columns(4, |bcols| {
                for (col_idx, (lbl, target)) in [
                    ("Volant L", BindHelperTarget::SteerLeftAxis),
                    ("Volant P", BindHelperTarget::SteerRightAxis),
                    ("Plyn (Rz)", BindHelperTarget::ThrottleAxis),
                    ("Brzda (Z)", BindHelperTarget::BrakeAxis),
                ]
                .into_iter()
                .enumerate()
                {
                    let is_active = snap.bind_helper.active_target == Some(target);
                    let w = bcols[col_idx].available_width();
                    if draw_g2_button(
                        &mut bcols[col_idx],
                        lbl,
                        Vec2::new(w, 26.0),
                        false,
                        is_active,
                        true,
                        pal,
                        use_g2,
                    )
                    .clicked()
                    {
                        self.engine.send(EngineCommand::StartBindHelper(target));
                    }
                }
            });
        });

        ui.add_space(14.0);

        let mut sync_acc_clicked = false;
        animated_accordion(
            ui,
            "acc_adv_wheel",
            "Pokročilé",
            &mut self.adv_wheel_open,
            pal,
            use_g2,
            |ui| {
                changed |= labeled_slider_row(
                    ui,
                    "sl_linearity",
                    "Linearita",
                    &mut self.cfg.steering.linearity_gamma,
                    0.6..=2.0,
                    Some(0.05),
                    |v| format!("{v:.2}"),
                    pal,
                );
                ui.add_space(6.0);
                changed |= labeled_slider_row(
                    ui,
                    "sl_accel_hz",
                    "Filtr vibrací",
                    &mut self.cfg.steering.accel_lowpass_hz,
                    5.0..=35.0,
                    Some(1.0),
                    |v| format!("{v:.0} Hz"),
                    pal,
                );
                ui.add_space(8.0);
                changed |= switch_row(
                    ui,
                    "sw_clamp_max",
                    "Zastavit výstup na Max. úhlu",
                    &mut self.cfg.steering.clamp_output_at_max_angle,
                    pal,
                );
                ui.add_space(6.0);
                changed |= switch_row(
                    ui,
                    "sw_auto_car_lock",
                    "Automatický úhel dle vozu",
                    &mut self.cfg.steering.auto_lock_from_car,
                    pal,
                );
                if self.cfg.mapping.output_mode == OutputBackendMode::MouseKeyboard {
                    ui.add_space(6.0);
                    changed |= switch_row(
                        ui,
                        "sw_mouse_game_only",
                        "Myš a klávesy jen v okně hry",
                        &mut self.cfg.mapping.mouse_restrict_to_game_window,
                        pal,
                    );
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Režim Gyro spojky")
                            .size(12.4)
                            .color(pal.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::ComboBox::from_id_salt("cb_clutch_mode")
                            .selected_text(match self.cfg.steering.gyro_clutch_mode {
                                GyroClutchMode::SuppressWhileHeld => "Potlačit při držení",
                                GyroClutchMode::EnableWhileHeld => "Zapnout při držení",
                                GyroClutchMode::ToggleOnPress => "Přepnout stiskem",
                            })
                            .show_ui(ui, |ui| {
                                for (m, lbl) in [
                                    (GyroClutchMode::SuppressWhileHeld, "Potlačit při držení"),
                                    (GyroClutchMode::EnableWhileHeld, "Zapnout při držení"),
                                    (GyroClutchMode::ToggleOnPress, "Přepnout stiskem"),
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.cfg.steering.gyro_clutch_mode,
                                            m,
                                            lbl,
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Steer Lock v ACC")
                            .size(12.4)
                            .color(pal.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if draw_g2_button(
                            ui,
                            "Srovnat na 900°",
                            Vec2::new(122.0, 26.0),
                            false,
                            false,
                            true,
                            pal,
                            use_g2,
                        )
                        .clicked()
                        {
                            sync_acc_clicked = true;
                        }
                    });
                });
            },
        );

        if sync_acc_clicked {
            self.cfg.steering.in_game_steer_lock_deg = 900.0;
            self.cfg.steering.scale_mode = SteeringScaleMode::OneToOneWithGame;
            changed = true;
            self.engine.send(EngineCommand::SyncAccSteerLock900Now);
        }

        if changed {
            self.push_cfg();
        }
    }

    // ==================== SEKCE 3: PEDÁLY & VIBRACE ====================
    fn render_tab_pedals_haptics(
        &mut self,
        ui: &mut egui::Ui,
        snap: &SharedEngineSnapshot,
        pal: &UiPalette,
        use_g2: CornerStyle,
    ) {
        let mut changed = false;

        clean_card(ui, pal, use_g2, |ui| {
            ui.horizontal_wrapped(|ui| {
                g2_card_frame(
                    ui,
                    pal,
                    use_g2,
                    8.5,
                    egui::Margin::same(3.0),
                    pal.bg_well,
                    None,
                    |ui| {
                        ui.set_width(184.0);
                        ui.horizontal(|ui| {
                            for (sub, lbl) in [
                                (TriggerEditSubTab::BrakeL2, "Brzda (L2)"),
                                (TriggerEditSubTab::ThrottleR2, "Plyn (R2)"),
                            ] {
                                let sel = self.trigger_subtab == sub;
                                if draw_g2_button(
                                    ui,
                                    lbl,
                                    Vec2::new(86.0, 26.0),
                                    false,
                                    sel,
                                    true,
                                    pal,
                                    use_g2,
                                )
                                .clicked()
                                {
                                    self.trigger_subtab = sub;
                                }
                            }
                        });
                    },
                );

                if self.trigger_subtab == TriggerEditSubTab::BrakeL2 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for (preset, lbl) in [
                            (BrakeCurvePreset::SoftEndurance, "Měkká"),
                            (BrakeCurvePreset::LoadCellTwoStage, "Load-Cell"),
                            (BrakeCurvePreset::Linear, "Lineární"),
                            (BrakeCurvePreset::Gt3Hydraulic, "GT3"),
                        ] {
                            if draw_g2_button(
                                ui,
                                lbl,
                                Vec2::new(56.0, 26.0),
                                false,
                                false,
                                true,
                                pal,
                                use_g2,
                            )
                            .clicked()
                            {
                                self.cfg.apply_brake_preset(preset);
                                changed = true;
                            }
                        }
                    });
                }
            });

            ui.add_space(10.0);

            match self.trigger_subtab {
                TriggerEditSubTab::BrakeL2 => {
                    changed |= draw_clean_curve_editor(
                        ui,
                        &mut self.cfg.triggers.brake_curve,
                        self.smoothed_l2,
                        snap.triggers.l2_status.current_power_cap_pct,
                        pal,
                        use_g2,
                    );
                }
                TriggerEditSubTab::ThrottleR2 => {
                    changed |= draw_clean_curve_editor(
                        ui,
                        &mut self.cfg.triggers.throttle_curve,
                        self.smoothed_r2,
                        snap.triggers.r2_status.current_power_cap_pct,
                        pal,
                        use_g2,
                    );
                }
            }

            ui.add_space(10.0);
            ui.columns(2, |cols| {
                subcard(&mut cols[0], pal, use_g2, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("ABS zpětný ráz (L2)")
                                .size(12.2)
                                .color(pal.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            changed |= draw_pill_switch(
                                ui,
                                "sw_abs_eff",
                                &mut self.cfg.triggers.abs_effect_enabled,
                                pal,
                            );
                        });
                    });
                    ui.add_space(6.0);
                    changed |= compact_pct_slider(
                        ui,
                        "sl_abs_str",
                        "Síla",
                        &mut self.cfg.triggers.abs_strength_pct,
                        15.0..=95.0,
                        pal,
                    );
                });

                subcard(&mut cols[1], pal, use_g2, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Prokluz kol (R2)")
                                .size(12.2)
                                .color(pal.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            changed |= draw_pill_switch(
                                ui,
                                "sw_tc_eff",
                                &mut self.cfg.triggers.tc_slip_effect_enabled,
                                pal,
                            );
                        });
                    });
                    ui.add_space(6.0);
                    changed |= compact_pct_slider(
                        ui,
                        "sl_tc_str",
                        "Síla",
                        &mut self.cfg.triggers.tc_strength_pct,
                        15.0..=90.0,
                        pal,
                    );
                });
            });
        });

        ui.add_space(14.0);

        clean_card(ui, pal, use_g2, |ui| {
            ui.label(
                RichText::new("Vibrace rukojetí")
                    .size(13.5)
                    .strong()
                    .color(pal.text_bright),
            );
            ui.add_space(8.0);

            changed |= gain_01_slider_row(
                ui,
                "sl_hap_master",
                "Celková síla",
                &mut self.cfg.haptics.master_gain,
                pal,
            );
            ui.add_space(4.0);
            changed |= gain_01_slider_row(
                ui,
                "sl_hap_lock",
                "Doraz volantu",
                &mut self.cfg.haptics.soft_lock_gain,
                pal,
            );
            ui.add_space(4.0);
            changed |= gain_01_slider_row(
                ui,
                "sl_hap_kerb",
                "Obrubníky",
                &mut self.cfg.haptics.kerb_gain,
                pal,
            );
            ui.add_space(4.0);
            changed |= gain_01_slider_row(
                ui,
                "sl_hap_slip",
                "Smyk kol",
                &mut self.cfg.haptics.slip_gain,
                pal,
            );
            ui.add_space(4.0);
            changed |= gain_01_slider_row(
                ui,
                "sl_hap_shift",
                "Přeřazení",
                &mut self.cfg.haptics.shift_kick_gain,
                pal,
            );
        });

        ui.add_space(14.0);

        animated_accordion(
            ui,
            "acc_adv_pedals",
            "Pokročilé · Ochrana motůrků",
            &mut self.adv_pedals_open,
            pal,
            use_g2,
            |ui| {
                changed |= labeled_slider_row(
                    ui,
                    "sl_motor_cap",
                    "Strop výkonu",
                    &mut self.cfg.triggers.max_motor_power_pct,
                    25.0..=100.0,
                    Some(1.0),
                    |v| format!("{v:.0} %"),
                    pal,
                );
                ui.add_space(6.0);
                changed |= labeled_slider_row(
                    ui,
                    "sl_hold_z1",
                    "Pokles nad 70 %",
                    &mut self.cfg.triggers.hold_zone1_reduced_pct,
                    15.0..=80.0,
                    Some(1.0),
                    |v| format!("{v:.0} %"),
                    pal,
                );
                ui.add_space(6.0);
                changed |= labeled_slider_row(
                    ui,
                    "sl_hold_z2",
                    "Pokles nad 80 %",
                    &mut self.cfg.triggers.hold_zone2_reduced_pct,
                    10.0..=65.0,
                    Some(1.0),
                    |v| format!("{v:.0} %"),
                    pal,
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Tepelná pojistka")
                            .size(12.4)
                            .color(pal.text_muted),
                    );
                    draw_help_tip(
                        ui,
                        "Při dlouhodobém zahřátí vinutí dočasně sníží odpor motůrků.",
                        pal,
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        changed |= draw_pill_switch(
                            ui,
                            "sw_therm_fuse",
                            &mut self.cfg.triggers.thermal_fuse_enabled,
                            pal,
                        );
                    });
                });
                ui.add_space(6.0);
                changed |= switch_row(
                    ui,
                    "sw_autopark",
                    "Uvolnit v pauze hry",
                    &mut self.cfg.triggers.auto_park_when_stationary,
                    pal,
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Zahřátí L2: {:.0} %   ·   Zahřátí R2: {:.0} %",
                        snap.triggers.l2_status.estimated_heat_pct,
                        snap.triggers.r2_status.estimated_heat_pct
                    ))
                    .size(11.5)
                    .color(pal.text_dim),
                );
            },
        );

        if changed {
            self.push_cfg();
        }
    }

    // ==================== SEKCE 4: LED ====================
    fn render_tab_leds(
        &mut self,
        ui: &mut egui::Ui,
        snap: &SharedEngineSnapshot,
        dt: f32,
        pal: &UiPalette,
        use_g2: CornerStyle,
    ) {
        let mut changed = false;

        let live_telem = snap.telemetry.shared_memory_connected || self.demo_sim.enabled;
        let display_leds: LedOutputState = if live_telem {
            snap.leds
        } else {
            let sim_rpm = ((self.led_preview_rpm_pct / 100.0) * 8000.0) as i32;
            self.led_preview_engine
                .update(sim_rpm, 8000, false, 0.0, TrackFlag::None, &self.cfg.leds, dt)
        };

        clean_card(ui, pal, use_g2, |ui| {
            ui.vertical_centered(|ui| {
                draw_clean_led_preview(ui, &display_leds, pal, use_g2);
            });

            if !live_telem {
                ui.add_space(6.0);
                labeled_slider_row(
                    ui,
                    "sl_led_rpm_prev",
                    "Náhled otáček",
                    &mut self.led_preview_rpm_pct,
                    50.0..=100.0,
                    Some(1.0),
                    |v| format!("{v:.0} %"),
                    pal,
                );
            }
        });

        ui.add_space(14.0);

        clean_card(ui, pal, use_g2, |ui| {
            changed |= labeled_slider_row(
                ui,
                "sl_led_bright",
                "Jas",
                &mut self.cfg.leds.brightness_pct,
                10.0..=100.0,
                Some(1.0),
                |v| format!("{v:.0} %"),
                pal,
            );
            ui.add_space(8.0);
            draw_hairline(ui, pal);
            ui.add_space(10.0);

            ui.columns(2, |cols| {
                changed |= switch_row(
                    &mut cols[0],
                    "sw_led_side_rpm",
                    "Otáčky (boční RGB)",
                    &mut self.cfg.leds.rpm_on_side_rgb,
                    pal,
                );
                cols[0].add_space(8.0);
                changed |= switch_row(
                    &mut cols[0],
                    "sw_led_abs",
                    "Blikání při ABS",
                    &mut self.cfg.leds.abs_red_blink_enabled,
                    pal,
                );
                cols[0].add_space(8.0);
                changed |= switch_row(
                    &mut cols[0],
                    "sw_led_flags",
                    "Traťové vlajky",
                    &mut self.cfg.leds.track_flags_contrast_enabled,
                    pal,
                );

                changed |= switch_row(
                    &mut cols[1],
                    "sw_led_5",
                    "Otáčky (5 spodních LED)",
                    &mut self.cfg.leds.rpm_on_5_leds_left_to_right,
                    pal,
                );
                cols[1].add_space(8.0);
                changed |= switch_row(
                    &mut cols[1],
                    "sw_led_slip",
                    "Indikace smyku",
                    &mut self.cfg.leds.slip_purple_enabled,
                    pal,
                );
            });
        });

        ui.add_space(14.0);

        animated_accordion(
            ui,
            "acc_adv_leds",
            "Pokročilé",
            &mut self.adv_leds_open,
            pal,
            use_g2,
            |ui| {
                changed |= labeled_slider_row(
                    ui,
                    "sl_rpm_start",
                    "Začátek otáčkoměru",
                    &mut self.cfg.leds.rpm_green_start_pct,
                    50.0..=88.0,
                    Some(1.0),
                    |v| format!("{v:.0} %"),
                    pal,
                );
                ui.add_space(6.0);
                changed |= labeled_slider_row(
                    ui,
                    "sl_rpm_blink",
                    "Blikání omezovače",
                    &mut self.cfg.leds.rpm_shift_blink_pct,
                    89.0..=99.5,
                    Some(0.5),
                    |v| format!("{v:.1} %"),
                    pal,
                );
                ui.add_space(6.0);
                changed |= labeled_slider_row(
                    ui,
                    "sl_slip_thr",
                    "Citlivost smyku",
                    &mut self.cfg.leds.slip_trigger_threshold,
                    0.15..=0.80,
                    Some(0.01),
                    |v| format!("{:.0} %", v * 100.0),
                    pal,
                );
            },
        );

        if changed {
            self.push_cfg();
        }
    }

    // ==================== MODÁLNÍ OKNA ====================
    fn render_modals(
        &mut self,
        ctx: &egui::Context,
        snap: &SharedEngineSnapshot,
        drv_progress: &DriverInstallProgress,
        pal: &UiPalette,
        use_g2: CornerStyle,
    ) {
        // 1. Čistý kompaktní Demo test (bez zbytečného 9-tlačítkového bindovacího menu a s okamžitým zastavením!)
        if self.show_demo_modal {
            let mut keep_open = true;
            let mut stop_clicked = false;
            let mut close_clicked = false;

            draw_modal_shell(
                ctx,
                "modal_demo_clean",
                "Demo test na stole",
                395.0,
                &mut keep_open,
                pal,
                use_g2,
                |ui| {
                    let mut demo_changed = false;

                    subcard(ui, pal, use_g2, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Automatický okruhový test")
                                    .size(12.5)
                                    .color(pal.text_primary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let mut loop_active =
                                        self.demo_sim.enabled && self.demo_sim.auto_race_loop;
                                    if draw_pill_switch(
                                        ui,
                                        "sw_demo_autoloop",
                                        &mut loop_active,
                                        pal,
                                    ) {
                                        if loop_active {
                                            self.demo_sim.enabled = true;
                                            self.demo_sim.auto_race_loop = true;
                                            demo_changed = true;
                                        } else {
                                            stop_clicked = true;
                                        }
                                    }
                                },
                            );
                        });
                    });

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Vyzkoušet jednotlivý efekt:")
                            .size(11.8)
                            .color(pal.text_muted),
                    );
                    ui.add_space(4.0);

                    ui.horizontal_wrapped(|ui| {
                        for (flag_ref, lbl) in [
                            (&mut self.demo_sim.force_abs, "ABS (L2)"),
                            (&mut self.demo_sim.force_slip, "Smyk"),
                            (&mut self.demo_sim.force_rear_wheelspin, "Prokluz (R2)"),
                            (&mut self.demo_sim.force_kerb_left, "Obrubník L"),
                            (&mut self.demo_sim.force_kerb_right, "Obrubník P"),
                        ] {
                            let active = self.demo_sim.enabled && *flag_ref;
                            if draw_g2_button(
                                ui,
                                lbl,
                                Vec2::new(78.0, 28.0),
                                false,
                                active,
                                true,
                                pal,
                                use_g2,
                            )
                            .clicked()
                            {
                                if !self.demo_sim.enabled {
                                    self.demo_sim.enabled = true;
                                    self.demo_sim.auto_race_loop = false;
                                    *flag_ref = true;
                                } else {
                                    *flag_ref = !*flag_ref;
                                }
                                demo_changed = true;
                            }
                        }

                        if draw_g2_button(
                            ui,
                            "Žlutá vlajka",
                            Vec2::new(88.0, 28.0),
                            false,
                            false,
                            true,
                            pal,
                            use_g2,
                        )
                        .clicked()
                        {
                            self.engine
                                .send(EngineCommand::TriggerFlagPreview(TrackFlag::Yellow));
                        }
                        if draw_g2_button(
                            ui,
                            "Modrá vlajka",
                            Vec2::new(88.0, 28.0),
                            false,
                            false,
                            true,
                            pal,
                            use_g2,
                        )
                        .clicked()
                        {
                            self.engine
                                .send(EngineCommand::TriggerFlagPreview(TrackFlag::Blue));
                        }
                    });

                    // Pokud neběží auto_race_loop a žádný jednotlivý efekt už není aktivní, automaticky Demo vypneme
                    if demo_changed
                        && self.demo_sim.enabled
                        && !self.demo_sim.auto_race_loop
                        && !self.demo_sim.force_abs
                        && !self.demo_sim.force_slip
                        && !self.demo_sim.force_rear_wheelspin
                        && !self.demo_sim.force_kerb_left
                        && !self.demo_sim.force_kerb_right
                    {
                        stop_clicked = true;
                    } else if demo_changed {
                        self.push_demo();
                    }

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if draw_g2_button(
                            ui,
                            "Zastavit test",
                            Vec2::new(115.0, 30.0),
                            self.demo_sim.enabled,
                            false,
                            self.demo_sim.enabled,
                            pal,
                            use_g2,
                        )
                        .clicked()
                        {
                            stop_clicked = true;
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if draw_g2_button(
                                ui,
                                "Zavřít",
                                Vec2::new(82.0, 30.0),
                                false,
                                false,
                                true,
                                pal,
                                use_g2,
                            )
                            .clicked()
                            {
                                close_clicked = true;
                            }
                        });
                    });
                },
            );

            if stop_clicked {
                self.stop_demo_now();
            }
            if close_clicked {
                keep_open = false;
            }
            self.show_demo_modal = keep_open;
        }

        // 2. Modal: Nastavení systému & Vzhled (4 designy + vizuální výběr rohů + záloha profilů + aktualizace)
        if self.show_settings_modal {
            let mut keep_open = true;
            let mut cfg_changed = false;
            let mut close_clicked = false;
            let mut quit_after_update = false;
            let mut export_all_clicked = false;
            let mut export_profile_clicked = false;
            let mut import_clicked = false;
            let mut open_folder_clicked = false;

            let max_scroll_h = (ctx.screen_rect().height() - 148.0).max(300.0);

            draw_modal_shell(
                ctx,
                "modal_sys_settings",
                "Nastavení & Vzhled",
                464.0,
                &mut keep_open,
                pal,
                use_g2,
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("settings_modal_scroll")
                        .max_height(max_scroll_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            // Výběr ze 4 designů + vizuálně znázorněné rohy (Hranaté / G1 / G2) + ostrost UI
                            subcard(ui, pal, use_g2, |ui| {
                                ui.label(
                                    RichText::new("Design aplikace")
                                        .size(12.2)
                                        .color(pal.text_muted),
                                );
                                ui.add_space(6.0);
                                ui.columns(2, |tcols| {
                                    for (i, &preset) in UiThemePreset::ALL.iter().enumerate() {
                                        let col = &mut tcols[i % 2];
                                        let active = self.cfg.system.ui_theme == preset;
                                        let w = col.available_width();
                                        if draw_g2_button(
                                            col,
                                            preset.label_cz(),
                                            Vec2::new(w, 28.0),
                                            false,
                                            active,
                                            true,
                                            pal,
                                            use_g2,
                                        )
                                        .clicked()
                                        {
                                            self.cfg.system.ui_theme = preset;
                                            cfg_changed = true;
                                        }
                                        if i < 2 {
                                            col.add_space(6.0);
                                        }
                                    }
                                });

                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new("Tvar rohů")
                                        .size(12.2)
                                        .color(pal.text_muted),
                                );
                                ui.add_space(6.0);
                                if draw_visual_corner_selector(
                                    ui,
                                    &mut self.cfg.system.corner_style,
                                    pal,
                                ) {
                                    self.cfg.system.use_g2_rounding =
                                        self.cfg.system.corner_style == CornerStyle::G2;
                                    cfg_changed = true;
                                }

                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Měřítko & ostrost UI")
                                            .size(12.0)
                                            .color(pal.text_muted),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            for (scale_val, lbl) in [
                                                (1.25_f32, "125 %"),
                                                (1.10_f32, "110 %"),
                                                (1.00_f32, "100 %"),
                                            ] {
                                                let active =
                                                    (self.cfg.system.ui_scale - scale_val).abs()
                                                        < 0.03;
                                                if draw_g2_button(
                                                    ui,
                                                    lbl,
                                                    Vec2::new(56.0, 24.0),
                                                    false,
                                                    active,
                                                    true,
                                                    pal,
                                                    use_g2,
                                                )
                                                .clicked()
                                                {
                                                    self.cfg.system.ui_scale = scale_val;
                                                    cfg_changed = true;
                                                }
                                            }
                                        },
                                    );
                                });
                            });

                            ui.add_space(8.0);

                            // Záloha nastavení a profilů + složka s custom_games.json
                            subcard(ui, pal, use_g2, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Záloha a profily")
                                            .size(12.2)
                                            .color(pal.text_muted),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if draw_g2_button(
                                                ui,
                                                "Složka dat",
                                                Vec2::new(82.0, 23.0),
                                                false,
                                                false,
                                                true,
                                                pal,
                                                use_g2,
                                            )
                                            .on_hover_text(format!(
                                                "Otevřít složku konfigurace a custom_games.json ({} her v katalogu)",
                                                snap.catalog_total_games
                                            ))
                                            .clicked()
                                            {
                                                open_folder_clicked = true;
                                            }
                                        },
                                    );
                                });

                                ui.add_space(6.0);
                                ui.columns(3, |bcols| {
                                    let w0 = bcols[0].available_width();
                                    if draw_g2_button(
                                        &mut bcols[0],
                                        "Exportovat vše",
                                        Vec2::new(w0, 28.0),
                                        false,
                                        false,
                                        true,
                                        pal,
                                        use_g2,
                                    )
                                    .on_hover_text("Uložit kompletní nastavení i všechny profily do JSON souboru")
                                    .clicked()
                                    {
                                        export_all_clicked = true;
                                    }

                                    let w1 = bcols[1].available_width();
                                    if draw_g2_button(
                                        &mut bcols[1],
                                        "Exportovat profil",
                                        Vec2::new(w1, 28.0),
                                        false,
                                        false,
                                        true,
                                        pal,
                                        use_g2,
                                    )
                                    .on_hover_text(format!(
                                        "Uložit aktivní profil ({}) do samostatného JSON souboru",
                                        self.cfg.system.active_profile_name
                                    ))
                                    .clicked()
                                    {
                                        export_profile_clicked = true;
                                    }

                                    let w2 = bcols[2].available_width();
                                    if draw_g2_button(
                                        &mut bcols[2],
                                        "Importovat",
                                        Vec2::new(w2, 28.0),
                                        false,
                                        false,
                                        true,
                                        pal,
                                        use_g2,
                                    )
                                    .on_hover_text("Načíst samostatný profil nebo obnovit kompletní zálohu")
                                    .clicked()
                                    {
                                        import_clicked = true;
                                    }
                                });
                            });

                            ui.add_space(8.0);

                            // Ovladače vJoy & HidHide
                            subcard(ui, pal, use_g2, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("vJoy ovladač")
                                            .size(12.2)
                                            .color(pal.text_muted),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let (col, txt) =
                                                if snap.vjoy_acquired && snap.vjoy_ffb_supported {
                                                    (
                                                        pal.dot_ok,
                                                        format!(
                                                            "Aktivní (#{} · FFB)",
                                                            self.cfg.system.vjoy_device_id
                                                        ),
                                                    )
                                                } else if snap.vjoy_acquired {
                                                    (
                                                        pal.dot_warn,
                                                        format!(
                                                            "Aktivní (#{} · bez FFB)",
                                                            self.cfg.system.vjoy_device_id
                                                        ),
                                                    )
                                                } else if snap.vjoy_installed {
                                                    (pal.dot_warn, "Není aktivní".to_string())
                                                } else {
                                                    (pal.danger_soft, "Chybí".to_string())
                                                };
                                            ui.label(RichText::new(txt).size(12.2).color(col));
                                        },
                                    );
                                });

                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("HidHide ochrana duplikace")
                                            .size(12.2)
                                            .color(pal.text_muted),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let mut cloak = snap.hidhide_cloaked;
                                            if draw_pill_switch(ui, "sw_hh_cloak", &mut cloak, pal)
                                            {
                                                self.cfg.system.auto_hidhide_cloak = cloak;
                                                cfg_changed = true;
                                                self.engine
                                                    .send(EngineCommand::SetHidHideCloak(cloak));
                                            }
                                        },
                                    );
                                });

                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Auto-nastavení volantu ve hrách (Beta)")
                                            .size(12.2)
                                            .color(pal.text_muted),
                                    );
                                    draw_help_tip(
                                        ui,
                                        "Automaticky přepne otevřené konfigurace (ACC, AC, DiRT, EA WRC) na Volant a chrání FFB-ověřené binární profily volantu (Automobilista 2, pCARS 2, WRC) před resetem na klávesnici.",
                                        pal,
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if draw_pill_switch(
                                                ui,
                                                "sw_beta_auto_wheel",
                                                &mut self.cfg.system.beta_auto_wheel_config,
                                                pal,
                                            ) {
                                                cfg_changed = true;
                                            }
                                        },
                                    );
                                });

                                ui.add_space(8.0);
                                let installing =
                                    matches!(drv_progress, DriverInstallProgress::Running { .. });
                                let w = ui.available_width();
                                if draw_g2_button(
                                    ui,
                                    "Opravit / přeinstalovat ovladače",
                                    Vec2::new(w, 29.0),
                                    false,
                                    false,
                                    !installing,
                                    pal,
                                    use_g2,
                                )
                                .clicked()
                                {
                                    self.start_driver_installation(true, true);
                                }

                                if snap.vjoy_installed
                                    && (!snap.vjoy_acquired || !snap.vjoy_ffb_supported)
                                    && !installing
                                {
                                    ui.add_space(4.0);
                                    let w2 = ui.available_width();
                                    if draw_g2_button(
                                        ui,
                                        "Zapnout vJoy #1 (6 os, 24 tlačítek, FFB)",
                                        Vec2::new(w2, 28.0),
                                        false,
                                        false,
                                        true,
                                        pal,
                                        use_g2,
                                    )
                                    .clicked()
                                    {
                                        let dev = self.cfg.system.vjoy_device_id;
                                        if configure_vjoy_device_elevated(dev).is_ok() {
                                            self.engine
                                                .send(EngineCommand::ReconnectVJoyAfterReconfig);
                                        }
                                    }
                                }

                                if let DriverInstallProgress::Running { ref step_message } =
                                    drv_progress
                                {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(step_message).size(11.5).color(pal.accent),
                                    );
                                } else if let DriverInstallProgress::Failed(ref err) = drv_progress
                                {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(err).size(11.5).color(pal.danger_soft),
                                    );
                                }
                            });

                            ui.add_space(8.0);

                            // Aktualizace (GitHub Releases + kontrola při startu)
                            subcard(ui, pal, use_g2, |ui| {
                                let current_upd = self
                                    .updater_state
                                    .lock()
                                    .map(|g| g.clone())
                                    .unwrap_or_default();

                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(format!("Verze v{CURRENT_APP_VERSION}"))
                                                .size(12.4)
                                                .color(pal.text_primary),
                                        );
                                        let sub_msg = match &current_upd {
                                            UpdateCheckState::Idle => {
                                                "GitHub aktualizace".to_string()
                                            }
                                            UpdateCheckState::Checking => {
                                                "Kontroluji...".to_string()
                                            }
                                            UpdateCheckState::UpToDate { .. } => {
                                                "Aktuální verze".to_string()
                                            }
                                            UpdateCheckState::UpdateAvailable {
                                                latest_version,
                                                ..
                                            } => {
                                                format!("Dostupná verze v{latest_version}")
                                            }
                                            UpdateCheckState::Downloading => {
                                                "Stahuji...".to_string()
                                            }
                                            UpdateCheckState::ReadyToInstall { .. } => {
                                                "Připraveno k instalaci".to_string()
                                            }
                                            UpdateCheckState::Error(e) => e.clone(),
                                        };
                                        ui.label(
                                            RichText::new(sub_msg).size(11.0).color(pal.text_dim),
                                        );
                                    });

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| match &current_upd {
                                            UpdateCheckState::UpdateAvailable {
                                                installer_url,
                                                ..
                                            } => {
                                                if draw_g2_button(
                                                    ui,
                                                    "Stáhnout",
                                                    Vec2::new(88.0, 28.0),
                                                    true,
                                                    false,
                                                    true,
                                                    pal,
                                                    use_g2,
                                                )
                                                .clicked()
                                                {
                                                    let url = installer_url.clone();
                                                    let st_arc = Arc::clone(&self.updater_state);
                                                    if let Ok(mut g) = st_arc.lock() {
                                                        *g = UpdateCheckState::Downloading;
                                                    }
                                                    std::thread::spawn(move || {
                                                        let next =
                                                            match download_installer_blocking(&url)
                                                            {
                                                                Ok(p) => {
                                                                    UpdateCheckState::ReadyToInstall
                                                                    {
                                                                        installer_path: p,
                                                                    }
                                                                }
                                                                Err(e) => {
                                                                    UpdateCheckState::Error(e)
                                                                }
                                                            };
                                                        if let Ok(mut g) = st_arc.lock() {
                                                            *g = next;
                                                        }
                                                    });
                                                }
                                            }
                                            UpdateCheckState::ReadyToInstall { installer_path } => {
                                                if draw_g2_button(
                                                    ui,
                                                    "Instalovat",
                                                    Vec2::new(92.0, 28.0),
                                                    true,
                                                    false,
                                                    true,
                                                    pal,
                                                    use_g2,
                                                )
                                                .clicked()
                                                    && launch_installer_and_exit(installer_path)
                                                        .is_ok()
                                                {
                                                    quit_after_update = true;
                                                }
                                            }
                                            _ => {
                                                let busy = matches!(
                                                    current_upd,
                                                    UpdateCheckState::Checking
                                                        | UpdateCheckState::Downloading
                                                );
                                                if draw_g2_button(
                                                    ui,
                                                    "Zkontrolovat",
                                                    Vec2::new(98.0, 28.0),
                                                    false,
                                                    false,
                                                    !busy,
                                                    pal,
                                                    use_g2,
                                                )
                                                .clicked()
                                                {
                                                    let ep =
                                                        self.cfg.system.updater_endpoint.clone();
                                                    let st_arc = Arc::clone(&self.updater_state);
                                                    if let Ok(mut g) = st_arc.lock() {
                                                        *g = UpdateCheckState::Checking;
                                                    }
                                                    std::thread::spawn(move || {
                                                        let res = check_for_updates_blocking(&ep);
                                                        if let Ok(mut g) = st_arc.lock() {
                                                            *g = res;
                                                        }
                                                    });
                                                }
                                            }
                                        },
                                    );
                                });

                                ui.add_space(6.0);
                                if switch_row(
                                    ui,
                                    "sw_auto_upd_startup",
                                    "Kontrolovat aktualizace při startu",
                                    &mut self.cfg.system.auto_check_updates_on_startup,
                                    pal,
                                ) {
                                    cfg_changed = true;
                                }
                            });
                        });

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let estop = self.engine.emergency_stop.load(Ordering::Relaxed);
                        let lbl = if estop {
                            "Motory vypnuty (Zapnout)"
                        } else {
                            "Uvolnit motory (0 %)"
                        };
                        if draw_g2_button(
                            ui,
                            lbl,
                            Vec2::new(155.0, 30.0),
                            estop,
                            false,
                            true,
                            pal,
                            use_g2,
                        )
                        .clicked()
                        {
                            self.engine.emergency_stop.store(!estop, Ordering::SeqCst);
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if draw_g2_button(
                                ui,
                                "Hotovo",
                                Vec2::new(84.0, 30.0),
                                true,
                                false,
                                true,
                                pal,
                                use_g2,
                            )
                            .clicked()
                            {
                                close_clicked = true;
                            }
                        });
                    });
                },
            );

            if open_folder_clicked {
                if let Err(e) = open_config_folder_in_explorer() {
                    self.show_toast(e);
                } else {
                    self.game_catalog = GameCatalog::load();
                    self.engine.send(EngineCommand::RefreshSteamAndDrivers);
                }
            }
            if export_all_clicked {
                let default_name = format!("DualSenseFFB_Zaloha_v{CURRENT_APP_VERSION}.json");
                if let Some(path) =
                    pick_save_json_path(&default_name, "Exportovat kompletní zálohu")
                {
                    match export_full_backup_to_file(&mut self.cfg, &path) {
                        Ok(()) => self.show_toast("Záloha nastavení a profilů uložena."),
                        Err(e) => self.show_toast(e),
                    }
                }
            }
            if export_profile_clicked {
                let stem = sanitize_filename_stem(&self.cfg.system.active_profile_name);
                let default_name = format!("Profil_{stem}.json");
                if let Some(path) = pick_save_json_path(&default_name, "Exportovat aktivní profil")
                {
                    match export_active_profile_to_file(&mut self.cfg, &path) {
                        Ok(name) => self.show_toast(format!("Profil {name} exportován.")),
                        Err(e) => self.show_toast(e),
                    }
                }
            }
            if import_clicked {
                if let Some(path) = pick_open_json_path("Importovat profil nebo zálohu") {
                    match import_from_file(&mut self.cfg, &path) {
                        Ok(ImportOutcome::SingleProfileAdded { profile_name }) => {
                            cfg_changed = true;
                            self.show_toast(format!("Přidán profil: {profile_name}"));
                        }
                        Ok(ImportOutcome::FullBackupRestored { profile_count }) => {
                            cfg_changed = true;
                            self.show_toast(format!(
                                "Obnovena kompletní záloha ({profile_count} profilů)."
                            ));
                        }
                        Err(e) => self.show_toast(e),
                    }
                }
            }

            if cfg_changed {
                self.push_cfg();
            }
            if quit_after_update {
                self.engine.shutdown();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            self.show_settings_modal = keep_open && !close_clicked;
        }

        // 3. Modal: Vizuální výběr tlačítka na siluetě DualSense
        if let Some(target_field) = self.macro_picker_target {
            let mut keep_open = true;
            let current_id = self.current_macro_input(target_field);
            let mut selected_new: Option<DualSenseInputId> = None;

            let any_pressed_now = snap.dualsense.connected
                && DualSenseInputId::ALL
                    .iter()
                    .filter(|&&b| {
                        !matches!(
                            b,
                            DualSenseInputId::LeftStickMove | DualSenseInputId::RightStickMove
                        )
                    })
                    .any(|&b| snap.dualsense.is_input_active(b));

            if !any_pressed_now {
                self.macro_capture_armed = true;
            }

            let armed_input = if self.macro_capture_armed {
                &snap.dualsense
            } else {
                &DualSenseInputState::default()
            };

            draw_modal_shell(
                ctx,
                "modal_visual_macro_picker",
                target_field.title_cz(),
                400.0,
                &mut keep_open,
                pal,
                use_g2,
                |ui| {
                    ui.label(
                        RichText::new(if snap.dualsense.connected {
                            "Stiskni tlačítko na DualSense v ruce nebo klikni na ovladač:"
                        } else {
                            "Klikni na tlačítko na siluetě ovladače:"
                        })
                        .size(11.5)
                        .color(pal.text_muted),
                    );
                    ui.add_space(6.0);
                    ui.vertical_centered(|ui| {
                        if let Some(picked) =
                            draw_visual_dualsense_picker(ui, current_id, armed_input, pal, use_g2)
                        {
                            selected_new = Some(picked);
                        }
                    });
                },
            );

            if let Some(new_id) = selected_new {
                self.assign_macro_input(target_field, new_id);
                self.macro_picker_target = None;
            } else if !keep_open {
                self.macro_picker_target = None;
            }
        }
    }
}

// ==================== POMOCNÉ KOMPONENTY S G2 ZAOBLENÍM A PEVNÝM 3-SLOUPCOVÝM ZAROVNÁNÍM ====================

fn clean_card(
    ui: &mut egui::Ui,
    pal: &UiPalette,
    use_g2: CornerStyle,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    g2_card_frame(
        ui,
        pal,
        use_g2,
        13.0,
        egui::Margin::same(18.0),
        pal.bg_card,
        Some(pal.border_card),
        add_contents,
    );
}

fn subcard(
    ui: &mut egui::Ui,
    pal: &UiPalette,
    use_g2: CornerStyle,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    g2_card_frame(
        ui,
        pal,
        use_g2,
        9.5,
        egui::Margin::same(11.0),
        pal.bg_subcard,
        None,
        add_contents,
    );
}

fn draw_hairline(ui: &mut egui::Ui, pal: &UiPalette) {
    let ppp = ui.ctx().pixels_per_point();
    let y = ((ui.cursor().top() * ppp - 0.5).round() + 0.5) / ppp.max(1.0);
    ui.painter().line_segment(
        [
            Pos2::new(ui.min_rect().left(), y),
            Pos2::new(ui.max_rect().right(), y),
        ],
        Stroke::new(1.0_f32, pal.border_subtle),
    );
}

fn draw_status_dot_text(ui: &mut egui::Ui, dot_color: Color32, label: &str, pal: &UiPalette) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (r, _) = ui.allocate_exact_size(Vec2::new(7.0, 14.0), Sense::hover());
        draw_hq_circle(ui.painter(), r.center(), 3.0, dot_color, Stroke::NONE);
        ui.label(RichText::new(label).size(12.0).color(pal.text_muted));
    });
}

fn draw_slim_bar(ui: &mut egui::Ui, label: &str, value_01: f32, pal: &UiPalette) {
    let v = value_01.clamp(0.0, 1.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.0).color(pal.text_muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{:.0} %", v * 100.0))
                    .size(12.0)
                    .monospace()
                    .color(pal.text_primary),
            );
        });
    });
    ui.add_space(2.0);
    let is_sharp = ui.visuals().window_rounding == egui::Rounding::ZERO;
    let r = if is_sharp { 0.0 } else { 3.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(rect, r, pal.bg_track);
    if v > 0.005 {
        let fill_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width() * v, rect.height()));
        ui.painter().rect_filled(fill_rect, r, pal.accent);
    }
}

fn kv_row(ui: &mut egui::Ui, key: &str, val: &str, pal: &UiPalette) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).size(12.2).color(pal.text_muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(val).size(12.2).color(pal.text_primary));
        });
    });
    ui.add_space(3.0);
}

fn stat_mini_box(ui: &mut egui::Ui, label: &str, value: &str, pal: &UiPalette, use_g2: CornerStyle) {
    g2_card_frame(
        ui,
        pal,
        use_g2,
        8.5,
        egui::Margin::symmetric(6.0, 9.0),
        pal.bg_subcard,
        None,
        |ui| {
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(label).size(11.0).color(pal.text_dim));
                ui.add_space(1.0);
                ui.label(
                    RichText::new(value)
                        .size(13.8)
                        .strong()
                        .color(pal.text_bright),
                );
            });
        },
    );
}

/// OPRAVENÝ 3-sloupcový posuvník: pevná geometrie (Popisek vlevo | Posuvník s mezerou | Hodnota vpravo), nikdy se nepřekrývá s '%'
fn labeled_slider_row(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: Option<f32>,
    fmt: impl FnOnce(f32) -> String,
    pal: &UiPalette,
) -> bool {
    let total_w = ui.available_width().max(200.0);
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, 24.0), Sense::hover());

    let label_w = 136.0_f32.min(total_w * 0.36);
    let val_w = 58.0_f32;

    ui.painter().text(
        Pos2::new(row_rect.left(), row_rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.4),
        pal.text_muted,
    );

    let slider_rect = Rect::from_min_max(
        Pos2::new(row_rect.left() + label_w + 8.0, row_rect.top()),
        Pos2::new((row_rect.right() - val_w - 8.0).max(row_rect.left() + label_w + 40.0), row_rect.bottom()),
    );
    let changed = draw_clean_slider_in_rect(ui, slider_rect, id_salt, value, range, step, pal);

    let formatted = fmt(*value);
    ui.painter().text(
        Pos2::new(row_rect.right() - 2.0, row_rect.center().y),
        Align2::RIGHT_CENTER,
        formatted,
        FontId::monospace(12.0),
        pal.text_primary,
    );

    changed
}

fn compact_pct_slider(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: &str,
    value_pct: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    pal: &UiPalette,
) -> bool {
    let total_w = ui.available_width().max(130.0);
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, 22.0), Sense::hover());

    let label_w = 36.0_f32;
    let val_w = 46.0_f32;

    ui.painter().text(
        Pos2::new(row_rect.left(), row_rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.8),
        pal.text_dim,
    );

    let slider_rect = Rect::from_min_max(
        Pos2::new(row_rect.left() + label_w + 6.0, row_rect.top()),
        Pos2::new((row_rect.right() - val_w - 6.0).max(row_rect.left() + label_w + 36.0), row_rect.bottom()),
    );
    let changed =
        draw_clean_slider_in_rect(ui, slider_rect, id_salt, value_pct, range, Some(1.0), pal);

    ui.painter().text(
        Pos2::new(row_rect.right() - 2.0, row_rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{:.0} %", *value_pct),
        FontId::monospace(11.8),
        pal.text_primary,
    );

    changed
}

fn gain_01_slider_row(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: &str,
    gain_01: &mut f32,
    pal: &UiPalette,
) -> bool {
    let mut pct = (*gain_01 * 100.0).round();
    let changed = labeled_slider_row(
        ui,
        id_salt,
        label,
        &mut pct,
        0.0..=100.0,
        Some(1.0),
        |v| format!("{v:.0} %"),
        pal,
    );
    if changed {
        *gain_01 = (pct / 100.0).clamp(0.0, 1.0);
    }
    changed
}

fn switch_row(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: &str,
    value: &mut bool,
    pal: &UiPalette,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.4).color(pal.text_primary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed |= draw_pill_switch(ui, id_salt, value, pal);
        });
    });
    changed
}

fn macro_binding_box(
    ui: &mut egui::Ui,
    label: &str,
    tip: Option<&str>,
    btn_text: &str,
    pal: &UiPalette,
    use_g2: CornerStyle,
) -> bool {
    let mut clicked = false;
    subcard(ui, pal, use_g2, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(12.2).color(pal.text_muted));
            if let Some(t) = tip {
                draw_help_tip(ui, t, pal);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if draw_g2_button(
                    ui,
                    btn_text,
                    Vec2::new(86.0, 26.0),
                    false,
                    false,
                    true,
                    pal,
                    use_g2,
                )
                .clicked()
                {
                    clicked = true;
                }
            });
        });
    });
    clicked
}

fn animated_accordion(
    ui: &mut egui::Ui,
    id_salt: &str,
    title: &str,
    is_open: &mut bool,
    pal: &UiPalette,
    use_g2: CornerStyle,
    add_body: impl FnOnce(&mut egui::Ui),
) {
    let id = ui.make_persistent_id(id_salt);
    let anim_t = ui.ctx().animate_bool_with_time(id, *is_open, 0.18);

    g2_card_frame(
        ui,
        pal,
        use_g2,
        13.0,
        egui::Margin::symmetric(18.0, 12.0),
        pal.bg_card,
        Some(pal.border_card),
        |ui| {
            let (hdr_rect, hdr_resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
            if hdr_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if hdr_resp.clicked() {
                *is_open = !*is_open;
            }

            let fg = if hdr_resp.hovered() || *is_open {
                pal.text_primary
            } else {
                pal.text_muted
            };
            ui.painter().text(
                Pos2::new(hdr_rect.left(), hdr_rect.center().y),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(12.5),
                fg,
            );

            // Vektorová šipka rozbalení
            let ac = Pos2::new(hdr_rect.right() - 8.0, hdr_rect.center().y);
            let dy = if *is_open { -2.0 } else { 2.0 };
            let s = Stroke::new(1.5_f32, fg);
            ui.painter()
                .line_segment([Pos2::new(ac.x - 4.0, ac.y - dy), Pos2::new(ac.x, ac.y + dy)], s);
            ui.painter()
                .line_segment([Pos2::new(ac.x, ac.y + dy), Pos2::new(ac.x + 4.0, ac.y - dy)], s);

            if anim_t > 0.01 {
                ui.add_space(8.0 * anim_t);
                draw_hairline(ui, pal);
                ui.add_space(10.0 * anim_t);
                ui.scope(|ui| {
                    let tint = lerp_color(Color32::TRANSPARENT, pal.text_primary, anim_t);
                    ui.visuals_mut().override_text_color = Some(tint);
                    add_body(ui);
                });
            }
        },
    );
}

fn draw_modal_shell(
    ctx: &egui::Context,
    id_salt: &'static str,
    title: &str,
    width: f32,
    keep_open: &mut bool,
    pal: &UiPalette,
    use_g2: CornerStyle,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let screen = ctx.screen_rect();

    egui::Area::new(Id::new((id_salt, "backdrop")))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            let dim_alpha = if pal.is_light { 95 } else { 155 };
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, dim_alpha));
            if resp.clicked() {
                *keep_open = false;
            }
        });

    egui::Area::new(Id::new((id_salt, "card")))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            g2_card_frame(
                ui,
                pal,
                use_g2,
                14.0,
                egui::Margin::same(18.0),
                pal.bg_card,
                Some(pal.border_card),
                |ui| {
                    ui.set_width(width.min(screen.width() - 36.0));
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(title)
                                .size(14.5)
                                .strong()
                                .color(pal.text_bright),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if draw_vector_win_button(ui, WinCtrlIcon::Close, true, pal, use_g2)
                                .clicked()
                            {
                                *keep_open = false;
                            }
                        });
                    });
                    ui.add_space(10.0);
                    add_contents(ui);
                },
            );
        });

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *keep_open = false;
    }
}
