#!/usr/bin/env bash
# Прокладка Android SDK для cargo-quad-apk: в новых build-tools нет `dx`,
# подставляем обёртку над `d8`. Сам SDK не меняется.
# Использование: tools/sdk-shim.sh <SDK> <папка прокладки> [версия build-tools]; затем ANDROID_HOME=<папка>
set -euo pipefail
SDK="$1"; SHIM="$2"; BT="${3:-$(ls "$SDK/build-tools" | sort -V | tail -1)}"
rm -rf "$SHIM"; mkdir -p "$SHIM/build-tools"
for e in "$SDK"/*; do [ "$(basename "$e")" = build-tools ] || ln -s "$e" "$SHIM/$(basename "$e")"; done
# d8 нужна Java 11+: запоминаем текущую java (создавайте прокладку до подключения JDK 8)
SYSJAVA="${D8_JAVA_HOME:-$(dirname "$(dirname "$(readlink -f "$(command -v java)")")")}"
mkdir -p "$SHIM/build-tools/$BT"
for e in "$SDK/build-tools/$BT"/*; do ln -s "$e" "$SHIM/build-tools/$BT/$(basename "$e")"; done
cat > "$SHIM/build-tools/$BT/dx" <<WRAP
#!/bin/bash
# dx --dex --output=classes.dex --min-sdk-version N <dir> -> d8
out=classes.dex; api=24; inputs=()
for a in "\$@"; do
  case "\$a" in
    --dex) ;;
    --output=*) out="\${a#--output=}" ;;
    --min-sdk-version) ;;
    [0-9]*) api="\$a" ;;
    *) inputs+=("\$a") ;;
  esac
done
tmp=\$(mktemp -d)
classes=\$(find "\${inputs[@]}" -name '*.class')
JAVA_HOME="$SYSJAVA" PATH="$SYSJAVA/bin:\$PATH" "$SDK/build-tools/$BT/d8" --min-api "\$api" --output "\$tmp" \$classes
mv "\$tmp/classes.dex" "\$out"
rm -rf "\$tmp"
WRAP
chmod +x "$SHIM/build-tools/$BT/dx"
echo "$SHIM"
