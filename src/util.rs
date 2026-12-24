use std::path::{Path, PathBuf};

pub fn fmt_time(seconds: f64) -> String {
    let t = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    let total_cs = (t * 100.0).round() as u64;
    let cs = total_cs % 100;
    let total_s = total_cs / 100;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}.{cs:02}")
    } else {
        format!("{m:02}:{s:02}.{cs:02}")
    }
}

/// Force text onto one line: line breaks/tabs become spaces, repeated spaces collapse, ends are trimmed.
pub fn single_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_space = true;
    for ch in text.chars() {
        let c = match ch {
            '\n' | '\r' | '\t' => ' ',
            other => other,
        };
        if c == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

pub fn fmt_duration(seconds: f64) -> String {
    let t = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    if t >= 3600.0 {
        fmt_time(t)
    } else {
        let total_s = t.round() as u64;
        format!("{:02}:{:02}", total_s / 60, total_s % 60)
    }
}

pub fn fmt_fps(fps: f32) -> String {
    if (fps - fps.round()).abs() < 0.01 {
        format!("{:.0}", fps.round())
    } else {
        format!("{:.2}", fps)
    }
}

pub fn human_size(bytes: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn fit_dims(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let w = w.max(1) as f64;
    let h = h.max(1) as f64;
    let scale = (max_w as f64 / w).min(max_h as f64 / h);
    let nw = (w * scale).round().max(2.0) as u32;
    let nh = (h * scale).round().max(2.0) as u32;
    (nw & !1, nh & !1)
}

pub fn even(v: u32) -> u32 {
    (v & !1).max(2)
}

pub fn unique_path(base: &Path, suffix: &str, ext: &str) -> PathBuf {
    let mut p = PathBuf::from(format!("{}{}{}", base.display(), suffix, ext));
    let stem = base.to_string_lossy();
    let mut index = 2;
    while p.exists() {
        p = PathBuf::from(format!("{stem}{suffix}_{index}{ext}"));
        index += 1;
    }
    p
}

pub fn clamp_f64(v: f64, lo: f64, hi: f64) -> f64 {
    if !v.is_finite() {
        lo
    } else {
        v.max(lo).min(hi)
    }
}

pub fn atempo_filters(speed: f32) -> String {
    let mut s = speed.clamp(0.05, 100.0) as f64;
    let mut parts: Vec<String> = Vec::new();
    while s > 2.0 {
        parts.push("atempo=2".to_string());
        s /= 2.0;
    }
    while s < 0.5 {
        parts.push("atempo=0.5".to_string());
        s /= 0.5;
    }
    parts.push(format!("atempo={:.6}", s));
    parts.join(",")
}

pub fn escape_ff_path_for_filter(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    s.replace(':', "\\:").replace('\'', "\\\'")
}
