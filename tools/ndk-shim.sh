#!/usr/bin/env bash
# Прокладка для cargo-quad-apk поверх нового NDK (r23+): старые имена
# утилит (aarch64-linux-android-ar и т.п.) -> llvm-*. Сам NDK не меняется.
# Использование: tools/ndk-shim.sh <путь к NDK> <папка прокладки>; затем NDK_HOME=<папка прокладки>
set -euo pipefail
NDK="$1"; SHIM="$2"
rm -rf "$SHIM"; mkdir -p "$SHIM"
for e in "$NDK"/*; do ln -s "$e" "$SHIM/$(basename "$e")"; done
rm "$SHIM/toolchains"; mkdir -p "$SHIM/toolchains/llvm/prebuilt/linux-x86_64"
for e in "$NDK"/toolchains/*; do [ "$(basename "$e")" = llvm ] || ln -s "$e" "$SHIM/toolchains/$(basename "$e")"; done
P="$NDK/toolchains/llvm/prebuilt/linux-x86_64"; S="$SHIM/toolchains/llvm/prebuilt/linux-x86_64"
for e in "$P"/*; do [ "$(basename "$e")" = bin ] || ln -s "$e" "$S/$(basename "$e")"; done
mkdir -p "$S/bin"
for e in "$P"/bin/*; do ln -s "$e" "$S/bin/$(basename "$e")"; done
for t in aarch64-linux-android x86_64-linux-android armv7a-linux-androideabi arm-linux-androideabi i686-linux-android; do
  for tool in ar ranlib strip objcopy nm readelf; do
    [ -e "$S/bin/$t-$tool" ] || ln -s "$P/bin/llvm-$tool" "$S/bin/$t-$tool"
  done
done
echo "$SHIM"
# линкер: quad-apk передаёт аргументы в стиле ld; переводим их для clang NDK
# (clang сам добавит crtbegin_so, libunwind и compiler-rt)
API="${NDK_API:-24}"
for pair in "aarch64-linux-android:aarch64-linux-android" "x86_64-linux-android:x86_64-linux-android" "arm-linux-androideabi:armv7a-linux-androideabi" "i686-linux-android:i686-linux-android"; do
  old="${pair%%:*}"; new="${pair##*:}"
  rm -f "$S/bin/$old-ld"
  cat > "$S/bin/$old-ld" <<WRAP
#!/bin/bash
args=()
while [ \$# -gt 0 ]; do
  case "\$1" in
    -z) args+=("-Wl,-z,\$2"); shift ;;
    --version-script=*|--no-undefined-version|--as-needed|--no-as-needed|--eh-frame-hdr|--gc-sections|-strip-all|--strip-all|-O1|-Bstatic|-Bdynamic|--build-id*|--hash-style=*) args+=("-Wl,\$1") ;;
    *) args+=("\$1") ;;
  esac
  shift
done
exec "$P/bin/$new$API-clang" "\${args[@]}"
WRAP
  chmod +x "$S/bin/$old-ld"
done
