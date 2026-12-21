use crate::config::{CornerStyle, DualSenseInputId, UiThemePreset};
use crate::hid_dualsense::DualSenseInputState;
use crate::led_engine::LedOutputState;
use egui::{
    Align2, Color32, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Id, Pos2, Rect,
    ResizeDirection, Response, Sense, Shape, Stroke, Ui, Vec2, ViewportCommand,
};
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::Arc;

/// Rovnoměrně po oblouku navzorkovaný kvadrant G2 superelipsy (|x/a|^3.5 + |y/a|^3.5 = 1, 25 bodů / kvadrant = 100 vrcholů na kartu)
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

/// Vysokorozlišovací 48-vrcholová jednotková kružnice (nahrazuje rozmazané bitmapové disky z texturového atlasu egui)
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

#[derive(Debug, Clone, Copy)]
pub struct UiPalette {
    pub is_light: bool,
    pub bg_app: Color32,
    pub bg_topbar: Color32,
    pub bg_sidebar: Color32,
    pub bg_card: Color32,
    pub bg_subcard: Color32,
    pub bg_well: Color32,
    pub bg_btn: Color32,
    pub bg_btn_hover: Color32,
    pub bg_track: Color32,
    pub border_subtle: Color32,
    pub border_card: Color32,

    pub text_primary: Color32,
    pub text_bright: Color32,
    pub text_muted: Color32,
    pub text_dim: Color32,

    pub accent: Color32,
    pub accent_fg: Color32,
    pub knob_fill: Color32,
    pub dot_ok: Color32,
    pub live_green: Color32,
    pub dot_warn: Color32,
    pub danger_soft: Color32,
}

impl UiPalette {
    pub fn from_preset(preset: UiThemePreset) -> Self {
        match preset {
            UiThemePreset::SoftGraphiteBlue => Self {
                is_light: false,
                bg_app: Color32::from_rgb(24, 26, 31),
                bg_topbar: Color32::from_rgb(20, 22, 26),
                bg_sidebar: Color32::from_rgb(21, 23, 27),
                bg_card: Color32::from_rgb(32, 35, 42),
                bg_subcard: Color32::from_rgb(26, 29, 35),
                bg_well: Color32::from_rgb(22, 24, 29),
                bg_btn: Color32::from_rgb(38, 42, 50),
                bg_btn_hover: Color32::from_rgb(48, 53, 64),
                bg_track: Color32::from_rgb(44, 49, 59),
                border_subtle: Color32::from_rgb(38, 42, 51),
                border_card: Color32::from_rgb(43, 47, 57),
                text_primary: Color32::from_rgb(222, 226, 234),
                text_bright: Color32::from_rgb(241, 244, 249),
                text_muted: Color32::from_rgb(142, 149, 163),
                text_dim: Color32::from_rgb(108, 116, 130),
                accent: Color32::from_rgb(79, 134, 247),
                accent_fg: Color32::WHITE,
                knob_fill: Color32::from_rgb(242, 245, 250),
                dot_ok: Color32::from_rgb(75, 163, 118),
                live_green: Color32::from_rgb(87, 196, 139),
                dot_warn: Color32::from_rgb(216, 164, 76),
                danger_soft: Color32::from_rgb(216, 118, 126),
            },
            UiThemePreset::CarbonAmber => Self {
                is_light: false,
                bg_app: Color32::from_rgb(22, 21, 20),
                bg_topbar: Color32::from_rgb(18, 17, 16),
                bg_sidebar: Color32::from_rgb(19, 18, 17),
                bg_card: Color32::from_rgb(31, 29, 27),
                bg_subcard: Color32::from_rgb(25, 23, 21),
                bg_well: Color32::from_rgb(20, 19, 17),
                bg_btn: Color32::from_rgb(40, 37, 34),
                bg_btn_hover: Color32::from_rgb(52, 48, 44),
                bg_track: Color32::from_rgb(46, 43, 39),
                border_subtle: Color32::from_rgb(43, 40, 37),
                border_card: Color32::from_rgb(48, 44, 40),
                text_primary: Color32::from_rgb(232, 227, 220),
                text_bright: Color32::from_rgb(246, 242, 237),
                text_muted: Color32::from_rgb(152, 144, 134),
                text_dim: Color32::from_rgb(115, 108, 100),
                accent: Color32::from_rgb(223, 138, 59),
                accent_fg: Color32::WHITE,
                knob_fill: Color32::from_rgb(247, 244, 239),
                dot_ok: Color32::from_rgb(84, 172, 120),
                live_green: Color32::from_rgb(95, 198, 138),
                dot_warn: Color32::from_rgb(223, 138, 59),
                danger_soft: Color32::from_rgb(220, 115, 110),
            },
            UiThemePreset::ObsidianMono => Self {
                is_light: false,
                bg_app: Color32::from_rgb(19, 19, 21),
                bg_topbar: Color32::from_rgb(15, 15, 17),
                bg_sidebar: Color32::from_rgb(17, 17, 19),
                bg_card: Color32::from_rgb(27, 27, 30),
                bg_subcard: Color32::from_rgb(22, 22, 25),
                bg_well: Color32::from_rgb(17, 17, 20),
                bg_btn: Color32::from_rgb(36, 36, 41),
                bg_btn_hover: Color32::from_rgb(48, 48, 54),
                bg_track: Color32::from_rgb(42, 42, 48),
                border_subtle: Color32::from_rgb(38, 38, 43),
                border_card: Color32::from_rgb(44, 44, 50),
                text_primary: Color32::from_rgb(230, 230, 236),
                text_bright: Color32::from_rgb(248, 248, 252),
                text_muted: Color32::from_rgb(140, 140, 150),
                text_dim: Color32::from_rgb(104, 104, 114),
                accent: Color32::from_rgb(228, 230, 238),
                accent_fg: Color32::from_rgb(18, 19, 22),
                knob_fill: Color32::from_rgb(20, 21, 24),
                dot_ok: Color32::from_rgb(92, 180, 132),
                live_green: Color32::from_rgb(104, 200, 148),
                dot_warn: Color32::from_rgb(214, 170, 88),
                danger_soft: Color32::from_rgb(218, 118, 124),
            },
            UiThemePreset::DaylightAluminum => Self {
                is_light: true,
                bg_app: Color32::from_rgb(236, 238, 242),
                bg_topbar: Color32::from_rgb(227, 230, 236),
                bg_sidebar: Color32::from_rgb(230, 233, 239),
                bg_card: Color32::from_rgb(248, 249, 251),
                bg_subcard: Color32::from_rgb(239, 241, 246),
                bg_well: Color32::from_rgb(232, 235, 241),
                bg_btn: Color32::from_rgb(224, 228, 236),
                bg_btn_hover: Color32::from_rgb(212, 217, 228),
                bg_track: Color32::from_rgb(206, 212, 224),
                border_subtle: Color32::from_rgb(212, 217, 227),
                border_card: Color32::from_rgb(214, 219, 230),
                text_primary: Color32::from_rgb(32, 36, 44),
                text_bright: Color32::from_rgb(16, 19, 26),
                text_muted: Color32::from_rgb(98, 106, 122),
                text_dim: Color32::from_rgb(126, 134, 148),
                accent: Color32::from_rgb(59, 118, 239),
                accent_fg: Color32::WHITE,
                knob_fill: Color32::WHITE,
                dot_ok: Color32::from_rgb(46, 152, 98),
                live_green: Color32::from_rgb(46, 164, 104),
                dot_warn: Color32::from_rgb(205, 138, 38),
                danger_soft: Color32::from_rgb(198, 72, 82),
            },
        }
    }
}

/// Vrátí FontId pro polotučné (Semibold) ostré nadpisy a velké hodnoty (např. '0°')
pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("semibold")))
}

/// Načte ostré systémové písmo Windows (Segoe UI + Segoe UI Semibold + Consolas) a zapne čistě vektorovou teselaci
/// bez rozmazaných předrasterizovaných bitmapových koleček z texturového atlasu.
pub fn install_crisp_fonts_and_tessellation(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let win_fonts_dir = std::env::var("WINDIR")
        .map(|w| PathBuf::from(w).join("Fonts"))
        .unwrap_or_else(|_| PathBuf::from(r"C:\Windows\Fonts"));

    let mut loaded_semibold = false;

    if let Ok(bytes) = std::fs::read(win_fonts_dir.join("segoeui.ttf")) {
        fonts
            .font_data
            .insert("win_segoe_ui".to_string(), FontData::from_owned(bytes));
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            fam.insert(0, "win_segoe_ui".to_string());
        }
    }

    if let Ok(bytes) = std::fs::read(win_fonts_dir.join("seguisb.ttf")) {
        fonts
            .font_data
            .insert("win_segoe_sb".to_string(), FontData::from_owned(bytes));
        loaded_semibold = true;
    }

    if let Ok(bytes) = std::fs::read(win_fonts_dir.join("consola.ttf")) {
        fonts
            .font_data
            .insert("win_consolas".to_string(), FontData::from_owned(bytes));
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
            fam.insert(0, "win_consolas".to_string());
        }
    }

    // Vždy zaregistrujeme rodinu "semibold", aby FontFamily::Name("semibold") fungovala na Windows i v Linux testech
    let mut sb_chain = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if loaded_semibold {
        sb_chain.insert(0, "win_segoe_sb".to_string());
    }
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("semibold")), sb_chain);

    ctx.set_fonts(fonts);

    ctx.tessellation_options_mut(|opt| {
        // Zakáže rozmazaná bitmapová kolečka z texturového atlasu!
        opt.prerasterized_discs = false;
        opt.feathering = true;
        opt.feathering_size_in_pixels = 0.85;
        opt.round_text_to_pixels = true;
        opt.bezier_tolerance = 0.02;
    });
}

#[inline]
pub fn snap_to_pixel(val: f32, ppp: f32) -> f32 {
    let p = ppp.max(1.0);
    (val * p).round() / p
}

#[inline]
pub fn snap_to_pixel_center(val: f32, ppp: f32) -> f32 {
    let p = ppp.max(1.0);
    ((val * p - 0.5).round() + 0.5) / p
}

#[inline]
pub fn snap_pos_to_pixel(pos: Pos2, ppp: f32) -> Pos2 {
    Pos2::new(snap_to_pixel(pos.x, ppp), snap_to_pixel(pos.y, ppp))
}

#[inline]
pub fn snap_rect_to_pixels(rect: Rect, ppp: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(snap_to_pixel(rect.min.x, ppp), snap_to_pixel(rect.min.y, ppp)),
        Pos2::new(snap_to_pixel(rect.max.x, ppp), snap_to_pixel(rect.max.y, ppp)),
    )
}

#[inline]
pub fn snap_rect_for_1px_stroke(rect: Rect, ppp: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(
            snap_to_pixel_center(rect.min.x, ppp),
            snap_to_pixel_center(rect.min.y, ppp),
        ),
        Pos2::new(
            snap_to_pixel_center(rect.max.x, ppp),
            snap_to_pixel_center(rect.max.y, ppp),
        ),
    )
}

/// Vykreslí dokonale ostrý 48-úhelníkový vektorový kruh (nahrazuje rozmazané bitmapové disky i 16-úhelníky egui)
pub fn draw_hq_circle(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    fill: Color32,
    stroke: Stroke,
) {
    if radius <= 0.1 {
        return;
    }
    let mut pts = Vec::with_capacity(48);
    for &(ux, uy) in &HQ_CIRCLE_48 {
        pts.push(Pos2::new(center.x + radius * ux, center.y + radius * uy));
    }
    painter.add(Shape::convex_polygon(pts, fill, stroke));
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * inv + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * inv + b.b() as f32 * t).round() as u8,
        (a.a() as f32 * inv + b.a() as f32 * t).round() as u8,
    )
}

/// Vygeneruje 100-bodový konvexní polygon se skutečným G2 spojitým zaoblením rohů (Squircle / Superelipsa n = 3.5)
pub fn g2_rounded_rect_points(rect: Rect, nominal_radius: f32) -> Vec<Pos2> {
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);
    let a = (nominal_radius * 1.52).min(w * 0.5).min(h * 0.5);
    if a < 1.0 {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }

    let mut pts = Vec::with_capacity(100);
    let l = rect.left();
    let r = rect.right();
    let t = rect.top();
    let b = rect.bottom();

    // 1. Pravý dolní roh (0 -> PI/2)
    let cx1 = r - a;
    let cy1 = b - a;
    for &(u, v) in &G2_QUADRANT_N35 {
        pts.push(Pos2::new(cx1 + u * a, cy1 + v * a));
    }

    // 2. Levý dolní roh (PI/2 -> PI)
    let cx2 = l + a;
    let cy2 = b - a;
    for &(u, v) in G2_QUADRANT_N35.iter().rev() {
        pts.push(Pos2::new(cx2 - u * a, cy2 + v * a));
    }

    // 3. Levý horní roh (PI -> 3PI/2)
    let cx3 = l + a;
    let cy3 = t + a;
    for &(u, v) in &G2_QUADRANT_N35 {
        pts.push(Pos2::new(cx3 - u * a, cy3 - v * a));
    }

    // 4. Pravý horní roh (3PI/2 -> 2PI)
    let cx4 = r - a;
    let cy4 = t + a;
    for &(u, v) in G2_QUADRANT_N35.iter().rev() {
        pts.push(Pos2::new(cx4 + u * a, cy4 - v * a));
    }

    pts
}

pub fn make_styled_rect_shape(
    rect: Rect,
    radius: f32,
    fill: Color32,
    stroke: Stroke,
    corners: CornerStyle,
    ppp: f32,
) -> Shape {
    let aligned = if stroke.width > 0.0 {
        snap_rect_for_1px_stroke(rect, ppp)
    } else {
        snap_rect_to_pixels(rect, ppp)
    };

    match corners {
        CornerStyle::Sharp => Shape::Rect(egui::epaint::RectShape::new(
            aligned,
            egui::Rounding::ZERO,
            fill,
            stroke,
        )),
        CornerStyle::G1 => Shape::Rect(egui::epaint::RectShape::new(
            aligned,
            egui::Rounding::same(radius),
            fill,
            stroke,
        )),
        CornerStyle::G2 => {
            if radius <= 0.5 {
                Shape::Rect(egui::epaint::RectShape::new(
                    aligned,
                    egui::Rounding::ZERO,
                    fill,
                    stroke,
                ))
            } else {
                Shape::convex_polygon(g2_rounded_rect_points(aligned, radius), fill, stroke)
            }
        }
    }
}

pub fn paint_rounded_rect(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    fill: Color32,
    stroke: Stroke,
    corners: CornerStyle,
) {
    let ppp = painter.ctx().pixels_per_point();
    painter.add(make_styled_rect_shape(
        rect, radius, fill, stroke, corners, ppp,
    ));
}

/// Vykreslí kartu s ostrým pixel-aligned obrysem a zvoleným stylem rohů (Hranaté / G1 / G2)
pub fn g2_card_frame(
    ui: &mut Ui,
    _pal: &UiPalette,
    corners: CornerStyle,
    radius: f32,
    margin: egui::Margin,
    fill: Color32,
    border: Option<Color32>,
    add_contents: impl FnOnce(&mut Ui),
) {
    let bg_idx = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::none()
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
    let stroke = border
        .map(|c| Stroke::new(1.0_f32, c))
        .unwrap_or(Stroke::NONE);
    let ppp = ui.ctx().pixels_per_point();
    let shape = make_styled_rect_shape(inner.response.rect, radius, fill, stroke, corners, ppp);
    ui.painter().set(bg_idx, shape);
}

/// Tlačítko vykreslené se zvoleným stylem rohů (Hranaté / G1 / G2) a ostrým písmem
pub fn draw_g2_button(
    ui: &mut Ui,
    label: &str,
    min_size: Vec2,
    is_primary: bool,
    is_selected: bool,
    enabled: bool,
    pal: &UiPalette,
    corners: CornerStyle,
) -> Response {
    let font = if is_primary || is_selected {
        font_semibold(12.4)
    } else {
        FontId::proportional(12.4)
    };
    let text_galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let desired = Vec2::new(
        (text_galley.size().x + 22.0).max(min_size.x),
        (text_galley.size().y + 12.0).max(min_size.y),
    );
    let (rect, resp) = ui.allocate_exact_size(
        desired,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let (fill, fg) = if is_primary || is_selected {
        let base = pal.accent;
        let col = if enabled && resp.hovered() {
            lerp_color(base, Color32::WHITE, 0.10)
        } else if !enabled {
            lerp_color(base, pal.bg_card, 0.45)
        } else {
            base
        };
        (col, pal.accent_fg)
    } else {
        let col = if !enabled {
            pal.bg_subcard
        } else if resp.hovered() {
            pal.bg_btn_hover
        } else {
            pal.bg_btn
        };
        let txt = if !enabled {
            pal.text_dim
        } else if resp.hovered() {
            pal.text_bright
        } else {
            pal.text_primary
        };
        (col, txt)
    };

    paint_rounded_rect(ui.painter(), rect, 8.5, fill, Stroke::NONE, corners);
    let ppp = ui.ctx().pixels_per_point();
    ui.painter().text(
        snap_pos_to_pixel(rect.center(), ppp),
        Align2::CENTER_CENTER,
        label,
        font,
        fg,
    );
    resp
}

/// Interaktivní vizuální výběr tvaru rohů (Hranaté / G1 / G2) se zvětšeným nákresem křivosti rohu
pub fn draw_visual_corner_selector(
    ui: &mut Ui,
    current: &mut CornerStyle,
    pal: &UiPalette,
) -> bool {
    let mut changed = false;
    let total_w = ui.available_width();
    let gap = 8.0;
    let card_w = ((total_w - gap * 2.0) / 3.0).max(88.0);
    let card_h = 78.0;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        for &style in CornerStyle::ALL {
            let is_active = *current == style;
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
            if resp.clicked() && !is_active {
                *current = style;
                changed = true;
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }

            let fill = if is_active {
                lerp_color(pal.bg_card, pal.accent, if pal.is_light { 0.12 } else { 0.16 })
            } else if resp.hovered() {
                pal.bg_btn_hover
            } else {
                pal.bg_card
            };
            let stroke = if is_active {
                Stroke::new(1.5_f32, pal.accent)
            } else {
                Stroke::new(1.0_f32, pal.border_card)
            };

            // Každá dlaždice má sama tvar rohů, který reprezentuje!
            paint_rounded_rect(ui.painter(), rect, 10.0, fill, stroke, style);

            // Horní oblast: zvětšený vektorový diagram levého horního rohu
            let painter = ui.painter_at(rect);
            let ppp = ui.ctx().pixels_per_point();
            let diag_origin = snap_pos_to_pixel(
                Pos2::new(rect.center().x - 17.0, rect.top() + 11.0),
                ppp,
            );
            let arm_x = 34.0_f32;
            let arm_y = 22.0_f32;

            let curve_col = if is_active {
                if pal.is_light {
                    pal.accent
                } else {
                    pal.text_bright
                }
            } else {
                pal.text_primary
            };
            let guide_col = Color32::from_rgba_unmultiplied(
                pal.text_muted.r(),
                pal.text_muted.g(),
                pal.text_muted.b(),
                75,
            );
            let accent_dot = pal.accent;
            let main_stroke = Stroke::new(2.0_f32, curve_col);

            match style {
                CornerStyle::Sharp => {
                    // Ostrý 90° roh ┌──
                    let p_bot = Pos2::new(diag_origin.x, diag_origin.y + arm_y);
                    let p_corner = diag_origin;
                    let p_right = Pos2::new(diag_origin.x + arm_x, diag_origin.y);
                    painter.add(Shape::line(vec![p_bot, p_corner, p_right], main_stroke));

                    // Malá pravouhlá značka uvnitř 90° rohu
                    let sq = 6.5;
                    painter.add(Shape::line(
                        vec![
                            Pos2::new(p_corner.x, p_corner.y + sq),
                            Pos2::new(p_corner.x + sq, p_corner.y + sq),
                            Pos2::new(p_corner.x + sq, p_corner.y),
                        ],
                        Stroke::new(1.0_f32, guide_col),
                    ));
                    let v_box = Rect::from_center_size(p_corner, Vec2::splat(4.2));
                    painter.rect_filled(v_box, 0.0, accent_dot);
                }
                CornerStyle::G1 => {
                    // Tečné vodící přímky do ostrého rohu
                    painter.line_segment(
                        [
                            Pos2::new(diag_origin.x, diag_origin.y + 13.0),
                            diag_origin,
                        ],
                        Stroke::new(1.0_f32, guide_col),
                    );
                    painter.line_segment(
                        [
                            diag_origin,
                            Pos2::new(diag_origin.x + 13.0, diag_origin.y),
                        ],
                        Stroke::new(1.0_f32, guide_col),
                    );

                    // Kruhový oblouk poloměru R = 13 + rovné úseky (G1 skok křivosti v tečném bodě)
                    let r = 13.0_f32;
                    let arc_c = Pos2::new(diag_origin.x + r, diag_origin.y + r);
                    let mut path = Vec::with_capacity(20);
                    path.push(Pos2::new(diag_origin.x, diag_origin.y + arm_y));
                    for i in 0..=16 {
                        let a = std::f32::consts::PI + std::f32::consts::FRAC_PI_2 * (i as f32 / 16.0);
                        path.push(Pos2::new(arc_c.x + r * a.cos(), arc_c.y + r * a.sin()));
                    }
                    path.push(Pos2::new(diag_origin.x + arm_x, diag_origin.y));
                    painter.add(Shape::line(path, main_stroke));

                    // Tečné body napojení kružnice
                    draw_hq_circle(
                        &painter,
                        Pos2::new(diag_origin.x, diag_origin.y + r),
                        2.2,
                        accent_dot,
                        Stroke::NONE,
                    );
                    draw_hq_circle(
                        &painter,
                        Pos2::new(diag_origin.x + r, diag_origin.y),
                        2.2,
                        accent_dot,
                        Stroke::NONE,
                    );
                }
                CornerStyle::G2 => {
                    // Jemný referenční G1 oblouk na pozadí pro okamžité vizuální porovnání s G2
                    let r_ref = 12.5_f32;
                    let ref_c = Pos2::new(diag_origin.x + r_ref, diag_origin.y + r_ref);
                    let mut ref_pts = Vec::with_capacity(13);
                    for i in 0..=12 {
                        let a = std::f32::consts::PI + std::f32::consts::FRAC_PI_2 * (i as f32 / 12.0);
                        ref_pts.push(Pos2::new(
                            ref_c.x + r_ref * a.cos(),
                            ref_c.y + r_ref * a.sin(),
                        ));
                    }
                    painter.add(Shape::line(ref_pts, Stroke::new(1.0_f32, guide_col)));

                    // Plynulá G2 superelipsa (delší náběh a = 19, nulová křivost v napojení)
                    let a = 19.0_f32;
                    let c_g2 = Pos2::new(diag_origin.x + a, diag_origin.y + a);
                    let mut path = Vec::with_capacity(28);
                    path.push(Pos2::new(diag_origin.x, diag_origin.y + arm_y));
                    for &(u, v) in &G2_QUADRANT_N35 {
                        let px = c_g2.x - u * a;
                        let py = c_g2.y - v * a;
                        if py <= diag_origin.y + arm_y {
                            path.push(Pos2::new(px, py));
                        }
                    }
                    path.push(Pos2::new(diag_origin.x + arm_x, diag_origin.y));
                    painter.add(Shape::line(path, main_stroke));

                    // Hladké G2 přechodové body
                    draw_hq_circle(
                        &painter,
                        Pos2::new(diag_origin.x, (diag_origin.y + a).min(diag_origin.y + arm_y)),
                        2.2,
                        accent_dot,
                        Stroke::NONE,
                    );
                    draw_hq_circle(
                        &painter,
                        Pos2::new(diag_origin.x + a, diag_origin.y),
                        2.2,
                        accent_dot,
                        Stroke::NONE,
                    );
                }
            }

            // Popisek a podtitulek pod nákresem
            painter.text(
                snap_pos_to_pixel(Pos2::new(rect.center().x, rect.bottom() - 24.0), ppp),
                Align2::CENTER_CENTER,
                style.title_cz(),
                font_semibold(12.2),
                if is_active {
                    pal.text_bright
                } else {
                    pal.text_primary
                },
            );
            painter.text(
                snap_pos_to_pixel(Pos2::new(rect.center().x, rect.bottom() - 10.0), ppp),
                Align2::CENTER_CENTER,
                style.subtitle_cz(),
                FontId::proportional(10.6),
                pal.text_muted,
            );
        }
    });

    changed
}

pub fn apply_palette_to_egui(ctx: &egui::Context, pal: &UiPalette, corners: CornerStyle) {
    let mut visuals = if pal.is_light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };

    let widget_r = match corners {
        CornerStyle::Sharp => egui::Rounding::ZERO,
        CornerStyle::G1 | CornerStyle::G2 => egui::Rounding::same(8.0),
    };
    let win_r = match corners {
        CornerStyle::Sharp => egui::Rounding::ZERO,
        CornerStyle::G1 | CornerStyle::G2 => egui::Rounding::same(12.0),
    };

    visuals.panel_fill = pal.bg_app;
    visuals.window_fill = pal.bg_card;
    visuals.window_rounding = win_r;
    visuals.window_stroke = Stroke::new(1.0_f32, pal.border_card);
    visuals.extreme_bg_color = pal.bg_well;
    visuals.override_text_color = Some(pal.text_primary);

    visuals.widgets.noninteractive.bg_fill = pal.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.noninteractive.rounding = widget_r;

    visuals.widgets.inactive.bg_fill = pal.bg_btn;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.inactive.rounding = widget_r;

    visuals.widgets.hovered.bg_fill = pal.bg_btn_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal.text_bright);
    visuals.widgets.hovered.rounding = widget_r;

    visuals.widgets.active.bg_fill = pal.accent;
    visuals.widgets.active.bg_stroke = Stroke::NONE;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, pal.accent_fg);
    visuals.widgets.active.rounding = widget_r;

    visuals.selection.bg_fill = pal.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent_fg);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.bar_inner_margin = 2.0;
    style.spacing.scroll.bar_outer_margin = 2.0;
    style.animation_time = 0.17;
    ctx.set_style(style);
}

#[derive(Debug, Clone, Copy)]
pub enum WinCtrlIcon {
    Minimize,
    Maximize { is_maximized: bool },
    Close,
}

/// Vektorové systémové tlačítko okna (— / □ / ×) – zarovnané na fyzické pixely
pub fn draw_vector_win_button(
    ui: &mut Ui,
    kind: WinCtrlIcon,
    enabled: bool,
    pal: &UiPalette,
    corners: CornerStyle,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(28.0, 26.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let is_close = matches!(kind, WinCtrlIcon::Close);

    if enabled && resp.hovered() {
        let fill = if is_close {
            Color32::from_rgb(172, 58, 68)
        } else {
            pal.bg_btn_hover
        };
        paint_rounded_rect(ui.painter(), rect, 6.0, fill, Stroke::NONE, corners);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let col = if !enabled {
        pal.text_dim
    } else if resp.hovered() {
        if is_close {
            Color32::WHITE
        } else {
            pal.text_bright
        }
    } else {
        pal.text_muted
    };

    let ppp = ui.ctx().pixels_per_point();
    let c = snap_pos_to_pixel(rect.center(), ppp);
    let s = Stroke::new(1.45_f32, col);
    match kind {
        WinCtrlIcon::Minimize => {
            let y = snap_to_pixel_center(c.y, ppp);
            ui.painter()
                .line_segment([Pos2::new(c.x - 4.5, y), Pos2::new(c.x + 4.5, y)], s);
        }
        WinCtrlIcon::Maximize { is_maximized } => {
            if is_maximized {
                let back = snap_rect_for_1px_stroke(
                    Rect::from_center_size(Pos2::new(c.x + 1.2, c.y - 1.2), Vec2::splat(6.8)),
                    ppp,
                );
                let front = snap_rect_for_1px_stroke(
                    Rect::from_center_size(Pos2::new(c.x - 1.2, c.y + 1.2), Vec2::splat(6.8)),
                    ppp,
                );
                ui.painter().rect_stroke(back, 0.8, s);
                ui.painter().rect_filled(front, 0.8, pal.bg_topbar);
                ui.painter().rect_stroke(front, 0.8, s);
            } else {
                let r = snap_rect_for_1px_stroke(Rect::from_center_size(c, Vec2::splat(8.2)), ppp);
                ui.painter().rect_stroke(r, 1.0, s);
            }
        }
        WinCtrlIcon::Close => {
            ui.painter().line_segment(
                [Pos2::new(c.x - 4.0, c.y - 4.0), Pos2::new(c.x + 4.0, c.y + 4.0)],
                s,
            );
            ui.painter().line_segment(
                [Pos2::new(c.x + 4.0, c.y - 4.0), Pos2::new(c.x - 4.0, c.y + 4.0)],
                s,
            );
        }
    }

    resp
}

/// Umožní plynule měnit velikost bezrámečkového okna za všechny hrany i rohy na Windows
pub fn handle_borderless_resize_edges(
    ctx: &egui::Context,
    is_maximized: bool,
    is_mini: bool,
    pal: &UiPalette,
) {
    if is_maximized || is_mini {
        return;
    }
    let screen = ctx.screen_rect();
    let m = 5.0;
    let c = 12.0;

    let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
    let primary_pressed = ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));

    if let Some(p) = pointer_pos {
        let left = p.x <= screen.left() + c;
        let right = p.x >= screen.right() - c;
        let top = p.y <= screen.top() + c;
        let bottom = p.y <= screen.bottom() - c;

        let edge_left = p.x <= screen.left() + m;
        let edge_right = p.x >= screen.right() - m;
        let edge_top = p.y <= screen.top() + m;
        let edge_bottom = p.y >= screen.bottom() - m;

        let dir = if left && top && (edge_left || edge_top) {
            Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe))
        } else if right && top && (edge_right || edge_top) {
            Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw))
        } else if left && bottom && (edge_left || edge_bottom) {
            Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw))
        } else if right && bottom {
            Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe))
        } else if edge_left {
            Some((ResizeDirection::West, CursorIcon::ResizeHorizontal))
        } else if edge_right {
            Some((ResizeDirection::East, CursorIcon::ResizeHorizontal))
        } else if edge_top {
            Some((ResizeDirection::North, CursorIcon::ResizeVertical))
        } else if edge_bottom {
            Some((ResizeDirection::South, CursorIcon::ResizeVertical))
        } else {
            None
        };

        if let Some((resize_dir, icon)) = dir {
            ctx.set_cursor_icon(icon);
            if primary_pressed {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(resize_dir));
            }
        }
    }

    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        Id::new("resize_corner_grip"),
    ));
    let br = screen.right_bottom();
    let grip_col = Color32::from_rgba_unmultiplied(
        pal.text_muted.r(),
        pal.text_muted.g(),
        pal.text_muted.b(),
        90,
    );
    let stroke = Stroke::new(1.2_f32, grip_col);
    painter.line_segment(
        [Pos2::new(br.x - 11.0, br.y - 3.0), Pos2::new(br.x - 3.0, br.y - 11.0)],
        stroke,
    );
    painter.line_segment(
        [Pos2::new(br.x - 7.0, br.y - 3.0), Pos2::new(br.x - 3.0, br.y - 7.0)],
        stroke,
    );
}

/// Plynule animovaný přepínač (Switch) s ostrým 48-vrcholovým kolečkem (nebo hranatým jezdcem v režimu Hranaté)
pub fn draw_pill_switch(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    value: &mut bool,
    pal: &UiPalette,
) -> bool {
    let id = ui.make_persistent_id(id_salt);
    let desired = Vec2::new(38.0, 21.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let anim_t = ui.ctx().animate_bool_with_time(id, *value, 0.16);
    let track_col = lerp_color(pal.bg_track, pal.accent, anim_t);
    let knob_col = if *value {
        pal.knob_fill
    } else {
        Color32::from_rgb(236, 239, 245)
    };

    let is_sharp = ui.visuals().window_rounding == egui::Rounding::ZERO;
    let ppp = ui.ctx().pixels_per_point();
    let painter = ui.painter();
    let aligned_rect = snap_rect_to_pixels(rect, ppp);

    if is_sharp {
        painter.rect_filled(aligned_rect, 0.0, track_col);
        let knob_x = aligned_rect.left() + 10.5 + anim_t * 17.0;
        let knob_r = snap_rect_to_pixels(
            Rect::from_center_size(Pos2::new(knob_x, aligned_rect.center().y), Vec2::splat(15.0)),
            ppp,
        );
        painter.rect_filled(knob_r, 0.0, knob_col);
    } else {
        painter.rect_filled(aligned_rect, 10.5, track_col);
        let knob_x = aligned_rect.left() + 10.5 + anim_t * 17.0;
        draw_hq_circle(
            painter,
            Pos2::new(knob_x, aligned_rect.center().y),
            7.8,
            knob_col,
            Stroke::NONE,
        );
    }

    resp.changed()
}

pub fn draw_help_tip(ui: &mut Ui, tip_text: &str, pal: &UiPalette) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
    let fill = if resp.hovered() {
        pal.bg_btn_hover
    } else {
        pal.bg_btn
    };
    let ppp = ui.ctx().pixels_per_point();
    let c = snap_pos_to_pixel(rect.center(), ppp);
    draw_hq_circle(ui.painter(), c, 7.6, fill, Stroke::NONE);
    ui.painter().text(
        c,
        Align2::CENTER_CENTER,
        "?",
        font_semibold(10.5),
        pal.text_muted,
    );
    resp.on_hover_text(tip_text);
}

/// Vykreslí ostrý posuvník přesně do předaného obdélníku `rect` (s vnitřní rezervou 9 px)
pub fn draw_clean_slider_in_rect(
    ui: &mut Ui,
    rect: Rect,
    id_salt: impl std::hash::Hash,
    value: &mut f32,
    range: RangeInclusive<f32>,
    step: Option<f32>,
    pal: &UiPalette,
) -> bool {
    let id = ui.make_persistent_id(id_salt);
    let resp = ui.interact(rect, id, Sense::click_and_drag());

    let min_v = *range.start();
    let max_v = *range.end();
    let span = (max_v - min_v).max(1e-6);

    let pad = 9.0;
    let track_left = rect.left() + pad;
    let track_right = (rect.right() - pad).max(track_left + 10.0);
    let usable = (track_right - track_left).max(1.0);

    let mut changed = false;
    if resp.is_pointer_button_down_on() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - track_left) / usable).clamp(0.0, 1.0);
            let mut next = min_v + t * span;
            if let Some(st) = step {
                if st > 0.0 {
                    next = (next / st).round() * st;
                }
            }
            next = next.clamp(min_v, max_v);
            if (*value - next).abs() > 1e-4 {
                *value = next;
                changed = true;
            }
        }
    }

    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let hover_t = ui
        .ctx()
        .animate_bool_with_time(id.with("hov"), resp.hovered() || resp.dragged(), 0.13);

    let is_sharp = ui.visuals().window_rounding == egui::Rounding::ZERO;
    let ppp = ui.ctx().pixels_per_point();
    let cy = snap_to_pixel(rect.center().y, ppp);
    let norm = ((*value - min_v) / span).clamp(0.0, 1.0);
    let thumb_x = track_left + norm * usable;
    let track_r = if is_sharp { 0.0 } else { 2.5 };

    let painter = ui.painter();
    let full_track = snap_rect_to_pixels(
        Rect::from_min_max(
            Pos2::new(track_left, cy - 2.5),
            Pos2::new(track_right, cy + 2.5),
        ),
        ppp,
    );
    painter.rect_filled(full_track, track_r, pal.bg_track);

    if thumb_x > track_left + 0.5 {
        let active_track = snap_rect_to_pixels(
            Rect::from_min_max(
                Pos2::new(track_left, cy - 2.5),
                Pos2::new(thumb_x, cy + 2.5),
            ),
            ppp,
        );
        painter.rect_filled(active_track, track_r, pal.accent);
    }

    let thumb_pos = Pos2::new(thumb_x, cy);
    if hover_t > 0.01 {
        draw_hq_circle(
            painter,
            thumb_pos,
            7.5 + hover_t * 4.0,
            Color32::from_rgba_unmultiplied(
                pal.accent.r(),
                pal.accent.g(),
                pal.accent.b(),
                (38.0 * hover_t) as u8,
            ),
            Stroke::NONE,
        );
    }

    let r = 6.6 + hover_t * 0.8;
    let center_fill = if pal.is_light {
        Color32::WHITE
    } else {
        Color32::from_rgb(241, 244, 249)
    };

    if is_sharp {
        let sq = snap_rect_for_1px_stroke(
            Rect::from_center_size(thumb_pos, Vec2::splat(r * 1.85)),
            ppp,
        );
        painter.rect_filled(sq, 0.0, center_fill);
        painter.rect_stroke(sq, 0.0, Stroke::new(2.0_f32, pal.accent));
    } else {
        draw_hq_circle(
            painter,
            thumb_pos,
            r,
            center_fill,
            Stroke::new(2.0_f32, pal.accent),
        );
    }

    changed
}

pub fn draw_nav_icon(painter: &egui::Painter, center: Pos2, tab_index: usize, color: Color32) {
    let ppp = painter.ctx().pixels_per_point();
    let center = snap_pos_to_pixel(center, ppp);
    let s = Stroke::new(1.5_f32, color);
    match tab_index {
        0 => {
            for (dx, dy) in [(-3.6, -3.6), (3.6, -3.6), (-3.6, 3.6), (3.6, 3.6)] {
                let r = snap_rect_for_1px_stroke(
                    Rect::from_center_size(Pos2::new(center.x + dx, center.y + dy), Vec2::splat(5.0)),
                    ppp,
                );
                painter.rect_stroke(r, 1.1, s);
            }
        }
        1 => {
            draw_hq_circle(painter, center, 7.0, Color32::TRANSPARENT, s);
            draw_hq_circle(painter, center, 2.1, Color32::TRANSPARENT, s);
            painter.line_segment(
                [Pos2::new(center.x - 6.8, center.y), Pos2::new(center.x - 2.2, center.y)],
                s,
            );
            painter.line_segment(
                [Pos2::new(center.x + 2.2, center.y), Pos2::new(center.x + 6.8, center.y)],
                s,
            );
            painter.line_segment(
                [Pos2::new(center.x, center.y + 2.2), Pos2::new(center.x, center.y + 6.8)],
                s,
            );
        }
        2 => {
            let pts = vec![
                Pos2::new(center.x - 6.5, center.y + 5.5),
                Pos2::new(center.x - 2.0, center.y + 3.5),
                Pos2::new(center.x + 2.0, center.y - 2.0),
                Pos2::new(center.x + 6.5, center.y - 5.5),
            ];
            painter.add(Shape::line(pts, s));
            draw_hq_circle(
                painter,
                Pos2::new(center.x + 2.0, center.y - 2.0),
                2.2,
                color,
                Stroke::NONE,
            );
        }
        _ => {
            let r = snap_rect_for_1px_stroke(
                Rect::from_center_size(center, Vec2::new(14.5, 7.5)),
                ppp,
            );
            painter.rect_stroke(r, 3.5, s);
            for dx in [-3.6, 0.0, 3.6] {
                draw_hq_circle(
                    painter,
                    Pos2::new(center.x + dx, center.y),
                    1.2,
                    color,
                    Stroke::NONE,
                );
            }
        }
    }
}

pub fn draw_gear_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let ppp = painter.ctx().pixels_per_point();
    let center = snap_pos_to_pixel(center, ppp);
    let s = Stroke::new(1.5_f32, color);
    draw_hq_circle(painter, center, 2.5, Color32::TRANSPARENT, s);
    draw_hq_circle(
        painter,
        center,
        5.3,
        Color32::TRANSPARENT,
        Stroke::new(1.25_f32, color),
    );
    for i in 0..8 {
        let a = (i as f32) * std::f32::consts::FRAC_PI_4;
        let p1 = Pos2::new(center.x + 5.1 * a.cos(), center.y + 5.1 * a.sin());
        let p2 = Pos2::new(center.x + 7.1 * a.cos(), center.y + 7.1 * a.sin());
        painter.line_segment([p1, p2], s);
    }
}

/// Ikona palety pro rychlé přepínání 4 designů v horní liště
pub fn draw_palette_icon(painter: &egui::Painter, center: Pos2, accent: Color32, fg: Color32) {
    let ppp = painter.ctx().pixels_per_point();
    let center = snap_pos_to_pixel(center, ppp);
    draw_hq_circle(
        painter,
        center,
        6.6,
        Color32::TRANSPARENT,
        Stroke::new(1.4_f32, fg),
    );
    draw_hq_circle(
        painter,
        Pos2::new(center.x - 2.2, center.y - 2.0),
        1.55,
        accent,
        Stroke::NONE,
    );
    draw_hq_circle(
        painter,
        Pos2::new(center.x + 2.4, center.y - 1.6),
        1.35,
        fg,
        Stroke::NONE,
    );
    draw_hq_circle(
        painter,
        Pos2::new(center.x + 1.2, center.y + 2.5),
        1.45,
        accent,
        Stroke::NONE,
    );
}

/// Vysokopřesný vektorový ukazatel úhlu volantu (v2.5):
/// - Základní 360° mezikruží i aktivní oblouk sdílejí IDENTICKOU střednici `mid_radius` (192 segmentů, 0 px posun!)
/// - 48-vrcholové vektorové koncovky i středová polohová tečka (žádné rozmazané bitmapy z atlasu fontů!)
/// - Jemná stupnice po 30° a ostré Semibold písmo zarovnané na fyzické pixely
pub fn draw_clean_wheel_ring(
    ui: &mut Ui,
    displayed_angle_deg: f32,
    in_game_angle_deg: f32,
    max_angle_deg: f32,
    clutch_suppressed: bool,
    compact_mini: bool,
    pal: &UiPalette,
) {
    let side = if compact_mini { 68.0 } else { 212.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let painter = ui.painter_at(rect);
    let ppp = ui.ctx().pixels_per_point();
    let center = snap_pos_to_pixel(rect.center(), ppp);
    let mid_radius: f32 = if compact_mini { 25.0 } else { 80.0 };
    let ring_w: f32 = if compact_mini { 5.4 } else { 10.6 };

    // 1. Základní 360° mezikruží (192 vrcholů přesně po střednici `mid_radius` – žádné `.outside()` vyosení!)
    let ring_segments: usize = if compact_mini { 96 } else { 192 };
    let mut base_ring_pts = Vec::with_capacity(ring_segments);
    for i in 0..ring_segments {
        let a = std::f32::consts::TAU * (i as f32 / ring_segments as f32);
        base_ring_pts.push(Pos2::new(
            center.x + mid_radius * a.cos(),
            center.y + mid_radius * a.sin(),
        ));
    }
    painter.add(Shape::closed_line(
        base_ring_pts,
        Stroke::new(ring_w, pal.bg_track),
    ));

    // Jemné referenční rysky ciferníku po 30° na vnitřním obvodu (zvyšují vizuální ostrost a čitelnost úhlu)
    let start_a = -std::f32::consts::FRAC_PI_2;
    if !compact_mini {
        let inner_r = mid_radius - ring_w * 0.5 - 3.0;
        let tick_col_minor = Color32::from_rgba_unmultiplied(
            pal.text_dim.r(),
            pal.text_dim.g(),
            pal.text_dim.b(),
            75,
        );
        let tick_col_major = Color32::from_rgba_unmultiplied(
            pal.text_muted.r(),
            pal.text_muted.g(),
            pal.text_muted.b(),
            135,
        );
        for step in 0..12 {
            let deg = (step as f32) * 30.0;
            let a = start_a + deg.to_radians();
            let is_cardinal = step % 3 == 0;
            let len = if is_cardinal { 4.5 } else { 2.6 };
            let p0 = Pos2::new(
                center.x + (inner_r - len) * a.cos(),
                center.y + (inner_r - len) * a.sin(),
            );
            let p1 = Pos2::new(center.x + inner_r * a.cos(), center.y + inner_r * a.sin());
            painter.line_segment(
                [p0, p1],
                Stroke::new(
                    if is_cardinal { 1.3_f32 } else { 1.0_f32 },
                    if is_cardinal {
                        tick_col_major
                    } else {
                        tick_col_minor
                    },
                ),
            );
        }
    }

    let half_lock = (max_angle_deg * 0.5).max(45.0);
    let lock_ratio = (displayed_angle_deg.abs() / half_lock).clamp(0.0, 1.2);
    let arc_col = if lock_ratio >= 0.98 {
        pal.danger_soft
    } else if clutch_suppressed {
        pal.dot_warn
    } else {
        pal.accent
    };

    // Ostré rysky nastaveného dorazu (Soft-Lock) přesně vycentrované na `mid_radius`
    if !compact_mini && half_lock < 179.0 {
        for sign in [-1.0_f32, 1.0_f32] {
            let la = start_a + (sign * half_lock).to_radians();
            let p_in = Pos2::new(
                center.x + (mid_radius - ring_w * 0.5 - 2.6) * la.cos(),
                center.y + (mid_radius - ring_w * 0.5 - 2.6) * la.sin(),
            );
            let p_out = Pos2::new(
                center.x + (mid_radius + ring_w * 0.5 + 2.6) * la.cos(),
                center.y + (mid_radius + ring_w * 0.5 + 2.6) * la.sin(),
            );
            painter.line_segment([p_in, p_out], Stroke::new(1.6_f32, pal.text_muted));
        }
    }

    // 2. Aktivní barevný oblouk (1° fyzicky = 1° na kruhu, krok <= 1.8°)
    let physical_rad = displayed_angle_deg.to_radians();
    let sweep = physical_rad.clamp(-std::f32::consts::TAU, std::f32::consts::TAU);
    let top_12_pt = Pos2::new(center.x, center.y - mid_radius);
    let marker_a = start_a + physical_rad;
    let marker_pos = Pos2::new(
        center.x + mid_radius * marker_a.cos(),
        center.y + mid_radius * marker_a.sin(),
    );

    if sweep.abs() > 0.010 {
        draw_hq_circle(&painter, top_12_pt, ring_w * 0.5, arc_col, Stroke::NONE);
        draw_hq_circle(&painter, marker_pos, ring_w * 0.5, arc_col, Stroke::NONE);

        let steps = ((sweep.abs().to_degrees() / 1.8).ceil() as usize).clamp(12, 200);
        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let a = start_a + sweep * (i as f32 / steps as f32);
            pts.push(Pos2::new(
                center.x + mid_radius * a.cos(),
                center.y + mid_radius * a.sin(),
            ));
        }
        painter.add(Shape::line(pts, Stroke::new(ring_w, arc_col)));
    }

    // 3. Ostrá 48-vrcholová polohová tečka přesně na střednici `mid_radius`
    let dot_r = if compact_mini { 3.0 } else { 4.8 };
    let dot_fill = if pal.is_light {
        Color32::WHITE
    } else if pal.accent.r() > 210 && pal.accent.b() > 210 {
        Color32::WHITE
    } else {
        Color32::from_rgb(248, 250, 253)
    };
    let dot_outline = if pal.is_light {
        Stroke::new(1.3_f32, pal.accent)
    } else {
        Stroke::new(
            1.1_f32,
            Color32::from_rgba_unmultiplied(12, 14, 18, 150),
        )
    };
    draw_hq_circle(&painter, marker_pos, dot_r, dot_fill, dot_outline);

    // 4. Ostrý centrální odečet úhlu (Semibold, zarovnaný na fyzické pixely)
    if !compact_mini {
        let rounded = displayed_angle_deg.round() as i32;
        let angle_txt = if rounded > 0 {
            format!("+{rounded}°")
        } else {
            format!("{rounded}°")
        };
        painter.text(
            snap_pos_to_pixel(Pos2::new(center.x, center.y - 7.0), ppp),
            Align2::CENTER_CENTER,
            angle_txt,
            font_semibold(25.0),
            pal.text_bright,
        );

        let sub_txt = if clutch_suppressed {
            "Gyro spojka".to_string()
        } else if (displayed_angle_deg - in_game_angle_deg).abs() < 1.5 {
            format!("1:1 · rozsah {max_angle_deg:.0}°")
        } else {
            format!("ACC {:+.0}° · rozsah {max_angle_deg:.0}°", in_game_angle_deg)
        };
        painter.text(
            snap_pos_to_pixel(Pos2::new(center.x, center.y + 18.0), ppp),
            Align2::CENTER_CENTER,
            sub_txt,
            FontId::proportional(11.8),
            pal.text_muted,
        );
    }
}

/// 10-bodový editor křivky odporu s ostrými 48-vrcholovými body a živou tečkou aktuálního stisku
pub fn draw_clean_curve_editor(
    ui: &mut Ui,
    curve: &mut [f32; 10],
    live_trigger_pos: f32,
    effective_power_cap_pct: f32,
    pal: &UiPalette,
    corners: CornerStyle,
) -> bool {
    let mut changed = false;
    let width = ui.available_width().max(240.0);
    let size = Vec2::new(width, 166.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let ppp = ui.ctx().pixels_per_point();

    paint_rounded_rect(&painter, rect, 11.0, pal.bg_well, Stroke::NONE, corners);

    let pad_x = 22.0;
    let pad_y = 18.0;
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + pad_x, rect.top() + pad_y),
        Pos2::new(rect.right() - pad_x, rect.bottom() - pad_y),
    );

    let mid_y = snap_to_pixel_center(plot.center().y, ppp);
    painter.line_segment(
        [Pos2::new(plot.left(), mid_y), Pos2::new(plot.right(), mid_y)],
        Stroke::new(1.0_f32, pal.border_subtle),
    );

    let cap_frac = (effective_power_cap_pct / 100.0).clamp(0.0, 1.0);
    let cap_y = snap_to_pixel_center(plot.bottom() - cap_frac * plot.height(), ppp);
    let dash_count = 28;
    let seg_w = plot.width() / (dash_count as f32 * 2.0);
    let dash_col = Color32::from_rgba_unmultiplied(
        pal.text_muted.r(),
        pal.text_muted.g(),
        pal.text_muted.b(),
        75,
    );
    for d in 0..dash_count {
        let x0 = plot.left() + (d as f32 * 2.0) * seg_w;
        let x1 = (x0 + seg_w).min(plot.right());
        painter.line_segment(
            [Pos2::new(x0, cap_y), Pos2::new(x1, cap_y)],
            Stroke::new(1.0_f32, dash_col),
        );
    }

    if response.is_pointer_button_down_on() {
        if let Some(pos) = response.interact_pointer_pos() {
            if plot.expand(16.0).contains(pos) {
                let rel_x = ((pos.x - plot.left()) / plot.width()).clamp(0.0, 1.0);
                let idx = ((rel_x * 9.0).round() as usize).min(9);
                let val = ((plot.bottom() - pos.y) / plot.height()).clamp(0.02, 1.0);
                if (curve[idx] - val).abs() > 0.003 {
                    curve[idx] = val;
                    changed = true;
                }
            }
        }
    }
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }

    let mut pts = Vec::with_capacity(10);
    for (i, &val) in curve.iter().enumerate() {
        let x = plot.left() + (i as f32 / 9.0) * plot.width();
        let y = plot.bottom() - val.clamp(0.0, 1.0) * plot.height();
        pts.push(Pos2::new(x, y));
    }

    let fill_col = Color32::from_rgba_unmultiplied(
        pal.accent.r(),
        pal.accent.g(),
        pal.accent.b(),
        28,
    );
    for i in 0..9 {
        let quad = vec![
            Pos2::new(pts[i].x, plot.bottom()),
            pts[i],
            pts[i + 1],
            Pos2::new(pts[i + 1].x, plot.bottom()),
        ];
        painter.add(Shape::convex_polygon(quad, fill_col, Stroke::NONE));
    }

    painter.add(Shape::line(pts.clone(), Stroke::new(2.2_f32, pal.accent)));

    let handle_fill = if pal.is_light {
        Color32::WHITE
    } else {
        pal.text_bright
    };
    for pt in &pts {
        if corners == CornerStyle::Sharp {
            let sq = snap_rect_for_1px_stroke(Rect::from_center_size(*pt, Vec2::splat(7.6)), ppp);
            painter.rect_filled(sq, 0.0, handle_fill);
            painter.rect_stroke(sq, 0.0, Stroke::new(1.8_f32, pal.accent));
        } else {
            draw_hq_circle(
                &painter,
                *pt,
                4.2,
                handle_fill,
                Stroke::new(1.8_f32, pal.accent),
            );
        }
    }

    // Živá tečka aktuálního stisku přímo na křivce
    let t = live_trigger_pos.clamp(0.0, 1.0);
    let pos_f = t * 9.0;
    let idx0 = (pos_f.floor() as usize).min(8);
    let frac = pos_f - idx0 as f32;
    let interp_val = curve[idx0] * (1.0 - frac) + curve[idx0 + 1] * frac;
    let live_pt = Pos2::new(
        plot.left() + t * plot.width(),
        plot.bottom() - interp_val.clamp(0.0, 1.0) * plot.height(),
    );

    draw_hq_circle(
        &painter,
        live_pt,
        9.0,
        Color32::from_rgba_unmultiplied(
            pal.live_green.r(),
            pal.live_green.g(),
            pal.live_green.b(),
            48,
        ),
        Stroke::NONE,
    );
    draw_hq_circle(&painter, live_pt, 4.8, pal.live_green, Stroke::NONE);

    changed
}

pub fn draw_clean_led_preview(
    ui: &mut Ui,
    leds: &LedOutputState,
    pal: &UiPalette,
    corners: CornerStyle,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(300.0, 118.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let ppp = ui.ctx().pixels_per_point();
    let c = snap_pos_to_pixel(rect.center(), ppp);

    let is_lit = leds.side_rgb[0] > 8 || leds.side_rgb[1] > 8 || leds.side_rgb[2] > 8;
    let side_col = if is_lit {
        Color32::from_rgb(leds.side_rgb[0], leds.side_rgb[1], leds.side_rgb[2])
    } else {
        pal.bg_track
    };

    let pad_rect = Rect::from_center_size(Pos2::new(c.x, c.y - 11.0), Vec2::new(186.0, 70.0));
    paint_rounded_rect(
        &painter,
        pad_rect,
        12.0,
        pal.bg_well,
        Stroke::new(1.5_f32, pal.bg_track),
        corners,
    );

    let left_top = Pos2::new(pad_rect.left() - 8.0, pad_rect.top() + 9.0);
    let left_bot = Pos2::new(pad_rect.left() - 4.0, pad_rect.bottom() - 7.0);
    let right_top = Pos2::new(pad_rect.right() + 8.0, pad_rect.top() + 9.0);
    let right_bot = Pos2::new(pad_rect.right() + 4.0, pad_rect.bottom() - 7.0);

    if is_lit {
        let glow = Color32::from_rgba_unmultiplied(side_col.r(), side_col.g(), side_col.b(), 45);
        painter.line_segment([left_top, left_bot], Stroke::new(9.0_f32, glow));
        painter.line_segment([right_top, right_bot], Stroke::new(9.0_f32, glow));
    }
    painter.line_segment([left_top, left_bot], Stroke::new(4.0_f32, side_col));
    painter.line_segment([right_top, right_bot], Stroke::new(4.0_f32, side_col));

    let y_leds = snap_to_pixel(pad_rect.bottom() + 15.0, ppp);
    let lit_player_col = if pal.is_light {
        pal.accent
    } else {
        Color32::from_rgb(240, 243, 248)
    };
    let pill_r = if corners == CornerStyle::Sharp {
        0.0
    } else {
        2.0
    };
    for i in 0..5 {
        let x = c.x + (i as f32 - 2.0) * 20.0;
        let r = snap_rect_to_pixels(
            Rect::from_center_size(Pos2::new(x, y_leds), Vec2::new(12.0, 4.0)),
            ppp,
        );
        let col = if leds.player_leds_bools[i] {
            lit_player_col
        } else {
            pal.bg_track
        };
        painter.rect_filled(r, pill_r, col);
    }
}

pub fn draw_visual_dualsense_picker(
    ui: &mut Ui,
    current: DualSenseInputId,
    live_input: &DualSenseInputState,
    pal: &UiPalette,
    corners: CornerStyle,
) -> Option<DualSenseInputId> {
    let mut picked: Option<DualSenseInputId> = None;

    if live_input.connected {
        for &candidate in DualSenseInputId::ALL {
            if matches!(
                candidate,
                DualSenseInputId::LeftStickMove | DualSenseInputId::RightStickMove
            ) {
                continue;
            }
            if live_input.is_input_active(candidate) {
                picked = Some(candidate);
                break;
            }
        }
    }

    let (rect, _) = ui.allocate_exact_size(Vec2::new(360.0, 200.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let ppp = ui.ctx().pixels_per_point();
    paint_rounded_rect(&painter, rect, 11.0, pal.bg_well, Stroke::NONE, corners);

    let c = snap_pos_to_pixel(Pos2::new(rect.center().x, rect.center().y + 6.0), ppp);
    let body_fill = pal.bg_card;
    let body_stroke = Stroke::new(1.5_f32, pal.border_card);

    let mid_body = Rect::from_center_size(Pos2::new(c.x, c.y - 12.0), Vec2::new(206.0, 88.0));
    paint_rounded_rect(&painter, mid_body, 26.0, body_fill, body_stroke, corners);

    for sign in [-1.0_f32, 1.0_f32] {
        let grip = vec![
            Pos2::new(c.x + sign * 62.0, c.y + 18.0),
            Pos2::new(c.x + sign * 102.0, c.y - 18.0),
            Pos2::new(c.x + sign * 118.0, c.y + 46.0),
            Pos2::new(c.x + sign * 96.0, c.y + 78.0),
            Pos2::new(c.x + sign * 72.0, c.y + 66.0),
        ];
        painter.add(Shape::convex_polygon(grip, body_fill, body_stroke));
    }

    let hotspots: &[(DualSenseInputId, Vec2, Vec2, &str)] = &[
        (DualSenseInputId::L2Full, Vec2::new(-84.0, -78.0), Vec2::new(38.0, 18.0), "L2"),
        (DualSenseInputId::R2Full, Vec2::new(84.0, -78.0), Vec2::new(38.0, 18.0), "R2"),
        (DualSenseInputId::L1, Vec2::new(-84.0, -57.0), Vec2::new(38.0, 16.0), "L1"),
        (DualSenseInputId::R1, Vec2::new(84.0, -57.0), Vec2::new(38.0, 16.0), "R1"),
        (DualSenseInputId::Create, Vec2::new(-54.0, -40.0), Vec2::new(24.0, 14.0), "CRT"),
        (DualSenseInputId::Options, Vec2::new(54.0, -40.0), Vec2::new(24.0, 14.0), "OPT"),
        (DualSenseInputId::TouchLeftTouch, Vec2::new(-20.0, -28.0), Vec2::new(38.0, 32.0), "TP L"),
        (DualSenseInputId::TouchRightTouch, Vec2::new(20.0, -28.0), Vec2::new(38.0, 32.0), "TP P"),
        (DualSenseInputId::DpadUp, Vec2::new(-76.0, -28.0), Vec2::new(20.0, 18.0), ""),
        (DualSenseInputId::DpadDown, Vec2::new(-76.0, 6.0), Vec2::new(20.0, 18.0), ""),
        (DualSenseInputId::DpadLeft, Vec2::new(-95.0, -11.0), Vec2::new(20.0, 18.0), ""),
        (DualSenseInputId::DpadRight, Vec2::new(-57.0, -11.0), Vec2::new(20.0, 18.0), ""),
        (DualSenseInputId::Triangle, Vec2::new(76.0, -28.0), Vec2::new(20.0, 18.0), ""),
        (DualSenseInputId::Cross, Vec2::new(76.0, 6.0), Vec2::new(20.0, 18.0), ""),
        (DualSenseInputId::Square, Vec2::new(57.0, -11.0), Vec2::new(20.0, 18.0), ""),
        (DualSenseInputId::Circle, Vec2::new(95.0, -11.0), Vec2::new(20.0, 18.0), ""),
        (DualSenseInputId::L3, Vec2::new(-40.0, 22.0), Vec2::new(28.0, 26.0), "L3"),
        (DualSenseInputId::R3, Vec2::new(40.0, 22.0), Vec2::new(28.0, 26.0), "R3"),
        (DualSenseInputId::MicMute, Vec2::new(0.0, 26.0), Vec2::new(34.0, 16.0), "Mute"),
        (DualSenseInputId::PsButton, Vec2::new(0.0, 6.0), Vec2::new(24.0, 15.0), "PS"),
    ];

    for &(id, offset, sz, label) in hotspots {
        let br = Rect::from_center_size(c + offset, sz);
        let resp = ui.interact(br, ui.id().with(("ds_vis_pick", id as u32)), Sense::click());
        if resp.clicked() {
            picked = Some(id);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        let is_selected = id == current;
        let fill = if is_selected {
            pal.accent
        } else if resp.hovered() {
            pal.bg_btn_hover
        } else {
            pal.bg_btn
        };
        let fg = if is_selected {
            pal.accent_fg
        } else {
            pal.text_primary
        };

        paint_rounded_rect(&painter, br, 5.5, fill, Stroke::NONE, corners);
        let bc = snap_pos_to_pixel(br.center(), ppp);
        let st = Stroke::new(1.4_f32, fg);

        match id {
            DualSenseInputId::DpadUp => {
                painter.add(Shape::convex_polygon(
                    vec![
                        Pos2::new(bc.x, bc.y - 3.6),
                        Pos2::new(bc.x + 3.8, bc.y + 2.8),
                        Pos2::new(bc.x - 3.8, bc.y + 2.8),
                    ],
                    fg,
                    Stroke::NONE,
                ));
            }
            DualSenseInputId::DpadDown => {
                painter.add(Shape::convex_polygon(
                    vec![
                        Pos2::new(bc.x - 3.8, bc.y - 2.8),
                        Pos2::new(bc.x + 3.8, bc.y - 2.8),
                        Pos2::new(bc.x, bc.y + 3.6),
                    ],
                    fg,
                    Stroke::NONE,
                ));
            }
            DualSenseInputId::DpadLeft => {
                painter.add(Shape::convex_polygon(
                    vec![
                        Pos2::new(bc.x - 3.6, bc.y),
                        Pos2::new(bc.x + 2.8, bc.y - 3.8),
                        Pos2::new(bc.x + 2.8, bc.y + 3.8),
                    ],
                    fg,
                    Stroke::NONE,
                ));
            }
            DualSenseInputId::DpadRight => {
                painter.add(Shape::convex_polygon(
                    vec![
                        Pos2::new(bc.x + 3.6, bc.y),
                        Pos2::new(bc.x - 2.8, bc.y + 3.8),
                        Pos2::new(bc.x - 2.8, bc.y - 3.8),
                    ],
                    fg,
                    Stroke::NONE,
                ));
            }
            DualSenseInputId::Triangle => {
                painter.add(Shape::closed_line(
                    vec![
                        Pos2::new(bc.x, bc.y - 4.0),
                        Pos2::new(bc.x + 4.2, bc.y + 3.4),
                        Pos2::new(bc.x - 4.2, bc.y + 3.4),
                    ],
                    st,
                ));
            }
            DualSenseInputId::Square => {
                let sq = snap_rect_for_1px_stroke(Rect::from_center_size(bc, Vec2::splat(7.2)), ppp);
                painter.rect_stroke(sq, 0.6, st);
            }
            DualSenseInputId::Circle => {
                draw_hq_circle(&painter, bc, 3.8, Color32::TRANSPARENT, st);
            }
            DualSenseInputId::Cross => {
                let d = 3.5;
                painter.line_segment(
                    [Pos2::new(bc.x - d, bc.y - d), Pos2::new(bc.x + d, bc.y + d)],
                    st,
                );
                painter.line_segment(
                    [Pos2::new(bc.x + d, bc.y - d), Pos2::new(bc.x - d, bc.y + d)],
                    st,
                );
            }
            _ => {
                painter.text(
                    bc,
                    Align2::CENTER_CENTER,
                    label,
                    font_semibold(10.0),
                    fg,
                );
            }
        }
        resp.on_hover_text(id.label_cz());
    }

    picked
}
