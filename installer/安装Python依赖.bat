@echo off
chcp 65001 >nul
echo ============================================================
echo   Feeling Cut - 安装台词配音所需 Python 依赖
echo ============================================================
echo.
python --version
if errorlevel 1 (
  echo [错误] 未找到 python，请先安装 Python 3.10-3.14 并勾选 "Add Python to PATH"。
  echo 国内下载：https://mirrors.huaweicloud.com/python/
  echo 官网下载：https://www.python.org/downloads/
  pause
  exit /b 1
)
echo.
echo 优先使用清华 PyPI 镜像安装依赖...
python -m pip install torch torchaudio transformers soundfile soxr einops einx omegaconf tqdm numpy safetensors packaging -i https://pypi.tuna.tsinghua.edu.cn/simple
if errorlevel 1 (
  echo.
  echo 清华镜像安装失败，改用默认 PyPI 源重试...
  python -m pip install torch torchaudio transformers soundfile soxr einops einx omegaconf tqdm numpy safetensors packaging
)
if errorlevel 1 (
  echo.
  echo [错误] 依赖安装失败，请检查网络后重试。
  pause
  exit /b 1
)
echo.
echo 依赖安装完成。请确认 ffmpeg 已加入 PATH，或在程序顶栏点击「未找到 ffmpeg · 点击指定」选择 bin 目录。
pause
