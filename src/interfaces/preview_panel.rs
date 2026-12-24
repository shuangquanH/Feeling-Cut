use crate::app::{App, CropDrag, CropDragMode};
use crate::crop::{self, Zone};
use crate::interfaces::theme::{self, BtnKind};
use crate::model::*;
use crate::util::{fmt_fps, fmt_time};
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Layout, Pos2, Rect, Rounding, Stroke, Ui, Vec2,
};

pub fn show(ui: &mut Ui, app: &mut App) {
    let full = ui.available_rect_before_wrap();
    let transport_h = 62.0;
    let stage = Rect::from_min_max(full.min, Pos2::new(full.right(), (full.bottom() - transport_h).max(full.top() + 120.0)))
        .shrink2(Vec2::new(14.0, 10.0));
    let p = ui.painter();
    p.rect_filled(stage, Rounding::same(14.0), Color32::from_rgb(8, 10, 14));
    p.rect_stroke(stage, Rounding::same(14.0), Stroke::new(1.0, theme::BORDER_SOFT));

    // Stage header
    let header_y = stage.top() + 18.0;
    if let Some(cid) = app.crop_edit {
        let clip = app.project.video_clips.iter().find(|c| c.id == cid);
        let asset = clip.and_then(|c| app.project.asset(c.asset_id));
        let batch = app.crop_edit_ids.len().max(1);
        let title = if batch > 1 { "统一裁剪模式" } else { "裁剪模式" };
        let hint = if batch > 1 {
            format!("统一 {} 个片段  ·  画布 {} × {}", batch, app.project.canvas_w, app.project.canvas_h)
        } else if let Some(a) = asset {
            format!(
                "{}  ·  源画面 {} × {}  ·  画布 {} × {}",
                theme::truncated(&a.name, 20),
                a.width,
                a.height,
                app.project.canvas_w,
                app.project.canvas_h
            )
        } else {
            String::new()
        };
        p.text(Pos2::new(stage.left() + 18.0, header_y), Align2::LEFT_CENTER, title, theme::bold(12.5), theme::PRIMARY);
        if !hint.is_empty() {
            p.text(Pos2::new(stage.right() - 18.0, header_y), Align2::RIGHT_CENTER, hint, theme::regular(11.5), theme::SUBTEXT);
        }
    } else {
        p.text(Pos2::new(stage.left() + 18.0, header_y), Align2::LEFT_CENTER, "预览", theme::bold(12.5), theme::SUBTEXT);
        let info = format!(
            "{} × {}  ·  {} fps",
            app.project.canvas_w,
            app.project.canvas_h,
            fmt_fps(app.project.fps)
        );
        p.text(Pos2::new(stage.right() - 18.0, header_y), Align2::RIGHT_CENTER, info, theme::regular(11.5), theme::MUTED);
    }

    let inner = Rect::from_min_max(
        Pos2::new(stage.left() + 28.0, stage.top() + 36.0),
        Pos2::new(stage.right() - 28.0, stage.bottom() - 14.0),
    );
    if let Some(cid) = app.crop_edit {
        draw_crop_mode(ui, app, inner, cid);
    } else {
        draw_normal_preview(ui, app, inner);
    }

    // Buffering indicator over the stage
    if app.playing && app.buffering {
        let text = "正在准备播放…";
        let font = theme::bold(12.0);
        let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), theme::TEXT);
        let rect = Rect::from_center_size(Pos2::new(stage.center().x, stage.top() + 18.0), galley.size() + Vec2::new(26.0, 10.0));
        ui.painter().rect_filled(rect, Rounding::same(13.0), Color32::from_rgb(24, 32, 44));
        ui.painter().rect_stroke(rect, Rounding::same(13.0), Stroke::new(1.0, theme::PRIMARY.gamma_multiply(0.7)));
        ui.painter().galley(rect.center() - galley.size() * 0.5, galley, theme::TEXT);
    }

    let transport = Rect::from_min_max(Pos2::new(full.left(), full.bottom() - transport_h), full.max);
    draw_transport(ui, app, transport);
}

fn fit_rect(area: Rect, aspect: f32) -> Rect {
    let aspect = aspect.clamp(0.05, 20.0);
    let aw = area.width().max(10.0);
    let ah = area.height().max(10.0);
    let (w, h) = if aw / ah > aspect { (ah * aspect, ah) } else { (aw, aw / aspect) };
    Rect::from_center_size(area.center(), Vec2::new(w.floor().max(8.0), h.floor().max(8.0)))
}

fn uv_full() -> Rect {
    Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0))
}

fn draw_canvas_base(p: &egui::Painter, canvas: Rect) {
    for i in (1..=4).rev() {
        let e = i as f32 * 3.0;
        p.rect_filled(
            canvas.expand(e).translate(Vec2::new(0.0, 3.0 + e * 0.3)),
            Rounding::same(6.0 + e),
            Color32::from_black_alpha(16),
        );
    }
    p.rect_filled(canvas, Rounding::same(3.0), Color32::BLACK);
}

fn draw_normal_preview(ui: &mut Ui, app: &App, inner: Rect) {
    let aspect = app.project.canvas_w.max(1) as f32 / app.project.canvas_h.max(1) as f32;
    let canvas = fit_rect(inner, aspect);
    let p = ui.painter().clone();
    draw_canvas_base(&p, canvas);
    if let Some(tex) = &app.preview_tex {
        p.image(tex.id(), canvas, uv_full(), Color32::WHITE);
        // Subtle inner border
        p.rect_stroke(canvas, Rounding::same(3.0), Stroke::new(1.0, Color32::from_white_alpha(14)));
    } else {
        draw_placeholder(&p, canvas, app);
    }

    if app.still_pending && app.preview_tex.is_none() {
        p.text(canvas.center() + Vec2::new(0.0, 78.0), Align2::CENTER_CENTER, "正在加载预览…", theme::regular(12.0), theme::MUTED);
    }
    if let Some(err) = &app.preview_error {
        if !err.trim().is_empty() {
            let text = format!("预览失败：{}", theme::truncated(err, 46));
            let font = theme::regular(11.5);
            let g = p.layout_no_wrap(text, font, Color32::from_rgb(255, 190, 190));
            let r = Rect::from_center_size(Pos2::new(canvas.center().x, canvas.bottom() - 20.0), g.size() + Vec2::new(22.0, 10.0));
            p.rect_filled(r, Rounding::same(9.0), Color32::from_rgba_unmultiplied(60, 20, 24, 235));
            p.rect_stroke(r, Rounding::same(9.0), Stroke::new(1.0, theme::DANGER.gamma_multiply(0.6)));
            p.galley(r.center() - g.size() * 0.5, g, theme::TEXT);
        }
    }

    // Subtitles are drawn on top of the preview in timeline time.
    if let Some(cue) = app.project.active_subtitle(app.playhead) {
        if !cue.text.trim().is_empty() {
            let pos = cue.position.unwrap_or(app.project.subtitle_style.position);
            draw_subtitle(&p, canvas, &cue.text, &app.project.subtitle_style, pos);
        }
    }
}

fn draw_placeholder(p: &egui::Painter, canvas: Rect, app: &App) {
    let c = canvas.center();
    let has_audio = !app.project.audio_clips.is_empty();
    let has_video = !app.project.video_clips.is_empty();
    // Film icon
    let icon = Rect::from_center_size(c + Vec2::new(0.0, -44.0), Vec2::new(74.0, 52.0));
    p.rect_stroke(icon, Rounding::same(10.0), Stroke::new(2.0, Color32::from_rgb(42, 52, 68)));
    let tri = vec![
        Pos2::new(c.x - 7.0, c.y - 56.0),
        Pos2::new(c.x + 12.0, c.y - 44.0),
        Pos2::new(c.x - 7.0, c.y - 32.0),
    ];
    p.add(egui::Shape::convex_polygon(tri, Color32::from_rgb(48, 62, 82), Stroke::NONE));
    // Decorative small dots on the sides
    for dx in [-28.0f32, 28.0] {
        for dy in [-13.0f32, 0.0, 13.0] {
            p.circle_filled(Pos2::new(c.x + dx, c.y - 44.0 + dy), 1.5, Color32::from_rgb(42, 52, 68));
        }
    }
    if !has_video && !has_audio {
        p.text(c + Vec2::new(0.0, 8.0), Align2::CENTER_CENTER, "开始创作", theme::bold(17.0), Color32::from_rgb(198, 208, 222));
        p.text(
            c + Vec2::new(0.0, 38.0),
            Align2::CENTER_CENTER,
            "从左侧添加素材，拖到下方时间线",
            theme::regular(12.5),
            theme::SUBTEXT,
        );
        p.text(
            c + Vec2::new(0.0, 60.0),
            Align2::CENTER_CENTER,
            "视频 · 图片 → 画面轨      音频 → 音频轨      字幕 → 字幕轨",
            theme::regular(11.5),
            theme::MUTED,
        );
    } else if app.ffmpeg.is_none() {
        p.text(c + Vec2::new(0.0, 8.0), Align2::CENTER_CENTER, "需要 FFmpeg 才能加载预览", theme::bold(16.0), Color32::from_rgb(198, 208, 222));
        p.text(
            c + Vec2::new(0.0, 36.0),
            Align2::CENTER_CENTER,
            "请点击顶部栏右侧提示，手动指定 ffmpeg 与 ffprobe 所在目录",
            theme::regular(12.0),
            theme::SUBTEXT,
        );
    } else {
        p.text(c + Vec2::new(0.0, 8.0), Align2::CENTER_CENTER, "画面轨为空", theme::bold(16.0), Color32::from_rgb(198, 208, 222));
        p.text(
            c + Vec2::new(0.0, 36.0),
            Align2::CENTER_CENTER,
            "将视频或图片素材拖入下方「画面轨」即可开始预览与导出",
            theme::regular(12.0),
            theme::SUBTEXT,
        );
    }
}

fn draw_subtitle(p: &egui::Painter, canvas: Rect, text: &str, style: &SubtitleStyle, position: SubtitlePos) {
    // Subtitles are always rendered on a single line, horizontally centered.
    let text = crate::util::single_line(text);
    if text.is_empty() {
        return;
    }
    let scale = canvas.height() / 1080.0;
    let color = Color32::from_rgb(style.color[0], style.color[1], style.color[2]);
    let max_w = canvas.width() * 0.90;
    let base_size = (style.font_size * scale).max(9.0);
    let mut font_size = base_size;
    let mut font = FontId::new(font_size, egui::FontFamily::Proportional);
    let mut galley = p.layout_no_wrap(text.clone(), font.clone(), color);
    let raw_w = galley.size().x;
    // Shrink the font just enough to keep the whole line inside the safe area.
    if raw_w > max_w && raw_w > 0.0 {
        font_size = (base_size * max_w / raw_w * 0.985).max(6.0);
        font = FontId::new(font_size, egui::FontFamily::Proportional);
        galley = p.layout_no_wrap(text.clone(), font.clone(), color);
    }
    let size = galley.size();
    let margin = canvas.height() * 0.07;
    let y = match position {
        SubtitlePos::Top => canvas.top() + margin,
        SubtitlePos::Middle => canvas.center().y - size.y * 0.5,
        SubtitlePos::Bottom => canvas.bottom() - margin - size.y,
    };
    let pos = Pos2::new(canvas.center().x - size.x * 0.5, y);
    if style.background {
        let pad = (10.0 * scale).max(4.0);
        let r = Rect::from_min_size(pos - Vec2::new(pad, pad * 0.55), size + Vec2::new(pad * 2.0, pad * 1.1));
        p.rect_filled(r, Rounding::same(6.0), Color32::from_black_alpha(150));
    } else if style.outline > 0.05 {
        let step = (style.outline * scale).max(1.0);
        let dark = Color32::from_black_alpha(235);
        let halo = p.layout_no_wrap(text.clone(), font.clone(), dark);
        let dirs = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (0.7, 0.7), (-0.7, 0.7), (0.7, -0.7), (-0.7, -0.7)];
        for (dx, dy) in dirs {
            p.galley(pos + Vec2::new(dx * step, dy * step), halo.clone(), dark);
        }
    }
    p.galley(pos, galley, color);
}

// ---------------- Crop mode ----------------

fn norm_to_screen(canvas: Rect, c: &Crop) -> Rect {
    Rect::from_min_max(
        Pos2::new(canvas.left() + c.x as f32 * canvas.width(), canvas.top() + c.y as f32 * canvas.height()),
        Pos2::new(
            canvas.left() + (c.x + c.w) as f32 * canvas.width(),
            canvas.top() + (c.y + c.h) as f32 * canvas.height(),
        ),
    )
}

fn handle_pos(crop_rect: Rect, z: Zone) -> Pos2 {
    let x0 = crop_rect.left();
    let x1 = crop_rect.right();
    let y0 = crop_rect.top();
    let y1 = crop_rect.bottom();
    let cx = crop_rect.center().x;
    let cy = crop_rect.center().y;
    match z {
        Zone::Nw => Pos2::new(x0, y0),
        Zone::Ne => Pos2::new(x1, y0),
        Zone::Sw => Pos2::new(x0, y1),
        Zone::Se => Pos2::new(x1, y1),
        Zone::N => Pos2::new(cx, y0),
        Zone::S => Pos2::new(cx, y1),
        Zone::W => Pos2::new(x0, cy),
        Zone::E => Pos2::new(x1, cy),
    }
}

fn zone_cursor(z: Zone) -> CursorIcon {
    match z {
        Zone::Nw | Zone::Se => CursorIcon::ResizeNwSe,
        Zone::Ne | Zone::Sw => CursorIcon::ResizeNeSw,
        Zone::N | Zone::S => CursorIcon::ResizeVertical,
        Zone::W | Zone::E => CursorIcon::ResizeHorizontal,
    }
}

fn draw_crop_mode(ui: &mut Ui, app: &mut App, inner: Rect, clip_id: u64) {
    let Some(clip) = app.project.video_clips.iter().find(|c| c.id == clip_id).cloned() else {
        app.exit_crop_edit();
        return;
    };
    let Some(asset) = app.project.asset(clip.asset_id).cloned() else {
        app.exit_crop_edit();
        return;
    };
    let canvas_w = app.project.canvas_w.max(2);
    let canvas_h = app.project.canvas_h.max(2);
    // The canvas rectangle is the hard boundary; the source picture fits inside it and the
    // crop box may extend past the picture into the canvas margins (rendered black).
    let canvas_rect = fit_rect(inner, canvas_w as f32 / canvas_h as f32);
    let base_canvas = fit_rect(canvas_rect, asset.width.max(1) as f32 / asset.height.max(1) as f32);
    let bounds = crop::canvas_bounds(asset.width, asset.height, canvas_w, canvas_h);
    let crop = crop::clamp_to_bounds(
        clip.crop
            .unwrap_or_else(|| crop::frame_box_for_key(&clip.crop_ratio, asset.width, asset.height))
            .clamped(),
        bounds,
    );
    // While dragging only the outline moves; the picture stays put.
    let active_frame = app.crop_drag_frame.unwrap_or(crop);
    let crop_rect = norm_to_screen(base_canvas, &active_frame);
    let pointer = ui.input(|i| i.pointer.interact_pos()).or_else(|| ui.input(|i| i.pointer.latest_pos()));
    let p = ui.painter().with_clip_rect(inner);
    draw_canvas_base(&p, canvas_rect);
    if let Some(tex) = &app.crop_source_tex {
        p.image(tex.id(), base_canvas, uv_full(), Color32::WHITE);
    } else {
        p.text(base_canvas.center(), Align2::CENTER_CENTER, "正在加载裁剪画面…", theme::regular(13.0), theme::MUTED);
    }
    if let Some(err) = &app.crop_source_error {
        let text = format!("无法加载画面：{}", theme::truncated(err, 42));
        let g = p.layout_no_wrap(text, theme::regular(11.5), Color32::from_rgb(255, 190, 190));
        let r = Rect::from_center_size(Pos2::new(base_canvas.center().x, (base_canvas.bottom() - 22.0).max(inner.top() + 18.0)), g.size() + Vec2::new(22.0, 10.0));
        p.rect_filled(r, Rounding::same(9.0), Color32::from_rgba_unmultiplied(60, 20, 24, 235));
        p.galley(r.center() - g.size() * 0.5, g, theme::TEXT);
    }

    let cp = p.with_clip_rect(inner);
    let dim = Color32::from_black_alpha(152);
    // Dim outside the crop rectangle.
    if crop_rect.top() > inner.top() {
        cp.rect_filled(Rect::from_min_max(inner.min, Pos2::new(inner.right(), crop_rect.top())), Rounding::ZERO, dim);
    }
    if crop_rect.bottom() < inner.bottom() {
        cp.rect_filled(Rect::from_min_max(Pos2::new(inner.left(), crop_rect.bottom()), inner.max), Rounding::ZERO, dim);
    }
    if crop_rect.left() > inner.left() {
        cp.rect_filled(
            Rect::from_min_max(Pos2::new(inner.left(), crop_rect.top()), Pos2::new(crop_rect.left(), crop_rect.bottom())),
            Rounding::ZERO,
            dim,
        );
    }
    if crop_rect.right() < inner.right() {
        cp.rect_filled(
            Rect::from_min_max(Pos2::new(crop_rect.right(), crop_rect.top()), Pos2::new(inner.right(), crop_rect.bottom())),
            Rounding::ZERO,
            dim,
        );
    }
    // Rule-of-thirds guides
    if crop_rect.width() > 70.0 && crop_rect.height() > 50.0 {
        let guide = Stroke::new(1.0, Color32::from_white_alpha(46));
        for i in 1..=2 {
            let fx = crop_rect.left() + crop_rect.width() * i as f32 / 3.0;
            let fy = crop_rect.top() + crop_rect.height() * i as f32 / 3.0;
            cp.line_segment([Pos2::new(fx, crop_rect.top()), Pos2::new(fx, crop_rect.bottom())], guide);
            cp.line_segment([Pos2::new(crop_rect.left(), fy), Pos2::new(crop_rect.right(), fy)], guide);
        }
    }
    // Border
    let border_col = if app.crop_drag.is_some() { Color32::WHITE } else { theme::PRIMARY };
    p.rect_stroke(crop_rect, Rounding::ZERO, Stroke::new(2.0, border_col));
    // Corner accents
    let accent = Stroke::new(4.0, border_col);
    let arm = 16.0f32.min(crop_rect.width() * 0.3).min(crop_rect.height() * 0.3);
    for (corner, sx, sy) in [
        (crop_rect.left_top(), 1.0, 1.0),
        (crop_rect.right_top(), -1.0, 1.0),
        (crop_rect.left_bottom(), 1.0, -1.0),
        (crop_rect.right_bottom(), -1.0, -1.0),
    ] {
        let c = Pos2::new(corner.x - sx * 2.0, corner.y - sy * 2.0);
        p.line_segment([c, c + Vec2::new(sx * arm, 0.0)], accent);
        p.line_segment([c, c + Vec2::new(0.0, sy * arm)], accent);
    }
    // 8 handles: fixed-ratio presets keep width/height in sync while resizing.
    {
        let active_zone = match &app.crop_drag {
            Some(cd) if cd.clip_id == clip_id => cd.mode,
            _ => CropDragMode::Move,
        };
        for z in Zone::ALL {
            let c = handle_pos(crop_rect, z);
            let active = matches!(active_zone, CropDragMode::Resize(az) if az == z) && app.crop_drag.is_some();
            let half = if active { 6.5 } else if z.is_corner() { 5.5 } else { 5.0 };
            let r = Rect::from_center_size(c, Vec2::new(half * 2.0, half * 2.0));
            p.rect_filled(r.translate(Vec2::new(0.0, 1.0)), Rounding::same(3.5), Color32::from_black_alpha(80));
            p.rect_filled(r, Rounding::same(3.5), if active { theme::PRIMARY } else { Color32::from_rgb(245, 248, 252) });
            p.rect_stroke(r, Rounding::same(3.5), Stroke::new(1.5, if active { Color32::WHITE } else { theme::PRIMARY_DARK }));
        }
    }
    // Selection label
    let g = crop::crop_geometry(Some(active_frame), asset.width, asset.height, canvas_w, canvas_h);
    let label = format!(
        "选区 {} × {} px → 画布画面 {} × {}（画布 {} × {}）",
        g.sw, g.sh, g.pic_w, g.pic_h, g.out_w, g.out_h
    );
    let g = p.layout_no_wrap(label.clone(), theme::bold(11.5), theme::TEXT);
    let lw = g.size().x + 20.0;
    let lh = 24.0;
    let lx = (crop_rect.left() + 8.0).clamp(inner.left() + 6.0, (inner.right() - lw - 6.0).max(inner.left() + 6.0));
    let mut ly = crop_rect.top() + 10.0;
    if ly + lh > crop_rect.bottom() - 4.0 {
        ly = crop_rect.bottom() - lh - 10.0;
    }
    ly = ly.clamp(inner.top() + 6.0, (inner.bottom() - lh - 6.0).max(inner.top() + 6.0));
    let lrect = Rect::from_min_size(Pos2::new(lx, ly), Vec2::new(lw, lh));
    p.rect_filled(lrect, Rounding::same(7.0), Color32::from_rgba_unmultiplied(8, 12, 18, 210));
    p.rect_stroke(lrect, Rounding::same(7.0), Stroke::new(1.0, theme::PRIMARY.gamma_multiply(0.65)));
    p.galley(lrect.center() - g.size() * 0.5, g, theme::TEXT);

    // ---------------- Interaction ----------------
    let pressed = ui.input(|i| i.pointer.primary_pressed());
    let down = ui.input(|i| i.pointer.primary_down());
    let released = ui.input(|i| i.pointer.primary_released());
    let to_norm = |pos: Pos2| -> (f64, f64) {
        (
            ((pos.x - base_canvas.left()) / base_canvas.width().max(1.0)) as f64,
            ((pos.y - base_canvas.top()) / base_canvas.height().max(1.0)) as f64,
        )
    };

    if pressed && app.crop_drag.is_none() {
        if let Some(pos) = pointer {
            if canvas_rect.expand(6.0).contains(pos) && crop_rect.expand(18.0).contains(pos) {
                ui.ctx().memory_mut(|m| {
                    if let Some(fid) = m.focused() {
                        m.surrender_focus(fid);
                    }
                });
                let (nx, ny) = to_norm(pos);
                let tol_x = 14.0 / base_canvas.width().max(1.0) as f64;
                let tol_y = 14.0 / base_canvas.height().max(1.0) as f64;
                if let Some(z) = crop::hit_zone(&active_frame, nx, ny, tol_x, tol_y) {
                    app.begin_drag_snapshot();
                    app.crop_drag = Some(CropDrag {
                        clip_id,
                        mode: CropDragMode::Resize(z),
                        press: (nx, ny),
                        orig: crop,
                        moved: false,
                        lock_k: crop::ratio_k_for_key(&clip.crop_ratio, asset.width, asset.height),
                    });
                } else if crop_rect.contains(pos) {
                    // Dragging inside the frame moves the selection box over the source picture.
                    app.begin_drag_snapshot();
                    app.crop_drag = Some(CropDrag {
                        clip_id,
                        mode: CropDragMode::Move,
                        press: (nx, ny),
                        orig: crop,
                        moved: false,
                        lock_k: None,
                    });
                }
            }
        }
    }

    if let Some(mut cd) = app.crop_drag.clone() {
        if down {
            if let Some(pos) = pointer {
                let (nx, ny) = to_norm(pos);
                let dpx = (nx - cd.press.0) * base_canvas.width() as f64;
                let dpy = (ny - cd.press.1) * base_canvas.height() as f64;
                let moved_now = cd.moved || (dpx * dpx + dpy * dpy) > 9.0;
                if moved_now {
                    if !cd.moved {
                        app.commit_drag_undo();
                        cd.moved = true;
                        app.crop_drag = Some(cd.clone());
                    }
                    let min_w = 16.0 / asset.width.max(1) as f64;
                    let min_h = 16.0 / asset.height.max(1) as f64;
                    // Snap drag positions to picture/canvas edges and center lines.
                    let sx_targets = crop::snap_targets_x(bounds);
                    let sy_targets = crop::snap_targets_y(bounds);
                    let snap_tol_x = 8.0 / base_canvas.width().max(1.0) as f64;
                    let snap_tol_y = 8.0 / base_canvas.height().max(1.0) as f64;
                    let snx = crop::snap_to(nx, &sx_targets, snap_tol_x).unwrap_or(nx);
                    let sny = crop::snap_to(ny, &sy_targets, snap_tol_y).unwrap_or(ny);
                    let new_crop = match cd.mode {
                        CropDragMode::Resize(z) => match cd.lock_k {
                            Some(k) => crop::resize_locked_crop(cd.orig, z, snx, sny, k, min_w, min_h, bounds),
                            None => crop::resize_free_crop(cd.orig, z, snx, sny, min_w, min_h, bounds),
                        },
                        CropDragMode::Move => {
                            let raw_x = cd.orig.x + (nx - cd.press.0);
                            let raw_y = cd.orig.y + (ny - cd.press.1);
                            let x = crop::snap_move_axis(raw_x, cd.orig.w, &sx_targets, snap_tol_x)
                                .clamp(bounds.x0, bounds.x1 - cd.orig.w);
                            let y = crop::snap_move_axis(raw_y, cd.orig.h, &sy_targets, snap_tol_y)
                                .clamp(bounds.y0, bounds.y1 - cd.orig.h);
                            Crop { x, y, ..cd.orig }.clamped()
                        }
                    };
                    app.crop_drag_frame = Some(new_crop);
                    app.dirty = true;
                }
            }
        } else if released {
            if cd.moved {
                if let Some(frame) = app.crop_drag_frame.take() {
                    app.commit_crop_frame(frame);
                }
                app.finish_crop_drag();
            } else {
                app.crop_drag = None;
                app.drag_snapshot = None;
                app.crop_drag_frame = None;
            }
        }
    }

    // Cursor feedback
    if let Some(cd) = &app.crop_drag {
        let icon = match cd.mode {
            CropDragMode::Resize(z) => zone_cursor(z),
            CropDragMode::Move => CursorIcon::Grabbing,
        };
        ui.ctx().set_cursor_icon(icon);
    } else if let Some(pos) = pointer {
        if canvas_rect.expand(6.0).contains(pos) {
            let (nx, ny) = to_norm(pos);
            let tol_x = 14.0 / base_canvas.width().max(1.0) as f64;
            let tol_y = 14.0 / base_canvas.height().max(1.0) as f64;
            let inside = nx >= active_frame.x && nx <= active_frame.x + active_frame.w && ny >= active_frame.y && ny <= active_frame.y + active_frame.h;
            if let Some(z) = crop::hit_zone(&active_frame, nx, ny, tol_x, tol_y) {
                ui.ctx().set_cursor_icon(zone_cursor(z));
            } else if inside {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            } else {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
        }
    }

    // Snap guide lines while dragging.
    if let (Some(cd), Some(frame)) = (&app.crop_drag, app.crop_drag_frame) {
        let xt = crop::snap_targets_x(bounds);
        let yt = crop::snap_targets_y(bounds);
        let (mut cand_x, mut cand_y): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
        match cd.mode {
            CropDragMode::Move => {
                cand_x.extend([frame.x, frame.x + frame.w * 0.5, frame.x + frame.w]);
                cand_y.extend([frame.y, frame.y + frame.h * 0.5, frame.y + frame.h]);
            }
            CropDragMode::Resize(z) => {
                match z {
                    Zone::E | Zone::Ne | Zone::Se => cand_x.push(frame.x + frame.w),
                    Zone::W | Zone::Nw | Zone::Sw => cand_x.push(frame.x),
                    _ => {}
                }
                match z {
                    Zone::S | Zone::Se | Zone::Sw => cand_y.push(frame.y + frame.h),
                    Zone::N | Zone::Ne | Zone::Nw => cand_y.push(frame.y),
                    _ => {}
                }
            }
        }
        let gp = ui.painter().with_clip_rect(inner);
        let guide = Stroke::new(1.5, Color32::from_rgba_unmultiplied(120, 200, 255, 235));
        for c in cand_x {
            if let Some(t) = crop::snap_to(c, &xt, 1e-4) {
                let x = base_canvas.left() + t as f32 * base_canvas.width();
                gp.line_segment([Pos2::new(x, canvas_rect.top()), Pos2::new(x, canvas_rect.bottom())], guide);
            }
        }
        for c in cand_y {
            if let Some(t) = crop::snap_to(c, &yt, 1e-4) {
                let y = base_canvas.top() + t as f32 * base_canvas.height();
                gp.line_segment([Pos2::new(canvas_rect.left(), y), Pos2::new(canvas_rect.right(), y)], guide);
            }
        }
    }
}

// ---------------- Transport bar ----------------

fn draw_transport(ui: &mut Ui, app: &mut App, rect: Rect) {
    let inner = rect.shrink2(Vec2::new(22.0, 10.0));
    // Crop mode: buttons live in the inspector; the transport bar only shows a hint.
    if app.crop_edit.is_some() {
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.label(theme::rich("裁剪片段", 12.5, theme::PRIMARY, true));
            ui.add_space(4.0);
            ui.label(theme::rich("裁剪框内是保留内容：拖边/角调整范围、框内拖动移动选区；确认后等比适配画布，画布比例不变", 12.0, theme::SUBTEXT, false));
        });
        return;
    }

    let total = app.project.total_duration();
    let has_timeline = total > 0.01;
    let mut toggle = false;
    let mut step_prev = false;
    let mut step_next = false;
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        ui.horizontal_centered(|ui| {
            let play_label = if app.playing && app.buffering {
                "取消播放"
            } else if app.playing {
                "⏸  暂停"
            } else {
                "▶  播放"
            };
            if theme::button_sized(ui, play_label, BtnKind::Primary, has_timeline, 98.0, 38.0)
                .on_hover_text("播放 / 暂停  Space")
                .clicked()
            {
                toggle = true;
            }
            ui.add_space(2.0);
            if theme::button_sized(ui, "◀ 上一帧", BtnKind::Ghost, has_timeline, 0.0, 36.0)
                .on_hover_text("上一帧  ←")
                .clicked()
            {
                step_prev = true;
            }
            if theme::button_sized(ui, "下一帧 ▶", BtnKind::Ghost, has_timeline, 0.0, 36.0)
                .on_hover_text("下一帧  →")
                .clicked()
            {
                step_next = true;
            }
            ui.add_space(8.0);
            ui.label(theme::rich(fmt_time(app.playhead), 16.0, theme::TEXT, true));
            ui.label(theme::rich("/", 13.0, theme::MUTED, false));
            ui.label(theme::rich(fmt_time(total), 13.0, theme::SUBTEXT, false));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let info = format!(
                    "{} × {}  ·  {} fps  ·  {} 段画面",
                    app.project.canvas_w,
                    app.project.canvas_h,
                    fmt_fps(app.project.fps),
                    app.project.video_clips.len()
                );
                ui.label(theme::rich(info, 11.5, theme::MUTED, false));
                if app.playing {
                    ui.label(theme::rich(if app.buffering { "准备中" } else { "播放中" }, 11.5, theme::PRIMARY, false));
                }
            });
        });
    });
    if toggle {
        let ctx = ui.ctx().clone();
        app.toggle_play(&ctx);
    }
    if step_prev {
        app.step_frame(-1);
    }
    if step_next {
        app.step_frame(1);
    }
}