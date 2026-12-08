#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_SRC="$ROOT_DIR/target/release/periramance"
ICON_SRC="$ROOT_DIR/assets/periramance.png"

if [ ! -x "$BIN_SRC" ]; then
    echo "Compilando release..."
    (cd "$ROOT_DIR" && cargo build --release)
fi

mkdir -p "$HOME/.local/bin" \
         "$HOME/.local/share/icons/hicolor/256x256/apps" \
         "$HOME/.local/share/applications"

install -m 755 "$BIN_SRC" "$HOME/.local/bin/periramance"
install -m 644 "$ICON_SRC" "$HOME/.local/share/icons/hicolor/256x256/apps/periramance.png"

cat > "$HOME/.local/share/applications/periramance.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Periramance
GenericName=System Monitor
Comment=Monitor nativo de rendimiento CPU, GPU, RAM, disco y red (IRA)
Exec=$HOME/.local/bin/periramance
Icon=$HOME/.local/share/icons/hicolor/256x256/apps/periramance.png
Terminal=false
Categories=System;Monitor;
StartupWMClass=periramance
EOF

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
fi

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
fi

echo "Instalado en $HOME/.local/bin/periramance y registrado en el menú de aplicaciones."
