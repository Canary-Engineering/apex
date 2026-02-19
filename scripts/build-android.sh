#!/usr/bin/env bash
set -euo pipefail

PROFILE="${1:-release}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"
JNILIBS_DIR="${2:-$PROJECT_ROOT/../apex-mobile/modules/expo-apex-core/android/src/main/jniLibs}"

if [ -z "${ANDROID_NDK_HOME:-}" ]; then
    echo "ERROR: ANDROID_NDK_HOME is not set"
    echo "Install NDK: sdkmanager --install 'ndk;27.0.12077973'"
    echo "Then: export ANDROID_NDK_HOME=\$HOME/Android/Sdk/ndk/27.0.12077973"
    exit 1
fi

echo "==> Building apex-ffi for Android ($PROFILE)"
echo "    NDK: $ANDROID_NDK_HOME"
echo "    Output: $JNILIBS_DIR"

cd "$PROJECT_ROOT"

CARGO_NDK_ARGS="-p apex-ffi"
if [ "$PROFILE" = "release" ]; then
    CARGO_NDK_ARGS="$CARGO_NDK_ARGS --release"
fi

cargo ndk \
    -t arm64-v8a \
    -t armeabi-v7a \
    -o "$JNILIBS_DIR" \
    build $CARGO_NDK_ARGS

echo "==> Build complete. Libraries:"
find "$JNILIBS_DIR" -name "*.so" -exec ls -lh {} \;
