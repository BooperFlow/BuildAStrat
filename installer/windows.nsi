; Установщик BuildAStrat для Windows (NSIS).
; Сборка: makensis -DVERSION=0.6.0 -DSRC=dist installer/windows.nsi
; Ставится для текущего пользователя (без прав администратора) — так
; автообновление игры может заменять файлы. Сохранения — в папке игры\saves.

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef SRC
  !define SRC "..\dist"
!endif

!define APP "BuildAStrat"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"

Name "${APP} ${VERSION}"
OutFile "${SRC}\BuildAStrat-Setup-x86_64.exe"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "Software\${APP}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "${APP} ${VERSION}"

!define MUI_ICON "..\assets\icon\buildastrat.ico"
!define MUI_UNICON "..\assets\icon\buildastrat.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\BuildAStrat.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Запустить BuildAStrat"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=${LANG_RUSSIAN} "ProductName" "${APP}"
VIAddVersionKey /LANG=${LANG_RUSSIAN} "FileDescription" "Установщик ${APP}"
VIAddVersionKey /LANG=${LANG_RUSSIAN} "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_RUSSIAN} "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_RUSSIAN} "LegalCopyright" "MIT, BooperFlow"

Section "Игра (обязательно)" SecGame
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "/oname=BuildAStrat.exe" "${SRC}\buildastrat-windows-x86_64.exe"
  File "/oname=buildastrat-server.exe" "${SRC}\buildastrat-server-windows-x86_64.exe"
  File "/oname=buildastrat.ico" "..\assets\icon\buildastrat.ico"
  CreateDirectory "$INSTDIR\saves"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${APP}"
  CreateShortcut "$SMPROGRAMS\${APP}\${APP}.lnk" "$INSTDIR\BuildAStrat.exe" "" "$INSTDIR\buildastrat.ico"
  CreateShortcut "$SMPROGRAMS\${APP}\Папка сохранений.lnk" "$INSTDIR\saves"
  CreateShortcut "$SMPROGRAMS\${APP}\Удалить ${APP}.lnk" "$INSTDIR\Uninstall.exe"

  WriteRegStr HKCU "Software\${APP}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\buildastrat.ico"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "BooperFlow"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "https://github.com/BooperFlow/BuildAStrat"
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Section "Ярлык на рабочем столе" SecDesktop
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\BuildAStrat.exe" "" "$INSTDIR\buildastrat.ico"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecGame} "Игра, выделенный сервер и папка для сохранений."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Ярлык BuildAStrat на рабочем столе."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  Delete "$INSTDIR\BuildAStrat.exe"
  Delete "$INSTDIR\BuildAStrat.old"
  Delete "$INSTDIR\BuildAStrat.update"
  Delete "$INSTDIR\buildastrat-server.exe"
  Delete "$INSTDIR\buildastrat.ico"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$DESKTOP\${APP}.lnk"
  RMDir /r "$SMPROGRAMS\${APP}"
  ; миры игрока по умолчанию сохраняем
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Удалить и сохранённые миры (папка saves)?" IDNO keep_saves
    RMDir /r "$INSTDIR\saves"
  keep_saves:
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\${APP}"
SectionEnd
