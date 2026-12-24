use crate::media::{hidden_command, FfmpegPaths};
use crate::model::{MediaKind, Project};
use crate::util::atempo_filters;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::io::Read;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const MIX_RATE: f64 = 48000.0;

struct Playback {
    samples: Vec<f32>,
    pos: usize,
    playing: bool,
}

struct Shared {
    playback: Option<Playback>,
}

pub struct AudioEngine {
    shared: Arc<Mutex<Shared>>,
    _stream: Stream,
    sample_rate: u32,
    channels: usize,
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    shared: Arc<Mutex<Shared>>,
) -> Result<Stream, cpal::BuildStreamError>
where
    T: SizedSample + FromSample<f32>,
{
    device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            let zero = T::from_sample(0.0f32);
            let mut guard = match shared.lock() {
                Ok(g) => g,
                Err(_) => {
                    for s in data.iter_mut() {
                        *s = zero;
                    }
                    return;
                }
            };
            if let Some(pb) = guard.playback.as_mut() {
                if pb.playing {
                    for s in data.iter_mut() {
                        let v = if pb.pos < pb.samples.len() {
                            let v = pb.samples[pb.pos];
                            pb.pos += 1;
                            v
                        } else {
                            pb.playing = false;
                            0.0
                        };
                        *s = T::from_sample(v.clamp(-1.0, 1.0));
                    }
                } else {
                    for s in data.iter_mut() {
                        *s = zero;
                    }
                }
            } else {
                for s in data.iter_mut() {
                    *s = zero;
                }
            }
        },
        |err| eprintln!("音频输出错误: {err}"),
        None,
    )
}

impl AudioEngine {
    pub fn new() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or_else(|| "未找到音频输出设备".to_string())?;
        let supported = device.default_output_config().map_err(|e| format!("无法读取音频输出配置：{e}"))?;
        let sample_format = supported.sample_format();
        let sample_rate = supported.sample_rate().0;
        let channels = supported.channels() as usize;
        let config: StreamConfig = supported.into();
        let shared = Arc::new(Mutex::new(Shared { playback: None }));
        let stream = match sample_format {
            SampleFormat::F32 => build_stream::<f32>(&device, &config, shared.clone()),
            SampleFormat::I16 => build_stream::<i16>(&device, &config, shared.clone()),
            SampleFormat::U16 => build_stream::<u16>(&device, &config, shared.clone()),
            SampleFormat::I32 => build_stream::<i32>(&device, &config, shared.clone()),
            SampleFormat::F64 => build_stream::<f64>(&device, &config, shared.clone()),
            other => return Err(format!("不支持的音频采样格式：{other:?}")),
        }
        .map_err(|e| format!("无法创建音频输出流：{e}"))?;
        stream.play().map_err(|e| format!("无法启动音频输出：{e}"))?;
        Ok(Self { shared, _stream: stream, sample_rate, channels })
    }

    /// Output device format: (sample rate, channel count).
    pub fn format(&self) -> (u32, usize) {
        (self.sample_rate, self.channels.max(1))
    }

    /// Start playing a buffer that was already resampled to the output device format (O(1) on the UI thread).
    pub fn play_preformatted(&self, samples: Vec<f32>) -> Result<(), String> {
        if samples.is_empty() {
            return Ok(());
        }
        let old = {
            let mut guard = self.shared.lock().map_err(|_| "音频状态锁失败".to_string())?;
            guard.playback.replace(Playback { samples, pos: 0, playing: true })
        };
        // Free any previous (possibly very large) buffer after releasing the audio callback lock.
        drop(old);
        Ok(())
    }

    pub fn stop(&self) {
        // Releasing the playback buffer avoids holding minutes of PCM in memory while paused.
        let old = match self.shared.lock() {
            Ok(mut guard) => guard.playback.take(),
            Err(_) => None,
        };
        drop(old);
    }

}

fn decode_segment(
    ffmpeg: &std::path::Path,
    path: &str,
    src_start: f64,
    src_dur: f64,
    speed: f32,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<f32>, String> {
    if src_dur <= 0.001 {
        return Ok(Vec::new());
    }
    let tempo = atempo_filters(speed);
    let mut child = hidden_command(ffmpeg)
        .args([
            "-v", "error", "-nostdin",
            "-ss", &format!("{:.6}", src_start.max(0.0)),
            "-t", &format!("{:.6}", src_dur),
            "-i", path,
            "-vn", "-af", &tempo,
            "-ac", "2", "-ar", "48000", "-f", "f32le", "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("无法运行 ffmpeg：{e}"))?;
    let mut stdout = child.stdout.take().ok_or_else(|| "无法读取音频输出".to_string())?;
    let mut bytes: Vec<u8> = Vec::new();
    let mut buf = [0u8; 16384];
    loop {
        if let Some(c) = cancel {
            if c.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("已取消".to_string());
            }
        }
        match stdout.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&buf[..n]),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("音频读取失败：{e}"));
            }
        }
    }
    let status = child.wait().map_err(|e| format!("等待 ffmpeg 失败：{e}"))?;
    if !status.success() {
        return Err("音频解码失败".to_string());
    }
    let mut samples = Vec::with_capacity(bytes.len() / 4);
    for ch in bytes.chunks_exact(4) {
        samples.push(f32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]));
    }
    Ok(samples)
}

#[allow(clippy::too_many_arguments)]
fn mix_in(
    buf: &mut [f32],
    decoded: &[f32],
    from_frame: i64,
    clip_start: f64,
    from: f64,
    decoded_start_timeline: f64,
    duration: f64,
    volume: f32,
    fade_in: f64,
    fade_out: f64,
) {
    let frames = buf.len() / 2;
    let dec_frames = decoded.len() / 2;
    for j in 0..dec_frames {
        let t_abs = decoded_start_timeline + j as f64 / MIX_RATE;
        let f_idx = from_frame + (j as i64);
        if f_idx < 0 {
            continue;
        }
        let f_idx = f_idx as usize;
        if f_idx >= frames {
            break;
        }
        let local = t_abs - clip_start;
        let mut g = volume as f64;
        if fade_in > 1e-6 {
            g *= (local / fade_in).clamp(0.0, 1.0);
        }
        if fade_out > 1e-6 {
            g *= ((duration - local) / fade_out).clamp(0.0, 1.0);
        }
        if g <= 0.0 {
            continue;
        }
        let l = decoded[j * 2] as f64 * g;
        let r = decoded[j * 2 + 1] as f64 * g;
        buf[f_idx * 2] += l as f32;
        buf[f_idx * 2 + 1] += r as f32;
    }
    let _ = from;
}

/// Build a stereo 48 kHz preview mix for [from, total). Returns None when there is no audible source.
pub fn build_preview_mix(
    project: &Project,
    from: f64,
    total: f64,
    ffmpeg: &FfmpegPaths,
    cancel: Option<&AtomicBool>,
) -> Option<Vec<f32>> {
    let span = total - from;
    if span <= 0.01 {
        return None;
    }
    let frames = (span * MIX_RATE).ceil() as usize + 256;
    let mut buf = vec![0.0f32; frames * 2];
    let mut any_source = false;
    let layout = project.video_layout();

    // Audio from video clips (with transition crossfades).
    for (i, clip) in project.video_clips.iter().enumerate() {
        if let Some(c) = cancel {
            if c.load(Ordering::SeqCst) {
                return None;
            }
        }
        let Some(asset) = project.asset(clip.asset_id) else { continue };
        if asset.kind != MediaKind::Video || !asset.has_audio || clip.volume <= 0.001 || !asset.exists() {
            continue;
        }
        let d = layout.natural[i];
        let start = layout.starts[i];
        if start + d <= from + 1e-6 || start >= total - 1e-6 {
            continue;
        }
        let lo = (from - start).max(0.0);
        let src_start = clip.src_in + lo * clip.speed as f64;
        let src_dur = (clip.src_out - src_start).max(0.0);
        if src_dur <= 0.005 {
            continue;
        }
        let Ok(decoded) = decode_segment(&ffmpeg.ffmpeg, &asset.path, src_start, src_dur, clip.speed, cancel) else {
            if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
                return None;
            }
            continue;
        };
        let fade_in = if i > 0 { layout.transitions[i - 1] } else { 0.0 };
        let fade_out = if i + 1 < project.video_clips.len() { layout.transitions[i] } else { 0.0 };
        let start_frame = ((start + lo - from) * MIX_RATE).round() as i64;
        mix_in(&mut buf, &decoded, start_frame, start, from, start + lo, d, clip.volume, fade_in, fade_out);
        any_source = true;
    }

    // Audio track clips.
    let mut audio_clips: Vec<_> = project.audio_clips.iter().collect();
    audio_clips.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    for clip in audio_clips {
        if let Some(c) = cancel {
            if c.load(Ordering::SeqCst) {
                return None;
            }
        }
        let Some(asset) = project.asset(clip.asset_id) else { continue };
        if asset.kind != MediaKind::Audio || clip.volume <= 0.001 || !asset.exists() {
            continue;
        }
        let d = project.audio_natural(clip);
        let start = clip.start;
        if start + d <= from + 1e-6 || start >= total - 1e-6 {
            continue;
        }
        let lo = (from - start).max(0.0);
        let src_start = clip.src_in + lo * clip.speed as f64;
        let src_dur = (clip.src_out - src_start).max(0.0);
        if src_dur <= 0.005 {
            continue;
        }
        let Ok(decoded) = decode_segment(&ffmpeg.ffmpeg, &asset.path, src_start, src_dur, clip.speed, cancel) else {
            if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
                return None;
            }
            continue;
        };
        let mut c = clip.clone();
        Project::clamp_audio_fades(&mut c);
        let start_frame = ((start + lo - from) * MIX_RATE).round() as i64;
        mix_in(&mut buf, &decoded, start_frame, start, from, start + lo, d, clip.volume, c.fade_in, c.fade_out);
        any_source = true;
    }

    if !any_source {
        return None;
    }
    for v in buf.iter_mut() {
        *v = v.clamp(-1.0, 1.0);
    }
    Some(buf)
}

/// Resample a stereo 48 kHz buffer to the output device format. Runs on the playback worker thread.
pub fn resample_stereo_48k(stereo: &[f32], sample_rate: u32, channels: usize) -> Vec<f32> {
    let frames = stereo.len() / 2;
    if frames == 0 || sample_rate == 0 {
        return Vec::new();
    }
    let ch = channels.max(1);
    let ratio = MIX_RATE / sample_rate as f64;
    let out_frames = ((frames as f64) / ratio).ceil().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_frames * ch);
    if sample_rate == MIX_RATE as u32 {
        for i in 0..frames {
            let l = stereo[i * 2];
            let r = stereo[i * 2 + 1];
            if ch == 1 {
                out.push((l + r) * 0.5);
            } else {
                out.push(l);
                out.push(r);
                for _ in 2..ch {
                    out.push(0.0);
                }
            }
        }
        return out;
    }
    for i in 0..out_frames {
        let src_pos = i as f64 * ratio;
        let i0 = (src_pos.floor() as usize).min(frames - 1);
        let i1 = (i0 + 1).min(frames - 1);
        let frac = (src_pos - i0 as f64) as f32;
        let l = stereo[i0 * 2] * (1.0 - frac) + stereo[i1 * 2] * frac;
        let r = stereo[i0 * 2 + 1] * (1.0 - frac) + stereo[i1 * 2 + 1] * frac;
        if ch == 1 {
            out.push((l + r) * 0.5);
        } else {
            out.push(l);
            out.push(r);
            for _ in 2..ch {
                out.push(0.0);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_keeps_duration_and_channels() {
        let input = vec![0.5f32; 4800 * 2];
        let same = resample_stereo_48k(&input, 48000, 2);
        assert_eq!(same.len(), input.len());
        assert!((same[0] - 0.5).abs() < 1e-6);
        let half = resample_stereo_48k(&input, 24000, 1);
        assert_eq!(half.len(), 2400);
        assert!((half[0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn mix_in_places_samples_and_fades() {
        let mut buf = vec![0.0f32; 48000 * 2];
        // 0.5s stereo clip starting at 0.25s, full volume.
        let decoded = vec![0.5f32; 24000 * 2];
        let start = 0.25f64;
        mix_in(&mut buf, &decoded, (0.25 * 48000.0) as i64, start, 0.0, start, 0.5, 1.0, 0.0, 0.0);
        assert!(buf[0] == 0.0);
        let idx = (0.3 * 48000.0) as usize;
        assert!((buf[idx * 2] - 0.5).abs() < 1e-6);
    }
}