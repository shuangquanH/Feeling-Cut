use crate::media::{extract_waveform, hidden_command, probe_asset, FfmpegPaths};
use crate::model::{MediaAsset, MediaKind};
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc::{self, Sender}, Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const GENDERS: [&str; 2] = ["male", "female"];
pub const AGES: [&str; 5] = ["Child", "Teenager", "Youth-Adult", "Middle-aged", "Elderly"];
pub const LEVELS: [&str; 5] = ["very_low", "low", "moderate", "high", "very_high"];

fn default_temperature() -> f64 {
    0.8
}
fn default_top_k() -> i64 {
    50
}
fn default_top_p() -> f64 {
    0.95
}
fn default_max_new_tokens() -> i64 {
    1000
}
fn default_bool() -> bool {
    true
}
fn default_seed() -> u64 {
    4_294_967_295
}

/// Default voice parameters match the male dialogue workflow.
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct TtsParams {
    #[serde(default = "default_str_male")]
    pub gender: String,
    #[serde(default = "default_str_middle_aged")]
    pub age: String,
    #[serde(default = "default_str_moderate")]
    pub pitch: String,
    #[serde(default = "default_str_very_high")]
    pub speed: String,
    #[serde(default = "default_temperature")]
    pub temperature: f64,
    #[serde(default = "default_top_k")]
    pub top_k: i64,
    #[serde(default = "default_top_p")]
    pub top_p: f64,
    #[serde(default = "default_max_new_tokens")]
    pub max_new_tokens: i64,
    #[serde(default = "default_bool")]
    pub do_sample: bool,
    #[serde(default = "default_bool")]
    pub unload_model: bool,
    #[serde(default = "default_seed")]
    pub seed: u64,
}

fn default_str_male() -> String { "male".into() }
fn default_str_middle_aged() -> String { "Middle-aged".into() }
fn default_str_moderate() -> String { "moderate".into() }
fn default_str_very_high() -> String { "very_high".into() }

impl Default for TtsParams {
    fn default() -> Self {
        Self {
            gender: "male".into(),
            age: "Middle-aged".into(),
            pitch: "moderate".into(),
            speed: "very_high".into(),
            temperature: 0.8,
            top_k: 50,
            top_p: 0.95,
            max_new_tokens: 1000,
            do_sample: true,
            unload_model: true,
            seed: 4_294_967_295,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TtsCue {
    pub text: String,
    pub start: f64,
}

pub enum TtsEvent {
    Started { total: usize },
    Generated {
        index: usize,
        total: usize,
        cue: TtsCue,
        asset: MediaAsset,
        waveform: Option<Vec<f32>>,
    },
    Error { index: usize, message: String },
    Done { succeeded: usize, failed: usize, cancelled: bool },
}

pub struct TtsHandle {
    cancel: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

fn kill_child(child: &Arc<Mutex<Option<Child>>>) {
    if let Ok(mut guard) = child.lock() {
        if let Some(child) = guard.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl TtsHandle {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        kill_child(&self.child);
    }
}

enum WorkerCmd {
    Batch {
        params: TtsParams,
        cues: Vec<TtsCue>,
        batch_dir: PathBuf,
        ffmpeg: FfmpegPaths,
        cancel: Arc<AtomicBool>,
    },
    Unload { reply: Sender<Result<(), String>> },
    Shutdown,
}

/// Long-lived Python inference worker so the loaded Spark-TTS model can be
/// explicitly released without restarting the process.
pub struct TtsEngine {
    cmd_tx: Sender<WorkerCmd>,
    cancel: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

const WORKER_SCRIPT: &str = r#"
import contextlib
import gc
import json
import os
import sys

sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8")

with open(sys.argv[1], "r", encoding="utf-8") as f:
    cfg = json.load(f)

runtime_dir = cfg["runtime_dir"]
if runtime_dir not in sys.path:
    sys.path.insert(0, runtime_dir)
os.environ["FEELING_CUT_TTS_MODEL"] = cfg["model_dir"]

import sparktts.builtin_node as builtin_node
from sparktts.builtin_node import SparkTTSRun

node = SparkTTSRun()
for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    req = json.loads(raw)
    try:
        if req.get("cmd") == "unload":
            with contextlib.redirect_stdout(sys.stderr):
                builtin_node.MODEL_CACHE = None
                builtin_node.TOKENIZER = None
                builtin_node.AUDIO_TOKENIZER = None
                gc.collect()
                import torch
                if torch.cuda.is_available():
                    torch.cuda.empty_cache()
            print(json.dumps({"ok": True, "unloaded": True}), flush=True)
            continue
        seed = int(req["seed"])
        # 4294967295 is a "fixed" sentinel; forcing that exact seed into
        # torch.manual_seed can make Spark-TTS emit no timbre token on some texts.
        if seed >= 4294967295:
            seed = 0
        for attempt in range(2):
            try:
                with contextlib.redirect_stdout(sys.stderr):
                    audio, = node.speak(
                        text=req["text"],
                        gender=req["gender"],
                        age=req["age"],
                        pitch=req["pitch"],
                        speed=req["speed"],
                        temperature=float(req["temperature"]),
                        top_k=int(req["top_k"]),
                        top_p=float(req["top_p"]),
                        max_new_tokens=int(req["max_new_tokens"]),
                        do_sample=bool(req["do_sample"]),
                        unload_model=bool(req["unload_model"]),
                        seed=seed,
                    )
                break
            except Exception as exc:
                if attempt == 0 and seed != 0 and "token" in str(exc):
                    seed = 0
                    continue
                raise
        import soundfile as sf
        wav = audio["waveform"].detach().cpu().float().squeeze(0).transpose(0, 1).numpy()
        sr = int(audio["sample_rate"])
        sf.write(req["path"], wav, sr)
        print(json.dumps({"ok": True, "path": req["path"], "duration": float(wav.shape[0]) / sr}), flush=True)
    except Exception as exc:
        print(json.dumps({"ok": False, "error": str(exc)}), flush=True)
"#;

fn bundled_runtime_dir() -> PathBuf {
    let candidates = [
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("runtime"))),
        std::env::current_dir().ok().map(|d| d.join("runtime")),
    ];
    for candidate in candidates.into_iter().flatten() {
        if candidate.join("sparktts").is_dir() && candidate.join("Spark-TTS-0.5B").is_dir() {
            return candidate;
        }
    }
    PathBuf::from("runtime")
}

fn tts_output_dir() -> PathBuf {
    PathBuf::from("output").join("tts")
}

fn safe_name(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\n' | '\r'))
        .take(18)
        .collect::<String>()
        .trim()
        .to_string()
}

fn read_log_tail(path: &Path) -> String {
    fs::read_to_string(path)
        .ok()
        .unwrap_or_default()
        .lines()
        .rev()
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n")
}

impl TtsEngine {
    pub fn spawn(tx: Sender<TtsEvent>, wake: Context) -> Result<Self, String> {
        let runtime_dir = bundled_runtime_dir();
        let model_dir = runtime_dir.join("Spark-TTS-0.5B");
        if !runtime_dir.join("sparktts").is_dir() || !model_dir.is_dir() {
            return Err(format!("内置 Spark-TTS 运行时不完整：{}", runtime_dir.display()));
        }
        let out_dir = tts_output_dir();
        fs::create_dir_all(&out_dir).map_err(|e| format!("无法创建输出目录：{e}"))?;
        let script_path = out_dir.join("spark_tts_worker.py");
        let cfg_path = out_dir.join("spark_tts_worker.json");
        let log_path = out_dir.join("spark_tts_worker.log");
        fs::write(&script_path, WORKER_SCRIPT).map_err(|e| format!("无法写入推理脚本：{e}"))?;
        let cfg = serde_json::json!({
            "runtime_dir": runtime_dir.to_string_lossy(),
            "model_dir": model_dir.to_string_lossy(),
        });
        fs::write(&cfg_path, serde_json::to_string_pretty(&cfg).unwrap_or_default())
            .map_err(|e| format!("无法写入推理配置：{e}"))?;
        let log = fs::File::create(&log_path).map_err(|e| format!("无法写入推理日志：{e}"))?;

        let python = PathBuf::from("python");
        let mut child = hidden_command(&python)
            .arg("-u")
            .arg(&script_path)
            .arg(&cfg_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(log))
            .spawn()
            .map_err(|e| format!("无法启动 Python（{}）：{e}", python.display()))?;
        let stdin = child.stdin.take().ok_or("无法连接推理进程输入")?;
        let stdout = child.stdout.take().ok_or("无法连接推理进程输出")?;
        let child_slot = Arc::new(Mutex::new(Some(child)));
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCmd>();
        let cancel = Arc::new(AtomicBool::new(false));

        let reader_child = child_slot.clone();
        let reader_cancel = cancel.clone();
        std::thread::spawn(move || {
            let mut stdin = stdin;
            let mut reader = BufReader::new(stdout);
            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    WorkerCmd::Batch { params, cues, batch_dir, ffmpeg, cancel } => {
                        run_batch(
                            &mut stdin, &mut reader, &reader_child, &params, &cues,
                            &batch_dir, &ffmpeg, &cancel, &tx, &wake, &log_path,
                        );
                    }
                    WorkerCmd::Unload { reply } => {
                        let _ = reply.send(request_unload(&mut stdin, &mut reader, &log_path));
                    }
                    WorkerCmd::Shutdown => break,
                }
            }
            reader_cancel.store(true, Ordering::SeqCst);
            kill_child(&reader_child);
        });

        Ok(Self {
            cmd_tx,
            cancel,
            child: child_slot,
        })
    }

    /// Queue one subtitle batch on the persistent worker.
    pub fn start_batch(
        &mut self,
        params: TtsParams,
        cues: Vec<TtsCue>,
        ffmpeg: FfmpegPaths,
    ) -> Result<TtsHandle, String> {
        let out_dir = tts_output_dir();
        fs::create_dir_all(&out_dir).map_err(|e| format!("无法创建输出目录：{e}"))?;
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let batch_dir = out_dir.join(format!("batch_{stamp}"));
        fs::create_dir_all(&batch_dir).map_err(|e| format!("无法创建输出目录：{e}"))?;
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        self.cmd_tx
            .send(WorkerCmd::Batch { params, cues, batch_dir, ffmpeg, cancel: cancel.clone() })
            .map_err(|_| "推理进程已退出".to_string())?;
        Ok(TtsHandle { cancel, child: self.child.clone() })
    }

    /// Ask the worker to release the loaded Spark-TTS model from memory.
    pub fn unload(&self, timeout: Duration) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.cmd_tx
            .send(WorkerCmd::Unload { reply: reply_tx })
            .map_err(|_| "推理进程已退出".to_string())?;
        reply_rx
            .recv_timeout(timeout)
            .map_err(|e| format!("等待卸载模型超时：{e}"))?
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        kill_child(&self.child);
    }
}

impl Drop for TtsEngine {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(WorkerCmd::Shutdown);
    }
}

fn log_detail(log_path: &Path) -> String {
    let detail = read_log_tail(log_path);
    if detail.is_empty() { "请查看 output/tts/spark_tts_worker.log".into() } else { detail }
}

fn request_unload(
    input: &mut ChildStdin,
    out: &mut BufReader<std::process::ChildStdout>,
    log_path: &Path,
) -> Result<(), String> {
    if writeln!(input, r#"{{"cmd":"unload"}}"#).is_err() || input.flush().is_err() {
        return Err(format!("推理进程通信失败：{}", log_detail(log_path)));
    }
    loop {
        let mut response = String::new();
        match out.read_line(&mut response) {
            Ok(0) => return Err(format!("推理进程意外退出：{}", log_detail(log_path))),
            Ok(_) => {}
            Err(e) => return Err(format!("读取卸载结果失败：{e}")),
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(response.trim()) {
            if v.get("ok").is_some() {
                return if v.get("ok").and_then(|x| x.as_bool()) == Some(true) {
                    Ok(())
                } else {
                    Err(v.get("error").and_then(|x| x.as_str()).unwrap_or("未知错误").into())
                };
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_batch(
    input: &mut ChildStdin,
    out: &mut BufReader<std::process::ChildStdout>,
    child_slot: &Arc<Mutex<Option<Child>>>,
    params: &TtsParams,
    cues: &[TtsCue],
    batch_dir: &Path,
    ffmpeg: &FfmpegPaths,
    cancel: &Arc<AtomicBool>,
    tx: &Sender<TtsEvent>,
    wake: &Context,
    log_path: &Path,
) {
    let total = cues.len();
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let _ = tx.send(TtsEvent::Started { total });
    wake.request_repaint();

    for (index, cue) in cues.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let file_name = format!("{:03}_{}.wav", index + 1, safe_name(&cue.text));
        let wav_path = batch_dir.join(file_name);
        let abs_path = if wav_path.is_absolute() {
            wav_path.clone()
        } else {
            std::env::current_dir().map(|d| d.join(&wav_path)).unwrap_or(wav_path.clone())
        };
        let req = serde_json::json!({
            "text": cue.text,
            "gender": params.gender,
            "age": params.age,
            "pitch": params.pitch,
            "speed": params.speed,
            "temperature": params.temperature,
            "top_k": params.top_k,
            "top_p": params.top_p,
            "max_new_tokens": params.max_new_tokens,
            "do_sample": params.do_sample,
            "unload_model": params.unload_model,
            "seed": params.seed,
            "path": abs_path.to_string_lossy(),
        });
        let Ok(line) = serde_json::to_string(&req) else { break };
        if writeln!(input, "{line}").is_err() || input.flush().is_err() {
            let _ = tx.send(TtsEvent::Error {
                index,
                message: format!("推理进程通信失败：{}", log_detail(log_path)),
            });
            failed += 1;
            break;
        }
        let mut value: Option<serde_json::Value> = None;
        loop {
            let mut response = String::new();
            match out.read_line(&mut response) {
                Ok(0) => {
                    let _ = tx.send(TtsEvent::Error {
                        index,
                        message: format!("推理进程意外退出：{}", log_detail(log_path)),
                    });
                    failed += 1;
                    break;
                }
                Ok(_) => {}
                Err(e) => {
                    let _ = tx.send(TtsEvent::Error { index, message: format!("读取推理结果失败：{e}") });
                    failed += 1;
                    break;
                }
            }
            // Ignore any diagnostic lines the TTS libraries may print to stdout.
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(response.trim()) {
                if v.get("ok").is_some() {
                    value = Some(v);
                    break;
                }
            }
        }
        let Some(value) = value else { break };
        if value.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            let msg = value.get("error").and_then(|v| v.as_str()).unwrap_or("未知错误");
            let _ = tx.send(TtsEvent::Error { index, message: format!("第 {} 句生成失败：{msg}", index + 1) });
            failed += 1;
            continue;
        }
        let mut asset = match probe_asset(&abs_path, &ffmpeg.ffprobe) {
            Ok(a) => a,
            Err(e) => {
                let _ = tx.send(TtsEvent::Error { index, message: format!("读取生成音频失败：{e}") });
                failed += 1;
                continue;
            }
        };
        let label = safe_name(&cue.text);
        asset.name = if label.is_empty() {
            format!("台词 {:02}", index + 1)
        } else {
            format!("台词 {:02} · {label}", index + 1)
        };
        asset.kind = MediaKind::Audio;
        asset.has_audio = true;
        let waveform = extract_waveform(&ffmpeg.ffmpeg, &asset.path, 480);
        let _ = tx.send(TtsEvent::Generated {
            index,
            total,
            cue: cue.clone(),
            asset,
            waveform: (!waveform.is_empty()).then_some(waveform),
        });
        succeeded += 1;
        wake.request_repaint();
    }
    if cancel.load(Ordering::SeqCst) {
        kill_child(child_slot);
    }
    let _ = tx.send(TtsEvent::Done {
        succeeded,
        failed,
        cancelled: cancel.load(Ordering::SeqCst),
    });
    wake.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_params_match_male_workflow() {
        let p = TtsParams::default();
        assert_eq!(p.gender, "male");
        assert_eq!(p.age, "Middle-aged");
        assert_eq!(p.pitch, "moderate");
        assert_eq!(p.speed, "very_high");
        assert!((p.temperature - 0.8).abs() < 1e-9);
        assert_eq!(p.top_k, 50);
        assert!((p.top_p - 0.95).abs() < 1e-9);
        assert_eq!(p.max_new_tokens, 1000);
        assert!(p.do_sample && p.unload_model);
        assert_eq!(p.seed, 4_294_967_295);
    }

    #[test]
    fn legacy_settings_fill_tts_defaults() {
        #[derive(Deserialize)]
        struct Old {
            #[serde(default)]
            tts: TtsParams,
        }
        let old: Old = serde_json::from_str("{}").unwrap();
        assert_eq!(old.tts.speed, "very_high");
    }
}
