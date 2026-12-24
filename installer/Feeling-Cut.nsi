Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

Name "Feeling Cut 1.0.0"
OutFile "..\output\Feeling-Cut-Setup-1.0.0.exe"
InstallDir "$LOCALAPPDATA\Programs\Feeling Cut"
InstallDirRegKey HKCU "Software\FeelingCut" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "Feeling Cut 1.0.0"

!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\feeling-cut.exe"
!define MUI_FINISHPAGE_SHOWREADME "$INSTDIR\安装教程.md"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"

Section "主程序（必选）" SEC_CORE
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "..\target\release\feeling-cut.exe"
  File "..\output\docs\安装教程.md"
  File "安装Python依赖.bat"
  File "下载内置模型.bat"
  WriteUninstaller "$INSTDIR\uninst.exe"
  WriteRegStr HKCU "Software\FeelingCut" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FeelingCut" "DisplayName" "Feeling Cut 1.0.0"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FeelingCut" "UninstallString" '"$INSTDIR\uninst.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FeelingCut" "DisplayVersion" "1.0.0"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FeelingCut" "Publisher" "Feeling Cut"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FeelingCut" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FeelingCut" "NoRepair" 1
SectionEnd

Section "Spark-TTS 内置模型与运行时（约 3.7 GB）" SEC_TTS
  SetOutPath "$INSTDIR"
  ${If} ${FileExists} "$EXEDIR\runtime\Spark-TTS-0.5B\config.yaml"
    CopyFiles /SILENT "$EXEDIR\runtime\*.*" "$INSTDIR\runtime"
  ${Else}
    CreateDirectory "$INSTDIR\runtime"
    MessageBox MB_OK|MB_ICONINFORMATION "安装包同目录未发现完整的内置模型。$\r$\n$\r$\n安装完成后请双击 $INSTDIR\下载内置模型.bat 选择国内或国外源下载 Spark-TTS-0.5B（约 3.7 GB），或按安装教程手动放入 $INSTDIR\runtime\Spark-TTS-0.5B。"
  ${EndIf}
SectionEnd

Section "创建快捷方式" SEC_SHORTCUT
  SetOutPath "$INSTDIR"
  CreateShortCut "$SMPROGRAMS\Feeling Cut.lnk" "$INSTDIR\feeling-cut.exe"
  CreateShortCut "$DESKTOP\Feeling Cut.lnk" "$INSTDIR\feeling-cut.exe"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\uninst.exe"
  Delete "$INSTDIR\feeling-cut.exe"
  Delete "$INSTDIR\安装教程.md"
  Delete "$INSTDIR\安装Python依赖.bat"
  Delete "$INSTDIR\下载内置模型.bat"
  RMDir /r "$INSTDIR\runtime"
  Delete "$SMPROGRAMS\Feeling Cut.lnk"
  Delete "$DESKTOP\Feeling Cut.lnk"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FeelingCut"
  DeleteRegKey HKCU "Software\FeelingCut"
SectionEnd
