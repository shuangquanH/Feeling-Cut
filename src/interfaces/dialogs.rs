use crate::app::{App, ConfirmAction, Modal};
use crate::interfaces::theme::{self, BtnKind};
use eframe::egui::{self, Align, Align2, Area, Color32, Context, Id, Layout, Order, Pos2, Rounding, Sense, Stroke, Vec2};

pub fn show(ctx: &Context, app: &mut App) {
    let toast = app.toast.clone();
    let modal = app.modal.clone();

    if let Some(m) = modal {
        draw_modal(ctx, app, m);
    }

    if let Some((msg, _)) = toast {
        Area::new(Id::new("app_toast"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 70.0))
            .interactable(false)
            .show(ctx, |ui| {
                let font = theme::regular(12.5);
                let galley = ui.fonts(|f| f.layout_no_wrap(msg.clone(), font.clone(), theme::TEXT));
                let size = galley.size() + Vec2::new(28.0, 18.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                ui.painter().rect_filled(rect.translate(Vec2::new(0.0, 4.0)), Rounding::same(18.0), Color32::from_black_alpha(80));
                ui.painter().rect_filled(rect, Rounding::same(18.0), Color32::from_rgb(32, 40, 52));
                ui.painter().rect_stroke(rect, Rounding::same(18.0), Stroke::new(1.0, Color32::from_rgb(64, 78, 98)));
                ui.painter().galley(rect.center() - galley.size() * 0.5, galley, theme::TEXT);
            });
    }
}

fn draw_modal(ctx: &Context, app: &mut App, modal: Modal) {
    let screen = ctx.screen_rect();
    let mut backdrop_clicked = false;
    Area::new(Id::new("modal_backdrop"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter().rect_filled(rect, Rounding::ZERO, Color32::from_black_alpha(170));
            backdrop_clicked = resp.clicked();
        });
    if backdrop_clicked && matches!(&modal, Modal::ExportSuccess { .. } | Modal::Info { .. }) {
        app.modal = None;
    }

    let (title, width) = match &modal {
        Modal::Info { title, .. } => (title.clone(), 460.0),
        Modal::ExportSuccess { .. } => ("导出完成".to_string(), 480.0),
        Modal::Confirm { action } => (
            match action {
                ConfirmAction::Exit => "退出程序？",
                ConfirmAction::NewProject => "新建工程？",
                ConfirmAction::OpenProject => "打开其他工程？",
            }
            .to_string(),
            440.0,
        ),
    };

    egui::Window::new("modal_window")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .order(Order::Foreground)
        .frame(
            egui::Frame::none()
                .fill(theme::CARD)
                .stroke(Stroke::new(1.0, Color32::from_rgb(52, 60, 74)))
                .rounding(Rounding::same(14.0))
                .inner_margin(egui::Margin::same(22.0))
                .shadow(egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 10.0),
                    blur: 34.0,
                    spread: 0.0,
                    color: Color32::from_black_alpha(150),
                }),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.label(theme::rich(title, 17.0, theme::TEXT, true));
            ui.add_space(10.0);
            match modal {
                Modal::Info { text, .. } => {
                    if esc || enter {
                        app.modal = None;
                    }
                    ui.add(egui::Label::new(theme::rich(text, 13.0, theme::SUBTEXT, false)).wrap());
                    ui.add_space(18.0);
                    ui.allocate_ui_with_layout(Vec2::new(width, 36.0), Layout::right_to_left(Align::Center), |ui| {
                        if theme::button_sized(ui, "确定", BtnKind::Primary, true, 92.0, 34.0).clicked() {
                            app.modal = None;
                        }
                    });
                }
                Modal::ExportSuccess { path } => {
                    if esc || enter {
                        app.modal = None;
                    }
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::hover());
                        let c = r.center();
                        ui.painter().circle_filled(c, 13.0, Color32::from_rgb(18, 52, 38));
                        ui.painter().line_segment([Pos2::new(c.x - 6.0, c.y), Pos2::new(c.x - 1.5, c.y + 4.5)], Stroke::new(2.2, theme::SUCCESS));
                        ui.painter().line_segment([Pos2::new(c.x - 1.5, c.y + 4.5), Pos2::new(c.x + 6.5, c.y - 4.5)], Stroke::new(2.2, theme::SUCCESS));
                        ui.label(theme::rich("视频已成功导出", 13.5, theme::TEXT, true));
                    });
                    ui.add_space(6.0);
                    let path_str = path.to_string_lossy().to_string();
                    egui::Frame::none()
                        .fill(theme::INPUT)
                        .stroke(Stroke::new(1.0, theme::BORDER_SOFT))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(egui::Margin::same(10.0))
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(theme::rich(path_str, 12.0, theme::SUBTEXT, false)).wrap());
                        });
                    ui.add_space(6.0);
                    ui.label(theme::rich("MP4 · H.264 / AAC · faststart", 11.5, theme::MUTED, false));
                    ui.add_space(16.0);
                    let mut open_folder = false;
                    let mut close = false;
                    ui.allocate_ui_with_layout(Vec2::new(width, 36.0), Layout::right_to_left(Align::Center), |ui| {
                        if theme::button_sized(ui, "打开所在文件夹", BtnKind::Primary, true, 128.0, 34.0).clicked() {
                            open_folder = true;
                        }
                        if theme::button_sized(ui, "关闭", BtnKind::Secondary, true, 76.0, 34.0).clicked() {
                            close = true;
                        }
                    });
                    if open_folder {
                        app.modal = None;
                        let p = path.clone();
                        std::thread::spawn(move || App::open_folder_for(&p));
                    } else if close {
                        app.modal = None;
                    }
                }
                Modal::Confirm { action } => {
                    if esc {
                        app.modal = None;
                    }
                    let mut lines: Vec<String> = Vec::new();
                    if app.dirty {
                        lines.push("当前工程有未保存的修改。".to_string());
                    }
                    if app.export_handle.is_some() {
                        lines.push("当前正在导出视频，继续操作会取消导出。".to_string());
                    }
                    if app.playing {
                        lines.push("播放将停止。".to_string());
                    }
                    lines.push("是否先保存当前工程？".to_string());
                    ui.add(egui::Label::new(theme::rich(lines.join("\n"), 13.0, theme::SUBTEXT, false)).wrap());
                    ui.add_space(18.0);
                    ui.allocate_ui_with_layout(Vec2::new(width, 36.0), Layout::right_to_left(Align::Center), |ui| {
                        if theme::button_sized(ui, "保存", BtnKind::Primary, app.dirty, 90.0, 34.0).clicked() {
                            app.modal = None;
                            app.request_save(Some(action));
                        }
                        if theme::button_sized(ui, "不保存", BtnKind::Secondary, true, 86.0, 34.0).clicked() {
                            app.modal = None;
                            app.execute_confirm_action(action, ctx);
                        }
                        if theme::button_sized(ui, "取消", BtnKind::Ghost, true, 72.0, 34.0).clicked() {
                            app.modal = None;
                        }
                    });
                }
            }
        });
}
