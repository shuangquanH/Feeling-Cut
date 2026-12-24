# SPDX-License-Identifier: Apache-2.0
"""Bundled Spark-TTS model discovery and diagnostics."""
from __future__ import annotations

import importlib.util
import json
import os
from pathlib import Path
from typing import Any

MODEL_FOLDER_NAME = "Spark-TTS-0.5B"
SPEAKER_FOLDER_NAME = "Step-Audio-speakers"
PACKAGE_ROOT = Path(__file__).resolve().parent
BUNDLED_MODEL_DIR = PACKAGE_ROOT.parent / MODEL_FOLDER_NAME
BUNDLED_SPEAKER_DIR = PACKAGE_ROOT / "assets" / SPEAKER_FOLDER_NAME

_MODEL_FILE_GROUPS: tuple[tuple[str, ...], ...] = (
    ("config.yaml",),
    ("BiCodec/config.yaml",),
    ("BiCodec/model.safetensors",),
    ("LLM/config.json",),
    ("LLM/model.safetensors",),
    ("LLM/tokenizer.json", "LLM/tokenizer_config.json"),
    ("LLM/vocab.json", "LLM/merges.txt"),
    ("wav2vec2-large-xlsr-53/config.json",),
    ("wav2vec2-large-xlsr-53/preprocessor_config.json",),
    ("wav2vec2-large-xlsr-53/pytorch_model.bin", "wav2vec2-large-xlsr-53/model.safetensors"),
)


def find_model_dir() -> Path:
    override = os.environ.get("FEELING_CUT_TTS_MODEL", "").strip()
    if override:
        return Path(override).expanduser()
    return BUNDLED_MODEL_DIR


def missing_model_files(model_dir: Path) -> list[str]:
    missing: list[str] = []
    for alternatives in _MODEL_FILE_GROUPS:
        if not any((model_dir / relative).is_file() for relative in alternatives):
            missing.append(" 或 ".join(alternatives))
    return missing


def find_speaker_dir() -> Path:
    return BUNDLED_SPEAKER_DIR


def load_speaker_catalog() -> dict[str, str]:
    info_path = BUNDLED_SPEAKER_DIR / "speakers_info.json"
    try:
        payload = json.loads(info_path.read_text(encoding="utf-8"))
    except (OSError, ValueError, TypeError):
        return {}
    if not isinstance(payload, dict):
        return {}
    return {
        str(name): str(text or "")
        for name, text in payload.items()
        if str(name).strip()
    }


def resolve_speaker_audio(speaker_name: str) -> Path | None:
    expected_stems = {
        f"{speaker_name}_prompt.wav".casefold(),
        f"{speaker_name}_prompt.WAV".casefold(),
    }
    try:
        for entry in BUNDLED_SPEAKER_DIR.iterdir():
            if entry.is_file() and entry.name.casefold() in expected_stems:
                return entry
    except OSError:
        return None
    return None


def spark_model_status() -> dict[str, Any]:
    runtime_missing = [
        name
        for name in ("omegaconf", "soundfile", "soxr", "einx", "transformers")
        if importlib.util.find_spec(name) is None
    ]
    model_dir = find_model_dir()
    missing = missing_model_files(model_dir)
    speaker_dir = find_speaker_dir()
    speakers = load_speaker_catalog()
    speaker_audio_missing = [
        name for name in speakers if resolve_speaker_audio(name) is None
    ]
    model_ready = not missing and bool(speakers) and not speaker_audio_missing
    installed = model_ready and not runtime_missing
    if installed:
        message = "Spark-TTS 模型已就绪。"
    elif model_ready:
        message = (
            "Spark-TTS 缺少运行依赖："
            + "、".join(runtime_missing)
            + "。请安装 Python 依赖："
            + " ".join(runtime_missing)
        )
    else:
        missing_text = "、".join(missing[:5]) if missing else "speakers_info.json"
        if len(missing) > 5:
            missing_text += " 等"
        if speaker_audio_missing:
            missing_text += "；缺少说话人音频：" + "、".join(speaker_audio_missing)
        if runtime_missing:
            missing_text += "；运行依赖：" + "、".join(runtime_missing)
        message = f"Spark-TTS-0.5B 模型不完整，缺少：{missing_text}。"
    return {
        "installed": installed,
        "model_dir": str(model_dir),
        "expected_dir": str(BUNDLED_MODEL_DIR),
        "missing_files": missing,
        "runtime_missing": runtime_missing,
        "speaker_dir": str(speaker_dir),
        "speaker_count": len(speakers),
        "speaker_audio_missing": speaker_audio_missing,
        "message": message,
    }


__all__ = [
    "BUNDLED_MODEL_DIR",
    "BUNDLED_SPEAKER_DIR",
    "MODEL_FOLDER_NAME",
    "SPEAKER_FOLDER_NAME",
    "find_model_dir",
    "find_speaker_dir",
    "load_speaker_catalog",
    "missing_model_files",
    "resolve_speaker_audio",
    "spark_model_status",
]
