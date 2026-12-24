use crate::app::App;
use crate::interfaces::theme::{self, BtnKind};
use eframe::egui::{self, Align, Color32, Context, Layout, Pos2, Rect, Rounding, Sense, Stroke, Vec2};

pub fn show(ctx: &Context, app: &mut App) {
    egui::TopBottomPanel::top("top_bar")
        .exact_height(56.0)
        .frame(egui::Frame::none().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(18.0, 0.0)))
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                // Logo
                let (logo_rect, _) = ui.allocate_exact_size(Vec2::new(32.0, 32.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(logo_rect, Rounding::same(9.0), theme::PRIMARY_DARK);
                p.rect_filled(logo_rect.shrink(1.0), Rounding::same(8.0), Color32::from_rgb(30, 100, 170));
                let c = logo_rect.center();
                p.circle_filled(c, 10.0, Color32::from_rgb(10, 16, 24));
                let tri = vec![
                    Pos2::new(c.x - 3.5, c.y - 5.5),
                    Pos2::new(c.x + 6.0, c.y),
                    Pos2::new(c.x - 3.5, c.y + 5.5),
                ];
                p.add(egui::Shape::convex_polygon(tri, Color32::from_rgb(235, 245, 255), Stroke::NONE));
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.add_space(1.0);
                    ui.label(theme::rich("Feeling Cut", 16.5, theme::TEXT, true));
                    ui.label(theme::rich("视频剪辑", 10.5, theme::SUBTEXT, false));
                });
                ui.add_space(10.0);
                // File actions
                if theme::button(ui, "新建", BtnKind::Ghost, true).on_hover_text("新建工程  Ctrl+N").clicked() {
                    app.request_new_project();
                }
                if theme::button(ui, "打开", BtnKind::Ghost, true).on_hover_text("打开工程  Ctrl+O").clicked() {
                    app.request_open_project();
                }
                let save_label = if app.dirty { "保存 •" } else { "保存" };
                if theme::button(ui, save_label, BtnKind::Ghost, true).on_hover_text("保存工程  Ctrl+S").clicked() {
                    app.request_save(None);
                }
                vsep(ui);
                let can_undo = !app.undo.is_empty();
                let can_redo = !app.redo.is_empty();
                if theme::button(ui, "撤销", BtnKind::Ghost, can_undo).on_hover_text("撤销  Ctrl+Z").clicked() {
                    app.undo();
                }
                if theme::button(ui, "重做", BtnKind::Ghost, can_redo).on_hover_text("重做  Ctrl+Y").clicked() {
                    app.redo();
                }
                vsep(ui);
                let dirty_mark = if app.dirty { "  •" } else { "" };
                let title = format!("{}{}", theme::truncated(&app.project.name, 18), dirty_mark);
                ui.label(theme::rich(title, 13.0, theme::SUBTEXT, false));

                // Right side
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if app.export_handle.is_some() {
                        if theme::button(ui, "取消导出", BtnKind::DangerGhost, true).clicked() {
                            app.cancel_export();
                        }
                        export_progress(ui, app);
                    } else {
                        let can_export = !app.project.video_clips.is_empty();
                        if theme::button_sized(ui, "导出视频", BtnKind::Primary, can_export, 106.0, 34.0)
                            .on_hover_text(if can_export { "导出 MP4 视频（H.264 / AAC）" } else { "画面轨为空，无法导出" })
                            .clicked()
                        {
                            app.start_export_dialog(ctx);
                        }
                        ui.add_space(4.0);
                    }
                    // ffmpeg status
                    let ready = app.ffmpeg.is_some();
                    let (label, fill, fg) = if ready {
                        ("ffmpeg 就绪".to_string(), Color32::from_rgb(16, 42, 32), theme::SUCCESS)
                    } else {
                        ("未找到 ffmpeg · 点击指定".to_string(), theme::DANGER_SOFT, Color32::from_rgb(255, 150, 150))
                    };
                    let resp = status_chip(ui, &label, fill, fg);
                    let resp = if let Some(ff) = &app.ffmpeg {
                        resp.on_hover_text(format!("ffmpeg：{}", ff.ffmpeg.display()))
                    } else {
                        resp.on_hover_text("点击选择 ffmpeg 的 bin 目录")
                    };
                    if resp.clicked() {
                        app.pick_ffmpeg_dir();
                    }
                    if app.tts_handle.is_some() {
                        tts_progress(ui, app);
                    }
                });
            });
            let rect = ui.max_rect();
            ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, theme::BORDER_SOFT));
        });
}

fn vsep(ui: &mut egui::Ui) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::ZERO, theme::BORDER);
    ui.add_space(4.0);
}

fn export_progress(ui: &mut egui::Ui, app: &App) {
    let w = 190.0;
    let h = 30.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(8.0), theme::CARD);
    p.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0, theme::BORDER));
    let pct = app.export_pct.clamp(0.0, 100.0);
    let fill = Rect::from_min_size(rect.min + Vec2::new(2.0, 2.0), Vec2::new(((w - 4.0) * pct / 100.0).max(0.0), h - 4.0));
    if fill.width() > 2.0 {
        p.rect_filled(fill, Rounding::same(6.0), theme::PRIMARY_DARK);
    }
    let label = format!("正在导出 {:.0}%", pct);
    p.text(rect.center(), egui::Align2::CENTER_CENTER, label, theme::bold(12.5), theme::TEXT);
    resp.on_hover_text(format!("输出：{}", app.export_name));
}

fn tts_progress(ui: &mut egui::Ui, app: &App) {
    let Some((done, total, text)) = &app.tts_progress else { return };
    let w = 190.0;
    let h = 30.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    let pct = (*done as f32 / (*total).max(1) as f32).clamp(0.0, 1.0);
    p.rect_filled(rect, Rounding::same(8.0), theme::CARD);
    p.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0, theme::BORDER));
    let fill = Rect::from_min_size(rect.min + Vec2::new(2.0, 2.0), Vec2::new((w - 4.0) * pct, h - 4.0));
    if fill.width() > 2.0 {
        p.rect_filled(fill, Rounding::same(6.0), theme::PRIMARY_DARK);
    }
    let label = format!("台词配音 {done}/{total} · {:.0}%", pct * 100.0);
    p.text(rect.center(), egui::Align2::CENTER_CENTER, label, theme::bold(12.5), theme::TEXT);
    resp.on_hover_text(text.clone());
}

pub fn status_chip(ui: &mut egui::Ui, text: &str, fill: Color32, fg: Color32) -> egui::Response {
    let font = theme::bold(12.0);
    let tw = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font.clone(), fg).size().x);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(tw + 30.0, 28.0), Sense::click());
    let rounding = Rounding::same(14.0);
    ui.painter().rect_filled(rect, rounding, fill);
    ui.painter().circle_filled(Pos2::new(rect.left() + 13.0, rect.center().y), 3.5, fg);
    ui.painter().text(Pos2::new(rect.left() + 22.0, rect.center().y), egui::Align2::LEFT_CENTER, text, font, fg);
    if resp.hovered() {
        ui.painter().rect_stroke(rect, rounding, Stroke::new(1.0, fg.gamma_multiply(0.55)));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}
