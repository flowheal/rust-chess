Unicode true
Name "Rust Chess"
OutFile "..\dist\rust-chess-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Rust Chess"
RequestExecutionLevel user

Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Section "Install"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "..\dist\rust-chess.exe"
  CreateDirectory "$INSTDIR\licenses"
  SetOutPath "$INSTDIR\licenses"
  File "..\assets\NotoSansJP-OFL.txt"

  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateDirectory "$SMPROGRAMS\Rust Chess"
  CreateShortcut "$SMPROGRAMS\Rust Chess\Rust Chess.lnk" "$INSTDIR\rust-chess.exe"
  CreateShortcut "$SMPROGRAMS\Rust Chess\Uninstall Rust Chess.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortcut "$DESKTOP\Rust Chess.lnk" "$INSTDIR\rust-chess.exe"

  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rust Chess" "DisplayName" "Rust Chess"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rust Chess" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rust Chess" "InstallLocation" "$INSTDIR"
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$DESKTOP\Rust Chess.lnk"
  Delete "$SMPROGRAMS\Rust Chess\Rust Chess.lnk"
  Delete "$SMPROGRAMS\Rust Chess\Uninstall Rust Chess.lnk"
  RMDir "$SMPROGRAMS\Rust Chess"
  Delete "$INSTDIR\licenses\NotoSansJP-OFL.txt"
  RMDir "$INSTDIR\licenses"
  Delete "$INSTDIR\rust-chess.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rust Chess"
SectionEnd
