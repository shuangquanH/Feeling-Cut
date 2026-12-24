# Spark-TTS 内置推理运行时

本目录与 `../Spark-TTS-0.5B` 一起随 Feeling Cut 分发，提供台词配音所需的完整推理源码、模型与说话人参考音频。

- `builtin_node.py`：Spark-TTS 推理封装与模型缓存管理。
- `model_status.py`：内置模型与运行环境检查。
- `models/`、`modules/`、`utils/`：推理模型实现。
- `assets/Step-Audio-speakers/`：说话人参考音频目录。

推理源码来自 SparkAudio/Spark-TTS，按 Apache License 2.0 使用。
