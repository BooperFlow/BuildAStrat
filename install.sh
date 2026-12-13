#!/usr/bin/env sh
# Установка BuildAStrat в ~/.local/bin + иконка и ярлык в меню приложений (Linux).
# Дальше игра обновляется сама.
set -eu
REPO="BooperFlow/BuildAStrat"
URL="https://github.com/$REPO/releases/latest/download"
BIN="$HOME/.local/bin"
ICONS="$HOME/.local/share/icons/hicolor/256x256/apps"
APPS="$HOME/.local/share/applications"
mkdir -p "$BIN" "$ICONS" "$APPS"
for f in buildastrat buildastrat-server; do
  curl -fL --progress-bar -o "$BIN/$f.tmp" "$URL/$f-linux-x86_64"
  chmod +x "$BIN/$f.tmp"
  mv "$BIN/$f.tmp" "$BIN/$f"
done
curl -fsSL -o "$ICONS/buildastrat.png" "$URL/buildastrat.png" || true
cat > "$APPS/buildastrat.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=BuildAStrat
Comment=Пошаговая стратегия
Exec=$BIN/buildastrat
Icon=buildastrat
StartupWMClass=buildastrat
Terminal=false
Categories=Game;StrategyGame;
DESKTOP
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
echo "Готово: $BIN/buildastrat (ярлык добавлен в меню приложений)"
