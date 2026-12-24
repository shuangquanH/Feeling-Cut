use crate::model::{MediaAsset, MediaKind};
use crate::util::human_size;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn hidden_command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Clone, Debug)]
pub struct FfmpegPaths {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub dir: PathBuf,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub ffmpeg_dir: Option<String>,
    #[serde(default)]
    pub last_dir: Option<String>,
    #[serde(default)]
    pub export_dir: Option<String>,
    /// FPS chosen by the user; reused as the default for new projects.
    #[serde(default)]
    pub last_fps: Option<f32>,
    #[serde(default)]
    pub tts: crate::tts::TtsParams,
}

impl AppSettings {
    pub fn path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData/Roaming")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("FeelingCut").join("settings.json")
    }

    pub fn load() -> Self {
        fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let p = Self::path();
        if let Some(dir) = p.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = p.with_extension("json.tmp");
            if fs::write(&tmp, s).is_ok() {
                let _ = fs::rename(&tmp, &p);
            }
        }
    }
}

fn check_ffmpeg_dir(dir: &Path) -> Option<FfmpegPaths> {
    let ffmpeg = dir.join("ffmpeg.exe");
    let ffprobe = dir.join("ffprobe.exe");
    if ffmpeg.is_file() && ffprobe.is_file() {
        return Some(FfmpegPaths { ffmpeg, ffprobe, dir: dir.to_path_buf() });
    }
    let bin = dir.join("bin");
    let ffmpeg = bin.join("ffmpeg.exe");
    let ffprobe = bin.join("ffprobe.exe");
    if ffmpeg.is_file() && ffprobe.is_file() {
        return Some(FfmpegPaths { ffmpeg, ffprobe, dir: bin });
    }
    None
}

pub fn find_ffmpeg(explicit_dir: Option<&str>) -> Option<FfmpegPaths> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(d) = explicit_dir {
        if !d.trim().is_empty() {
            candidates.push(PathBuf::from(d));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.to_path_buf());
            candidates.push(dir.join("ffmpeg"));
            candidates.push(dir.join("ffmpeg").join("bin"));
            candidates.push(dir.join("bin"));
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for p in std::env::split_paths(&paths) {
            candidates.push(p);
        }
    }
    candidates.push(PathBuf::from(r"C:\ffmpeg\bin"));
    candidates.push(PathBuf::from(r"C:\Program Files\ffmpeg\bin"));
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let home = PathBuf::from(home);
        candidates.push(home.join("scoop").join("apps").join("ffmpeg").join("current").join("bin"));
        candidates.push(home.join("scoop").join("apps").join("ffmpeg").join("bin"));
    }
    candidates.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
    // Wildcard: C:\CustomInstall\ffmpeg*\bin
    if let Ok(rd) = fs::read_dir(r"C:\CustomInstall") {
        let mut dirs: Vec<PathBuf> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.to_lowercase().starts_with("ffmpeg"))
                    .unwrap_or(false)
            })
            .collect();
        dirs.sort();
        dirs.reverse();
        for d in dirs {
            candidates.push(d.join("bin"));
            candidates.push(d);
        }
    }
    for c in candidates {
        if let Some(found) = check_ffmpeg_dir(&c) {
            return Some(found);
        }
    }
    None
}

pub fn classify_path(path: &Path) -> Option<MediaKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "mov" | "mkv" | "avi" | "flv" | "wmv" | "webm" | "ts" | "m4v" | "mpg" | "mpeg" | "3gp" => {
            Some(MediaKind::Video)
        }
        "png" | "jpg" | "jpeg" | "webp" | "bmp" => Some(MediaKind::Image),
        "mp3" | "wav" | "aac" | "m4a" | "ogg" | "flac" | "wma" | "opus" | "aiff" | "aif" => Some(MediaKind::Audio),
        _ => None,
    }
}

fn parse_rate(s: Option<&str>) -> Option<f32> {
    let s = s?.trim();
    if let Some((a, b)) = s.split_once('/') {
        let a: f64 = a.parse().ok()?;
        let b: f64 = b.parse().ok()?;
        if b > 0.0 && a > 0.0 {
            return Some((a / b) as f32);
        }
    } else if let Ok(v) = s.parse::<f64>() {
        if v > 0.0 {
            return Some(v as f32);
        }
    }
    None
}

fn json_f64(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.parse::<f64>().ok(),
        _ => None,
    }
}

/// Probe a media file with ffprobe. Returns an asset with id=0; caller assigns the id.
pub fn probe_asset(path: &Path, ffprobe: &Path) -> Result<MediaAsset, String> {
    let kind = classify_path(path).ok_or_else(|| "不支持的文件类型".to_string())?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("素材")
        .to_string();
    let file_size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
    };
    let out = hidden_command(ffprobe)
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(&abs)
        .output()
        .map_err(|e| format!("无法运行 ffprobe：{e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("无法读取文件信息：{}", err.trim().lines().last().unwrap_or("格式不受支持")));
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("ffprobe 输出解析失败：{e}"))?;
    let streams = json.get("streams").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let format = json.get("format").cloned().unwrap_or(serde_json::Value::Null);

    let mut vstream: Option<&serde_json::Value> = None;
    let mut astream: Option<&serde_json::Value> = None;
    for s in &streams {
        let ct = s.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
        if ct == "video" && vstream.is_none() {
            let attached = s
                .get("disposition")
                .and_then(|d| d.get("attached_pic"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            if attached == 0 {
                vstream = Some(s);
            }
        } else if ct == "audio" && astream.is_none() {
            astream = Some(s);
        }
    }
    let format_dur = format.get("duration").and_then(json_f64).unwrap_or(0.0);
    let stream_dur = |s: Option<&serde_json::Value>| -> f64 {
        s.and_then(|v| v.get("duration")).and_then(json_f64).unwrap_or(0.0)
    };

    let mut width = 0u32;
    let mut height = 0u32;
    let mut fps = 30.0f32;
    let duration: f64;
    let mut has_audio = astream.is_some();

    match kind {
        MediaKind::Image => {
            duration = 0.0;
            has_audio = false;
            match image::image_dimensions(&abs) {
                Ok((w, h)) => {
                    width = w;
                    height = h;
                }
                Err(e) => return Err(format!("无法读取图片：{e}")),
            }
        }
        MediaKind::Video => {
            let vs = vstream.ok_or_else(|| "文件中未找到视频流".to_string())?;
            width = vs.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            height = vs.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            // Rotation metadata: ffmpeg auto-rotates before filters, so report display-oriented dimensions.
            let mut rot = 0.0f64;
            if let Some(sd) = vs.get("side_data_list").and_then(|v| v.as_array()) {
                for item in sd {
                    if let Some(r) = item.get("rotation").and_then(json_f64) {
                        rot = r;
                    }
                }
            }
            if rot == 0.0 {
                if let Some(tags) = vs.get("tags") {
                    if let Some(r) = tags.get("rotate").and_then(|v| v.as_str()).and_then(|s| s.parse::<f64>().ok()) {
                        rot = r;
                    }
                }
            }
            if (rot.round() as i64).rem_euclid(180) == 90 {
                std::mem::swap(&mut width, &mut height);
            }
            fps = parse_rate(vs.get("avg_frame_rate").and_then(|v| v.as_str()))
                .or_else(|| parse_rate(vs.get("r_frame_rate").and_then(|v| v.as_str())))
                .unwrap_or(30.0)
                .clamp(1.0, 240.0);
            duration = if format_dur > 0.01 { format_dur } else { stream_dur(Some(vs)) };
            if width == 0 || height == 0 {
                return Err("视频分辨率无效".to_string());
            }
            if duration <= 0.01 {
                return Err("无法读取视频时长".to_string());
            }
        }
        MediaKind::Audio => {
            let as_ = astream.ok_or_else(|| "文件中未找到音频流".to_string())?;
            duration = if format_dur > 0.01 { format_dur } else { stream_dur(Some(as_)) };
            has_audio = true;
            if duration <= 0.01 {
                return Err("无法读取音频时长".to_string());
            }
        }
    }

    Ok(MediaAsset {
        id: 0,
        path: abs.to_string_lossy().to_string(),
        name,
        kind,
        duration,
        width,
        height,
        fps,
        has_audio,
        file_size,
    })
}

#[derive(Clone, Debug)]
pub struct Thumb {
    pub w: u32,
    pub h: u32,
    pub rgb: Vec<u8>,
}

impl Thumb {
    pub fn from_rgb_image(img: &image::RgbImage) -> Self {
        Self { w: img.width(), h: img.height(), rgb: img.as_raw().clone() }
    }
    pub fn to_color_image(&self) -> egui::ColorImage {
        egui::ColorImage::from_rgb([self.w as usize, self.h as usize], &self.rgb)
    }
}

fn resize_to_thumb(img: &image::RgbImage, max_w: u32, max_h: u32) -> Thumb {
    let (tw, th) = crate::util::fit_dims(img.width(), img.height(), max_w, max_h);
    let small = image::imageops::thumbnail(img, tw.max(1), th.max(1));
    Thumb::from_rgb_image(&small)
}

pub fn load_image_rgb(path: &str) -> Result<image::RgbImage, String> {
    let img = image::open(path).map_err(|e| format!("图片解码失败：{e}"))?;
    Ok(img.to_rgb8())
}

pub fn image_thumb(path: &str) -> Result<Thumb, String> {
    let img = load_image_rgb(path)?;
    Ok(resize_to_thumb(&img, 360, 240))
}

/// Extract a representative frame of a video as a thumbnail.
pub fn video_thumb(ffmpeg: &Path, path: &str, duration: f64) -> Result<Thumb, String> {
    let mut last_err = String::new();
    for t in [ (duration * 0.1).clamp(0.0, 1.0), 0.0 ] {
        let out = hidden_command(ffmpeg)
            .args(["-v", "error", "-ss", &format!("{:.3}", t), "-i", path, "-frames:v", "1"])
            .args(["-vf", "scale=360:240:force_original_aspect_ratio=decrease", "-f", "image2pipe", "-vcodec", "png", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("无法运行 ffmpeg：{e}"))?;
        if out.status.success() && !out.stdout.is_empty() {
            if let Ok(img) = image::load_from_memory(&out.stdout) {
                let rgb = img.to_rgb8();
                return Ok(resize_to_thumb(&rgb, 360, 240));
            }
        }
        last_err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    }
    Err(format!("无法生成缩略图：{last_err}"))
}

/// Decode a full video frame resized to exactly (w, h) in RGB24.
pub fn extract_frame_rgb(ffmpeg: &Path, path: &str, seconds: f64, w: u32, h: u32) -> Result<Vec<u8>, String> {
    let out = hidden_command(ffmpeg)
        .args(["-v", "error", "-nostdin", "-ss", &format!("{:.3}", seconds.max(0.0))])
        .args(["-i", path, "-frames:v", "1", "-vf", &format!("scale={w}:{h}"), "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("无法运行 ffmpeg：{e}"))?;
    let need = (w as usize) * (h as usize) * 3;
    if !out.status.success() || out.stdout.len() < need {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("画面解码失败：{}", err.trim().lines().last().unwrap_or("未知错误")));
    }
    Ok(out.stdout[..need].to_vec())
}

/// Decode audio peaks (mono, normalized 0..1) for waveform display.
pub fn extract_waveform(ffmpeg: &Path, path: &str, buckets: usize) -> Vec<f32> {
    let buckets = buckets.max(64);
    let Ok(out) = hidden_command(ffmpeg)
        .args(["-v", "error", "-nostdin", "-i", path, "-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() || out.stdout.len() < 2 {
        return Vec::new();
    }
    let samples: Vec<i16> = out
        .stdout
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect();
    if samples.is_empty() {
        return Vec::new();
    }
    let mut peaks = vec![0.0f32; buckets];
    let per = (samples.len() as f64 / buckets as f64).max(1.0);
    for (i, s) in samples.iter().enumerate() {
        let b = ((i as f64 / per) as usize).min(buckets - 1);
        let v = (*s as f32 / 32768.0).abs();
        if v > peaks[b] {
            peaks[b] = v;
        }
    }
    // Light smoothing to make the waveform look natural.
    let mut out_peaks = peaks.clone();
    for i in 0..buckets {
        let a = peaks[i.saturating_sub(1)];
        let b = peaks[(i + 1).min(buckets - 1)];
        out_peaks[i] = (peaks[i] * 0.6 + a * 0.2 + b * 0.2).min(1.0);
    }
    out_peaks
}

pub enum MediaEvent {
    Imported {
        session: u64,
        path: PathBuf,
        asset: Option<MediaAsset>,
        thumb: Option<Thumb>,
        waveform: Option<Vec<f32>>,
        error: Option<String>,
    },
    Cache {
        asset_id: u64,
        path: String,
        thumb: Option<Thumb>,
        waveform: Option<Vec<f32>>,
    },
    Extracted {
        session: u64,
        source_asset_id: u64,
        asset: Option<MediaAsset>,
        waveform: Option<Vec<f32>>,
        error: Option<String>,
    },
    AssetSaved {
        name: String,
        dest: PathBuf,
        error: Option<String>,
    },
}

/// Extract the full audio track of a source video into an AAC .m4a file.
pub fn extract_audio_to(ffmpeg: &Path, source: &str, dest: &Path) -> Result<(), String> {
    let out = hidden_command(ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-nostdin",
            "-i",
            source,
            "-vn",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-ar",
            "48000",
            "-movflags",
            "+faststart",
        ])
        .arg(dest)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("无法运行 ffmpeg：{e}"))?;
    if !out.status.success() {
        let _ = fs::remove_file(dest);
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("音频提取失败：{}", err.trim().lines().last().unwrap_or("未知错误")));
    }
    if !dest.is_file() {
        return Err("音频提取失败：未生成输出文件".to_string());
    }
    Ok(())
}

/// Extract a video's audio track to `dest`, probe it, and report back as a library asset.
pub fn spawn_extract_audio(
    source: String,
    dest: PathBuf,
    ffmpeg: FfmpegPaths,
    tx: Sender<MediaEvent>,
    wake: egui::Context,
    session: u64,
    source_asset_id: u64,
) {
    std::thread::spawn(move || {
        let result = extract_audio_to(&ffmpeg.ffmpeg, &source, &dest).and_then(|_| {
            let asset = probe_asset(&dest, &ffmpeg.ffprobe)?;
            let waveform = extract_waveform(&ffmpeg.ffmpeg, &asset.path, 480);
            Ok((asset, waveform))
        });
        match result {
            Ok((asset, waveform)) => {
                let _ = tx.send(MediaEvent::Extracted {
                    session,
                    source_asset_id,
                    asset: Some(asset),
                    waveform: Some(waveform),
                    error: None,
                });
            }
            Err(e) => {
                let _ = tx.send(MediaEvent::Extracted {
                    session,
                    source_asset_id,
                    asset: None,
                    waveform: None,
                    error: Some(e),
                });
            }
        }
        wake.request_repaint();
    });
}

/// Probe and generate caches for imported files in a background thread.
pub fn spawn_import(paths: Vec<PathBuf>, ffmpeg: FfmpegPaths, tx: Sender<MediaEvent>, wake: egui::Context, session: u64) {
    std::thread::spawn(move || {
        for path in paths {
            match probe_asset(&path, &ffmpeg.ffprobe) {
                Ok(asset) => {
                    let thumb = match asset.kind {
                        MediaKind::Video => video_thumb(&ffmpeg.ffmpeg, &asset.path, asset.duration).ok(),
                        MediaKind::Image => image_thumb(&asset.path).ok(),
                        MediaKind::Audio => None,
                    };
                    let waveform = if asset.kind == MediaKind::Audio {
                        Some(extract_waveform(&ffmpeg.ffmpeg, &asset.path, 480))
                    } else {
                        None
                    };
                    let _ = tx.send(MediaEvent::Imported { session, path, asset: Some(asset), thumb, waveform, error: None });
                }
                Err(e) => {
                    let _ = tx.send(MediaEvent::Imported { session, path, asset: None, thumb: None, waveform: None, error: Some(e) });
                }
            }
            wake.request_repaint();
        }
    });
}

/// Rebuild thumbnails/waveforms for an opened project without re-probing.
pub fn spawn_cache_rebuild(assets: Vec<MediaAsset>, ffmpeg: FfmpegPaths, tx: Sender<MediaEvent>, wake: egui::Context) {
    std::thread::spawn(move || {
        for asset in assets {
            if !asset.exists() {
                continue;
            }
            let thumb = match asset.kind {
                MediaKind::Video => video_thumb(&ffmpeg.ffmpeg, &asset.path, asset.duration).ok(),
                MediaKind::Image => image_thumb(&asset.path).ok(),
                MediaKind::Audio => None,
            };
            let waveform = if asset.kind == MediaKind::Audio {
                Some(extract_waveform(&ffmpeg.ffmpeg, &asset.path, 480))
            } else {
                None
            };
            let path = asset.path.clone();
            let _ = tx.send(MediaEvent::Cache { asset_id: asset.id, path, thumb, waveform });
            wake.request_repaint();
        }
    });
}

pub fn describe_asset(a: &MediaAsset) -> String {
    match a.kind {
        MediaKind::Video => format!(
            "{} × {} · {:.1}s · {} fps · {}{}",
            a.width,
            a.height,
            a.duration,
            crate::util::fmt_fps(a.fps),
            human_size(a.file_size),
            if a.has_audio { " · 含音频" } else { " · 无音频" }
        ),
        MediaKind::Image => format!("{} × {} · {}", a.width, a.height, human_size(a.file_size)),
        MediaKind::Audio => format!("{:.1}s · {}", a.duration, human_size(a.file_size)),
    }
}

#[allow(dead_code)]
pub fn read_stdout_all(child: &mut std::process::Child) -> Vec<u8> {
    let mut buf = Vec::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_end(&mut buf);
    }
    buf
}

#[allow(dead_code)]
pub fn kind_hint(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Video => "拖到画面轨",
        MediaKind::Image => "拖到画面轨",
        MediaKind::Audio => "拖到音频轨",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_audio_from_video_creates_audio_asset() {
        let Some(ff) = find_ffmpeg(None) else {
            eprintln!("ffmpeg not found; skipping extract_audio_to test");
            return;
        };
        let dir = std::env::temp_dir().join(format!("feeling_cut_extract_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("clip.mp4");
        let dest = dir.join("clip_audio.m4a");
        let st = hidden_command(&ff.ffmpeg)
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=24:duration=1.5",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=1.5",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&src)
            .status()
            .unwrap();
        assert!(st.success());
        extract_audio_to(&ff.ffmpeg, &src.to_string_lossy(), &dest).unwrap();
        assert!(dest.is_file());
        let asset = probe_asset(&dest, &ff.ffprobe).unwrap();
        assert_eq!(asset.kind, MediaKind::Audio);
        assert!(asset.has_audio);
        assert!(asset.duration >= 1.0 && asset.duration <= 2.0, "duration {}", asset.duration);
    }
}
