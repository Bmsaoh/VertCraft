; Instalador do VertCraft para Windows (NSIS).
; Gera vertcraft-v<VERSION>-windows-instalador.exe a partir da pasta do pacote
; portátil (VertCraft\) montada ao lado deste script na etapa de release.
; Sem assinatura digital: o SmartScreen vai avisar na primeira execução.
Unicode True
!ifndef VERSION
  !define VERSION "0.4.3"
!endif
!include "MUI2.nsh"

Name "VertCraft"
OutFile "vertcraft-v${VERSION}-windows-instalador.exe"
InstallDir "$LOCALAPPDATA\Programs\VertCraft"
InstallDirRegKey HKCU "Software\VertCraft" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "VertCraft"
VIAddVersionKey "FileDescription" "Conversor e downloader de mídia"
VIAddVersionKey "CompanyName" "Bmsao e FlawNesk"
VIAddVersionKey "LegalCopyright" "Bmsao e FlawNesk"
VIAddVersionKey "FileVersion" "${VERSION}"

!define MUI_ICON "..\assets\vertcraft.ico"
!define MUI_UNICON "..\assets\vertcraft.ico"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "PortugueseBR"

Section "VertCraft" SecMain
  SetOutPath "$INSTDIR"
  File "VertCraft\vertcraft.exe"
  File "VertCraft\vertcraft-cli.exe"
  File "VertCraft\vertcraft-mcp.exe"
  File "VertCraft\AGENTS.md"
  File "VertCraft\ffmpeg.exe"
  File "VertCraft\ffprobe.exe"
  File "VertCraft\yt-dlp.exe"
  File "VertCraft\LEIA-ME.txt"
  File "VertCraft\MOTORES.txt"
  File "VertCraft\LICENSE-VertCraft.txt"
  File "VertCraft\LICENSE-ffmpeg.txt"
  File "VertCraft\README-ffmpeg.txt"
  File "VertCraft\LICENSE-yt-dlp.txt"
  File "VertCraft\OFL-Manrope.txt"
  WriteUninstaller "$INSTDIR\Desinstalar.exe"
  WriteRegStr HKCU "Software\VertCraft" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VertCraft" \
    "DisplayName" "VertCraft"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VertCraft" \
    "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VertCraft" \
    "Publisher" "Bmsao e FlawNesk"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VertCraft" \
    "DisplayIcon" "$INSTDIR\vertcraft.exe,0"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VertCraft" \
    "UninstallString" "$\"$INSTDIR\Desinstalar.exe$\""
  CreateDirectory "$SMPROGRAMS\VertCraft"
  CreateShortcut "$SMPROGRAMS\VertCraft\VertCraft.lnk" "$INSTDIR\vertcraft.exe" "" "$INSTDIR\vertcraft.exe" 0
  CreateShortcut "$SMPROGRAMS\VertCraft\Desinstalar.lnk" "$INSTDIR\Desinstalar.exe"
  CreateShortcut "$DESKTOP\VertCraft.lnk" "$INSTDIR\vertcraft.exe" "" "$INSTDIR\vertcraft.exe" 0
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\VertCraft\VertCraft.lnk"
  Delete "$SMPROGRAMS\VertCraft\Desinstalar.lnk"
  RMDir "$SMPROGRAMS\VertCraft"
  Delete "$DESKTOP\VertCraft.lnk"
  Delete "$INSTDIR\vertcraft.exe"
  Delete "$INSTDIR\vertcraft-cli.exe"
  Delete "$INSTDIR\vertcraft-mcp.exe"
  Delete "$INSTDIR\AGENTS.md"
  Delete "$INSTDIR\ffmpeg.exe"
  Delete "$INSTDIR\ffprobe.exe"
  Delete "$INSTDIR\yt-dlp.exe"
  Delete "$INSTDIR\LEIA-ME.txt"
  Delete "$INSTDIR\MOTORES.txt"
  Delete "$INSTDIR\LICENSE-VertCraft.txt"
  Delete "$INSTDIR\LICENSE-ffmpeg.txt"
  Delete "$INSTDIR\README-ffmpeg.txt"
  Delete "$INSTDIR\LICENSE-yt-dlp.txt"
  Delete "$INSTDIR\OFL-Manrope.txt"
  Delete "$INSTDIR\Desinstalar.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VertCraft"
  DeleteRegKey HKCU "Software\VertCraft"
SectionEnd
