; Inkreel for Windows: installer and uninstaller (NSIS 3).
; Built by build.sh:  makensis -DVERSION=1.3.0 -DSTAGE=<folder with the app> -DOUT=<setup.exe> inkreel.nsi
;
; - Installs for the current user only, so it never asks for administrator rights.
; - Installing over an older version replaces the program and keeps everything else.
; - The uninstaller removes the files this installer put there and nothing more. Profiles,
;   Libraries, downloads and settings live in %APPDATA% and are left alone, as are the reader's
;   own books wherever they are.
; - Silent: setup.exe /S   and   uninstall.exe /S

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user
ManifestDPIAware true

!define APP "Inkreel"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Inkreel"
!define WEBVIEW2_CLIENT "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "${APP} ${VERSION}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Inkreel"
InstallDirRegKey HKCU "${UNINST_KEY}" "InstallLocation"
Icon "${ICON}"
UninstallIcon "${ICON}"
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileDescription" "${APP} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Apache-2.0"

Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

; What the program consists of. Used before installing (to clear out an older version, whose
; file names may differ) and by the uninstaller. Never a blanket delete of the folder.
!macro RemoveProgramFiles
  Delete "$INSTDIR\inkreel.exe"
  Delete "$INSTDIR\inkreel-novel.exe"
  Delete "$INSTDIR\inkreel.ico"
  Delete "$INSTDIR\*.dll"
  Delete "$INSTDIR\Suwayomi-Server-*.jar"
  RMDir /r "$INSTDIR\runtime"
  RMDir /r "$INSTDIR\licenses"
!macroend

Section "Inkreel"
  ; A running Inkreel keeps its files locked. Ask for it to be closed rather than half-update.
  IfFileExists "$INSTDIR\inkreel.exe" 0 fresh
  retry:
    ClearErrors
    Delete "$INSTDIR\inkreel.exe"
    IfErrors 0 fresh
    IfSilent 0 +3
      SetErrorLevel 3
      Abort "Inkreel is running. Close it and run the installer again."
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Inkreel is running. Close it, then press Retry." IDRETRY retry
    Abort "Inkreel was still running."
  fresh:
  !insertmacro RemoveProgramFiles

  SetOutPath "$INSTDIR"
  File /r "${STAGE}\*"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$SMPROGRAMS\Inkreel.lnk" "$INSTDIR\inkreel.exe" "" "$INSTDIR\inkreel.ico"

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Inkreel"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "https://github.com/crqzyexprees/inkreel"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\inkreel.ico"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" ${SIZE_KB}

  ; EPUB novels use the WebView2 runtime. Windows 11 has it; some Windows 10 machines don't.
  IfSilent done
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT}" "pv"
  StrCmp $0 "" 0 done
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT}" "pv"
  StrCmp $0 "" 0 done
  ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT}" "pv"
  StrCmp $0 "" 0 done
  MessageBox MB_YESNO|MB_ICONINFORMATION "Inkreel is installed.$\n$\nTo read EPUB novels it needs Microsoft's WebView2 runtime, which this computer doesn't have. Open Microsoft's download page now? (Everything else works without it.)" IDNO done
  ExecShell "open" "https://developer.microsoft.com/microsoft-edge/webview2/"
  done:
SectionEnd

Section "Uninstall"
  ClearErrors
  Delete "$INSTDIR\inkreel.exe"
  IfErrors 0 +3
    SetErrorLevel 3
    Abort "Inkreel is running. Close it and uninstall again."
  !insertmacro RemoveProgramFiles
  Delete "$INSTDIR\uninstall.exe"
  ; Only if empty: anything else in the folder isn't ours to remove.
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Inkreel.lnk"
  DeleteRegKey HKCU "${UNINST_KEY}"
SectionEnd
