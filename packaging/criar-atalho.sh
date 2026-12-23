#!/bin/sh
# Põe o VertCraft portátil no menu de aplicativos, com o ícone certo.
# Uso: ./criar-atalho.sh            cria ou atualiza o atalho
#      ./criar-atalho.sh --remover  apaga o atalho
set -eu
AQUI="$(cd "$(dirname "$0")" && pwd)"
DADOS="${XDG_DATA_HOME:-$HOME/.local/share}"
ATALHO="$DADOS/applications/vertcraft.desktop"
ICONE="$DADOS/icons/hicolor/256x256/apps/vertcraft.png"
if [ "${1:-}" = "--remover" ]; then
    rm -f "$ATALHO" "$ICONE"
    echo "Atalho removido."
    exit 0
fi
# No Exec, o caminho vai entre aspas; dentro delas, \ " ` e $ levam barra,
# e cada barra é escrita dobrada no arquivo. O % também é dobrado.
EXEC="$(printf '%s' "$AQUI/vertcraft" | sed -e 's/\\/\\\\\\\\/g' -e 's/["`$]/\\\\&/g' -e 's/%/%%/g')"
mkdir -p "${ATALHO%/*}" "${ICONE%/*}"
cp "$AQUI/vertcraft.png" "$ICONE"
cat > "$ATALHO" <<EOF
[Desktop Entry]
Type=Application
Name=VertCraft
GenericName=Conversor e downloader de mídia
Comment=Converta imagens, GIFs, vídeos e áudios e baixe mídia por link
Exec="$EXEC" %F
Icon=vertcraft
Terminal=false
Categories=AudioVideo;Utility;
StartupWMClass=vertcraft
EOF
chmod +x "$AQUI/vertcraft"
update-desktop-database "$DADOS/applications" 2>/dev/null || true
echo "Pronto: o VertCraft está no menu de aplicativos."
