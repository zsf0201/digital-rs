; Digital RS — per-user Windows installer (NSIS 3.x, Unicode).
;
; All paths default to locations relative to this script so the file can be
; compiled standalone; scripts/package.ps1 overrides them with /D defines:
;   APP_VERSION, APP_VERSION_4, STAGE_DIR, OUT_FILE, ICON_FILE,
;   ESTIMATED_SIZE_KB, HAVE_LIB, HAVE_EXAMPLES, HAVE_DOCU.
;
; No administrator rights are required: everything is installed under
; %LOCALAPPDATA%\Programs\Digital-RS and registered under HKCU only.

Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

!ifndef APP_VERSION
  !define APP_VERSION "0.1.0"
!endif
!ifndef APP_VERSION_4
  !define APP_VERSION_4 "0.1.0.0"
!endif
!ifndef STAGE_DIR
  !define STAGE_DIR "${__FILEDIR__}\..\dist\stage"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "${__FILEDIR__}\..\dist\Digital-RS-${APP_VERSION}-setup.exe"
!endif
!ifndef ICON_FILE
  !define ICON_FILE "${__FILEDIR__}\assets\digital-rs.ico"
!endif
!ifndef ESTIMATED_SIZE_KB
  !define ESTIMATED_SIZE_KB 80000
!endif

!define APP_NAME "Digital RS"
!define APP_PUBLISHER "zsf0201"
!define APP_EXE "digital-rs.exe"
!define APP_ID "DigitalRS"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Digital-RS"
!define ASSOC_PROGID "DigitalRS.dig"
!define ASSOC_FSM_PROGID "DigitalRS.fsm"
!define ASSOC_TRU_PROGID "DigitalRS.tru"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Digital-RS"
InstallDirRegKey HKCU "${UNINST_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Icon "${ICON_FILE}"
UninstallIcon "${ICON_FILE}"

VIProductVersion "${APP_VERSION_4}"
VIFileVersion "${APP_VERSION_4}"
VIAddVersionKey /LANG=1033 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=1033 "FileDescription" "${APP_NAME} Setup"
VIAddVersionKey /LANG=1033 "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "GPL-3.0-or-later; based on Digital by Helmut Neemann"
VIAddVersionKey /LANG=1033 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "OriginalFilename" "Digital-RS-${APP_VERSION}-setup.exe"

!define MUI_ABORTWARNING
!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "运行 ${APP_NAME}"
!define MUI_FINISHPAGE_SHOWREADME "$INSTDIR\README.txt"
!define MUI_FINISHPAGE_SHOWREADME_TEXT "查看使用说明"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Section "Digital RS（必需）" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "${STAGE_DIR}\${APP_EXE}"
  File "${STAGE_DIR}\LICENSE"
  File "${STAGE_DIR}\NOTICE"
  File "${STAGE_DIR}\README.txt"
!ifdef HAVE_LIB
  SetOutPath "$INSTDIR\lib"
  File /r "${STAGE_DIR}\lib\*.*"
!endif
!ifdef HAVE_EXAMPLES
  SetOutPath "$INSTDIR\examples"
  File /r "${STAGE_DIR}\examples\*.*"
!endif
!ifdef HAVE_DOCU
  SetOutPath "$INSTDIR\docu"
  File /r "${STAGE_DIR}\docu\*.*"
!endif
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\卸载 ${APP_NAME}.lnk" "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" ${ESTIMATED_SIZE_KB}
SectionEnd

Section "桌面快捷方式" SecDesktop
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
SectionEnd

Section /o "关联 .dig / .fsm / .tru 文件（当前用户）" SecAssoc
  WriteRegStr HKCU "Software\Classes\.dig" "" "${ASSOC_PROGID}"
  WriteRegStr HKCU "Software\Classes\${ASSOC_PROGID}" "" "Digital RS 电路"
  WriteRegStr HKCU "Software\Classes\${ASSOC_PROGID}\DefaultIcon" "" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "Software\Classes\${ASSOC_PROGID}\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  WriteRegStr HKCU "Software\Classes\.fsm" "" "${ASSOC_FSM_PROGID}"
  WriteRegStr HKCU "Software\Classes\${ASSOC_FSM_PROGID}" "" "Digital RS 状态机"
  WriteRegStr HKCU "Software\Classes\${ASSOC_FSM_PROGID}\DefaultIcon" "" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "Software\Classes\${ASSOC_FSM_PROGID}\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  WriteRegStr HKCU "Software\Classes\.tru" "" "${ASSOC_TRU_PROGID}"
  WriteRegStr HKCU "Software\Classes\${ASSOC_TRU_PROGID}" "" "Digital RS 真值表"
  WriteRegStr HKCU "Software\Classes\${ASSOC_TRU_PROGID}\DefaultIcon" "" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "Software\Classes\${ASSOC_TRU_PROGID}\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

Section "Uninstall"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  RMDir /r "$SMPROGRAMS\${APP_NAME}"
  ; Only remove the .dig association if it still points at this installer's ProgID.
  ReadRegStr $0 HKCU "Software\Classes\.dig" ""
  ${If} $0 == "${ASSOC_PROGID}"
    DeleteRegKey HKCU "Software\Classes\.dig"
  ${EndIf}
  DeleteRegKey HKCU "Software\Classes\${ASSOC_PROGID}"
  ReadRegStr $0 HKCU "Software\Classes\.fsm" ""
  ${If} $0 == "${ASSOC_FSM_PROGID}"
    DeleteRegKey HKCU "Software\Classes\.fsm"
  ${EndIf}
  DeleteRegKey HKCU "Software\Classes\${ASSOC_FSM_PROGID}"
  ReadRegStr $0 HKCU "Software\Classes\.tru" ""
  ${If} $0 == "${ASSOC_TRU_PROGID}"
    DeleteRegKey HKCU "Software\Classes\.tru"
  ${EndIf}
  DeleteRegKey HKCU "Software\Classes\${ASSOC_TRU_PROGID}"
  RMDir /r "$INSTDIR"
  DeleteRegKey HKCU "${UNINST_KEY}"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
