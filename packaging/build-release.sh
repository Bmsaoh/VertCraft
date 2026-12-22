#!/usr/bin/env bash
# Gera os assets da release a partir dos binários já compilados.
# Uso: packaging/build-release.sh <versao> <dir-saida> <dir-motores-windows>
# Motores Windows: pasta com ffmpeg.exe, ffprobe.exe, yt-dlp.exe e licenças.
set -euo pipefail
umask 022
VER="${1:?versao}"; OUT="${2:?dir-saida}"; ENGINES="${3:?dir-motores-windows}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LIN="$ROOT/target/release/vertcraft"
WIN="$ROOT/target/x86_64-pc-windows-gnu/release/vertcraft.exe"
mkdir -p "$OUT/.stage"
STAGE="$(mktemp -d "$OUT/.stage/build.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
mkdir -p "$OUT"

instalar_linux() { # $1 = raiz de instalação (usr/)
  local usr="$1"
  install -Dm755 "$LIN" "$usr/bin/vertcraft"
  install -Dm644 "$ROOT/packaging/vertcraft.desktop" "$usr/share/applications/vertcraft.desktop"
  for s in 16 24 32 48 64 128 256 512; do
    install -Dm644 "$ROOT/assets/icon-$s.png" "$usr/share/icons/hicolor/${s}x${s}/apps/vertcraft.png"
  done
  install -Dm644 "$ROOT/LICENSE" "$usr/share/licenses/vertcraft/LICENSE"
  install -Dm644 "$ROOT/assets/fonts/OFL.txt" "$usr/share/licenses/vertcraft/OFL-Manrope.txt"
}

# Binário puro + portátil Linux
install -m755 "$LIN" "$OUT/vertcraft-v$VER-linux-x86_64"
mkdir -p "$STAGE/portatil/VertCraft"
install -m755 "$LIN" "$STAGE/portatil/VertCraft/vertcraft"
cp "$ROOT/packaging/vertcraft.desktop" "$ROOT/assets/vertcraft.png" "$ROOT/LICENSE" "$STAGE/portatil/VertCraft/"
cat > "$STAGE/portatil/VertCraft/LEIA-ME.txt" <<EOF
VertCraft v$VER Aurora — portátil para Linux
Drop. Convert. Done.

COMO USAR
Extraia o arquivo e execute ./vertcraft dentro da pasta VertCraft.
Não precisa instalar. Para aparecer no menu de aplicativos, copie
vertcraft.desktop para ~/.local/share/applications/ e vertcraft.png
para ~/.local/share/icons/ (ajuste o caminho do Exec se necessário).

REQUISITOS
Os motores ffmpeg e yt-dlp são os do sistema. Instale pela sua distro:
  Debian/Ubuntu: sudo apt install ffmpeg yt-dlp
  Fedora:        sudo dnf install ffmpeg yt-dlp
  Arch:          sudo pacman -S ffmpeg yt-dlp
Bibliotecas gráficas do desktop (X11/Wayland, OpenGL, xkbcommon)
também são as do sistema. Conversão funciona offline; baixar por
link e atualizar o yt-dlp precisam de internet.

LICENÇA
VertCraft: MIT (arquivo LICENSE). Fonte Manrope: OFL.
Feito por Bmsao e FlawNesk.
EOF
tar -czf "$OUT/vertcraft-v$VER-linux-portatil.tar.gz" -C "$STAGE/portatil" VertCraft

# .deb
mkdir -p "$STAGE/deb/DEBIAN"
instalar_linux "$STAGE/deb/usr"
SIZE=$(du -sk "$STAGE/deb/usr" | cut -f1)
cat > "$STAGE/deb/DEBIAN/control" <<EOF
Package: vertcraft
Version: $VER
Section: video
Priority: optional
Architecture: amd64
Depends: ffmpeg, yt-dlp, libxkbcommon0, libxkbcommon-x11-0, libgl1, libegl1, libwayland-client0, libx11-6
Installed-Size: $SIZE
Maintainer: Bmsao e FlawNesk
Homepage: https://github.com/Bmsaoh/VertCraft
Description: Conversor e downloader de mídia leve em Rust
 Converta imagens, GIFs, vídeos e áudios e baixe mídia colando um
 link, tudo num app só, com a interface Aurora. Fila com progresso e
 cancelamento, efeitos, edição rápida, compressão para tamanho alvo
 e presets sociais. Usa o ffmpeg e o yt-dlp do sistema como motores.
EOF
chmod 755 "$STAGE/deb" "$STAGE/deb/DEBIAN"
dpkg-deb --build --root-owner-group "$STAGE/deb" "$OUT/vertcraft_${VER}_amd64.deb" >/dev/null

# .rpm
mkdir -p "$STAGE/rpmroot" "$STAGE/rpmtop"
instalar_linux "$STAGE/rpmroot/usr"
cat > "$STAGE/vertcraft.spec" <<EOF
Name: vertcraft
Version: $VER
Release: 1
Summary: Conversor e downloader de mídia leve em Rust
License: MIT
URL: https://github.com/Bmsaoh/VertCraft
Packager: Bmsao e FlawNesk
BuildArch: x86_64
Requires: ffmpeg, yt-dlp, libxkbcommon, libxkbcommon-x11, mesa-libGL, mesa-libEGL, wayland, libX11
%description
Converta imagens, GIFs, vídeos e áudios e baixe mídia colando um
link, tudo num app só, com a interface Aurora. Fila com progresso e
cancelamento, efeitos, edição rápida, compressão para tamanho alvo
e presets sociais. Usa o ffmpeg e o yt-dlp do sistema como motores.
%install
mkdir -p %{buildroot}/usr && cp -r $STAGE/rpmroot/usr/. %{buildroot}/usr/
%files
/usr/bin/vertcraft
/usr/share/applications/vertcraft.desktop
/usr/share/icons/hicolor/*/apps/vertcraft.png
/usr/share/licenses/vertcraft/LICENSE
/usr/share/licenses/vertcraft/OFL-Manrope.txt
EOF
rpmbuild -bb --define "_topdir $STAGE/rpmtop" --define "_build_id_links none" "$STAGE/vertcraft.spec" >/dev/null
cp "$STAGE/rpmtop/RPMS/x86_64/vertcraft-$VER-1.x86_64.rpm" "$OUT/"

# Pacote Arch
mkdir -p "$STAGE/arch"
instalar_linux "$STAGE/arch/usr"
ASIZE=$(du -sb "$STAGE/arch/usr" | cut -f1)
cat > "$STAGE/arch/.PKGINFO" <<EOF
pkgname = vertcraft
pkgbase = vertcraft
pkgver = $VER-1
pkgdesc = Conversor e downloader de mídia leve em Rust para Windows e Linux
url = https://github.com/Bmsaoh/VertCraft
builddate = $(date +%s)
packager = Bmsao e FlawNesk
size = $ASIZE
arch = x86_64
license = MIT
depend = ffmpeg
depend = yt-dlp
depend = libxkbcommon
depend = libxkbcommon-x11
depend = libglvnd
depend = wayland
depend = libx11
EOF
(cd "$STAGE/arch" && bsdtar --format mtree --options '!all,use-set,type,uid,gid,mode,time,size,md5,sha256,link' -cf .MTREE .PKGINFO usr)
bsdtar --zstd -cf "$OUT/vertcraft-$VER-1-x86_64.pkg.tar.zst" -C "$STAGE/arch" .PKGINFO .MTREE usr

# AppImage (embute libxkbcommon/libxkbcommon-x11; resto é do sistema)
APP="$STAGE/appdir"
instalar_linux "$APP/usr"
mkdir -p "$APP/usr/lib"
for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0; do
  cp -L "/usr/lib/x86_64-linux-gnu/$lib" "$APP/usr/lib/$lib"
done
cp "$ROOT/packaging/vertcraft.desktop" "$APP/vertcraft.desktop"
cp "$ROOT/assets/vertcraft.png" "$APP/vertcraft.png"
cat > "$APP/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export LD_LIBRARY_PATH="$HERE/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$HERE/usr/bin/vertcraft" "$@"
EOF
chmod +x "$APP/AppRun"
chmod -R a+rX "$APP"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "${APPIMAGETOOL:-appimagetool}" "$APP" "$OUT/vertcraft-v$VER-x86_64.AppImage" >/dev/null 2>&1 || \
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "${APPIMAGETOOL:-appimagetool}" "$APP" "$OUT/vertcraft-v$VER-x86_64.AppImage" >/dev/null
chmod +x "$OUT/vertcraft-v$VER-x86_64.AppImage"

# Windows portátil + instalador
mkdir -p "$STAGE/win/VertCraft"
cp "$WIN" "$STAGE/win/VertCraft/vertcraft.exe"
cp "$ENGINES"/ffmpeg.exe "$ENGINES"/ffprobe.exe "$ENGINES"/yt-dlp.exe \
   "$ENGINES"/LICENSE-ffmpeg.txt "$ENGINES"/README-ffmpeg.txt "$ENGINES"/LICENSE-yt-dlp.txt \
   "$STAGE/win/VertCraft/"
cp "$ROOT/LICENSE" "$STAGE/win/VertCraft/LICENSE-VertCraft.txt"
cp "$ROOT/assets/fonts/OFL.txt" "$STAGE/win/VertCraft/OFL-Manrope.txt"
cat > "$STAGE/win/VertCraft/LEIA-ME.txt" <<EOF
VertCraft v$VER Aurora — pacote portátil para Windows
Drop. Convert. Done.

COMO USAR
1. Extraia o zip inteiro numa pasta gravável (por exemplo, na Área de
   Trabalho ou em Documentos). Não rode de dentro do zip.
2. Abra o vertcraft.exe. Não precisa instalar nada: os motores de
   conversão (ffmpeg/ffprobe) e de download (yt-dlp) já vêm embutidos
   nesta pasta, como executáveis separados.
3. Mantenha os arquivos juntos na mesma pasta.

Se o Windows SmartScreen avisar que o aplicativo não é reconhecido,
clique em "Mais informações" e depois em "Executar assim mesmo". Isso
acontece porque o executável ainda não é assinado digitalmente.

ATUALIZAR O YT-DLP
O botão "Atualizar yt-dlp" (Configurações) atualiza uma cópia na
pasta do usuário (%LOCALAPPDATA%\\VertCraft), nunca nesta pasta.

REQUISITOS
Windows 10 ou 11 de 64 bits. Conversão funciona offline; baixar por
link e atualizar o yt-dlp precisam de internet.

LICENÇAS
- VertCraft: MIT (LICENSE-VertCraft.txt). Fonte Manrope: OFL.
- ffmpeg: build GPLv3 do Gyan, executável separado (LICENSE-ffmpeg.txt).
- yt-dlp: Unlicense. Origens e versões em MOTORES.txt.
Feito por Bmsao e FlawNesk.
EOF
{
  echo "VertCraft v$VER Aurora — motores embutidos (pacote Windows x86_64)"
  echo "===================================================================="
  echo
  echo "Os motores rodam como executáveis separados, ao lado do vertcraft.exe."
  echo "Nenhum deles foi modificado."
  echo
  echo "ffmpeg / ffprobe: 9.1, build \"release essentials\" do Gyan (GPLv3),"
  echo "origem https://www.gyan.dev/ffmpeg/builds/ — licença em"
  echo "LICENSE-ffmpeg.txt, detalhes em README-ffmpeg.txt."
  echo "yt-dlp: 2026.12.12, origem"
  echo "https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12 (Unlicense)."
  echo "A atualização pelo app grava numa cópia na pasta do usuário"
  echo "(%LOCALAPPDATA%\\VertCraft), sem tocar nesta pasta."
  echo
  echo "SHA-256 dos executáveis deste pacote"
  echo "------------------------------------"
  (cd "$STAGE/win/VertCraft" && sha256sum vertcraft.exe ffmpeg.exe ffprobe.exe yt-dlp.exe)
} > "$STAGE/win/VertCraft/MOTORES.txt"
(cd "$STAGE/win" && zip -qr "$OUT/vertcraft-v$VER-windows-portatil.zip" VertCraft)
# O .nsi referencia ..\assets\vertcraft.ico a partir da pasta dele.
cp "$ROOT/packaging/vertcraft.nsi" "$STAGE/win/"
mkdir -p "$STAGE/assets"
cp "$ROOT/assets/vertcraft.ico" "$STAGE/assets/"
(cd "$STAGE/win" && makensis -V2 vertcraft.nsi >/dev/null)
cp "$STAGE/win/vertcraft-v$VER-windows-instalador.exe" "$OUT/"

(cd "$OUT" && sha256sum vertcraft-v$VER-windows-instalador.exe \
  vertcraft-v$VER-windows-portatil.zip vertcraft-v$VER-x86_64.AppImage \
  vertcraft-v$VER-linux-portatil.tar.gz vertcraft_${VER}_amd64.deb \
  vertcraft-$VER-1.x86_64.rpm vertcraft-$VER-1-x86_64.pkg.tar.zst \
  vertcraft-v$VER-linux-x86_64 > SHA256SUMS.txt)
ls -lh "$OUT"
