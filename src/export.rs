use crate::media::{hidden_command, FfmpegPaths};
use crate::model::{
    MediaKind, Project, SubtitleCue, SubtitlePos, SubtitleStyle, MIN_CLIP_DUR,
};
use crate::util::{atempo_filters, escape_ff_path_for_filter};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub enum PlanInput {
    File { path: PathBuf },
    Image { path: PathBuf, duration: f64, fps: f32 },
    Audio { path: PathBuf },
}

#[derive(Clone, Debug)]
pub struct ExportPlan {
    pub inputs: Vec<PlanInput>,
    pub graph: String,
    pub total: f64,
    pub has_audio: bool,
    pub ass: Option<String>,
}

pub enum ExportEvent {
    Progress(f32),
    Done(Result<PathBuf, String>),
}

pub struct ExportHandle {
    pub rx: Receiver<ExportEvent>,
    pub cancel: Arc<AtomicBool>,
    pub dst: PathBuf,
}

impl ExportHandle {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

fn abs_path(p: &str) -> PathBuf {
    let path = Path::new(p);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
    }
}

pub fn unique_export_path(dst: &Path) -> PathBuf {
    if !dst.exists() {
        return dst.to_path_buf();
    }
    let parent = dst.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let stem = dst.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
    let ext = dst.extension().and_then(|s| s.to_str()).unwrap_or("mp4");
    let base = parent.join(stem);
    crate::util::unique_path(&base, "", &format!(".{ext}"))
}

pub fn crop_filter_string(
    asset_w: u32,
    asset_h: u32,
    canvas_w: u32,
    canvas_h: u32,
    crop: Option<crate::model::Crop>,
) -> String {
    if crop.map(|c| c.is_full()).unwrap_or(true) {
        return String::new();
    }
    let g = crate::crop::crop_geometry(crop, asset_w, asset_h, canvas_w, canvas_h);
    if g.pic_w == 0 || g.pic_h == 0 {
        return format!(
            "drawbox=x=0:y=0:w=iw:h=ih:color=black:t=fill,scale={}:{},setsar=1,",
            g.out_w, g.out_h
        );
    }
    format!(
        "crop={}:{}:{}:{},scale={}:{},pad={}:{}:{}:{}:color=black,setsar=1,",
        g.sw, g.sh, g.sx, g.sy, g.pic_w, g.pic_h, g.out_w, g.out_h, g.pad_x, g.pad_y
    )
}

fn ass_time(sec: f64) -> String {
    let cs = (sec.max(0.0) * 100.0).round() as u64;
    let c = cs % 100;
    let s = (cs / 100) % 60;
    let m = (cs / 6000) % 60;
    let h = cs / 360000;
    format!("{h}:{m:02}:{s:02}.{c:02}")
}

pub fn ass_color(rgb: [u8; 3], alpha: u8) -> String {
    format!("&H{:02X}{:02X}{:02X}{:02X}", alpha, rgb[2], rgb[1], rgb[0])
}

fn estimate_text_width(text: &str, font_size: f32) -> f32 {
    let mut em = 0.0f32;
    for ch in text.chars() {
        let w = if ch == ' ' {
            0.32
        } else if ch.is_ascii() {
            // Conservative advance widths for Microsoft YaHei; wide Latin glyphs reach ~0.9em.
            if matches!(ch, 'W' | 'M' | 'w' | 'm' | '@' | '%') {
                0.95
            } else if ch.is_ascii_uppercase() {
                0.78
            } else if ch.is_ascii_digit() || ch.is_ascii_lowercase() {
                0.62
            } else {
                0.48
            }
        } else {
            1.0
        };
        em += w;
    }
    em * font_size
}

/// Build an ASS subtitle file matching the project's subtitle style.
/// All cues are emitted on a single line (`WrapStyle: 2`), horizontally centered by alignment,
/// with an inline font-size override when a line is too wide for the safe area.
pub fn build_ass(project: &Project, out_w: u32, out_h: u32) -> Option<String> {
    let cues: Vec<&SubtitleCue> = project
        .subtitles
        .iter()
        .filter(|c| !crate::util::single_line(&c.text).is_empty() && c.end > c.start + 0.01)
        .collect();
    if cues.is_empty() {
        return None;
    }
    let st: &SubtitleStyle = &project.subtitle_style;
    let scale = out_h as f32 / 1080.0;
    let font_size = (st.font_size * scale).max(12.0);
    let outline = (st.outline * scale).max(0.0);
    let align = match st.position {
        SubtitlePos::Bottom => 2,
        SubtitlePos::Middle => 5,
        SubtitlePos::Top => 8,
    };
    let (border_style, outline_val, outline_col) = if st.background {
        // ASS alpha 0x69 = 105/255 transparent, i.e. 150/255 opaque, matching the preview box.
        (3, (10.0 * scale).max(4.0), ass_color([0, 0, 0], 0x69))
    } else {
        (1, outline.max(0.1), ass_color([0, 0, 0], 0x00))
    };
    let margin_lr = ((out_w as f32) * 0.05).round().max(16.0);
    let margin_v = ((out_h as f32) * 0.07).round().max(20.0);
    let max_text_w = (out_w as f32) * 0.90;
    let mut s = String::new();
    s.push_str("[Script Info]\nScriptType: v4.00+\n");
    s.push_str(&format!("PlayResX: {out_w}\nPlayResY: {out_h}\n"));
    s.push_str("ScaledBorderAndShadow: yes\nWrapStyle: 2\n\n");
    s.push_str("[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
    s.push_str(&format!(
        "Style: Default,Microsoft YaHei,{:.1},{},{},{},&H00000000,1,0,0,0,100,100,0,0,{},{:.1},0,{},{:.0},{:.0},{:.0},1\n\n",
        font_size,
        ass_color(st.color, 0x00),
        ass_color(st.color, 0x00),
        outline_col,
        border_style,
        outline_val,
        align,
        margin_lr,
        margin_lr,
        margin_v
    ));
    s.push_str("[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
    for c in cues {
        let flat = crate::util::single_line(&c.text);
        if flat.is_empty() {
            continue;
        }
        // Full-width replacements keep literal braces/backslashes from turning into ASS override or line-break tags.
        let text = flat.replace('\\', "＼").replace('{', "｛").replace('}', "｝");
        let est = estimate_text_width(&text, font_size);
        let eff_pos = c.position.unwrap_or(st.position);
        let mut tags = String::new();
        if c.position.is_some() {
            // Per-cue position overrides the global style alignment.
            tags.push_str(match eff_pos {
                SubtitlePos::Top => "\\an8",
                SubtitlePos::Middle => "\\an5",
                SubtitlePos::Bottom => "\\an2",
            });
        }
        if est > max_text_w && est > 0.0 {
            let fitted = (font_size * max_text_w / est * 0.985).max(6.0).min(font_size);
            tags.push_str(&format!("\\fs{}", fitted.round().max(6.0) as i32));
        }
        let prefix = if tags.is_empty() { String::new() } else { format!("{{{tags}}}") };
        s.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}{}\n",
            ass_time(c.start),
            ass_time(c.end.max(c.start + 0.05)),
            prefix,
            text
        ));
    }
    Some(s)
}

pub fn build_plan(project: &Project) -> Result<ExportPlan, String> {
    if project.video_clips.is_empty() {
        return Err("画面轨为空，请先将视频或图片素材拖入画面轨。".to_string());
    }
    let cw = project.canvas_w;
    let ch = project.canvas_h;
    let fps = project.fps.clamp(1.0, 120.0);
    let layout = project.video_layout();
    let video_total = layout.total;
    let total = project.total_duration();
    if total <= 0.01 || video_total <= 0.01 {
        return Err("时间线时长无效，无法导出。".to_string());
    }
    let mut inputs: Vec<PlanInput> = Vec::new();
    let mut graph_parts: Vec<String> = Vec::new();
    let mut audio_labels: Vec<String> = Vec::new();

    // -------- Video inputs & chains --------
    let mut clip_has_audio = vec![false; project.video_clips.len()];
    for (i, clip) in project.video_clips.iter().enumerate() {
        let asset = project
            .asset(clip.asset_id)
            .ok_or_else(|| format!("片段引用的素材不存在（片段 #{}）", i + 1))?;
        if !asset.exists() {
            return Err(format!("素材文件不存在：{}", asset.name));
        }
        let path = abs_path(&asset.path);
        let d_i = layout.natural[i];
        let crop = crop_filter_string(asset.width, asset.height, cw, ch, clip.crop);
        match asset.kind {
            MediaKind::Video => {
                if d_i < 0.01 {
                    return Err(format!("片段时长无效：{}", asset.name));
                }
                inputs.push(PlanInput::File { path });
                let speed = (clip.speed as f64).clamp(0.05, 20.0);
                let chain = format!(
                    "[{i}:v]trim=start={:.6}:end={:.6},setpts=(PTS-STARTPTS)/{:.6},{}fps={:.6},scale={cw}:{ch}:force_original_aspect_ratio=decrease,pad={cw}:{ch}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,format=yuv420p,settb=AVTB[v{i}]",
                    clip.src_in.max(0.0),
                    clip.src_out.max(clip.src_in + 0.01),
                    speed,
                    crop,
                    fps
                );
                graph_parts.push(chain);
                clip_has_audio[i] = asset.has_audio && clip.volume > 0.001;
            }
            MediaKind::Image => {
                inputs.push(PlanInput::Image { path, duration: d_i + 0.4, fps });
                let chain = format!(
                    "[{i}:v]fps={fps:.6},{crop}trim=duration={d_i:.6},setpts=PTS-STARTPTS,scale={cw}:{ch}:force_original_aspect_ratio=decrease,pad={cw}:{ch}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,format=yuv420p,settb=AVTB[v{i}]"
                );
                graph_parts.push(chain);
            }
            MediaKind::Audio => return Err("画面轨中存在音频素材，工程数据异常。".to_string()),
        }
    }

    // -------- Video chain: cuts / transitions --------
    let mut prev = "v0".to_string();
    for i in 1..project.video_clips.len() {
        let out = format!("vx{i}");
        let td = layout.transitions[i - 1];
        let trans = project.video_clips[i - 1].transition_out;
        if td > 1e-6 {
            if let Some(t) = trans {
                graph_parts.push(format!(
                    "[{prev}][v{i}]xfade=transition={}:duration={td:.6}:offset={:.6}[{out}]",
                    t.kind.xfade(),
                    layout.starts[i]
                ));
            } else {
                graph_parts.push(format!("[{prev}][v{i}]concat=n=2:v=1:a=0[{out}]"));
            }
        } else {
            graph_parts.push(format!("[{prev}][v{i}]concat=n=2:v=1:a=0[{out}]"));
        }
        prev = out;
    }

    // Pad the final video with black if audio/subtitles run longer than the picture track.
    let extra = total - video_total;
    let mut padded = prev;
    if extra > 0.02 {
        graph_parts.push(format!(
            "[{padded}]tpad=stop_mode=add:stop_duration={extra:.6}:color=black[vpad]"
        ));
        padded = "vpad".to_string();
    }
    let ass = build_ass(project, cw, ch);
    if ass.is_some() {
        graph_parts.push(format!("[{padded}]ass=subs.ass[vout]"));
    } else {
        graph_parts.push(format!("[{padded}]null[vout]"));
    }

    // -------- Audio from video clips (transition crossfades built in) --------
    for i in 0..project.video_clips.len() {
        if !clip_has_audio[i] {
            continue;
        }
        let clip = &project.video_clips[i];
        let d_i = layout.natural[i];
        let delay_ms = (layout.starts[i] * 1000.0).round().max(0.0) as i64;
        let tempo = atempo_filters(clip.speed);
        let mut chain = format!(
            "[{i}:a]atrim=start={:.6}:end={:.6},asetpts=PTS-STARTPTS,{tempo},aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,apad=whole_dur={d_i:.6},atrim=duration={d_i:.6},asetpts=PTS-STARTPTS,volume={:.4}",
            clip.src_in.max(0.0),
            clip.src_out.max(clip.src_in + 0.01),
            clip.volume.max(0.0)
        );
        let td_prev = if i > 0 { layout.transitions[i - 1] } else { 0.0 };
        if td_prev > 1e-6 {
            chain.push_str(&format!(",afade=t=in:st=0:d={td_prev:.6}"));
        }
        let td_next = if i + 1 < project.video_clips.len() { layout.transitions[i] } else { 0.0 };
        if td_next > 1e-6 {
            let st = (d_i - td_next).max(0.0);
            chain.push_str(&format!(",afade=t=out:st={st:.6}:d={td_next:.6}"));
        }
        chain.push_str(&format!(
            ",adelay=delays={delay_ms}:all=1,apad=whole_dur={total:.6},atrim=duration={total:.6},asetpts=PTS-STARTPTS[av{i}]"
        ));
        graph_parts.push(chain);
        audio_labels.push(format!("av{i}"));
    }

    // -------- Audio track inputs --------
    let mut next_input = project.video_clips.len();
    let mut audio_on_track: Vec<_> = project.audio_clips.iter().collect();
    audio_on_track.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    for clip in audio_on_track {
        let asset = project
            .asset(clip.asset_id)
            .ok_or_else(|| "音频片段引用的素材不存在。".to_string())?;
        if !asset.exists() {
            return Err(format!("素材文件不存在：{}", asset.name));
        }
        if clip.volume <= 0.001 {
            continue;
        }
        let d = project.audio_natural(clip);
        if d < 0.01 || clip.start >= total - 0.005 {
            continue;
        }
        let idx = next_input;
        next_input += 1;
        inputs.push(PlanInput::Audio { path: abs_path(&asset.path) });
        let tempo = atempo_filters(clip.speed);
        let mut c = clip.clone();
        Project::clamp_audio_fades(&mut c);
        let delay_ms = (clip.start * 1000.0).round().max(0.0) as i64;
        let mut chain = format!(
            "[{idx}:a]atrim=start={:.6}:end={:.6},asetpts=PTS-STARTPTS,{tempo},aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,apad=whole_dur={d:.6},atrim=duration={d:.6},asetpts=PTS-STARTPTS,volume={:.4}",
            clip.src_in.max(0.0),
            clip.src_out.max(clip.src_in + 0.01),
            clip.volume.max(0.0)
        );
        if c.fade_in > 0.001 {
            chain.push_str(&format!(",afade=t=in:st=0:d={:.6}", c.fade_in));
        }
        if c.fade_out > 0.001 {
            chain.push_str(&format!(",afade=t=out:st={:.6}:d={:.6}", (d - c.fade_out).max(0.0), c.fade_out));
        }
        chain.push_str(&format!(
            ",adelay=delays={delay_ms}:all=1,apad=whole_dur={total:.6},atrim=duration={total:.6},asetpts=PTS-STARTPTS[aa{idx}]"
        ));
        graph_parts.push(chain);
        audio_labels.push(format!("aa{idx}"));
    }

    // -------- Audio mix --------
    let has_audio = !audio_labels.is_empty();
    if has_audio {
        if audio_labels.len() == 1 {
            // Apply the same limiter for a single audio source so 200% volume cannot clip the AAC encoder.
            graph_parts.push(format!(
                "[{}]alimiter=limit=0.95:level=false,atrim=duration={total:.6},asetpts=PTS-STARTPTS[aout]",
                audio_labels[0]
            ));
        } else {
            let joined: String = audio_labels.iter().map(|l| format!("[{l}]")).collect();
            graph_parts.push(format!(
                "{joined}amix=inputs={}:duration=longest:normalize=0:dropout_transition=0,alimiter=limit=0.95:level=false,atrim=duration={total:.6},asetpts=PTS-STARTPTS[aout]",
                audio_labels.len()
            ));
        }
    }

    let graph = graph_parts.join(";\n") + "\n";
    Ok(ExportPlan { inputs, graph, total, has_audio, ass })
}

fn make_temp_dir() -> Result<PathBuf, String> {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("feeling_cut_export_{}_{}", std::process::id(), nanos));
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建临时目录：{e}"))?;
    Ok(dir)
}

fn cleanup_dir(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
}

pub fn export_blocking(
    project: &Project,
    dst: &Path,
    ffmpeg: &FfmpegPaths,
    progress: Option<&(dyn Fn(f32) + Sync)>,
    cancel: Option<&AtomicBool>,
) -> Result<(), String> {
    let plan = build_plan(project)?;
    let dst = if dst.is_absolute() {
        dst.to_path_buf()
    } else {
        std::env::current_dir().map(|d| d.join(dst)).unwrap_or_else(|_| dst.to_path_buf())
    };
    if let Some(parent) = dst.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("无法创建输出目录：{e}"))?;
        }
    }
    let tmp = make_temp_dir()?;
    fs::write(tmp.join("graph.txt"), &plan.graph).map_err(|e| format!("无法写入滤镜图：{e}"))?;
    if let Some(ass) = &plan.ass {
        fs::write(tmp.join("subs.ass"), ass).map_err(|e| format!("无法写入字幕文件：{e}"))?;
    }
    let stderr_path = tmp.join("stderr.log");
    let stderr_file = File::create(&stderr_path).map_err(|e| format!("无法创建日志文件：{e}"))?;

    let mut cmd = hidden_command(&ffmpeg.ffmpeg);
    cmd.current_dir(&tmp);
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-nostdin"]);
    for inp in &plan.inputs {
        match inp {
            PlanInput::File { path } => {
                cmd.arg("-i").arg(path);
            }
            PlanInput::Image { path, duration, fps } => {
                cmd.args(["-loop", "1", "-framerate", &format!("{fps:.6}"), "-t", &format!("{duration:.6}")]);
                cmd.arg("-i").arg(path);
            }
            PlanInput::Audio { path } => {
                cmd.arg("-i").arg(path);
            }
        }
    }
    cmd.args(["-/filter_complex", "graph.txt", "-map", "[vout]"]);
    if plan.has_audio {
        cmd.args(["-map", "[aout]", "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-ac", "2"]);
    } else {
        cmd.arg("-an");
    }
    cmd.args([
        "-c:v", "libx264", "-crf", "18", "-preset", "medium", "-pix_fmt", "yuv420p",
        "-t", &format!("{:.6}", plan.total),
        "-movflags", "+faststart", "-progress", "pipe:1", "-nostats",
    ]);
    cmd.arg(&dst);
    cmd.stdout(Stdio::piped()).stderr(Stdio::from(stderr_file));

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            cleanup_dir(&tmp);
            return Err(format!("无法启动 ffmpeg：{e}"));
        }
    };
    let mut cancelled = false;
    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Some(c) = cancel {
                if c.load(Ordering::SeqCst) {
                    cancelled = true;
                    let _ = child.kill();
                    break;
                }
            }
            if let Some(us) = line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms=")) {
                if let Ok(v) = us.trim().parse::<f64>() {
                    // out_time_us is microseconds; out_time_ms is also microseconds in ffmpeg progress.
                    let sec = v / 1_000_000.0;
                    let pct = (sec / plan.total * 100.0).clamp(0.0, 99.9) as f32;
                    if let Some(cb) = progress {
                        cb(pct);
                    }
                }
            }
        }
    }
    let status = child.wait().map_err(|e| format!("等待 ffmpeg 失败：{e}"));
    let mut log = String::new();
    if let Ok(mut f) = File::open(&stderr_path) {
        let _ = f.read_to_string(&mut log);
    }
    cleanup_dir(&tmp);
    if cancelled {
        let _ = fs::remove_file(&dst);
        return Err("已取消".to_string());
    }
    let status = status?;
    if status.success() {
        if progress.is_some() {
            // allow final 100% in UI
        }
        Ok(())
    } else {
        let _ = fs::remove_file(&dst);
        let tail: String = log.trim().chars().rev().take(1200).collect::<String>().chars().rev().collect();
        let msg = if tail.trim().is_empty() {
            format!("ffmpeg 退出码 {}", status.code().unwrap_or(-1))
        } else {
            format!("ffmpeg 退出码 {}：\n{}", status.code().unwrap_or(-1), tail.trim())
        };
        Err(msg)
    }
}

pub fn start_export(project: Project, dst: PathBuf, ffmpeg: FfmpegPaths) -> ExportHandle {
    let (tx, rx): (Sender<ExportEvent>, Receiver<ExportEvent>) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_thread = cancel.clone();
    let dst_final = unique_export_path(&dst);
    let dst_thread = dst_final.clone();
    std::thread::spawn(move || {
        let tx_progress = tx.clone();
        let progress_cb = move |p: f32| {
            let _ = tx_progress.send(ExportEvent::Progress(p));
        };
        let result = export_blocking(&project, &dst_thread, &ffmpeg, Some(&progress_cb), Some(cancel_thread.as_ref()))
            .map(|_| dst_thread.clone());
        let _ = tx.send(ExportEvent::Done(result));
    });
    ExportHandle { rx, cancel, dst: dst_final }
}

#[allow(dead_code)]
fn _keep_imports() {
    let _ = (escape_ff_path_for_filter(Path::new("x")), MIN_CLIP_DUR, Duration::from_secs(0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{find_ffmpeg, probe_asset};
    use crate::model::{Crop, Transition, TransitionKind};

    fn run(cmd: &str, args: &[&str]) {
        let out = std::process::Command::new(cmd).args(args).output().unwrap();
        assert!(out.status.success(), "cmd failed: {cmd} {args:?}\n{}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn crop_filter_reflects_source_region_and_black_padding() {
        assert_eq!(crop_filter_string(1920, 1080, 1920, 1080, None), "");
        assert_eq!(crop_filter_string(1080, 1080, 1920, 1080, None), "");
        let square = crop_filter_string(1920, 1080, 1920, 1080, Some(Crop { x: 0.28125, y: 0.0, w: 0.4375, h: 1.0 }));
        assert_eq!(square, "crop=840:1080:540:0,scale=840:1080,pad=1920:1080:540:0:color=black,setsar=1,");
        let half = crop_filter_string(1920, 1080, 1080, 1920, Some(Crop { x: 0.5, y: 0.0, w: 0.5, h: 1.0 }));
        assert_eq!(half, "crop=960:1080:960:0,scale=1080:1214,pad=1080:1920:0:353:color=black,setsar=1,");
    }

    #[test]
    fn ass_contains_cjk_and_events() {
        let mut p = Project::new();
        p.subtitles.push(SubtitleCue { id: 1, start: 0.5, end: 2.25, text: "你好\n世界".into(), position: None });
        let ass = build_ass(&p, 1920, 1080).unwrap();
        assert!(ass.contains("PlayResX: 1920"));
        assert!(ass.contains("WrapStyle: 2"));
        assert!(ass.contains("你好 世界"));
        assert!(!ass.contains("\\N"));
        assert!(ass.contains("0:00:00.50,0:00:02.25"));
        // A very long single line gets an inline font-size override instead of wrapping.
        p.subtitles.push(SubtitleCue { id: 2, start: 3.0, end: 4.0, text: "长".repeat(80), position: None });
        p.subtitles.push(SubtitleCue { id: 3, start: 5.0, end: 6.0, text: "居中字幕".into(), position: Some(SubtitlePos::Middle) });
        let ass_mid = build_ass(&p, 1920, 1080).unwrap();
        assert!(ass_mid.contains("{\\an5}居中字幕"));
        let ass2 = build_ass(&p, 1920, 1080).unwrap();
        assert!(ass2.contains("{\\fs"));
        assert!(!ass2.contains("\\N"));
    }

    #[test]
    fn export_end_to_end() {
        let Some(ffmpeg) = find_ffmpeg(None) else {
            eprintln!("ffmpeg not found; skipping export test");
            return;
        };
        let dir = std::env::temp_dir().join(format!("feeling_cut_export_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let v1 = dir.join("v1.mp4");
        let img = dir.join("img.png");
        let aud = dir.join("aud.wav");
        run(ffmpeg.ffmpeg.to_str().unwrap(), &["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=2", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=2", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", v1.to_str().unwrap()]);
        run(ffmpeg.ffmpeg.to_str().unwrap(), &["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x2F6FED:s=640x480", "-frames:v", "1", img.to_str().unwrap()]);
        run(ffmpeg.ffmpeg.to_str().unwrap(), &["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=330:sample_rate=48000:duration=2", "-ac", "2", aud.to_str().unwrap()]);

        let mut project = Project::new();
        project.name = "测试".into();
        let mut a1 = probe_asset(&v1, &ffmpeg.ffprobe).unwrap();
        a1.id = project.new_id();
        let mut a2 = probe_asset(&img, &ffmpeg.ffprobe).unwrap();
        a2.id = project.new_id();
        let mut a3 = probe_asset(&aud, &ffmpeg.ffprobe).unwrap();
        a3.id = project.new_id();
        let (id1, id2, id3) = (a1.id, a2.id, a3.id);
        project.assets.extend([a1, a2, a3]);
        project.insert_video_clip(id1, 0).unwrap();
        let img_clip = project.insert_video_clip(id2, 1).unwrap();
        let vi = project.video_index(img_clip).unwrap();
        project.video_clips[vi].image_duration = 1.5;
        project.video_clips[vi].crop = Some(Crop { x: 0.1, y: 0.1, w: 0.8, h: 0.8 });
        project.video_clips[0].transition_out = Some(Transition { kind: TransitionKind::CircleOpen, duration: 0.5 });
        project.clamp_transitions();
        project.insert_audio_clip(id3, 1.0, 0).unwrap();
        let sid = project.insert_subtitle_at(0.5);
        let si = project.subtitles.iter().position(|c| c.id == sid).unwrap();
        project.subtitles[si].text = "导出测试字幕".into();
        project.validate();
        // durations: 2.0 + 1.5 - 0.5 transition = 3.0s; audio 1..3s; subtitle .5..3.5 => total 3.5s (video padded)
        let plan = build_plan(&project).unwrap();
        assert!((plan.total - 3.5).abs() < 1e-6, "total={}", plan.total);
        assert!(plan.has_audio);

        let dst = dir.join("out.mp4");
        export_blocking(&project, &dst, &ffmpeg, None, None).unwrap();
        let out = std::process::Command::new(&ffmpeg.ffprobe)
            .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
            .arg(&dst)
            .output()
            .unwrap();
        let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let dur: f64 = j["format"]["duration"].as_str().unwrap().parse().unwrap();
        assert!((dur - 3.5).abs() < 0.25, "unexpected exported duration {dur}");
        let streams = j["streams"].as_array().unwrap();
        assert!(streams.iter().any(|s| s["codec_type"] == "video" && s["width"] == 1920 && s["height"] == 1080));
        assert!(streams.iter().any(|s| s["codec_type"] == "audio"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_rich_timeline_matches_timeline_duration() {
        use std::sync::atomic::AtomicU32;
        let Some(ffmpeg) = find_ffmpeg(None) else {
            eprintln!("ffmpeg not found; skipping export test");
            return;
        };
        let dir = std::env::temp_dir().join(format!("feeling_cut_export_rich_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let v1 = dir.join("v1.mp4");
        let v2 = dir.join("v2.mp4");
        let img = dir.join("img.png");
        let aud = dir.join("aud.wav");
        run(ffmpeg.ffmpeg.to_str().unwrap(), &["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=4", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=4", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", v1.to_str().unwrap()]);
        run(ffmpeg.ffmpeg.to_str().unwrap(), &["-v", "error", "-y", "-f", "lavfi", "-i", "smptebars=size=360x640:rate=30:duration=3", "-f", "lavfi", "-i", "sine=frequency=660:sample_rate=48000:duration=3", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", v2.to_str().unwrap()]);
        run(ffmpeg.ffmpeg.to_str().unwrap(), &["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x2F6FED:s=800x600", "-frames:v", "1", img.to_str().unwrap()]);
        run(ffmpeg.ffmpeg.to_str().unwrap(), &["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=330:sample_rate=48000:duration=5", "-ac", "2", aud.to_str().unwrap()]);

        let mut project = Project::new();
        project.name = "rich".into();
        let mut assets = Vec::new();
        for p in [&v1, &v2, &img, &aud] {
            let mut a = probe_asset(p, &ffmpeg.ffprobe).unwrap();
            a.id = project.new_id();
            assets.push(a);
        }
        let (id1, id2, id3, id4) = (assets[0].id, assets[1].id, assets[2].id, assets[3].id);
        project.assets = assets;
        project.insert_video_clip(id1, 0).unwrap();
        project.video_clips[0].src_in = 0.4;
        project.video_clips[0].speed = 1.25;
        project.video_clips[0].transition_out = Some(Transition { kind: TransitionKind::Fade, duration: 0.6 });
        let c2 = project.insert_video_clip(id2, 1).unwrap();
        let i2 = project.video_index(c2).unwrap();
        project.video_clips[i2].crop = Some(Crop { x: 0.06, y: 0.04, w: 0.88, h: 0.92 });
        project.video_clips[i2].volume = 0.9;
        project.video_clips[i2].transition_out = Some(Transition { kind: TransitionKind::CircleOpen, duration: 0.5 });
        let c3 = project.insert_video_clip(id3, 2).unwrap();
        let i3 = project.video_index(c3).unwrap();
        project.video_clips[i3].image_duration = 2.0;
        project.insert_audio_clip(id4, 0.5, 0).unwrap();
        project.audio_clips[0].volume = 0.8;
        project.audio_clips[0].fade_in = 0.4;
        project.audio_clips[0].fade_out = 1.0;
        let sid = project.insert_subtitle_at(0.5);
        let si = project.subtitles.iter().position(|c| c.id == sid).unwrap();
        project.subtitles[si].text = "导出测试字幕\n第二行".into();
        project.validate();
        let total = project.total_duration();
        assert!((total - 6.78).abs() < 1e-6, "total={total}");

        let dst = dir.join("rich_out.mp4");
        let max_pct = AtomicU32::new(0);
        let cb = |p: f32| {
            let bits = p.to_bits();
            let mut cur = max_pct.load(std::sync::atomic::Ordering::Relaxed);
            while bits > cur {
                match max_pct.compare_exchange_weak(cur, bits, std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed) {
                    Ok(_) => break,
                    Err(v) => cur = v,
                }
            }
        };
        export_blocking(&project, &dst, &ffmpeg, Some(&cb), None).unwrap();
        let max_seen = f32::from_bits(max_pct.load(std::sync::atomic::Ordering::Relaxed));
        assert!(max_seen > 20.0, "progress callback should report real progress, got {max_seen}");

        let out = std::process::Command::new(&ffmpeg.ffprobe)
            .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
            .arg(&dst)
            .output()
            .unwrap();
        let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let dur: f64 = j["format"]["duration"].as_str().unwrap().parse().unwrap();
        assert!((dur - total).abs() < 0.3, "exported duration {dur} vs timeline {total}");
        let streams = j["streams"].as_array().unwrap();
        assert!(streams.iter().any(|s| s["codec_type"] == "video" && s["width"] == 1920 && s["height"] == 1080 && s["codec_name"] == "h264"));
        assert!(streams.iter().any(|s| s["codec_type"] == "audio" && s["codec_name"] == "aac"));
        let _ = fs::remove_dir_all(&dir);
    }
}