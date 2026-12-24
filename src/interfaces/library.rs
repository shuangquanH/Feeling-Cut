use crate::app::App;
use crate::interfaces::theme::{self, BtnKind};
use crate::model::{MediaAsset, MediaKind};
use crate::util::fmt_duration;
use eframe::egui::{
    self, Align2, Color32, Context, CursorIcon, FontId, Id, LayerId, Order, Pos2, Rect, Rounding, ScrollArea, Sense,
    Stroke, Ui, Vec2,
};

pub fn show(ui: &mut Ui, app: &mut App) {
    ui.horizontal(|ui| {
        ui.label(theme::rich("素材库", 15.0, theme::TEXT, true));
        ui.add_space(2.0);
        theme::pill(ui, &format!("{}", app.project.assets.len()), theme::BUTTON, theme::SUBTEXT);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::button_sized(ui, "＋ 添加", BtnKind::Chip(true), true, 0.0, 28.0)
                .on_hover_text("导入视频、图片、音频素材\n也可以把文件直接拖入窗口")
                .clicked()
            {
                app.add_media_dialog();
            }
        });
    });
    ui.add_space(2.0);
    ui.label(theme::rich("拖拽素材到下方轨道，或双击添加", 11.5, theme::MUTED, false));
    ui.add_space(8.0);

    if app.project.assets.is_empty() {
        empty_state(ui, app);
        return;
    }

    let avail_w = ui.available_width();
    let spacing = 8.0;
    let card_w = ((avail_w - spacing - 8.0) / 2.0).floor().max(84.0);
    let card_h = 88.0;
    let groups: Vec<(usize, &str, Color32, Vec<u64>)> = [
        (0usize, "视频", Color32::from_rgb(127, 195, 255), MediaKind::Video),
        (1usize, "图片", Color32::from_rgb(188, 180, 255), MediaKind::Image),
        (2usize, "音频", Color32::from_rgb(110, 230, 200), MediaKind::Audio),
    ]
    .into_iter()
    .filter_map(|(idx, label, color, kind)| {
        let ids: Vec<u64> = app
            .project
            .assets
            .iter()
            .filter(|a| a.kind == kind)
            .map(|a| a.id)
            .collect();
        (!ids.is_empty()).then_some((idx, label, color, ids))
    })
    .collect();
    ScrollArea::vertical()
        .id_salt("library_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(spacing, spacing);
            for (idx, label, color, ids) in &groups {
                group_header(ui, app, *idx, label, *color, ids.len());
                if !app.library_collapsed[*idx] {
                    ui.add_space(2.0);
                    for chunk in ids.chunks(2) {
                        ui.horizontal(|ui| {
                            for id in chunk {
                                asset_card(ui, app, *id, card_w, card_h);
                            }
                        });
                    }
                    ui.add_space(6.0);
                } else {
                    ui.add_space(2.0);
                }
            }
            ui.add_space(6.0);
        });
}

fn group_header(ui: &mut Ui, app: &mut App, idx: usize, label: &str, color: Color32, count: usize) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    let collapsed = app.library_collapsed[idx];
    let hovered = resp.hovered();
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(7.0), if hovered { theme::CARD_HOVER } else { theme::CARD });
    p.rect_stroke(rect, Rounding::same(7.0), Stroke::new(1.0, theme::BORDER_SOFT));
    let arrow = if collapsed { "▸" } else { "▾" };
    p.text(
        Pos2::new(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        arrow,
        theme::regular(12.0),
        theme::SUBTEXT,
    );
    p.text(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::bold(12.5),
        color,
    );
    p.text(
        Pos2::new(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{count}"),
        theme::regular(11.0),
        theme::MUTED,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.clicked() {
        app.library_collapsed[idx] = !collapsed;
    }
}

fn empty_state(ui: &mut Ui, app: &mut App) {
    let w = ui.available_width();
    let h = 226.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let p = ui.painter();
    let hovered = resp.hovered();
    let rounding = Rounding::same(12.0);
    p.rect_filled(rect, rounding, if hovered { theme::CARD_HOVER } else { theme::CARD });
    draw_dashed_rect(p, rect.shrink(1.0), rounding, Stroke::new(1.0, if hovered { theme::PRIMARY.gamma_multiply(0.8) } else { theme::BORDER }));
    let c = rect.center();
    // plus circle
    p.circle_filled(Pos2::new(c.x, rect.top() + 56.0), 22.0, theme::PRIMARY_SOFT);
    p.line_segment([Pos2::new(c.x - 8.0, rect.top() + 56.0), Pos2::new(c.x + 8.0, rect.top() + 56.0)], Stroke::new(2.2, theme::PRIMARY));
    p.line_segment([Pos2::new(c.x, rect.top() + 48.0), Pos2::new(c.x, rect.top() + 64.0)], Stroke::new(2.2, theme::PRIMARY));
    p.text(Pos2::new(c.x, rect.top() + 100.0), Align2::CENTER_CENTER, "添加素材", FontId::new(14.0, theme::bold_family()), theme::TEXT);
    p.text(
        Pos2::new(c.x, rect.top() + 128.0),
        Align2::CENTER_CENTER,
        "支持视频 / 图片 / 音频\n也可直接把文件拖到这里",
        theme::regular(12.0),
        theme::SUBTEXT,
    );
    p.text(
        Pos2::new(c.x, rect.bottom() - 34.0),
        Align2::CENTER_CENTER,
        "MP4  MOV  MKV  PNG  JPG  MP3  WAV …",
        theme::regular(10.5),
        theme::MUTED,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.clicked() {
        app.add_media_dialog();
    }
    ui.add_space(10.0);
    ui.label(theme::rich("小提示", 12.0, theme::TEXT, true));
    ui.add_space(2.0);
    ui.label(theme::rich("• 视频与图片拖到「画面轨」", 11.5, theme::SUBTEXT, false));
    ui.label(theme::rich("• 音频拖到「音频轨」", 11.5, theme::SUBTEXT, false));
    ui.label(theme::rich("• 画面轨按顺序自动拼接，片段之间可加转场", 11.5, theme::SUBTEXT, false));
    ui.label(theme::rich("• 选中片段或字幕，在右侧面板调整属性", 11.5, theme::SUBTEXT, false));
}

fn asset_card(ui: &mut Ui, app: &mut App, asset_id: u64, w: f32, h: f32) {
    let Some(asset) = app.project.asset(asset_id).cloned() else { return };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click_and_drag());
    let selected = app.selected_asset == Some(asset_id);
    let hovered = resp.hovered();
    let missing = !asset.exists();
    let p = ui.painter().clone();
    let card_round = Rounding::same(8.0);
    let thumb_h = 60.0;
    let thumb_rect = Rect::from_min_size(rect.min, Vec2::new(w, thumb_h));
    p.rect_filled(thumb_rect, Rounding { nw: 8.0, ne: 8.0, sw: 0.0, se: 0.0 }, Color32::from_rgb(9, 12, 17));
    let clipped = p.with_clip_rect(thumb_rect.intersect(ui.clip_rect()));
    match asset.kind {
        MediaKind::Video | MediaKind::Image => {
            if let (Some(tex), Some(dims)) = (app.thumbs.get(&asset_id), app.thumb_dims.get(&asset_id)) {
                let uv = aspect_fill_uv(*dims, thumb_rect.width() / thumb_rect.height());
                clipped.image(tex.id(), thumb_rect, uv, Color32::WHITE);
            } else {
                let bg = if asset.kind == MediaKind::Video { Color32::from_rgb(20, 36, 58) } else { Color32::from_rgb(34, 31, 62) };
                clipped.rect_filled(thumb_rect, Rounding::ZERO, bg);
                let c = thumb_rect.center();
                if asset.kind == MediaKind::Image {
                    draw_image_icon(&clipped, c, Color32::from_rgb(150, 146, 235));
                } else {
                    draw_film_icon(&clipped, c, Color32::from_rgb(108, 170, 235));
                }
            }
            if missing {
                clipped.rect_filled(thumb_rect, Rounding::ZERO, Color32::from_black_alpha(150));
            }
        }
        MediaKind::Audio => {
            clipped.rect_filled(thumb_rect, Rounding::ZERO, Color32::from_rgb(15, 46, 42));
            let peaks = app.waveforms.get(&asset_id);
            draw_waveform_display(&clipped, thumb_rect.shrink2(Vec2::new(8.0, 14.0)), peaks.map(|v| v.as_slice()), asset_id, Color32::from_rgb(79, 209, 176));
        }
    }
    // Bottom name zone
    let name_rect = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + thumb_h), rect.max);
    p.rect_filled(name_rect, Rounding { nw: 0.0, ne: 0.0, sw: 8.0, se: 8.0 }, if hovered || selected { theme::CARD_HOVER } else { theme::CARD });
    if thumb_h < h {
        p.rect_filled(Rect::from_min_size(Pos2::new(name_rect.left(), name_rect.top()), Vec2::new(w, 16.0)), Rounding::ZERO, if hovered || selected { theme::CARD_HOVER } else { theme::CARD });
    }
    // Type badge
    let (kind_text, kind_color) = match asset.kind {
        MediaKind::Video => ("视频", Color32::from_rgb(127, 195, 255)),
        MediaKind::Image => ("图片", Color32::from_rgb(188, 180, 255)),
        MediaKind::Audio => ("音频", Color32::from_rgb(110, 230, 200)),
    };
    let badge_rect = Rect::from_min_size(thumb_rect.min + Vec2::new(5.0, 5.0), Vec2::new(34.0, 17.0));
    p.rect_filled(badge_rect, Rounding::same(5.0), Color32::from_black_alpha(165));
    p.text(badge_rect.center(), Align2::CENTER_CENTER, kind_text, FontId::new(10.0, theme::bold_family()), kind_color);
    // Duration badge
    if asset.kind != MediaKind::Image {
        let dur_text = fmt_duration(asset.duration);
        let tw = ui.fonts(|f| f.layout_no_wrap(dur_text.clone(), theme::bold(10.0), theme::TEXT).size().x);
        let r = Rect::from_min_size(Pos2::new(thumb_rect.right() - tw - 14.0, thumb_rect.bottom() - 21.0), Vec2::new(tw + 10.0, 16.0));
        p.rect_filled(r, Rounding::same(5.0), Color32::from_black_alpha(170));
        p.text(r.center(), Align2::CENTER_CENTER, dur_text, FontId::new(10.0, theme::bold_family()), theme::TEXT);
    }
    if missing {
        let r = Rect::from_min_size(Pos2::new(thumb_rect.right() - 40.0, thumb_rect.top() + 5.0), Vec2::new(35.0, 17.0));
        p.rect_filled(r, Rounding::same(5.0), Color32::from_rgb(90, 30, 34));
        p.text(r.center(), Align2::CENTER_CENTER, "缺失", FontId::new(10.0, theme::bold_family()), Color32::from_rgb(255, 180, 180));
    }
    // Name
    let name = theme::fit_text(ui, &asset.name, theme::regular(11.5), w - 12.0);
    p.text(
        Pos2::new(rect.left() + 6.0, name_rect.center().y + 1.0),
        Align2::LEFT_CENTER,
        name,
        theme::regular(11.5),
        if missing { theme::MUTED } else { theme::TEXT },
    );
    // Border
    if selected {
        p.rect_stroke(rect, card_round, Stroke::new(1.6, theme::PRIMARY));
    } else if hovered {
        p.rect_stroke(rect, card_round, Stroke::new(1.0, Color32::from_rgb(66, 82, 104)));
    } else {
        p.rect_stroke(rect, card_round, Stroke::new(1.0, theme::BORDER_SOFT));
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!(
        "{}\n{}\n{}",
        asset.name,
        crate::media::describe_asset(&asset),
        crate::media::kind_hint(asset.kind)
    ));
    if resp.drag_started() {
        ui.ctx().memory_mut(|m| {
            if let Some(fid) = m.focused() {
                m.surrender_focus(fid);
            }
        });
        app.selected_asset = Some(asset_id);
        app.dragging_asset = Some(asset_id);
    }
    if resp.clicked() {
        app.selected_asset = Some(asset_id);
    }
    if resp.double_clicked() {
        app.add_asset_to_timeline(asset_id);
    }
    if resp.secondary_clicked() {
        app.selected_asset = Some(asset_id);
    }
    resp.context_menu(|ui| {
        ui.set_min_width(150.0);
        if ui.button("添加到轨道").clicked() {
            app.add_asset_to_timeline(asset_id);
            ui.close_menu();
        }
        if ui
            .add_enabled(asset.exists(), egui::Button::new("另存到本地"))
            .on_disabled_hover_text("素材文件不存在")
            .clicked()
        {
            app.save_asset_as_dialog(asset_id);
            ui.close_menu();
        }
        ui.separator();
        if ui
            .button(egui::RichText::new("删除素材").color(theme::DANGER))
            .clicked()
        {
            app.delete_asset(asset_id);
            ui.close_menu();
        }
    });
}

pub fn draw_waveform_display(p: &egui::Painter, rect: Rect, peaks: Option<&[f32]>, seed: u64, color: Color32) {
    let mid = rect.center().y;
    let step = 3.0;
    let n = (rect.width() / step).floor().max(1.0) as usize;
    let mut prev: Option<Pos2> = None;
    let mut prev2: Option<Pos2> = None;
    for i in 0..n {
        let x = rect.left() + (i as f32 + 0.5) * step;
        let amp = if let Some(pk) = peaks {
            if pk.is_empty() {
                0.1
            } else {
                let idx = ((i as f32 + 0.5) / n as f32 * pk.len() as f32) as usize;
                pk[idx.min(pk.len() - 1)].clamp(0.04, 1.0)
            }
        } else {
            let t = i as f32 / n as f32;
            let s1 = ((t * 31.0 + seed as f32 * 0.1).sin() * 0.5 + 0.5) * 0.55 + 0.15;
            let s2 = (t * 13.0 + 1.7).cos() * 0.2;
            (s1 + s2).clamp(0.08, 0.85)
        };
        let h = amp * rect.height() * 0.5;
        let top = Pos2::new(x, mid - h);
        let bot = Pos2::new(x, mid + h);
        if let (Some(a), Some(b)) = (prev, prev2) {
            let _ = (a, b);
        }
        p.line_segment([top, bot], Stroke::new(1.6, color.gamma_multiply(0.85)));
        prev = Some(top);
        prev2 = Some(bot);
    }
}

fn aspect_fill_uv(dims: (u32, u32), target_aspect: f32) -> Rect {
    let src_aspect = dims.0.max(1) as f32 / dims.1.max(1) as f32;
    if src_aspect > target_aspect {
        let keep = target_aspect / src_aspect;
        let dx = (1.0 - keep) * 0.5;
        Rect::from_min_max(Pos2::new(dx, 0.0), Pos2::new(1.0 - dx, 1.0))
    } else {
        let keep = src_aspect / target_aspect;
        let dy = (1.0 - keep) * 0.5;
        Rect::from_min_max(Pos2::new(0.0, dy), Pos2::new(1.0, 1.0 - dy))
    }
}

fn draw_image_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let r = Rect::from_center_size(c, Vec2::new(30.0, 23.0));
    p.rect_stroke(r, Rounding::same(3.0), Stroke::new(1.8, color));
    p.circle_filled(Pos2::new(r.left() + 8.0, r.top() + 7.0), 2.0, color);
    p.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(r.left() + 4.0, r.bottom() - 4.0),
            Pos2::new(r.left() + 12.0, r.center().y),
            Pos2::new(r.left() + 18.0, r.bottom() - 8.0),
            Pos2::new(r.left() + 22.0, r.center().y + 1.0),
            Pos2::new(r.right() - 4.0, r.bottom() - 4.0),
        ],
        color,
        Stroke::NONE,
    ));
}

fn draw_film_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let r = Rect::from_center_size(c, Vec2::new(32.0, 24.0));
    p.rect_stroke(r, Rounding::same(3.5), Stroke::new(1.8, color));
    let tri = vec![
        Pos2::new(c.x - 4.0, c.y - 6.0),
        Pos2::new(c.x + 7.0, c.y),
        Pos2::new(c.x - 4.0, c.y + 6.0),
    ];
    p.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
}

pub fn draw_dashed_rect(p: &egui::Painter, rect: Rect, rounding: Rounding, stroke: Stroke) {
    // Simple dashed outline using short segments along each edge.
    let dash = 6.0;
    let gap = 4.0;
    let mut x = rect.left() + rounding.nw;
    while x < rect.right() - rounding.ne {
        let x2 = (x + dash).min(rect.right() - rounding.ne);
        p.line_segment([Pos2::new(x, rect.top()), Pos2::new(x2, rect.top())], stroke);
        p.line_segment([Pos2::new(x, rect.bottom()), Pos2::new(x2, rect.bottom())], stroke);
        x += dash + gap;
    }
    let mut y = rect.top() + rounding.nw;
    while y < rect.bottom() - rounding.sw {
        let y2 = (y + dash).min(rect.bottom() - rounding.sw);
        p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.left(), y2)], stroke);
        p.line_segment([Pos2::new(rect.right(), y), Pos2::new(rect.right(), y2)], stroke);
        y += dash + gap;
    }
}

pub fn draw_drag_ghost(ctx: &Context, app: &App) {
    let Some(asset_id) = app.dragging_asset else { return };
    let Some(asset) = app.project.asset(asset_id) else { return };
    let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("library_drag_ghost")));
    let w = 232.0;
    let h = 56.0;
    let rect = Rect::from_min_size(pos + Vec2::new(16.0, 14.0), Vec2::new(w, h));
    p.rect_filled(rect.translate(Vec2::new(0.0, 6.0)), Rounding::same(10.0), Color32::from_black_alpha(90));
    p.rect_filled(rect, Rounding::same(10.0), Color32::from_rgba_unmultiplied(22, 28, 38, 245));
    p.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.5, theme::PRIMARY));
    let trect = Rect::from_min_size(rect.min + Vec2::new(6.0, 6.0), Vec2::new(64.0, 44.0));
    p.rect_filled(trect, Rounding::same(6.0), Color32::from_rgb(10, 14, 20));
    if let (Some(tex), Some(dims)) = (app.thumbs.get(&asset_id), app.thumb_dims.get(&asset_id)) {
        let uv = aspect_fill_uv(*dims, trect.width() / trect.height());
        p.with_clip_rect(trect).image(tex.id(), trect, uv, Color32::WHITE);
    } else if asset.kind == MediaKind::Audio {
        draw_waveform_display(&p, trect.shrink2(Vec2::new(5.0, 8.0)), app.waveforms.get(&asset_id).map(|v| v.as_slice()), asset_id, Color32::from_rgb(79, 209, 176));
    }
    let tx = trect.right() + 10.0;
    p.text(Pos2::new(tx, rect.top() + 19.0), Align2::LEFT_CENTER, theme::truncated(&asset.name, 13), theme::bold(12.5), theme::TEXT);
    let hint = match asset.kind {
        MediaKind::Video | MediaKind::Image => "拖到「画面轨」松开添加",
        MediaKind::Audio => "拖到「音频轨」松开添加",
    };
    p.text(Pos2::new(tx, rect.top() + 38.0), Align2::LEFT_CENTER, hint, theme::regular(11.0), theme::SUBTEXT);
    let _ = (draw_film_icon, draw_image_icon);
}

#[allow(dead_code)]
fn _unused(_: &MediaAsset) {}
