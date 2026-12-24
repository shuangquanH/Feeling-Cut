@echo off
chcp 65001 >nul
setlocal
set "TARGET=%~dp0runtime\Spark-TTS-0.5B"
echo ============================================================
echo   Feeling Cut - 下载 Spark-TTS-0.5B 内置模型
echo   目标目录：%TARGET%
echo ============================================================
echo.
echo 请选择下载源：
echo   [1] ModelScope 官方（国内推荐）
echo   [2] hf-mirror 镜像（国内）
echo   [3] Hugging Face 官方（国外）
echo   [4] 退出
echo.
set /p CHOICE=请输入序号并回车：
if "%CHOICE%"=="1" goto MODELSCOPE
if "%CHOICE%"=="2" goto HF_MIRROR
if "%CHOICE%"=="3" goto HF
goto END

:MODELSCOPE
echo.
echo 使用 ModelScope 下载...
python -c "import modelscope" 2>nul
if errorlevel 1 python -m pip install modelscope -i https://pypi.tuna.tsinghua.edu.cn/simple
python -c "from modelscope import snapshot_download; snapshot_download('SparkAudio/Spark-TTS-0.5B', local_dir=r'%TARGET%')"
goto CHECK

:HF_MIRROR
echo.
echo 使用 hf-mirror 镜像下载...
set "HF_ENDPOINT=https://hf-mirror.com"
goto HF_DOWNLOAD

:HF
echo.
echo 使用 Hugging Face 官方下载...
set "HF_ENDPOINT="

:HF_DOWNLOAD
python -c "import huggingface_hub" 2>nul
if errorlevel 1 python -m pip install "huggingface_hub[cli]" -i https://pypi.tuna.tsinghua.edu.cn/simple
python -c "from huggingface_hub import snapshot_download; snapshot_download('SparkAudio/Spark-TTS-0.5B', local_dir=r'%TARGET%')"
goto CHECK

:CHECK
echo.
if exist "%TARGET%\config.yaml" (
  echo 模型下载完成：%TARGET%
  echo 请启动 Feeling Cut，在「台词配音 · Spark-TTS」中点击「一键生成台词音频」。
) else (
  echo [错误] 模型文件不完整，请检查网络后重试，或手动下载后放入：%TARGET%
)
pause

:END
endlocal
