use crate::util::{clamp_f64, even};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

pub const MIN_SPEED: f32 = 0.1;
pub const MAX_SPEED: f32 = 10.0;
pub const MIN_CLIP_DUR: f64 = 0.2;
pub const MIN_TRANSITION: f64 = 0.1;
pub const MAX_TRANSITION: f64 = 3.0;
pub const MIN_IMAGE_DUR: f64 = 0.2;
pub const MAX_IMAGE_DUR: f64 = 120.0;
pub const DEFAULT_IMAGE_DUR: f64 = 5.0;
pub const MIN_SUBTITLE_DUR: f64 = 0.2;
pub const DEFAULT_SUBTITLE_DUR: f64 = 3.0;
pub const MAX_AUDIO_TRACKS: usize = 8;
pub const PROJECT_VERSION: u32 = 1;

pub const CANVAS_PRESETS: [(&str, u32, u32); 6] = [
    ("16:9", 1920, 1080),
    ("9:16", 1080, 1920),
    ("1:1", 1080, 1080),
    ("4:3", 1440, 1080),
    ("3:4", 1080, 1440),
    ("21:9", 1920, 822),
];
pub const FPS_PRESETS: [f32; 5] = [24.0, 25.0, 30.0, 50.0, 60.0];
pub const CROP_RATIOS: [&str; 8] = ["自由", "原始", "1:1", "9:16", "16:9", "4:3", "3:4", "21:9"];
pub const SUBTITLE_COLORS: [(&str, [u8; 3]); 6] = [
    ("白色", [255, 255, 255]),
    ("明黄", [255, 216, 77]),
    ("青蓝", [92, 225, 230]),
    ("樱粉", [255, 138, 179]),
    ("暖橙", [255, 170, 92]),
    ("薄荷", [140, 242, 168]),
];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum MediaKind {
    Video,
    Image,
    Audio,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct MediaAsset {
    pub id: u64,
    pub path: String,
    pub name: String,
    pub kind: MediaKind,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default = "default_fps")]
    pub fps: f32,
    #[serde(default)]
    pub has_audio: bool,
    #[serde(default)]
    pub file_size: u64,
}

fn default_fps() -> f32 {
    24.0
}

fn default_volume() -> f32 {
    1.0
}

fn default_ratio() -> String {
    "自由".to_string()
}

impl MediaAsset {
    pub fn exists(&self) -> bool {
        Path::new(&self.path).is_file()
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
pub struct Crop {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Crop {
    pub fn full() -> Self {
        Self { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }
    }
    /// Crop coordinates are normalized to the source frame but may extend outside it;
    /// the out-of-picture part is rendered black.
    pub fn clamped(self) -> Self {
        let w = clamp_f64(self.w, 0.001, 8.0);
        let h = clamp_f64(self.h, 0.001, 8.0);
        let x = clamp_f64(self.x, -8.0, 8.0);
        let y = clamp_f64(self.y, -8.0, 8.0);
        Self { x, y, w, h }
    }
    pub fn is_full(&self) -> bool {
        self.x.abs() <= 1e-4
            && self.y.abs() <= 1e-4
            && (self.w - 1.0).abs() <= 1e-4
            && (self.h - 1.0).abs() <= 1e-4
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum TransitionKind {
    // 基础
    Dissolve,
    Fade,
    FadeBlack,
    FadeWhite,
    FadeGray,
    FadeFast,
    FadeSlow,
    // 运镜
    ZoomIn,
    SlideLeft,
    SlideRight,
    SlideUp,
    SlideDown,
    SmoothLeft,
    SmoothRight,
    SmoothUp,
    SmoothDown,
    SqueezeH,
    SqueezeV,
    // 擦除与遮罩
    WipeLeft,
    WipeRight,
    WipeUp,
    WipeDown,
    WipeTL,
    WipeTR,
    WipeBL,
    WipeBR,
    CircleOpen,
    CircleClose,
    Radial,
    HorzOpen,
    HorzClose,
    VertOpen,
    VertClose,
    // 特效与切片
    Pixelize,
    HBlur,
    DiagTL,
    DiagTR,
    DiagBL,
    DiagBR,
    HLSlice,
    HRSlice,
    VUSlice,
    VDSlice,
}

impl TransitionKind {
    pub const CATEGORY_NAMES: [&'static str; 4] = ["基础", "运镜", "擦除与遮罩", "特效与切片"];

    pub const ALL: [TransitionKind; 43] = [
        Self::Dissolve,
        Self::Fade,
        Self::FadeBlack,
        Self::FadeWhite,
        Self::FadeGray,
        Self::FadeFast,
        Self::FadeSlow,
        Self::ZoomIn,
        Self::SlideLeft,
        Self::SlideRight,
        Self::SlideUp,
        Self::SlideDown,
        Self::SmoothLeft,
        Self::SmoothRight,
        Self::SmoothUp,
        Self::SmoothDown,
        Self::SqueezeH,
        Self::SqueezeV,
        Self::WipeLeft,
        Self::WipeRight,
        Self::WipeUp,
        Self::WipeDown,
        Self::WipeTL,
        Self::WipeTR,
        Self::WipeBL,
        Self::WipeBR,
        Self::CircleOpen,
        Self::CircleClose,
        Self::Radial,
        Self::HorzOpen,
        Self::HorzClose,
        Self::VertOpen,
        Self::VertClose,
        Self::Pixelize,
        Self::HBlur,
        Self::DiagTL,
        Self::DiagTR,
        Self::DiagBL,
        Self::DiagBR,
        Self::HLSlice,
        Self::HRSlice,
        Self::VUSlice,
        Self::VDSlice,
    ];

    /// 0 = 基础, 1 = 运镜, 2 = 擦除与遮罩, 3 = 特效与切片
    pub fn category_index(self) -> usize {
        match self {
            Self::Dissolve | Self::Fade | Self::FadeBlack | Self::FadeWhite | Self::FadeGray | Self::FadeFast | Self::FadeSlow => 0,
            Self::ZoomIn
            | Self::SlideLeft
            | Self::SlideRight
            | Self::SlideUp
            | Self::SlideDown
            | Self::SmoothLeft
            | Self::SmoothRight
            | Self::SmoothUp
            | Self::SmoothDown
            | Self::SqueezeH
            | Self::SqueezeV => 1,
            Self::WipeLeft
            | Self::WipeRight
            | Self::WipeUp
            | Self::WipeDown
            | Self::WipeTL
            | Self::WipeTR
            | Self::WipeBL
            | Self::WipeBR
            | Self::CircleOpen
            | Self::CircleClose
            | Self::Radial
            | Self::HorzOpen
            | Self::HorzClose
            | Self::VertOpen
            | Self::VertClose => 2,
            _ => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dissolve => "叠化",
            Self::Fade => "淡入淡出",
            Self::FadeBlack => "黑场",
            Self::FadeWhite => "白场",
            Self::FadeGray => "灰场",
            Self::FadeFast => "快闪",
            Self::FadeSlow => "慢淡",
            Self::ZoomIn => "放大",
            Self::SlideLeft => "向左滑动",
            Self::SlideRight => "向右滑动",
            Self::SlideUp => "向上滑动",
            Self::SlideDown => "向下滑动",
            Self::SmoothLeft => "平滑左移",
            Self::SmoothRight => "平滑右移",
            Self::SmoothUp => "平滑上移",
            Self::SmoothDown => "平滑下移",
            Self::SqueezeH => "水平挤压",
            Self::SqueezeV => "垂直挤压",
            Self::WipeLeft => "向左擦除",
            Self::WipeRight => "向右擦除",
            Self::WipeUp => "向上擦除",
            Self::WipeDown => "向下擦除",
            Self::WipeTL => "左上角擦除",
            Self::WipeTR => "右上角擦除",
            Self::WipeBL => "左下角擦除",
            Self::WipeBR => "右下角擦除",
            Self::CircleOpen => "圆形展开",
            Self::CircleClose => "圆形收拢",
            Self::Radial => "径向擦除",
            Self::HorzOpen => "水平展开",
            Self::HorzClose => "水平收拢",
            Self::VertOpen => "垂直展开",
            Self::VertClose => "垂直收拢",
            Self::Pixelize => "像素化",
            Self::HBlur => "横向模糊",
            Self::DiagTL => "左上对角",
            Self::DiagTR => "右上对角",
            Self::DiagBL => "左下对角",
            Self::DiagBR => "右下对角",
            Self::HLSlice => "左切片",
            Self::HRSlice => "右切片",
            Self::VUSlice => "上切片",
            Self::VDSlice => "下切片",
        }
    }

    pub fn xfade(self) -> &'static str {
        match self {
            Self::Dissolve => "dissolve",
            Self::Fade => "fade",
            Self::FadeBlack => "fadeblack",
            Self::FadeWhite => "fadewhite",
            Self::FadeGray => "fadegrays",
            Self::FadeFast => "fadefast",
            Self::FadeSlow => "fadeslow",
            Self::ZoomIn => "zoomin",
            Self::SlideLeft => "slideleft",
            Self::SlideRight => "slideright",
            Self::SlideUp => "slideup",
            Self::SlideDown => "slidedown",
            Self::SmoothLeft => "smoothleft",
            Self::SmoothRight => "smoothright",
            Self::SmoothUp => "smoothup",
            Self::SmoothDown => "smoothdown",
            Self::SqueezeH => "squeezeh",
            Self::SqueezeV => "squeezev",
            Self::WipeLeft => "wipeleft",
            Self::WipeRight => "wiperight",
            Self::WipeUp => "wipeup",
            Self::WipeDown => "wipedown",
            Self::WipeTL => "wipetl",
            Self::WipeTR => "wipetr",
            Self::WipeBL => "wipebl",
            Self::WipeBR => "wipebr",
            Self::CircleOpen => "circleopen",
            Self::CircleClose => "circleclose",
            Self::Radial => "radial",
            Self::HorzOpen => "horzopen",
            Self::HorzClose => "horzclose",
            Self::VertOpen => "vertopen",
            Self::VertClose => "vertclose",
            Self::Pixelize => "pixelize",
            Self::HBlur => "hblur",
            Self::DiagTL => "diagtl",
            Self::DiagTR => "diagtr",
            Self::DiagBL => "diagbl",
            Self::DiagBR => "diagbr",
            Self::HLSlice => "hlslice",
            Self::HRSlice => "hrslice",
            Self::VUSlice => "vuslice",
            Self::VDSlice => "vdslice",
        }
    }

    /// Recommended duration in seconds for this transition type (before clamping to adjacent clip limits).
    pub fn recommended_duration(self) -> f64 {
        match self {
            Self::Dissolve | Self::Fade | Self::FadeBlack | Self::FadeWhite | Self::FadeGray => 0.5,
            Self::FadeFast => 0.25,
            Self::FadeSlow => 1.0,
            Self::ZoomIn => 0.5,
            Self::SlideLeft | Self::SlideRight | Self::SlideUp | Self::SlideDown => 0.5,
            Self::SmoothLeft | Self::SmoothRight | Self::SmoothUp | Self::SmoothDown => 0.6,
            Self::SqueezeH | Self::SqueezeV => 0.5,
            Self::WipeLeft | Self::WipeRight | Self::WipeUp | Self::WipeDown => 0.5,
            Self::WipeTL | Self::WipeTR | Self::WipeBL | Self::WipeBR => 0.5,
            Self::CircleOpen | Self::CircleClose | Self::Radial => 0.6,
            Self::HorzOpen | Self::HorzClose | Self::VertOpen | Self::VertClose => 0.6,
            Self::Pixelize | Self::HBlur => 0.6,
            Self::DiagTL | Self::DiagTR | Self::DiagBL | Self::DiagBR => 0.5,
            Self::HLSlice | Self::HRSlice | Self::VUSlice | Self::VDSlice => 0.5,
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
pub struct Transition {
    pub kind: TransitionKind,
    pub duration: f64,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct VideoClip {
    pub id: u64,
    pub asset_id: u64,
    #[serde(default)]
    pub src_in: f64,
    #[serde(default)]
    pub src_out: f64,
    #[serde(default = "default_volume")]
    pub speed: f32,
    #[serde(default = "default_image_dur")]
    pub image_duration: f64,
    #[serde(default)]
    pub crop: Option<Crop>,
    #[serde(default = "default_ratio")]
    pub crop_ratio: String,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default)]
    pub transition_out: Option<Transition>,
}

fn default_image_dur() -> f64 {
    DEFAULT_IMAGE_DUR
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct AudioClip {
    pub id: u64,
    pub asset_id: u64,
    #[serde(default)]
    pub src_in: f64,
    #[serde(default)]
    pub src_out: f64,
    #[serde(default = "default_volume")]
    pub speed: f32,
    #[serde(default)]
    pub start: f64,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
    #[serde(default)]
    pub track: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum SubtitlePos {
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct SubtitleStyle {
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_sub_color")]
    pub color: [u8; 3],
    #[serde(default = "default_outline")]
    pub outline: f32,
    #[serde(default = "default_sub_pos")]
    pub position: SubtitlePos,
    #[serde(default)]
    pub background: bool,
}

fn default_font_size() -> f32 {
    54.0
}
fn default_sub_color() -> [u8; 3] {
    [255, 255, 255]
}
fn default_outline() -> f32 {
    4.0
}
fn default_sub_pos() -> SubtitlePos {
    SubtitlePos::Bottom
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            font_size: 54.0,
            color: [255, 255, 255],
            outline: 4.0,
            position: SubtitlePos::Bottom,
            background: false,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct SubtitleCue {
    pub id: u64,
    pub start: f64,
    pub end: f64,
    #[serde(default)]
    pub text: String,
    /// Per-cue position override; None follows `SubtitleStyle::position`.
    #[serde(default)]
    pub position: Option<SubtitlePos>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct AudioTrack {
    pub name: String,
}

fn default_audio_tracks() -> Vec<AudioTrack> {
    vec![AudioTrack { name: "音频 1".into() }]
}

/// Accepts both the legacy track count (integer) and the named-track list.
fn deserialize_audio_tracks<'de, D>(deserializer: D) -> Result<Vec<AudioTrack>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    match value {
        serde_json::Value::Array(items) => items
            .into_iter()
            .map(|v| match v {
                serde_json::Value::String(name) => Ok(AudioTrack { name }),
                other => serde_json::from_value::<AudioTrack>(other).map_err(serde::de::Error::custom),
            })
            .collect(),
        serde_json::Value::Number(n) => {
            let count = n.as_u64().unwrap_or(1).clamp(1, MAX_AUDIO_TRACKS as u64) as usize;
            Ok((0..count).map(|i| AudioTrack { name: format!("音频 {}", i + 1) }).collect())
        }
        _ => Err(serde::de::Error::custom("音频轨格式无效")),
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Project {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_canvas_w")]
    pub canvas_w: u32,
    #[serde(default = "default_canvas_h")]
    pub canvas_h: u32,
    #[serde(default = "default_fps")]
    pub fps: f32,
    #[serde(default = "default_background")]
    pub background: [u8; 3],
    #[serde(default)]
    pub assets: Vec<MediaAsset>,
    #[serde(default)]
    pub video_clips: Vec<VideoClip>,
    #[serde(default)]
    pub audio_clips: Vec<AudioClip>,
    #[serde(default = "default_audio_tracks", deserialize_with = "deserialize_audio_tracks")]
    pub audio_tracks: Vec<AudioTrack>,
    #[serde(default)]
    pub subtitles: Vec<SubtitleCue>,
    #[serde(default)]
    pub subtitle_style: SubtitleStyle,
    #[serde(default = "default_next_id")]
    pub next_id: u64,
}

fn default_canvas_w() -> u32 {
    1920
}
fn default_canvas_h() -> u32 {
    1080
}
fn default_background() -> [u8; 3] {
    [0, 0, 0]
}
fn default_next_id() -> u64 {
    1
}

#[derive(Clone, Debug, Default)]
pub struct VideoLayout {
    pub starts: Vec<f64>,
    pub natural: Vec<f64>,
    /// transitions[i] is the overlap between clip i and i+1; last element is 0.
    pub transitions: Vec<f64>,
    pub total: f64,
}

#[derive(Clone, Copy, Debug)]
pub enum Composition {
    Empty,
    Single { idx: usize },
    Transition { from: usize, to: usize, progress: f32 },
}

impl Project {
    pub fn new() -> Self {
        Self {
            version: PROJECT_VERSION,
            name: "未命名工程".to_string(),
            canvas_w: 1920,
            canvas_h: 1080,
            fps: 24.0,
            background: [0, 0, 0],
            assets: Vec::new(),
            video_clips: Vec::new(),
            audio_clips: Vec::new(),
            audio_tracks: default_audio_tracks(),
            subtitles: Vec::new(),
            subtitle_style: SubtitleStyle::default(),
            next_id: 1,
        }
    }

    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        id
    }

    pub fn asset(&self, id: u64) -> Option<&MediaAsset> {
        self.assets.iter().find(|a| a.id == id)
    }

    pub fn set_canvas_preset(&mut self, w: u32, h: u32) {
        self.canvas_w = even(w.clamp(128, 1920));
        self.canvas_h = even(h.clamp(128, 1920));
    }

    pub fn natural_duration(&self, idx: usize) -> f64 {
        let Some(c) = self.video_clips.get(idx) else { return 0.0 };
        match self.asset(c.asset_id).map(|a| a.kind) {
            Some(MediaKind::Image) => c.image_duration.max(MIN_IMAGE_DUR),
            Some(_) => ((c.src_out - c.src_in).max(0.0) / c.speed.max(MIN_SPEED) as f64).max(0.0),
            None => 0.0,
        }
    }

    pub fn max_transition_duration(&self, idx: usize) -> f64 {
        if idx + 1 >= self.video_clips.len() {
            return 0.0;
        }
        let a = self.natural_duration(idx);
        let b = self.natural_duration(idx + 1);
        (a * 0.5).min(b * 0.5).min(MAX_TRANSITION)
    }

    pub fn video_layout(&self) -> VideoLayout {
        let n = self.video_clips.len();
        let natural: Vec<f64> = (0..n).map(|i| self.natural_duration(i)).collect();
        let mut transitions = vec![0.0; n];
        for i in 0..n.saturating_sub(1) {
            if let Some(t) = self.video_clips[i].transition_out {
                let upper = (natural[i] * 0.5).min(natural[i + 1] * 0.5).min(MAX_TRANSITION);
                if upper >= MIN_TRANSITION {
                    transitions[i] = t.duration.clamp(MIN_TRANSITION, upper);
                }
            }
        }
        let mut starts = vec![0.0; n];
        let mut cursor = 0.0_f64;
        for i in 0..n {
            let s = if i == 0 { 0.0 } else { (cursor - transitions[i - 1]).max(0.0) };
            starts[i] = s;
            cursor = s + natural[i];
        }
        VideoLayout { starts, natural, transitions, total: if n == 0 { 0.0 } else { cursor } }
    }

    pub fn audio_end(&self) -> f64 {
        self.audio_clips
            .iter()
            .map(|c| c.start + self.audio_natural(c))
            .fold(0.0_f64, f64::max)
    }

    pub fn subtitle_end(&self) -> f64 {
        self.subtitles.iter().map(|c| c.end).fold(0.0, f64::max)
    }

    pub fn total_duration(&self) -> f64 {
        self.video_layout().total.max(self.audio_end()).max(self.subtitle_end())
    }

    pub fn composition_at(&self, layout: &VideoLayout, t: f64) -> Composition {
        let n = self.video_clips.len();
        if n == 0 {
            return Composition::Empty;
        }
        let tt = t.clamp(0.0, layout.total);
        let mut active: Vec<usize> = Vec::with_capacity(2);
        for i in 0..n {
            let s = layout.starts[i];
            let e = s + layout.natural[i];
            if tt + 1e-9 >= s && tt < e - 1e-9 {
                active.push(i);
            }
        }
        if active.is_empty() {
            // At or beyond the very end: hold the last frame; before the start: first frame.
            if tt >= layout.total - 1e-9 {
                return Composition::Single { idx: n - 1 };
            }
            return Composition::Single { idx: 0 };
        }
        if active.len() >= 2 {
            let from = active[active.len() - 2];
            let to = active[active.len() - 1];
            let td = layout.transitions[from];
            if td > 1e-9 && self.video_clips[from].transition_out.is_some() {
                let p = ((tt - layout.starts[to]) / td).clamp(0.0, 1.0) as f32;
                return Composition::Transition { from, to, progress: p };
            }
            return Composition::Single { idx: to };
        }
        Composition::Single { idx: active[0] }
    }

    /// Source-time for a clip at timeline time t. For images this returns 0.
    pub fn clip_source_time(&self, idx: usize, layout: &VideoLayout, t: f64) -> f64 {
        let Some(c) = self.video_clips.get(idx) else { return 0.0 };
        let kind = self.asset(c.asset_id).map(|a| a.kind);
        if kind == Some(MediaKind::Image) {
            return 0.0;
        }
        let local = (t - layout.starts[idx]).max(0.0);
        let src = c.src_in + local * c.speed as f64;
        let max_src = (c.src_out - 0.001).max(c.src_in);
        src.clamp(c.src_in, max_src)
    }

    pub fn active_subtitle(&self, t: f64) -> Option<&SubtitleCue> {
        self.subtitles.iter().find(|c| t + 1e-9 >= c.start && t < c.end - 1e-9)
    }

    pub fn clamp_transitions(&mut self) {
        let n = self.video_clips.len();
        for i in 0..n {
            if i + 1 >= n {
                self.video_clips[i].transition_out = None;
                continue;
            }
            let upper = self.max_transition_duration(i);
            if let Some(t) = self.video_clips[i].transition_out.as_mut() {
                if upper < MIN_TRANSITION {
                    self.video_clips[i].transition_out = None;
                } else {
                    t.duration = clamp_f64(t.duration, MIN_TRANSITION, upper);
                }
            }
        }
    }

    pub fn audio_natural(&self, clip: &AudioClip) -> f64 {
        ((clip.src_out - clip.src_in).max(0.0) / clip.speed.max(MIN_SPEED) as f64).max(0.0)
    }

    pub fn audio_clip_end(&self, clip: &AudioClip) -> f64 {
        clip.start + self.audio_natural(clip)
    }

    pub fn audio_clips_on_track(&self, track: usize) -> Vec<&AudioClip> {
        let mut v: Vec<&AudioClip> = self.audio_clips.iter().filter(|c| c.track == track).collect();
        v.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        v
    }

    /// Boundaries for dragging/trimming a clip within its own audio track.
    pub fn audio_bounds(&self, clip_id: u64) -> (usize, f64, Option<f64>) {
        let Some(clip) = self.audio_clips.iter().find(|c| c.id == clip_id) else {
            return (0, 0.0, None);
        };
        let track = clip.track;
        let sorted = self.audio_clips_on_track(track);
        for (i, c) in sorted.iter().enumerate() {
            if c.id == clip_id {
                let prev_end = if i > 0 { self.audio_clip_end(sorted[i - 1]) } else { 0.0 };
                let next_start = sorted.get(i + 1).map(|n| n.start);
                return (track, prev_end, next_start);
            }
        }
        (track, 0.0, None)
    }

    pub fn audio_index(&self, id: u64) -> Option<usize> {
        self.audio_clips.iter().position(|c| c.id == id)
    }

    pub fn video_index(&self, id: u64) -> Option<usize> {
        self.video_clips.iter().position(|c| c.id == id)
    }

    pub fn max_speed_for_source(&self, src_in: f64, src_out: f64) -> f32 {
        let len = (src_out - src_in).max(0.0);
        (len / MIN_CLIP_DUR).clamp(MIN_SPEED as f64, MAX_SPEED as f64) as f32
    }

    pub fn clamp_audio_fades(clip: &mut AudioClip) {
        let d = ((clip.src_out - clip.src_in).max(0.0) / clip.speed.max(MIN_SPEED) as f64).max(0.0);
        clip.fade_in = clamp_f64(clip.fade_in, 0.0, d);
        clip.fade_out = clamp_f64(clip.fade_out, 0.0, d);
        if clip.fade_in + clip.fade_out > d && d > 0.0 {
            let k = d / (clip.fade_in + clip.fade_out);
            clip.fade_in *= k;
            clip.fade_out *= k;
        }
    }

    pub fn normalize_audio_order(&mut self) {
        self.audio_clips.sort_by(|a, b| a.track.cmp(&b.track).then_with(|| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal)));
    }

    pub fn audio_track_count(&self) -> usize {
        self.audio_tracks.len()
    }

    pub fn add_audio_track(&mut self) -> Option<usize> {
        if self.audio_tracks.len() >= MAX_AUDIO_TRACKS {
            return None;
        }
        let track = self.audio_tracks.len();
        self.audio_tracks.push(AudioTrack { name: format!("音频 {}", track + 1) });
        Some(track)
    }

    /// Return the index of a named track, creating it if absent.
    pub fn add_named_audio_track(&mut self, name: &str) -> usize {
        if let Some(idx) = self.audio_tracks.iter().position(|t| t.name == name) {
            return idx;
        }
        if self.audio_tracks.len() < MAX_AUDIO_TRACKS {
            self.audio_tracks.push(AudioTrack { name: name.to_string() });
            self.audio_tracks.len() - 1
        } else {
            0
        }
    }

    pub fn rename_audio_track(&mut self, track: usize, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || track >= self.audio_tracks.len() {
            return false;
        }
        self.audio_tracks[track].name = name.to_string();
        true
    }

    pub fn clear_audio_track(&mut self, track: usize) {
        self.audio_clips.retain(|c| c.track != track);
    }

    /// Remove a track together with its clips, then renumber higher tracks.
    pub fn remove_audio_track(&mut self, track: usize) -> bool {
        if self.audio_tracks.len() <= 1 || track >= self.audio_tracks.len() {
            return false;
        }
        self.audio_clips.retain(|c| c.track != track);
        for c in self.audio_clips.iter_mut() {
            if c.track > track {
                c.track -= 1;
            }
        }
        self.audio_tracks.remove(track);
        true
    }

    /// Move a clip to another track, making room on the destination track.
    pub fn move_audio_clip_to_track(&mut self, clip_id: u64, track: usize) -> bool {
        if track >= self.audio_tracks.len() {
            return false;
        }
        let Some((start, dur, src_track)) = self.audio_clips.iter().find(|c| c.id == clip_id).map(|c| (c.start, self.audio_natural(c), c.track)) else {
            return false;
        };
        if src_track == track {
            return true;
        }
        self.make_room_audio(track, start, dur, Some(clip_id));
        if let Some(c) = self.audio_clips.iter_mut().find(|c| c.id == clip_id) {
            c.track = track;
        }
        self.normalize_audio_order();
        true
    }

    /// Shift overlapping audio clips on the same track right to make room for [start, start+dur).
    pub fn make_room_audio(&mut self, track: usize, start: f64, dur: f64, exclude: Option<u64>) {
        self.normalize_audio_order();
        let mut cursor_end = start + dur;
        for c in self.audio_clips.iter_mut() {
            if c.track != track || Some(c.id) == exclude {
                continue;
            }
            let c_dur = ((c.src_out - c.src_in).max(0.0) / c.speed.max(MIN_SPEED) as f64).max(0.0);
            let c_end = c.start + c_dur;
            if c_end <= start + 1e-9 || c.start >= cursor_end - 1e-9 {
                continue;
            }
            if c.start < cursor_end - 1e-9 {
                c.start = cursor_end;
                cursor_end = c.start + c_dur;
            }
        }
        self.normalize_audio_order();
    }

    pub fn insert_video_clip(&mut self, asset_id: u64, index: usize) -> Option<u64> {
        let (kind, dur) = {
            let a = self.asset(asset_id)?;
            (a.kind, a.duration)
        };
        if kind == MediaKind::Audio {
            return None;
        }
        let id = self.new_id();
        let clip = VideoClip {
            id,
            asset_id,
            src_in: 0.0,
            src_out: if kind == MediaKind::Video { dur.max(MIN_CLIP_DUR) } else { 0.0 },
            speed: 1.0,
            image_duration: if kind == MediaKind::Image { DEFAULT_IMAGE_DUR } else { 0.0 },
            crop: None,
            crop_ratio: "自由".to_string(),
            volume: 1.0,
            transition_out: None,
        };
        let idx = index.min(self.video_clips.len());
        self.video_clips.insert(idx, clip);
        self.clamp_transitions();
        Some(id)
    }

    pub fn insert_audio_clip(&mut self, asset_id: u64, start: f64, track: usize) -> Option<u64> {
        let (kind, duration) = {
            let a = self.asset(asset_id)?;
            (a.kind, a.duration)
        };
        if kind != MediaKind::Audio || self.audio_tracks.is_empty() {
            return None;
        }
        let id = self.new_id();
        let start = clamp_f64(start, 0.0, 24.0 * 3600.0);
        let track = track.min(self.audio_tracks.len() - 1);
        let clip = AudioClip {
            id,
            asset_id,
            src_in: 0.0,
            src_out: duration.max(MIN_CLIP_DUR),
            speed: 1.0,
            start,
            volume: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            track,
        };
        let dur = self.audio_natural(&clip);
        self.make_room_audio(track, start, dur, None);
        self.audio_clips.push(clip);
        self.normalize_audio_order();
        Some(id)
    }

    pub fn split_video_clip(&mut self, idx: usize, t: f64) -> Option<u64> {
        let layout = self.video_layout();
        if idx >= self.video_clips.len() {
            return None;
        }
        let start = layout.starts[idx];
        if t <= start + MIN_CLIP_DUR - 1e-6 || t >= start + layout.natural[idx] - MIN_CLIP_DUR + 1e-6 {
            return None;
        }
        let asset_kind = self.asset(self.video_clips[idx].asset_id)?.kind;
        let new_id = self.new_id();
        match asset_kind {
            MediaKind::Image => {
                let total = self.video_clips[idx].image_duration;
                let first = (t - start).clamp(MIN_IMAGE_DUR, total - MIN_IMAGE_DUR);
                let second = total - first;
                self.video_clips[idx].image_duration = first;
                let orig_trans = self.video_clips[idx].transition_out.take();
                let mut part2 = self.video_clips[idx].clone();
                part2.id = new_id;
                part2.image_duration = second;
                part2.transition_out = orig_trans;
                self.video_clips.insert(idx + 1, part2);
            }
            MediaKind::Video => {
                let speed = self.video_clips[idx].speed as f64;
                let local = t - start;
                let split_src = self.video_clips[idx].src_in + local * speed;
                let left_len = split_src - self.video_clips[idx].src_in;
                let right_len = self.video_clips[idx].src_out - split_src;
                if left_len / speed < MIN_CLIP_DUR - 1e-6 || right_len / speed < MIN_CLIP_DUR - 1e-6 {
                    return None;
                }
                let orig_out = self.video_clips[idx].src_out;
                let orig_trans = self.video_clips[idx].transition_out.take();
                self.video_clips[idx].src_out = split_src;
                let mut part2 = self.video_clips[idx].clone();
                part2.id = new_id;
                part2.src_in = split_src;
                part2.src_out = orig_out;
                part2.transition_out = orig_trans;
                self.video_clips.insert(idx + 1, part2);
            }
            MediaKind::Audio => return None,
        }
        self.clamp_transitions();
        Some(new_id)
    }

    pub fn delete_video_clips(&mut self, ids: &BTreeSet<u64>) {
        if ids.is_empty() {
            return;
        }
        self.video_clips.retain(|c| !ids.contains(&c.id));
        self.clamp_transitions();
    }

    pub fn delete_audio_clips(&mut self, ids: &BTreeSet<u64>) {
        if ids.is_empty() {
            return;
        }
        let removed: Vec<(usize, f64, f64)> = self
            .audio_clips
            .iter()
            .filter(|c| ids.contains(&c.id))
            .map(|c| (c.track, c.start, self.audio_natural(c)))
            .collect();
        self.audio_clips.retain(|c| !ids.contains(&c.id));
        for c in self.audio_clips.iter_mut() {
            let shift: f64 = removed
                .iter()
                .filter(|(rt, rs, _)| *rt == c.track && *rs < c.start - 1e-9)
                .map(|(_, _, rd)| *rd)
                .sum();
            c.start = (c.start - shift).max(0.0);
        }
        self.normalize_audio_order();
    }

    pub fn duplicate_video_clips(&mut self, ids: &BTreeSet<u64>) -> Vec<u64> {
        let mut created = Vec::new();
        let mut i = 0;
        while i < self.video_clips.len() {
            if ids.contains(&self.video_clips[i].id) {
                let mut dup = self.video_clips[i].clone();
                dup.id = self.new_id();
                let trans = self.video_clips[i].transition_out.take();
                dup.transition_out = trans;
                created.push(dup.id);
                self.video_clips.insert(i + 1, dup);
                i += 2;
            } else {
                i += 1;
            }
        }
        self.clamp_transitions();
        created
    }

    pub fn duplicate_audio_clips(&mut self, ids: &BTreeSet<u64>) -> Vec<u64> {
        // Duplicate from the last selected clip backwards so earlier copies are not pushed behind later ones.
        let mut targets: Vec<AudioClip> = self
            .audio_clips
            .iter()
            .filter(|c| ids.contains(&c.id))
            .cloned()
            .collect();
        targets.sort_by(|a, b| b.start.partial_cmp(&a.start).unwrap_or(std::cmp::Ordering::Equal));
        let mut created = Vec::new();
        for mut dup in targets {
            let dur = self.audio_natural(&dup);
            let new_start = dup.start + dur;
            dup.id = self.new_id();
            dup.start = new_start;
            self.make_room_audio(dup.track, new_start, dur, None);
            created.push(dup.id);
            self.audio_clips.push(dup);
        }
        self.normalize_audio_order();
        created
    }

    pub fn insert_subtitle_at(&mut self, t: f64) -> u64 {
        let t = t.max(0.0);
        if let Some(c) = self.subtitles.iter().find(|c| t + 1e-9 >= c.start && t < c.end - 1e-9) {
            return c.id;
        }
        let new_id = self.new_id();
        let dur = DEFAULT_SUBTITLE_DUR;
        // Push later cues right to make room.
        let mut cursor = t + dur;
        self.subtitles.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        for c in self.subtitles.iter_mut() {
            if c.start >= t - 1e-9 && c.start < cursor - 1e-9 {
                let d = c.end - c.start;
                c.start = cursor;
                c.end = c.start + d;
                cursor = c.end;
            }
        }
        self.subtitles.push(SubtitleCue { id: new_id, start: t, end: t + dur, text: "输入字幕文字".to_string(), position: None });
        self.subtitles.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        new_id
    }

    pub fn delete_subtitle(&mut self, id: u64) {
        self.subtitles.retain(|c| c.id != id);
    }

    pub fn validate(&mut self) {
        self.version = PROJECT_VERSION;
        self.canvas_w = even(self.canvas_w.clamp(128, 1920));
        self.canvas_h = even(self.canvas_h.clamp(128, 1920));
        self.fps = clamp_f64(self.fps as f64, 1.0, 120.0) as f32;
        for a in self.assets.iter_mut() {
            a.duration = if a.duration.is_finite() { a.duration.max(0.0) } else { 0.0 };
            a.fps = clamp_f64(a.fps as f64, 1.0, 240.0) as f32;
            if let Some(n) = Path::new(&a.path).file_name().and_then(|n| n.to_str()) {
                if a.name.trim().is_empty() {
                    a.name = n.to_string();
                }
            }
        }
        let asset_kind: std::collections::HashMap<u64, MediaKind> =
            self.assets.iter().map(|a| (a.id, a.kind)).collect();
        let asset_dur: std::collections::HashMap<u64, f64> =
            self.assets.iter().map(|a| (a.id, a.duration)).collect();
        let asset_dims: std::collections::HashMap<u64, (u32, u32)> =
            self.assets.iter().map(|a| (a.id, (a.width, a.height))).collect();
        let (canvas_w, canvas_h) = (self.canvas_w, self.canvas_h);
        self.video_clips.retain(|c| matches!(asset_kind.get(&c.asset_id), Some(MediaKind::Video) | Some(MediaKind::Image)));
        for c in self.video_clips.iter_mut() {
            c.speed = clamp_f64(c.speed as f64, MIN_SPEED as f64, MAX_SPEED as f64) as f32;
            match asset_kind.get(&c.asset_id) {
                Some(MediaKind::Image) => {
                    c.image_duration = clamp_f64(c.image_duration, MIN_IMAGE_DUR, MAX_IMAGE_DUR);
                    c.src_in = 0.0;
                    c.src_out = 0.0;
                }
                Some(MediaKind::Video) => {
                    let total = *asset_dur.get(&c.asset_id).unwrap_or(&0.0);
                    c.image_duration = 0.0;
                    c.src_in = clamp_f64(c.src_in, 0.0, (total - MIN_CLIP_DUR).max(0.0));
                    c.src_out = clamp_f64(c.src_out, c.src_in + MIN_CLIP_DUR, total.max(c.src_in + MIN_CLIP_DUR));
                    let max_speed = (((c.src_out - c.src_in).max(0.0)) / MIN_CLIP_DUR).clamp(MIN_SPEED as f64, MAX_SPEED as f64) as f32;
                    c.speed = c.speed.min(max_speed).max(MIN_SPEED);
                }
                _ => {}
            }
            if !CROP_RATIOS.contains(&c.crop_ratio.as_str()) {
                c.crop_ratio = "自由".to_string();
            }
            let (aw, ah) = asset_dims.get(&c.asset_id).copied().unwrap_or((16, 9));
            let bounds = crate::crop::canvas_bounds(aw, ah, canvas_w, canvas_h);
            c.crop = c
                .crop
                .map(|cr| crate::crop::clamp_to_bounds(cr.clamped(), bounds))
                .filter(|cr| !cr.is_full());
            c.volume = clamp_f64(c.volume as f64, 0.0, 2.0) as f32;
        }
        self.clamp_transitions();
        if self.audio_tracks.is_empty() {
            self.audio_tracks = default_audio_tracks();
        }
        self.audio_tracks.truncate(MAX_AUDIO_TRACKS);
        self.audio_clips.retain(|c| matches!(asset_kind.get(&c.asset_id), Some(MediaKind::Audio)));
        for c in self.audio_clips.iter_mut() {
            c.track = c.track.min(self.audio_tracks.len() - 1);
            let total = *asset_dur.get(&c.asset_id).unwrap_or(&0.0);
            c.src_in = clamp_f64(c.src_in, 0.0, (total - MIN_CLIP_DUR).max(0.0));
            c.src_out = clamp_f64(c.src_out, c.src_in + MIN_CLIP_DUR, total.max(c.src_in + MIN_CLIP_DUR));
            let max_speed = (((c.src_out - c.src_in).max(0.0)) / MIN_CLIP_DUR).clamp(MIN_SPEED as f64, MAX_SPEED as f64) as f32;
            c.speed = c.speed.clamp(MIN_SPEED, max_speed);
            c.start = clamp_f64(c.start, 0.0, 24.0 * 3600.0);
            c.volume = clamp_f64(c.volume as f64, 0.0, 2.0) as f32;
            Self::clamp_audio_fades(c);
        }
        self.normalize_audio_order();
        // Resolve overlaps within each track independently; different tracks may overlap freely.
        let mut prev_end = vec![0.0_f64; self.audio_tracks.len()];
        for c in self.audio_clips.iter_mut() {
            let t = c.track;
            if c.start < prev_end[t] - 1e-9 {
                c.start = prev_end[t];
            }
            prev_end[t] = c.start + (c.src_out - c.src_in).max(0.0) / c.speed.max(MIN_SPEED) as f64;
        }
        // Subtitles are always single-line: fold any line breaks into spaces.
        for c in self.subtitles.iter_mut() {
            if c.text.contains('\n') || c.text.contains('\r') {
                c.text = c.text.replace("\r\n", " ").replace('\n', " ").replace('\r', " ");
            }
        }
        self.subtitles.retain(|c| c.end - c.start >= 0.01 || !c.text.is_empty());
        self.subtitles.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        let max_t = 24.0 * 3600.0;
        for c in self.subtitles.iter_mut() {
            c.start = clamp_f64(c.start, 0.0, max_t - MIN_SUBTITLE_DUR);
            c.end = clamp_f64(c.end, c.start + MIN_SUBTITLE_DUR, max_t);
        }
        let mut prev_end = 0.0_f64;
        for c in self.subtitles.iter_mut() {
            if c.start < prev_end - 1e-9 {
                let dur = c.end - c.start;
                c.start = prev_end;
                c.end = c.start + dur;
            }
            // Keep cues inside the 24 h project limit with at least the minimum duration.
            if c.start > max_t - MIN_SUBTITLE_DUR {
                c.start = max_t - MIN_SUBTITLE_DUR;
            }
            c.end = c.end.clamp(c.start + MIN_SUBTITLE_DUR, max_t);
            prev_end = c.end;
        }
        self.subtitles.retain(|c| c.end - c.start >= MIN_SUBTITLE_DUR - 1e-6);
        self.subtitle_style.font_size = clamp_f64(self.subtitle_style.font_size as f64, 12.0, 200.0) as f32;
        self.subtitle_style.outline = clamp_f64(self.subtitle_style.outline as f64, 0.0, 12.0) as f32;
        // Deduplicate ids and make next_id larger than all used ids.
        let mut max_id = 0_u64;
        let mut seen: HashSet<u64> = HashSet::new();
        for a in self.assets.iter_mut() {
            if !seen.insert(a.id) {
                let mut id = self.next_id.max(max_id + 1) + 1;
                while !seen.insert(id) {
                    id = id.saturating_add(1);
                }
                a.id = id;
            }
            max_id = max_id.max(a.id);
        }
        for c in self.video_clips.iter_mut() {
            let mut nid = c.id;
            while !seen.insert(nid) {
                nid += 1_000_000_003;
            }
            c.id = nid;
            max_id = max_id.max(c.id);
        }
        for c in self.audio_clips.iter_mut() {
            let mut nid = c.id;
            while !seen.insert(nid) {
                nid += 1_000_000_003;
            }
            c.id = nid;
            max_id = max_id.max(c.id);
        }
        for c in self.subtitles.iter_mut() {
            let mut nid = c.id;
            while !seen.insert(nid) {
                nid += 1_000_000_003;
            }
            c.id = nid;
            max_id = max_id.max(c.id);
        }
        self.next_id = self.next_id.max(max_id + 1);
    }

    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn from_json(s: &str) -> Result<Self, String> {
        let mut p: Project = serde_json::from_str(s).map_err(|e| format!("工程文件解析失败：{e}"))?;
        p.validate();
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::atempo_filters;

    fn demo_project() -> Project {
        let mut p = Project::new();
        p.assets.push(MediaAsset {
            id: 10, path: "v.mp4".into(), name: "v".into(), kind: MediaKind::Video,
            duration: 10.0, width: 1920, height: 1080, fps: 30.0, has_audio: true, file_size: 1,
        });
        p.assets.push(MediaAsset {
            id: 11, path: "a.wav".into(), name: "a".into(), kind: MediaKind::Audio,
            duration: 5.0, width: 0, height: 0, fps: 30.0, has_audio: true, file_size: 1,
        });
        p.next_id = 100;
        p
    }

    #[test]
    fn layout_with_transition_overlap() {
        let mut p = demo_project();
        let c1 = p.insert_video_clip(10, 0).unwrap();
        let c2 = p.insert_video_clip(10, 1).unwrap();
        // A 10s clip followed by a 5s clip with a 1s transition: clip 1 starts at 9s, total is 14s.
        p.video_clips[0].transition_out = Some(Transition { kind: TransitionKind::Fade, duration: 1.0 });
        p.video_clips[1].src_in = 0.0;
        p.video_clips[1].src_out = 5.0;
        p.video_clips[0].src_out = 10.0;
        let lay = p.video_layout();
        assert!((lay.starts[0] - 0.0).abs() < 1e-9);
        assert!((lay.starts[1] - 9.0).abs() < 1e-9);
        assert!((lay.total - 14.0).abs() < 1e-9);
        assert!(matches!(p.composition_at(&lay, 5.0), Composition::Single { idx: 0 }));
        match p.composition_at(&lay, 9.5) {
            Composition::Transition { from, to, progress } => {
                assert_eq!((from, to), (0, 1));
                assert!((progress - 0.5).abs() < 1e-6);
            }
            other => panic!("expected transition, got {other:?}"),
        }
        assert!(matches!(p.composition_at(&lay, 13.0), Composition::Single { idx: 1 }));
        let _ = (c1, c2);
    }

    #[test]
    fn canvas_presets_stay_within_maximum() {
        for (label, w, h) in CANVAS_PRESETS {
            assert!(w <= 1920 && h <= 1920, "preset {label} exceeds canvas maximum: {w}x{h}");
        }
        let mut p = Project::new();
        p.set_canvas_preset(2560, 1440);
        assert!(p.canvas_w <= 1920 && p.canvas_h <= 1920);
    }

    #[test]
    fn transition_catalog_is_complete() {
        assert_eq!(TransitionKind::ALL.len(), 43);
        for k in TransitionKind::ALL {
            let d = k.recommended_duration();
            assert!(d >= MIN_TRANSITION && d <= MAX_TRANSITION, "bad recommended duration for {k:?}: {d}");
            assert!(!k.xfade().is_empty());
            assert!(!k.label().is_empty());
            assert!(k.category_index() < TransitionKind::CATEGORY_NAMES.len());
        }
    }

    #[test]
    fn clamp_transition_to_half_shortest() {
        let mut p = demo_project();
        p.insert_video_clip(10, 0).unwrap();
        p.insert_video_clip(10, 1).unwrap();
        p.video_clips[1].src_out = 1.0; // 1s clip => max transition 0.5
        p.video_clips[0].transition_out = Some(Transition { kind: TransitionKind::Dissolve, duration: 2.5 });
        p.clamp_transitions();
        let t = p.video_clips[0].transition_out.unwrap();
        assert!((t.duration - 0.5).abs() < 1e-9);
    }

    #[test]
    fn speed_changes_duration_and_split() {
        let mut p = demo_project();
        p.insert_video_clip(10, 0).unwrap();
        p.video_clips[0].speed = 2.0;
        assert!((p.video_layout().total - 5.0).abs() < 1e-9);
        let new_id = p.split_video_clip(0, 2.0).unwrap();
        assert_eq!(p.video_clips.len(), 2);
        assert_eq!(p.video_clips[1].id, new_id);
        assert!((p.video_clips[0].src_out - 4.0).abs() < 1e-9);
        assert!((p.video_clips[1].src_in - 4.0).abs() < 1e-9);
        assert!((p.video_layout().total - 5.0).abs() < 1e-9);
    }

    #[test]
    fn audio_insert_makes_room_and_delete_ripples() {
        let mut p = demo_project();
        let a1 = p.insert_audio_clip(11, 1.0, 0).unwrap(); // 1..6
        let a2 = p.insert_audio_clip(11, 2.0, 0).unwrap();
        let clips: Vec<(u64, f64)> = p.audio_clips.iter().map(|c| (c.id, c.start)).collect();
        // No overlaps on the same track regardless of ordering
        for w in clips.windows(2) {
            assert!(w[1].1 >= w[0].1 + 5.0 - 1e-9, "clips overlap: {clips:?}");
        }
        assert_eq!(p.audio_clips.len(), 2);
        let _ = (a1, a2);
        let ids: BTreeSet<u64> = p.audio_clips.iter().map(|c| c.id).collect();
        p.delete_audio_clips(&ids);
        assert!(p.audio_clips.is_empty());
    }

    #[test]
    fn audio_tracks_allow_overlap_and_track_lifecycle() {
        let mut p = demo_project();
        assert_eq!(p.audio_track_count(), 1);
        let t1 = p.add_audio_track().unwrap();
        assert_eq!(t1, 1);
        let a1 = p.insert_audio_clip(11, 1.0, 0).unwrap();
        let a2 = p.insert_audio_clip(11, 2.0, 1).unwrap();
        // Same start/overlap on different tracks is preserved through validation.
        p.validate();
        assert_eq!(p.audio_clips.len(), 2);
        assert!((p.audio_clips.iter().find(|c| c.id == a1).unwrap().start - 1.0).abs() < 1e-9);
        assert!((p.audio_clips.iter().find(|c| c.id == a2).unwrap().start - 2.0).abs() < 1e-9);
        assert_eq!(p.audio_bounds(a2), (1, 0.0, None));

        // Deleting a track removes its clips and shifts higher tracks down.
        assert!(p.remove_audio_track(0));
        assert_eq!(p.audio_track_count(), 1);
        assert_eq!(p.audio_clips.len(), 1);
        assert_eq!(p.audio_clips[0].id, a2);
        assert_eq!(p.audio_clips[0].track, 0);
        assert!(!p.remove_audio_track(0));

        let json = p.to_json().unwrap();
        let q = Project::from_json(&json).unwrap();
        assert_eq!(q.audio_track_count(), 1);
        assert_eq!(q.audio_clips.len(), 1);
    }

    #[test]
    fn named_track_reuse_and_rename() {
        let mut p = demo_project();
        let t = p.add_named_audio_track("台词配音");
        assert_eq!(t, 1);
        assert_eq!(p.audio_tracks[1].name, "台词配音");
        assert_eq!(p.add_named_audio_track("台词配音"), 1);
        assert!(p.rename_audio_track(1, "旁白"));
        assert_eq!(p.audio_tracks[1].name, "旁白");
        assert!(!p.rename_audio_track(1, "  "));
        p.insert_audio_clip(11, 0.0, 1).unwrap();
        p.clear_audio_track(1);
        assert!(p.audio_clips.is_empty());
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert_eq!(q.audio_tracks[1].name, "旁白");
    }

    #[test]
    fn legacy_project_without_track_field_loads_on_track_zero() {
        let mut p = demo_project();
        p.insert_audio_clip(11, 0.0, 0).unwrap();
        let mut json = p.to_json().unwrap();
        json = json.replace(",\n    \"track\": 0", "").replace("\"audio_tracks\": [\n    {\n      \"name\": \"音频 1\"\n    }\n  ],", "\"audio_tracks\": 1,");
        let q = Project::from_json(&json).unwrap();
        assert_eq!(q.audio_track_count(), 1);
        assert_eq!(q.audio_tracks[0].name, "音频 1");
        assert!(q.audio_clips.iter().all(|c| c.track == 0));
    }

    #[test]
    fn subtitle_insert_and_json_roundtrip() {
        let mut p = demo_project();
        p.insert_video_clip(10, 0).unwrap();
        let s1 = p.insert_subtitle_at(2.0);
        let s2 = p.insert_subtitle_at(1.0); // [1,4) pushes the existing cue to start at 4
        assert_ne!(s1, s2);
        assert!((p.subtitles[0].start - 1.0).abs() < 1e-9);
        assert!((p.subtitles[1].start - 4.0).abs() < 1e-9);
        let cues = &p.subtitles;
        for w in cues.windows(2) {
            assert!(w[1].start >= w[0].end - 1e-9);
        }
        let json = p.to_json().unwrap();
        let q = Project::from_json(&json).unwrap();
        assert_eq!(q.video_clips.len(), 1);
        assert_eq!(q.subtitles.len(), 2);
        assert_eq!(q.next_id, p.next_id);
    }

    #[test]
    fn crop_box_survives_validation() {
        let mut p = demo_project();
        p.insert_video_clip(10, 0).unwrap();
        p.video_clips[0].crop_ratio = "9:16".into();
        p.video_clips[0].crop = Some(Crop { x: 0.25, y: 0.1, w: 0.5, h: 0.5 });
        p.validate();
        let c = p.video_clips[0].crop.unwrap();
        assert!((c.x - 0.25).abs() < 1e-9 && (c.y - 0.1).abs() < 1e-9 && (c.w - 0.5).abs() < 1e-9 && (c.h - 0.5).abs() < 1e-9);
    }

    #[test]
    fn canvas_presets_follow_longest_side_limit() {
        assert_eq!(CANVAS_PRESETS[0], ("16:9", 1920, 1080));
        assert_eq!(CANVAS_PRESETS[1], ("9:16", 1080, 1920));
        assert_eq!(CANVAS_PRESETS[2], ("1:1", 1080, 1080));
        assert_eq!(CANVAS_PRESETS[3], ("4:3", 1440, 1080));
        assert_eq!(CANVAS_PRESETS[4], ("3:4", 1080, 1440));
        assert_eq!(CANVAS_PRESETS[5], ("21:9", 1920, 822));
        for (_, w, h) in CANVAS_PRESETS {
            assert!(w <= 1920 && h <= 1920 && w % 2 == 0 && h % 2 == 0);
        }
    }

    #[test]
    fn atempo_chain_bounds() {
        let f = atempo_filters(0.1);
        assert!(f.contains("atempo=0.5"));
        let f2 = atempo_filters(10.0);
        assert!(f2.contains("atempo=2"));
    }
}