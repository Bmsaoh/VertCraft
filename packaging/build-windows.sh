#!/usr/bin/env bash
# Gera o pacote Windows (portátil zip + instalador NSIS) do VertCraft.
# Uso: packaging/build-windows.sh <versao> <dir-saida> <dir-motores> [vertcraft.exe]
# Motores: pasta com ffmpeg.exe, ffprobe.exe, yt-dlp.exe,
# LICENSE-ffmpeg.txt, README-ffmpeg.txt e LICENSE-yt-dlp.txt.
# Sem o 4º argumento, usa target/x86_64-pc-windows-gnu/release/vertcraft.exe.
# Reutilizado por packaging/build-release.sh e pelo workflow de release.
set -euo pipefail
umask 022
VER="${1:?versao}"; OUT="${2:?dir-saida}"; ENGINES="${3:?dir-motores-windows}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WIN="${4:-$ROOT/target/x86_64-pc-windows-gnu/release/vertcraft.exe}"
WINCLI="$(dirname "$WIN")/vertcraft-cli.exe"
WINMCP="$(dirname "$WIN")/vertcraft-mcp.exe"
for f in "$WIN" "$WINCLI" "$WINMCP" "$ROOT/docs/automacao/AGENTS.md" "$ENGINES/ffmpeg.exe" "$ENGINES/ffprobe.exe" "$ENGINES/yt-dlp.exe" \
         "$ENGINES/LICENSE-ffmpeg.txt" "$ENGINES/README-ffmpeg.txt" \
         "$ENGINES/LICENSE-yt-dlp.txt" "$ROOT/LICENSE" \
         "$ROOT/assets/fonts/OFL.txt" "$ROOT/assets/vertcraft.ico" \
         "$ROOT/packaging/vertcraft.nsi"; do
  [ -f "$f" ] || { echo "arquivo faltando: $f" >&2; exit 1; }
done
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
mkdir -p "$OUT/.stage"
STAGE="$(mktemp -d "$OUT/.stage/win.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT

mkdir -p "$STAGE/win/VertCraft"
cp "$WIN" "$STAGE/win/VertCraft/vertcraft.exe"
cp "$WINCLI" "$STAGE/win/VertCraft/vertcraft-cli.exe"
cp "$WINMCP" "$STAGE/win/VertCraft/vertcraft-mcp.exe"
cp "$ROOT/docs/automacao/AGENTS.md" "$STAGE/win/VertCraft/AGENTS.md"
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
  (cd "$STAGE/win/VertCraft" && sha256sum vertcraft.exe vertcraft-cli.exe vertcraft-mcp.exe ffmpeg.exe ffprobe.exe yt-dlp.exe)
} > "$STAGE/win/VertCraft/MOTORES.txt"
(cd "$STAGE/win" && zip -qr "$OUT/vertcraft-v$VER-windows-portatil.zip" VertCraft)
# O .nsi referencia ..\assets\vertcraft.ico a partir da pasta dele.
cp "$ROOT/packaging/vertcraft.nsi" "$STAGE/win/"
mkdir -p "$STAGE/assets"
cp "$ROOT/assets/vertcraft.ico" "$STAGE/assets/"
(cd "$STAGE/win" && makensis -V2 -DVERSION="$VER" vertcraft.nsi >/dev/null)
cp "$STAGE/win/vertcraft-v$VER-windows-instalador.exe" "$OUT/"
ls -lh "$OUT/vertcraft-v$VER-windows-portatil.zip" "$OUT/vertcraft-v$VER-windows-instalador.exe"
