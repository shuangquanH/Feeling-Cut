use crate::audio::AudioEngine;
use crate::crop::{self, Zone};
use crate::export::{self, ExportEvent, ExportHandle};
use crate::interfaces::theme;
use crate::media::{self, AppSettings, FfmpegPaths, MediaEvent, Thumb};
use crate::model::*;
use crate::preview::{
    self, preview_canvas_dims, PlayControl, PlayEvent, PlayHandle, PreviewFrame, StillJob, StillSpec, StillWorker,
};
use crate::srt;
use crate::tts::{TtsCue, TtsEngine, TtsEvent, TtsHandle};
use crate::util::clamp_f64;
use eframe::egui::{self, Context, Pos2, Rect, TextureHandle, TextureOptions};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

pub const MIN_PPS: f32 = 0.02;
pub const MAX_PPS: f32 = 480.0;
/// Default folder for opening and saving projects.
pub const DEFAULT_PROJECT_DIR: &str = r"D:\Feeling-Apps\output\cut";
/// Timeline spans about this many seconds across the viewport on startup.
pub const INITIAL_VISIBLE_SEC: f32 = 60.0;

#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)]
pub enum Selection {
    None,
    Video(BTreeSet<u64>),
    Audio(BTreeSet<u64>),
    Subtitles(BTreeSet<u64>),
    Transition(u64),
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        matches!(self, Selection::None)
    }
    pub fn video_ids(&self) -> BTreeSet<u64> {
        match self {
            Selection::Video(s) => s.clone(),
            _ => BTreeSet::new(),
        }
    }
    pub fn audio_ids(&self) -> BTreeSet<u64> {
        match self {
            Selection::Audio(s) => s.clone(),
            _ => BTreeSet::new(),
        }
    }
    pub fn subtitle_ids(&self) -> BTreeSet<u64> {
        match self {
            Selection::Subtitles(s) => s.clone(),
            _ => BTreeSet::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Modal {
    Info { title: String, text: String },
    ExportSuccess { path: PathBuf },
    Confirm { action: ConfirmAction },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    Exit,
    NewProject,
    OpenProject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineLane {
    Video,
    Audio(usize),
    Subtitle,
}

#[derive(Clone, Debug)]
pub enum DragState {
    None,
    Scrub { grab: f64 },
    VideoMove { clip_id: u64, press_x: f32, moved: bool },
    VideoTrim {
        clip_id: u64,
        edge: Edge,
        press_x: f32,
        moved: bool,
        orig_in: f64,
        orig_out: f64,
        orig_img: f64,
        speed: f64,
        asset_dur: f64,
        is_image: bool,
        /// Timeline position of the clip end at drag start (used for snapping the outgoing edge).
        timeline_edge: f64,
    },
    AudioMove {
        clip_id: u64,
        press_x: f32,
        press_y: f32,
        moved: bool,
        orig_start: f64,
        orig_track: usize,
    },
    AudioTrim {
        clip_id: u64,
        edge: Edge,
        press_x: f32,
        moved: bool,
        track: usize,
        orig_start: f64,
        orig_in: f64,
        orig_out: f64,
        speed: f64,
        asset_dur: f64,
        prev_end: f64,
        next_start: Option<f64>,
    },
    SubtitleMove { cue_id: u64, press_x: f32, moved: bool, orig_start: f64, orig_end: f64, min_start: f64, max_start: f64 },
    SubtitleTrim {
        cue_id: u64,
        edge: Edge,
        press_x: f32,
        moved: bool,
        orig_start: f64,
        orig_end: f64,
        prev_end: f64,
        next_start: Option<f64>,
    },
    Marquee { lane: TimelineLane, start: Pos2, current: Pos2, moved: bool },
}

#[derive(Clone, Debug)]
pub struct TrackMenu {
    pub track: usize,
    pub pos: Pos2,
    pub renaming: bool,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct CropDrag {
    pub clip_id: u64,
    pub mode: CropDragMode,
    pub press: (f64, f64),
    pub orig: Crop,
    pub moved: bool,
    /// Normalized w/h ratio locked while resizing; None in free mode.
    pub lock_k: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CropDragMode {
    Move,
    Resize(Zone),
}

/// Callback produced by a background file-dialog thread and executed on the UI thread.
pub type DialogCallback = Box<dyn FnOnce(&mut App, &Context) + Send>;

fn spawn_dialog<R, Fut, Make, Done>(ctx: &Context, make: Make, on_done: Done) -> Receiver<DialogCallback>
where
    R: Send + 'static,
    Fut: std::future::Future<Output = R>,
    Make: FnOnce() -> Fut + Send + 'static,
    Done: FnOnce(R, &mut App, &Context) + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<DialogCallback>();
    let wake = ctx.clone();
    std::thread::spawn(move || {
        let result = pollster::block_on(make());
        let cb: DialogCallback = Box::new(move |app, c| on_done(result, app, c));
        if tx.send(cb).is_ok() {
            wake.request_repaint();
        }
    });
    rx
}

pub struct App {
    pub ctx: Context,
    pub trash_textures: Vec<TextureHandle>,
    pub project: Project,
    pub settings: AppSettings,
    pub ffmpeg: Option<FfmpegPaths>,
    pub undo: Vec<Project>,
    pub redo: Vec<Project>,
    last_edit: Option<(Instant, String)>,
    pub dirty: bool,
    pub current_path: Option<PathBuf>,

    pub selection: Selection,
    pub selection_anchor: Option<u64>,
    pub selected_asset: Option<u64>,
    /// Collapsed state for the library groups: 视频, 图片, 音频.
    pub library_collapsed: [bool; 3],
    pub crop_edit: Option<u64>,
    pub crop_edit_ids: BTreeSet<u64>,
    pub crop_drag: Option<CropDrag>,
    /// Temporary frame outline while dragging a frame handle; committed on release.
    pub crop_drag_frame: Option<Crop>,
    /// Project state captured when crop editing starts, restored by "取消裁剪".
    pub crop_cancel_snapshot: Option<Project>,
    /// Source time currently shown in crop mode.
    pub crop_frame_time: f64,
    /// Locked source frame: changing ratio/frame box never switches away from it.
    pub crop_locked_time: Option<f64>,

    pub texture_seq: u64,
    pub thumbs: HashMap<u64, TextureHandle>,
    pub thumb_dims: HashMap<u64, (u32, u32)>,
    pub waveforms: HashMap<u64, Vec<f32>>,
    pub media_tx: Sender<MediaEvent>,
    pub media_rx: Receiver<MediaEvent>,
    pub importing: usize,
    pub import_session: u64,
    pub import_errors: Vec<String>,

    pub still_worker: StillWorker,
    pub still_generation: u64,
    pub still_pending: bool,
    pub preview_tex: Option<TextureHandle>,
    pub preview_error: Option<String>,
    pub preview_dirty: bool,
    pub preview_due: Option<Instant>,
    pub crop_source_tex: Option<TextureHandle>,
    pub crop_source_error: Option<String>,
    pub crop_source_clip: Option<u64>,

    pub playing: bool,
    pub buffering: bool,
    pub play_handle: Option<PlayHandle>,
    pub audio: Option<AudioEngine>,

    pub playhead: f64,
    pub pps: f32,
    pub snap: bool,
    pub drag: DragState,
    pub drag_snapshot: Option<Project>,
    pub drag_tooltip: Option<String>,
    pub dragging_asset: Option<u64>,

    pub export_handle: Option<ExportHandle>,
    pub export_pct: f32,
    pub export_name: String,

    pub tts_tx: Sender<TtsEvent>,
    pub tts_rx: Receiver<TtsEvent>,
    pub tts_handle: Option<TtsHandle>,
    pub tts_engine: Option<TtsEngine>,
    pub tts_progress: Option<(usize, usize, String)>,
    pub tts_params_open: bool,
    pub tts_target_track: Option<usize>,
    pub track_menu: Option<TrackMenu>,
    pub track_menu_rect: Option<Rect>,

    pub modal: Option<Modal>,
    pub toast: Option<(String, Instant)>,
    pub allow_close: bool,
    pub focus_subtitle: bool,
    pub subtitle_inline_edit: Option<u64>,
    pub subtitle_inline_focus: bool,
    pub timeline_view_w: f32,
    /// Scroll offset from the previous timeline frame (pixels).
    /// Fit the timeline to INITIAL_VISIBLE_SEC on the first laid-out frame.
    pub timeline_initial_fit: bool,
    pub timeline_scroll_x: f32,
    /// Offset to force on the next timeline frame, used to anchor zoom at the playhead.
    pub timeline_scroll_override: Option<f32>,
    /// Highest content duration seen since the last reset; keeps the scrollable width stable while trimming.
    pub timeline_content_dur: f32,
    pub positioned: bool,
    pub inspector_sel: Option<Selection>,
    pub dialog_rx: Option<Receiver<DialogCallback>>,
}

fn default_project_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(DEFAULT_PROJECT_DIR);
    dir.is_dir().then_some(dir)
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_project: Option<PathBuf>) -> Self {
        let settings = AppSettings::load();
        let mut project = Project::new();
        if let Some(fps) = settings.last_fps {
            project.fps = fps;
            project.validate();
        }
        let ffmpeg = media::find_ffmpeg(settings.ffmpeg_dir.as_deref());
        let audio = match AudioEngine::new() {
            Ok(a) => Some(a),
            Err(e) => {
                eprintln!("音频输出不可用：{e}");
                None
            }
        };
        let (media_tx, media_rx) = mpsc::channel();
        let (tts_tx, tts_rx) = mpsc::channel();
        let mut app = Self {
            ctx: cc.egui_ctx.clone(),
            trash_textures: Vec::new(),
            project,
            settings,
            ffmpeg,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            dirty: false,
            current_path: None,
            selection: Selection::None,
            selection_anchor: None,
            selected_asset: None,
            library_collapsed: [false; 3],
            crop_edit: None,
            crop_edit_ids: BTreeSet::new(),
            crop_drag: None,
            crop_drag_frame: None,
            crop_cancel_snapshot: None,
            crop_frame_time: -1.0,
            crop_locked_time: None,
            texture_seq: 0,
            thumbs: HashMap::new(),
            thumb_dims: HashMap::new(),
            waveforms: HashMap::new(),
            media_tx,
            media_rx,
            importing: 0,
            import_session: 0,
            import_errors: Vec::new(),
            still_worker: StillWorker::new(cc.egui_ctx.clone()),
            still_generation: 0,
            still_pending: false,
            preview_tex: None,
            preview_error: None,
            preview_dirty: false,
            preview_due: None,
            crop_source_tex: None,
            crop_source_error: None,
            crop_source_clip: None,
            playing: false,
            buffering: false,
            play_handle: None,
            audio,
            playhead: 0.0,
            pps: 14.0,
            snap: true,
            drag: DragState::None,
            drag_snapshot: None,
            drag_tooltip: None,
            dragging_asset: None,
            export_handle: None,
            export_pct: 0.0,
            export_name: String::new(),
            tts_tx,
            tts_rx,
            tts_handle: None,
            tts_engine: None,
            tts_progress: None,
            tts_params_open: false,
            tts_target_track: None,
            track_menu: None,
            track_menu_rect: None,
            modal: None,
            toast: None,
            allow_close: false,
            focus_subtitle: false,
            subtitle_inline_edit: None,
            subtitle_inline_focus: false,
            timeline_view_w: 900.0,
            timeline_initial_fit: true,
            timeline_scroll_x: 0.0,
            timeline_scroll_override: None,
            timeline_content_dur: 5.0,
            positioned: false,
            inspector_sel: None,
            dialog_rx: None,
        };
        app.settings.ffmpeg_dir = app.ffmpeg.as_ref().map(|f| f.dir.to_string_lossy().to_string());
        if let Some(path) = initial_project {
            app.load_project_from(&path);
        }
        app
    }

    // ---------------- Utilities ----------------

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn modal_info(&mut self, title: impl Into<String>, text: impl Into<String>) {
        self.modal = Some(Modal::Info { title: title.into(), text: text.into() });
    }

    pub fn ffmpeg_required(&mut self) -> Option<FfmpegPaths> {
        if self.ffmpeg.is_none() {
            self.modal_info(
                "未找到 ffmpeg",
                "导入、预览与导出媒体需要 ffmpeg 和 ffprobe。\n请点击顶部栏的“未找到 ffmpeg”按钮，选择包含 ffmpeg.exe 与 ffprobe.exe 的目录。",
            );
        }
        self.ffmpeg.clone()
    }

    fn poll_dialog(&mut self, ctx: &Context) {
        let got = match &self.dialog_rx {
            Some(rx) => Some(rx.try_recv()),
            None => None,
        };
        match got {
            Some(Ok(cb)) => {
                self.dialog_rx = None;
                cb(self, ctx);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.dialog_rx = None;
            }
            _ => {}
        }
    }

    pub fn blur_focus(&self, ctx: &Context) {
        if let Some(id) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }

    // ---------------- Undo / edit primitives ----------------

    fn push_undo_snapshot(&mut self) {
        self.undo.push(self.project.clone());
        if self.undo.len() > 80 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Apply an edit to the project with coalescing undo support.
    pub fn mutate(&mut self, tag: &str, force_new: bool, f: impl FnOnce(&mut Project)) {
        if self.playing {
            self.stop_playback();
        }
        let now = Instant::now();
        let coalesce = !force_new
            && self
                .last_edit
                .as_ref()
                .map(|(t, tg)| tg == tag && now.duration_since(*t) < Duration::from_millis(850))
                .unwrap_or(false);
        if !coalesce {
            self.push_undo_snapshot();
        }
        f(&mut self.project);
        self.project.validate();
        self.last_edit = Some((now, tag.to_string()));
        self.after_change();
    }

    pub fn after_change(&mut self) {
        self.dirty = true;
        self.ensure_valid_selection();
        if self.crop_edit.is_none() {
            self.queue_preview(70);
        }
    }

    pub fn undo(&mut self) {
        if self.playing {
            self.stop_playback();
        }
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.project, prev));
            self.last_edit = None;
            self.project.validate();
            self.dirty = true;
            self.ensure_valid_selection();
            self.after_history();
            self.toast("已撤销");
        }
    }

    pub fn redo(&mut self) {
        if self.playing {
            self.stop_playback();
        }
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.project, next));
            self.last_edit = None;
            self.project.validate();
            self.dirty = true;
            self.ensure_valid_selection();
            self.after_history();
            self.toast("已重做");
        }
    }

    fn after_history(&mut self) {
        if self.crop_edit.is_some() {
            // Crop source frame may no longer match; exit crop mode to keep state predictable.
            self.crop_edit = None;
            self.crop_edit_ids.clear();
            self.crop_drag = None;
            self.crop_drag_frame = None;
            self.crop_source_clip = None;
            self.drag_snapshot = None;
            if self.playing {
                self.stop_playback();
            }
            self.request_still_now();
        } else {
            self.queue_preview(20);
        }
    }

    pub fn ensure_valid_selection(&mut self) {
        let sel = self.selection.clone();
        match sel {
            Selection::Video(ids) => {
                let valid: BTreeSet<u64> = ids.iter().copied().filter(|id| self.project.video_index(*id).is_some()).collect();
                if valid.is_empty() {
                    self.selection = Selection::None;
                } else if valid != ids {
                    self.selection = Selection::Video(valid);
                }
            }
            Selection::Audio(ids) => {
                let valid: BTreeSet<u64> = ids.iter().copied().filter(|id| self.project.audio_index(*id).is_some()).collect();
                if valid.is_empty() {
                    self.selection = Selection::None;
                } else if valid != ids {
                    self.selection = Selection::Audio(valid);
                }
            }
            Selection::Subtitles(ids) => {
                let valid: BTreeSet<u64> = ids
                    .iter()
                    .copied()
                    .filter(|id| self.project.subtitles.iter().any(|c| c.id == *id))
                    .collect();
                if valid.is_empty() {
                    self.selection = Selection::None;
                } else if valid != ids {
                    self.selection = Selection::Subtitles(valid);
                }
            }
            Selection::Transition(left_id) => match self.project.video_index(left_id) {
                Some(i) if i + 1 < self.project.video_clips.len() => {}
                Some(_) => self.selection = Selection::Video(BTreeSet::from([left_id])),
                None => self.selection = Selection::None,
            },
            Selection::None => {}
        }
        if let Some(cid) = self.crop_edit {
            if self.project.video_index(cid).is_none() {
                self.crop_edit = None;
                self.crop_edit_ids.clear();
                self.crop_drag = None;
                self.crop_drag_frame = None;
                self.crop_source_clip = None;
            } else {
                let valid: BTreeSet<u64> = self.crop_edit_ids.iter().copied().filter(|id| self.project.video_index(*id).is_some()).collect();
                self.crop_edit_ids = valid;
                if self.crop_edit_ids.is_empty() {
                    self.crop_edit_ids.insert(cid);
                }
            }
        }
        if let Some(a) = self.selection_anchor {
            let exists = self.project.video_index(a).is_some() || self.project.audio_index(a).is_some() || self.project.subtitles.iter().any(|c| c.id == a);
            if !exists {
                self.selection_anchor = None;
            }
        }
        if let Some(cid) = self.subtitle_inline_edit {
            if !self.project.subtitles.iter().any(|c| c.id == cid) {
                self.subtitle_inline_edit = None;
                self.subtitle_inline_focus = false;
            }
        }
    }

    pub fn begin_drag_snapshot(&mut self) {
        if self.playing {
            self.stop_playback();
        }
        self.drag_snapshot = Some(self.project.clone());
    }

    pub fn commit_drag_undo(&mut self) {
        if let Some(snap) = self.drag_snapshot.take() {
            if self.playing {
                self.stop_playback();
            }
            self.undo.push(snap);
            if self.undo.len() > 80 {
                self.undo.remove(0);
            }
            self.redo.clear();
            self.last_edit = None;
        }
    }

    pub fn finish_drag(&mut self) {
        self.drag_snapshot = None;
        self.drag_tooltip = None;
        self.drag = DragState::None;
        self.last_edit = None;
        self.project.validate();
        self.dirty = true;
        self.ensure_valid_selection();
        if self.crop_edit.is_none() {
            self.queue_preview(25);
        }
    }

    pub fn finish_crop_drag(&mut self) {
        self.drag_snapshot = None;
        self.crop_drag = None;
        self.crop_drag_frame = None;
        self.last_edit = None;
        self.project.validate();
        self.dirty = true;
        self.ensure_valid_selection();
    }

    // ---------------- Media import ----------------

    pub fn add_media_dialog(&mut self) {
        if self.dialog_rx.is_some() {
            self.toast("请先处理当前文件对话框");
            return;
        }
        let Some(_) = self.ffmpeg_required() else { return };
        let dir = self
            .settings
            .last_dir
            .as_ref()
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .or_else(default_project_dir);
        let rx = spawn_dialog(
            &self.ctx,
            move || async move {
                let mut dlg = rfd::AsyncFileDialog::new().add_filter(
                    "媒体文件",
                    &[
                        "mp4", "mov", "mkv", "avi", "flv", "wmv", "webm", "ts", "m4v", "mpg", "mpeg", "3gp", "png", "jpg",
                        "jpeg", "webp", "bmp", "mp3", "wav", "aac", "m4a", "ogg", "flac", "wma", "opus", "aiff", "aif",
                    ],
                );
                if let Some(d) = dir {
                    dlg = dlg.set_directory(d);
                }
                dlg.pick_files()
                    .await
                    .map(|handles| handles.into_iter().map(|h| h.path().to_path_buf()).collect::<Vec<PathBuf>>())
            },
            |res, app, _ctx| {
                if let Some(files) = res {
                    app.import_files(files);
                }
            },
        );
        self.dialog_rx = Some(rx);
    }

    pub fn import_files(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let Some(ff) = self.ffmpeg_required() else { return };
        let mut valid = Vec::new();
        let mut errors = Vec::new();
        for f in files {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("文件").to_string();
            if !f.is_file() {
                errors.push(format!("{name}：文件不存在"));
            } else if media::classify_path(&f).is_none() {
                errors.push(format!("{name}：不支持的文件类型"));
            } else {
                valid.push(f);
            }
        }
        if let Some(dir) = valid.first().and_then(|p| p.parent()) {
            self.settings.last_dir = Some(dir.to_string_lossy().to_string());
            self.settings.save();
        }
        self.import_errors.extend(errors);
        if !valid.is_empty() {
            self.importing += valid.len();
            let session = self.import_session;
            media::spawn_import(valid, ff, self.media_tx.clone(), self.ctx.clone(), session);
            self.toast(format!("正在导入 {} 个素材…", self.importing));
        } else if self.importing == 0 && !self.import_errors.is_empty() {
            let errs = std::mem::take(&mut self.import_errors);
            self.modal_info("素材导入失败", errs.join("\n"));
        }
    }

    /// Extract the selected clip's full source-video audio track into the library as an audio asset.
    pub fn extract_audio_from_clip(&mut self, clip_id: u64) {
        let Some(clip) = self.project.video_clips.iter().find(|c| c.id == clip_id).cloned() else {
            return;
        };
        let Some(asset) = self.project.asset(clip.asset_id).cloned() else {
            return;
        };
        if asset.kind != MediaKind::Video {
            return;
        }
        if !asset.has_audio {
            self.toast("该素材没有音频轨道");
            return;
        }
        if !asset.exists() {
            self.toast(format!("素材文件不存在：{}", asset.name));
            return;
        }
        let Some(ff) = self.ffmpeg_required() else { return };
        let src = PathBuf::from(&asset.path);
        let parent = src.parent().filter(|p| p.is_dir()).unwrap_or_else(|| Path::new("."));
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("素材");
        let base_dest = parent.join(format!("{stem}_音频.m4a"));
        if let Some(existing) = self.project.assets.iter().find(|a| Path::new(&a.path) == base_dest) {
            self.selected_asset = Some(existing.id);
            let name = existing.name.clone();
            self.toast(format!("素材已在素材库中：{name}"));
            return;
        }
        let dest = crate::util::unique_path(&parent.join(format!("{stem}_音频")), "", ".m4a");
        self.importing += 1;
        self.toast("正在剥离音频…");
        media::spawn_extract_audio(
            asset.path.clone(),
            dest,
            ff,
            self.media_tx.clone(),
            self.ctx.clone(),
            self.import_session,
            clip.asset_id,
        );
    }

    /// Ask for a destination path and copy a library asset's file there.
    pub fn save_asset_as_dialog(&mut self, asset_id: u64) {
        if self.dialog_rx.is_some() {
            self.toast("请先处理当前文件对话框");
            return;
        }
        let Some(asset) = self.project.asset(asset_id).cloned() else { return };
        if !asset.exists() {
            self.toast(format!("素材文件不存在：{}", asset.name));
            return;
        }
        let dir = self
            .settings
            .last_dir
            .as_ref()
            .map(PathBuf::from)
            .filter(|p| p.is_dir());
        let default_name = asset.name.clone();
        let src = asset.path.clone();
        let tx = self.media_tx.clone();
        let rx = spawn_dialog(
            &self.ctx,
            move || async move {
                let mut dlg = rfd::AsyncFileDialog::new()
                    .set_title("另存素材")
                    .set_file_name(default_name.clone());
                if let Some(d) = dir {
                    dlg = dlg.set_directory(d);
                }
                dlg.save_file().await.map(|h| h.path().to_path_buf())
            },
            move |res, _app, ctx| {
                if let Some(dest) = res {
                    let src = src.clone();
                    let tx = tx.clone();
                    let wake = ctx.clone();
                    std::thread::spawn(move || {
                        let outcome = std::fs::copy(&src, &dest).map(|_| ()).map_err(|e| e.to_string());
                        let _ = tx.send(MediaEvent::AssetSaved {
                            name: src.clone(),
                            dest,
                            error: outcome.err(),
                        });
                        wake.request_repaint();
                    });
                }
            },
        );
        self.dialog_rx = Some(rx);
    }

    /// Remove an asset from the library and drop timeline clips that reference it.
    pub fn delete_asset(&mut self, asset_id: u64) {
        let Some(name) = self.project.asset(asset_id).map(|a| a.name.clone()) else { return };
        if self.playing {
            self.stop_playback();
        }
        self.mutate("delete_asset", true, move |p| {
            p.assets.retain(|a| a.id != asset_id);
            p.video_clips.retain(|c| c.asset_id != asset_id);
            p.audio_clips.retain(|c| c.asset_id != asset_id);
        });
        if self.selected_asset == Some(asset_id) {
            self.selected_asset = None;
        }
        self.toast(format!("已删除素材：{name}"));
    }

    fn set_thumb(&mut self, ctx: &Context, asset_id: u64, thumb: Thumb) {
        self.texture_seq += 1;
        let img = thumb.to_color_image();
        let tex = ctx.load_texture(format!("thumb_{asset_id}_{}", self.texture_seq), img, TextureOptions::LINEAR);
        self.thumb_dims.insert(asset_id, (thumb.w, thumb.h));
        if let Some(old) = self.thumbs.insert(asset_id, tex) {
            self.trash_textures.push(old);
        }
    }

    fn poll_media(&mut self, ctx: &Context) {
        // Process a bounded batch per frame so importing many files never blocks the UI for long.
        let mut events = Vec::new();
        while events.len() < 8 {
            match self.media_rx.try_recv() {
                Ok(ev) => events.push(ev),
                Err(_) => break,
            }
        }
        if !events.is_empty() {
            ctx.request_repaint();
        }
        for ev in events {
            match ev {
                MediaEvent::Imported { session, path, asset, thumb, waveform, error } => {
                    // Drop results belonging to a previous project session (e.g. New/Open clicked while importing).
                    if session != self.import_session {
                        continue;
                    }
                    self.importing = self.importing.saturating_sub(1);
                    if let Some(mut a) = asset {
                        if let Some(existing) = self.project.assets.iter().find(|x| x.path == a.path) {
                            self.selected_asset = Some(existing.id);
                            let name = existing.name.clone();
                            self.toast(format!("素材已在素材库中：{name}"));
                        } else {
                            a.id = self.project.new_id();
                            let aid = a.id;
                            let name = a.name.clone();
                            self.project.assets.push(a);
                            self.selected_asset = Some(aid);
                            self.dirty = true;
                            if let Some(t) = thumb {
                                self.set_thumb(ctx, aid, t);
                            }
                            if let Some(w) = waveform {
                                self.waveforms.insert(aid, w);
                            }
                            self.toast(format!("已添加素材：{name}"));
                        }
                    } else if let Some(e) = error {
                        let n = path.file_name().and_then(|n| n.to_str()).unwrap_or("文件").to_string();
                        self.import_errors.push(format!("{n}：{e}"));
                    }
                }
                MediaEvent::Cache { asset_id, path, thumb, waveform } => {
                    if self.project.asset(asset_id).map(|a| a.path == path).unwrap_or(false) {
                        if let Some(t) = thumb {
                            self.set_thumb(ctx, asset_id, t);
                        }
                        if let Some(w) = waveform {
                            self.waveforms.insert(asset_id, w);
                        }
                    }
                }
                MediaEvent::Extracted { session, source_asset_id, asset, waveform, error } => {
                    if session != self.import_session {
                        continue;
                    }
                    self.importing = self.importing.saturating_sub(1);
                    if let Some(mut a) = asset {
                        // Stripping detaches the audio: the source video becomes silent.
                        let mut muted = false;
                        if let Some(src) = self.project.assets.iter_mut().find(|x| x.id == source_asset_id) {
                            if src.has_audio {
                                src.has_audio = false;
                                muted = true;
                            }
                        }
                        if muted {
                            self.dirty = true;
                            if self.playing {
                                self.stop_playback();
                            }
                        }
                        if let Some(existing) = self.project.assets.iter().find(|x| x.path == a.path) {
                            self.selected_asset = Some(existing.id);
                            let name = existing.name.clone();
                            self.toast(format!("已剥离音频，源视频已静音；素材已在素材库中：{name}"));
                        } else {
                            a.id = self.project.new_id();
                            let aid = a.id;
                            let name = a.name.clone();
                            self.project.assets.push(a);
                            self.selected_asset = Some(aid);
                            self.dirty = true;
                            if let Some(w) = waveform {
                                self.waveforms.insert(aid, w);
                            }
                            self.toast(format!("已剥离音频，源视频已静音：{name}"));
                        }
                    } else if let Some(e) = error {
                        self.toast(format!("剥离音频失败：{e}"));
                    }
                }
                MediaEvent::AssetSaved { name, dest, error } => {
                    if let Some(e) = error {
                        let file = Path::new(&name).file_name().and_then(|n| n.to_str()).unwrap_or("素材");
                        self.toast(format!("另存失败（{file}）：{e}"));
                    } else {
                        self.toast(format!("素材已另存到：{}", dest.display()));
                    }
                }
            }
        }
        if self.importing == 0 && !self.import_errors.is_empty() && self.modal.is_none() {
            let errs = std::mem::take(&mut self.import_errors);
            self.modal_info("素材导入失败", errs.join("\n"));
        }
    }

    // ---------------- FFmpeg & settings ----------------

    pub fn pick_ffmpeg_dir(&mut self) {
        if self.dialog_rx.is_some() {
            self.toast("请先处理当前文件对话框");
            return;
        }
        let dir: Option<PathBuf> = self.settings.ffmpeg_dir.as_ref().map(PathBuf::from).filter(|p| p.is_dir());
        let rx = spawn_dialog(
            &self.ctx,
            move || async move {
                let mut dlg = rfd::AsyncFileDialog::new().set_title("选择 ffmpeg 所在目录");
                if let Some(d) = dir {
                    dlg = dlg.set_directory(d);
                }
                dlg.pick_folder().await.map(|h| h.path().to_path_buf())
            },
            |res, app, _ctx| {
                if let Some(dir) = res {
                    app.apply_ffmpeg_dir(dir);
                }
            },
        );
        self.dialog_rx = Some(rx);
    }

    pub fn apply_ffmpeg_dir(&mut self, dir: PathBuf) {
        match media::find_ffmpeg(Some(&dir.to_string_lossy())) {
            Some(found) => {
                self.settings.ffmpeg_dir = Some(found.dir.to_string_lossy().to_string());
                self.settings.save();
                self.ffmpeg = Some(found);
                self.import_errors.clear();
                self.toast("ffmpeg 已就绪");
                if !self.project.assets.is_empty() && self.thumbs.is_empty() {
                    if let Some(ff) = self.ffmpeg.clone() {
                        media::spawn_cache_rebuild(self.project.assets.clone(), ff, self.media_tx.clone(), self.ctx.clone());
                    }
                }
                self.request_still_now();
            }
            None => self.modal_info(
                "目录无效",
                "该目录下没有同时找到 ffmpeg.exe 与 ffprobe.exe。\n请选择 ffmpeg 的 bin 目录，或包含 bin 子目录的 ffmpeg 安装目录。",
            ),
        }
    }

    // ---------------- Project file ops ----------------

    fn reset_to(&mut self, mut project: Project, path: Option<PathBuf>) {
        if self.playing {
            self.stop_playback();
        }
        if let Some(handle) = self.export_handle.take() {
            handle.cancel();
        }
        self.crop_edit = None;
        self.crop_edit_ids.clear();
        self.crop_drag = None;
        self.crop_drag_frame = None;
        self.subtitle_inline_edit = None;
        self.subtitle_inline_focus = false;
        self.drag = DragState::None;
        self.drag_snapshot = None;
        self.drag_tooltip = None;
        self.dragging_asset = None;
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
        self.selection = Selection::None;
        self.selection_anchor = None;
        self.selected_asset = None;
        self.playhead = 0.0;
        if let Some(t) = self.preview_tex.take() {
            self.trash_textures.push(t);
        }
        if let Some(t) = self.crop_source_tex.take() {
            self.trash_textures.push(t);
        }
        for (_, t) in self.thumbs.drain() {
            self.trash_textures.push(t);
        }
        self.preview_error = None;
        self.crop_source_error = None;
        self.crop_source_clip = None;
        self.thumb_dims.clear();
        self.waveforms.clear();
        self.import_session = self.import_session.wrapping_add(1);
        self.importing = 0;
        self.import_errors.clear();
        self.export_handle = None;
        if project.name.trim().is_empty() || project.name.trim() == "未命名工程" {
            if let Some(p) = &path {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    project.name = stem.to_string();
                }
            }
        }
        project.validate();
        self.project = project;
        self.crop_cancel_snapshot = None;
        self.crop_locked_time = None;
        self.crop_edit = None;
        self.crop_edit_ids.clear();
        self.crop_drag = None;
        self.crop_drag_frame = None;
        self.timeline_content_dur = self.project.total_duration().max(5.0) as f32;
        self.timeline_scroll_x = 0.0;
        self.timeline_scroll_override = Some(0.0);
        self.current_path = path;
        self.dirty = false;
        self.modal = None;
        if !self.project.assets.is_empty() {
            if let Some(ff) = self.ffmpeg.clone() {
                media::spawn_cache_rebuild(self.project.assets.clone(), ff, self.media_tx.clone(), self.ctx.clone());
            }
        }
        self.request_still_now();
    }

    pub fn new_project(&mut self) {
        let mut project = Project::new();
        if let Some(fps) = self.settings.last_fps {
            project.fps = fps;
            project.validate();
        }
        self.reset_to(project, None);
        self.toast("已新建工程");
    }

    pub fn open_project_dialog_direct(&mut self) {
        if self.dialog_rx.is_some() {
            self.toast("请先处理当前文件对话框");
            return;
        }
        let dir = default_project_dir();
        let rx = spawn_dialog(
            &self.ctx,
            move || async move {
                let mut dlg = rfd::AsyncFileDialog::new().add_filter("Feeling Cut 工程", &["fcut"]);
                if let Some(d) = dir {
                    dlg = dlg.set_directory(d);
                }
                dlg.pick_file().await.map(|h| h.path().to_path_buf())
            },
            |res, app, _ctx| {
                if let Some(path) = res {
                    app.load_project_from(&path);
                }
            },
        );
        self.dialog_rx = Some(rx);
    }

    pub fn load_project_from(&mut self, path: &Path) {
        let result = fs::read_to_string(path)
            .map_err(|e| format!("无法读取工程文件：{e}"))
            .and_then(|s| Project::from_json(&s));
        match result {
            Ok(project) => {
                self.reset_to(project, Some(path.to_path_buf()));
                if let Some(dir) = path.parent() {
                    self.settings.last_dir = Some(dir.to_string_lossy().to_string());
                    self.settings.save();
                }
                let name = self.project.name.clone();
                self.toast(format!("已打开工程：{name}"));
            }
            Err(e) => self.modal_info("打开工程失败", e),
        }
    }

    pub fn request_save(&mut self, after_save: Option<ConfirmAction>) {
        if let Some(path) = self.current_path.clone() {
            if self.save_project_to(&path) {
                if let Some(action) = after_save {
                    let ctx = self.ctx.clone();
                    self.execute_confirm_action(action, &ctx);
                }
            }
        } else {
            self.request_save_as(after_save);
        }
    }

    pub fn request_save_as(&mut self, after_save: Option<ConfirmAction>) {
        if self.dialog_rx.is_some() {
            self.toast("请先处理当前文件对话框");
            return;
        }
        let default_name = format!("{}.fcut", sanitize_filename(&self.project.name));
        let dir = default_project_dir();
        let rx = spawn_dialog(
            &self.ctx,
            move || async move {
                let mut dlg = rfd::AsyncFileDialog::new()
                    .add_filter("Feeling Cut 工程", &["fcut"])
                    .set_file_name(default_name.clone());
                if let Some(d) = dir {
                    dlg = dlg.set_directory(d);
                }
                dlg.save_file().await.map(|h| h.path().to_path_buf())
            },
            move |res, app, ctx| {
                if let Some(mut path) = res {
                    if path.extension().is_none() {
                        path.set_extension("fcut");
                    }
                    if app.save_project_to(&path) {
                        if let Some(action) = after_save {
                            app.execute_confirm_action(action, ctx);
                        }
                    }
                }
            },
        );
        self.dialog_rx = Some(rx);
    }

    pub fn save_project_to(&mut self, path: &Path) -> bool {
        if self.project.name.trim().is_empty() || self.project.name.trim() == "未命名工程" {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                self.project.name = stem.to_string();
            }
        }
        match self.project.to_json() {
            Ok(json) => {
                if let Some(parent) = path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let tmp = path.with_extension("fcut.tmp");
                let write_res = fs::write(&tmp, json).and_then(|_| fs::rename(&tmp, path));
                if let Err(e) = write_res {
                    let _ = fs::remove_file(&tmp);
                    self.modal_info("保存失败", format!("无法写入工程文件：{e}"));
                    return false;
                }
                self.current_path = Some(path.to_path_buf());
                self.dirty = false;
                self.settings.last_dir = path.parent().map(|p| p.to_string_lossy().to_string());
                self.settings.save();
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("工程").to_string();
                self.toast(format!("工程已保存：{name}"));
                true
            }
            Err(e) => {
                self.modal_info("保存失败", format!("工程序列化失败：{e}"));
                false
            }
        }
    }

    // ---------------- Preview / stills ----------------

    pub fn queue_preview(&mut self, delay_ms: u64) {
        if self.crop_edit.is_some() {
            return;
        }
        let due = Instant::now() + Duration::from_millis(delay_ms);
        self.preview_dirty = true;
        self.preview_due = Some(self.preview_due.map(|d| d.min(due)).unwrap_or(due));
    }

    pub fn request_still_now(&mut self) {
        if self.playing {
            return;
        }
        let Some(ff) = self.ffmpeg.clone() else { return };
        self.still_generation += 1;
        let gen = self.still_generation;
        self.preview_dirty = false;
        self.preview_due = None;
        self.still_pending = true;
        if let Some(cid) = self.crop_edit {
            let Some(idx) = self.project.video_index(cid) else { return };
            let Some(clip) = self.project.video_clips.get(idx) else { return };
            let Some(asset) = self.project.asset(clip.asset_id).cloned() else { return };
            if !asset.exists() {
                self.crop_source_error = Some(format!("素材文件不存在：{}", asset.name));
                return;
            }
            let layout = self.project.video_layout();
            let auto_time = if asset.kind == MediaKind::Image {
                0.0
            } else {
                let s = layout.starts[idx];
                let e = s + layout.natural[idx];
                if self.playhead + 1e-6 >= s && self.playhead < e {
                    self.project.clip_source_time(idx, &layout, self.playhead)
                } else {
                    clip.src_in
                }
            };
            // Once a frame is chosen, ratio/box edits reuse that exact source time.
            let time = self.crop_locked_time.unwrap_or(auto_time);
            let (w, h) = crate::util::fit_dims(asset.width.max(2), asset.height.max(2), 960, 960);
            self.crop_source_clip = Some(cid);
            self.crop_frame_time = time;
            self.crop_source_error = None;
            self.still_worker.submit(StillJob {
                generation: gen,
                spec: StillSpec::SourceFrame { asset, time, w, h, ffmpeg: ff },
            });
        } else {
            let (w, h) = preview_canvas_dims(self.project.canvas_w, self.project.canvas_h);
            self.still_worker.submit(StillJob {
                generation: gen,
                spec: StillSpec::Composition {
                    project: Box::new(self.project.clone()),
                    time: self.playhead,
                    w,
                    h,
                    ffmpeg: ff,
                },
            });
        }
    }

    /// Source time of the frame currently under the playhead, for the crop anchor clip.
    fn crop_source_time_for_playhead(&self, cid: u64) -> Option<f64> {
        let idx = self.project.video_index(cid)?;
        let clip = self.project.video_clips.get(idx)?;
        let asset = self.project.asset(clip.asset_id)?;
        if asset.kind == MediaKind::Image {
            return Some(0.0);
        }
        let layout = self.project.video_layout();
        let s = layout.starts[idx];
        let e = s + layout.natural[idx];
        Some(if self.playhead + 1e-6 >= s && self.playhead < e {
            self.project.clip_source_time(idx, &layout, self.playhead)
        } else {
            clip.src_in
        })
    }

    pub fn request_crop_source_if_needed(&mut self) {
        if let Some(cid) = self.crop_edit {
            let frame_changed = self
                .crop_locked_time
                .map(|t| (self.crop_frame_time - t).abs() > 1e-3)
                .unwrap_or(false);
            if !self.still_pending
                && (self.crop_source_clip != Some(cid) || frame_changed)
                && !self.crop_source_error.as_ref().map(|e| e.contains("素材文件不存在")).unwrap_or(false)
            {
                self.request_still_now();
            }
        }
    }

    fn poll_still(&mut self, ctx: &Context) {
        while let Some(res) = self.still_worker.try_recv() {
            if res.generation != self.still_generation {
                continue;
            }
            self.still_pending = false;
            match res.frame {
                Ok(frame) => {
                    let img = egui::ColorImage::from_rgb([frame.w as usize, frame.h as usize], &frame.rgb);
                    if res.source_mode {
                        if self.crop_source_tex.is_some() && self.crop_source_clip == self.crop_edit {
                            if let Some(t) = self.crop_source_tex.as_mut() {
                                t.set(img, TextureOptions::LINEAR);
                            }
                        } else {
                            self.crop_source_tex =
                                Some(ctx.load_texture(format!("crop_source_{}", res.generation), img, TextureOptions::LINEAR));
                        }
                        self.crop_source_error = None;
                    } else {
                        if let Some(t) = self.preview_tex.as_mut() {
                            t.set(img, TextureOptions::LINEAR);
                        } else {
                            self.preview_tex = Some(ctx.load_texture("preview", img, TextureOptions::LINEAR));
                        }
                        self.preview_error = None;
                    }
                }
                Err(e) => {
                    if res.source_mode {
                        self.crop_source_error = Some(e);
                    } else {
                        self.preview_error = Some(e);
                    }
                }
            }
        }
    }

    // ---------------- Playback ----------------

    pub fn toggle_play(&mut self, ctx: &Context) {
        if self.playing {
            self.stop_playback();
            return;
        }
        if let Some(cid) = self.crop_edit {
            let _ = cid;
            self.toast("请先完成裁剪");
            return;
        }
        let total = self.project.total_duration();
        if total <= 0.03 {
            self.toast("时间线为空，先添加素材");
            return;
        }
        let Some(ff) = self.ffmpeg_required() else { return };
        if self.playhead >= total - 0.03 {
            self.playhead = 0.0;
        }
        self.stop_playback();
        self.still_generation += 1;
        self.still_pending = false;
        let (w, h) = preview_canvas_dims(self.project.canvas_w, self.project.canvas_h);
        let ctx2 = ctx.clone();
        let audio_format = self.audio.as_ref().map(|a| a.format());
        let handle = preview::start_playback(self.project.clone(), self.playhead, w, h, ff, audio_format, move || ctx2.request_repaint());
        self.play_handle = Some(handle);
        self.playing = true;
        self.buffering = true;
        self.preview_error = None;
        self.preview_dirty = false;
        self.preview_due = None;
        ctx.request_repaint();
    }

    pub fn stop_playback(&mut self) {
        if let Some(h) = self.play_handle.take() {
            h.cancel();
        }
        if let Some(a) = &self.audio {
            a.stop();
        }
        let was = self.playing || self.buffering;
        self.playing = false;
        self.buffering = false;
        if was {
            self.queue_preview(35);
        }
    }

    fn set_preview_frame(&mut self, ctx: &Context, frame: PreviewFrame) {
        let img = egui::ColorImage::from_rgb([frame.w as usize, frame.h as usize], &frame.rgb);
        if let Some(t) = self.preview_tex.as_mut() {
            t.set(img, TextureOptions::LINEAR);
        } else {
            self.preview_tex = Some(ctx.load_texture("preview", img, TextureOptions::LINEAR));
        }
    }

    fn poll_playback(&mut self, ctx: &Context) {
        // Drain without keeping intermediate frames: when the UI was busy, only the newest frame is uploaded.
        let mut latest_frame: Option<(f64, PreviewFrame)> = None;
        let mut audio_samples: Option<Vec<f32>> = None;
        let mut ended: Option<Option<f64>> = None;
        let mut disconnected = false;
        if let Some(h) = &self.play_handle {
            loop {
                match h.rx.try_recv() {
                    Ok(PlayEvent::AudioReady { samples }) => {
                        audio_samples = Some(samples);
                    }
                    Ok(PlayEvent::Frame { time, frame }) => {
                        latest_frame = Some((time, frame));
                    }
                    Ok(PlayEvent::Ended { time }) => {
                        ended = Some(Some(time));
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        // Acknowledge first so the worker starts its clock, then start the prepared audio buffer right away.
        if let Some(samples) = audio_samples {
            if let Some(h) = &self.play_handle {
                let _ = h.ctrl_tx.send(PlayControl::StartNow);
            }
            if let Some(a) = &self.audio {
                let _ = a.play_preformatted(samples);
            }
        }
        if let Some((time, frame)) = latest_frame {
            self.set_preview_frame(ctx, frame);
            self.playhead = time;
            self.buffering = false;
        }
        if disconnected && self.playing && ended.is_none() {
            ended = Some(None);
        }
        if let Some(end_time) = ended {
            if self.playing || self.play_handle.is_some() {
                self.playing = false;
                self.buffering = false;
                self.play_handle = None;
                if let Some(a) = &self.audio {
                    a.stop();
                }
                if let Some(t) = end_time {
                    self.playhead = t.clamp(0.0, self.project.total_duration());
                }
                self.preview_dirty = true;
                self.preview_due = Some(Instant::now() + Duration::from_millis(60));
            }
        }
    }

    pub fn seek_to(&mut self, t: f64) {
        if self.playing {
            self.stop_playback();
        }
        let total = self.project.total_duration();
        self.playhead = clamp_f64(t, 0.0, total.max(0.0));
        self.queue_preview(30);
    }

    pub fn set_playhead_live(&mut self, t: f64) {
        let total = self.project.total_duration();
        self.playhead = clamp_f64(t, 0.0, total.max(0.0));
        if let Some(cid) = self.crop_edit {
            self.crop_locked_time = self.crop_source_time_for_playhead(cid);
        }
        // Live scrubbing: request the newest frame immediately; in-flight gating coalesces requests.
        self.queue_preview(0);
    }

    /// Select every clip/cue of a track (clicking its header label).
    pub fn select_all_in_track(&mut self, lane: TimelineLane) {
        if self.crop_edit.is_some() {
            self.exit_crop_edit();
        }
        match lane {
            TimelineLane::Video => {
                let ids: BTreeSet<u64> = self.project.video_clips.iter().map(|c| c.id).collect();
                if ids.is_empty() {
                    self.toast("画面轨暂无片段");
                    return;
                }
                self.selection = Selection::Video(ids);
                self.selection_anchor = self.project.video_clips.first().map(|c| c.id);
                self.focus_subtitle = false;
            }
            TimelineLane::Audio(track) => {
                let on_track = self.project.audio_clips_on_track(track);
                let ids: BTreeSet<u64> = on_track.iter().map(|c| c.id).collect();
                if ids.is_empty() {
                    self.toast(format!("音频 {} 轨暂无片段", track + 1));
                    return;
                }
                self.selection = Selection::Audio(ids);
                self.selection_anchor = on_track.first().map(|c| c.id);
                self.focus_subtitle = false;
            }
            TimelineLane::Subtitle => {
                let ids: BTreeSet<u64> = self.project.subtitles.iter().map(|c| c.id).collect();
                if ids.is_empty() {
                    self.toast("字幕轨暂无字幕");
                    return;
                }
                self.selection = Selection::Subtitles(ids);
                self.selection_anchor = self.project.subtitles.first().map(|c| c.id);
                self.focus_subtitle = false;
            }
        }
    }

    /// Set the project FPS and remember it as the default for new projects.
    pub fn set_fps(&mut self, fps: f32) {
        self.mutate("canvas_fps", true, move |p| p.fps = fps);
        self.settings.last_fps = Some(self.project.fps);
        self.settings.save();
    }

    pub fn step_frame(&mut self, dir: i32) {
        if self.crop_edit.is_some() {
            return;
        }
        if self.playing {
            self.stop_playback();
            return;
        }
        let total = self.project.total_duration();
        let step = 1.0 / self.project.fps.max(1.0) as f64;
        self.playhead = (self.playhead + dir as f64 * step).clamp(0.0, total);
        self.queue_preview(12);
    }

    // ---------------- Crop editing ----------------

    /// Zoom the timeline while keeping the playhead at the same screen position.
    pub fn zoom_timeline(&mut self, new_pps: f32) {
        let old = self.pps;
        let p = new_pps.clamp(MIN_PPS, MAX_PPS);
        self.pps = p;
        let delta = self.playhead.max(0.0) as f32 * (p - old);
        self.timeline_scroll_override = Some((self.timeline_scroll_x + delta).max(0.0));
    }

    fn begin_crop_edit(&mut self, ids: BTreeSet<u64>, anchor: u64, ctx: &Context) {
        if self.playing {
            self.stop_playback();
        }
        if self.project.video_index(anchor).is_none() || ids.is_empty() {
            return;
        }
        self.crop_cancel_snapshot = Some(self.project.clone());
        self.crop_edit = Some(anchor);
        self.crop_edit_ids = ids;
        self.crop_drag = None;
        self.crop_drag_frame = None;
        self.crop_source_clip = None;
        self.crop_frame_time = -1.0;
        self.crop_locked_time = self.crop_source_time_for_playhead(anchor);
        self.crop_source_error = None;
        if let Some(t) = self.crop_source_tex.take() {
            self.trash_textures.push(t);
        }
        self.preview_dirty = false;
        self.preview_due = None;
        self.blur_focus(ctx);
        self.still_generation += 1; // invalidate any in-flight composition still
        self.request_still_now();
    }

    pub fn enter_crop_edit(&mut self, clip_id: u64, ctx: &Context) {
        if self.project.video_index(clip_id).is_none() {
            return;
        }
        self.selection = Selection::Video(BTreeSet::from([clip_id]));
        self.selection_anchor = Some(clip_id);
        self.begin_crop_edit(BTreeSet::from([clip_id]), clip_id, ctx);
    }

    /// Enter crop editing for several selected picture clips: the same relative crop box applies to all of them.
    pub fn enter_crop_edit_batch(&mut self, ids: &BTreeSet<u64>, ctx: &Context) {
        let valid: BTreeSet<u64> = self.project.video_clips.iter().filter(|c| ids.contains(&c.id)).map(|c| c.id).collect();
        if valid.is_empty() {
            return;
        }
        let anchor = self
            .crop_edit
            .filter(|id| valid.contains(id))
            .or_else(|| self.project.video_clips.iter().find(|c| valid.contains(&c.id)).map(|c| c.id))
            .unwrap();
        if valid.len() == 1 {
            self.selection = Selection::Video(valid.clone());
            self.selection_anchor = Some(anchor);
        }
        self.begin_crop_edit(valid, anchor, ctx);
    }

    /// Confirm crop: keep the source-frame selection as-is; the canvas is untouched.
    pub fn exit_crop_edit(&mut self) {
        if self.crop_edit.take().is_some() {
            self.crop_edit_ids.clear();
            self.crop_drag = None;
            self.crop_drag_frame = None;
            self.drag_snapshot = None;
            self.crop_source_clip = None;
            self.crop_locked_time = None;
            self.crop_cancel_snapshot = None;
            if let Some(t) = self.crop_source_tex.take() {
                self.trash_textures.push(t);
            }
            self.still_generation += 1;
            self.still_pending = false;
            self.preview_dirty = true;
            self.preview_due = Some(Instant::now());
        }
    }

    /// Discard everything changed since entering crop mode and leave it.
    pub fn cancel_crop_edit(&mut self) {
        if self.crop_edit.take().is_some() {
            if let Some(project) = self.crop_cancel_snapshot.take() {
                self.project = project;
                self.dirty = true;
            }
            self.crop_edit_ids.clear();
        self.crop_drag = None;
        self.crop_drag_frame = None;
        self.drag_snapshot = None;
            self.crop_source_clip = None;
            self.crop_locked_time = None;
            if let Some(t) = self.crop_source_tex.take() {
                self.trash_textures.push(t);
            }
            self.still_generation += 1;
            self.still_pending = false;
            self.preview_dirty = true;
            self.preview_due = Some(Instant::now());
        }
    }

    /// Clips affected by crop ratio/reset: the active crop batch, otherwise all selected picture clips.
    pub fn crop_targets(&self) -> BTreeSet<u64> {
        if self.crop_edit.is_some() {
            if !self.crop_edit_ids.is_empty() {
                return self.crop_edit_ids.clone();
            }
            if let Some(cid) = self.crop_edit {
                return BTreeSet::from([cid]);
            }
        }
        match &self.selection {
            Selection::Video(ids) => ids
                .iter()
                .copied()
                .filter(|id| self.project.video_index(*id).is_some())
                .collect(),
            _ => BTreeSet::new(),
        }
    }

    pub fn set_crop_ratio(&mut self, key: &str) {
        let targets = self.crop_targets();
        if targets.is_empty() {
            return;
        }
        let asset_dims: HashMap<u64, (u32, u32)> = self
            .project
            .assets
            .iter()
            .map(|a| (a.id, (a.width, a.height)))
            .collect();
        let tag = format!("crop_ratio:{targets:?}");
        self.mutate(&tag, true, move |p| {
            for c in p.video_clips.iter_mut() {
                if !targets.contains(&c.id) {
                    continue;
                }
                c.crop_ratio = key.to_string();
                let (aw, ah) = asset_dims.get(&c.asset_id).copied().unwrap_or((16, 9));
                let boxed = crop::frame_box_for_key(key, aw, ah);
                c.crop = if boxed.is_full() { None } else { Some(boxed) };
            }
        });
    }

    /// Apply a dragged source-frame selection after release.
    pub fn commit_crop_frame(&mut self, frame: Crop) {
        let targets = self.crop_targets();
        if targets.is_empty() {
            return;
        }
        let frame = frame.clamped();
        let tag = format!("crop_frame_commit:{targets:?}");
        self.mutate(&tag, true, move |p| {
            for c in p.video_clips.iter_mut() {
                if targets.contains(&c.id) {
                    c.crop = if frame.is_full() { None } else { Some(frame) };
                }
            }
        });
    }

    pub fn reset_crop(&mut self) {
        let targets = self.crop_targets();
        if targets.is_empty() {
            return;
        }
        let tag = format!("crop_reset:{targets:?}");
        self.mutate(&tag, true, |p| {
            for c in p.video_clips.iter_mut() {
                if targets.contains(&c.id) {
                    c.crop = None;
                    c.crop_ratio = "自由".to_string();
                }
            }
        });
    }

    // ---------------- Timeline editing operations ----------------

    pub fn drop_asset_on_video(&mut self, asset_id: u64, time: f64) -> bool {
        let Some(asset) = self.project.asset(asset_id).cloned() else { return false };
        if asset.kind == MediaKind::Audio {
            self.toast("音频素材只能放到音频轨");
            return false;
        }
        if !asset.exists() {
            self.toast(format!("素材文件不存在：{}", asset.name));
            return false;
        }
        let layout = self.project.video_layout();
        let mut index = 0usize;
        for i in 0..self.project.video_clips.len() {
            let center = layout.starts[i] + layout.natural[i] * 0.5;
            if center < time {
                index = i + 1;
            }
        }
        if self.crop_edit.is_some() {
            self.crop_edit = None;
            self.crop_edit_ids.clear();
            self.crop_source_clip = None;
            if let Some(t) = self.crop_source_tex.take() {
                self.trash_textures.push(t);
            }
        }
        let mut new_id = None;
        self.mutate("drop_video", true, |p| {
            new_id = p.insert_video_clip(asset_id, index);
        });
        if let Some(id) = new_id {
            self.selection = Selection::Video(BTreeSet::from([id]));
            self.selection_anchor = Some(id);
            self.queue_preview(10);
            self.toast(format!("已添加到画面轨：{}", asset.name));
            true
        } else {
            false
        }
    }

    pub fn add_audio_track(&mut self) {
        let mut added = None;
        self.mutate("add_audio_track", true, |p| added = p.add_audio_track());
        if let Some(t) = added {
            let name = self.project.audio_tracks[t].name.clone();
            self.toast(format!("已添加「{name}」"));
        } else {
            self.toast(format!("最多支持 {} 条音频轨", MAX_AUDIO_TRACKS));
        }
    }

    pub fn remove_audio_track(&mut self, track: usize) {
        if self.project.audio_track_count() <= 1 {
            self.toast("至少保留一条音频轨");
            return;
        }
        let name = self.project.audio_tracks.get(track).map(|t| t.name.clone()).unwrap_or_default();
        let mut removed = false;
        self.mutate("remove_audio_track", true, |p| removed = p.remove_audio_track(track));
        if removed {
            self.toast(format!("已删除「{name}」及其片段"));
        }
    }

    pub fn rename_audio_track(&mut self, track: usize, name: &str) {
        let mut ok = false;
        self.mutate("rename_audio_track", true, |p| ok = p.rename_audio_track(track, name));
        if ok {
            self.toast(format!("已重命名为「{}」", name.trim()));
        }
    }

    pub fn drop_asset_on_audio(&mut self, asset_id: u64, time: f64, track: usize) -> bool {
        let Some(asset) = self.project.asset(asset_id).cloned() else { return false };
        if asset.kind != MediaKind::Audio {
            self.toast("音频轨仅支持音频素材");
            return false;
        }
        if !asset.exists() {
            self.toast(format!("素材文件不存在：{}", asset.name));
            return false;
        }
        // The caller already snapped the drop position with the current zoom-dependent threshold.
        let start = time.clamp(0.0, 24.0 * 3600.0);
        let mut new_id = None;
        self.mutate("drop_audio", true, |p| {
            new_id = p.insert_audio_clip(asset_id, start, track);
        });
        if let Some(id) = new_id {
            self.selection = Selection::Audio(BTreeSet::from([id]));
            self.selection_anchor = Some(id);
            self.queue_preview(10);
            self.toast(format!("已添加到音频 {} 轨：{}", track + 1, asset.name));
            true
        } else {
            false
        }
    }

    pub fn start_tts_generation(&mut self) {
        if self.tts_handle.is_some() {
            self.toast("台词音频正在生成中");
            return;
        }
        let Some(ffmpeg) = self.ffmpeg.clone() else {
            self.ffmpeg_required();
            return;
        };
        let mut cues: Vec<TtsCue> = self
            .project
            .subtitles
            .iter()
            .filter_map(|c| {
                let text = crate::util::single_line(&c.text).trim().to_string();
                (!text.is_empty()).then(|| TtsCue { text, start: c.start })
            })
            .collect();
        cues.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        if cues.is_empty() {
            self.toast("字幕轨没有可配音的台词");
            return;
        }
        if self.tts_engine.is_none() {
            match TtsEngine::spawn(self.tts_tx.clone(), self.ctx.clone()) {
                Ok(engine) => self.tts_engine = Some(engine),
                Err(e) => {
                    self.toast(format!("启动 Spark-TTS 失败：{e}"));
                    return;
                }
            }
        }
        let handle = match self.tts_engine.as_mut().unwrap().start_batch(self.settings.tts.clone(), cues.clone(), ffmpeg) {
            Ok(h) => h,
            Err(e) => {
                self.tts_engine = None;
                self.toast(format!("启动 Spark-TTS 失败：{e}"));
                return;
            }
        };
        self.push_undo_snapshot();
        let target_track = self.project.add_named_audio_track("台词配音");
        self.project.clear_audio_track(target_track);
        self.project.validate();
        self.tts_target_track = Some(target_track);
        self.dirty = true;
        self.tts_handle = Some(handle);
        self.tts_progress = Some((0, cues.len(), "启动 Spark-TTS 推理进程".into()));
        self.toast(format!("开始生成 {} 句台词音频", cues.len()));
    }

    pub fn cancel_tts_generation(&mut self) {
        if let Some(h) = self.tts_handle.take() {
            h.cancel();
        }
        if let Some(engine) = self.tts_engine.take() {
            engine.cancel();
        }
        self.tts_progress = None;
        self.toast("已取消台词音频生成");
    }

    /// Release the Spark-TTS model held by the inference worker.
    pub fn unload_tts_model(&mut self) {
        if let Some(h) = self.tts_handle.take() {
            h.cancel();
            self.tts_engine = None;
            self.tts_progress = None;
            self.toast("已终止生成并卸载 TTS 模型");
            return;
        }
        let Some(engine) = self.tts_engine.as_ref() else {
            self.toast("TTS 模型未加载");
            return;
        };
        match engine.unload(std::time::Duration::from_secs(30)) {
            Ok(()) => self.toast("已卸载 TTS 模型"),
            Err(e) => {
                self.tts_engine = None;
                self.toast(format!("卸载 TTS 模型失败：{e}"));
            }
        }
    }

    fn poll_tts(&mut self, ctx: &Context) {
        let mut events = Vec::new();
        while events.len() < 8 {
            match self.tts_rx.try_recv() {
                Ok(ev) => events.push(ev),
                Err(_) => break,
            }
        }
        if !events.is_empty() {
            ctx.request_repaint();
        }
        for ev in events {
            match ev {
                TtsEvent::Started { total } => {
                    self.tts_progress = Some((0, total, "正在加载 Spark-TTS 模型".into()));
                }
                TtsEvent::Generated { index, total, cue, mut asset, waveform } => {
                    let aid = if let Some(existing) = self.project.assets.iter().find(|a| a.path == asset.path) {
                        existing.id
                    } else {
                        asset.id = self.project.new_id();
                        let aid = asset.id;
                        self.project.assets.push(asset);
                        if let Some(w) = waveform {
                            self.waveforms.insert(aid, w);
                        }
                        aid
                    };
                    let track = self.tts_target_track.unwrap_or(0);
                    // Keep the project inspector (and its progress bar) visible while generating.
                    let _ = self.project.insert_audio_clip(aid, cue.start, track);
                    self.dirty = true;
                    let short: String = cue.text.chars().take(24).collect();
                    self.tts_progress = Some((index + 1, total, format!("已生成：{short}")));
                    self.queue_preview(60);
                }
                TtsEvent::Error { index, message } => {
                    self.toast(format!("第 {} 句：{message}", index + 1));
                }
                TtsEvent::Done { succeeded, failed, cancelled } => {
                    self.tts_handle = None;
                    if cancelled {
                        self.tts_engine = None;
                    }
                    self.tts_progress = None;
                    self.queue_preview(10);
                    let msg = if cancelled {
                        format!("已取消，生成 {succeeded} 段台词音频")
                    } else {
                        format!("台词音频生成完成：成功 {succeeded} 段，失败 {failed} 段")
                    };
                    self.toast(msg);
                }
            }
        }
    }

    pub fn add_asset_to_timeline(&mut self, asset_id: u64) {
        let Some(a) = self.project.asset(asset_id) else { return };
        if a.kind == MediaKind::Audio {
            let t = self.project.audio_end();
            self.drop_asset_on_audio(asset_id, t, 0);
        } else {
            let t = self.project.total_duration() + 1.0e6;
            self.drop_asset_on_video(asset_id, t);
        }
    }

    pub fn find_split_target(&self) -> Option<usize> {
        let layout = self.project.video_layout();
        let t = self.playhead;
        let ok = |i: usize| -> bool {
            let s = layout.starts[i];
            let d = layout.natural[i];
            t > s + MIN_CLIP_DUR + 1e-4 && t < s + d - MIN_CLIP_DUR - 1e-4
        };
        if let Selection::Video(ids) = &self.selection {
            for id in ids {
                if let Some(i) = self.project.video_index(*id) {
                    if ok(i) {
                        return Some(i);
                    }
                }
            }
        }
        (0..self.project.video_clips.len()).find(|i| ok(*i))
    }

    pub fn can_split(&self) -> bool {
        self.find_split_target().is_some()
    }

    pub fn split_at_playhead(&mut self) {
        if self.crop_edit.is_some() {
            self.toast("请先完成裁剪");
            return;
        }
        let Some(idx) = self.find_split_target() else {
            self.toast("播放头不在可分割的片段内");
            return;
        };
        let t = self.playhead;
        let mut new_id = None;
        self.mutate("split", true, |p| {
            new_id = p.split_video_clip(idx, t);
        });
        if let Some(id) = new_id {
            self.selection = Selection::Video(BTreeSet::from([id]));
            self.selection_anchor = Some(id);
            self.queue_preview(10);
            self.toast("已分割片段");
        } else {
            self.toast("此处无法分割片段");
        }
    }

    pub fn delete_selection(&mut self) {
        match self.selection.clone() {
            Selection::Video(ids) => {
                if ids.is_empty() {
                    return;
                }
                let n = ids.len();
                if self.crop_edit.map(|id| ids.contains(&id)).unwrap_or(false) || self.crop_edit_ids.iter().any(|id| ids.contains(id)) {
                    self.exit_crop_edit();
                }
                self.mutate("delete_video", true, |p| p.delete_video_clips(&ids));
                self.selection = Selection::None;
                self.toast(format!("已删除 {n} 个画面片段"));
            }
            Selection::Audio(ids) => {
                if ids.is_empty() {
                    return;
                }
                let n = ids.len();
                self.mutate("delete_audio", true, |p| p.delete_audio_clips(&ids));
                self.selection = Selection::None;
                self.toast(format!("已删除 {n} 个音频片段"));
            }
            Selection::Subtitles(ids) => {
                if ids.is_empty() {
                    return;
                }
                let n = ids.len();
                self.mutate("delete_subtitle", true, |p| {
                    for id in &ids {
                        p.delete_subtitle(*id);
                    }
                });
                self.selection = Selection::None;
                self.toast(format!("已删除 {n} 条字幕"));
            }
            Selection::Transition(left_id) => {
                self.mutate("remove_transition", true, |p| {
                    if let Some(c) = p.video_clips.iter_mut().find(|c| c.id == left_id) {
                        c.transition_out = None;
                    }
                });
                self.toast("已移除转场");
            }
            Selection::None => {}
        }
    }

    pub fn duplicate_selection(&mut self) {
        match self.selection.clone() {
            Selection::Video(ids) => {
                if ids.is_empty() {
                    return;
                }
                let mut created = Vec::new();
                self.mutate("dup_video", true, |p| created = p.duplicate_video_clips(&ids));
                if !created.is_empty() {
                    self.selection = Selection::Video(created.iter().copied().collect());
                    self.selection_anchor = created.last().copied();
                    self.queue_preview(10);
                    self.toast("已复制片段");
                }
            }
            Selection::Audio(ids) => {
                if ids.is_empty() {
                    return;
                }
                let mut created = Vec::new();
                self.mutate("dup_audio", true, |p| created = p.duplicate_audio_clips(&ids));
                if !created.is_empty() {
                    self.selection = Selection::Audio(created.iter().copied().collect());
                    self.selection_anchor = created.last().copied();
                    self.queue_preview(10);
                    self.toast("已复制音频片段");
                }
            }
            Selection::Subtitles(ids) => {
                if ids.is_empty() {
                    return;
                }
                let mut order: Vec<(f64, u64)> = self
                    .project
                    .subtitles
                    .iter()
                    .filter(|c| ids.contains(&c.id))
                    .map(|c| (c.start, c.id))
                    .collect();
                order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                let mut created: Vec<u64> = Vec::new();
                self.mutate("dup_subtitle", true, |p| {
                    for (_, cid) in &order {
                        let Some(c) = p.subtitles.iter().find(|q| q.id == *cid).cloned() else { continue };
                        let dur = c.end - c.start;
                        let t = c.end;
                        let mut cursor = t + dur;
                        for q in p.subtitles.iter_mut() {
                            if q.start >= t - 1e-9 && q.start < cursor - 1e-9 {
                                let d = q.end - q.start;
                                q.start = cursor;
                                q.end = q.start + d;
                                cursor = q.end;
                            }
                        }
                        let new_id = p.new_id();
                        p.subtitles.push(SubtitleCue { id: new_id, start: t, end: t + dur, text: c.text.clone(), position: c.position });
                        created.push(new_id);
                    }
                });
                if !created.is_empty() {
                    self.selection = Selection::Subtitles(created.iter().copied().collect());
                    self.selection_anchor = created.last().copied();
                    // Only focus the text box when a single cue was duplicated; multi-select has no text box.
                    self.focus_subtitle = created.len() == 1;
                    self.queue_preview(10);
                    self.toast(format!("已复制 {} 条字幕", created.len()));
                }
            }
            _ => {}
        }
    }

    pub fn add_subtitle_at_playhead(&mut self) {
        if self.crop_edit.is_some() {
            self.toast("请先完成裁剪");
            return;
        }
        let t = self.playhead;
        if let Some(existing) = self
            .project
            .subtitles
            .iter()
            .find(|c| t + 1e-9 >= c.start && t < c.end - 1e-9)
            .map(|c| c.id)
        {
            self.selection = Selection::Subtitles(BTreeSet::from([existing]));
            self.selection_anchor = Some(existing);
            self.focus_subtitle = true;
            self.toast("播放头位置已有字幕，已选中该字幕");
            return;
        }
        let mut id = 0;
        self.mutate("add_subtitle", true, |p| {
            id = p.insert_subtitle_at(t);
        });
        self.selection = Selection::Subtitles(BTreeSet::from([id]));
        self.selection_anchor = Some(id);
        self.focus_subtitle = true;
        self.queue_preview(10);
        self.toast("已添加字幕，可在右侧编辑文字");
    }

    fn selection_speed_tag(&self) -> String {
        match &self.selection {
            Selection::Video(ids) => format!("speed_v_{:?}", ids),
            Selection::Audio(ids) => format!("speed_a_{:?}", ids),
            _ => "speed_none".to_string(),
        }
    }

    pub fn apply_speed_to_selection(&mut self, new_speed: f32) {
        let tag = self.selection_speed_tag();
        match self.selection.clone() {
            Selection::Video(ids) => {
                self.mutate(&tag, false, |p| {
                    let kinds: HashMap<u64, MediaKind> = p.assets.iter().map(|a| (a.id, a.kind)).collect();
                    for c in p.video_clips.iter_mut() {
                        if ids.contains(&c.id) && kinds.get(&c.asset_id) == Some(&MediaKind::Video) {
                            let max_s = (((c.src_out - c.src_in).max(0.0)) / crate::model::MIN_CLIP_DUR)
                                .clamp(MIN_SPEED as f64, MAX_SPEED as f64) as f32;
                            c.speed = new_speed.clamp(MIN_SPEED, max_s);
                        }
                    }
                    p.clamp_transitions();
                });
            }
            Selection::Audio(ids) => {
                self.mutate(&tag, false, |p| {
                    let mut shift_by_track = vec![0.0_f64; p.audio_track_count()];
                    let mut order: Vec<usize> = (0..p.audio_clips.len()).collect();
                    order.sort_by(|&a, &b| {
                        p.audio_clips[a]
                            .track
                            .cmp(&p.audio_clips[b].track)
                            .then_with(|| p.audio_clips[a].start.partial_cmp(&p.audio_clips[b].start).unwrap_or(std::cmp::Ordering::Equal))
                    });
                    for idx in order {
                        let c = &mut p.audio_clips[idx];
                        let track = c.track.min(shift_by_track.len().saturating_sub(1));
                        let shift = shift_by_track[track];
                        let old_dur = (c.src_out - c.src_in).max(0.0) / c.speed.max(MIN_SPEED) as f64;
                        let old_start = c.start;
                        let mut new_dur = old_dur;
                        if ids.contains(&c.id) {
                            let max_s = (((c.src_out - c.src_in).max(0.0)) / crate::model::MIN_CLIP_DUR)
                                .clamp(MIN_SPEED as f64, MAX_SPEED as f64) as f32;
                            c.speed = new_speed.clamp(MIN_SPEED, max_s);
                            new_dur = (c.src_out - c.src_in).max(0.0) / c.speed as f64;
                            Project::clamp_audio_fades(c);
                        }
                        c.start = (old_start + shift).max(0.0);
                        shift_by_track[track] += new_dur - old_dur;
                    }
                });
            }
            _ => {}
        }
    }

    // ---------------- Export ----------------

    pub fn start_export_dialog(&mut self, _ctx: &Context) {
        if self.export_handle.is_some() {
            self.toast("正在导出中，请稍候");
            return;
        }
        if self.dialog_rx.is_some() {
            self.toast("请先处理当前文件对话框");
            return;
        }
        if self.project.video_clips.is_empty() {
            self.modal_info("无法导出", "画面轨为空，请先将视频或图片素材拖入画面轨。");
            return;
        }
        let Some(_) = self.ffmpeg_required() else { return };
        if self.playing {
            self.stop_playback();
        }
        let default_name = format!("{}_剪辑.mp4", sanitize_filename(&self.project.name));
        let mut dir: Option<PathBuf> = None;
        if let Some(d) = &self.settings.export_dir {
            let p = Path::new(d);
            if p.is_dir() {
                dir = Some(p.to_path_buf());
            }
        }
        if dir.is_none() {
            dir = default_project_dir();
        }
        let rx = spawn_dialog(
            &self.ctx,
            move || async move {
                let mut dlg = rfd::AsyncFileDialog::new()
                    .add_filter("MP4 视频", &["mp4"])
                    .set_file_name(default_name.clone());
                if let Some(d) = dir {
                    dlg = dlg.set_directory(d);
                }
                dlg.save_file().await.map(|h| h.path().to_path_buf())
            },
            move |res, app, ctx| {
                let Some(mut path) = res else { return };
                let is_mp4 = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("mp4"))
                    .unwrap_or(false);
                if !is_mp4 {
                    path.set_extension("mp4");
                }
                if app.export_handle.is_some() {
                    app.toast("正在导出中，请稍候");
                    return;
                }
                let Some(ff) = app.ffmpeg_required() else { return };
                if app.project.video_clips.is_empty() {
                    app.modal_info("无法导出", "画面轨为空，请先将视频或图片素材拖入画面轨。");
                    return;
                }
                if let Some(dir) = path.parent() {
                    app.settings.export_dir = Some(dir.to_string_lossy().to_string());
                    app.settings.save();
                }
                let handle = export::start_export(app.project.clone(), path, ff);
                app.export_name = handle.dst.file_name().and_then(|n| n.to_str()).unwrap_or("输出.mp4").to_string();
                app.export_pct = 0.0;
                app.export_handle = Some(handle);
                ctx.request_repaint();
            },
        );
        self.dialog_rx = Some(rx);
    }

    pub fn cancel_export(&mut self) {
        if let Some(h) = &self.export_handle {
            h.cancel();
            self.toast("正在取消导出…");
        }
    }

    fn poll_export(&mut self, ctx: &Context) {
        let mut events = Vec::new();
        let mut disconnected = false;
        if let Some(h) = &self.export_handle {
            loop {
                match h.rx.try_recv() {
                    Ok(ev) => events.push(ev),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        for ev in events {
            match ev {
                ExportEvent::Progress(p) => {
                    self.export_pct = p;
                    ctx.request_repaint();
                }
                ExportEvent::Done(res) => {
                    self.export_handle = None;
                    ctx.request_repaint();
                    match res {
                        Ok(path) => {
                            self.export_pct = 100.0;
                            self.modal = Some(Modal::ExportSuccess { path });
                        }
                        Err(e) => {
                            if e == "已取消" {
                                self.toast("已取消导出");
                            } else {
                                self.modal_info("导出失败", e);
                            }
                        }
                    }
                }
            }
        }
        if disconnected && self.export_handle.is_some() {
            self.export_handle = None;
            self.modal_info("导出失败", "导出任务意外结束。");
        }
        if self.export_handle.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    // ---------------- SRT ----------------

    pub fn import_srt_dialog(&mut self) {
        if self.dialog_rx.is_some() {
            self.toast("请先处理当前文件对话框");
            return;
        }
        let dir = default_project_dir();
        let rx = spawn_dialog(
            &self.ctx,
            move || async move {
                let mut dlg = rfd::AsyncFileDialog::new().add_filter("SRT 字幕", &["srt"]);
                if let Some(d) = dir {
                    dlg = dlg.set_directory(d);
                }
                dlg.pick_file()
                    .await
                    .map(|h| h.path().to_path_buf())
            },
            |res, app, _ctx| {
                if let Some(path) = res {
                    app.import_srt_from_path(&path);
                }
            },
        );
        self.dialog_rx = Some(rx);
    }

    fn import_srt_from_path(&mut self, path: &Path) {
        match fs::read(path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                let parsed = srt::parse_srt(&text);
                if parsed.is_empty() {
                    self.modal_info("导入字幕失败", "没有在文件中解析到有效的字幕条目。");
                    return;
                }
                let count = parsed.len();
                self.mutate("import_srt", true, |p| {
                    p.subtitles.clear();
                    for mut cue in parsed {
                        cue.id = p.new_id();
                        p.subtitles.push(cue);
                    }
                });
                if let Some(first) = self.project.subtitles.first().map(|c| c.id) {
                    self.selection = Selection::Subtitles(BTreeSet::from([first]));
                    self.selection_anchor = Some(first);
                }
                self.queue_preview(10);
                self.toast(format!("已导入 {count} 条字幕"));
            }
            Err(e) => self.modal_info("导入字幕失败", format!("无法读取文件：{e}")),
        }
    }

    pub fn export_srt_dialog(&mut self) {
        if self.dialog_rx.is_some() {
            self.toast("请先处理当前文件对话框");
            return;
        }
        if self.project.subtitles.iter().all(|c| c.text.trim().is_empty()) {
            self.toast("当前没有可导出的字幕");
            return;
        }
        let name = format!("{}.srt", sanitize_filename(&self.project.name));
        let rx = spawn_dialog(
            &self.ctx,
            move || async move {
                rfd::AsyncFileDialog::new()
                    .add_filter("SRT 字幕", &["srt"])
                    .set_file_name(name.clone())
                    .save_file()
                    .await
                    .map(|h| h.path().to_path_buf())
            },
            |res, app, _ctx| {
                if let Some(mut path) = res {
                    if path.extension().is_none() {
                        path.set_extension("srt");
                    }
                    app.write_srt_to(&path);
                }
            },
        );
        self.dialog_rx = Some(rx);
    }

    fn write_srt_to(&mut self, path: &Path) {
        let content = srt::format_srt(&self.project.subtitles);
        match fs::write(path, content) {
            Ok(()) => self.toast("字幕已导出为 SRT"),
            Err(e) => self.modal_info("导出字幕失败", format!("无法写入文件：{e}")),
        }
    }

    // ---------------- Confirmation flows ----------------

    pub fn request_new_project(&mut self) {
        if self.dirty {
            self.modal = Some(Modal::Confirm { action: ConfirmAction::NewProject });
        } else {
            self.new_project();
        }
    }

    pub fn request_open_project(&mut self) {
        if self.dirty {
            self.modal = Some(Modal::Confirm { action: ConfirmAction::OpenProject });
        } else {
            self.open_project_dialog_direct();
        }
    }

    pub fn execute_confirm_action(&mut self, action: ConfirmAction, ctx: &Context) {
        match action {
            ConfirmAction::Exit => {
                if let Some(h) = &self.export_handle {
                    h.cancel();
                }
                self.export_handle = None;
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ConfirmAction::NewProject => self.new_project(),
            ConfirmAction::OpenProject => self.open_project_dialog_direct(),
        }
    }

    pub fn open_folder_for(path: &Path) {
        let mut cmd = std::process::Command::new("explorer.exe");
        if path.is_file() {
            cmd.arg("/select,").arg(path);
        } else if let Some(parent) = path.parent() {
            cmd.arg(parent);
        } else {
            cmd.arg(path);
        }
        let _ = cmd.spawn();
    }

    // ---------------- Keyboard shortcuts ----------------

    fn handle_shortcuts(&mut self, ctx: &Context) {
        if self.modal.is_some() {
            return;
        }
        let typing = ctx.wants_keyboard_input();
        let (cmd, shift, keys) = ctx.input(|i| {
            let mut keys = Vec::new();
            for k in [
                egui::Key::S, egui::Key::O, egui::Key::N, egui::Key::E, egui::Key::Z, egui::Key::Y, egui::Key::B, egui::Key::D,
                egui::Key::Delete, egui::Key::Backspace, egui::Key::Space, egui::Key::ArrowLeft, egui::Key::ArrowRight,
                egui::Key::Home, egui::Key::End, egui::Key::Escape, egui::Key::Plus, egui::Key::Equals, egui::Key::Minus,
                egui::Key::Enter,
            ] {
                if i.key_pressed(k) {
                    keys.push(k);
                }
            }
            (i.modifiers.command, i.modifiers.shift, keys)
        });
        // Ctrl combos that are safe even while typing in a text field.
        for k in &keys {
            match (*k, cmd, shift) {
                (egui::Key::S, true, false) => {
                    self.request_save(None);
                }
                (egui::Key::S, true, true) => {
                    self.request_save_as(None);
                }
                (egui::Key::O, true, _) => self.request_open_project(),
                (egui::Key::N, true, _) => self.request_new_project(),
                (egui::Key::E, true, _) => self.start_export_dialog(ctx),
                _ => {}
            }
        }
        if cmd && keys.iter().any(|k| matches!(k, egui::Key::S | egui::Key::O | egui::Key::N | egui::Key::E)) {
            return;
        }
        if typing {
            return;
        }
        for k in keys {
            match (k, cmd, shift) {
                (egui::Key::Z, true, false) => self.undo(),
                (egui::Key::Z, true, true) | (egui::Key::Y, true, _) => self.redo(),
                (egui::Key::B, true, _) => self.split_at_playhead(),
                (egui::Key::D, true, _) => self.duplicate_selection(),
                (egui::Key::Delete, false, _) | (egui::Key::Backspace, false, _) => self.delete_selection(),
                (egui::Key::Space, false, _) => self.toggle_play(ctx),
                (egui::Key::ArrowLeft, false, _) => self.step_frame(-1),
                (egui::Key::ArrowRight, false, _) => self.step_frame(1),
                (egui::Key::Home, false, _) => self.seek_to(0.0),
                (egui::Key::End, false, _) => self.seek_to(self.project.total_duration()),
                (egui::Key::Escape, false, _) => {
                    if self.crop_edit.is_some() {
                        self.exit_crop_edit();
                    } else if self.dragging_asset.is_some() {
                        self.dragging_asset = None;
                    } else {
                        self.selection = Selection::None;
                    }
                }
                (egui::Key::Plus, false, _) | (egui::Key::Equals, false, _) => {
                    self.pps = (self.pps * 1.2).clamp(MIN_PPS, MAX_PPS);
                }
                (egui::Key::Minus, false, _) => {
                    self.pps = (self.pps / 1.2).clamp(MIN_PPS, MAX_PPS);
                }
                (egui::Key::Enter, false, _) => {
                    if self.crop_edit.is_none() {
                        if let Selection::Video(ids) = &self.selection {
                            let ids = ids.clone();
                            if ids.len() == 1 {
                                self.enter_crop_edit(*ids.iter().next().unwrap(), ctx);
                            } else if !ids.is_empty() {
                                self.enter_crop_edit_batch(&ids, ctx);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_close_request(&mut self, ctx: &Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.allow_close {
                if let Some(h) = &self.export_handle {
                    h.cancel();
                }
                return;
            }
            let needs_confirm = self.dirty || self.export_handle.is_some() || self.playing;
            if needs_confirm {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.modal = Some(Modal::Confirm { action: ConfirmAction::Exit });
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        if dropped.len() == 1 && dropped[0].extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("fcut")).unwrap_or(false) {
            if self.dirty {
                self.toast("当前工程有未保存的修改，请先保存后再打开工程文件");
            } else {
                self.load_project_from(&dropped[0]);
            }
            return;
        }
        self.import_files(dropped);
    }
}

pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "未命名工程".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Snap a timeline time to nearby clip edges, playhead, zero and grid lines.
pub fn snap_time(project: &Project, t: f64, enabled: bool, exclude_id: Option<u64>, threshold_sec: f64) -> f64 {
    let t = t.max(0.0);
    if !enabled {
        return t;
    }
    let mut candidates: Vec<f64> = vec![0.0];
    let layout = project.video_layout();
    for i in 0..project.video_clips.len() {
        if Some(project.video_clips[i].id) == exclude_id {
            continue;
        }
        candidates.push(layout.starts[i]);
        candidates.push(layout.starts[i] + layout.natural[i]);
    }
    for c in &project.audio_clips {
        if Some(c.id) == exclude_id {
            continue;
        }
        candidates.push(c.start);
        candidates.push(project.audio_clip_end(c));
    }
    for c in &project.subtitles {
        if Some(c.id) == exclude_id {
            continue;
        }
        candidates.push(c.start);
        candidates.push(c.end);
    }
    let total = project.total_duration();
    if total > 0.0 {
        candidates.push(total);
    }
    // 1-second grid.
    let grid = (t.round() - t).abs();
    let mut best = t;
    let mut best_d = threshold_sec.max(0.0);
    for c in candidates {
        let d = (t - c).abs();
        if d < best_d {
            best_d = d;
            best = c;
        }
    }
    if grid < best_d {
        best = t.round();
    }
    best.max(0.0)
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        // Handles moved here were painted in the previous frame, which has already been submitted.
        self.trash_textures.clear();
        if !self.positioned {
            self.positioned = true;
            let (mon, outer) = ctx.input(|i| {
                let vp = i.viewport();
                (vp.monitor_size, vp.outer_rect)
            });
            if let Some(mon) = mon {
                let ow = outer.map(|r| r.width()).unwrap_or(1440.0);
                let oh = outer.map(|r| r.height()).unwrap_or(920.0);
                if mon.x > ow + 20.0 && mon.y > oh + 20.0 {
                    let pos = egui::pos2(((mon.x - ow) * 0.5).max(0.0), ((mon.y - oh) * 0.5 - 12.0).max(0.0));
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                }
            }
        }
        self.handle_close_request(ctx);
        self.poll_dialog(ctx);
        self.handle_dropped_files(ctx);
        self.poll_media(ctx);
        self.poll_still(ctx);
        self.poll_playback(ctx);
        self.poll_export(ctx);
        self.poll_tts(ctx);

        if self.crop_edit.is_some() {
            self.request_crop_source_if_needed();
        }
        // At most one still decode runs at a time; newer changes simply update preview_due/preview_dirty
        // and are picked up as soon as the worker returns.
        if self.preview_dirty && self.crop_edit.is_none() && !self.playing && !self.still_pending {
            if let Some(due) = self.preview_due {
                if Instant::now() >= due {
                    self.request_still_now();
                }
            }
        }
        self.handle_shortcuts(ctx);

        crate::interfaces::top_bar::show(ctx, self);
        crate::interfaces::timeline::show(ctx, self);
        egui::SidePanel::left("library_panel")
            .exact_width(248.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(14.0, 12.0)))
            .show(ctx, |ui| crate::interfaces::library::show(ui, self));
        egui::SidePanel::right("inspector_panel")
            .exact_width(320.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(16.0, 12.0)))
            .show(ctx, |ui| crate::interfaces::inspector::show(ui, self));
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(theme::BG).inner_margin(egui::Margin::same(0.0)))
            .show(ctx, |ui| crate::interfaces::preview_panel::show(ui, self));

        crate::interfaces::library::draw_drag_ghost(ctx, self);
        crate::interfaces::dialogs::show(ctx, self);

        if let Some((_, t)) = &self.toast {
            let age = t.elapsed();
            if age > Duration::from_millis(2800) {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(2800) - age);
            }
        }
        // Keep repainting smoothly while dragging from the library.
        if self.dragging_asset.is_some() {
            ctx.request_repaint();
        }
    }
}
