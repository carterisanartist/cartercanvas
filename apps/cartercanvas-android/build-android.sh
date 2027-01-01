#!/bin/sh
# Build CarterCanvas for Android: the Rust engine (arm64-v8a) into jniLibs, then the Gradle app.
#
#   ./build-android.sh            debug APK  (android/app/build/outputs/apk/debug/)
#   ./build-android.sh release    signed release bundle for Play (android/app/build/outputs/bundle/release/)
#   ./build-android.sh install    debug APK installed on every connected device (adb)
#
# Needs: JDK 17+, the Android SDK (platform 36, NDK 27), `rustup target add aarch64-linux-android`
# and `cargo install cargo-ndk`. Paths default to the Homebrew installs.
set -eu
cd "$(dirname "$0")"
here=$(pwd)

: "${JAVA_HOME:=/opt/homebrew/opt/openjdk@17/libexec/openjdk.jdk/Contents/Home}"
: "${ANDROID_HOME:=/opt/homebrew/share/android-commandlinetools}"
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
    ANDROID_NDK_HOME=$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -1)
fi
export JAVA_HOME ANDROID_HOME ANDROID_NDK_HOME
export PATH="$JAVA_HOME/bin:$PATH"

mode=${1:-debug}

CARGO_TARGET_DIR="$here/../../target/android" cargo ndk -t arm64-v8a --platform 30 \
    -o "$here/android/app/src/main/jniLibs" build --release -p cartercanvas-android

cd android
printf 'sdk.dir=%s\n' "$ANDROID_HOME" > local.properties
gradle=./gradlew
[ -x "$gradle" ] || gradle=gradle
case "$mode" in
    debug) "$gradle" --quiet assembleDebug ;;
    release) "$gradle" --quiet bundleRelease assembleRelease ;;
    install)
        "$gradle" --quiet assembleDebug
        apk=app/build/outputs/apk/debug/app-debug.apk
        for serial in $(adb devices | awk 'NR>1 && $2=="device" {print $1}'); do
            echo "installing on $serial"
            adb -s "$serial" install -r -d "$apk" >/dev/null
        done
        ;;
    *) echo "usage: $0 [debug|release|install]" >&2; exit 2 ;;
esac
