#!/usr/bin/env bash
# Сборка, подпись и выкладка Android APK — только на этом компьютере
# (ключ подписи никуда не загружается).
#
#   tools/release-android.sh            — собрать и подписать в ~/.cache/buildastrat-dist/
#   tools/release-android.sh v0.9.2     — ещё и дождаться релиза на GitHub и приложить APK
#
# Нужно: Android SDK (~/Android/Sdk) с NDK, cargo-quad-apk 0.1.4, JDK 8 в ~/.cache/jdk8,
# ключ ~/.config/buildastrat-release/{release.keystore,keystore.pass} (алиас buildastrat).
set -euo pipefail
cd "$(dirname "$0")/.."
TAG="${1:-}"
SDK="${ANDROID_SDK:-$HOME/Android/Sdk}"
NDK="${ANDROID_NDK:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}"
KEY="$HOME/.config/buildastrat-release"
OUT="$HOME/.cache/buildastrat-dist"
J8="$(ls -d "$HOME"/.cache/jdk8/jdk8*/ | head -1)"
BT="$(ls "$SDK/build-tools" | sort -V | tail -1)"
[ -f "$KEY/release.keystore" ] || { echo "Нет ключа $KEY/release.keystore"; exit 1; }

V=$(grep -m1 '^version' crates/client/Cargo.toml | cut -d'"' -f2)
IFS=. read -r MA MI PA <<<"$V"
C=$(grep -m1 '^version_code' crates/client/Cargo.toml | tr -dc 0-9)
[ "$C" = "$((MA*10000 + MI*100 + PA))" ] || { echo "version_code $C не соответствует версии $V"; exit 1; }
if [ -n "$TAG" ] && [ "$TAG" != "v$V" ]; then echo "Тег $TAG не равен v$V"; exit 1; fi

# прокладки под новые SDK/NDK (сами SDK/NDK не меняются)
D8_JAVA_HOME="${D8_JAVA_HOME:-$(dirname "$(dirname "$(readlink -f "$(command -v java)")")")}" \
  tools/sdk-shim.sh "$SDK" "$HOME/.cache/buildastrat-sdk-shim" >/dev/null
tools/ndk-shim.sh "$NDK" "$HOME/.cache/buildastrat-ndk-shim" >/dev/null
# cargo-quad-apk (cargo 1.61 внутри) читает только lock-файл v3
sed -i 's/^version = 4$/version = 3/' Cargo.lock

(cd crates/client && JAVA_HOME="$J8" PATH="${J8}bin:$PATH" \
  ANDROID_HOME="$HOME/.cache/buildastrat-sdk-shim" NDK_HOME="$HOME/.cache/buildastrat-ndk-shim" \
  cargo quad-apk build --release --nosign)

mkdir -p "$OUT"
APK="$OUT/buildastrat-android.apk"
"$SDK/build-tools/$BT/apksigner" sign --ks "$KEY/release.keystore" --ks-pass "file:$KEY/keystore.pass" \
  --ks-key-alias buildastrat --out "$APK" target/android-artifacts/release/apk/buildastrat.apk 2>/dev/null
rm -f "$APK.idsig"
"$SDK/build-tools/$BT/apksigner" verify "$APK" 2>/dev/null
echo "Подписан: $APK ($V, versionCode $C)"

[ -n "$TAG" ] || exit 0
echo "Жду релиз $TAG на GitHub…"
until gh release view "$TAG" >/dev/null 2>&1; do sleep 20; done
TMP=$(mktemp -d)
gh release download "$TAG" -p SHA256SUMS -D "$TMP"
cp "$APK" "$TMP/"
(cd "$TMP" && grep -v ' buildastrat-android.apk$' SHA256SUMS > S && sha256sum buildastrat-android.apk >> S && mv S SHA256SUMS)
gh release upload "$TAG" "$TMP/buildastrat-android.apk" "$TMP/SHA256SUMS" --clobber
rm -rf "$TMP"
echo "APK приложен к релизу $TAG"
