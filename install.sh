#!/usr/bin/env sh
# Установка BuildAStrat (Linux) в ~/.local/share/buildastrat (сохранения — там же, в saves/),
# ссылка в ~/.local/bin, иконка и ярлык в меню приложений. Дальше игра обновляется сама.
set -eu
REPO="BooperFlow/BuildAStrat"
URL="https://github.com/$REPO/releases/latest/download"
APP="${XDG_DATA_HOME:-$HOME/.local/share}/buildastrat"
BIN="$HOME/.local/bin"
ICONS="$HOME/.local/share/icons/hicolor/256x256/apps"
APPS="$HOME/.local/share/applications"
mkdir -p "$APP/saves" "$BIN" "$ICONS" "$APPS"
for f in buildastrat; do
  curl -fL --progress-bar -o "$APP/$f.tmp" "$URL/$f-linux-x86_64"
  chmod +x "$APP/$f.tmp"
  mv "$APP/$f.tmp" "$APP/$f"
  # старая установка (файл прямо в ~/.local/bin) заменяется ссылкой
  rm -f "$BIN/$f"
  ln -s "$APP/$f" "$BIN/$f"
done
curl -fsSL -o "$ICONS/buildastrat.png" "https://raw.githubusercontent.com/$REPO/main/assets/icon/icon_256.png" || true
cat > "$APPS/buildastrat.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=BuildAStrat
Comment=Пошаговая стратегия
Exec=$APP/buildastrat
Path=$APP
Icon=buildastrat
StartupWMClass=buildastrat
Terminal=false
Categories=Game;StrategyGame;
DESKTOP
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
echo "Готово: $APP (сохранения — $APP/saves), запуск: buildastrat"
