use crate::app::{App, DragState, Edge, Selection, TimelineLane, TrackMenu};
use crate::interfaces::theme::{self, BtnKind};
use crate::model::*;
use crate::util::{fmt_duration, fmt_time};
use eframe::egui::{
    self, Align, Align2, Color32, Context, CursorIcon, FontId, Layout, Pos2, Rect, Rounding, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, Vec2,
};
use std::collections::BTreeSet;

const RULER_H: f32 = 26.0;
const VIDEO_H: f32 = 74.0;
const AUDIO_H: f32 = 38.0;
const SUB_H: f32 = 38.0;
const LANE_GAP: f32 = 6.0;
const PAD_X: f32 = 14.0;
const HEADER_W: f32 = 88.0;
const PANEL_H_BASE: f32 = 276.0;
const PANEL_H_MAX: f32 = 480.0;
const EDGE_HIT: f32 = 7.0;
const DEL_BTN_W: f32 = 18.0;

fn content_h(tracks: usize) -> f32 {
    RULER_H + VIDEO_H + LANE_GAP + tracks as f32 * (AUDIO_H + LANE_GAP) + SUB_H
}

fn panel_h(tracks: usize) -> f32 {
    (PANEL_H_BASE + tracks.saturating_sub(1) as f32 * (AUDIO_H + LANE_GAP)).min(PANEL_H_MAX)
}

const TICK_STEPS: [f64; 18] = [
    0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1200.0, 1800.0, 3600.0, 7200.0, 14400.0,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeaderTarget {
    Lane(TimelineLane),
    DeleteAudioTrack(usize),
}

struct Lanes {
    ruler: Rect,
    video: Rect,
    audio: Vec<Rect>,
    subtitle: Rect,
}

impl Lanes {
    fn new(rect: Rect, tracks: usize) -> Self {
        let ruler = Rect::from_min_max(rect.left_top(), Pos2::new(rect.right(), rect.top() + RULER_H));
        let v_top = ruler.bottom();
        let video = Rect::from_min_max(Pos2::new(rect.left(), v_top), Pos2::new(rect.right(), v_top + VIDEO_H));
        let mut audio = Vec::with_capacity(tracks);
        let mut a_top = video.bottom() + LANE_GAP;
        for _ in 0..tracks {
            audio.push(Rect::from_min_max(Pos2::new(rect.left(), a_top), Pos2::new(rect.right(), a_top + AUDIO_H)));
            a_top += AUDIO_H + LANE_GAP;
        }
        let subtitle = Rect::from_min_max(Pos2::new(rect.left(), a_top), Pos2::new(rect.right(), a_top + SUB_H));
        Self { ruler, video, audio, subtitle }
    }

    fn audio_at(&self, pt: Pos2) -> Option<usize> {
        self.audio.iter().position(|r| r.expand(4.0).contains(pt))
    }

    fn audio_at_y(&self, y: f32) -> Option<usize> {
        self.audio.iter().position(|r| y >= r.top() - LANE_GAP * 0.5 && y <= r.bottom() + LANE_GAP * 0.5)
    }

    fn bottom(&self) -> f32 {
        self.subtitle.bottom()
    }
}

fn x_at(rect: Rect, pps: f32, t: f64) -> f32 {
    rect.left() + PAD_X + t as f32 * pps
}

fn t_at(rect: Rect, pps: f32, x: f32) -> f64 {
    (((x - rect.left() - PAD_X) / pps.max(0.001)) as f64).max(0.0)
}

pub fn show(ctx: &Context, app: &mut App) {
    let tracks = app.project.audio_track_count().max(1);
    egui::TopBottomPanel::bottom("timeline_panel")
        .exact_height(panel_h(tracks))
        .frame(egui::Frame::none().fill(theme::PANEL_ALT).inner_margin(egui::Margin::symmetric(12.0, 8.0)))
        .show(ctx, |ui| {
            if let (Some(_), Some(rect)) = (&app.track_menu, app.track_menu_rect) {
                let pressed = ui.input(|i| i.pointer.primary_pressed() || i.pointer.secondary_pressed());
                let pos = ui.input(|i| i.pointer.interact_pos());
                if pressed && pos.map(|p| !rect.contains(p)).unwrap_or(false) {
                    app.track_menu = None;
                }
            }
            let rect = ui.max_rect();
            ui.painter().hline(rect.x_range(), rect.top() - 0.5, Stroke::new(1.0, theme::BORDER_SOFT));
            toolbar(ui, app);
            ui.add_space(4.0);
            let varea = ScrollArea::vertical().id_salt("timeline_vscroll").auto_shrink([false, false]);
            varea.show(ui, |ui| {
                let (content, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), content_h(tracks)), Sense::hover());
                let scroll_left = content.left() + HEADER_W;
                let scroll_rect = Rect::from_min_max(Pos2::new(scroll_left, content.top()), content.max);
                let header_hits = header_hit_rects(content, tracks);
                let header_pointer = ui.input(|i| i.pointer.interact_pos());
                let header_pressed = ui.input(|i| i.pointer.primary_pressed());
                let header_secondary = ui.input(|i| i.pointer.secondary_pressed());
                let hovered = header_pointer.and_then(|pt| {
                    header_hits
                        .iter()
                        .find(|(_, r)| r.contains(pt))
                        .map(|(target, _)| *target)
                });
                // While the track context menu is open, clicks inside it must not also
                // activate the header button (e.g. "×") underneath the menu.
                if header_pressed && app.track_menu.is_none() {
                    if let Some(target) = hovered {
                        ui.ctx().memory_mut(|m| {
                            if let Some(fid) = m.focused() {
                                m.surrender_focus(fid);
                            }
                        });
                        match target {
                            HeaderTarget::Lane(lane) => app.select_all_in_track(lane),
                            HeaderTarget::DeleteAudioTrack(t) => app.remove_audio_track(t),
                        }
                    }
                }
                if header_secondary {
                    if let (Some(target), Some(pt)) = (hovered, header_pointer) {
                        let track = match target {
                            HeaderTarget::Lane(TimelineLane::Audio(t)) | HeaderTarget::DeleteAudioTrack(t) => Some(t),
                            _ => None,
                        };
                        if let Some(t) = track {
                            if let Some(name) = app.project.audio_tracks.get(t).map(|tr| tr.name.clone()) {
                                let screen = ctx.screen_rect();
                                app.track_menu = Some(TrackMenu {
                                    track: t,
                                    pos: Pos2::new(pt.x.min(screen.right() - 190.0), pt.y.min(screen.bottom() - 160.0)),
                                    renaming: false,
                                    name,
                                });
                            }
                        } else {
                            app.track_menu = None;
                        }
                    }
                }
                let audio_infos: Vec<(String, usize)> = (0..tracks)
                    .map(|t| {
                        let name = app.project.audio_tracks.get(t).map(|tr| tr.name.clone()).unwrap_or_else(|| format!("音频 {}", t + 1));
                        (name, app.project.audio_clips_on_track(t).len())
                    })
                    .collect();
                draw_headers(ui, content, hovered, &audio_infos);
                ui.scope_builder(UiBuilder::new().max_rect(scroll_rect), |ui| {
                    ui.style_mut().always_scroll_the_only_direction = true;
                    let forced = app.timeline_scroll_override.take();
                    let mut area = ScrollArea::horizontal().id_salt("timeline_scroll").auto_shrink([false, false]);
                    if let Some(x) = forced {
                        area = area.horizontal_scroll_offset(x);
                    }
                    let out = area.show(ui, |ui| {
                        timeline_canvas(ui, app);
                    });
                    app.timeline_scroll_x = out.state.offset.x;
                });
            });
            draw_track_menu(ctx, app);
        });
}

fn draw_track_menu(ctx: &Context, app: &mut App) {
    let Some(menu) = app.track_menu.clone() else {
        app.track_menu_rect = None;
        return;
    };
    let resp = egui::Area::new(egui::Id::new("track_header_menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(menu.pos)
        .show(ctx, |ui| {
            theme::card_frame().show(ui, |ui| {
                ui.set_min_width(154.0);
                if menu.renaming {
                    let mut name = menu.name.clone();
                    let editor = ui.add(egui::TextEdit::singleline(&mut name).desired_width(140.0).font(theme::regular(12.0)));
                    editor.request_focus();
                    if editor.changed() {
                        if let Some(m) = app.track_menu.as_mut() {
                            m.name = name.clone();
                        }
                    }
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    ui.horizontal(|ui| {
                        if theme::button_sized(ui, "确定", BtnKind::Primary, true, 0.0, 24.0).clicked() || enter {
                            app.rename_audio_track(menu.track, &name);
                            app.track_menu = None;
                        }
                        if theme::button_sized(ui, "取消", BtnKind::Ghost, true, 0.0, 24.0).clicked() || esc {
                            app.track_menu = None;
                        }
                    });
                } else {
                    if theme::button_sized(ui, "新增音轨", BtnKind::Ghost, true, 0.0, 26.0).clicked() {
                        app.add_audio_track();
                        app.track_menu = None;
                    }
                    if theme::button_sized(ui, "重命名音轨", BtnKind::Ghost, true, 0.0, 26.0).clicked() {
                        let current = app.project.audio_tracks.get(menu.track).map(|t| t.name.clone()).unwrap_or_default();
                        app.track_menu = Some(TrackMenu { track: menu.track, pos: menu.pos, renaming: true, name: current });
                    }
                    if theme::button_sized(ui, "删除音轨（含片段）", BtnKind::DangerGhost, true, 0.0, 26.0).clicked() {
                        app.remove_audio_track(menu.track);
                        app.track_menu = None;
                    }
                }
            });
        });
    app.track_menu_rect = Some(resp.response.rect);
}

fn header_hit_rects(content: Rect, tracks: usize) -> Vec<(HeaderTarget, Rect)> {
    let x0 = content.left();
    let x1 = content.left() + HEADER_W - 4.0;
    let v_top = content.top() + RULER_H;
    let a_top = v_top + VIDEO_H + LANE_GAP;
    let mut hits = vec![(
        HeaderTarget::Lane(TimelineLane::Video),
        Rect::from_min_max(Pos2::new(x0, v_top), Pos2::new(x1, v_top + VIDEO_H)),
    )];
    for t in 0..tracks {
        let top = a_top + t as f32 * (AUDIO_H + LANE_GAP);
        let lane = Rect::from_min_max(Pos2::new(x0, top), Pos2::new(x1, top + AUDIO_H));
        if tracks > 1 {
            hits.push((
                HeaderTarget::DeleteAudioTrack(t),
                Rect::from_min_max(Pos2::new(x1 - DEL_BTN_W, top + 2.0), Pos2::new(x1, top + AUDIO_H - 2.0)),
            ));
        }
        hits.push((HeaderTarget::Lane(TimelineLane::Audio(t)), lane));
    }
    let s_top = a_top + tracks as f32 * (AUDIO_H + LANE_GAP);
    hits.push((
        HeaderTarget::Lane(TimelineLane::Subtitle),
        Rect::from_min_max(Pos2::new(x0, s_top), Pos2::new(x1, s_top + SUB_H)),
    ));
    hits
}

fn draw_headers(ui: &Ui, content: Rect, hovered: Option<HeaderTarget>, audio_infos: &[(String, usize)]) {
    let tracks = audio_infos.len();
    let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(Rect::from_min_max(content.min, Pos2::new(content.left() + HEADER_W - 4.0, content.bottom()))));
    let v_top = content.top() + RULER_H;
    let a_top = v_top + VIDEO_H + LANE_GAP;
    let s_top = a_top + tracks as f32 * (AUDIO_H + LANE_GAP);
    let x = content.left() + 8.0;
    let hits = header_hit_rects(content, tracks);
    let audio_color = Color32::from_rgb(79, 209, 176);

    let draw_row = |p: &egui::Painter, rect: Rect, label: &str, sub: &str, color: Color32, hovered: bool, trailing: Option<(&str, bool)>| {
        let cy = rect.center().y;
        if hovered {
            let rr = rect.shrink2(Vec2::new(2.0, 1.5));
            p.rect_filled(rr, Rounding::same(7.0), Color32::from_rgba_unmultiplied(66, 165, 245, 28));
            p.rect_stroke(rr, Rounding::same(7.0), Stroke::new(1.0, theme::PRIMARY.gamma_multiply(0.55)));
        }
        let bar_h = if rect.height() < 44.0 { 22.0 } else { 28.0 };
        p.rect_filled(Rect::from_center_size(Pos2::new(x + 2.0, cy - 1.0), Vec2::new(4.0, bar_h)), Rounding::same(2.0), color);
        p.text(Pos2::new(x + 12.0, cy - 8.0), Align2::LEFT_CENTER, label, theme::bold(12.0), if hovered { theme::PRIMARY } else { theme::TEXT });
        let sub_text = if hovered { "点击全选" } else { sub };
        p.text(
            Pos2::new(x + 12.0, cy + 8.0),
            Align2::LEFT_CENTER,
            sub_text,
            theme::regular(10.0),
            if hovered { Color32::from_rgb(190, 225, 255) } else { theme::MUTED },
        );
        if let Some((text, btn_hovered)) = trailing {
            let br = Rect::from_min_max(Pos2::new(rect.right() - DEL_BTN_W, rect.top() + 5.0), Pos2::new(rect.right() - 2.0, rect.bottom() - 5.0));
            p.rect_filled(br, Rounding::same(4.0), if btn_hovered { theme::DANGER.gamma_multiply(0.35) } else { Color32::from_white_alpha(14) });
            p.text(br.center(), Align2::CENTER_CENTER, text, theme::bold(12.0), if btn_hovered { theme::DANGER } else { theme::MUTED });
        }
    };

    draw_row(
        &p,
        hits[0].1,
        "画面轨",
        "主轨",
        Color32::from_rgb(86, 160, 238),
        hovered == Some(HeaderTarget::Lane(TimelineLane::Video)),
        None,
    );
    for (t, (name, count)) in audio_infos.iter().enumerate() {
        let lane_hit = hits.iter().find(|(ht, _)| *ht == HeaderTarget::Lane(TimelineLane::Audio(t))).map(|(_, r)| *r).unwrap_or(Rect::NOTHING);
        let del_hit = hovered == Some(HeaderTarget::DeleteAudioTrack(t));
        let sub = if *count == 0 { "空闲音轨".to_string() } else { format!("{count} 个片段") };
        draw_row(
            &p,
            lane_hit,
            name,
            &sub,
            audio_color,
            hovered == Some(HeaderTarget::Lane(TimelineLane::Audio(t))) || del_hit,
            if tracks > 1 { Some(("×", del_hit)) } else { None },
        );
    }
    let sub_rect = hits.iter().find(|(ht, _)| *ht == HeaderTarget::Lane(TimelineLane::Subtitle)).map(|(_, r)| *r).unwrap_or(Rect::NOTHING);
    draw_row(
        &p,
        sub_rect,
        "字幕轨",
        "文字",
        Color32::from_rgb(245, 185, 66),
        hovered == Some(HeaderTarget::Lane(TimelineLane::Subtitle)),
        None,
    );
    if hovered.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let sep_x = content.left() + HEADER_W - 3.0;
    p.line_segment([Pos2::new(sep_x, v_top), Pos2::new(sep_x, s_top + SUB_H)], Stroke::new(1.0, theme::BORDER_SOFT));
}

fn toolbar(ui: &mut Ui, app: &mut App) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let can_split = app.can_split();
        let can_copy = matches!(
            app.selection,
            Selection::Video(_) | Selection::Audio(_) | Selection::Subtitles(_)
        );
        let can_delete = !app.selection.is_empty();
        if theme::button_sized(ui, "分割", BtnKind::Secondary, can_split, 0.0, 28.0)
            .on_hover_text("在播放头处分割所选或所在片段  Ctrl+B")
            .clicked()
        {
            app.split_at_playhead();
        }
        if theme::button_sized(ui, "复制", BtnKind::Secondary, can_copy, 0.0, 28.0)
            .on_hover_text("复制所选片段  Ctrl+D")
            .clicked()
        {
            app.duplicate_selection();
        }
        if theme::button_sized(ui, "删除", BtnKind::DangerGhost, can_delete, 0.0, 28.0)
            .on_hover_text("删除所选内容  Delete")
            .clicked()
        {
            app.delete_selection();
        }
        tool_sep(ui);
        if theme::button_sized(ui, "撤销", BtnKind::Ghost, !app.undo.is_empty(), 0.0, 28.0)
            .on_hover_text("撤销  Ctrl+Z")
            .clicked()
        {
            app.undo();
        }
        if theme::button_sized(ui, "重做", BtnKind::Ghost, !app.redo.is_empty(), 0.0, 28.0)
            .on_hover_text("重做  Ctrl+Y")
            .clicked()
        {
            app.redo();
        }
        tool_sep(ui);
        if theme::button_sized(ui, "吸附", BtnKind::Toggle(app.snap), true, 0.0, 28.0)
            .on_hover_text("拖动片段或裁剪边缘时吸附到片段边界、起点/终点与整秒网格")
            .clicked()
        {
            app.snap = !app.snap;
        }
        if theme::button_sized(ui, "＋ 音轨", BtnKind::Toggle(false), app.project.audio_track_count() < MAX_AUDIO_TRACKS, 0.0, 28.0)
            .on_hover_text(format!("新增一条音频轨（最多 {MAX_AUDIO_TRACKS} 条，右键音轨名可增删改）"))
            .clicked()
        {
            app.add_audio_track();
        }
        if theme::button_sized(ui, "＋ 字幕", BtnKind::Toggle(false), true, 0.0, 28.0)
            .on_hover_text("在播放头处添加字幕")
            .clicked()
        {
            app.add_subtitle_at_playhead();
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let total = app.project.total_duration();
            ui.label(theme::rich(format!("总时长 {}", fmt_time(total)), 11.5, theme::MUTED, false));
            ui.add_space(4.0);
            if theme::button_sized(ui, "适应", BtnKind::Ghost, true, 0.0, 28.0)
                .on_hover_text("缩放时间线以完整显示全部内容")
                .clicked()
            {
                let vw = app.timeline_view_w.max(200.0);
                let pps = ((vw - 2.0 * PAD_X - 16.0) / total.max(5.0) as f32).clamp(crate::app::MIN_PPS, 240.0);
                app.pps = pps;
                app.timeline_content_dur = total.max(5.0) as f32;
                app.timeline_scroll_override = Some(0.0);
            }
            let zoom_max = crate::app::MAX_PPS;
            let zoom_min = crate::app::MIN_PPS;
            if theme::button_sized(ui, "＋", BtnKind::Ghost, app.pps < zoom_max * 0.999, 0.0, 28.0).on_hover_text("放大时间线").clicked() {
                app.zoom_timeline(app.pps * 1.2);
            }
            let pct = app.pps / 72.0 * 100.0;
            let pct_text = if pct >= 10.0 {
                format!("{pct:.0}%")
            } else if pct >= 1.0 {
                format!("{pct:.1}%")
            } else {
                format!("{pct:.2}%")
            };
            ui.label(theme::rich(pct_text, 11.0, theme::SUBTEXT, false));
            if theme::button_sized(ui, "－", BtnKind::Ghost, app.pps > zoom_min * 1.001, 0.0, 28.0).on_hover_text("缩小时间线").clicked() {
                app.zoom_timeline(app.pps / 1.2);
            }
        });
    });
}

fn tool_sep(ui: &mut Ui) {
    ui.add_space(3.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 16.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::ZERO, theme::BORDER);
    ui.add_space(3.0);
}

fn choose_step(pps: f32) -> f64 {
    for s in TICK_STEPS {
        if s as f32 * pps >= 70.0 {
            return s;
        }
    }
    *TICK_STEPS.last().unwrap()
}

fn tick_label(t: f64, step: f64) -> String {
    if step >= 1.0 {
        fmt_duration(t)
    } else {
        format!("{:.1}s", t)
    }
}

fn uv_aspect_fill(dims: (u32, u32), target_aspect: f32) -> Rect {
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

fn uv_subrect(base: Rect, u0: f32, u1: f32) -> Rect {
    let w = base.width();
    let x0 = base.left() + w * u0.clamp(0.0, 1.0);
    let x1 = base.left() + w * u1.clamp(0.0, 1.0);
    Rect::from_min_max(Pos2::new(x0, base.top()), Pos2::new(x1, base.bottom()))
}

fn shadow_text(p: &egui::Painter, pos: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32) {
    p.text(pos + Vec2::new(1.0, 1.0), anchor, text, font.clone(), Color32::from_black_alpha(170));
    p.text(pos, anchor, text, font, color);
}

fn subtitle_bounds(project: &Project, cue_id: u64) -> (f64, Option<f64>) {
    let mut sorted: Vec<&SubtitleCue> = project.subtitles.iter().collect();
    sorted.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    for (i, c) in sorted.iter().enumerate() {
        if c.id == cue_id {
            let prev_end = if i > 0 { sorted[i - 1].end } else { 0.0 };
            let next_start = sorted.get(i + 1).map(|n| n.start);
            return (prev_end, next_start);
        }
    }
    (0.0, None)
}

fn press_select_video(app: &mut App, project: &Project, clip_id: u64, ctrl: bool, shift: bool) {
    if ctrl {
        let mut set = app.selection.video_ids();
        if !set.insert(clip_id) {
            set.remove(&clip_id);
        }
        app.selection = if set.is_empty() { Selection::None } else { Selection::Video(set) };
        app.selection_anchor = Some(clip_id);
    } else if shift {
        let order: Vec<u64> = project.video_clips.iter().map(|c| c.id).collect();
        let anchor = app.selection_anchor.unwrap_or(clip_id);
        if let (Some(a), Some(b)) = (order.iter().position(|x| *x == anchor), order.iter().position(|x| *x == clip_id)) {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            app.selection = Selection::Video(order[lo..=hi].iter().copied().collect());
        } else {
            app.selection = Selection::Video(BTreeSet::from([clip_id]));
        }
        app.selection_anchor = Some(clip_id);
    } else {
        let already = matches!(&app.selection, Selection::Video(set) if set.contains(&clip_id));
        if !already {
            app.selection = Selection::Video(BTreeSet::from([clip_id]));
        }
        app.selection_anchor = Some(clip_id);
    }
}

fn press_select_audio(app: &mut App, project: &Project, clip_id: u64, ctrl: bool, shift: bool) {
    if ctrl {
        let mut set = app.selection.audio_ids();
        if !set.insert(clip_id) {
            set.remove(&clip_id);
        }
        app.selection = if set.is_empty() { Selection::None } else { Selection::Audio(set) };
        app.selection_anchor = Some(clip_id);
    } else if shift {
        let mut order: Vec<&AudioClip> = project.audio_clips.iter().collect();
        order.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        let ids: Vec<u64> = order.iter().map(|c| c.id).collect();
        let anchor = app.selection_anchor.unwrap_or(clip_id);
        if let (Some(a), Some(b)) = (ids.iter().position(|x| *x == anchor), ids.iter().position(|x| *x == clip_id)) {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            app.selection = Selection::Audio(ids[lo..=hi].iter().copied().collect());
        } else {
            app.selection = Selection::Audio(BTreeSet::from([clip_id]));
        }
        app.selection_anchor = Some(clip_id);
    } else {
        let already = matches!(&app.selection, Selection::Audio(set) if set.contains(&clip_id));
        if !already {
            app.selection = Selection::Audio(BTreeSet::from([clip_id]));
        }
        app.selection_anchor = Some(clip_id);
    }
}

fn press_select_subtitle(app: &mut App, project: &Project, cue_id: u64, ctrl: bool, shift: bool) {
    if ctrl {
        let mut set = app.selection.subtitle_ids();
        if !set.insert(cue_id) {
            set.remove(&cue_id);
        }
        app.selection = if set.is_empty() { Selection::None } else { Selection::Subtitles(set) };
        app.selection_anchor = Some(cue_id);
    } else if shift {
        let mut sorted: Vec<&SubtitleCue> = project.subtitles.iter().collect();
        sorted.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        let ids: Vec<u64> = sorted.iter().map(|c| c.id).collect();
        let anchor = app.selection_anchor.unwrap_or(cue_id);
        if let (Some(a), Some(b)) = (ids.iter().position(|x| *x == anchor), ids.iter().position(|x| *x == cue_id)) {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            app.selection = Selection::Subtitles(ids[lo..=hi].iter().copied().collect());
        } else {
            app.selection = Selection::Subtitles(BTreeSet::from([cue_id]));
        }
        app.selection_anchor = Some(cue_id);
    } else {
        let already = matches!(&app.selection, Selection::Subtitles(set) if set.contains(&cue_id));
        if !already {
            app.selection = Selection::Subtitles(BTreeSet::from([cue_id]));
        }
        app.selection_anchor = Some(cue_id);
    }
}

fn video_edge_at(hits: &[(usize, Rect)], pt: Pos2) -> Option<(usize, Edge)> {
    // Edges win over clip interiors so the outgoing clip's right trim handle stays reachable inside a transition overlap.
    let mut best: Option<(usize, Edge, f32)> = None;
    for (vi, cr) in hits {
        if cr.width() <= 18.0 || pt.y < cr.top() || pt.y > cr.bottom() {
            continue;
        }
        let dl = (pt.x - cr.left()).abs();
        let dr = (pt.x - cr.right()).abs();
        for (edge, d) in [(Edge::Start, dl), (Edge::End, dr)] {
            if d <= EDGE_HIT && best.map(|(_, _, bd)| d < bd).unwrap_or(true) {
                best = Some((*vi, edge, d));
            }
        }
    }
    best.map(|(vi, e, _)| (vi, e))
}

fn make_video_trim_state(project: &Project, clip: &VideoClip, edge: Edge, press_x: f32) -> DragState {
    let layout = project.video_layout();
    let idx = project.video_index(clip.id).unwrap_or(0);
    let timeline_edge = layout.starts.get(idx).copied().unwrap_or(0.0)
        + layout.natural.get(idx).copied().unwrap_or(0.0);
    let is_image = project
        .asset(clip.asset_id)
        .map(|a| a.kind == MediaKind::Image)
        .unwrap_or(false);
    let asset_dur = project.asset(clip.asset_id).map(|a| a.duration).unwrap_or(0.0);
    DragState::VideoTrim {
        clip_id: clip.id,
        edge,
        press_x,
        moved: false,
        orig_in: clip.src_in,
        orig_out: clip.src_out,
        orig_img: clip.image_duration,
        speed: clip.speed as f64,
        asset_dur,
        is_image,
        timeline_edge,
    }
}

fn make_audio_trim_state(project: &Project, clip: &AudioClip, edge: Edge, press_x: f32) -> DragState {
    let (track, prev_end, next_start) = project.audio_bounds(clip.id);
    let asset_dur = project.asset(clip.asset_id).map(|a| a.duration).unwrap_or(0.0);
    DragState::AudioTrim {
        clip_id: clip.id,
        edge,
        press_x,
        moved: false,
        track,
        orig_start: clip.start,
        orig_in: clip.src_in,
        orig_out: clip.src_out,
        speed: clip.speed as f64,
        asset_dur,
        prev_end,
        next_start,
    }
}

fn timeline_canvas(ui: &mut Ui, app: &mut App) {
    let project = app.project.clone();
    let selection = app.selection.clone();
    let layout = project.video_layout();
    let total = project.total_duration();
    let view_w = ui.available_width();
    app.timeline_view_w = view_w;
    if app.timeline_initial_fit && view_w > 300.0 {
        app.timeline_initial_fit = false;
        app.pps = ((view_w - 2.0 * PAD_X - 16.0) / crate::app::INITIAL_VISIBLE_SEC).clamp(crate::app::MIN_PPS, crate::app::MAX_PPS);
        app.timeline_content_dur = crate::app::INITIAL_VISIBLE_SEC;
        app.timeline_scroll_override = Some(0.0);
    }
    let pps = app.pps;
    // Keep the scrollable width stable while trimming: letting it shrink would make egui clamp
    // the horizontal offset by the same amount and pin the trimmed edge in place.
    let content_dur = total.max(5.0).max(app.timeline_content_dur as f64);
    app.timeline_content_dur = content_dur as f32;
    let content_w = (PAD_X * 2.0 + (content_dur as f32 + 3.0) * pps).max(view_w - 2.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(content_w, content_h(project.audio_track_count())), Sense::click_and_drag());
    let lanes = Lanes::new(rect, project.audio_track_count());
    let clip_painter = ui.painter().with_clip_rect(ui.clip_rect());
    let p = &clip_painter;
    let pointer = ui.input(|i| i.pointer.interact_pos()).or_else(|| ui.input(|i| i.pointer.latest_pos()));
    let pressed = ui.input(|i| i.pointer.primary_pressed());
    let down = ui.input(|i| i.pointer.primary_down());
    let released = ui.input(|i| i.pointer.primary_released());
    let (ctrl, shift) = ui.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
    let _ = &response;
    let vis = ui.clip_rect().intersect(rect);

    // Ctrl + wheel zoom
    if response.hovered() {
        let (scroll_y, ctrl_down) = ui.input(|i| (i.raw_scroll_delta.y, i.modifiers.ctrl || i.modifiers.command));
        if ctrl_down && scroll_y.abs() > 0.1 {
            let factor = (1.0 + scroll_y * 0.0012).clamp(0.8, 1.25);
            app.zoom_timeline(app.pps * factor);
            // Consume the wheel event so the horizontal scroll area does not also move.
            ui.ctx().input_mut(|i| {
                i.smooth_scroll_delta.x = 0.0;
                i.smooth_scroll_delta.y = 0.0;
            });
        }
    }

    // ---------------- Background & ruler ----------------
    p.rect_filled(rect, Rounding::same(8.0), theme::TRACK_BG);
    for lane in std::iter::once(lanes.video)
        .chain(lanes.audio.iter().copied())
        .chain(std::iter::once(lanes.subtitle))
    {
        p.rect_filled(lane, Rounding::same(7.0), theme::LANE_BG);
        p.rect_stroke(lane, Rounding::same(7.0), Stroke::new(1.0, theme::LANE_BORDER));
    }
    let major = choose_step(pps);
    let minor_div = if major * pps as f64 >= 150.0 { 5 } else { 1 };
    let minor = major / minor_div as f64;
    let t_end = content_dur + minor * 2.0;
    let vis_t0 = t_at(rect, pps, vis.left() - 4.0).max(0.0);
    let vis_t1 = t_at(rect, pps, vis.right() + 4.0);
    let first_ti = ((vis_t0 / minor).floor().max(0.0)) as usize;
    let last_ti = ((vis_t1 / minor).ceil().max(0.0)) as usize + 2;
    for ti in first_ti..=last_ti {
        let t = ti as f64 * minor;
        if t > t_end {
            break;
        }
        let is_major = ti % minor_div == 0;
        if is_major {
            let x = x_at(rect, pps, t);
            if x > rect.right() - 2.0 {
                break;
            }
            p.line_segment(
                [Pos2::new(x, lanes.ruler.bottom()), Pos2::new(x, lanes.bottom())],
                Stroke::new(1.0, Color32::from_white_alpha(20)),
            );
            p.line_segment(
                [Pos2::new(x, lanes.ruler.bottom() - 6.0), Pos2::new(x, lanes.ruler.bottom())],
                Stroke::new(1.2, Color32::from_rgb(86, 96, 112)),
            );
            p.text(
                Pos2::new(x + 5.0, lanes.ruler.top() + 5.0),
                Align2::LEFT_TOP,
                tick_label(t, major),
                theme::regular(10.5),
                theme::MUTED,
            );
        } else {
            let x = x_at(rect, pps, t);
            p.line_segment(
                [Pos2::new(x, lanes.ruler.bottom() - 3.0), Pos2::new(x, lanes.ruler.bottom())],
                Stroke::new(1.0, Color32::from_rgb(60, 68, 82)),
            );
            p.line_segment(
                [Pos2::new(x, lanes.video.top()), Pos2::new(x, lanes.bottom())],
                Stroke::new(1.0, Color32::from_white_alpha(7)),
            );
        }
    }

    // ---------------- Video clips ----------------
    let mut video_hits: Vec<(usize, Rect)> = Vec::new();
    let dragging_video = match &app.drag {
        DragState::VideoMove { clip_id, moved: true, .. } => Some(*clip_id),
        _ => None,
    };
    for i in 0..project.video_clips.len() {
        let clip = &project.video_clips[i];
        let Some(asset) = project.asset(clip.asset_id) else { continue };
        let start = layout.starts[i];
        let dur = layout.natural[i];
        if dur <= 0.0 {
            continue;
        }
        let x0 = x_at(rect, pps, start);
        let x1 = (x_at(rect, pps, start + dur)).max(x0 + 4.0);
        let crect = Rect::from_min_max(Pos2::new(x0, lanes.video.top() + 2.0), Pos2::new(x1, lanes.video.bottom() - 2.0));
        video_hits.push((i, crect));
        if crect.right() < vis.left() - 8.0 || crect.left() > vis.right() + 8.0 {
            continue;
        }
        let selected = matches!(&selection, Selection::Video(ids) if ids.contains(&clip.id));
        let hovered = pointer.map(|pt| crect.contains(pt)).unwrap_or(false) && dragging_video.is_none();
        let dragging = dragging_video == Some(clip.id);
        let is_image = asset.kind == MediaKind::Image;
        let fill = if is_image { theme::CLIP_IMAGE } else { theme::CLIP_VIDEO };
        let border_base = if is_image { theme::CLIP_IMAGE_BORDER } else { theme::CLIP_VIDEO_BORDER };
        let rounding = Rounding::same(7.0);
        p.rect_filled(crect, rounding, fill);
        // Thumbnail filmstrip
        if crect.width() > 26.0 {
            if let (Some(tex), Some(dims)) = (app.thumbs.get(&clip.asset_id), app.thumb_dims.get(&clip.asset_id)) {
                let inner = crect.shrink2(Vec2::new(3.0, 4.0));
                let tile_w = (inner.height() * 16.0 / 9.0).max(40.0);
                let base_uv = uv_aspect_fill(*dims, 16.0 / 9.0);
                // Only draw thumbnail tiles whose x-range intersects the visible viewport.
                let vis_l = inner.left().max(vis.left());
                let vis_r = inner.right().min(vis.right());
                if vis_l < vis_r {
                    let start_idx = ((vis_l - inner.left()) / tile_w).floor().max(0.0) as usize;
                    let mut x = inner.left() + start_idx as f32 * tile_w;
                    while x < vis_r - 1.0 && x < inner.right() - 1.0 {
                        let x_end = (x + tile_w).min(inner.right());
                        let frac = ((x_end - x) / tile_w).clamp(0.0, 1.0);
                        let trect = Rect::from_min_max(Pos2::new(x, inner.top()), Pos2::new(x_end, inner.bottom()));
                        let uv = uv_subrect(base_uv, 0.0, frac);
                        p.with_clip_rect(trect.intersect(vis)).image(tex.id(), trect, uv, Color32::from_white_alpha(215));
                        x += tile_w;
                    }
                }
                let tint = if is_image {
                    Color32::from_rgba_unmultiplied(18, 14, 40, 70)
                } else {
                    Color32::from_rgba_unmultiplied(8, 18, 34, 66)
                };
                p.rect_filled(crect.shrink(1.0), rounding, tint);
            } else {
                // Simple pattern when no thumbnail is available yet.
                let c = crect.center();
                p.circle_filled(c, (crect.height() * 0.22).min(14.0), Color32::from_white_alpha(24));
                p.text(c, Align2::CENTER_CENTER, if is_image { "图片" } else { "视频" }, theme::bold(10.0), Color32::from_white_alpha(120));
            }
        }
        if dragging {
            p.rect_filled(crect, rounding, Color32::from_black_alpha(110));
        }
        // Name & badge
        let tc = crect.shrink2(Vec2::new(7.0, 4.0));
        let max_chars = ((crect.width() - 16.0) / 12.2).max(1.0) as usize;
        if crect.width() > 42.0 {
            let name = theme::truncated(&asset.name, max_chars);
            shadow_text(p, Pos2::new(tc.left(), tc.top() + 1.0), Align2::LEFT_TOP, &name, theme::bold(12.0), Color32::from_rgb(244, 247, 252));
        }
        // Bottom info
        if crect.width() > 58.0 {
            let info = match asset.kind {
                MediaKind::Image => format!("{:.2}s", dur),
                _ => format!("{:.2}s · {:.1}x", dur, clip.speed),
            };
            shadow_text(p, Pos2::new(tc.right(), tc.bottom()), Align2::RIGHT_BOTTOM, &info, theme::regular(10.5), Color32::from_rgb(214, 224, 238));
        }
        // Speed / crop badges
        if !is_image && (clip.speed - 1.0).abs() > 0.005 && crect.width() > 70.0 {
            let label = format!("{:.1}x", clip.speed);
            let tw = ui.fonts(|f| f.layout_no_wrap(label.clone(), theme::bold(10.0), Color32::WHITE).size().x);
            let br = Rect::from_min_size(Pos2::new(tc.right() - tw - 10.0, tc.top()), Vec2::new(tw + 10.0, 16.0));
            p.rect_filled(br, Rounding::same(5.0), Color32::from_rgba_unmultiplied(8, 14, 24, 190));
            p.text(br.center(), Align2::CENTER_CENTER, label, theme::bold(10.0), Color32::from_rgb(170, 220, 255));
        }
        if clip.crop.is_some() && crect.width() > 96.0 {
            let label = "裁剪";
            let tw = ui.fonts(|f| f.layout_no_wrap(label.to_string(), theme::bold(10.0), Color32::WHITE).size().x);
            let br = Rect::from_min_size(Pos2::new(tc.right() - tw - 10.0, tc.bottom() - 16.0), Vec2::new(tw + 10.0, 16.0));
            p.rect_filled(br, Rounding::same(5.0), Color32::from_rgba_unmultiplied(8, 14, 24, 175));
            p.text(br.center(), Align2::CENTER_CENTER, label, theme::bold(10.0), Color32::from_rgb(196, 210, 228));
        }
        // Border
        if selected {
            p.rect_stroke(crect.expand(1.0), Rounding::same(8.0), Stroke::new(1.2, theme::PRIMARY.gamma_multiply(0.35)));
            p.rect_stroke(crect, rounding, Stroke::new(2.2, theme::PRIMARY));
        } else if hovered {
            p.rect_stroke(crect, rounding, Stroke::new(1.4, border_base.gamma_multiply(1.45)));
        } else {
            p.rect_stroke(crect, rounding, Stroke::new(1.0, border_base));
        }
        // Trim grips
        if (selected || hovered) && crect.width() > 26.0 {
            for gx in [crect.left() + 3.5, crect.right() - 3.5] {
                p.line_segment(
                    [Pos2::new(gx, crect.center().y - 11.0), Pos2::new(gx, crect.center().y + 11.0)],
                    Stroke::new(2.0, Color32::from_white_alpha(if selected { 225 } else { 130 })),
                );
            }
        }
    }

    // ---------------- Transition badges ----------------
    let mut transition_hits: Vec<(usize, Rect)> = Vec::new();
    for i in 0..project.video_clips.len().saturating_sub(1) {
        let td = layout.transitions[i];
        let trans = project.video_clips[i].transition_out;
        let boundary_x = if td > 1e-6 {
            x_at(rect, pps, layout.starts[i + 1] + td * 0.5)
        } else {
            x_at(rect, pps, layout.starts[i] + layout.natural[i])
        };
        let center = Pos2::new(boundary_x, lanes.video.center().y);
        let left_id = project.video_clips[i].id;
        let selected = matches!(&selection, Selection::Transition(id) if *id == left_id);
        if let Some(tr) = trans.filter(|_| td > 1e-6) {
            let label = tr.kind.label().to_string();
            let tw = ui.fonts(|f| f.layout_no_wrap(label.clone(), theme::bold(11.0), Color32::WHITE).size().x);
            let w = (tw + 20.0).max(62.0);
            let br = Rect::from_center_size(center, Vec2::new(w, 26.0));
            let hovered = pointer.map(|pt| br.contains(pt)).unwrap_or(false);
            p.rect_filled(br.translate(Vec2::new(0.0, 2.0)), Rounding::same(13.0), Color32::from_black_alpha(90));
            p.rect_filled(br, Rounding::same(13.0), if selected { Color32::from_rgb(22, 66, 108) } else { Color32::from_rgb(15, 36, 60) });
            p.rect_stroke(
                br,
                Rounding::same(13.0),
                Stroke::new(if selected { 1.8 } else if hovered { 1.4 } else { 1.0 }, if selected { theme::PRIMARY } else { Color32::from_rgb(66, 122, 180) }),
            );
            p.text(br.center(), Align2::CENTER_CENTER, label, theme::bold(11.0), Color32::from_rgb(228, 242, 255));
            transition_hits.push((i, br.expand2(Vec2::new(4.0, 4.0))));
        } else {
            let br = Rect::from_center_size(center, Vec2::new(26.0, 26.0));
            let hovered = pointer.map(|pt| br.contains(pt)).unwrap_or(false);
            p.circle_filled(center + Vec2::new(0.0, 1.5), 11.0, Color32::from_black_alpha(80));
            p.circle_filled(center, 11.0, if selected || hovered { Color32::from_rgb(22, 44, 68) } else { Color32::from_rgb(18, 24, 34) });
            p.circle_stroke(
                center,
                11.0,
                Stroke::new(1.3, if selected || hovered { theme::PRIMARY } else { Color32::from_rgb(54, 66, 84) }),
            );
            p.text(center, Align2::CENTER_CENTER, "+", theme::bold(15.0), if selected || hovered { theme::PRIMARY } else { theme::SUBTEXT });
            transition_hits.push((i, br));
        }
    }

    // ---------------- Audio clips ----------------
    let mut audio_hits: Vec<(usize, Rect)> = Vec::new();
    let dragging_audio = match &app.drag {
        DragState::AudioMove { clip_id, moved: true, .. }
        | DragState::AudioTrim { clip_id, moved: true, .. } => Some(*clip_id),
        _ => None,
    };
    let mut audio_sorted: Vec<(usize, &AudioClip)> = project.audio_clips.iter().enumerate().collect();
    audio_sorted.sort_by(|a, b| a.1.track.cmp(&b.1.track).then_with(|| a.1.start.partial_cmp(&b.1.start).unwrap_or(std::cmp::Ordering::Equal)));
    for (idx, clip) in &audio_sorted {
        let Some(asset) = project.asset(clip.asset_id) else { continue };
        let Some(lane_rect) = lanes.audio.get(clip.track) else { continue };
        let start = clip.start;
        let dur = project.audio_natural(clip);
        if dur <= 0.0 {
            continue;
        }
        let x0 = x_at(rect, pps, start);
        let x1 = (x_at(rect, pps, start + dur)).max(x0 + 4.0);
        let crect = Rect::from_min_max(Pos2::new(x0, lane_rect.top() + 2.0), Pos2::new(x1, lane_rect.bottom() - 2.0));
        audio_hits.push((*idx, crect));
        if crect.right() < vis.left() - 8.0 || crect.left() > vis.right() + 8.0 {
            continue;
        }
        let selected = matches!(&selection, Selection::Audio(ids) if ids.contains(&clip.id));
        let hovered = pointer.map(|pt| crect.contains(pt)).unwrap_or(false) && dragging_audio.is_none();
        let dragging = dragging_audio == Some(clip.id);
        let rounding = Rounding::same(7.0);
        p.rect_filled(crect, rounding, theme::CLIP_AUDIO);
        let wp = p.with_clip_rect(crect);
        // Waveform fills the compact lane; name and info are overlaid with text shadow.
        if crect.width() > 14.0 {
            let inner = Rect::from_min_max(Pos2::new(crect.left() + 5.0, crect.top() + 3.0), Pos2::new(crect.right() - 5.0, crect.bottom() - 3.0));
            let peaks = app.waveforms.get(&clip.asset_id);
            if let Some(pk) = peaks.filter(|v| !v.is_empty()) {
                let mid = inner.center().y;
                let step = 2.5f32;
                let n = (inner.width() / step).max(1.0) as usize;
                let col = if dragging { Color32::from_rgb(79, 209, 176).gamma_multiply(0.45) } else { Color32::from_rgb(79, 209, 176).gamma_multiply(0.86) };
                wp.line_segment([Pos2::new(inner.left(), mid), Pos2::new(inner.right(), mid)], Stroke::new(1.0, Color32::from_white_alpha(18)));
                let vis_l = inner.left().max(vis.left());
                let vis_r = inner.right().min(vis.right());
                let bi0 = (((vis_l - inner.left()) / step).floor().max(0.0) as usize).min(n.saturating_sub(1));
                let bi1 = (((vis_r - inner.left()) / step).ceil().max(0.0) as usize).min(n);
                for bi in bi0..bi1 {
                    let f = (bi as f32 + 0.5) / n as f32;
                    let x = inner.left() + (bi as f32 + 0.5) * step;
                    let src_t = clip.src_in + f as f64 * (clip.src_out - clip.src_in).max(0.0);
                    let frac = (src_t / asset.duration.max(0.01) as f64).clamp(0.0, 1.0);
                    let pi = ((frac * pk.len() as f64) as usize).min(pk.len() - 1);
                    let amp = pk[pi].clamp(0.03, 1.0);
                    let h = amp * inner.height() * 0.5;
                    wp.line_segment([Pos2::new(x, mid - h), Pos2::new(x, mid + h)], Stroke::new(1.6, col));
                }
            } else {
                // Synth waveform until peaks are ready.
                let mid = inner.center().y;
                let step = 3.0f32;
                let n = (inner.width() / step).max(1.0) as usize;
                let vis_l = inner.left().max(vis.left());
                let vis_r = inner.right().min(vis.right());
                let bi0 = (((vis_l - inner.left()) / step).floor().max(0.0) as usize).min(n.saturating_sub(1));
                let bi1 = (((vis_r - inner.left()) / step).ceil().max(0.0) as usize).min(n);
                for bi in bi0..bi1 {
                    let f = bi as f32 / n as f32;
                    let s = ((f * 27.0 + clip.asset_id as f32 * 0.13).sin() * 0.42 + (f * 11.0).cos() * 0.201 + 0.52).clamp(0.08, 0.9);
                    let x = inner.left() + (bi as f32 + 0.5) * step;
                    let h = s * inner.height() * 0.45;
                    wp.line_segment([Pos2::new(x, mid - h), Pos2::new(x, mid + h)], Stroke::new(1.5, Color32::from_rgb(79, 209, 176).gamma_multiply(0.5)));
                }
            }
        }
        if dragging {
            p.rect_filled(crect, rounding, Color32::from_black_alpha(110));
        }
        if crect.width() > 46.0 {
            let show_info = crect.width() > 132.0;
            let mut info = format!("{:.1}x", clip.speed);
            if clip.volume <= 0.001 {
                info.push_str(" · 静音");
            } else if (clip.volume - 1.0).abs() > 0.01 {
                info.push_str(&format!(" · {:.0}%", clip.volume * 100.0));
            }
            let info_w = if show_info { 56.0 } else { 0.0 };
            let name = theme::fit_text(ui, &asset.name, theme::bold(11.0), (crect.width() - 20.0 - info_w).max(24.0));
            shadow_text(
                &wp,
                Pos2::new(crect.left() + 8.0, crect.center().y),
                Align2::LEFT_CENTER,
                &name,
                theme::bold(11.0),
                Color32::from_rgb(228, 248, 242),
            );
            if show_info {
                shadow_text(
                    &wp,
                    Pos2::new(crect.right() - 8.0, crect.center().y),
                    Align2::RIGHT_CENTER,
                    &info,
                    theme::regular(10.0),
                    Color32::from_rgb(190, 230, 218),
                );
            }
        }
        if selected {
            p.rect_stroke(crect.expand(1.0), Rounding::same(8.0), Stroke::new(1.2, theme::PRIMARY.gamma_multiply(0.35)));
            p.rect_stroke(crect, rounding, Stroke::new(2.2, theme::PRIMARY));
        } else if hovered {
            p.rect_stroke(crect, rounding, Stroke::new(1.4, theme::CLIP_AUDIO_BORDER.gamma_multiply(1.45)));
        } else {
            p.rect_stroke(crect, rounding, Stroke::new(1.0, theme::CLIP_AUDIO_BORDER));
        }
        if (selected || hovered) && crect.width() > 26.0 {
            for gx in [crect.left() + 3.5, crect.right() - 3.5] {
                p.line_segment(
                    [Pos2::new(gx, crect.center().y - 9.0), Pos2::new(gx, crect.center().y + 9.0)],
                    Stroke::new(2.0, Color32::from_white_alpha(if selected { 225 } else { 130 })),
                );
            }
        }
    }

    // ---------------- Subtitle cues ----------------
    let mut sub_hits: Vec<(usize, Rect)> = Vec::new();
    let dragging_sub = match &app.drag {
        DragState::SubtitleMove { cue_id, moved: true, .. } | DragState::SubtitleTrim { cue_id, moved: true, .. } => Some(*cue_id),
        _ => None,
    };
    let mut subs_sorted: Vec<(usize, &SubtitleCue)> = project.subtitles.iter().enumerate().collect();
    subs_sorted.sort_by(|a, b| a.1.start.partial_cmp(&b.1.start).unwrap_or(std::cmp::Ordering::Equal));
    for (idx, cue) in &subs_sorted {
        let x0 = x_at(rect, pps, cue.start);
        let x1 = (x_at(rect, pps, cue.end)).max(x0 + 4.0);
        let crect = Rect::from_min_max(Pos2::new(x0, lanes.subtitle.top() + 2.0), Pos2::new(x1, lanes.subtitle.bottom() - 2.0));
        sub_hits.push((*idx, crect));
        if crect.right() < vis.left() - 8.0 || crect.left() > vis.right() + 8.0 {
            continue;
        }
        let selected = matches!(&selection, Selection::Subtitles(ids) if ids.contains(&cue.id));
        let hovered = pointer.map(|pt| crect.contains(pt)).unwrap_or(false) && dragging_sub.is_none();
        let dragging = dragging_sub == Some(cue.id);
        let rounding = Rounding::same(6.0);
        p.rect_filled(crect, rounding, theme::CLIP_SUB);
        if crect.width() > 24.0 {
            let tc = crect.shrink2(Vec2::new(7.0, 2.0));
            let max_chars = ((crect.width() - 16.0) / 12.0).max(1.0) as usize;
            let flat = crate::util::single_line(&cue.text);
            let label = if flat.is_empty() { "（空字幕）".to_string() } else { format!("T  {}", theme::truncated(&flat, max_chars)) };
            p.text(Pos2::new(tc.left(), tc.center().y), Align2::LEFT_CENTER, label, theme::regular(11.5), Color32::from_rgb(255, 224, 160));
        }
        if dragging {
            p.rect_filled(crect, rounding, Color32::from_black_alpha(100));
        }
        if selected {
            p.rect_stroke(crect, rounding, Stroke::new(2.0, theme::PRIMARY));
        } else if hovered {
            p.rect_stroke(crect, rounding, Stroke::new(1.3, theme::CLIP_SUB_BORDER.gamma_multiply(1.5)));
        } else {
            p.rect_stroke(crect, rounding, Stroke::new(1.0, theme::CLIP_SUB_BORDER));
        }
        if selected && crect.width() > 20.0 {
            for gx in [crect.left() + 3.0, crect.right() - 3.0] {
                p.line_segment(
                    [Pos2::new(gx, crect.center().y - 8.0), Pos2::new(gx, crect.center().y + 8.0)],
                    Stroke::new(2.0, Color32::from_white_alpha(220)),
                );
            }
        }
    }

    // Inline editor target clip rect (double-click a subtitle clip to edit its text directly).
    let inline_rect: Option<Rect> = app.subtitle_inline_edit.and_then(|cid| {
        sub_hits.iter().find_map(|(idx, r)| {
            project.subtitles.get(*idx).filter(|c| c.id == cid).map(|_| {
                let cr = *r;
                Rect::from_min_size(
                    Pos2::new(cr.left() + 3.0, cr.top() + 3.0),
                    Vec2::new((cr.width() - 6.0).max(180.0), (cr.height() - 6.0).max(22.0)),
                )
            })
        })
    });
    let pointer_in_inline = inline_rect.zip(pointer).map(|(r, pt)| r.contains(pt)).unwrap_or(false);

    // ---------------- Library drag target overlay ----------------
    let mut drop_overlay: Option<(Rect, bool, String, f32)> = None;
    if let Some(asset_id) = app.dragging_asset {
        if let (Some(asset), Some(pt)) = (project.asset(asset_id), pointer) {
            let (lane_rect, lane_name, allowed, hint) = if lanes.video.expand(4.0).contains(pt) {
                (lanes.video, "画面轨".to_string(), asset.kind != MediaKind::Audio, if asset.kind == MediaKind::Audio { "音频素材只能放入音频轨" } else { "松开添加到画面轨" })
            } else if let Some(t) = lanes.audio_at(pt) {
                (
                    lanes.audio[t],
                    format!("音频 {} 轨", t + 1),
                    asset.kind == MediaKind::Audio,
                    if asset.kind == MediaKind::Audio { "松开添加到音频轨" } else { "画面素材请放入画面轨" },
                )
            } else {
                (Rect::NOTHING, String::new(), false, "")
            };
            if lane_rect != Rect::NOTHING {
                let col = if allowed { theme::PRIMARY } else { theme::DANGER };
                p.rect_filled(lane_rect, Rounding::same(7.0), col.gamma_multiply(0.12));
                p.rect_stroke(lane_rect, Rounding::same(7.0), Stroke::new(1.6, col));
                if allowed {
                    let raw_t = t_at(rect, pps, pt.x);
                    let snapped = crate::app::snap_time(&project, raw_t, app.snap, None, 8.0 / pps as f64);
                    let x = x_at(rect, pps, snapped);
                    p.line_segment([Pos2::new(x, lane_rect.top() + 3.0), Pos2::new(x, lane_rect.bottom() - 3.0)], Stroke::new(2.5, theme::PRIMARY));
                    p.circle_filled(Pos2::new(x, lane_rect.top() + 3.0), 4.0, theme::PRIMARY);
                    drop_overlay = Some((lane_rect, true, format!("{} · {}", hint, fmt_time(snapped)), pt.x));
                } else {
                    drop_overlay = Some((lane_rect, false, format!("{}（{}）", hint, lane_name), pt.x));
                }
            }
        }
    }

    // ---------------- Video reorder indicator ----------------
    if let DragState::VideoMove { clip_id, moved: true, .. } = &app.drag {
        if let Some(pt) = pointer {
            let drop_t = t_at(rect, pps, pt.x);
            let mut others: Vec<(u64, f64, f64)> = Vec::new(); // id, center, end
            for (i, c) in project.video_clips.iter().enumerate() {
                if c.id == *clip_id {
                    continue;
                }
                others.push((c.id, layout.starts[i] + layout.natural[i] * 0.5, layout.starts[i] + layout.natural[i]));
            }
            let target = others.iter().filter(|(_, center, _)| *center < drop_t).count();
            let ind_x = if target == 0 {
                x_at(rect, pps, 0.0)
            } else {
                x_at(rect, pps, others[target - 1].2)
            };
            p.line_segment(
                [Pos2::new(ind_x, lanes.video.top() + 1.0), Pos2::new(ind_x, lanes.video.bottom() - 1.0)],
                Stroke::new(3.0, theme::PRIMARY),
            );
            for yy in [lanes.video.top() + 2.0, lanes.video.bottom() - 2.0] {
                p.circle_filled(Pos2::new(ind_x, yy), 4.0, theme::PRIMARY);
            }
        }
    }

    // ---------------- Marquee ----------------
    if let DragState::Marquee { lane, start, current, moved: true } = &app.drag {
        let mr = Rect::from_two_pos(*start, *current);
        let lane_rect = match lane {
            TimelineLane::Video => lanes.video,
            TimelineLane::Audio(t) => lanes.audio.get(*t).copied().unwrap_or_else(|| lanes.audio.first().copied().unwrap_or(Rect::NOTHING)),
            TimelineLane::Subtitle => lanes.subtitle,
        };
        let clipped = mr.intersect(lane_rect);
        p.rect_filled(clipped, Rounding::same(3.0), Color32::from_rgba_unmultiplied(66, 165, 245, 38));
        p.rect_stroke(clipped, Rounding::same(3.0), Stroke::new(1.2, theme::PRIMARY));
    }

    // ---------------- Playhead ----------------
    let ph_t = app.playhead.clamp(0.0, content_dur);
    let ph_x = x_at(rect, pps, ph_t);
    p.line_segment(
        [Pos2::new(ph_x, lanes.ruler.bottom() - 2.0), Pos2::new(ph_x, lanes.bottom() + 2.0)],
        Stroke::new(1.6, theme::PLAYHEAD),
    );
    let label = fmt_time(ph_t);
    let lw = (ui.fonts(|f| f.layout_no_wrap(label.clone(), theme::bold(10.5), Color32::BLACK).size().x) + 14.0).max(46.0);
    let knob = Rect::from_center_size(Pos2::new(ph_x, lanes.ruler.top() + 11.0), Vec2::new(lw, 19.0));
    let knob = Rect::from_min_max(
        Pos2::new(knob.left().clamp(rect.left() + 2.0, (rect.right() - lw - 2.0).max(rect.left() + 2.0)), knob.top()),
        Pos2::new((knob.left() + lw).clamp(rect.left() + lw + 2.0, rect.right() - 2.0), knob.bottom()),
    );
    p.rect_filled(knob, Rounding::same(6.0), theme::PLAYHEAD);
    p.text(knob.center(), Align2::CENTER_CENTER, label, theme::bold(10.5), Color32::from_rgb(28, 10, 10));
    let tri_y = lanes.ruler.bottom() - 1.0;
    p.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(ph_x - 5.0, tri_y - 5.0),
            Pos2::new(ph_x + 5.0, tri_y - 5.0),
            Pos2::new(ph_x, tri_y + 2.0),
        ],
        theme::PLAYHEAD,
        Stroke::NONE,
    ));
    if app.playing && matches!(app.drag, DragState::None) {
        let visible = ui.clip_rect();
        if ph_x < visible.left() + 48.0 || ph_x > visible.right() - 48.0 {
            ui.scroll_to_rect(
                Rect::from_min_size(Pos2::new(ph_x - 140.0, rect.top()), Vec2::new(280.0, rect.height())),
                None,
            );
        }
    }

    // Drop overlay label
    if let Some((lane_rect, allowed, text, px)) = &drop_overlay {
        let g = p.layout_no_wrap(text.clone(), theme::bold(11.5), if *allowed { Color32::from_rgb(225, 242, 255) } else { Color32::from_rgb(255, 190, 190) });
        let r = Rect::from_min_size(Pos2::new((*px + 14.0).min(rect.right() - g.size().x - 30.0), lane_rect.center().y - 15.0), g.size() + Vec2::new(20.0, 10.0));
        p.rect_filled(r, Rounding::same(8.0), Color32::from_rgba_unmultiplied(10, 16, 24, 240));
        p.rect_stroke(r, Rounding::same(8.0), Stroke::new(1.0, if *allowed { theme::PRIMARY } else { theme::DANGER }));
        p.galley(r.center() - g.size() * 0.5, g, theme::TEXT);
    }

    // ---------------- Hover cursor ----------------
    let dragging = !matches!(app.drag, DragState::None);
    if !dragging && !pointer_in_inline {
        if let Some(pt) = pointer {
            if rect.contains(pt) {
                let mut cursor = None;
                if lanes.ruler.contains(pt) {
                    cursor = Some(CursorIcon::PointingHand);
                } else if lanes.video.contains(pt) {
                    if transition_hits.iter().rev().any(|(_, r)| r.contains(pt)) {
                        cursor = Some(CursorIcon::PointingHand);
                    } else if video_edge_at(&video_hits, pt).is_some() {
                        cursor = Some(CursorIcon::ResizeHorizontal);
                    } else if video_hits.iter().rev().any(|(_, r)| r.contains(pt)) {
                        cursor = Some(CursorIcon::Grab);
                    }
                } else if lanes.audio_at(pt).is_some() {
                    if let Some((_, cr)) = audio_hits.iter().rev().find(|(_, r)| r.contains(pt)) {
                        let d_left = (pt.x - cr.left()).abs();
                        let d_right = (pt.x - cr.right()).abs();
                        cursor = Some(if cr.width() > 14.0 && d_left.min(d_right) <= EDGE_HIT { CursorIcon::ResizeHorizontal } else { CursorIcon::Grab });
                    }
                } else if lanes.subtitle.contains(pt) {
                    if let Some((_, cr)) = sub_hits.iter().rev().find(|(_, r)| r.contains(pt)) {
                        let d_left = (pt.x - cr.left()).abs();
                        let d_right = (pt.x - cr.right()).abs();
                        cursor = Some(if cr.width() > 14.0 && d_left.min(d_right) <= EDGE_HIT { CursorIcon::ResizeHorizontal } else { CursorIcon::Grab });
                    }
                }
                if let Some(c) = cursor {
                    ui.ctx().set_cursor_icon(c);
                }
            }
        }
    }

    // ---------------- Library drop (release) ----------------
    if app.dragging_asset.is_some() && released {
        if let (Some(asset_id), Some(pt)) = (app.dragging_asset, pointer) {
            if lanes.video.expand(4.0).contains(pt) {
                if let Some(asset) = project.asset(asset_id) {
                    if asset.kind == MediaKind::Audio {
                        app.toast("音频素材只能放到音频轨");
                    } else {
                        let raw = t_at(rect, pps, pt.x);
                        let t = crate::app::snap_time(&project, raw, app.snap, None, 8.0 / pps as f64);
                        app.drop_asset_on_video(asset_id, t);
                    }
                }
            } else if let Some(track) = lanes.audio_at(pt) {
                if let Some(asset) = project.asset(asset_id) {
                    if asset.kind != MediaKind::Audio {
                        app.toast("音频轨仅支持音频素材");
                    } else {
                        let raw = t_at(rect, pps, pt.x);
                        let t = crate::app::snap_time(&project, raw, app.snap, None, 8.0 / pps as f64);
                        app.drop_asset_on_audio(asset_id, t, track);
                    }
                }
            }
        }
        app.dragging_asset = None;
        return;
    }

    // ---------------- Press ----------------
    if pressed && matches!(app.drag, DragState::None) && !pointer_in_inline {
        if let Some(pt) = pointer {
            if rect.contains(pt) {
                ui.ctx().memory_mut(|m| {
                    if let Some(fid) = m.focused() {
                        m.surrender_focus(fid);
                    }
                });
                if lanes.ruler.contains(pt) {
                    if app.playing {
                        app.stop_playback();
                    }
                    let raw = t_at(rect, pps, pt.x);
                    // Grabbing the time-code pill keeps its relative offset instead of jumping to the pointer.
                    let grab = if knob.expand(2.0).contains(pt) { app.playhead - raw } else { 0.0 };
                    app.drag = DragState::Scrub { grab };
                    let t = crate::app::snap_time(&project, raw + grab, app.snap, None, 8.0 / pps as f64);
                    app.set_playhead_live(t);
                } else if lanes.video.contains(pt) {
                    if let Some((ti, _)) = transition_hits.iter().rev().find(|(_, r)| r.contains(pt)).copied() {
                        app.selection = Selection::Transition(project.video_clips[ti].id);
                        app.selection_anchor = None;
                        app.drag = DragState::None;
                    } else if let Some((vi, forced_edge)) = video_edge_at(&video_hits, pt) {
                        // Trim handles take priority over overlapping clip bodies (transitions overlap).
                        let clip = &project.video_clips[vi];
                        press_select_video(app, &project, clip.id, ctrl, shift);
                        if ctrl || shift {
                            app.drag = DragState::None;
                        } else {
                            app.begin_drag_snapshot();
                            app.drag = make_video_trim_state(&project, clip, forced_edge, pt.x);
                        }
                    } else if let Some((vi, _)) = video_hits.iter().rev().find(|(_, r)| r.contains(pt)).copied() {
                        let clip = &project.video_clips[vi];
                        press_select_video(app, &project, clip.id, ctrl, shift);
                        if ctrl || shift {
                            app.drag = DragState::None;
                        } else {
                            app.begin_drag_snapshot();
                            app.drag = DragState::VideoMove { clip_id: clip.id, press_x: pt.x, moved: false };
                        }
                    } else {
                        if app.playing {
                            app.stop_playback();
                        }
                        app.drag = DragState::Marquee { lane: TimelineLane::Video, start: pt, current: pt, moved: false };
                    }
                } else if let Some(track_at_pt) = lanes.audio_at_y(pt.y) {
                    if let Some((ai, cr)) = audio_hits
                        .iter()
                        .rev()
                        .find(|(i, r)| r.contains(pt) && project.audio_clips[*i].track == track_at_pt)
                        .copied()
                    {
                        let clip = &project.audio_clips[ai];
                        press_select_audio(app, &project, clip.id, ctrl, shift);
                        if ctrl || shift {
                            app.drag = DragState::None;
                        } else {
                            app.begin_drag_snapshot();
                            let (track, _, _) = project.audio_bounds(clip.id);
                            let near_left = (pt.x - cr.left()).abs() <= EDGE_HIT;
                            let near_right = (pt.x - cr.right()).abs() <= EDGE_HIT;
                            if cr.width() > 14.0 && (near_left || near_right) {
                                let edge = if near_left && (!near_right || (pt.x - cr.left()).abs() <= (pt.x - cr.right()).abs()) {
                                    Edge::Start
                                } else {
                                    Edge::End
                                };
                                app.drag = make_audio_trim_state(&project, clip, edge, pt.x);
                            } else {
                                app.drag = DragState::AudioMove {
                                    clip_id: clip.id,
                                    press_x: pt.x,
                                    press_y: pt.y,
                                    moved: false,
                                    orig_start: clip.start,
                                    orig_track: track,
                                };
                            }
                        }
                    } else {
                        if app.playing {
                            app.stop_playback();
                        }
                        app.drag = DragState::Marquee { lane: TimelineLane::Audio(track_at_pt), start: pt, current: pt, moved: false };
                    }
                } else if lanes.subtitle.contains(pt) {
                    if let Some((si, cr)) = sub_hits.iter().rev().find(|(_, r)| r.contains(pt)).copied() {
                        let cue = &project.subtitles[si];
                        press_select_subtitle(app, &project, cue.id, ctrl, shift);
                        app.focus_subtitle = false;
                        if ctrl || shift {
                            // Modifier clicks only change the selection, never start a drag/trim.
                            app.drag = DragState::None;
                        } else {
                            app.begin_drag_snapshot();
                            let (prev_end, next_start) = subtitle_bounds(&project, cue.id);
                            let dur = cue.end - cue.start;
                            let near_left = (pt.x - cr.left()).abs() <= EDGE_HIT;
                            let near_right = (pt.x - cr.right()).abs() <= EDGE_HIT;
                            if cr.width() > 14.0 && (near_left || near_right) {
                                let edge = if near_left && (!near_right || (pt.x - cr.left()).abs() <= (pt.x - cr.right()).abs()) {
                                    Edge::Start
                                } else {
                                    Edge::End
                                };
                                app.drag = DragState::SubtitleTrim {
                                    cue_id: cue.id,
                                    edge,
                                    press_x: pt.x,
                                    moved: false,
                                    orig_start: cue.start,
                                    orig_end: cue.end,
                                    prev_end,
                                    next_start,
                                };
                            } else {
                                let min_start = prev_end;
                                let max_start = match next_start {
                                    Some(ns) => (ns - dur).max(min_start),
                                    None => 24.0 * 3600.0 - dur,
                                };
                                app.drag = DragState::SubtitleMove {
                                    cue_id: cue.id,
                                    press_x: pt.x,
                                    moved: false,
                                    orig_start: cue.start,
                                    orig_end: cue.end,
                                    min_start,
                                    max_start,
                                };
                            }
                        }
                    } else {
                        if app.playing {
                            app.stop_playback();
                        }
                        app.selection = Selection::None;
                        app.selection_anchor = None;
                        let raw = t_at(rect, pps, pt.x);
                        let t = crate::app::snap_time(&project, raw, app.snap, None, 8.0 / pps as f64);
                        app.set_playhead_live(t);
                        app.drag = DragState::Scrub { grab: 0.0 };
                    }
                }
            }
        }
    }

    // ---------------- Active drag ----------------
    if down && !matches!(app.drag, DragState::None) {
        if let Some(pt) = pointer {
            let dx = match &app.drag {
                DragState::VideoMove { press_x, .. }
                | DragState::VideoTrim { press_x, .. }
                | DragState::AudioMove { press_x, .. }
                | DragState::AudioTrim { press_x, .. }
                | DragState::SubtitleMove { press_x, .. }
                | DragState::SubtitleTrim { press_x, .. } => pt.x - *press_x,
                _ => 0.0,
            };
            let mut state = app.drag.clone();
            match &mut state {
                DragState::Scrub { grab } => {
                    let raw = t_at(rect, pps, pt.x) + *grab;
                    let t = crate::app::snap_time(&project, raw, app.snap, None, 8.0 / pps as f64);
                    app.set_playhead_live(t);
                }
                DragState::VideoMove { moved, .. } => {
                    if !*moved && dx.abs() > 4.0 {
                        *moved = true;
                    }
                    app.drag = state;
                    ui.ctx().request_repaint();
                }
                DragState::VideoTrim {
                    clip_id,
                    edge,
                    moved,
                    orig_in,
                    orig_out,
                    orig_img,
                    speed,
                    asset_dur,
                    is_image,
                    timeline_edge,
                    ..
                } => {
                    if !*moved && dx.abs() > 2.0 {
                        app.commit_drag_undo();
                        *moved = true;
                    }
                    if *moved {
                        let mut delta = (dx / pps) as f64;
                        let (cid, edge0, is_img, sp, dur_asset, edge_t) =
                            (*clip_id, *edge, *is_image, *speed, *asset_dur, *timeline_edge);
                        let (oin, oout, oimg) = (*orig_in, *orig_out, *orig_img);
                        // Snap the outgoing timeline edge to neighbors / one-second grid; head trims keep the block boundary fixed.
                        if edge0 == Edge::End {
                            let target = edge_t + delta;
                            let snapped =
                                crate::app::snap_time(&project, target, app.snap, Some(cid), 6.0 / pps as f64);
                            delta = snapped - edge_t;
                        }
                        let mut tip = String::new();
                        if let Some(c) = app.project.video_clips.iter_mut().find(|c| c.id == cid) {
                            if is_img {
                                let new_img = match edge0 {
                                    Edge::Start => (oimg - delta).clamp(MIN_IMAGE_DUR, MAX_IMAGE_DUR),
                                    Edge::End => (oimg + delta).clamp(MIN_IMAGE_DUR, MAX_IMAGE_DUR),
                                };
                                c.image_duration = new_img;
                                tip = format!("图片时长 {}", fmt_time(new_img));
                            } else {
                                let min_src = MIN_CLIP_DUR * sp;
                                match edge0 {
                                    Edge::Start => {
                                        let new_in = (oin + delta * sp).clamp(0.0, (oout - min_src).max(0.0));
                                        c.src_in = new_in;
                                        tip = format!("入点 {} · 片段时长 {}", fmt_time(new_in), fmt_time((oout - new_in) / sp));
                                    }
                                    Edge::End => {
                                        let new_out = (oout + delta * sp)
                                            .clamp(oin + min_src, dur_asset.max(oin + min_src));
                                        c.src_out = new_out;
                                        tip = format!("出点 {} · 片段时长 {}", fmt_time(new_out), fmt_time((new_out - oin) / sp));
                                    }
                                }
                            }
                        }
                        app.project.clamp_transitions();
                        app.dirty = true;
                        app.drag_tooltip = Some(tip);
                    }
                    app.drag = state;
                }
                DragState::AudioMove { clip_id, press_y, moved, orig_start, orig_track, .. } => {
                    if !*moved && (dx.abs() > 3.0 || (pt.y - *press_y).abs() > 6.0) {
                        app.commit_drag_undo();
                        *moved = true;
                    }
                    if *moved {
                        let cid = *clip_id;
                        let target_track = lanes.audio_at_y(pt.y).unwrap_or(*orig_track);
                        if let Some(c) = app.project.audio_clips.iter_mut().find(|c| c.id == cid) {
                            c.track = target_track;
                        }
                        let (_, min_start, next_start) = app.project.audio_bounds(cid);
                        let dur = app.project.audio_clips.iter().find(|c| c.id == cid).map(|c| app.project.audio_natural(c)).unwrap_or(0.0);
                        let max_start = match next_start {
                            Some(ns) => (ns - dur).max(min_start),
                            None => 24.0 * 3600.0,
                        };
                        let raw = *orig_start + (dx / pps) as f64;
                        let snapped = crate::app::snap_time(&project, raw, app.snap, Some(cid), 6.0 / pps as f64);
                        let ns = snapped.clamp(min_start, max_start.max(min_start)).min(24.0 * 3600.0);
                        if let Some(c) = app.project.audio_clips.iter_mut().find(|c| c.id == cid) {
                            c.start = ns;
                        }
                        app.dirty = true;
                        app.drag_tooltip = Some(format!("音轨 {} · 起点 {} · 时长 {:.2}s", target_track + 1, fmt_time(ns), dur));
                    }
                    app.drag = state;
                }
                DragState::AudioTrim { clip_id, edge, moved, track, orig_start, orig_in, orig_out, speed, asset_dur, prev_end, next_start, .. } => {
                    if !*moved && dx.abs() > 2.0 {
                        app.commit_drag_undo();
                        *moved = true;
                    }
                    if *moved {
                        let mut delta = (dx / pps) as f64;
                        let (cid, edge0, sp, adur) = (*clip_id, *edge, *speed, *asset_dur);
                        let (os, oin, oout, pe, ns) = (*orig_start, *orig_in, *orig_out, *prev_end, *next_start);
                        let odur = (oout - oin) / sp;
                        if app.snap {
                            let (target, edge_time) = match edge0 {
                                Edge::Start => (os + delta, os),
                                Edge::End => (os + odur + delta, os + odur),
                            };
                            let snapped =
                                crate::app::snap_time(&project, target, app.snap, Some(cid), 6.0 / pps as f64);
                            delta = snapped - edge_time;
                        }
                        let mut tip = String::new();
                        if let Some(c) = app.project.audio_clips.iter_mut().find(|c| c.id == cid) {
                            match edge0 {
                                Edge::Start => {
                                    let lower = (pe - os).max(-(oin / sp));
                                    let upper = odur - MIN_CLIP_DUR;
                                    let d = delta.clamp(lower, upper.max(lower));
                                    c.start = (os + d).max(0.0);
                                    c.src_in = (oin + d * sp).clamp(0.0, oout - MIN_CLIP_DUR * sp);
                                    Project::clamp_audio_fades(c);
                                    tip = format!("起点 {} · 入点 {}", fmt_time(c.start), fmt_time(c.src_in));
                                }
                                Edge::End => {
                                    let mut lower = MIN_CLIP_DUR - odur;
                                    let mut upper = adur - oout;
                                    if let Some(next) = ns {
                                        upper = upper.min(next - (os + odur));
                                    }
                                    if lower > upper {
                                        lower = upper;
                                    }
                                    let d = delta.clamp(lower, upper);
                                    c.src_out = (oout + d * sp).clamp(oin + MIN_CLIP_DUR * sp, adur.max(oin + MIN_CLIP_DUR * sp));
                                    Project::clamp_audio_fades(c);
                                    tip = format!("出点 {} · 时长 {:.2}s", fmt_time(c.src_out), (c.src_out - c.src_in) / c.speed as f64);
                                }
                            }
                        }
                        app.project.normalize_audio_order();
                        app.dirty = true;
                        app.drag_tooltip = Some(format!("音轨 {} · {tip}", *track + 1));
                    }
                    app.drag = state;
                }
                DragState::SubtitleMove { cue_id, moved, orig_start, orig_end, min_start, max_start, .. } => {
                    if !*moved && dx.abs() > 3.0 {
                        app.commit_drag_undo();
                        *moved = true;
                    }
                    if *moved {
                        let raw = *orig_start + (dx / pps) as f64;
                        let snapped = crate::app::snap_time(&project, raw, app.snap, Some(*cue_id), 6.0 / pps as f64);
                        let ns = snapped.clamp(*min_start, (*max_start).max(*min_start)).max(0.0);
                        let dur = *orig_end - *orig_start;
                        let cid = *cue_id;
                        if let Some(c) = app.project.subtitles.iter_mut().find(|c| c.id == cid) {
                            c.start = ns;
                            c.end = ns + dur;
                        }
                        app.dirty = true;
                        app.drag_tooltip = Some(format!("字幕 {} → {}", fmt_time(ns), fmt_time(ns + dur)));
                    }
                    app.drag = state;
                }
                DragState::SubtitleTrim { cue_id, edge, moved, orig_start, orig_end, prev_end, next_start, .. } => {
                    if !*moved && dx.abs() > 2.0 {
                        app.commit_drag_undo();
                        *moved = true;
                    }
                    if *moved {
                        let mut delta = (dx / pps) as f64;
                        let (cid, edge0, os, oe, pe, ns) = (*cue_id, *edge, *orig_start, *orig_end, *prev_end, *next_start);
                        if app.snap {
                            let (target, edge_time) = match edge0 {
                                Edge::Start => (os + delta, os),
                                Edge::End => (oe + delta, oe),
                            };
                            let snapped =
                                crate::app::snap_time(&project, target, app.snap, Some(cid), 6.0 / pps as f64);
                            delta = snapped - edge_time;
                        }
                        let mut tip = String::new();
                        if let Some(c) = app.project.subtitles.iter_mut().find(|c| c.id == cid) {
                            match edge0 {
                                Edge::Start => {
                                    let mut new_start = os + delta;
                                    if let Some(next) = ns {
                                        new_start = new_start.min(next - MIN_SUBTITLE_DUR);
                                    }
                                    new_start = new_start.clamp(pe.max(0.0), oe - MIN_SUBTITLE_DUR);
                                    c.start = new_start;
                                    tip = format!("字幕 {} → {}", fmt_time(new_start), fmt_time(c.end));
                                }
                                Edge::End => {
                                    let mut new_end = oe + delta;
                                    if let Some(next) = ns {
                                        new_end = new_end.min(next);
                                    }
                                    new_end = new_end.max(os + MIN_SUBTITLE_DUR);
                                    c.end = new_end;
                                    tip = format!("字幕 {} → {}", fmt_time(c.start), fmt_time(new_end));
                                }
                            }
                        }
                        app.dirty = true;
                        app.drag_tooltip = Some(tip);
                    }
                    app.drag = state;
                }
                DragState::Marquee { .. } => {
                    if let DragState::Marquee { start, current, moved, .. } = &mut app.drag {
                        *current = pt;
                        if (pt - *start).length() > 4.0 {
                            *moved = true;
                        }
                    }
                    return;
                }
                DragState::None => {}
            }
        }
    }

    // ---------------- Release ----------------
    if released && !matches!(app.drag, DragState::None) {
        let state = app.drag.clone();
        let pt = pointer;
        match state {
            DragState::Scrub { .. } => {
                app.drag = DragState::None;
                app.queue_preview(15);
            }
            DragState::Marquee { lane, start, current, moved } => {
                if moved {
                    let mr = Rect::from_two_pos(start, current);
                    match lane {
                        TimelineLane::Video => {
                            let ids: BTreeSet<u64> = video_hits
                                .iter()
                                .filter(|(_, r)| r.intersects(mr))
                                .map(|(i, _)| project.video_clips[*i].id)
                                .collect();
                            app.selection = if ids.is_empty() { Selection::None } else { Selection::Video(ids) };
                            app.selection_anchor = None;
                        }
                        TimelineLane::Audio(_) => {
                            let ids: BTreeSet<u64> = audio_hits
                                .iter()
                                .filter(|(_, r)| r.intersects(mr))
                                .map(|(i, _)| project.audio_clips[*i].id)
                                .collect();
                            app.selection = if ids.is_empty() { Selection::None } else { Selection::Audio(ids) };
                            app.selection_anchor = None;
                        }
                        TimelineLane::Subtitle => {}
                    }
                    app.drag = DragState::None;
                } else {
                    if let Some(pt) = pt {
                        if rect.contains(pt) {
                            app.selection = Selection::None;
                            app.selection_anchor = None;
                            if app.playing {
                                app.stop_playback();
                            }
                            let raw = t_at(rect, pps, pt.x);
                            let t = crate::app::snap_time(&project, raw, app.snap, None, 8.0 / pps as f64);
                            app.set_playhead_live(t);
                        }
                    }
                    app.drag = DragState::None;
                    app.queue_preview(15);
                }
            }
            DragState::VideoMove { clip_id, moved, .. } => {
                if moved {
                    if let Some(pt) = pt {
                        let drop_t = t_at(rect, pps, pt.x);
                        let mut centers: Vec<(u64, f64)> = Vec::new();
                        for (i, c) in project.video_clips.iter().enumerate() {
                            if c.id != clip_id {
                                centers.push((c.id, layout.starts[i] + layout.natural[i] * 0.5));
                            }
                        }
                        let target = centers.iter().filter(|(_, center)| *center < drop_t).count();
                        if let Some(from_idx) = app.project.video_index(clip_id) {
                            if target != from_idx {
                                app.commit_drag_undo();
                                let c = app.project.video_clips.remove(from_idx);
                                let insert_at = target.min(app.project.video_clips.len());
                                app.project.video_clips.insert(insert_at, c);
                                app.project.clamp_transitions();
                                app.finish_drag();
                            } else {
                                app.drag = DragState::None;
                                app.drag_snapshot = None;
                                app.drag_tooltip = None;
                            }
                        } else {
                            app.drag = DragState::None;
                            app.drag_snapshot = None;
                        }
                    } else {
                        app.drag = DragState::None;
                        app.drag_snapshot = None;
                    }
                } else {
                    app.drag = DragState::None;
                    app.drag_snapshot = None;
                }
                app.drag_tooltip = None;
            }
            DragState::VideoTrim { moved, .. }
            | DragState::AudioMove { moved, .. }
            | DragState::AudioTrim { moved, .. }
            | DragState::SubtitleMove { moved, .. }
            | DragState::SubtitleTrim { moved, .. } => {
                if moved {
                    app.finish_drag();
                } else {
                    app.drag = DragState::None;
                    app.drag_snapshot = None;
                    app.drag_tooltip = None;
                }
            }
            DragState::None => {}
        }
    }

    // ---------------- Drag tooltip ----------------
    if !matches!(app.drag, DragState::None) && !matches!(app.drag, DragState::Scrub { .. }) && !matches!(app.drag, DragState::Marquee { .. }) {
        if let (Some(text), Some(pt)) = (&app.drag_tooltip, pointer) {
            let font = theme::bold(11.5);
            let g = ui.fonts(|f| f.layout_no_wrap(text.clone(), font, theme::TEXT));
            let r = Rect::from_min_size(Pos2::new(pt.x + 14.0, pt.y - 40.0), g.size() + Vec2::new(18.0, 9.0));
            let tp = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("tl_tooltip")));
            tp.rect_filled(r, Rounding::same(7.0), Color32::from_rgba_unmultiplied(10, 16, 24, 242));
            tp.rect_stroke(r, Rounding::same(7.0), Stroke::new(1.0, theme::PRIMARY.gamma_multiply(0.65)));
            tp.galley(r.center() - g.size() * 0.5, g, theme::TEXT);
        }
    }

    // ---------------- Double-click subtitle clip to edit text inline ----------------
    if response.double_clicked() && !pointer_in_inline {
        if let Some(pt) = pointer.or_else(|| response.interact_pointer_pos()) {
            if let Some((si, _)) = sub_hits.iter().rev().find(|(_, r)| r.contains(pt)).copied() {
                if let Some(cid) = project.subtitles.get(si).map(|c| c.id) {
                    if app.project.subtitles.iter().any(|c| c.id == cid) {
                        if app.playing {
                            app.stop_playback();
                        }
                        app.selection = Selection::Subtitles(BTreeSet::from([cid]));
                        app.selection_anchor = Some(cid);
                        app.focus_subtitle = false;
                        app.drag = DragState::None;
                        app.drag_snapshot = None;
                        app.drag_tooltip = None;
                        if project.subtitles.get(si).map(|c| c.text.as_str()) == Some("输入字幕文字") {
                            let tag = format!("sub_inline_clear:{cid}");
                            app.mutate(&tag, false, move |p| {
                                if let Some(c) = p.subtitles.iter_mut().find(|c| c.id == cid) {
                                    c.text.clear();
                                }
                            });
                        }
                        app.subtitle_inline_edit = Some(cid);
                        app.subtitle_inline_focus = true;
                        ui.ctx().memory_mut(|m| {
                            if let Some(fid) = m.focused() {
                                m.surrender_focus(fid);
                            }
                        });
                        ui.ctx().request_repaint();
                    }
                }
            }
        }
    }

    // ---------------- Inline subtitle text editor ----------------
    if let Some(cid) = app.subtitle_inline_edit {
        if let Some((si, cr)) = sub_hits
            .iter()
            .rev()
            .find(|(idx, _)| project.subtitles.get(*idx).map(|c| c.id) == Some(cid))
            .copied()
        {
            let er = Rect::from_min_size(
                Pos2::new(cr.left() + 3.0, cr.top() + 3.0),
                Vec2::new((cr.width() - 6.0).max(180.0), (cr.height() - 6.0).max(22.0)),
            );
            let ep = ui.painter();
            ep.rect_filled(er.translate(Vec2::new(0.0, 2.0)), Rounding::same(6.0), Color32::from_black_alpha(90));
            ep.rect_filled(er, Rounding::same(6.0), Color32::from_rgb(12, 16, 24));
            ep.rect_stroke(er, Rounding::same(6.0), Stroke::new(1.2, theme::PRIMARY));
            let mut text = project.subtitles.get(si).map(|c| c.text.clone()).unwrap_or_default();
            let editor_id = egui::Id::new(("subtitle_inline_editor", cid));
            let resp = ui.put(
                er.shrink2(Vec2::new(4.0, 2.0)),
                egui::TextEdit::singleline(&mut text)
                    .id(editor_id)
                    .font(theme::regular(11.5))
                    .text_color(Color32::from_rgb(255, 224, 160))
                    .frame(false)
                    .margin(egui::Margin::symmetric(3.0, 2.0))
                    .vertical_align(Align::Center)
                    .desired_width(er.width()),
            );
            if app.subtitle_inline_focus {
                resp.request_focus();
                app.subtitle_inline_focus = false;
            }
            if resp.changed() {
                let tag = format!("sub_inline_text:{cid}");
                let t = text.clone();
                app.mutate(&tag, false, move |p| {
                    if let Some(c) = p.subtitles.iter_mut().find(|c| c.id == cid) {
                        c.text = t;
                    }
                });
            }
            let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            if escape || enter || (resp.lost_focus() && !app.subtitle_inline_focus) {
                app.subtitle_inline_edit = None;
                app.subtitle_inline_focus = false;
                if ui.ctx().memory(|m| m.focused()) == Some(editor_id) {
                    ui.ctx().memory_mut(|m| m.surrender_focus(editor_id));
                }
            }
        } else {
            app.subtitle_inline_edit = None;
            app.subtitle_inline_focus = false;
        }
    }
}
