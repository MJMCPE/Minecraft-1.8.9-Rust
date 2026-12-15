#!/usr/bin/env bash
# Builds the experimental Android APK (arm64) from the `mc-android` crate.
#
# Needs: rustup target aarch64-linux-android, the Android SDK (build-tools 34, platform android-34) and the NDK.
#   ANDROID_HOME      SDK folder (default /opt/android-sdk)
#   ANDROID_NDK_HOME  NDK folder (default: the newest one in $ANDROID_HOME/ndk)
#   APK_KEYSTORE      keystore to sign with (default: a debug keystore created in target/android/)
#
# Output: target/android/minecraft-1.8.9-rust-arm64.apk
set -euo pipefail

cd "$(dirname "$0")/.."
SDK="${ANDROID_HOME:-/opt/android-sdk}"
NDK="${ANDROID_NDK_HOME:-$(ls -d "$SDK"/ndk/* 2>/dev/null | sort -V | tail -1)}"
API=26
BT="$SDK/build-tools/34.0.0"
PLATFORM="$SDK/platforms/android-34/android.jar"
TARGET=aarch64-linux-android
ABI=arm64-v8a

for f in "$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin" "$BT/aapt2" "$PLATFORM"; do
    [ -e "$f" ] || { echo "faltando: $f" >&2; exit 1; }
done
TC="$NDK/toolchains/llvm/prebuilt/linux-x86_64"

export CC_aarch64_linux_android="$TC/bin/${TARGET}${API}-clang"
export CXX_aarch64_linux_android="$TC/bin/${TARGET}${API}-clang++"
export AR_aarch64_linux_android="$TC/bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
export ANDROID_NDK_HOME="$NDK" ANDROID_NDK_ROOT="$NDK"

cargo build --release --target "$TARGET" -p mc-android

OUT=target/android
STAGE="$OUT/stage"
rm -rf "$STAGE" && mkdir -p "$STAGE/lib/$ABI"
cp "target/$TARGET/release/libmcclient.so" "$STAGE/lib/$ABI/"
# Audio (cpal/oboe) is C++: the shared runtime goes in the APK.
cp "$TC/sysroot/usr/lib/$TARGET/libc++_shared.so" "$STAGE/lib/$ABI/"
"$TC/bin/llvm-strip" "$STAGE/lib/$ABI/"*.so

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cat > "$OUT/AndroidManifest.xml" <<EOF
<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="io.github.lzofseven.minecraft189rust"
    android:versionCode="1" android:versionName="$VERSION">
    <uses-sdk android:minSdkVersion="$API" android:targetSdkVersion="34" />
    <uses-permission android:name="android.permission.INTERNET" />
    <uses-feature android:glEsVersion="0x00030000" android:required="true" />
    <application android:label="Minecraft 1.8.9 Rust" android:hasCode="false" android:extractNativeLibs="true">
        <activity android:name="android.app.NativeActivity" android:exported="true"
            android:screenOrientation="sensorLandscape"
            android:configChanges="orientation|screenSize|screenLayout|keyboardHidden|keyboard|navigation">
            <meta-data android:name="android.app.lib_name" android:value="mcclient" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
    </application>
</manifest>
EOF

"$BT/aapt2" link -o "$OUT/base.apk" --manifest "$OUT/AndroidManifest.xml" -I "$PLATFORM"
# Bibliotecas sem compressão (o zipalign -p alinha na página e o Android carrega direto do APK).
python3 - "$STAGE" "$OUT/base.apk" <<'PY'
import os, sys, zipfile
stage, apk = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk, "a") as z:
    for raiz, _, arquivos in os.walk(os.path.join(stage, "lib")):
        for a in sorted(arquivos):
            caminho = os.path.join(raiz, a)
            z.write(caminho, os.path.relpath(caminho, stage), compress_type=zipfile.ZIP_STORED)
PY
"$BT/zipalign" -f -p 4 "$OUT/base.apk" "$OUT/aligned.apk"

KS="${APK_KEYSTORE:-$OUT/debug.keystore}"
if [ ! -f "$KS" ]; then
    keytool -genkeypair -keystore "$KS" -storepass android -keypass android -alias debug \
        -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US" >/dev/null
fi
APK="$OUT/minecraft-1.8.9-rust-arm64.apk"
"$BT/apksigner" sign --ks "$KS" --ks-pass "pass:${APK_KEYSTORE_PASS:-android}" --out "$APK" "$OUT/aligned.apk"
"$BT/apksigner" verify "$APK"
rm -f "$OUT/base.apk" "$OUT/aligned.apk"
ls -l "$APK"
