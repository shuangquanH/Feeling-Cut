use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Margin, Response, RichText,
    Rounding, Sense, Stroke, TextStyle, Ui, Vec2,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(10, 12, 16);
pub const PANEL: Color32 = Color32::from_rgb(13, 17, 23);
pub const PANEL_ALT: Color32 = Color32::from_rgb(11, 14, 19);
pub const CARD: Color32 = Color32::from_rgb(18, 22, 29);
pub const CARD_HOVER: Color32 = Color32::from_rgb(24, 30, 40);
pub const INPUT: Color32 = Color32::from_rgb(14, 18, 25);
pub const BUTTON: Color32 = Color32::from_rgb(28, 33, 42);
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(40, 46, 58);
pub const BORDER: Color32 = Color32::from_rgb(40, 44, 52);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(30, 35, 44);
pub const PRIMARY: Color32 = Color32::from_rgb(66, 165, 245);
pub const PRIMARY_HOVER: Color32 = Color32::from_rgb(100, 181, 246);
pub const PRIMARY_DARK: Color32 = Color32::from_rgb(33, 108, 178);
pub const PRIMARY_SOFT: Color32 = Color32::from_rgb(26, 46, 68);
pub const TEXT: Color32 = Color32::from_rgb(240, 242, 246);
pub const SUBTEXT: Color32 = Color32::from_rgb(154, 164, 178);
pub const MUTED: Color32 = Color32::from_rgb(104, 114, 130);
pub const DANGER: Color32 = Color32::from_rgb(239, 98, 98);
pub const DANGER_SOFT: Color32 = Color32::from_rgb(68, 28, 32);
pub const SUCCESS: Color32 = Color32::from_rgb(76, 190, 134);
pub const WARNING: Color32 = Color32::from_rgb(245, 185, 66);
pub const TRACK_BG: Color32 = Color32::from_rgb(11, 14, 19);
pub const LANE_BG: Color32 = Color32::from_rgb(16, 21, 29);
pub const LANE_BORDER: Color32 = Color32::from_rgb(26, 32, 42);
pub const CLIP_VIDEO: Color32 = Color32::from_rgb(23, 55, 92);
pub const CLIP_VIDEO_BORDER: Color32 = Color32::from_rgb(50, 112, 172);
pub const CLIP_IMAGE: Color32 = Color32::from_rgb(46, 41, 88);
pub const CLIP_IMAGE_BORDER: Color32 = Color32::from_rgb(112, 102, 205);
pub const CLIP_AUDIO: Color32 = Color32::from_rgb(18, 58, 51);
pub const CLIP_AUDIO_BORDER: Color32 = Color32::from_rgb(44, 140, 117);
pub const CLIP_SUB: Color32 = Color32::from_rgb(62, 46, 20);
pub const CLIP_SUB_BORDER: Color32 = Color32::from_rgb(176, 132, 50);
pub const PLAYHEAD: Color32 = Color32::from_rgb(255, 107, 107);

pub fn bold_family() -> FontFamily {
    FontFamily::Name(Arc::from("bold"))
}

pub fn setup(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let fallback = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mono_fallback = defs.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let reg = std::fs::read(r"C:\Windows\Fonts\msyh.ttc")
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\Deng.ttf"))
        .ok();
    let bold = std::fs::read(r"C:\Windows\Fonts\msyhbd.ttc")
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\Dengb.ttf"))
        .ok();
    if let Some(reg) = reg {
        defs.font_data.insert("cjk".to_owned(), FontData::from_owned(reg));
        let mut prop = vec!["cjk".to_owned()];
        prop.extend(fallback.iter().cloned());
        defs.families.insert(FontFamily::Proportional, prop);
        let mut mono = vec!["cjk".to_owned()];
        mono.extend(mono_fallback.iter().cloned());
        defs.families.insert(FontFamily::Monospace, mono);
    }
    if let Some(bold) = bold {
        defs.font_data.insert("cjk_bold".to_owned(), FontData::from_owned(bold));
    }
    let mut bold_list = Vec::new();
    if defs.font_data.contains_key("cjk_bold") {
        bold_list.push("cjk_bold".to_owned());
    }
    if defs.font_data.contains_key("cjk") {
        bold_list.push("cjk".to_owned());
    }
    bold_list.extend(fallback.iter().cloned());
    defs.families.insert(bold_family(), bold_list);
    ctx.set_fonts(defs);

    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(TextStyle::Heading, FontId::new(18.0, bold_family()));
    style.text_styles.insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(13.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Small, FontId::new(11.5, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace));
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = false;
    style.spacing.scroll.foreground_color = false;
    style.spacing.scroll.bar_inner_margin = 2.0;
    style.spacing.scroll.bar_outer_margin = 2.0;
    style.spacing.interact_size.y = 30.0;

    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = PANEL;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.window_rounding = Rounding::same(12.0);
    v.extreme_bg_color = INPUT;
    v.faint_bg_color = CARD;
    v.code_bg_color = CARD;
    v.selection.bg_fill = Color32::from_rgb(36, 68, 102);
    v.selection.stroke = Stroke::new(1.0, PRIMARY);
    v.hyperlink_color = PRIMARY;
    v.window_shadow = egui::epaint::Shadow { offset: egui::vec2(0.0, 8.0), blur: 28.0, spread: 0.0, color: Color32::from_black_alpha(120) };
    v.popup_shadow = egui::epaint::Shadow { offset: egui::vec2(0.0, 4.0), blur: 16.0, spread: 0.0, color: Color32::from_black_alpha(100) };
    v.widgets.noninteractive.bg_fill = CARD;
    v.widgets.noninteractive.weak_bg_fill = CARD;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SOFT);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, SUBTEXT);
    v.widgets.noninteractive.rounding = Rounding::same(8.0);
    v.widgets.inactive.bg_fill = BUTTON;
    v.widgets.inactive.weak_bg_fill = BUTTON;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(46, 52, 64));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.rounding = Rounding::same(8.0);
    v.widgets.hovered.bg_fill = BUTTON_HOVER;
    v.widgets.hovered.weak_bg_fill = BUTTON_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, PRIMARY.gamma_multiply(0.8));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.hovered.rounding = Rounding::same(8.0);
    v.widgets.active.bg_fill = PRIMARY_DARK;
    v.widgets.active.weak_bg_fill = PRIMARY_DARK;
    v.widgets.active.bg_stroke = Stroke::new(1.0, PRIMARY);
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.active.rounding = Rounding::same(8.0);
    v.widgets.open.bg_fill = CARD_HOVER;
    v.widgets.open.weak_bg_fill = CARD_HOVER;
    v.widgets.open.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
    style.visuals = v;
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style.clone());
    ctx.set_style(style);
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

pub fn rich(text: impl Into<String>, size: f32, color: Color32, is_bold: bool) -> RichText {
    RichText::new(text).font(if is_bold { bold(size) } else { regular(size) }).color(color)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Secondary,
    Ghost,
    DangerGhost,
    /// selected flag
    Chip(bool),
    /// active tool toggle
    Toggle(bool),
}

pub fn button(ui: &mut Ui, text: &str, kind: BtnKind, enabled: bool) -> Response {
    button_sized(ui, text, kind, enabled, 0.0, 30.0)
}

pub fn button_sized(ui: &mut Ui, text: &str, kind: BtnKind, enabled: bool, min_w: f32, height: f32) -> Response {
    let font = bold(13.0);
    let text_w = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font.clone(), TEXT).size().x);
    let pad_x = match kind {
        BtnKind::Ghost | BtnKind::DangerGhost => 8.0,
        BtnKind::Chip(_) => 11.0,
        _ => 14.0,
    };
    let w = (text_w + pad_x * 2.0).max(min_w).max(28.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
    let hovered = resp.hovered() && enabled;
    let (fill, stroke, text_col) = match kind {
        BtnKind::Primary => {
            if !enabled {
                (Color32::from_rgb(26, 31, 40), Stroke::new(1.0, BORDER_SOFT), MUTED)
            } else if hovered {
                (PRIMARY_HOVER, Stroke::NONE, Color32::from_rgb(8, 16, 26))
            } else {
                (PRIMARY, Stroke::NONE, Color32::from_rgb(8, 16, 26))
            }
        }
        BtnKind::Secondary => {
            if !enabled {
                (CARD, Stroke::new(1.0, BORDER_SOFT), MUTED)
            } else if hovered {
                (BUTTON_HOVER, Stroke::new(1.0, PRIMARY.gamma_multiply(0.75)), TEXT)
            } else {
                (BUTTON, Stroke::new(1.0, Color32::from_rgb(48, 54, 66)), TEXT)
            }
        }
        BtnKind::Ghost => {
            if !enabled {
                (Color32::TRANSPARENT, Stroke::NONE, MUTED)
            } else if hovered {
                (BUTTON, Stroke::NONE, TEXT)
            } else {
                (Color32::TRANSPARENT, Stroke::NONE, SUBTEXT)
            }
        }
        BtnKind::DangerGhost => {
            if !enabled {
                (Color32::TRANSPARENT, Stroke::NONE, MUTED)
            } else if hovered {
                (DANGER_SOFT, Stroke::new(1.0, DANGER.gamma_multiply(0.6)), DANGER)
            } else {
                (Color32::TRANSPARENT, Stroke::NONE, DANGER)
            }
        }
        BtnKind::Chip(sel) => {
            if !enabled {
                (CARD, Stroke::new(1.0, BORDER_SOFT), MUTED)
            } else if sel {
                if hovered {
                    (Color32::from_rgb(40, 70, 104), Stroke::new(1.0, PRIMARY), Color32::from_rgb(225, 242, 255))
                } else {
                    (PRIMARY_SOFT, Stroke::new(1.0, PRIMARY.gamma_multiply(0.85)), Color32::from_rgb(210, 235, 255))
                }
            } else if hovered {
                (BUTTON_HOVER, Stroke::new(1.0, BORDER), TEXT)
            } else {
                (CARD, Stroke::new(1.0, BORDER_SOFT), SUBTEXT)
            }
        }
        BtnKind::Toggle(active) => {
            if active {
                if hovered {
                    (Color32::from_rgb(40, 70, 104), Stroke::new(1.0, PRIMARY), Color32::from_rgb(225, 242, 255))
                } else {
                    (PRIMARY_SOFT, Stroke::new(1.0, PRIMARY.gamma_multiply(0.8)), Color32::from_rgb(210, 235, 255))
                }
            } else if !enabled {
                (Color32::TRANSPARENT, Stroke::NONE, MUTED)
            } else if hovered {
                (BUTTON, Stroke::NONE, TEXT)
            } else {
                (BUTTON, Stroke::new(1.0, BORDER_SOFT), SUBTEXT)
            }
        }
    };
    let rounding = Rounding::same(if height >= 36.0 { 10.0 } else { 7.0 });
    if fill != Color32::TRANSPARENT || stroke != Stroke::NONE {
        ui.painter().rect_filled(rect, rounding, fill);
    }
    if stroke != Stroke::NONE {
        ui.painter().rect_stroke(rect, rounding, stroke);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, text_col);
    if enabled && hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if enabled && resp.clicked() {
        ui.memory_mut(|m| {
            if let Some(fid) = m.focused() {
                m.surrender_focus(fid);
            }
        });
    }
    resp
}

pub fn section_title(ui: &mut Ui, title: &str) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(3.0, 13.0), Sense::hover());
        ui.painter().rect_filled(rect, Rounding::same(2.0), PRIMARY);
        ui.add_space(2.0);
        ui.label(rich(title, 13.5, TEXT, true));
    });
}

pub fn hsep(ui: &mut Ui) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::ZERO, BORDER_SOFT);
    ui.add_space(4.0);
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER_SOFT))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::same(12.0))
}

pub fn pill(ui: &mut Ui, text: &str, fill: Color32, text_color: Color32) {
    let font = bold(11.0);
    let tw = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font.clone(), text_color).size().x);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(tw + 14.0, 18.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(9.0), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, text_color);
}

pub fn fit_text(ui: &Ui, text: &str, font: FontId, max_w: f32) -> String {
    let w = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font.clone(), TEXT).size().x);
    if w <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    for n in (1..chars.len()).rev() {
        let mut cand: String = chars[..n].iter().collect();
        cand.push('…');
        let cw = ui.fonts(|f| f.layout_no_wrap(cand.clone(), font.clone(), TEXT).size().x);
        if cw <= max_w {
            return cand;
        }
    }
    "…".to_string()
}

pub fn truncated(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars <= 1 {
        "…".to_string()
    } else {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    }
}

