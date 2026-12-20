#!/usr/bin/env bash
#
# Package the Krate Player for Google Play (IC-1015): a signed Android App
# Bundle of tech.krate.player, from the same library and Java as the
# sideloaded APK (scripts/package-android.sh). Play re-signs what it ships
# with its own app signing key; this file is signed with the UPLOAD key.
#
#   scripts/build-android.sh && scripts/package-android-aab.sh
#   -> target/android/krate-player.aab
#
# The upload key lives outside the repository, at
#   ${KRATE_UPLOAD_KEYSTORE:-$HOME/.krate-keys/krate-upload.jks}
# with its password in the file beside it (krate-upload.password, mode 600).
# The first run with --new-upload-key makes both; keep a copy somewhere
# safe, since Play asks for the same key on every upload (Play Console can
# reset a lost one). KRATE_UPLOAD_KEYSTORE and KRATE_UPLOAD_PASSWORD_FILE
# point at another key, such as a throwaway one for a local check.
#
# Needs bundletool: BUNDLETOOL=<bundletool-all.jar> (github.com/google/
# bundletool releases), else the newest one in Gradle's cache, run with the
# libraries it needs from the same cache (Android Studio puts them there).
set -euo pipefail
cd "$(dirname "$0")/.."

SDK="${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}"
BT="$SDK/build-tools/34.0.0"
D8_BT="${D8_BUILD_TOOLS:-$(ls -d "$SDK"/build-tools/3[5-9].* 2>/dev/null | sort -V | tail -1)}"
JAVA_SRC=crates/player-android/android/java
SO=target/aarch64-linux-android/release/libkrate_player.so
SO32=target/armv7-linux-androideabi/release/libkrate_player.so
OUT=target/android
STAGE="$OUT/aab-stage"
KEYSTORE="${KRATE_UPLOAD_KEYSTORE:-$HOME/.krate-keys/krate-upload.jks}"
PASSFILE="${KRATE_UPLOAD_PASSWORD_FILE:-${KEYSTORE%.jks}.password}"

[ -f "$SO" ] || { echo "error: $SO not built -- run scripts/build-android.sh first" >&2; exit 1; }
if [ -z "${JAVA_HOME:-}" ] && command -v brew >/dev/null; then
  export JAVA_HOME="$(brew --prefix openjdk@21)/libexec/openjdk.jdk/Contents/Home"
fi
export PATH="$JAVA_HOME/bin:$PATH"
BUNDLETOOL="${BUNDLETOOL:-$(ls "$HOME"/.gradle/caches/modules-2/files-2.1/com.android.tools.build/bundletool/*/*/bundletool-*.jar 2>/dev/null | sort -V | tail -1)}"
[ -f "$BUNDLETOOL" ] || { echo "error: no bundletool jar -- set BUNDLETOOL=<path to bundletool-all.jar>" >&2; exit 1; }
# The -all jar runs on its own; Gradle's copy is the library alone.
if unzip -p "$BUNDLETOOL" META-INF/MANIFEST.MF 2>/dev/null | grep -q '^Main-Class'; then
  bundletool() { java -jar "$BUNDLETOOL" "$@"; }
else
  CP="$BUNDLETOOL"
  for dep in aapt2-proto guava failureaccess protobuf-java protobuf-java-util dagger javax.inject jose4j slf4j-api gson; do
    jar=$(find "$HOME/.gradle/caches/modules-2/files-2.1" -name "$dep-[0-9]*.jar" ! -name '*sources*' 2>/dev/null | sort -V | tail -1)
    [ -n "$jar" ] || { echo "error: bundletool needs $dep; set BUNDLETOOL=<path to bundletool-all.jar>" >&2; exit 1; }
    CP="$CP:$jar"
  done
  bundletool() { java -cp "$CP" com.android.tools.build.bundletool.BundleToolMain "$@"; }
fi

if [ "${1:-}" = --new-upload-key ]; then
  [ -f "$KEYSTORE" ] && { echo "error: $KEYSTORE exists; it is the key Play knows" >&2; exit 1; }
  mkdir -p "$(dirname "$KEYSTORE")" && chmod 700 "$(dirname "$KEYSTORE")"
  (umask 077 && openssl rand -base64 24 | tr -d '\n' > "$PASSFILE")
  keytool -genkeypair -keystore "$KEYSTORE" -alias upload -keyalg RSA -keysize 4096 \
    -validity 10000 -storepass:file "$PASSFILE" -dname "CN=Krate Player upload key, O=Krate" 2>/dev/null
  chmod 600 "$KEYSTORE"
  echo "made the upload key: $KEYSTORE (password in $PASSFILE)"
fi
[ -f "$KEYSTORE" ] && [ -f "$PASSFILE" ] || {
  echo "error: no upload key at $KEYSTORE -- run once with --new-upload-key" >&2
  exit 1
}

rm -rf "$STAGE" && mkdir -p "$STAGE/module/manifest" "$STAGE/module/dex" "$STAGE/module/lib/arm64-v8a"
cp "$SO" "$STAGE/module/lib/arm64-v8a/"
if [ -f "$SO32" ]; then
  mkdir -p "$STAGE/module/lib/armeabi-v7a" && cp "$SO32" "$STAGE/module/lib/armeabi-v7a/"
fi

# Resources and the manifest in protobuf form, which a bundle carries.
"$BT/aapt2" compile --dir crates/player-android/android/res -o "$STAGE/res.zip"
"$BT/aapt2" link --proto-format -o "$STAGE/proto.apk" \
  --manifest crates/player-android/android/AndroidManifest.xml \
  -I "$SDK/platforms/android-34/android.jar" "$STAGE/res.zip"
(cd "$STAGE" && unzip -q proto.apk -d proto)
mv "$STAGE/proto/AndroidManifest.xml" "$STAGE/module/manifest/"
mv "$STAGE/proto/resources.pb" "$STAGE/module/"
[ -d "$STAGE/proto/res" ] && mv "$STAGE/proto/res" "$STAGE/module/"

mkdir -p "$STAGE/classes"
javac -source 8 -target 8 -Xlint:-options \
  -bootclasspath "$SDK/platforms/android-34/android.jar" \
  -d "$STAGE/classes" $(find "$JAVA_SRC" -name '*.java')
"$D8_BT/d8" --min-api 26 --lib "$SDK/platforms/android-34/android.jar" \
  --output "$STAGE/module/dex" $(find "$STAGE/classes" -name '*.class')

(cd "$STAGE/module" && zip -q -r ../base.zip .)
rm -f "$OUT/krate-player.aab"
bundletool build-bundle --modules="$STAGE/base.zip" --output="$OUT/krate-player.aab"
jarsigner -keystore "$KEYSTORE" -storepass:file "$PASSFILE" -sigalg SHA256withRSA -digestalg SHA-256 \
  "$OUT/krate-player.aab" upload > /dev/null
jarsigner -verify "$OUT/krate-player.aab" > /dev/null
echo "packaged: $OUT/krate-player.aab, signed with $KEYSTORE"
echo "the upload key's SHA-256 (the hub's ANDROID_CERT_SHA256 is Play's app signing key instead, from Play Console > App signing):"
keytool -list -keystore "$KEYSTORE" -storepass:file "$PASSFILE" -alias upload 2>/dev/null | sed -n 's/.*SHA-256): //p;s/.*(SHA-256): //p'
