#!/usr/bin/env sh
# Установка BuildAStrat в ~/.local/bin + ярлык в меню приложений.
# Дальше игра обновляется сама.
set -eu
REPO="BooperFlow/BuildAStrat"
BIN="$HOME/.local/bin"
mkdir -p "$BIN" "$HOME/.local/share/applications"
for f in buildastrat buildastrat-server; do
  curl -fL --progress-bar -o "$BIN/$f.tmp" "https://github.com/$REPO/releases/latest/download/$f-linux-x86_64"
  chmod +x "$BIN/$f.tmp"
  mv "$BIN/$f.tmp" "$BIN/$f"
done
cat > "$HOME/.local/share/applications/buildastrat.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=BuildAStrat
Comment=Пошаговая стратегия
Exec=$BIN/buildastrat
Terminal=false
Categories=Game;StrategyGame;
DESKTOP
echo "Готово: $BIN/buildastrat (ярлык добавлен в меню приложений)"
