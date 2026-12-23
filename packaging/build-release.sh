#!/usr/bin/env bash
# Gera os assets da release a partir dos binários já compilados.
# Uso: packaging/build-release.sh <versao> <dir-saida> <dir-motores-windows>
# Antes: cargo build --release --locked --workspace, no Linux e com
# --target x86_64-pc-windows-gnu para o Windows.
# Motores Windows: pasta com ffmpeg.exe, ffprobe.exe, yt-dlp.exe e licenças.
set -euo pipefail
umask 022
VER="${1:?versao}"; OUT="${2:?dir-saida}"; ENGINES="${3:?dir-motores-windows}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LIN="$ROOT/target/release/vertcraft"
LINCLI="$ROOT/target/release/vertcraft-cli"
LINMCP="$ROOT/target/release/vertcraft-mcp"
WIN="$ROOT/target/x86_64-pc-windows-gnu/release/vertcraft.exe"
mkdir -p "$OUT/.stage"
STAGE="$(mktemp -d "$OUT/.stage/build.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
mkdir -p "$OUT"

instalar_linux() { # $1 = raiz de instalação (usr/)
  local usr="$1"
  install -Dm755 "$LIN" "$usr/bin/vertcraft"
  install -Dm755 "$LINCLI" "$usr/bin/vertcraft-cli"
  install -Dm755 "$LINMCP" "$usr/bin/vertcraft-mcp"
  install -Dm644 "$ROOT/docs/automacao/AGENTS.md" "$usr/share/doc/vertcraft/AGENTS.md"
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
install -m755 "$LINCLI" "$STAGE/portatil/VertCraft/vertcraft-cli"
install -m755 "$LINMCP" "$STAGE/portatil/VertCraft/vertcraft-mcp"
cp "$ROOT/docs/automacao/AGENTS.md" "$STAGE/portatil/VertCraft/AGENTS.md"
cp "$ROOT/assets/vertcraft.png" "$ROOT/LICENSE" "$STAGE/portatil/VertCraft/"
install -m755 "$ROOT/packaging/criar-atalho.sh" "$STAGE/portatil/VertCraft/criar-atalho.sh"
cat > "$STAGE/portatil/VertCraft/LEIA-ME.txt" <<EOF
VertCraft v$VER Aurora — portátil para Linux
Drop. Convert. Done.

COMO USAR
Extraia o arquivo e execute ./vertcraft dentro da pasta VertCraft.
Não precisa instalar. Para aparecer no menu de aplicativos, com o
ícone certo, rode ./criar-atalho.sh uma vez (e de novo se mudar a
pasta de lugar). ./criar-atalho.sh --remover desfaz.

REQUISITOS
Os motores ffmpeg e yt-dlp são os do sistema. Instale pela sua distro:
  Debian/Ubuntu: sudo apt install ffmpeg yt-dlp
  Fedora:        sudo dnf install ffmpeg yt-dlp
  Arch:          sudo pacman -S ffmpeg yt-dlp
As bibliotecas da janela (X11/Wayland, OpenGL, xkbcommon) e a alsa-lib
também são as do sistema. Conversão funciona offline; baixar por link
e atualizar o yt-dlp precisam de internet.

SE ALGO NÃO FUNCIONAR
Prévia sem som: o VertCraft fala com o PipeWire pelo pipewire-pulse.
  Arch: sudo pacman -S pipewire-pulse
O seletor de arquivos não abre: instale o xdg-desktop-portal com o
  módulo do seu ambiente (gtk, kde, gnome, hyprland), ou o zenity.
Arrastar arquivos no Wayland: ainda não funciona. Copie os arquivos no
  gerenciador e cole na janela com Ctrl+V, ou abra pelo X11:
  VERTCRAFT_X11=1 ./vertcraft
A janela não abre: rode ./vertcraft pelo terminal para ler o motivo.
  LIBGL_ALWAYS_SOFTWARE=1 ./vertcraft testa sem a placa de vídeo.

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
Depends: ffmpeg, yt-dlp, libxkbcommon0, libxkbcommon-x11-0, libgl1, libegl1, libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libasound2t64 | libasound2, xdg-utils
Recommends: pipewire-pulse | pulseaudio, xdg-desktop-portal | zenity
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
Requires: ffmpeg, yt-dlp, libxkbcommon, libxkbcommon-x11, mesa-libGL, mesa-libEGL, libwayland-client, libwayland-egl, libX11, libX11-xcb, libXcursor, libXi, alsa-lib, xdg-utils
Recommends: pipewire-pulseaudio, xdg-desktop-portal
%description
Converta imagens, GIFs, vídeos e áudios e baixe mídia colando um
link, tudo num app só, com a interface Aurora. Fila com progresso e
cancelamento, efeitos, edição rápida, compressão para tamanho alvo
e presets sociais. Usa o ffmpeg e o yt-dlp do sistema como motores.
%install
mkdir -p %{buildroot}/usr && cp -r $STAGE/rpmroot/usr/. %{buildroot}/usr/
%files
/usr/bin/vertcraft
/usr/bin/vertcraft-cli
/usr/bin/vertcraft-mcp
/usr/share/doc/vertcraft/AGENTS.md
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
depend = libxcursor
depend = libxi
depend = alsa-lib
depend = xdg-utils
optdepend = pipewire-pulse: som da prévia no PipeWire
optdepend = xdg-desktop-portal: seletor de arquivos, junto do módulo do seu ambiente
optdepend = zenity: seletor de arquivos quando não há portal
EOF
(cd "$STAGE/arch" && bsdtar --format mtree --options '!all,use-set,type,uid,gid,mode,time,size,md5,sha256,link' -cf .MTREE .PKGINFO usr)
bsdtar --zstd -cf "$OUT/vertcraft-$VER-1-x86_64.pkg.tar.zst" -C "$STAGE/arch" .PKGINFO .MTREE usr

# AppImage. libxkbcommon e libasound vão de reserva, uma por pasta, e só
# entram quando o sistema não tem a dele. Usar sempre a libasound do
# Debian deixava a prévia muda no Arch: ela procura os plugins do
# PipeWire em /usr/lib/x86_64-linux-gnu/alsa-lib, que só existe no Debian.
APP="$STAGE/appdir"
instalar_linux "$APP/usr"
for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0 libasound.so.2; do
  install -Dm644 "$(readlink -f "/usr/lib/x86_64-linux-gnu/$lib")" "$APP/usr/reserva/$lib/$lib"
done
cp "$ROOT/packaging/vertcraft.desktop" "$APP/vertcraft.desktop"
cp "$ROOT/assets/vertcraft.png" "$APP/vertcraft.png"
install -m755 "$ROOT/packaging/AppRun" "$APP/AppRun"
chmod +x "$APP/AppRun"
chmod -R a+rX "$APP"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "${APPIMAGETOOL:-appimagetool}" "$APP" "$OUT/vertcraft-v$VER-x86_64.AppImage" >/dev/null 2>&1 || \
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "${APPIMAGETOOL:-appimagetool}" "$APP" "$OUT/vertcraft-v$VER-x86_64.AppImage" >/dev/null
chmod +x "$OUT/vertcraft-v$VER-x86_64.AppImage"

# Windows portátil + instalador (script compartilhado com o CI)
"$ROOT/packaging/build-windows.sh" "$VER" "$OUT" "$ENGINES" "$WIN"

(cd "$OUT" && sha256sum vertcraft-v$VER-windows-instalador.exe \
  vertcraft-v$VER-windows-portatil.zip vertcraft-v$VER-x86_64.AppImage \
  vertcraft-v$VER-linux-portatil.tar.gz vertcraft_${VER}_amd64.deb \
  vertcraft-$VER-1.x86_64.rpm vertcraft-$VER-1-x86_64.pkg.tar.zst \
  vertcraft-v$VER-linux-x86_64 > SHA256SUMS.txt)
# Manifesto de atualização (latest.json) com hashes dos assets.
python3 - "$VER" "$OUT" <<'PYEOF'
import hashlib, json, pathlib, sys
ver, out = sys.argv[1], pathlib.Path(sys.argv[2])
nomes = [
    f"vertcraft-v{ver}-windows-instalador.exe",
    f"vertcraft-v{ver}-windows-portatil.zip",
    f"vertcraft-v{ver}-x86_64.AppImage",
    f"vertcraft-v{ver}-linux-portatil.tar.gz",
    f"vertcraft_{ver}_amd64.deb",
    f"vertcraft-{ver}-1.x86_64.rpm",
    f"vertcraft-{ver}-1-x86_64.pkg.tar.zst",
    f"vertcraft-v{ver}-linux-x86_64",
]
assets = []
for nome in nomes:
    dados = (out / nome).read_bytes()
    assets.append({
        "nome": nome,
        "url": f"https://github.com/Bmsaoh/VertCraft/releases/download/v{ver}/{nome}",
        "sha256": hashlib.sha256(dados).hexdigest(),
        "bytes": len(dados),
    })
manifesto = {
    "versao": ver,
    "notas": "Edição e efeitos na mesma exportação em qualquer formato, limite de tamanho em MB, avisos de modificações na fila e no editor, e correções de travamento, tamanho ímpar, psicodélico, trilha e GIF/social.",
    "assets": assets,
}
(out / "latest.json").write_text(json.dumps(manifesto, ensure_ascii=False, indent=2) + "\n")
print("latest.json gerado com", len(assets), "assets")
PYEOF
ls -lh "$OUT"
