#!/usr/bin/env bash
# Builds Rusty-Player.apk. Works on Windows (Git Bash), Linux and macOS.
#   packaging/android.sh            for trying it on a phone (debug, signed with a test key)
#   packaging/android.sh --fast     the same, but as fast as the released one
#   packaging/android.sh --release  the one people download (needs ANDROID_KEYSTORE and ANDROID_KEYSTORE_PASSWORD)
#   packaging/android.sh --check    only checks that the code compiles for Android
# ANDROID_ABI=x86_64 builds for the emulator instead of a phone.
set -euo pipefail
cd "$(dirname "$0")/.."

NDK_VERSION=28.2.13676358
API=26
ABI=${ANDROID_ABI:-arm64-v8a}
KIND=debug
RUST=debug
CHECK=
for arg in "$@"; do
    case $arg in
        --release) KIND=release RUST=release ;;
        --fast) RUST=release ;;
        --check) CHECK=1 ;;
        *) echo "unknown option $arg" >&2; exit 2 ;;
    esac
done
case $ABI in
    arm64-v8a) TARGET=aarch64-linux-android ;;
    x86_64) TARGET=x86_64-linux-android ;;
    *) echo "unknown ANDROID_ABI $ABI" >&2; exit 2 ;;
esac

native() { if command -v cygpath >/dev/null; then cygpath -m "$1"; else echo "$1"; fi; }
export ANDROID_HOME=$(native "${ANDROID_HOME:-$HOME/Android/Sdk}")
if [ -z "${JAVA_HOME:-}" ] && [ -d "$HOME/Android/jdk" ]; then
    export JAVA_HOME=$(native "$HOME/Android/jdk")
fi
case $(uname -s) in
    Linux) HOST=linux-x86_64 CMD= EXE= ;;
    Darwin) HOST=darwin-x86_64 CMD= EXE= ;;
    *) HOST=windows-x86_64 CMD=.cmd EXE=.exe ;;
esac
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/$NDK_VERSION
BIN=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$HOST/bin
[ -d "$BIN" ] || { echo "Install the NDK first: sdkmanager \"ndk;$NDK_VERSION\"" >&2; exit 1; }
under=${TARGET//-/_}
upper=$(echo "$under" | tr a-z A-Z)
export "CC_$under=$BIN/$TARGET$API-clang$CMD" "CXX_$under=$BIN/$TARGET$API-clang++$CMD" "AR_$under=$BIN/llvm-ar$EXE"
export "CARGO_TARGET_${upper}_LINKER=$BIN/$TARGET$API-clang$CMD"

cd app
if [ -n "$CHECK" ]; then
    exec cargo check --lib --target "$TARGET"
fi
PYTHON=$(command -v python3 || true)
{ [ -n "$PYTHON" ] && "$PYTHON" -c "" 2>/dev/null; } || PYTHON=python
[ $KIND = release ] && "$PYTHON" ../packaging/notices.py "$TARGET" assets/licences.txt
flags=()
[ $RUST = release ] && flags=(--release)
# Keeps your user name out of the file people download.
[ $KIND = release ] && flags+=(--config "target.$TARGET.rustflags=['--remap-path-prefix=$(native "$HOME")=home']")
cargo rustc --locked --lib --crate-type cdylib --target "$TARGET" ${flags[@]+"${flags[@]}"}

field() { cargo metadata --format-version 1 --filter-platform "$TARGET" | "$PYTHON" -c "import json,sys; m=json.load(sys.stdin); print($1)" | tr -d '\r'; }
OUT=$(field "m['target_directory']" | tr '\\' /)
MOBILE=$(field "next(p['manifest_path'] for p in m['packages'] if p['name'] == 'gpui-mobile')" | tr '\\' /)
JNI=$OUT/android/jni-$KIND
rm -rf "$JNI"
mkdir -p "$JNI/$ABI"
"$BIN/llvm-strip$EXE" --strip-debug -o "$JNI/$ABI/librusty_player.so" "$OUT/$TARGET/$RUST/librusty_player.so"

# Emoji for phones whose own ones gpui can't draw.
ASSETS=$OUT/android/assets
mkdir -p "$ASSETS"
cp "$(dirname "$MOBILE")/example/android/gradle/app/src/main/assets/fonts/NotoColorEmoji.ttf" "$ASSETS/emoji.ttf"

cd ../android
./gradlew --console=plain -q "assemble${KIND^}" "-PoutDir=$OUT/android" "-PjniDir=$JNI" "-PassetsDir=$ASSETS" "-PgpuiMobile=$(dirname "$MOBILE")"
mkdir -p ../dist
cp "$OUT/android/app/outputs/apk/$KIND/app-$KIND.apk" "../dist/Rusty-Player$([ $KIND = debug ] && echo -debug || true).apk"
ls -l ../dist/*.apk
