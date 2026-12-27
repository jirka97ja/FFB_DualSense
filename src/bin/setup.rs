#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[allow(dead_code)]
#[path = "../driver_installer.rs"]
mod driver_installer;
#[allow(dead_code)]
#[path = "../steam_scanner.rs"]
mod steam_scanner;

use directories::UserDirs;
use egui::{Align2, Color32, CursorIcon, FontId, Id, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use flate2::read::ZlibDecoder;
#[cfg(windows)]
use mslnk::ShellLink;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const SETUP_VERSION: &str = env!("CARGO_PKG_VERSION");
const APP_EXE_NAME: &str = "dualsense-ffb-studio.exe";
const UNINSTALL_EXE_NAME: &str = "DualSenseFFB_Uninstall.exe";
const APP_ICON_64_RGBA: &[u8] = include_bytes!("../../assets/icon_64.rgba");
const COMPRESSED_APP_PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app_payload.zlib"));
const EMBEDDED_README: &str = include_str!("../../README.md");

// Měkká grafitová paleta shodná s hlavní aplikací (nízký kontrast, jeden klidný modrý akcent)
const BG_APP: Color32 = Color32::from_rgb(24, 26, 31); // #181A1F
const BG_TOPBAR: Color32 = Color32::from_rgb(20, 22, 26); // #14161A
const BG_CARD: Color32 = Color32::from_rgb(32, 35, 42); // #20232A
const BG_WELL: Color32 = Color32::from_rgb(22, 24, 29); // #16181D
const BG_BTN: Color32 = Color32::from_rgb(38, 42, 50); // #262A32
const BG_BTN_HOVER: Color32 = Color32::from_rgb(48, 53, 64); // #303540
const BORDER_SUBTLE: Color32 = Color32::from_rgb(38, 42, 51);
const BORDER_CARD: Color32 = Color32::from_rgb(41, 45, 55);

const TEXT_PRIMARY: Color32 = Color32::from_rgb(220, 224, 232); // #DCE0E8
const TEXT_BRIGHT: Color32 = Color32::from_rgb(236, 239, 244); // #ECEFF4
const TEXT_MUTED: Color32 = Color32::from_rgb(139, 146, 160); // #8B92A0
const TEXT_DIM: Color32 = Color32::from_rgb(110, 118, 133); // #6E7685

const ACCENT: Color32 = Color32::from_rgb(79, 134, 247); // #4F86F7
const DOT_OK: Color32 = Color32::from_rgb(75, 163, 118); // #4BA376
const DANGER_SOFT: Color32 = Color32::from_rgb(216, 118, 126);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepStatus {
    Pending,
    Active,
    Done,
    Skipped,
    Error,
}

#[derive(Debug, Clone)]
struct InstallStepItem {
    title: &'static str,
    status: StepStatus,
}

#[derive(Debug, Clone)]
struct SharedInstallState {
    phase: WizardPhase,
    progress_frac: f32,
    detail_line: String,
    steps: Vec<InstallStepItem>,
    summary: String,
    reboot_note: bool,
    error_message: Option<String>,
    installed_exe_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WizardPhase {
    Configure,
    Running,
    FinishedSuccess,
    FinishedError,
    UninstallConfirm,
    UninstallDone,
}

struct SetupWizardApp {
    uninstall_mode: bool,
    existing_version: Option<String>,
    install_dir_input: String,
    opt_install_drivers: bool,
    opt_configure_acc: bool,
    opt_desktop_shortcut: bool,
    opt_start_menu_shortcut: bool,
    opt_launch_after_finish: bool,
    vjoy_already_present: bool,
    hidhide_already_present: bool,
    shared: Arc<Mutex<SharedInstallState>>,
}

impl SetupWizardApp {
    fn new(cc: &eframe::CreationContext<'_>, uninstall_mode: bool) -> Self {
        apply_soft_graphite_installer_theme(&cc.egui_ctx);

        let default_dir = read_existing_install_location().unwrap_or_else(default_install_dir);
        let existing_version = read_existing_installed_version();
        let vjoy_ok = driver_installer::is_vjoy_dll_present();
        let hidhide_ok = driver_installer::is_hidhide_cli_present();

        let initial_steps = vec![
            InstallStepItem {
                title: "Ukončení běžící verze",
                status: StepStatus::Pending,
            },
            InstallStepItem {
                title: "Soubory aplikace",
                status: StepStatus::Pending,
            },
            InstallStepItem {
                title: "Ovladače vJoy & HidHide",
                status: StepStatus::Pending,
            },
            InstallStepItem {
                title: "Konfigurace her (ACC & Quickdrive)",
                status: StepStatus::Pending,
            },
            InstallStepItem {
                title: "Zástupci a registrace",
                status: StepStatus::Pending,
            },
        ];

        let state = SharedInstallState {
            phase: if uninstall_mode {
                WizardPhase::UninstallConfirm
            } else {
                WizardPhase::Configure
            },
            progress_frac: 0.0,
            detail_line: "Připraveno".to_string(),
            steps: initial_steps,
            summary: String::new(),
            reboot_note: false,
            error_message: None,
            installed_exe_path: None,
        };

        Self {
            uninstall_mode,
            existing_version,
            install_dir_input: default_dir.display().to_string(),
            opt_install_drivers: true,
            opt_configure_acc: true,
            opt_desktop_shortcut: true,
            opt_start_menu_shortcut: true,
            opt_launch_after_finish: true,
            vjoy_already_present: vjoy_ok,
            hidhide_already_present: hidhide_ok,
            shared: Arc::new(Mutex::new(state)),
        }
    }

    fn start_installation(&mut self) {
        let target_dir = PathBuf::from(self.install_dir_input.trim());
        let do_drivers = self.opt_install_drivers;
        let do_acc = self.opt_configure_acc;
        let do_desktop = self.opt_desktop_shortcut;
        let do_start_menu = self.opt_start_menu_shortcut;
        let shared = Arc::clone(&self.shared);

        if let Ok(mut g) = shared.lock() {
            g.phase = WizardPhase::Running;
            g.progress_frac = 0.02;
            g.detail_line = "Zahajuji instalaci...".to_string();
            g.error_message = None;
            for step in &mut g.steps {
                step.status = StepStatus::Pending;
            }
        }

        thread::spawn(move || {
            run_install_worker(
                target_dir,
                do_drivers,
                do_acc,
                do_desktop,
                do_start_menu,
                shared,
            );
        });
    }

    fn start_uninstall(&mut self) {
        let target_dir = PathBuf::from(self.install_dir_input.trim());
        let shared = Arc::clone(&self.shared);
        if let Ok(mut g) = shared.lock() {
            g.phase = WizardPhase::Running;
            g.progress_frac = 0.30;
            g.detail_line = "Odstraňuji soubory a zástupce...".to_string();
        }
        thread::spawn(move || {
            terminate_running_studio_instances();
            let _ = driver_installer::disable_hidhide_cloak_current_proc();
            remove_shortcuts();
            remove_uninstaller_from_registry();
            let _ = fs::remove_file(target_dir.join(APP_EXE_NAME));
            let _ = fs::remove_file(target_dir.join("README.md"));

            if let Ok(mut g) = shared.lock() {
                g.progress_frac = 1.0;
                g.phase = WizardPhase::UninstallDone;
                g.summary = "DualSense FFB bylo odinstalováno.".to_string();
            }
        });
    }
}

impl eframe::App for SetupWizardApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(20));

        let snap = self.shared.lock().map(|g| g.clone()).unwrap();
        let is_running = snap.phase == WizardPhase::Running;

        // 1. Čistá horní lišta s plnoplošným přetahováním okna
        egui::TopBottomPanel::top("clean_setup_topbar")
            .exact_height(46.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_TOPBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(18.0, 7.0)),
            )
            .show(ctx, |ui| {
                let bar_rect = ui.max_rect();
                let mut right_edge_x = bar_rect.right();

                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(if self.uninstall_mode {
                            "DualSense FFB · Odinstalace"
                        } else {
                            "DualSense FFB · Instalace"
                        })
                        .size(13.8)
                        .strong()
                        .color(TEXT_BRIGHT),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("v{SETUP_VERSION}"))
                            .size(11.5)
                            .color(TEXT_DIM),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let close_resp = draw_vector_win_btn(ui, true, !is_running);
                        if close_resp.clicked() && !is_running {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if draw_vector_win_btn(ui, false, true).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                        right_edge_x = ui.cursor().right();
                    });
                });

                let drag_w = (right_edge_x - bar_rect.left() - 6.0).max(80.0);
                let drag_rect = Rect::from_min_size(bar_rect.min, Vec2::new(drag_w, bar_rect.height()));
                let drag_resp = ui.interact(
                    drag_rect,
                    ui.id().with("setup_full_drag"),
                    Sense::click_and_drag(),
                );
                if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            });

        // 2. Spodní akční lišta
        egui::TopBottomPanel::bottom("clean_setup_bottombar")
            .exact_height(58.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_TOPBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(18.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| match snap.phase {
                    WizardPhase::Configure => {
                        let ver_note = match self.existing_version.as_deref() {
                            Some(old) if old != SETUP_VERSION => {
                                format!("Aktualizace z v{old} na v{SETUP_VERSION}")
                            }
                            Some(same) => format!("Přeinstalace v{same}"),
                            None => format!("Instalační balíček v{SETUP_VERSION}"),
                        };
                        ui.label(RichText::new(ver_note).size(11.5).color(TEXT_DIM));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let btn_lbl = match self.existing_version.as_deref() {
                                Some(old) if old != SETUP_VERSION => "Aktualizovat",
                                _ => "Instalovat",
                            };
                            if draw_g2_btn(ui, btn_lbl, Vec2::new(145.0, 36.0), ACCENT, Color32::WHITE).clicked() {
                                self.start_installation();
                            }
                        });
                    }
                    WizardPhase::Running => {
                        ui.label(
                            RichText::new(&snap.detail_line)
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                    }
                    WizardPhase::FinishedSuccess => {
                        ui.horizontal(|ui| {
                            draw_pill_switch(
                                ui,
                                "sw_launch_finish",
                                &mut self.opt_launch_after_finish,
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Spustit aplikaci")
                                    .size(12.2)
                                    .color(TEXT_PRIMARY),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if draw_g2_btn(ui, "Dokončit", Vec2::new(135.0, 36.0), ACCENT, Color32::WHITE).clicked() {
                                if self.opt_launch_after_finish {
                                    if let Some(ref exe) = snap.installed_exe_path {
                                        launch_installed_app(exe);
                                    }
                                }
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        });
                    }
                    WizardPhase::FinishedError => {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if draw_g2_btn(ui, "Zkusit znovu", Vec2::new(124.0, 34.0), ACCENT, Color32::WHITE).clicked() {
                                self.start_installation();
                            }
                            if draw_g2_btn(ui, "Zavřít", Vec2::new(92.0, 34.0), BG_BTN, TEXT_PRIMARY).clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        });
                    }
                    WizardPhase::UninstallConfirm => {
                        if draw_g2_btn(ui, "Zrušit", Vec2::new(95.0, 34.0), BG_BTN, TEXT_PRIMARY).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if draw_g2_btn(
                                ui,
                                "Odinstalovat",
                                Vec2::new(140.0, 36.0),
                                Color32::from_rgb(165, 58, 68),
                                Color32::WHITE,
                            )
                            .clicked()
                            {
                                self.start_uninstall();
                            }
                        });
                    }
                    WizardPhase::UninstallDone => {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if draw_g2_btn(ui, "Hotovo", Vec2::new(125.0, 36.0), ACCENT, Color32::WHITE).clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        });
                    }
                });
            });

        // 3. Hlavní plocha průvodce
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG_APP)
                    .inner_margin(egui::Margin::same(20.0)),
            )
            .show(ctx, |ui| match snap.phase {
                WizardPhase::Configure => self.render_configure_page(ui),
                WizardPhase::Running => self.render_running_page(ui, &snap),
                WizardPhase::FinishedSuccess => self.render_success_page(ui, &snap),
                WizardPhase::FinishedError => self.render_error_page(ui, &snap),
                WizardPhase::UninstallConfirm => self.render_uninstall_confirm(ui),
                WizardPhase::UninstallDone => self.render_uninstall_done(ui, &snap),
            });
    }
}

impl SetupWizardApp {
    fn render_configure_page(&mut self, ui: &mut egui::Ui) {
        setup_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Složka instalace").size(12.2).color(TEXT_MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Výchozí").clicked() {
                        self.install_dir_input = default_install_dir().display().to_string();
                    }
                });
            });
            ui.add_space(6.0);
            ui.add_sized(
                [ui.available_width(), 30.0],
                egui::TextEdit::singleline(&mut self.install_dir_input),
            );
        });

        ui.add_space(12.0);

        setup_card(ui, |ui| {
            ui.label(RichText::new("Možnosti").size(12.2).color(TEXT_MUTED));
            ui.add_space(8.0);

            let drv_hint = if self.vjoy_already_present && self.hidhide_already_present {
                "Nalezeno v PC"
            } else {
                "Automatické stažení"
            };
            option_switch_row(
                ui,
                "sw_opt_drv",
                "Ovladače vJoy & HidHide",
                Some(drv_hint),
                &mut self.opt_install_drivers,
            );
            ui.add_space(8.0);
            option_switch_row(
                ui,
                "sw_opt_acc",
                "Konfigurace ACC (telemetrie & 900° 1:1)",
                None,
                &mut self.opt_configure_acc,
            );
            ui.add_space(8.0);
            option_switch_row(
                ui,
                "sw_opt_desk",
                "Zástupce na Ploše",
                None,
                &mut self.opt_desktop_shortcut,
            );
            ui.add_space(8.0);
            option_switch_row(
                ui,
                "sw_opt_menu",
                "Zástupce v Nabídce Start",
                None,
                &mut self.opt_start_menu_shortcut,
            );
        });
    }

    fn render_running_page(&self, ui: &mut egui::Ui, snap: &SharedInstallState) {
        let anim_prog = ui.ctx().animate_value_with_time(
            Id::new("setup_smooth_progress"),
            snap.progress_frac.clamp(0.0, 1.0),
            0.20,
        );

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if self.uninstall_mode {
                    "Odinstalace"
                } else {
                    "Probíhá instalace"
                })
                .size(13.5)
                .strong()
                .color(TEXT_BRIGHT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.0} %", anim_prog * 100.0))
                        .size(12.5)
                        .monospace()
                        .color(TEXT_PRIMARY),
                );
            });
        });
        ui.add_space(6.0);

        // Minimalistický plynulý progress bar
        let (bar_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
        ui.painter()
            .rect_filled(bar_rect, 3.0, Color32::from_rgb(44, 48, 58));
        if anim_prog > 0.005 {
            let fill_r = Rect::from_min_size(
                bar_rect.min,
                Vec2::new(bar_rect.width() * anim_prog, bar_rect.height()),
            );
            ui.painter().rect_filled(fill_r, 3.0, ACCENT);
        }

        if !self.uninstall_mode {
            ui.add_space(16.0);
            setup_card(ui, |ui| {
                for (i, item) in snap.steps.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(8.0);
                    }
                    ui.horizontal(|ui| {
                        let (dot_col, text_col) = match item.status {
                            StepStatus::Done => (DOT_OK, TEXT_PRIMARY),
                            StepStatus::Active => (ACCENT, TEXT_BRIGHT),
                            StepStatus::Skipped => (TEXT_DIM, TEXT_DIM),
                            StepStatus::Error => (DANGER_SOFT, DANGER_SOFT),
                            StepStatus::Pending => (Color32::from_rgb(56, 62, 74), TEXT_MUTED),
                        };
                        let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 16.0), Sense::hover());
                        draw_hq_circle(ui.painter(), r.center(), 3.6, dot_col);
                        ui.label(RichText::new(item.title).size(12.6).color(text_col));
                    });
                }
            });
        }
    }

    fn render_success_page(&self, ui: &mut egui::Ui, snap: &SharedInstallState) {
        ui.add_space(10.0);
        setup_card(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(26.0, 26.0), Sense::hover());
                let c = r.center();
                draw_hq_circle(
                    ui.painter(),
                    c,
                    12.0,
                    Color32::from_rgba_unmultiplied(75, 163, 118, 36),
                );
                let ck_stroke = Stroke::new(1.8_f32, DOT_OK);
                ui.painter().line_segment(
                    [Pos2::new(c.x - 4.4, c.y + 0.3), Pos2::new(c.x - 1.1, c.y + 3.7)],
                    ck_stroke,
                );
                ui.painter().line_segment(
                    [Pos2::new(c.x - 1.1, c.y + 3.7), Pos2::new(c.x + 4.8, c.y - 3.3)],
                    ck_stroke,
                );
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Instalace dokončena")
                            .size(15.0)
                            .strong()
                            .color(TEXT_BRIGHT),
                    );
                    ui.label(RichText::new(&snap.summary).size(12.0).color(TEXT_MUTED));
                });
            });

            if snap.reboot_note {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(
                        "Poznámka: vJoy funguje ihned. Pro plnou aktivaci HidHide po první instalaci doporučujeme později restartovat PC.",
                    )
                    .size(11.8)
                    .color(TEXT_MUTED),
                );
            }
        });
    }

    fn render_error_page(&self, ui: &mut egui::Ui, snap: &SharedInstallState) {
        ui.add_space(10.0);
        setup_card(ui, |ui| {
            ui.label(
                RichText::new("Instalace se nezdařila")
                    .size(14.5)
                    .strong()
                    .color(DANGER_SOFT),
            );
            if let Some(ref err) = snap.error_message {
                ui.add_space(6.0);
                ui.label(RichText::new(err).size(12.2).color(TEXT_PRIMARY));
            }
        });
    }

    fn render_uninstall_confirm(&self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        setup_card(ui, |ui| {
            ui.label(
                RichText::new("Odinstalovat DualSense FFB?")
                    .size(15.0)
                    .strong()
                    .color(TEXT_BRIGHT),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(&self.install_dir_input)
                    .size(12.0)
                    .color(TEXT_MUTED),
            );
        });
    }

    fn render_uninstall_done(&self, ui: &mut egui::Ui, snap: &SharedInstallState) {
        ui.add_space(12.0);
        setup_card(ui, |ui| {
            ui.label(RichText::new(&snap.summary).size(13.8).color(TEXT_BRIGHT));
        });
    }
}

fn update_step(
    shared: &Arc<Mutex<SharedInstallState>>,
    idx: usize,
    status: StepStatus,
    frac: f32,
    detail: impl Into<String>,
) {
    if let Ok(mut g) = shared.lock() {
        if let Some(s) = g.steps.get_mut(idx) {
            s.status = status;
        }
        g.progress_frac = frac;
        g.detail_line = detail.into();
    }
}

fn fail_install(shared: &Arc<Mutex<SharedInstallState>>, idx: usize, err: String) {
    if let Ok(mut g) = shared.lock() {
        if let Some(s) = g.steps.get_mut(idx) {
            s.status = StepStatus::Error;
        }
        g.phase = WizardPhase::FinishedError;
        g.detail_line = "Instalace přerušena".to_string();
        g.error_message = Some(err);
    }
}

fn run_install_worker(
    install_dir: PathBuf,
    do_drivers: bool,
    do_acc: bool,
    do_desktop: bool,
    do_start_menu: bool,
    shared: Arc<Mutex<SharedInstallState>>,
) {
    update_step(
        &shared,
        0,
        StepStatus::Active,
        0.06,
        "Ukončuji případnou běžící instanci...",
    );
    terminate_running_studio_instances();
    update_step(&shared, 0, StepStatus::Done, 0.12, "Připraveno");

    update_step(&shared, 1, StepStatus::Active, 0.18, "Rozbaluji soubory aplikace...");
    if let Err(e) = fs::create_dir_all(&install_dir) {
        fail_install(
            &shared,
            1,
            format!("Nelze vytvořit složku {}: {e}", install_dir.display()),
        );
        return;
    }

    let app_bytes = match decompress_app_payload() {
        Ok(b) => b,
        Err(e) => {
            fail_install(&shared, 1, e);
            return;
        }
    };

    let target_exe = install_dir.join(APP_EXE_NAME);
    if let Err(e) = fs::write(&target_exe, &app_bytes) {
        fail_install(
            &shared,
            1,
            format!("Nelze zapsat {}: {e}", target_exe.display()),
        );
        return;
    }
    let _ = fs::write(install_dir.join("README.md"), EMBEDDED_README.as_bytes());

    let uninstall_exe = install_dir.join(UNINSTALL_EXE_NAME);
    if let Ok(self_exe) = std::env::current_exe() {
        if self_exe != uninstall_exe {
            let _ = fs::copy(&self_exe, &uninstall_exe);
        }
    }

    update_step(&shared, 1, StepStatus::Done, 0.34, "Soubory nainstalovány");

    let mut reboot_note = false;
    if do_drivers {
        update_step(
            &shared,
            2,
            StepStatus::Active,
            0.38,
            "Kontroluji ovladače vJoy a HidHide...",
        );
        let need_vjoy = !driver_installer::is_vjoy_dll_present();
        let need_hidhide = !driver_installer::is_hidhide_cli_present();

        let downloaded = if need_vjoy || need_hidhide {
            driver_installer::download_driver_installers(need_vjoy, need_hidhide, |msg, sub_p| {
                if let Ok(mut g) = shared.lock() {
                    g.progress_frac = 0.38 + sub_p * 0.34;
                    g.detail_line = msg.to_string();
                }
            })
            .ok()
        } else {
            Some((None, None))
        };

        let (vj_path, hh_path) = downloaded.unwrap_or((None, None));
        let _ = driver_installer::run_direct_driver_install_as_admin(
            vj_path.as_deref(),
            hh_path.as_deref(),
            1,
            Some(&target_exe),
            |step_msg| {
                if let Ok(mut g) = shared.lock() {
                    g.progress_frac = 0.76;
                    g.detail_line = step_msg.to_string();
                }
            },
        );

        if need_hidhide && driver_installer::is_hidhide_cli_present() {
            reboot_note = true;
        }

        update_step(&shared, 2, StepStatus::Done, 0.82, "Ovladače připraveny");
    } else {
        update_step(&shared, 2, StepStatus::Skipped, 0.82, "Ovladače přeskočeny");
    }

    let _ = steam_scanner::ensure_vjoy_sdl_analog_triggers_env();
    if do_acc {
        update_step(&shared, 3, StepStatus::Active, 0.86, "Nastavuji ACC & Quickdrive...");
        let _ = steam_scanner::ensure_acc_telemetry_enabled();
        let _ = steam_scanner::sync_acc_controls_steer_lock_900();
        update_step(&shared, 3, StepStatus::Done, 0.92, "Hry nastaveny");
    } else {
        update_step(&shared, 3, StepStatus::Skipped, 0.92, "ACC přeskočeno");
    }

    update_step(&shared, 4, StepStatus::Active, 0.96, "Vytvářím zástupce...");
    create_shortcuts(&install_dir, &target_exe, &uninstall_exe, do_desktop, do_start_menu);
    register_uninstaller_in_registry(&install_dir, &target_exe, &uninstall_exe);
    update_step(&shared, 4, StepStatus::Done, 1.0, "Hotovo");

    if let Ok(mut g) = shared.lock() {
        g.phase = WizardPhase::FinishedSuccess;
        g.reboot_note = reboot_note;
        g.installed_exe_path = Some(target_exe);
        g.summary = install_dir.display().to_string();
    }
}

fn run_silent_update_mode() -> i32 {
    terminate_running_studio_instances();
    let install_dir = read_existing_install_location().unwrap_or_else(default_install_dir);
    if fs::create_dir_all(&install_dir).is_err() {
        return 1;
    }
    let Ok(app_bytes) = decompress_app_payload() else {
        return 2;
    };
    let target_exe = install_dir.join(APP_EXE_NAME);
    if fs::write(&target_exe, &app_bytes).is_err() {
        return 3;
    }
    let _ = fs::write(install_dir.join("README.md"), EMBEDDED_README.as_bytes());
    let uninstall_exe = install_dir.join(UNINSTALL_EXE_NAME);
    if let Ok(self_exe) = std::env::current_exe() {
        if self_exe != uninstall_exe {
            let _ = fs::copy(&self_exe, &uninstall_exe);
        }
    }
    let _ = driver_installer::run_direct_driver_install_as_admin(
        None,
        None,
        1,
        Some(&target_exe),
        |_| {},
    );
    let _ = steam_scanner::ensure_vjoy_sdl_analog_triggers_env();
    register_uninstaller_in_registry(&install_dir, &target_exe, &uninstall_exe);
    launch_installed_app(&target_exe);
    0
}

fn decompress_app_payload() -> Result<Vec<u8>, String> {
    if COMPRESSED_APP_PAYLOAD.is_empty() {
        return Err("Instalační balíček neobsahuje binární payload aplikace.".to_string());
    }
    let mut decoder = ZlibDecoder::new(COMPRESSED_APP_PAYLOAD);
    let mut out = Vec::with_capacity(8 * 1024 * 1024);
    decoder
        .read_to_end(&mut out)
        .map_err(|e| format!("Chyba rozbalení archivu: {e}"))?;
    if out.len() < 64_000 || !out.starts_with(b"MZ") {
        return Err("Rozbalená binárka není platný Windows .exe soubor.".to_string());
    }
    Ok(out)
}

fn default_install_dir() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        if !local_app_data.trim().is_empty() {
            return PathBuf::from(local_app_data)
                .join("Programs")
                .join("DualSenseFFBStudioV2");
        }
    }
    PathBuf::from(r"C:\Program Files\DualSense FFB Studio v2")
}

fn launch_installed_app(exe_path: &Path) {
    let mut cmd = std::process::Command::new(exe_path);
    if let Some(parent) = exe_path.parent() {
        cmd.current_dir(parent);
    }
    let _ = cmd.spawn();
}

fn create_shortcuts(
    install_dir: &Path,
    target_exe: &Path,
    uninstall_exe: &Path,
    desktop: bool,
    start_menu: bool,
) {
    if desktop {
        if let Some(ud) = UserDirs::new() {
            if let Some(desk) = ud.desktop_dir() {
                let lnk_path = desk.join("DualSense FFB.lnk");
                let _ = fs::remove_file(desk.join("DualSense FFB Studio v2.lnk"));
                write_lnk_file(target_exe, install_dir, None, &lnk_path);
            }
        }
    }

    if start_menu {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let menu_dir = PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("DualSense FFB Studio v2");
            if fs::create_dir_all(&menu_dir).is_ok() {
                write_lnk_file(
                    target_exe,
                    install_dir,
                    None,
                    &menu_dir.join("DualSense FFB.lnk"),
                );
                write_lnk_file(
                    uninstall_exe,
                    install_dir,
                    Some("--uninstall"),
                    &menu_dir.join("Odinstalovat DualSense FFB.lnk"),
                );
            }
        }
    }
}

fn write_lnk_file(target: &Path, work_dir: &Path, args: Option<&str>, lnk_dest: &Path) {
    #[cfg(windows)]
    {
        let _ = fs::remove_file(lnk_dest);
        if let Ok(mut sl) = ShellLink::new(target) {
            sl.set_working_dir(Some(work_dir.to_string_lossy().into_owned()));
            sl.set_icon_location(Some(target.to_string_lossy().into_owned()));
            if let Some(a) = args {
                sl.set_arguments(Some(a.to_string()));
            }
            let _ = sl.create_lnk(lnk_dest);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (target, work_dir, args, lnk_dest);
    }
}

fn remove_shortcuts() {
    if let Some(ud) = UserDirs::new() {
        if let Some(desk) = ud.desktop_dir() {
            let _ = fs::remove_file(desk.join("DualSense FFB.lnk"));
            let _ = fs::remove_file(desk.join("DualSense FFB Studio v2.lnk"));
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let menu_dir = PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("DualSense FFB Studio v2");
        let _ = fs::remove_dir_all(menu_dir);
    }
}

fn terminate_running_studio_instances() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        };
        use windows_sys::Win32::System::Threading::{
            OpenProcess, TerminateProcess, PROCESS_TERMINATE,
        };

        let mut terminated_any = false;
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return;
            }
            let mut entry: PROCESSENTRY32W = core::mem::zeroed();
            entry.dwSize = core::mem::size_of::<PROCESSENTRY32W>() as u32;

            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let end = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe_name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                    if exe_name.eq_ignore_ascii_case(APP_EXE_NAME) {
                        let h_proc = OpenProcess(PROCESS_TERMINATE, 0, entry.th32ProcessID);
                        if !h_proc.is_null() {
                            let _ = TerminateProcess(h_proc, 0);
                            let _ = CloseHandle(h_proc);
                            terminated_any = true;
                        }
                    }
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }

        if terminated_any {
            thread::sleep(Duration::from_millis(500));
        }
    }
}

fn read_existing_uninstall_reg_sz(value_name: &str) -> Option<String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
        };

        unsafe {
            let subkey: Vec<u16> =
                "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\DualSenseFFBStudioV2\0"
                    .encode_utf16()
                    .collect();
            let mut hkey: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
                return None;
            }
            let val_name: Vec<u16> = format!("{value_name}\0").encode_utf16().collect();
            let mut buf = [0u16; 520];
            let mut byte_len = (buf.len() * 2) as u32;
            let mut reg_type = 0u32;
            let res = RegQueryValueExW(
                hkey,
                val_name.as_ptr(),
                std::ptr::null_mut(),
                &mut reg_type,
                buf.as_mut_ptr() as *mut u8,
                &mut byte_len,
            );
            RegCloseKey(hkey);
            if res == 0 && reg_type == REG_SZ {
                let u16_len = (byte_len as usize / 2).saturating_sub(1);
                let s = String::from_utf16_lossy(&buf[..u16_len])
                    .trim_end_matches('\0')
                    .to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = value_name;
        None
    }
}

fn read_existing_install_location() -> Option<PathBuf> {
    read_existing_uninstall_reg_sz("InstallLocation").map(PathBuf::from)
}

fn read_existing_installed_version() -> Option<String> {
    read_existing_uninstall_reg_sz("DisplayVersion")
}

fn register_uninstaller_in_registry(install_dir: &Path, target_exe: &Path, uninstall_exe: &Path) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegCreateKeyW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, REG_DWORD, REG_SZ,
        };

        unsafe fn set_sz(hkey: HKEY, name: &str, value: &str) {
            let name_w: Vec<u16> = format!("{name}\0").encode_utf16().collect();
            let val_w: Vec<u16> = format!("{value}\0").encode_utf16().collect();
            let _ = RegSetValueExW(
                hkey,
                name_w.as_ptr(),
                0,
                REG_SZ,
                val_w.as_ptr() as *const u8,
                (val_w.len() * 2) as u32,
            );
        }

        unsafe fn set_dword(hkey: HKEY, name: &str, value: u32) {
            let name_w: Vec<u16> = format!("{name}\0").encode_utf16().collect();
            let _ = RegSetValueExW(
                hkey,
                name_w.as_ptr(),
                0,
                REG_DWORD,
                &value as *const u32 as *const u8,
                4,
            );
        }

        unsafe {
            let subkey: Vec<u16> =
                "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\DualSenseFFBStudioV2\0"
                    .encode_utf16()
                    .collect();
            let mut hkey: HKEY = std::ptr::null_mut();
            if RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut hkey) == 0 {
                set_sz(hkey, "DisplayName", "DualSense FFB");
                set_sz(hkey, "DisplayVersion", SETUP_VERSION);
                set_sz(hkey, "Publisher", "DualSense FFB");
                set_sz(hkey, "DisplayIcon", &target_exe.to_string_lossy());
                set_sz(hkey, "InstallLocation", &install_dir.to_string_lossy());
                set_sz(
                    hkey,
                    "UninstallString",
                    &format!("\"{}\" --uninstall", uninstall_exe.display()),
                );
                set_dword(hkey, "NoModify", 1);
                set_dword(hkey, "NoRepair", 1);
                RegCloseKey(hkey);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (install_dir, target_exe, uninstall_exe);
    }
}

fn remove_uninstaller_from_registry() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
        unsafe {
            let subkey: Vec<u16> =
                "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\DualSenseFFBStudioV2\0"
                    .encode_utf16()
                    .collect();
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, subkey.as_ptr());
        }
    }
}

// ==================== SDÍLENÉ KOMPONENTY MĚKKÉHO GRAFITOVÉHO STYLU ====================

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * inv + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * inv + b.b() as f32 * t).round() as u8,
        (a.a() as f32 * inv + b.a() as f32 * t).round() as u8,
    )
}

fn draw_pill_switch(ui: &mut egui::Ui, id_salt: &str, value: &mut bool) -> bool {
    let id = ui.make_persistent_id(id_salt);
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(38.0, 21.0), Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let anim_t = ui.ctx().animate_bool_with_time(id, *value, 0.16);
    let track_col = lerp_color(Color32::from_rgb(45, 49, 59), ACCENT, anim_t);
    ui.painter().rect_filled(rect, 10.5, track_col);

    let knob_x = rect.left() + 10.5 + anim_t * 17.0;
    draw_hq_circle(
        ui.painter(),
        Pos2::new(knob_x, rect.center().y),
        7.8,
        Color32::from_rgb(238, 241, 246),
    );
    resp.changed()
}

fn option_switch_row(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: &str,
    hint: Option<&str>,
    value: &mut bool,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.6).color(TEXT_PRIMARY));
        if let Some(h) = hint {
            ui.label(RichText::new(format!("· {h}")).size(11.5).color(TEXT_DIM));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            draw_pill_switch(ui, id_salt, value);
        });
    });
}

/// Rovnoměrně po oblouku navzorkovaný G2 superelipsový kvadrant (25 bodů / kvadrant = 100 vrcholů na kartu)
const G2_QUADRANT_N35: [(f32, f32); 25] = [
    (1.000000, 0.000000),
    (0.999970, 0.072828),
    (0.999674, 0.144254),
    (0.998666, 0.215709),
    (0.996344, 0.287466),
    (0.991961, 0.359489),
    (0.984746, 0.430567),
    (0.973612, 0.501549),
    (0.957438, 0.571616),
    (0.934999, 0.639911),
    (0.905098, 0.705265),
    (0.866976, 0.765922),
    (0.820151, 0.820519),
    (0.765708, 0.867133),
    (0.705020, 0.905229),
    (0.639632, 0.935107),
    (0.571300, 0.957525),
    (0.501190, 0.973681),
    (0.430156, 0.984798),
    (0.359013, 0.991999),
    (0.286898, 0.996370),
    (0.215001, 0.998681),
    (0.143294, 0.999682),
    (0.071214, 0.999972),
    (0.000000, 1.000000),
];

const HQ_CIRCLE_48: [(f32, f32); 48] = [
    (1.000000, 0.000000),
    (0.991445, 0.130526),
    (0.965926, 0.258819),
    (0.923880, 0.382683),
    (0.866025, 0.500000),
    (0.793353, 0.608761),
    (0.707107, 0.707107),
    (0.608761, 0.793353),
    (0.500000, 0.866025),
    (0.382683, 0.923880),
    (0.258819, 0.965926),
    (0.130526, 0.991445),
    (0.000000, 1.000000),
    (-0.130526, 0.991445),
    (-0.258819, 0.965926),
    (-0.382683, 0.923880),
    (-0.500000, 0.866025),
    (-0.608761, 0.793353),
    (-0.707107, 0.707107),
    (-0.793353, 0.608761),
    (-0.866025, 0.500000),
    (-0.923880, 0.382683),
    (-0.965926, 0.258819),
    (-0.991445, 0.130526),
    (-1.000000, 0.000000),
    (-0.991445, -0.130526),
    (-0.965926, -0.258819),
    (-0.923880, -0.382683),
    (-0.866025, -0.500000),
    (-0.793353, -0.608761),
    (-0.707107, -0.707107),
    (-0.608761, -0.793353),
    (-0.500000, -0.866025),
    (-0.382683, -0.923880),
    (-0.258819, -0.965926),
    (-0.130526, -0.991445),
    (-0.000000, -1.000000),
    (0.130526, -0.991445),
    (0.258819, -0.965926),
    (0.382683, -0.923880),
    (0.500000, -0.866025),
    (0.608761, -0.793353),
    (0.707107, -0.707107),
    (0.793353, -0.608761),
    (0.866025, -0.500000),
    (0.923880, -0.382683),
    (0.965926, -0.258819),
    (0.991445, -0.130526),
];

fn draw_hq_circle(painter: &egui::Painter, center: Pos2, radius: f32, fill: Color32) {
    let mut pts = Vec::with_capacity(48);
    for &(ux, uy) in &HQ_CIRCLE_48 {
        pts.push(Pos2::new(center.x + radius * ux, center.y + radius * uy));
    }
    painter.add(egui::Shape::convex_polygon(pts, fill, Stroke::NONE));
}

fn snap_rect_center_px(rect: Rect, ppp: f32) -> Rect {
    let p = ppp.max(1.0);
    let sc = |v: f32| ((v * p - 0.5).round() + 0.5) / p;
    Rect::from_min_max(
        Pos2::new(sc(rect.min.x), sc(rect.min.y)),
        Pos2::new(sc(rect.max.x), sc(rect.max.y)),
    )
}

fn g2_rounded_rect_points(rect: Rect, radius: f32) -> Vec<Pos2> {
    let max_r = (rect.width().min(rect.height()) * 0.5).max(0.0);
    let a = (radius * 1.48).min(max_r);
    if a < 1.0 {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }

    let mut pts = Vec::with_capacity(100);
    let c_br = Pos2::new(rect.right() - a, rect.bottom() - a);
    for &(u, v) in &G2_QUADRANT_N35 {
        pts.push(Pos2::new(c_br.x + a * u, c_br.y + a * v));
    }
    let c_bl = Pos2::new(rect.left() + a, rect.bottom() - a);
    for &(u, v) in G2_QUADRANT_N35.iter().rev() {
        pts.push(Pos2::new(c_bl.x - a * u, c_bl.y + a * v));
    }
    let c_tl = Pos2::new(rect.left() + a, rect.top() + a);
    for &(u, v) in &G2_QUADRANT_N35 {
        pts.push(Pos2::new(c_tl.x - a * u, c_tl.y - a * v));
    }
    let c_tr = Pos2::new(rect.right() - a, rect.top() + a);
    for &(u, v) in G2_QUADRANT_N35.iter().rev() {
        pts.push(Pos2::new(c_tr.x + a * u, c_tr.y - a * v));
    }
    pts
}

fn paint_g2_rect(painter: &egui::Painter, rect: Rect, radius: f32, fill: Color32, stroke: Stroke) {
    if rect.width() <= 0.5 || rect.height() <= 0.5 {
        return;
    }
    let aligned = if stroke.width > 0.0 {
        snap_rect_center_px(rect, painter.ctx().pixels_per_point())
    } else {
        rect
    };
    let pts = g2_rounded_rect_points(aligned, radius);
    painter.add(egui::Shape::convex_polygon(pts, fill, stroke));
}

fn draw_g2_btn(
    ui: &mut egui::Ui,
    label: &str,
    size: Vec2,
    base_fill: Color32,
    text_col: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if resp.hovered() {
        lerp_color(base_fill, Color32::WHITE, 0.11)
    } else {
        base_fill
    };
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    paint_g2_rect(ui.painter(), rect, 9.5, fill, Stroke::NONE);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(12.8, egui::FontFamily::Name(Arc::from("semibold"))),
        text_col,
    );
    resp
}

fn draw_vector_win_btn(ui: &mut egui::Ui, is_close: bool, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(28.0, 26.0),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    if enabled && resp.hovered() {
        let fill = if is_close {
            Color32::from_rgb(158, 59, 69)
        } else {
            BG_BTN_HOVER
        };
        paint_g2_rect(ui.painter(), rect, 6.5, fill, Stroke::NONE);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let fg = if !enabled {
        TEXT_DIM
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        TEXT_MUTED
    };
    let c = rect.center();
    let st = Stroke::new(1.45_f32, fg);
    if is_close {
        let d = 4.2;
        ui.painter()
            .line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], st);
        ui.painter()
            .line_segment([Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)], st);
    } else {
        ui.painter()
            .line_segment([Pos2::new(c.x - 4.8, c.y), Pos2::new(c.x + 4.8, c.y)], st);
    }
    resp
}

fn setup_card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    let bg_idx = ui.painter().add(egui::Shape::Noop);
    let inner = egui::Frame::none()
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
    let aligned = snap_rect_center_px(inner.response.rect, ui.ctx().pixels_per_point());
    let pts = g2_rounded_rect_points(aligned, 13.0);
    ui.painter().set(
        bg_idx,
        egui::Shape::convex_polygon(pts, BG_CARD, Stroke::new(1.0_f32, BORDER_CARD)),
    );
}

fn apply_soft_graphite_installer_theme(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let win_fonts_dir = std::env::var("WINDIR")
        .map(|w| PathBuf::from(w).join("Fonts"))
        .unwrap_or_else(|_| PathBuf::from(r"C:\Windows\Fonts"));
    let mut loaded_sb = false;

    if let Ok(bytes) = std::fs::read(win_fonts_dir.join("segoeui.ttf")) {
        fonts
            .font_data
            .insert("win_segoe_ui".to_string(), egui::FontData::from_owned(bytes));
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            fam.insert(0, "win_segoe_ui".to_string());
        }
    }
    if let Ok(bytes) = std::fs::read(win_fonts_dir.join("seguisb.ttf")) {
        fonts
            .font_data
            .insert("win_segoe_sb".to_string(), egui::FontData::from_owned(bytes));
        loaded_sb = true;
    }
    if let Ok(bytes) = std::fs::read(win_fonts_dir.join("consola.ttf")) {
        fonts
            .font_data
            .insert("win_consolas".to_string(), egui::FontData::from_owned(bytes));
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            fam.insert(0, "win_consolas".to_string());
        }
    }
    let mut sb_chain = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if loaded_sb {
        sb_chain.insert(0, "win_segoe_sb".to_string());
    }
    fonts
        .families
        .insert(egui::FontFamily::Name(Arc::from("semibold")), sb_chain);
    ctx.set_fonts(fonts);

    ctx.tessellation_options_mut(|opt| {
        opt.prerasterized_discs = false;
        opt.feathering = true;
        opt.feathering_size_in_pixels = 0.85;
        opt.round_text_to_pixels = true;
        opt.bezier_tolerance = 0.02;
    });

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_APP;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = BG_WELL;
    visuals.override_text_color = Some(TEXT_PRIMARY);

    let r8 = egui::Rounding::same(8.0);
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.rounding = r8;

    visuals.widgets.inactive.bg_fill = BG_BTN;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.rounding = r8;

    visuals.widgets.hovered.bg_fill = BG_BTN_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.rounding = r8;

    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.bg_stroke = Stroke::NONE;
    visuals.widgets.active.rounding = r8;

    visuals.selection.bg_fill = ACCENT;
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    ctx.set_style(style);
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--silent-update") {
        std::process::exit(run_silent_update_mode());
    }

    let uninstall_mode = args.iter().any(|a| a == "--uninstall");
    let win_size = if uninstall_mode {
        [500.0, 265.0]
    } else {
        [620.0, 445.0]
    };

    let icon = egui::IconData {
        rgba: APP_ICON_64_RGBA.to_vec(),
        width: 64,
        height: 64,
    };

    let viewport = egui::ViewportBuilder::default()
        .with_title(if uninstall_mode {
            format!("DualSense FFB v{SETUP_VERSION} – Odinstalace")
        } else {
            format!("DualSense FFB v{SETUP_VERSION} – Instalace")
        })
        .with_inner_size(win_size)
        .with_resizable(false)
        .with_icon(Arc::new(icon))
        .with_decorations(false);

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "DualSense FFB Setup",
        native_options,
        Box::new(move |cc| Ok(Box::new(SetupWizardApp::new(cc, uninstall_mode)))),
    )
}
