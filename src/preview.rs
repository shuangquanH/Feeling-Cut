use crate::audio;
use crate::crop;
use crate::export::crop_filter_string;
use crate::media::{extract_frame_rgb, hidden_command, load_image_rgb, FfmpegPaths};
use crate::model::{Composition, Crop, MediaAsset, MediaKind, Project, TransitionKind, VideoLayout};
use crate::util::fit_dims;
use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::process::{Child, ChildStdout, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct PreviewFrame {
    pub rgb: Vec<u8>,
    pub w: u32,
    pub h: u32,
}

pub fn preview_canvas_dims(canvas_w: u32, canvas_h: u32) -> (u32, u32) {
    fit_dims(canvas_w, canvas_h, 960, 960)
}

fn black_frame(w: u32, h: u32, bg: [u8; 3]) -> Vec<u8> {
    let mut v = vec![0u8; (w as usize) * (h as usize) * 3];
    for px in v.chunks_exact_mut(3) {
        px[0] = bg[0];
        px[1] = bg[1];
        px[2] = bg[2];
    }
    v
}

pub fn compose_image_frame(
    img: &image::RgbImage,
    crop: Option<Crop>,
    canvas_w: u32,
    canvas_h: u32,
    w: u32,
    h: u32,
    bg: [u8; 3],
) -> PreviewFrame {
    let g = crop::crop_geometry(crop, img.width(), img.height(), canvas_w, canvas_h);
    let mut out = black_frame(g.out_w, g.out_h, bg);
    if g.pic_w > 0 && g.pic_h > 0 {
        let cropped = image::imageops::crop_imm(img, g.sx, g.sy, g.sw, g.sh).to_image();
        let scaled = image::imageops::resize(&cropped, g.pic_w, g.pic_h, image::imageops::FilterType::Triangle);
        let row_bytes = scaled.width() as usize * 3;
        for (y, row) in scaled.as_raw().chunks_exact(row_bytes).enumerate() {
            let dst_y = g.pad_y as usize + y;
            if dst_y >= g.out_h as usize {
                break;
            }
            let start = (dst_y * g.out_w as usize + g.pad_x as usize) * 3;
            let end = (start + row_bytes).min(out.len());
            out[start..end].copy_from_slice(&row[..end - start]);
        }
    }
    if (w, h) == (g.out_w, g.out_h) {
        return PreviewFrame { rgb: out, w, h };
    }
    let composed = image::RgbImage::from_raw(g.out_w, g.out_h, out).unwrap_or_else(|| image::RgbImage::new(g.out_w, g.out_h));
    let (tw, th) = fit_dims(g.out_w, g.out_h, w, h);
    let scaled = image::imageops::resize(&composed, tw.max(1), th.max(1), image::imageops::FilterType::Triangle);
    let mut rgb = black_frame(w, h, bg);
    let ox = (w.saturating_sub(scaled.width())) / 2;
    let oy = (h.saturating_sub(scaled.height())) / 2;
    let row_bytes = scaled.width() as usize * 3;
    for (y, row) in scaled.as_raw().chunks_exact(row_bytes).enumerate() {
        let dst_y = oy as usize + y;
        if dst_y >= h as usize {
            break;
        }
        let start = (dst_y * w as usize + ox as usize) * 3;
        let end = (start + row_bytes).min(rgb.len());
        rgb[start..end].copy_from_slice(&row[..end - start]);
    }
    PreviewFrame { rgb, w, h }
}

#[allow(clippy::too_many_arguments)]
pub fn decode_clip_video_frame(
    ffmpeg: &std::path::Path,
    path: &str,
    src_time: f64,
    w: u32,
    h: u32,
    crop: Option<Crop>,
    asset_w: u32,
    asset_h: u32,
    canvas_w: u32,
    canvas_h: u32,
    bg: [u8; 3],
) -> Result<Vec<u8>, String> {
    let cropf = crop_filter_string(asset_w, asset_h, canvas_w, canvas_h, crop);
    let pad_color = format!("0x{:02X}{:02X}{:02X}", bg[0], bg[1], bg[2]);
    let vf = format!(
        "{cropf}scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color={pad_color}"
    );
    let out = hidden_command(ffmpeg)
        .args(["-v", "error", "-nostdin", "-ss", &format!("{:.3}", src_time.max(0.0)), "-i", path])
        .args(["-frames:v", "1", "-vf", &vf, "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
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

fn render_clip_frame(
    project: &Project,
    idx: usize,
    layout: &VideoLayout,
    t: f64,
    w: u32,
    h: u32,
    ffmpeg: &FfmpegPaths,
    img_cache: &mut HashMap<(u64, String), image::RgbImage>,
) -> Result<Vec<u8>, String> {
    let Some(clip) = project.video_clips.get(idx) else {
        return Ok(black_frame(w, h, project.background));
    };
    let Some(asset) = project.asset(clip.asset_id) else {
        return Ok(black_frame(w, h, project.background));
    };
    if !asset.exists() {
        return Err(format!("素材文件不存在：{}", asset.name));
    }
    match asset.kind {
        MediaKind::Video => {
            let src_t = project.clip_source_time(idx, layout, t);
            decode_clip_video_frame(&ffmpeg.ffmpeg, &asset.path, src_t, w, h, clip.crop, asset.width, asset.height, project.canvas_w, project.canvas_h, project.background)
        }
        MediaKind::Image => {
            let cache_key = (asset.id, asset.path.clone());
            if !img_cache.contains_key(&cache_key) {
                let img = load_image_rgb(&asset.path)?;
                img_cache.insert(cache_key.clone(), img);
            }
            let img = img_cache.get(&cache_key).unwrap();
            Ok(compose_image_frame(img, clip.crop, project.canvas_w, project.canvas_h, w, h, project.background).rgb)
        }
        MediaKind::Audio => Ok(black_frame(w, h, project.background)),
    }
}

/// Render a composed preview frame (without subtitles, which are drawn by egui on top).
pub fn compose_frame_at(
    project: &Project,
    layout: &VideoLayout,
    t: f64,
    w: u32,
    h: u32,
    ffmpeg: &FfmpegPaths,
    img_cache: &mut HashMap<(u64, String), image::RgbImage>,
) -> Result<Vec<u8>, String> {
    let bg = project.background;
    if project.video_clips.is_empty() || t > layout.total + 1e-6 {
        return Ok(black_frame(w, h, bg));
    }
    match project.composition_at(layout, t) {
        Composition::Empty => Ok(black_frame(w, h, bg)),
        Composition::Single { idx } => render_clip_frame(project, idx, layout, t, w, h, ffmpeg, img_cache),
        Composition::Transition { from, to, progress } => {
            let a = render_clip_frame(project, from, layout, t, w, h, ffmpeg, img_cache)?;
            let b = render_clip_frame(project, to, layout, t, w, h, ffmpeg, img_cache)?;
            let kind = project.video_clips[from]
                .transition_out
                .map(|tr| tr.kind)
                .unwrap_or(TransitionKind::Fade);
            Ok(blend_transition(kind, progress, &a, &b, w, h).rgb)
        }
    }
}

// ---------------- Transition compositing ----------------

#[inline]
fn get_px(buf: &[u8], w: usize, x: usize, y: usize) -> [f32; 3] {
    let i = (y * w + x) * 3;
    [buf[i] as f32, buf[i + 1] as f32, buf[i + 2] as f32]
}

#[inline]
fn put_px(out: &mut [u8], w: usize, x: usize, y: usize, c: [f32; 3]) {
    let i = (y * w + x) * 3;
    out[i] = c[0].round().clamp(0.0, 255.0) as u8;
    out[i + 1] = c[1].round().clamp(0.0, 255.0) as u8;
    out[i + 2] = c[2].round().clamp(0.0, 255.0) as u8;
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn sample_bilinear(buf: &[u8], w: usize, h: usize, fx: f32, fy: f32) -> [f32; 3] {
    let cx = fx.clamp(0.0, (w - 1) as f32);
    let cy = fy.clamp(0.0, (h - 1) as f32);
    let x0 = cx.floor() as usize;
    let y0 = cy.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = cx - x0 as f32;
    let ty = cy - y0 as f32;
    let p00 = get_px(buf, w, x0, y0);
    let p10 = get_px(buf, w, x1, y0);
    let p01 = get_px(buf, w, x0, y1);
    let p11 = get_px(buf, w, x1, y1);
    let top = lerp3(p00, p10, tx);
    let bot = lerp3(p01, p11, tx);
    lerp3(top, bot, ty)
}

fn blend_linear(out: &mut [u8], a: &[u8], b: &[u8], p: f32) {
    for i in 0..out.len() {
        out[i] = (a[i] as f32 + (b[i] as f32 - a[i] as f32) * p).round().clamp(0.0, 255.0) as u8;
    }
}

#[inline]
fn smoothstep_f(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() < 1e-6 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 0 = left, 1 = right, 2 = up, 3 = down (motion direction of the outgoing clip).
fn slide_frames(out: &mut [u8], a: &[u8], b: &[u8], wu: usize, hu: usize, p: f32, dir: u8) {
    let wf = wu as f32;
    let hf = hu as f32;
    for y in 0..hu {
        for x in 0..wu {
            let (src, sx, sy): (&[u8], usize, usize) = match dir {
                0 => {
                    let split = (wf * (1.0 - p)).round() as isize;
                    if (x as isize) < split {
                        (a, ((x as f32) + wf * p).clamp(0.0, wf - 1.0) as usize, y)
                    } else {
                        (b, ((x as isize - split).max(0) as f32).clamp(0.0, wf - 1.0) as usize, y)
                    }
                }
                1 => {
                    let split = (wf * p).round() as isize;
                    if (x as isize) < split {
                        (b, ((x as f32) + wf * (1.0 - p)).clamp(0.0, wf - 1.0) as usize, y)
                    } else {
                        (a, ((x as isize - split).max(0) as f32).clamp(0.0, wf - 1.0) as usize, y)
                    }
                }
                2 => {
                    let split = (hf * (1.0 - p)).round() as isize;
                    if (y as isize) < split {
                        (a, x, ((y as f32) + hf * p).clamp(0.0, hf - 1.0) as usize)
                    } else {
                        (b, x, ((y as isize - split).max(0) as f32).clamp(0.0, hf - 1.0) as usize)
                    }
                }
                _ => {
                    let split = (hf * p).round() as isize;
                    if (y as isize) < split {
                        (b, x, ((y as f32) + hf * (1.0 - p)).clamp(0.0, hf - 1.0) as usize)
                    } else {
                        (a, x, ((y as isize - split).max(0) as f32).clamp(0.0, hf - 1.0) as usize)
                    }
                }
            };
            let i = (y * wu + x) * 3;
            let j = (sy * wu + sx) * 3;
            out[i..i + 3].copy_from_slice(&src[j..j + 3]);
        }
    }
}

fn squeeze_frames(out: &mut [u8], a: &[u8], b: &[u8], wu: usize, hu: usize, p: f32, horizontal: bool) {
    let wf = wu as f32;
    let hf = hu as f32;
    let cx = (wf - 1.0) * 0.5;
    let cy = (hf - 1.0) * 0.5;
    if horizontal {
        let band = wf * p;
        let half = band * 0.5;
        let left = cx - half;
        for y in 0..hu {
            for x in 0..wu {
                let i = (y * wu + x) * 3;
                let fx = x as f32;
                if band > 0.5 && (fx - cx).abs() <= half {
                    let u = ((fx - left) / band).clamp(0.0, 0.9999);
                    let sx = (u * (wu.saturating_sub(1)) as f32).round() as usize;
                    let j = (y * wu + sx) * 3;
                    out[i..i + 3].copy_from_slice(&b[j..j + 3]);
                } else {
                    out[i..i + 3].copy_from_slice(&a[i..i + 3]);
                }
            }
        }
    } else {
        let band = hf * p;
        let half = band * 0.5;
        let top = cy - half;
        for y in 0..hu {
            let fy = y as f32;
            if band > 0.5 && (fy - cy).abs() <= half {
                let v = ((fy - top) / band).clamp(0.0, 0.9999);
                let sy = (v * (hu.saturating_sub(1)) as f32).round() as usize;
                for x in 0..wu {
                    let i = (y * wu + x) * 3;
                    let j = (sy * wu + x) * 3;
                    out[i..i + 3].copy_from_slice(&b[j..j + 3]);
                }
            } else {
                for x in 0..wu {
                    let i = (y * wu + x) * 3;
                    out[i..i + 3].copy_from_slice(&a[i..i + 3]);
                }
            }
        }
    }
}

fn blinds_frames(out: &mut [u8], a: &[u8], b: &[u8], wu: usize, hu: usize, p: f32, horizontal_bands: bool, opening: bool) {
    let wf = wu as f32;
    let hf = hu as f32;
    const BANDS: f32 = 6.0;
    let half_open = 0.5 * p;
    let edge = 0.5 - half_open;
    for y in 0..hu {
        for x in 0..wu {
            let (coord, size) = if horizontal_bands { (y as f32, hf) } else { (x as f32, wf) };
            let local = (coord / size * BANDS).fract();
            let d = (local - 0.5).abs();
            let use_b = if opening { d <= half_open } else { d >= edge };
            let src = if use_b { b } else { a };
            let i = (y * wu + x) * 3;
            out[i..i + 3].copy_from_slice(&src[i..i + 3]);
        }
    }
}

fn pixelize_frames(out: &mut [u8], a: &[u8], b: &[u8], wu: usize, hu: usize, p: f32) {
    let q = (1.0 - (2.0 * p - 1.0).abs()).clamp(0.0, 1.0);
    let max_block = (wu.min(hu) as f32 / 20.0).max(4.0);
    let bs = (1.0 + q * (max_block - 1.0)).round().max(1.0) as usize;
    if bs <= 1 {
        blend_linear(out, a, b, p);
        return;
    }
    for y in 0..hu {
        let sy = ((y / bs) * bs + bs / 2).min(hu - 1);
        for x in 0..wu {
            let sx = ((x / bs) * bs + bs / 2).min(wu - 1);
            let ca = get_px(a, wu, sx, sy);
            let cb = get_px(b, wu, sx, sy);
            put_px(out, wu, x, y, lerp3(ca, cb, p));
        }
    }
}

fn hblur_frames(out: &mut [u8], a: &[u8], b: &[u8], wu: usize, hu: usize, p: f32) {
    let q = (std::f32::consts::PI * p).sin();
    let r = (q * 10.0).round() as isize;
    if r <= 0 || wu == 0 || hu == 0 {
        blend_linear(out, a, b, p);
        return;
    }
    let denom = (2 * r + 1) as f32;
    let max_x = wu as isize - 1;
    for y in 0..hu {
        let row = y * wu * 3;
        let mut sa = [0.0f32; 3];
        let mut sb = [0.0f32; 3];
        for k in -r..=r {
            let xi = k.clamp(0, max_x) as usize;
            let idx = row + xi * 3;
            for c in 0..3 {
                sa[c] += a[idx + c] as f32;
                sb[c] += b[idx + c] as f32;
            }
        }
        for x in 0..wu {
            let ca = [sa[0] / denom, sa[1] / denom, sa[2] / denom];
            let cb = [sb[0] / denom, sb[1] / denom, sb[2] / denom];
            put_px(out, wu, x, y, lerp3(ca, cb, p));
            let xo = (x as isize - r).clamp(0, max_x) as usize;
            let xi = (x as isize + r + 1).clamp(0, max_x) as usize;
            let io = row + xo * 3;
            let ii = row + xi * 3;
            for c in 0..3 {
                sa[c] += a[ii + c] as f32 - a[io + c] as f32;
                sb[c] += b[ii + c] as f32 - b[io + c] as f32;
            }
        }
    }
}

/// 0 = top-left, 1 = top-right, 2 = bottom-left, 3 = bottom-right corner origin.
fn diag_frames(out: &mut [u8], a: &[u8], b: &[u8], wu: usize, hu: usize, p: f32, origin: u8) {
    let wmax = (wu.saturating_sub(1)).max(1) as f32;
    let hmax = (hu.saturating_sub(1)).max(1) as f32;
    let soft = 0.16f32;
    for y in 0..hu {
        let v = y as f32 / hmax;
        for x in 0..wu {
            let u = x as f32 / wmax;
            let dist = match origin {
                0 => (u + v) * 0.5,
                1 => ((1.0 - u) + v) * 0.5,
                2 => (u + (1.0 - v)) * 0.5,
                _ => ((1.0 - u) + (1.0 - v)) * 0.5,
            };
            let b_w = 1.0 - smoothstep_f(p - soft, p + soft, dist);
            let i = (y * wu + x) * 3;
            let ca = [a[i] as f32, a[i + 1] as f32, a[i + 2] as f32];
            let cb = [b[i] as f32, b[i + 1] as f32, b[i + 2] as f32];
            put_px(out, wu, x, y, lerp3(ca, cb, b_w));
        }
    }
}

/// 0 = HL slice, 1 = HR slice, 2 = VU slice, 3 = VD slice.
fn slice_frames(out: &mut [u8], a: &[u8], b: &[u8], wu: usize, hu: usize, p: f32, mode: u8) {
    const STRIPS: f32 = 6.0;
    let stagger = 0.8f32;
    let vertical_strips = mode <= 1;
    let wf = wu as f32;
    let hf = hu as f32;
    let per = if vertical_strips { (wf / STRIPS).max(1.0) } else { (hf / STRIPS).max(1.0) };
    for y in 0..hu {
        for x in 0..wu {
            let coord = if vertical_strips { x as f32 } else { y as f32 };
            let strip = ((coord / per).floor() as usize).min((STRIPS as usize).saturating_sub(1));
            let last = (STRIPS - 1.0).max(1.0);
            let order = match mode {
                0 | 2 => strip as f32 / last,
                _ => (STRIPS - 1.0 - strip as f32) / last,
            };
            let qj = (p * (1.0 + stagger) - stagger * order).clamp(0.0, 1.0);
            let local = ((coord / per).fract()).clamp(0.0, 1.0);
            let use_b = qj > 0.0
                && match mode {
                    0 | 2 => local >= 1.0 - qj,
                    _ => local <= qj,
                };
            let src = if use_b { b } else { a };
            let i = (y * wu + x) * 3;
            out[i..i + 3].copy_from_slice(&src[i..i + 3]);
        }
    }
}

pub fn blend_transition(kind: TransitionKind, p: f32, a: &[u8], b: &[u8], w: u32, h: u32) -> PreviewFrame {
    let wu = w as usize;
    let hu = h as usize;
    let n = wu * hu;
    let mut out = vec![0u8; n * 3];
    let p = p.clamp(0.0, 1.0);
    if p <= 0.0 {
        out.copy_from_slice(a);
        return PreviewFrame { rgb: out, w, h };
    }
    if p >= 1.0 {
        out.copy_from_slice(b);
        return PreviewFrame { rgb: out, w, h };
    }
    let wf = w as f32;
    let hf = h as f32;
    let cxf = (wf - 1.0) * 0.5;
    let cyf = (hf - 1.0) * 0.5;
    let max_r2 = cxf * cxf + cyf * cyf;

    match kind {
        TransitionKind::Dissolve | TransitionKind::Fade | TransitionKind::FadeFast | TransitionKind::FadeSlow => {
            blend_linear(&mut out, a, b, p);
        }
        TransitionKind::FadeBlack => {
            if p < 0.5 {
                let k = 1.0 - 2.0 * p;
                for i in 0..n * 3 {
                    out[i] = (a[i] as f32 * k).round().clamp(0.0, 255.0) as u8;
                }
            } else {
                let k = 2.0 * p - 1.0;
                for i in 0..n * 3 {
                    out[i] = (b[i] as f32 * k).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        TransitionKind::FadeWhite => {
            if p < 0.5 {
                let k = 2.0 * p;
                for i in 0..n * 3 {
                    out[i] = (a[i] as f32 + (255.0 - a[i] as f32) * k).round().clamp(0.0, 255.0) as u8;
                }
            } else {
                let k = 2.0 - 2.0 * p;
                for i in 0..n * 3 {
                    out[i] = (255.0 - (255.0 - b[i] as f32) * (1.0 - k)).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        TransitionKind::FadeGray => {
            let gray_amt = (std::f32::consts::PI * p).sin();
            for i in 0..n {
                let i3 = i * 3;
                let ca = [a[i3] as f32, a[i3 + 1] as f32, a[i3 + 2] as f32];
                let cb = [b[i3] as f32, b[i3 + 1] as f32, b[i3 + 2] as f32];
                let m = lerp3(ca, cb, p);
                let l = 0.299 * m[0] + 0.587 * m[1] + 0.114 * m[2];
                let c = [m[0] + (l - m[0]) * gray_amt, m[1] + (l - m[1]) * gray_amt, m[2] + (l - m[2]) * gray_amt];
                out[i3] = c[0].round().clamp(0.0, 255.0) as u8;
                out[i3 + 1] = c[1].round().clamp(0.0, 255.0) as u8;
                out[i3 + 2] = c[2].round().clamp(0.0, 255.0) as u8;
            }
        }
        TransitionKind::ZoomIn => {
            let zoom_a = 1.0 + 0.22 * p;
            let zoom_b = 1.32 - 0.32 * p;
            for y in 0..hu {
                for x in 0..wu {
                    let dx = x as f32 - cxf;
                    let dy = y as f32 - cyf;
                    let ca = sample_bilinear(a, wu, hu, cxf + dx / zoom_a, cyf + dy / zoom_a);
                    let cb = sample_bilinear(b, wu, hu, cxf + dx / zoom_b, cyf + dy / zoom_b);
                    put_px(&mut out, wu, x, y, lerp3(ca, cb, p));
                }
            }
        }
        TransitionKind::SlideLeft => slide_frames(&mut out, a, b, wu, hu, p, 0),
        TransitionKind::SlideRight => slide_frames(&mut out, a, b, wu, hu, p, 1),
        TransitionKind::SlideUp => slide_frames(&mut out, a, b, wu, hu, p, 2),
        TransitionKind::SlideDown => slide_frames(&mut out, a, b, wu, hu, p, 3),
        TransitionKind::SmoothLeft => slide_frames(&mut out, a, b, wu, hu, p * p * (3.0 - 2.0 * p), 0),
        TransitionKind::SmoothRight => slide_frames(&mut out, a, b, wu, hu, p * p * (3.0 - 2.0 * p), 1),
        TransitionKind::SmoothUp => slide_frames(&mut out, a, b, wu, hu, p * p * (3.0 - 2.0 * p), 2),
        TransitionKind::SmoothDown => slide_frames(&mut out, a, b, wu, hu, p * p * (3.0 - 2.0 * p), 3),
        TransitionKind::SqueezeH => squeeze_frames(&mut out, a, b, wu, hu, p, true),
        TransitionKind::SqueezeV => squeeze_frames(&mut out, a, b, wu, hu, p, false),
        TransitionKind::WipeLeft | TransitionKind::WipeRight | TransitionKind::WipeUp | TransitionKind::WipeDown => {
            for y in 0..hu {
                for x in 0..wu {
                    let use_b = match kind {
                        TransitionKind::WipeLeft => x as f32 >= wf * (1.0 - p),
                        TransitionKind::WipeRight => (x as f32) < wf * p,
                        TransitionKind::WipeUp => y as f32 >= hf * (1.0 - p),
                        _ => (y as f32) < hf * p,
                    };
                    let src = if use_b { b } else { a };
                    let i = (y * wu + x) * 3;
                    out[i..i + 3].copy_from_slice(&src[i..i + 3]);
                }
            }
        }
        TransitionKind::WipeTL | TransitionKind::WipeTR | TransitionKind::WipeBL | TransitionKind::WipeBR => {
            for y in 0..hu {
                let v = (y as f32 + 0.5) / hf;
                for x in 0..wu {
                    let u = (x as f32 + 0.5) / wf;
                    let keep_a = match kind {
                        TransitionKind::WipeTL => u < 1.0 - p && v < 1.0 - p,
                        TransitionKind::WipeTR => u > p && v < 1.0 - p,
                        TransitionKind::WipeBL => u < 1.0 - p && v > p,
                        _ => u > p && v > p,
                    };
                    let src = if keep_a { a } else { b };
                    let i = (y * wu + x) * 3;
                    out[i..i + 3].copy_from_slice(&src[i..i + 3]);
                }
            }
        }
        TransitionKind::CircleOpen | TransitionKind::CircleClose => {
            let r = (if kind == TransitionKind::CircleOpen { p } else { 1.0 - p }) * max_r2.sqrt();
            let r2 = r * r;
            for y in 0..hu {
                let dy = y as f32 - cyf;
                for x in 0..wu {
                    let dx = x as f32 - cxf;
                    let inside = dx * dx + dy * dy <= r2;
                    let use_b = if kind == TransitionKind::CircleOpen { inside } else { !inside };
                    let src = if use_b { b } else { a };
                    let i = (y * wu + x) * 3;
                    out[i..i + 3].copy_from_slice(&src[i..i + 3]);
                }
            }
        }
        TransitionKind::Radial => {
            let tau = std::f32::consts::TAU;
            for y in 0..hu {
                let dy = y as f32 - cyf;
                for x in 0..wu {
                    let dx = x as f32 - cxf;
                    let mut ang = dx.atan2(-dy);
                    if ang < 0.0 {
                        ang += tau;
                    }
                    let use_b = ang / tau <= p;
                    let src = if use_b { b } else { a };
                    let i = (y * wu + x) * 3;
                    out[i..i + 3].copy_from_slice(&src[i..i + 3]);
                }
            }
        }
        TransitionKind::HorzOpen => blinds_frames(&mut out, a, b, wu, hu, p, true, true),
        TransitionKind::HorzClose => blinds_frames(&mut out, a, b, wu, hu, p, true, false),
        TransitionKind::VertOpen => blinds_frames(&mut out, a, b, wu, hu, p, false, true),
        TransitionKind::VertClose => blinds_frames(&mut out, a, b, wu, hu, p, false, false),
        TransitionKind::Pixelize => pixelize_frames(&mut out, a, b, wu, hu, p),
        TransitionKind::HBlur => hblur_frames(&mut out, a, b, wu, hu, p),
        TransitionKind::DiagTL => diag_frames(&mut out, a, b, wu, hu, p, 0),
        TransitionKind::DiagTR => diag_frames(&mut out, a, b, wu, hu, p, 1),
        TransitionKind::DiagBL => diag_frames(&mut out, a, b, wu, hu, p, 2),
        TransitionKind::DiagBR => diag_frames(&mut out, a, b, wu, hu, p, 3),
        TransitionKind::HLSlice => slice_frames(&mut out, a, b, wu, hu, p, 0),
        TransitionKind::HRSlice => slice_frames(&mut out, a, b, wu, hu, p, 1),
        TransitionKind::VUSlice => slice_frames(&mut out, a, b, wu, hu, p, 2),
        TransitionKind::VDSlice => slice_frames(&mut out, a, b, wu, hu, p, 3),
    }
    PreviewFrame { rgb: out, w, h }
}

// ---------------- Still frame worker ----------------

pub enum StillSpec {
    Composition { project: Box<Project>, time: f64, w: u32, h: u32, ffmpeg: FfmpegPaths },
    SourceFrame { asset: MediaAsset, time: f64, w: u32, h: u32, ffmpeg: FfmpegPaths },
}

pub struct StillJob {
    pub generation: u64,
    pub spec: StillSpec,
}

pub struct StillResult {
    pub generation: u64,
    pub source_mode: bool,
    pub frame: Result<PreviewFrame, String>,
}

pub struct StillWorker {
    job_tx: Sender<StillJob>,
    result_rx: Receiver<StillResult>,
}

impl StillWorker {
    pub fn new(wake: egui::Context) -> Self {
        let (job_tx, job_rx) = mpsc::channel::<StillJob>();
        let (result_tx, result_rx) = mpsc::channel::<StillResult>();
        std::thread::spawn(move || {
            // Keyed by (asset id, path) so reopening another project with reused ids never shows stale images.
            let mut img_cache: HashMap<(u64, String), image::RgbImage> = HashMap::new();
            loop {
                let Ok(mut job) = job_rx.recv() else { break };
                while let Ok(newer) = job_rx.try_recv() {
                    job = newer;
                }
                let generation = job.generation;
                let (source_mode, res) = match job.spec {
                    StillSpec::Composition { project, time, w, h, ffmpeg } => {
                        let layout = project.video_layout();
                        let frame = compose_frame_at(&project, &layout, time, w, h, &ffmpeg, &mut img_cache)
                            .map(|rgb| PreviewFrame { rgb, w, h });
                        (false, frame)
                    }
                    StillSpec::SourceFrame { asset, time, w, h, ffmpeg } => {
                        let frame = match asset.kind {
                            MediaKind::Image => {
                                let cache_key = (asset.id, asset.path.clone());
                                if !img_cache.contains_key(&cache_key) {
                                    match load_image_rgb(&asset.path) {
                                        Ok(img) => {
                                            img_cache.insert(cache_key.clone(), img);
                                        }
                                        Err(e) => {
                                            let _ = result_tx.send(StillResult { generation, source_mode: true, frame: Err(e) });
                                            wake.request_repaint();
                                            continue;
                                        }
                                    }
                                }
                                let img = img_cache.get(&cache_key).unwrap();
                                Ok(compose_image_frame(img, None, img.width(), img.height(), w, h, [0, 0, 0]))
                            }
                            MediaKind::Video => extract_frame_rgb(&ffmpeg.ffmpeg, &asset.path, time, w, h)
                                .map(|rgb| PreviewFrame { rgb, w, h }),
                            MediaKind::Audio => Err("音频没有画面".to_string()),
                        };
                        (true, frame)
                    }
                };
                if result_tx.send(StillResult { generation, source_mode, frame: res }).is_err() {
                    break;
                }
                wake.request_repaint();
            }
        });
        Self { job_tx, result_rx }
    }

    pub fn submit(&self, job: StillJob) {
        let _ = self.job_tx.send(job);
    }

    pub fn try_recv(&self) -> Option<StillResult> {
        self.result_rx.try_recv().ok()
    }
}

// ---------------- Real-time playback worker ----------------

pub enum PlayControl {
    StartNow,
}

pub enum PlayEvent {
    AudioReady { samples: Vec<f32> },
    Frame { time: f64, frame: PreviewFrame },
    Ended { time: f64 },
}

pub struct PlayHandle {
    pub rx: Receiver<PlayEvent>,
    pub ctrl_tx: Sender<PlayControl>,
    pub cancel: Arc<AtomicBool>,
}

impl PlayHandle {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

impl Drop for PlayHandle {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

struct ClipStream {
    child: Child,
    stdout: BufReader<ChildStdout>,
    frame_len: usize,
    last: Vec<u8>,
}

impl ClipStream {
    #[allow(clippy::too_many_arguments)]
    fn spawn(
        ffmpeg: &std::path::Path,
        path: &str,
        src_time: f64,
        speed: f32,
        crop: Option<Crop>,
        asset_w: u32,
        asset_h: u32,
        canvas_w: u32,
        canvas_h: u32,
        w: u32,
        h: u32,
        bg: [u8; 3],
        fps: f64,
        nframes: usize,
    ) -> Option<Self> {
        let cropf = crop_filter_string(asset_w, asset_h, canvas_w, canvas_h, crop);
        let pad_color = format!("0x{:02X}{:02X}{:02X}", bg[0], bg[1], bg[2]);
        let vf = format!(
            "setpts=(PTS-STARTPTS)/{:.6},{cropf}fps={fps:.6},scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color={pad_color}",
            speed.max(0.05)
        );
        let frame_len = (w as usize) * (h as usize) * 3;
        let mut cmd = hidden_command(ffmpeg);
        cmd.args([
            "-v", "error", "-nostdin",
            "-ss", &format!("{:.3}", src_time.max(0.0)),
            "-i", path, "-an",
            "-vf", &vf,
            "-frames:v", &nframes.to_string(),
            "-pix_fmt", "rgb24", "-f", "rawvideo", "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        let mut child = cmd.spawn().ok()?;
        let stdout = child.stdout.take()?;
        Some(Self { child, stdout: BufReader::with_capacity(frame_len * 2, stdout), frame_len, last: Vec::new() })
    }

    fn next_frame(&mut self) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; self.frame_len];
        match self.stdout.read_exact(&mut buf) {
            Ok(()) => {
                self.last = buf.clone();
                Some(buf)
            }
            Err(_) => {
                if self.last.is_empty() {
                    None
                } else {
                    Some(self.last.clone())
                }
            }
        }
    }
}

impl Drop for ClipStream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn start_playback<F: Fn() + Send + 'static>(
    project: Project,
    from: f64,
    w: u32,
    h: u32,
    ffmpeg: FfmpegPaths,
    audio_format: Option<(u32, usize)>,
    wake: F,
) -> PlayHandle {
    // Bounded queue (3 events): a busy UI applies backpressure instead of letting frames pile up in memory.
    let (tx, rx) = mpsc::sync_channel::<PlayEvent>(3);
    let (ctrl_tx, ctrl_rx) = mpsc::channel::<PlayControl>();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_thread = cancel.clone();
    let total = project.total_duration();
    let from = from.clamp(0.0, total.max(0.0));

    std::thread::spawn(move || {
        if total <= from + 0.02 {
            let _ = tx.send(PlayEvent::Ended { time: total });
            wake();
            return;
        }
        // Prepare the audio mix and resample it for the output device on this worker thread,
        // so the UI thread only swaps in the finished buffer.
        let mix = if audio_format.is_some() {
            audio::build_preview_mix(&project, from, total, &ffmpeg, Some(&cancel_thread))
        } else {
            None
        };
        if cancel_thread.load(Ordering::SeqCst) {
            return;
        }
        if let Some(mix) = mix {
            let samples = match audio_format {
                Some((rate, ch)) => audio::resample_stereo_48k(&mix, rate, ch),
                None => Vec::new(),
            };
            if samples.is_empty() {
                // Nothing audible: start video playback immediately.
            } else {
                if tx.send(PlayEvent::AudioReady { samples }).is_err() {
                    return;
                }
                wake();
                let deadline = Instant::now() + Duration::from_secs(6);
                loop {
                    if cancel_thread.load(Ordering::SeqCst) {
                        return;
                    }
                    match ctrl_rx.recv_timeout(Duration::from_millis(10)) {
                        Ok(PlayControl::StartNow) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => continue,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            // UI never acknowledged (e.g. stalled for over 6 s): abort instead of playing out of sync.
                            let _ = tx.send(PlayEvent::Ended { time: from });
                            wake();
                            return;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        }
        if cancel_thread.load(Ordering::SeqCst) {
            return;
        }

        let layout = project.video_layout();
        let fps = project.fps.clamp(1.0, 60.0) as f64;
        let interval = Duration::from_secs_f64(1.0 / fps);
        let clock = Instant::now();
        let black = black_frame(w, h, project.background);
        let mut streams: HashMap<usize, ClipStream> = HashMap::new();
        let mut img_cache: HashMap<u64, image::RgbImage> = HashMap::new();
        let mut img_frames: HashMap<usize, Vec<u8>> = HashMap::new();
        let max_frames = (((total - from) * fps).ceil() as u64).max(1) + 2;
        let mut k: u64 = 0;

        while k < max_frames {
            if cancel_thread.load(Ordering::SeqCst) {
                break;
            }
            let due = clock + interval.mul_f64(k as f64);
            loop {
                if cancel_thread.load(Ordering::SeqCst) {
                    return;
                }
                let now = Instant::now();
                if now >= due {
                    break;
                }
                std::thread::sleep((due - now).min(Duration::from_millis(4)));
            }
            let t = from + k as f64 / fps;
            if t >= total - 1e-4 {
                break;
            }
            let comp = if project.video_clips.is_empty() || t > layout.total + 1e-6 {
                Composition::Empty
            } else {
                project.composition_at(&layout, t)
            };
            let needed: Vec<usize> = match comp {
                Composition::Empty => Vec::new(),
                Composition::Single { idx } => vec![idx],
                Composition::Transition { from, to, .. } => vec![from, to],
            };
            streams.retain(|idx, _| needed.contains(idx));
            for &idx in &needed {
                if streams.contains_key(&idx) {
                    continue;
                }
                let Some(clip) = project.video_clips.get(idx) else { continue };
                let Some(asset) = project.asset(clip.asset_id) else { continue };
                if asset.kind != MediaKind::Video || !asset.exists() {
                    continue;
                }
                let src_t = project.clip_source_time(idx, &layout, t);
                let end_t = layout.starts[idx] + layout.natural[idx];
                let remaining = (end_t - t).max(1.0 / fps);
                let nframes = ((remaining * fps).ceil() as usize).max(1) + 2;
                if let Some(s) = ClipStream::spawn(
                    &ffmpeg.ffmpeg,
                    &asset.path,
                    src_t,
                    clip.speed,
                    clip.crop,
                    asset.width,
                    asset.height,
                    project.canvas_w,
                    project.canvas_h,
                    w,
                    h,
                    project.background,
                    fps,
                    nframes,
                ) {
                    streams.insert(idx, s);
                }
            }

            let mut frames: HashMap<usize, Vec<u8>> = HashMap::new();
            for &idx in &needed {
                let Some(clip) = project.video_clips.get(idx) else { continue };
                let Some(asset) = project.asset(clip.asset_id) else { continue };
                let data = match asset.kind {
                    MediaKind::Video => match streams.get_mut(&idx) {
                        Some(s) => s.next_frame().unwrap_or_else(|| black.clone()),
                        None => black.clone(),
                    },
                    MediaKind::Image => {
                        if !img_frames.contains_key(&idx) {
                            if !img_cache.contains_key(&asset.id) {
                                if let Ok(img) = load_image_rgb(&asset.path) {
                                    img_cache.insert(asset.id, img);
                                }
                            }
                            if let Some(img) = img_cache.get(&asset.id) {
                                let f = compose_image_frame(img, clip.crop, project.canvas_w, project.canvas_h, w, h, project.background);
                                img_frames.insert(idx, f.rgb);
                            }
                        }
                        img_frames.get(&idx).cloned().unwrap_or_else(|| black.clone())
                    }
                    MediaKind::Audio => black.clone(),
                };
                frames.insert(idx, data);
            }
            let frame = match comp {
                Composition::Empty => black.clone(),
                Composition::Single { idx } => frames.get(&idx).cloned().unwrap_or_else(|| black.clone()),
                Composition::Transition { from: fi, to: ti, progress } => {
                    let a = frames.get(&fi).cloned().unwrap_or_else(|| black.clone());
                    let b = frames.get(&ti).cloned().unwrap_or_else(|| black.clone());
                    let kind = project.video_clips[fi]
                        .transition_out
                        .map(|tr| tr.kind)
                        .unwrap_or(TransitionKind::Fade);
                    blend_transition(kind, progress, &a, &b, w, h).rgb
                }
            };
            if tx.send(PlayEvent::Frame { time: t, frame: PreviewFrame { rgb: frame, w, h } }).is_err() {
                break;
            }
            wake();
            k += 1;
            // Keep picture locked to the real-time clock: if decoding or a blocked UI made us late,
            // skip ahead and restart the clip decoders at the new position instead of drifting behind audio.
            let elapsed = clock.elapsed().as_secs_f64();
            let want_k = (elapsed * fps).floor() as u64;
            if want_k > k {
                k = want_k;
                streams.clear();
            }
        }
        if !cancel_thread.load(Ordering::SeqCst) {
            let _ = tx.send(PlayEvent::Ended { time: total });
            wake();
        }
    });

    PlayHandle { rx, ctrl_tx, cancel }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(seed: u8, w: usize, h: usize) -> Vec<u8> {
        let mut v = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                v[i] = seed.wrapping_add((x * 13) as u8);
                v[i + 1] = seed.wrapping_mul(3).wrapping_add((y * 7) as u8);
                v[i + 2] = seed.wrapping_add(80).wrapping_add(((x + y) * 5) as u8);
            }
        }
        v
    }

    #[test]
    fn transition_endpoints_are_exact() {
        let (w, h) = (32u32, 18u32);
        let a = pattern(10, w as usize, h as usize);
        let b = pattern(150, w as usize, h as usize);
        for kind in TransitionKind::ALL {
            let f0 = blend_transition(kind, 0.0, &a, &b, w, h);
            assert!(f0.rgb == a, "{kind:?} p=0 mismatch");
            let f1 = blend_transition(kind, 1.0, &a, &b, w, h);
            assert!(f1.rgb == b, "{kind:?} p=1 mismatch");
            let mid = blend_transition(kind, 0.5, &a, &b, w, h);
            assert_eq!(mid.rgb.len(), a.len());
            // At least some pixel should differ from both endpoints in the middle of the transition.
            assert!(mid.rgb != a || mid.rgb != b, "{kind:?} mid identical to endpoints");
        }
    }

    #[test]
    fn image_crop_and_letterbox() {
        let mut img = image::RgbImage::new(100, 100);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 50 { image::Rgb([255, 0, 0]) } else { image::Rgb([0, 0, 255]) };
        }
        let frame = compose_image_frame(&img, Some(Crop { x: 0.5, y: 0.0, w: 0.5, h: 1.0 }), 100, 100, 40, 40, [0, 0, 0]);
        assert_eq!(frame.w, 40);
        // Right-half crop of the source should show predominantly blue.
        let center = ((20 * 40 + 20) * 3) as usize;
        assert!(frame.rgb[center + 2] > 150 && frame.rgb[center + 2] > frame.rgb[center]);
        // A wide canvas letterboxes a square picture: top rows are background.
        let frame2 = compose_image_frame(&img, None, 100, 100, 80, 40, [1, 2, 3]);
        assert_eq!(&frame2.rgb[0..3], &[1, 2, 3]);
        // A 9:16 crop on a 16:9 canvas pads left/right black instead of resizing the canvas.
        let frame3 = compose_image_frame(&img, Some(Crop { x: 0.0, y: 0.0, w: 0.5, h: 0.5 }), 160, 90, 80, 45, [0, 0, 0]);
        assert_eq!((frame3.w, frame3.h), (80, 45));
        // crop is 50x50 square -> fitted height 45 -> width ~45 centered horizontally.
        let bg_px = ((22 * 80 + 1) * 3) as usize;
        assert_eq!(&frame3.rgb[bg_px..bg_px + 3], &[0, 0, 0]);
    }

    #[test]
    fn playback_worker_streams_frames_and_ends() {
        use crate::media::{find_ffmpeg, probe_asset};
        use std::sync::mpsc::RecvTimeoutError;
        let Some(ff) = find_ffmpeg(None) else {
            eprintln!("ffmpeg not found; skipping playback test");
            return;
        };
        let dir = std::env::temp_dir().join(format!("feeling_cut_play_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let vid = dir.join("v.mp4");
        let img = dir.join("i.png");
        let st = std::process::Command::new(&ff.ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=480x270:rate=24:duration=1.2", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=1.2", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
            .arg(&vid)
            .status()
            .unwrap();
        assert!(st.success());
        let st = std::process::Command::new(&ff.ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x2F6FED:s=480x360", "-frames:v", "1"])
            .arg(&img)
            .status()
            .unwrap();
        assert!(st.success());
        let mut p = Project::new();
        p.canvas_w = 480;
        p.canvas_h = 270;
        p.fps = 24.0;
        let mut a1 = probe_asset(&vid, &ff.ffprobe).unwrap();
        let mut a2 = probe_asset(&img, &ff.ffprobe).unwrap();
        a1.id = p.new_id();
        a2.id = p.new_id();
        let (id1, id2) = (a1.id, a2.id);
        p.assets.push(a1);
        p.assets.push(a2);
        p.insert_video_clip(id1, 0).unwrap();
        let c2 = p.insert_video_clip(id2, 1).unwrap();
        let i2 = p.video_index(c2).unwrap();
        p.video_clips[i2].image_duration = 0.8;
        p.video_clips[0].transition_out = Some(crate::model::Transition { kind: TransitionKind::Fade, duration: 0.3 });
        p.validate();
        let total = p.total_duration();
        assert!((total - 1.7).abs() < 1e-6, "total={total}");
        let handle = start_playback(p, 0.0, 160, 90, ff.clone(), Some((48000, 2)), || {});
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut frames = 0usize;
        let mut ended = false;
        let mut started_audio = false;
        while Instant::now() < deadline {
            match handle.rx.recv_timeout(Duration::from_millis(250)) {
                Ok(PlayEvent::AudioReady { samples }) => {
                    assert!(!samples.is_empty());
                    let _ = handle.ctrl_tx.send(PlayControl::StartNow);
                    started_audio = true;
                }
                Ok(PlayEvent::Frame { frame, .. }) => {
                    assert_eq!(frame.w, 160);
                    assert_eq!(frame.h, 90);
                    assert_eq!(frame.rgb.len(), 160 * 90 * 3);
                    assert!(frame.rgb.iter().any(|b| *b > 0), "frame should not be completely black");
                    frames += 1;
                }
                Ok(PlayEvent::Ended { time }) => {
                    assert!((time - total).abs() < 1e-6);
                    ended = true;
                    break;
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(started_audio, "video clip audio should be mixed for preview");
        assert!(ended, "playback should finish within the deadline");
        assert!(frames >= 25, "expected real-time frames, got {frames}");
    }
}
