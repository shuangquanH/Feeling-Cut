use crate::app::{App, Selection};
use crate::crop;
use crate::interfaces::theme::{self, BtnKind};
use crate::model::*;
use crate::util::{fmt_fps, fmt_time};
use eframe::egui::{self, Align, Color32, CursorIcon, Layout, Rect, Rounding, ScrollArea, Sense, Stroke, Ui, Vec2};
use std::collections::BTreeSet;

pub fn show(ui: &mut Ui, app: &mut App) {
    let sel_now = app.selection.clone();
    let selection_changed = app.inspector_sel.as_ref() != Some(&sel_now);
    if selection_changed && !matches!(sel_now, Selection::Subtitles(_)) {
        app.focus_subtitle = false;
    }
    app.inspector_sel = Some(sel_now);
    let mut area = ScrollArea::vertical().id_salt("inspector_scroll").auto_shrink([false, false]);
    if selection_changed {
        area = area.vertical_scroll_offset(0.0);
    }
    area.show(ui, |ui| {
        match app.selection.clone() {
            Selection::None => project_panel(ui, app),
            Selection::Video(ids) => {
                if ids.len() == 1 {
                    video_clip_panel(ui, app, *ids.iter().next().unwrap());
                } else {
                    video_multi_panel(ui, app, &ids);
                }
            }
            Selection::Audio(ids) => {
                if ids.len() == 1 {
                    audio_clip_panel(ui, app, *ids.iter().next().unwrap());
                } else {
                    audio_multi_panel(ui, app, &ids);
                }
            }
            Selection::Subtitles(ids) => {
                if ids.len() == 1 {
                    subtitle_panel(ui, app, *ids.iter().next().unwrap());
                } else {
                    subtitle_multi_panel(ui, app, &ids);
                }
            }
            Selection::Transition(left_id) => transition_panel(ui, app, left_id),
        }
        ui.add_space(20.0);
    });
    let _ = &app.inspector_sel;
}

fn header(ui: &mut Ui, tag: &str, tag_fill: Color32, tag_fg: Color32, title: &str) {
    ui.horizontal(|ui| {
        theme::pill(ui, tag, tag_fill, tag_fg);
    });
    ui.add_space(4.0);
    ui.add(egui::Label::new(theme::rich(title, 15.5, theme::TEXT, true)).wrap());
}

fn info_line(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(theme::rich(text, 11.5, theme::SUBTEXT, false)).wrap());
}

fn slider_row(ui: &mut Ui, label: &str, value_text: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, enabled: bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(theme::rich(label, 12.5, theme::TEXT, false));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(theme::rich(value_text, 12.5, theme::PRIMARY, true));
        });
    });
    ui.add_enabled_ui(enabled, |ui| {
        // Slider width comes from spacing.slider_width; stretch it to the full parameter column width.
        ui.spacing_mut().slider_width = ui.available_width().max(40.0);
        let resp = ui.add(egui::Slider::new(value, range).show_value(false).trailing_fill(true));
        if resp.changed() {
            changed = true;
        }
    });
    changed
}

fn speed_controls(ui: &mut Ui, app: &mut App, current: f32, max_speed: f32, enabled: bool) -> bool {
    let max_s = max_speed.max(MIN_SPEED);
    let mut val = current.clamp(MIN_SPEED, max_s);
    let txt = format!("{:.2}x", current);
    let changed = slider_row(ui, "速度", &txt, &mut val, MIN_SPEED..=max_s, enabled);
    if changed {
        app.apply_speed_to_selection(val);
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for s in [0.5f32, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0] {
            if s > max_s + 1e-3 {
                continue;
            }
            let selected = (current - s).abs() < 0.02;
            if theme::button_sized(ui, &format!("{s}x"), BtnKind::Chip(selected), enabled, 0.0, 26.0).clicked() {
                app.apply_speed_to_selection(s);
            }
        }
    });
    ui.add_space(2.0);
    ui.label(theme::rich("变速保持音调不变，同轨后续片段自动前移或后移", 11.0, theme::MUTED, false));
    changed
}

fn volume_controls(ui: &mut Ui, app: &mut App, clip_id: u64, is_video: bool, volume: f32) -> bool {
    let tag = format!("vol_{}_{}", if is_video { "v" } else { "a" }, clip_id);
    let mut v = volume.clamp(0.0, 2.0);
    let pct = format!("{:.0}%", v * 100.0);
    let changed = slider_row(ui, "音量", &pct, &mut v, 0.0..=2.0, true);
    if changed {
        let tag2 = tag.clone();
        app.mutate(&tag2, false, move |p| {
            if is_video {
                if let Some(c) = p.video_clips.iter_mut().find(|c| c.id == clip_id) {
                    c.volume = v;
                }
            } else if let Some(c) = p.audio_clips.iter_mut().find(|c| c.id == clip_id) {
                c.volume = v;
            }
        });
    }
    ui.horizontal(|ui| {
        if theme::button_sized(ui, "静音", BtnKind::Chip((volume).abs() < 0.001), true, 0.0, 26.0).clicked() {
            let tag2 = tag.clone();
            app.mutate(&tag2, true, move |p| {
                if is_video {
                    if let Some(c) = p.video_clips.iter_mut().find(|c| c.id == clip_id) {
                        c.volume = 0.0;
                    }
                } else if let Some(c) = p.audio_clips.iter_mut().find(|c| c.id == clip_id) {
                    c.volume = 0.0;
                }
            });
        }
        if theme::button_sized(ui, "100%", BtnKind::Chip((volume - 1.0).abs() < 0.005), true, 0.0, 26.0).clicked() {
            app.mutate(&tag, true, move |p| {
                if is_video {
                    if let Some(c) = p.video_clips.iter_mut().find(|c| c.id == clip_id) {
                        c.volume = 1.0;
                    }
                } else if let Some(c) = p.audio_clips.iter_mut().find(|c| c.id == clip_id) {
                    c.volume = 1.0;
                }
            });
        }
    });
    changed
}

// ---------------- Project panel ----------------

fn project_panel(ui: &mut Ui, app: &mut App) {
    header(ui, "工程", theme::PRIMARY_SOFT, Color32::from_rgb(190, 225, 255), "工程与画布设置");
    ui.add_space(6.0);

    theme::section_title(ui, "工程名称");
    let mut name = app.project.name.clone();
    let resp = ui.add(
        egui::TextEdit::singleline(&mut name)
            .desired_width(f32::INFINITY)
            .font(theme::regular(13.5))
            .hint_text("输入工程名称"),
    );
    if resp.changed() {
        let n = name.clone();
        app.mutate("project_name", false, move |p| p.name = n);
    }
    ui.add_space(2.0);
    ui.label(theme::rich("文件名将用于工程与导出视频的默认名称", 11.0, theme::MUTED, false));

    theme::hsep(ui);
    theme::section_title(ui, "画布比例");
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for (label, w, h) in CANVAS_PRESETS {
            let selected = app.project.canvas_w == w && app.project.canvas_h == h;
            if theme::button_sized(ui, label, BtnKind::Chip(selected), true, 0.0, 28.0)
                .on_hover_text(format!("{w} × {h}"))
                .clicked()
            {
                app.mutate("canvas_preset", true, |p| p.set_canvas_preset(w, h));
            }
        }
    });
    ui.add_space(6.0);
    ui.label(theme::rich(format!("当前画布  {} × {} px", app.project.canvas_w, app.project.canvas_h), 12.0, theme::TEXT, false));
    ui.add_space(2.0);
    ui.label(theme::rich("画布分辨率由所选比例计算，不可手动输入；最长边不超过 1920，宽高取偶数", 11.0, theme::MUTED, false));

    theme::hsep(ui);
    theme::section_title(ui, "帧率");
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for f in FPS_PRESETS {
            let selected = (app.project.fps - f).abs() < 0.01;
            if theme::button_sized(ui, &format!("{} fps", fmt_fps(f)), BtnKind::Chip(selected), true, 0.0, 28.0).clicked() {
                app.set_fps(f);
            }
        }
    });
    ui.add_space(2.0);
    ui.label(theme::rich("导出帧率与时间线逐帧步进均使用该帧率", 11.0, theme::MUTED, false));

    theme::hsep(ui);
    let total = app.project.total_duration();
    let layout = app.project.video_layout();
    theme::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::rich("工程概览", 12.5, theme::TEXT, true));
        ui.add_space(4.0);
        ui.label(theme::rich(format!("总时长   {}", fmt_time(total)), 12.0, theme::SUBTEXT, false));
        ui.label(theme::rich(format!("画面轨   {} 个片段", app.project.video_clips.len()), 12.0, theme::SUBTEXT, false));
        ui.label(theme::rich(format!("音频轨   {} 条 / {} 个片段", app.project.audio_track_count(), app.project.audio_clips.len()), 12.0, theme::SUBTEXT, false));
        ui.label(theme::rich(format!("字  幕   {} 条", app.project.subtitles.len()), 12.0, theme::SUBTEXT, false));
        let _ = layout;
    });

    theme::hsep(ui);
    tts_panel(ui, app);

    theme::hsep(ui);
    subtitle_style_ui(ui, app);

    theme::hsep(ui);
    theme::section_title(ui, "快捷键");
    ui.add_space(4.0);
    let tips = [
        ("空格", "播放 / 暂停"),
        ("← / →", "上一帧 / 下一帧"),
        ("Ctrl + B", "在播放头处分割片段"),
        ("Ctrl + D", "复制所选片段"),
        ("Delete", "删除所选内容"),
        ("Enter", "裁剪选中的画面片段"),
        ("Ctrl + 滚轮", "缩放时间线"),
        ("Ctrl + Z / Y", "撤销 / 重做"),
        ("Ctrl + S", "保存工程"),
        ("Ctrl + E", "导出视频"),
    ];
    egui::Grid::new("shortcut_grid").num_columns(2).spacing(Vec2::new(10.0, 5.0)).show(ui, |ui| {
        for (k, v) in tips {
            ui.label(theme::rich(k, 11.5, theme::PRIMARY, true));
            ui.label(theme::rich(v, 11.5, theme::SUBTEXT, false));
            ui.end_row();
        }
    });
}

// ---------------- Spark-TTS dialogue panel ----------------

fn tts_panel(ui: &mut Ui, app: &mut App) {
    use crate::tts::{self, TtsParams};

    theme::section_title(ui, "台词配音 · Spark-TTS");
    ui.add_space(4.0);
    let count = app
        .project
        .subtitles
        .iter()
        .filter(|c| !crate::util::single_line(&c.text).trim().is_empty())
        .count();
    let running = app.tts_handle.is_some();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        if running {
            if theme::button_sized(ui, "取消生成", BtnKind::DangerGhost, true, 0.0, 30.0).clicked() {
                app.cancel_tts_generation();
            }
        } else if theme::button_sized(ui, "一键生成台词音频", BtnKind::Primary, count > 0, 0.0, 30.0).clicked() {
            app.start_tts_generation();
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        if !running && theme::button_sized(ui, "恢复默认", BtnKind::Ghost, true, 0.0, 30.0).clicked() {
            app.settings.tts = TtsParams::default();
            app.settings.save();
        }
        if theme::button_sized(ui, "卸载模型", BtnKind::Ghost, true, 0.0, 30.0)
            .on_hover_text("释放 Spark-TTS 模型占用的内存；生成中点击会终止生成并卸载")
            .clicked()
        {
            app.unload_tts_model();
        }
    });
    if let Some((done, total, text)) = &app.tts_progress {
        let total = (*total).max(1);
        let pct = (*done as f32 / total as f32).clamp(0.0, 1.0);
        ui.add_space(4.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 7.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, Rounding::same(3.5), theme::CARD);
        if pct > 0.0 {
            p.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width() * pct, rect.height())),
                Rounding::same(3.5),
                theme::PRIMARY,
            );
        }
        let _ = resp.on_hover_text(format!("已生成 {done} / {total} 句台词音频"));
        ui.add_space(3.0);
        ui.label(theme::rich(format!("{done}/{total} · {:.0}%  {text}", pct * 100.0), 11.0, theme::PRIMARY, true));
    }
    ui.add_space(2.0);
    ui.label(theme::rich(
        format!("读取 {count} 条字幕台词，逐句生成 WAV 并加入素材库与「台词配音」轨"),
        11.0,
        theme::MUTED,
        false,
    ));

    let open = app.tts_params_open;
    ui.horizontal(|ui| {
        let title = if open { "▾ 声线参数" } else { "▸ 声线参数" };
        if theme::button_sized(ui, title, BtnKind::Ghost, true, 0.0, 24.0).clicked() {
            app.tts_params_open = !open;
        }
        if !open {
            ui.label(theme::rich(
                format!("{} / {} / {}", app.settings.tts.gender, app.settings.tts.age, app.settings.tts.speed),
                10.5,
                theme::MUTED,
                false,
            ));
        }
    });
    if !open {
        return;
    }
    theme::hsep(ui);
    let mut p = app.settings.tts.clone();
    let mut changed = false;

    let combo_row = |ui: &mut Ui, label: &str, value: &mut String, choices: &[&str], changed: &mut bool| {
        ui.horizontal(|ui| {
            ui.label(theme::rich(label, 12.0, theme::TEXT, false));
            let before = value.clone();
            egui::ComboBox::from_id_salt(label)
                .selected_text(value.as_str())
                .show_ui(ui, |ui| {
                    for c in choices {
                        ui.selectable_value(value, (*c).to_string(), *c);
                    }
                });
            if *value != before {
                *changed = true;
            }
        });
    };
    combo_row(ui, "性别", &mut p.gender, &tts::GENDERS, &mut changed);
    combo_row(ui, "年龄", &mut p.age, &tts::AGES, &mut changed);
    combo_row(ui, "音高", &mut p.pitch, &tts::LEVELS, &mut changed);
    combo_row(ui, "语速", &mut p.speed, &tts::LEVELS, &mut changed);

    let mut temp = p.temperature as f32;
    if slider_row(ui, "温度", &format!("{:.2}", temp), &mut temp, 0.0..=1.5, true) {
        p.temperature = temp as f64;
        changed = true;
    }
    let mut top_p = p.top_p as f32;
    if slider_row(ui, "Top P", &format!("{:.2}", top_p), &mut top_p, 0.0..=1.0, true) {
        p.top_p = top_p as f64;
        changed = true;
    }

    let int_row = |ui: &mut Ui, label: &str, value: &mut i64, range: std::ops::RangeInclusive<i64>, changed: &mut bool| {
        ui.horizontal(|ui| {
            ui.label(theme::rich(label, 12.0, theme::TEXT, false));
            let before = *value;
            ui.add(egui::DragValue::new(value).range(range).speed(1.0));
            if *value != before {
                *changed = true;
            }
        });
    };
    int_row(ui, "Top K", &mut p.top_k, 0..=200, &mut changed);
    int_row(ui, "最大 Token", &mut p.max_new_tokens, 128..=6000, &mut changed);
    ui.horizontal(|ui| {
        ui.label(theme::rich("随机种子", 12.0, theme::TEXT, false));
        let before = p.seed;
        ui.add(egui::DragValue::new(&mut p.seed).range(0..=u64::MAX).speed(1));
        if p.seed != before {
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        let before = (p.do_sample, p.unload_model);
        ui.checkbox(&mut p.do_sample, "随机采样");
        ui.checkbox(&mut p.unload_model, "每句卸载模型");
        if (p.do_sample, p.unload_model) != before {
            changed = true;
        }
    });
    ui.label(theme::rich("关闭「每句卸载模型」可在批量生成时复用已加载模型，速度更快", 11.0, theme::MUTED, false));

    if changed {
        app.settings.tts = p;
        app.settings.save();
    }
}

// ---------------- Video clip panel ----------------

fn video_clip_panel(ui: &mut Ui, app: &mut App, clip_id: u64) {
    let Some(idx) = app.project.video_index(clip_id) else {
        app.selection = Selection::None;
        return;
    };
    let clip = app.project.video_clips[idx].clone();
    let Some(asset) = app.project.asset(clip.asset_id).cloned() else { return };
    let is_video = asset.kind == MediaKind::Video;
    let is_image = asset.kind == MediaKind::Image;
    let editing_crop = app.crop_edit == Some(clip_id);

    header(
        ui,
        if is_video { "画面片段 · 视频" } else { "画面片段 · 图片" },
        if is_video { Color32::from_rgb(20, 44, 74) } else { Color32::from_rgb(42, 36, 84) },
        if is_video { Color32::from_rgb(160, 210, 255) } else { Color32::from_rgb(200, 194, 255) },
        &asset.name,
    );
    info_line(ui, &crate::media::describe_asset(&asset));
    ui.add_space(4.0);

    theme::hsep(ui);
    if editing_crop {
        egui::Frame::none()
            .fill(theme::PRIMARY_SOFT)
            .stroke(Stroke::new(1.0, theme::PRIMARY.gamma_multiply(0.7)))
            .rounding(Rounding::same(9.0))
            .inner_margin(egui::Margin::same(10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(theme::rich("正在裁剪画面", 12.5, Color32::from_rgb(200, 232, 255), true));
                ui.add_space(2.0);
                ui.label(theme::rich("裁剪框选的是源素材画面中进入画布的区域：拖边/角调整范围、框内拖动移动选区；不改变画布比例。", 11.5, theme::SUBTEXT, false));
            });
        ui.add_space(6.0);
        if theme::button_sized(ui, "完成裁剪", BtnKind::Primary, true, ui.available_width(), 34.0).clicked() {
            app.exit_crop_edit();
            return;
        }
        ui.add_space(4.0);
    }

    theme::section_title(ui, "速度与时长");
    ui.add_space(4.0);
    if is_video {
        let max_s = app.project.max_speed_for_source(clip.src_in, clip.src_out);
        speed_controls(ui, app, clip.speed, max_s, true);
        let src_len = (clip.src_out - clip.src_in).max(0.0);
        ui.add_space(2.0);
        ui.label(theme::rich(format!("源素材 {:.2}s  →  时间线 {:.2}s", src_len, src_len / clip.speed.max(0.1) as f64), 11.5, theme::SUBTEXT, false));
    } else if is_image {
        let mut dur = clip.image_duration as f32;
        let txt = format!("{:.2}s", dur);
        let range_max = 120.0f32.max(clip.image_duration as f32);
        if slider_row(ui, "图片时长", &txt, &mut dur, MIN_IMAGE_DUR as f32..=range_max, true) {
            let tag = format!("img_dur:{clip_id}");
            let v = (dur as f64).clamp(MIN_IMAGE_DUR, MAX_IMAGE_DUR);
            app.mutate(&tag, false, move |p| {
                if let Some(c) = p.video_clips.iter_mut().find(|c| c.id == clip_id) {
                    c.image_duration = v;
                }
            });
        }
        ui.add_space(2.0);
        ui.label(theme::rich("图片片段不支持速度调节，可拖动滑块或右侧属性调整展示时长", 11.0, theme::MUTED, false));
    }

    theme::hsep(ui);
    theme::section_title(ui, "裁剪");
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for key in CROP_RATIOS {
            let selected = clip.crop_ratio == key;
            if theme::button_sized(ui, key, BtnKind::Chip(selected), true, 0.0, 27.0).clicked() {
                app.set_crop_ratio(key);
            }
        }
    });
    let g = crop::crop_geometry(
        clip.crop,
        asset.width,
        asset.height,
        app.project.canvas_w,
        app.project.canvas_h,
    );
    ui.add_space(4.0);
    ui.label(theme::rich(format!("选区  {} × {} px → 画布画面 {} × {}", g.sw, g.sh, g.pic_w, g.pic_h), 12.0, theme::TEXT, false));
    ui.label(theme::rich(format!("源画面 {} × {} px · 画布固定 {} × {}，选区等比适配、不足处补黑", asset.width, asset.height, g.out_w, g.out_h), 11.0, theme::MUTED, false));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if editing_crop {
            if theme::button_sized(ui, "完成裁剪", BtnKind::Primary, true, 110.0, 32.0).clicked() {
                app.exit_crop_edit();
            }
        } else if theme::button_sized(ui, "调整裁剪框", BtnKind::Primary, true, 110.0, 32.0)
            .on_hover_text("在预览画面中拖拽调整裁剪范围（Enter）")
            .clicked()
        {
            let ctx = ui.ctx().clone();
            app.enter_crop_edit(clip_id, &ctx);
        }
        let has_crop = clip.crop.is_some() || clip.crop_ratio != "自由";
        if theme::button_sized(ui, "重置", BtnKind::Secondary, has_crop, 64.0, 32.0).clicked() {
            app.reset_crop();
        }
        if editing_crop && theme::button_sized(ui, "取消裁剪", BtnKind::Secondary, true, 88.0, 32.0).clicked() {
            app.cancel_crop_edit();
        }
    });

    if is_video {
        theme::hsep(ui);
        theme::section_title(ui, "原声音频");
        ui.add_space(4.0);
        if asset.has_audio {
            volume_controls(ui, app, clip_id, true, clip.volume);
            ui.add_space(6.0);
            let can_strip = asset.exists() && app.ffmpeg.is_some();
            if theme::button_sized(ui, "剥离音频", BtnKind::Secondary, can_strip, 0.0, 30.0)
                .on_hover_text("将源视频的完整音轨提取为独立音频素材并加入素材库")
                .clicked()
            {
                app.extract_audio_from_clip(clip_id);
            }
        } else {
            ui.label(theme::rich("该素材没有音频轨道", 12.0, theme::MUTED, false));
        }
    }

    theme::hsep(ui);
    let can_split_this = app.find_split_target() == Some(idx);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        if theme::button_sized(ui, "分割", BtnKind::Secondary, can_split_this, 66.0, 32.0)
            .on_hover_text("在播放头处分割片段  Ctrl+B")
            .clicked()
        {
            app.split_at_playhead();
        }
        if theme::button_sized(ui, "复制", BtnKind::Secondary, true, 66.0, 32.0).clicked() {
            app.duplicate_selection();
        }
        if theme::button_sized(ui, "删除", BtnKind::DangerGhost, true, 66.0, 32.0).clicked() {
            app.delete_selection();
        }
    });
}

fn video_multi_panel(ui: &mut Ui, app: &mut App, ids: &BTreeSet<u64>) {
    let clips: Vec<VideoClip> = app.project.video_clips.iter().filter(|c| ids.contains(&c.id)).cloned().collect();
    let n = clips.len();
    let video_clips: Vec<VideoClip> = clips
        .iter()
        .filter(|c| app.project.asset(c.asset_id).map(|a| a.kind == MediaKind::Video).unwrap_or(false))
        .cloned()
        .collect();
    let audio_clips: Vec<VideoClip> = clips
        .iter()
        .filter(|c| {
            app.project
                .asset(c.asset_id)
                .map(|a| a.kind == MediaKind::Video && a.has_audio)
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    let audio_asset_ids: std::collections::HashSet<u64> = app
        .project
        .assets
        .iter()
        .filter(|a| a.kind == MediaKind::Video && a.has_audio)
        .map(|a| a.id)
        .collect();
    header(ui, "多选", theme::PRIMARY_SOFT, Color32::from_rgb(190, 225, 255), &format!("已选择 {n} 个画面片段"));
    info_line(ui, "批量调节将同时作用于所有选中的片段");

    theme::hsep(ui);
    theme::section_title(ui, "统一裁剪");
    ui.add_space(4.0);
    let editing_crop = app.crop_edit.is_some() && app.crop_edit.map(|id| ids.contains(&id)).unwrap_or(false);
    if editing_crop {
        egui::Frame::none()
            .fill(theme::PRIMARY_SOFT)
            .stroke(Stroke::new(1.0, theme::PRIMARY.gamma_multiply(0.7)))
            .rounding(Rounding::same(9.0))
            .inner_margin(egui::Margin::same(10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(theme::rich(format!("正在统一裁剪 {} 个画面片段", app.crop_edit_ids.len().max(1)), 12.5, Color32::from_rgb(200, 232, 255), true));
                ui.add_space(2.0);
                ui.label(theme::rich("在预览中调整裁剪框，同一相对选区会同步到全部所选片段；画布比例不变。", 11.5, theme::SUBTEXT, false));
            });
        ui.add_space(4.0);
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for key in CROP_RATIOS {
            let selected = !clips.is_empty() && clips.iter().all(|c| c.crop_ratio == key);
            if theme::button_sized(ui, key, BtnKind::Chip(selected), true, 0.0, 27.0).clicked() {
                app.set_crop_ratio(key);
            }
        }
    });
    ui.add_space(4.0);
    ui.label(theme::rich(
        if editing_crop {
            "修改比例或重置会作用于全部所选画面片段"
        } else {
            "点击“统一裁剪”后在预览中拖动裁剪框，同一相对裁剪区域会同步到全部所选画面片段"
        },
        11.0,
        theme::MUTED,
        false,
    ));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if editing_crop {
            if theme::button_sized(ui, "完成裁剪", BtnKind::Primary, true, 110.0, 32.0).clicked() {
                app.exit_crop_edit();
            }
        } else if theme::button_sized(ui, "统一裁剪", BtnKind::Primary, !clips.is_empty(), 110.0, 32.0)
            .on_hover_text("在预览画面中拖动裁剪框，同步裁剪全部所选画面片段（Enter）")
            .clicked()
        {
            let ctx = ui.ctx().clone();
            app.enter_crop_edit_batch(ids, &ctx);
        }
        let has_crop = clips.iter().any(|c| c.crop.is_some() || c.crop_ratio != "自由");
        if theme::button_sized(ui, "重置", BtnKind::Secondary, has_crop, 64.0, 32.0).clicked() {
            app.reset_crop();
        }
        if editing_crop && theme::button_sized(ui, "取消裁剪", BtnKind::Secondary, true, 88.0, 32.0).clicked() {
            app.cancel_crop_edit();
        }
    });

    theme::hsep(ui);
    theme::section_title(ui, "批量调速");
    ui.add_space(4.0);
    if video_clips.is_empty() {
        ui.label(theme::rich("所选片段均为图片，图片不支持速度调节", 12.0, theme::MUTED, false));
    } else {
        let current = video_clips[0].speed;
        let max_s = video_clips
            .iter()
            .map(|c| app.project.max_speed_for_source(c.src_in, c.src_out))
            .fold(MAX_SPEED, f32::min);
        speed_controls(ui, app, current, max_s, true);
        ui.add_space(4.0);
        ui.label(theme::rich(format!("含 {} 个视频片段，{} 个图片片段（图片不受速度影响）", video_clips.len(), n - video_clips.len()), 11.5, theme::SUBTEXT, false));
    }

    theme::hsep(ui);
    theme::section_title(ui, "批量音量");
    ui.add_space(4.0);
    if let Some(first) = audio_clips.first() {
        let mut vol = first.volume.clamp(0.0, 2.0);
        let pct = format!("{:.0}%", vol * 100.0);
        let tag = format!("batch_video_vol:{ids:?}");
        if slider_row(ui, "统一音量", &pct, &mut vol, 0.0..=2.0, true) {
            let ids2 = ids.clone();
            let audio_ids = audio_asset_ids.clone();
            app.mutate(&tag, false, move |p| {
                for c in p.video_clips.iter_mut() {
                    if ids2.contains(&c.id) && audio_ids.contains(&c.asset_id) {
                        c.volume = vol;
                    }
                }
            });
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if theme::button_sized(ui, "静音", BtnKind::Chip(vol.abs() < 0.001), true, 0.0, 26.0).clicked() {
                let ids2 = ids.clone();
                let audio_ids = audio_asset_ids.clone();
                app.mutate(&tag, true, move |p| {
                    for c in p.video_clips.iter_mut() {
                        if ids2.contains(&c.id) && audio_ids.contains(&c.asset_id) {
                            c.volume = 0.0;
                        }
                    }
                });
            }
            if theme::button_sized(ui, "100%", BtnKind::Chip((vol - 1.0).abs() < 0.005), true, 0.0, 26.0).clicked() {
                let ids2 = ids.clone();
                let audio_ids = audio_asset_ids.clone();
                app.mutate(&tag, true, move |p| {
                    for c in p.video_clips.iter_mut() {
                        if ids2.contains(&c.id) && audio_ids.contains(&c.asset_id) {
                            c.volume = 1.0;
                        }
                    }
                });
            }
        });
        ui.add_space(2.0);
        ui.label(theme::rich(
            format!("作用于 {} 个含原声音频的视频片段；图片与无声视频不受影响", audio_clips.len()),
            11.0,
            theme::MUTED,
            false,
        ));
    } else if video_clips.is_empty() {
        ui.label(theme::rich("所选片段均为图片，没有可调节的音量", 11.5, theme::MUTED, false));
    } else {
        ui.label(theme::rich("所选视频片段均不含原声音频，无需调节音量", 11.5, theme::MUTED, false));
    }

    theme::hsep(ui);
    theme::section_title(ui, "所选片段");
    ui.add_space(4.0);
    for c in clips.iter().take(8) {
        let name = app.project.asset(c.asset_id).map(|a| a.name.clone()).unwrap_or_default();
        let dur = app.project.natural_duration(app.project.video_index(c.id).unwrap_or(0));
        ui.label(theme::rich(format!("• {}   {:.2}s", theme::truncated(&name, 18), dur), 12.0, theme::SUBTEXT, false));
    }
    if n > 8 {
        ui.label(theme::rich(format!("… 以及另外 {} 个片段", n - 8), 11.5, theme::MUTED, false));
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if theme::button_sized(ui, "复制所选", BtnKind::Secondary, true, 0.0, 32.0).clicked() {
            app.duplicate_selection();
        }
        if theme::button_sized(ui, "删除所选", BtnKind::DangerGhost, true, 0.0, 32.0).clicked() {
            app.delete_selection();
        }
    });
}

// ---------------- Audio clip panel ----------------

fn audio_clip_panel(ui: &mut Ui, app: &mut App, clip_id: u64) {
    let Some(idx) = app.project.audio_index(clip_id) else {
        app.selection = Selection::None;
        return;
    };
    let clip = app.project.audio_clips[idx].clone();
    let Some(asset) = app.project.asset(clip.asset_id).cloned() else { return };
    let d = app.project.audio_natural(&clip);

    header(ui, "音频片段", Color32::from_rgb(16, 46, 40), Color32::from_rgb(140, 235, 210), &asset.name);
    info_line(ui, &crate::media::describe_asset(&asset));
    ui.add_space(4.0);

    theme::section_title(ui, "所在音轨");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for t in 0..app.project.audio_track_count() {
            let name = app.project.audio_tracks[t].name.clone();
            if theme::button_sized(ui, &name, BtnKind::Chip(clip.track == t), true, 0.0, 26.0).clicked() {
                app.mutate("audio_clip_track", true, move |p| {
                    p.move_audio_clip_to_track(clip_id, t);
                });
            }
        }
    });

    theme::hsep(ui);
    theme::section_title(ui, "速度与时长");
    ui.add_space(4.0);
    let max_s = app.project.max_speed_for_source(clip.src_in, clip.src_out);
    speed_controls(ui, app, clip.speed, max_s, true);
    ui.add_space(2.0);
    ui.label(theme::rich(format!("时间线  {} → {}   （{:.2}s）", fmt_time(clip.start), fmt_time(clip.start + d), d), 11.5, theme::SUBTEXT, false));

    theme::hsep(ui);
    theme::section_title(ui, "音量与淡入淡出");
    ui.add_space(4.0);
    volume_controls(ui, app, clip_id, false, clip.volume);
    ui.add_space(4.0);
    let max_fade_in = (d - clip.fade_out).max(0.0);
    let max_fade_out = (d - clip.fade_in).max(0.0);
    let mut fi = clip.fade_in as f32;
    if slider_row(ui, "淡入", &format!("{:.2}s", fi), &mut fi, 0.0..=max_fade_in.max(0.001) as f32, true) {
        let tag = format!("fade_in:{clip_id}");
        let v = (fi as f64).min(max_fade_in);
        app.mutate(&tag, false, move |p| {
            if let Some(c) = p.audio_clips.iter_mut().find(|c| c.id == clip_id) {
                c.fade_in = v;
                Project::clamp_audio_fades(c);
            }
        });
    }
    let mut fo = clip.fade_out as f32;
    if slider_row(ui, "淡出", &format!("{:.2}s", fo), &mut fo, 0.0..=max_fade_out.max(0.001) as f32, true) {
        let tag = format!("fade_out:{clip_id}");
        let v = (fo as f64).min(max_fade_out);
        app.mutate(&tag, false, move |p| {
            if let Some(c) = p.audio_clips.iter_mut().find(|c| c.id == clip_id) {
                c.fade_out = v;
                Project::clamp_audio_fades(c);
            }
        });
    }
    ui.label(theme::rich("淡入 + 淡出不超过片段时长；音频与视频原声在预览和导出中同步混合", 11.0, theme::MUTED, false));

    theme::hsep(ui);
    ui.horizontal_wrapped(|ui| {
        if theme::button_sized(ui, "复制", BtnKind::Secondary, true, 66.0, 32.0).clicked() {
            app.duplicate_selection();
        }
        if theme::button_sized(ui, "删除", BtnKind::DangerGhost, true, 66.0, 32.0).clicked() {
            app.delete_selection();
        }
    });
}

fn audio_multi_panel(ui: &mut Ui, app: &mut App, ids: &BTreeSet<u64>) {
    let clips: Vec<AudioClip> = app.project.audio_clips.iter().filter(|c| ids.contains(&c.id)).cloned().collect();
    let n = clips.len();
    header(ui, "多选", theme::PRIMARY_SOFT, Color32::from_rgb(190, 225, 255), &format!("已选择 {n} 个音频片段"));
    info_line(ui, "批量调节将同时作用于所有选中的音频片段");

    theme::hsep(ui);
    theme::section_title(ui, "批量调速");
    ui.add_space(4.0);
    if let Some(first) = clips.first() {
        let max_s = clips
            .iter()
            .map(|c| app.project.max_speed_for_source(c.src_in, c.src_out))
            .fold(MAX_SPEED, f32::min);
        speed_controls(ui, app, first.speed, max_s, true);

        theme::hsep(ui);
        theme::section_title(ui, "批量音量");
        ui.add_space(4.0);
        let mut vol = first.volume.clamp(0.0, 2.0);
        let pct = format!("{:.0}%", vol * 100.0);
        if slider_row(ui, "统一音量", &pct, &mut vol, 0.0..=2.0, true) {
            let ids2 = ids.clone();
            let tag = format!("batch_audio_vol:{ids:?}");
            app.mutate(&tag, false, move |p| {
                for c in p.audio_clips.iter_mut() {
                    if ids2.contains(&c.id) {
                        c.volume = vol;
                    }
                }
            });
        }

        theme::hsep(ui);
        theme::section_title(ui, "批量淡入淡出");
        ui.add_space(4.0);
        let min_dur = clips
            .iter()
            .map(|c| app.project.audio_natural(c))
            .fold(f64::INFINITY, f64::min)
            .max(0.0)
            .min(3.0) as f32;
        let fade_max = min_dur.max(0.01);
        let mut fi = first.fade_in.min(min_dur as f64) as f32;
        let txt_in = format!("{:.2}s", fi);
        if slider_row(ui, "统一淡入", &txt_in, &mut fi, 0.0..=fade_max, true) {
            let ids2 = ids.clone();
            let tag = format!("batch_audio_fade_in:{ids:?}");
            let v = (fi as f64).min(min_dur as f64);
            app.mutate(&tag, false, move |p| {
                for c in p.audio_clips.iter_mut() {
                    if ids2.contains(&c.id) {
                        c.fade_in = v;
                        Project::clamp_audio_fades(c);
                    }
                }
            });
        }
        let mut fo = first.fade_out.min(min_dur as f64) as f32;
        let txt_out = format!("{:.2}s", fo);
        if slider_row(ui, "统一淡出", &txt_out, &mut fo, 0.0..=fade_max, true) {
            let ids2 = ids.clone();
            let tag = format!("batch_audio_fade_out:{ids:?}");
            let v = (fo as f64).min(min_dur as f64);
            app.mutate(&tag, false, move |p| {
                for c in p.audio_clips.iter_mut() {
                    if ids2.contains(&c.id) {
                        c.fade_out = v;
                        Project::clamp_audio_fades(c);
                    }
                }
            });
        }
        ui.add_space(2.0);
        ui.label(theme::rich(
            format!("淡入 + 淡出不超过每个片段时长；单段最大可设 {:.2}s，超出时自动按比例收紧", min_dur),
            11.0,
            theme::MUTED,
            false,
        ));
        ui.add_space(4.0);
        if theme::button_sized(
            ui,
            "清除淡入淡出",
            BtnKind::Secondary,
            clips.iter().any(|c| c.fade_in > 0.001 || c.fade_out > 0.001),
            0.0,
            28.0,
        )
        .clicked()
        {
            let ids2 = ids.clone();
            let tag = format!("batch_audio_fade_clear:{ids:?}");
            app.mutate(&tag, true, move |p| {
                for c in p.audio_clips.iter_mut() {
                    if ids2.contains(&c.id) {
                        c.fade_in = 0.0;
                        c.fade_out = 0.0;
                    }
                }
            });
        }
    }

    theme::hsep(ui);
    ui.horizontal_wrapped(|ui| {
        if theme::button_sized(ui, "复制所选", BtnKind::Secondary, true, 0.0, 32.0).clicked() {
            app.duplicate_selection();
        }
        if theme::button_sized(ui, "删除所选", BtnKind::DangerGhost, true, 0.0, 32.0).clicked() {
            app.delete_selection();
        }
    });
}

// ---------------- Transition panel ----------------

fn transition_panel(ui: &mut Ui, app: &mut App, left_id: u64) {
    let Some(idx) = app.project.video_index(left_id) else {
        app.selection = Selection::None;
        return;
    };
    if idx + 1 >= app.project.video_clips.len() {
        app.selection = Selection::Video(BTreeSet::from([left_id]));
        return;
    }
    let left = app.project.video_clips[idx].clone();
    let right = app.project.video_clips[idx + 1].clone();
    let left_name = app.project.asset(left.asset_id).map(|a| a.name.clone()).unwrap_or_default();
    let right_name = app.project.asset(right.asset_id).map(|a| a.name.clone()).unwrap_or_default();
    let max_d = app.project.max_transition_duration(idx);
    let current = left.transition_out;

    header(ui, "转场", Color32::from_rgb(20, 48, 72), Color32::from_rgb(160, 215, 255), "片段转场");
    info_line(ui, &format!("{}  →  {}", theme::truncated(&left_name, 14), theme::truncated(&right_name, 14)));
    ui.add_space(4.0);

    theme::hsep(ui);
    theme::section_title(ui, "转场类型（43 种）");
    ui.add_space(4.0);
    if max_d < MIN_TRANSITION {
        ui.label(theme::rich("相邻片段过短，无法添加转场。请先延长片段。", 12.0, theme::WARNING, false));
        return;
    }
    for cat in 0..TransitionKind::CATEGORY_NAMES.len() {
        let kinds: Vec<TransitionKind> = TransitionKind::ALL
            .into_iter()
            .filter(|k| k.category_index() == cat)
            .collect();
        if kinds.is_empty() {
            continue;
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label(theme::rich(
                format!("{} · {}", cat + 1, TransitionKind::CATEGORY_NAMES[cat]),
                11.5,
                theme::PRIMARY,
                true,
            ));
            ui.label(theme::rich(format!("{} 种", kinds.len()), 10.5, theme::MUTED, false));
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for kind in kinds {
                let selected = current.map(|t| t.kind == kind).unwrap_or(false);
                let suggested = kind.recommended_duration().clamp(MIN_TRANSITION, max_d);
                if theme::button_sized(ui, kind.label(), BtnKind::Chip(selected), true, 0.0, 30.0)
                    .on_hover_text(format!("{} · 建议时长 {:.2}s", kind.label(), suggested))
                    .clicked()
                {
                    // Switching type keeps the current duration; a new transition starts with this type's recommended duration.
                    let dur = current
                        .map(|t| t.duration.clamp(MIN_TRANSITION, max_d))
                        .unwrap_or(suggested);
                    let tag = format!("trans_kind:{left_id}");
                    app.mutate(&tag, true, move |p| {
                        if let Some(c) = p.video_clips.iter_mut().find(|c| c.id == left_id) {
                            c.transition_out = Some(Transition { kind, duration: dur });
                        }
                    });
                }
            }
        });
    }

    if let Some(t) = current {
        ui.add_space(8.0);
        theme::section_title(ui, "转场时长");
        ui.add_space(4.0);
        let mut dur = t.duration.clamp(MIN_TRANSITION, max_d) as f32;
        let txt = format!("{:.2}s", dur);
        if slider_row(ui, "持续时间", &txt, &mut dur, MIN_TRANSITION as f32..=max_d as f32, true) {
            let tag = format!("trans_dur:{left_id}");
            let v = dur as f64;
            app.mutate(&tag, false, move |p| {
                if let Some(c) = p.video_clips.iter_mut().find(|c| c.id == left_id) {
                    if let Some(tr) = c.transition_out.as_mut() {
                        tr.duration = v;
                    }
                }
            });
        }
        ui.add_space(2.0);
        let rec = t.kind.recommended_duration().clamp(MIN_TRANSITION, max_d);
        let is_default = (t.duration - rec).abs() < 0.005;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            if theme::button_sized(ui, "默认值", BtnKind::Chip(is_default), true, 0.0, 27.0)
                .on_hover_text(format!("将持续时间设置为「{}」最建议的 {:.2} 秒", t.kind.label(), rec))
                .clicked()
            {
                let tag = format!("trans_default:{left_id}");
                app.mutate(&tag, true, move |p| {
                    if let Some(c) = p.video_clips.iter_mut().find(|c| c.id == left_id) {
                        if let Some(tr) = c.transition_out.as_mut() {
                            tr.duration = rec;
                        }
                    }
                });
            }
            ui.label(theme::rich(format!("建议时长 {:.2}s", rec), 11.5, theme::SUBTEXT, false));
            if (t.kind.recommended_duration() - rec).abs() > 1e-6 {
                ui.label(theme::rich("（已按相邻片段长度收紧）", 10.5, theme::MUTED, false));
            }
        });
        ui.add_space(2.0);
        ui.label(theme::rich(
            format!("可用范围 {:.1}–{:.2}s（不超过相邻片段时长的一半）", MIN_TRANSITION, max_d),
            11.0,
            theme::MUTED,
            false,
        ));
        ui.add_space(4.0);
        egui::Frame::none()
            .fill(theme::INPUT)
            .stroke(Stroke::new(1.0, theme::BORDER_SOFT))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(theme::rich("转场以重叠方式占用前后片段，总时长会相应缩短。", 11.5, theme::SUBTEXT, false));
                ui.add_space(2.0);
                ui.label(theme::rich("相邻画面片段的原声会自动交叉淡化；音频轨素材可在音频属性中设置淡入淡出。", 11.5, theme::SUBTEXT, false));
            });
        ui.add_space(8.0);
        if theme::button_sized(ui, "移除转场", BtnKind::DangerGhost, true, 96.0, 32.0).clicked() {
            let tag = format!("trans_remove:{left_id}");
            app.mutate(&tag, true, move |p| {
                if let Some(c) = p.video_clips.iter_mut().find(|c| c.id == left_id) {
                    c.transition_out = None;
                }
            });
        }
    } else {
        ui.add_space(8.0);
        ui.label(theme::rich(
            "点击上方任意转场即可添加到两个片段之间；新添加的转场会使用该类型的建议时长；不添加时直接硬切。",
            11.5,
            theme::MUTED,
            false,
        ));
    }
}

// ---------------- Subtitle panel ----------------

fn subtitle_multi_panel(ui: &mut Ui, app: &mut App, ids: &BTreeSet<u64>) {
    let cues: Vec<SubtitleCue> = app
        .project
        .subtitles
        .iter()
        .filter(|c| ids.contains(&c.id))
        .cloned()
        .collect();
    let n = cues.len();
    header(ui, "多选", theme::PRIMARY_SOFT, Color32::from_rgb(190, 225, 255), &format!("已选择 {n} 条字幕"));
    info_line(ui, "字幕样式为全局设置：修改后会同时应用于全部字幕（包括未选中的字幕）");

    theme::hsep(ui);
    subtitle_style_ui(ui, app);

    theme::hsep(ui);
    theme::section_title(ui, "所选字幕");
    ui.add_space(4.0);
    for c in cues.iter().take(8) {
        let flat = crate::util::single_line(&c.text);
        let label = if flat.is_empty() {
            "（空字幕）".to_string()
        } else {
            theme::truncated(&flat, 18)
        };
        ui.label(theme::rich(
            format!("• {}  {}", fmt_time(c.start), label),
            12.0,
            theme::SUBTEXT,
            false,
        ));
    }
    if n > 8 {
        ui.label(theme::rich(format!("… 以及另外 {} 条字幕", n - 8), 11.5, theme::MUTED, false));
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if theme::button_sized(ui, "复制所选", BtnKind::Secondary, true, 0.0, 32.0).clicked() {
            app.duplicate_selection();
        }
        if theme::button_sized(ui, "删除所选", BtnKind::DangerGhost, true, 0.0, 32.0).clicked() {
            app.delete_selection();
        }
    });
}

fn subtitle_panel(ui: &mut Ui, app: &mut App, cue_id: u64) {
    let Some(cue) = app.project.subtitles.iter().find(|c| c.id == cue_id).cloned() else {
        app.selection = Selection::None;
        return;
    };
    header(ui, "字幕", Color32::from_rgb(62, 46, 20), Color32::from_rgb(255, 216, 130), "编辑字幕");
    info_line(ui, &format!("{} → {}  （{:.2}s）", fmt_time(cue.start), fmt_time(cue.end), (cue.end - cue.start).max(0.0)));
    ui.add_space(4.0);

    theme::hsep(ui);
    theme::section_title(ui, "字幕文字");
    ui.add_space(4.0);
    let mut text = cue.text.clone();
    let resp = ui.add(
        egui::TextEdit::singleline(&mut text)
            .desired_width(f32::INFINITY)
            .font(theme::regular(13.5))
            .hint_text("输入字幕文字（单行居中显示）"),
    );
    if app.focus_subtitle {
        resp.request_focus();
        app.focus_subtitle = false;
    }
    if resp.changed() {
        let tag = format!("sub_text:{cue_id}");
        let t = text.clone();
        app.mutate(&tag, false, move |p| {
            if let Some(c) = p.subtitles.iter_mut().find(|c| c.id == cue_id) {
                c.text = t;
            }
        });
    }
    ui.add_space(2.0);
    ui.label(theme::rich("字幕在预览与导出中始终单行、水平居中；文字过长时自动缩小字号", 11.0, theme::MUTED, false));

    theme::hsep(ui);
    theme::section_title(ui, "本条字幕位置");
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for (opt, label) in [
            (None, "跟随全局"),
            (Some(SubtitlePos::Top), "顶部"),
            (Some(SubtitlePos::Middle), "居中"),
            (Some(SubtitlePos::Bottom), "底部"),
        ] {
            let selected = cue.position == opt;
            if theme::button_sized(ui, label, BtnKind::Chip(selected), true, 0.0, 27.0).clicked() {
                let tag = format!("sub_cue_pos:{cue_id}");
                app.mutate(&tag, true, move |p| {
                    if let Some(c) = p.subtitles.iter_mut().find(|c| c.id == cue_id) {
                        c.position = opt;
                    }
                });
            }
        }
    });
    ui.add_space(2.0);
    ui.label(theme::rich("仅作用于本条字幕；选择“跟随全局”时使用下方全局默认位置", 11.0, theme::MUTED, false));
    ui.add_space(4.0);
    // Neighbor bounds so "start/end = playhead" never silently shifts other subtitles.
    let mut sorted: Vec<&SubtitleCue> = app.project.subtitles.iter().collect();
    sorted.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    let pos_in_sorted = sorted.iter().position(|c| c.id == cue_id);
    let prev_end = pos_in_sorted
        .and_then(|p| if p > 0 { Some(sorted[p - 1].end) } else { None })
        .unwrap_or(0.0);
    let next_start = pos_in_sorted.and_then(|p| sorted.get(p + 1).map(|c| c.start));
    ui.horizontal(|ui| {
        if theme::button_sized(ui, "起点 = 播放头", BtnKind::Chip(false), true, 0.0, 27.0).clicked() {
            let t = app.playhead;
            let end_now = app.project.subtitles.iter().find(|c| c.id == cue_id).map(|c| c.end).unwrap_or(0.0);
            if t + 1e-9 < prev_end {
                app.toast("播放头不能早于上一条字幕的结束时间");
            } else if t > end_now - MIN_SUBTITLE_DUR + 1e-9 {
                app.toast("播放头必须早于字幕终点至少 0.2 秒");
            } else {
                let tag = format!("sub_start:{cue_id}");
                app.mutate(&tag, true, move |p| {
                    if let Some(c) = p.subtitles.iter_mut().find(|c| c.id == cue_id) {
                        c.start = t;
                    }
                });
            }
        }
        if theme::button_sized(ui, "终点 = 播放头", BtnKind::Chip(false), true, 0.0, 27.0).clicked() {
            let t = app.playhead;
            let start_now = app.project.subtitles.iter().find(|c| c.id == cue_id).map(|c| c.start).unwrap_or(0.0);
            if t + 1e-9 < start_now + MIN_SUBTITLE_DUR {
                app.toast("播放头必须晚于字幕起点至少 0.2 秒");
            } else if next_start.map(|ns| t > ns + 1e-9).unwrap_or(false) {
                app.toast("播放头不能晚于下一条字幕的开始时间");
            } else {
                let tag = format!("sub_end:{cue_id}");
                app.mutate(&tag, true, move |p| {
                    if let Some(c) = p.subtitles.iter_mut().find(|c| c.id == cue_id) {
                        c.end = t;
                    }
                });
            }
        }
    });
    ui.add_space(2.0);
    ui.label(theme::rich("也可在时间线字幕轨拖动字幕块或拖拽左右边缘调整时间", 11.0, theme::MUTED, false));

    theme::hsep(ui);
    subtitle_style_ui(ui, app);

    theme::hsep(ui);
    ui.horizontal_wrapped(|ui| {
        if theme::button_sized(ui, "复制", BtnKind::Secondary, true, 66.0, 32.0).clicked() {
            app.duplicate_selection();
        }
        if theme::button_sized(ui, "删除", BtnKind::DangerGhost, true, 66.0, 32.0).clicked() {
            app.delete_selection();
        }
    });
}

fn color_swatch(ui: &mut Ui, rgb: [u8; 3], selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::click());
    let c = rect.center();
    let fill = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    if selected {
        ui.painter().circle_stroke(c, 12.5, Stroke::new(2.0, theme::PRIMARY));
    } else if resp.hovered() {
        ui.painter().circle_stroke(c, 12.5, Stroke::new(1.5, theme::BORDER));
    }
    ui.painter().circle_filled(c, 9.5, fill);
    ui.painter().circle_stroke(c, 9.5, Stroke::new(1.0, Color32::from_black_alpha(90)));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

fn subtitle_style_ui(ui: &mut Ui, app: &mut App) {
    theme::section_title(ui, "字幕样式（全局）");
    ui.add_space(4.0);
    let style = app.project.subtitle_style.clone();

    let mut fs = style.font_size;
    let txt = format!("{:.0} px", fs);
    if slider_row(ui, "字号", &txt, &mut fs, 24.0..=120.0, true) {
        let v = fs.clamp(12.0, 200.0);
        app.mutate("sub_font", false, move |p| p.subtitle_style.font_size = v);
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(theme::rich("颜色", 12.5, theme::TEXT, false));
        ui.add_space(4.0);
        for (name, rgb) in SUBTITLE_COLORS {
            let selected = style.color == rgb;
            let resp = color_swatch(ui, rgb, selected).on_hover_text(name);
            if resp.clicked() {
                let c = rgb;
                app.mutate("sub_color", true, move |p| p.subtitle_style.color = c);
            }
        }
    });
    ui.add_space(4.0);
    ui.label(theme::rich("默认位置（全局）", 12.5, theme::TEXT, false));
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        for (pos, label) in [(SubtitlePos::Top, "顶部"), (SubtitlePos::Middle, "居中"), (SubtitlePos::Bottom, "底部")] {
            let selected = style.position == pos;
            if theme::button_sized(ui, label, BtnKind::Chip(selected), true, 0.0, 28.0).clicked() {
                app.mutate("sub_pos", true, move |p| p.subtitle_style.position = pos);
            }
        }
    });
    ui.add_space(4.0);
    let bg = style.background;
    ui.horizontal(|ui| {
        ui.label(theme::rich("描边", 12.5, theme::TEXT, false));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(theme::rich(format!("{:.1} px", style.outline), 12.5, theme::PRIMARY, true));
        });
    });
    let mut outline = style.outline;
    let resp = ui.add_enabled_ui(!bg, |ui| {
        ui.spacing_mut().slider_width = ui.available_width().max(40.0);
        ui.add(egui::Slider::new(&mut outline, 0.0..=10.0).show_value(false).trailing_fill(true))
    });
    if resp.inner.changed() {
        let v = outline.clamp(0.0, 12.0);
        app.mutate("sub_outline", false, move |p| p.subtitle_style.outline = v);
    }
    ui.add_space(4.0);
    if theme::button_sized(ui, "半透明底框", BtnKind::Toggle(bg), true, 0.0, 28.0).clicked() {
        app.mutate("sub_bg", true, move |p| p.subtitle_style.background = !bg);
    }
    ui.add_space(2.0);
    ui.label(theme::rich("默认位置作用于未单独设置位置的字幕；字幕单行水平居中显示，超宽自动缩小字号，导出时烧录到画面", 11.0, theme::MUTED, false));

    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        if theme::button_sized(ui, "＋ 添加字幕", BtnKind::Primary, true, 0.0, 32.0)
            .on_hover_text("在播放头位置添加一条 3 秒字幕")
            .clicked()
        {
            app.add_subtitle_at_playhead();
        }
        if theme::button_sized(ui, "导入 SRT", BtnKind::Secondary, true, 0.0, 32.0).clicked() {
            app.import_srt_dialog();
        }
        let has_subs = app.project.subtitles.iter().any(|c| !c.text.trim().is_empty());
        if theme::button_sized(ui, "导出 SRT", BtnKind::Secondary, has_subs, 0.0, 32.0).clicked() {
            app.export_srt_dialog();
        }
    });
}
