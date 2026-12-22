; G-Master Windows installer (NSIS 3, per-user, no admin).
;
; Built by scripts/package-desktop.sh:
;   makensis -DVERSION=... -DSOURCE_DIR=... -DOUT_FILE=... installer.nsi
;
; Design notes
; - Per-user install under %LOCALAPPDATA%: no UAC, no admin rights needed.
; - WebView2 is the only runtime prerequisite; it is detected and, when
;   missing, installed from the bundled Microsoft bootstrapper (quiet).
; - Autostart uses a per-user scheduled task named "G-Master Desktop", the
;   same name the app itself toggles at runtime.
; - The installer is deliberately plain: no services, no drivers, no registry
;   keys outside HKCU.

Unicode true
SetCompressor /SOLID lzma
SetCompressorDictSize 64
RequestExecutionLevel user
ManifestDPIAware true

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef VI_VERSION
  !define VI_VERSION "0.1.0.0"
!endif
!ifndef SOURCE_DIR
  !error "SOURCE_DIR is required"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "G-Master-Setup.exe"
!endif

!define APP_NAME "G-Master"
!define APP_ID "cc.teacross.gmaster"
!define APP_PUBLISHER "cross"
!define APP_URL "https://github.com/arthurfrisk01-bit/G-Master"
!define APP_EXE "g-master.exe"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"
!define AUTOSTART_TASK "G-Master Desktop"

Name "${APP_NAME} ${VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\${APP_NAME}"
InstallDirRegKey HKCU "Software\${APP_ID}" "InstallDir"
BrandingText "${APP_NAME} ${VERSION}"

VIProductVersion "${VI_VERSION}"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "FileDescription" "${APP_NAME} 安装程序"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-or-later"

!define MUI_ABORTWARNING
!define MUI_ICON "${NSISDIR}\Contrib\Graphics\Icons\modern-install.ico"
!define MUI_UNICON "${NSISDIR}\Contrib\Graphics\Icons\modern-uninstall.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\bin\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "启动 G-Master"
!define MUI_WELCOMEPAGE_TITLE "安装 ${APP_NAME}"
!define MUI_WELCOMEPAGE_TEXT "G-Master 是显示面板的桌面工作台：实时预览、系统指标与一键推流。$\r$\n$\r$\n本安装为当前用户安装，不需要管理员权限。$\r$\n$\r$\n点击「下一步」继续。"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

; ---------------------------------------------------------------- helpers
; Only check the selected installation. Never kill unrelated processes by name.
!macro CheckRunning
  ${Do}
    ClearErrors
    FileOpen $0 "$INSTDIR\bin\${APP_EXE}" a
    ${IfNot} ${Errors}
      FileClose $0
      ${ExitDo}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "请退出 G-Master 后重试。" /SD IDCANCEL IDRETRY +2
    Abort
  ${Loop}
!macroend

; WebView2 Evergreen runtime: per-machine or per-user install.
Function EnsureWebView2
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${EndIf}
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${EndIf}
  ${If} $0 != ""
    DetailPrint "WebView2 已安装（$0）"
    Return
  ${EndIf}

  !if /FileExists "${SOURCE_DIR}\redist\MicrosoftEdgeWebview2Setup.exe"
    DetailPrint "未检测到 WebView2，正在静默安装运行时…"
    InitPluginsDir
    File /oname=$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe "${SOURCE_DIR}\redist\MicrosoftEdgeWebview2Setup.exe"
    ExecWait '"$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" /silent /install' $1
    ${If} $1 != 0
      MessageBox MB_ICONEXCLAMATION|MB_OK "WebView2 运行时安装返回代码 $1。G-Master 仍会安装，但首次启动可能需要手动安装 WebView2。"
    ${EndIf}
  !else
    ; Offline build without the bootstrapper: install anyway and tell the user.
    DetailPrint "随包未提供 WebView2 安装器，跳过自动安装"
    MessageBox MB_ICONEXCLAMATION|MB_OK "未检测到 WebView2，且安装包未携带运行时安装器。请从微软官网安装 WebView2 Evergreen Runtime 后再启动 G-Master。"
  !endif
FunctionEnd

; ---------------------------------------------------------------- sections
Section "核心程序（必需）" SEC_CORE
  SectionIn RO
  IfFileExists "$INSTDIR\bin\${APP_EXE}" 0 check_done
  !insertmacro CheckRunning
  check_done:
  SetOutPath "$INSTDIR\bin"
  File "${SOURCE_DIR}\bin\${APP_EXE}"
  File "${SOURCE_DIR}\bin\cooler.exe"
  !if /FileExists "${SOURCE_DIR}\bin\WebView2Loader.dll"
    File "${SOURCE_DIR}\bin\WebView2Loader.dll"
  !endif
  SetOutPath "$INSTDIR"
  File "${SOURCE_DIR}\LICENSE"
  File "${SOURCE_DIR}\LICENSE-ADDITIONAL-TERMS.md"
  File "${SOURCE_DIR}\NOTICE"
  File "${SOURCE_DIR}\TRADEMARK.md"
  File "${SOURCE_DIR}\README.md"
  File "${SOURCE_DIR}\CHANGELOG.md"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  Call EnsureWebView2

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\bin\${APP_EXE}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\卸载 ${APP_NAME}.lnk" "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "Software\${APP_ID}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\${APP_ID}" "Version" "${VERSION}"

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "${APP_URL}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\bin\${APP_EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Section "驱动插件" SEC_PLUGINS
  SetOutPath "$INSTDIR\plugins"
  File /r "${SOURCE_DIR}\plugins\*.*"
SectionEnd

Section "文档与协议说明" SEC_DOCS
  SetOutPath "$INSTDIR\docs"
  File /r "${SOURCE_DIR}\docs\*.*"
SectionEnd

Section "桌面快捷方式" SEC_DESKTOP
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\bin\${APP_EXE}"
SectionEnd

Section /o "开机自动启动" SEC_AUTOSTART
  nsExec::Exec 'schtasks /create /tn "${AUTOSTART_TASK}" /tr "\"$INSTDIR\bin\${APP_EXE}\" --silent" /sc onlogon /f'
  Pop $0
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_CORE} "桌面工作台与运行时（g-master.exe、cooler.exe）。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_PLUGINS} "随发行包附带的驱动 sidecar；用户插件目录可覆盖同 id 插件。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_DOCS} "使用说明、协议文档与插件制作 SOP。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_DESKTOP} "在当前用户的桌面创建快捷方式。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_AUTOSTART} "登录时静默启动 G-Master（可随时在设置里关闭）。"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; ---------------------------------------------------------------- uninstall
Section "Uninstall"
  IfFileExists "$INSTDIR\bin\${APP_EXE}" 0 check_done
  !insertmacro CheckRunning
  check_done:
  nsExec::Exec 'schtasks /delete /tn "${AUTOSTART_TASK}" /f'
  Pop $0

  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\卸载 ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  ; User plugins/config live outside $INSTDIR and are kept on purpose.
  RMDir /r "$INSTDIR\plugins"
  RMDir /r "$INSTDIR\docs"
  Delete "$INSTDIR\bin\${APP_EXE}"
  Delete "$INSTDIR\bin\WebView2Loader.dll"
  Delete "$INSTDIR\bin\cooler.exe"
  RMDir "$INSTDIR\bin"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\LICENSE-ADDITIONAL-TERMS.md"
  Delete "$INSTDIR\NOTICE"
  Delete "$INSTDIR\TRADEMARK.md"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\CHANGELOG.md"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\${APP_ID}"
SectionEnd
