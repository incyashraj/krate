#!/usr/bin/env bash
#
# Package the built Krate player .so for Android.
#
#   scripts/package-android.sh           # debug APK: target/android/krate-player.apk
#   scripts/package-android.sh release   # Play bundle: target/android/release/krate-player.aab
#
# Packaging without Gradle: aapt2 links the manifest against android.jar,
# javac and d8 (R8 for release) turn the player's Java (KrateActivity, the
# NativeActivity that loads libkrate_player.so, and its screens) into
# classes.dex, and each built .so goes in under lib/<abi>/ -- arm64-v8a, and
# armeabi-v7a for 32-bit phones when scripts/build-android.sh built it.
#
# Debug: zipalign and apksigner with a debug key kept in target/. Its
# network rules (android/res-debug) also let it reach a hub on this computer
# over plain http.
#
# Release, the bundle Google Play takes:
# - targetSdk and minSdk from the manifest (36 and 26); versionName is the
#   workspace version in Cargo.toml and versionCode is made from it
#   (android_version_code below), the one source for both;
# - R8 shrinks the Java side, keeping what Rust calls by name
#   (android/proguard-rules.pro), and writes mapping.txt for Play Console;
# - no debug flag and no plain-http exception (android/res only);
# - native libraries stored uncompressed and 16 KB aligned in every APK
#   Play makes from the bundle (BundleConfig: PAGE_ALIGNMENT_16K), with
#   every ELF LOAD segment 16 KB aligned (build-android.sh links them so);
#   both are checked here and the build fails if either is not;
# - signed with the upload key (jarsigner). The key is read from
#   KRATE_UPLOAD_KEYSTORE, KRATE_UPLOAD_KEY_ALIAS, KRATE_UPLOAD_STORE_PASSWORD
#   and KRATE_UPLOAD_KEY_PASSWORD, else from ~/.krate/android-upload.properties
#   (storeFile, keyAlias, storePassword, keyPassword), which
#   scripts/make-android-upload-key.sh writes. No key lives in this repo.
#
# d8 and R8 come from build-tools 35 or newer: the 34 d8 fails with an
# internal error on classes javac 21 writes. bundletool: `bundletool` on
# PATH (brew install bundletool), or BUNDLETOOL_JAR, or the copy Gradle
# keeps in ~/.gradle.
#
# Run scripts/build-android.sh first.

set -euo pipefail

cd "$(dirname "$0")/.."

MODE="${1:-debug}"
case "$MODE" in
  debug | release) ;;
  *) echo "usage: $0 [debug|release]" >&2; exit 2 ;;
esac

SDK="${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}"
BT="${BUILD_TOOLS:-$(ls -d "$SDK"/build-tools/3[5-9].* 2>/dev/null | sort -V | tail -1)}"
PLATFORM="$SDK/platforms/android-36/android.jar"
NDK_VERSION="${NDK_VERSION:-27.2.12479018}"
NDKBIN="$SDK/ndk/$NDK_VERSION/toolchains/llvm/prebuilt/darwin-x86_64/bin"
ANDROID_DIR=crates/player-android/android
JAVA_SRC=$ANDROID_DIR/java
SO=target/aarch64-linux-android/release/libkrate_player.so
SO32=target/armv7-linux-androideabi/release/libkrate_player.so
OUT=target/android
KEYSTORE="$OUT/debug.keystore"

if [ ! -f "$SO" ]; then
  echo "error: $SO not built -- run scripts/build-android.sh first" >&2
  exit 1
fi
if [ -z "${JAVA_HOME:-}" ] && command -v brew >/dev/null; then
  export JAVA_HOME="$(brew --prefix openjdk@21)/libexec/openjdk.jdk/Contents/Home"
fi
export PATH="$JAVA_HOME/bin:$PATH"
if [ -z "$BT" ] || [ ! -x "$BT/d8" ]; then
  echo "error: no build-tools 35 or newer -- sdkmanager \"build-tools;36.1.0\"" >&2
  exit 1
fi
if [ ! -f "$PLATFORM" ]; then
  echo "error: no Android 16 platform -- sdkmanager \"platforms;android-36\"" >&2
  exit 1
fi

# The one version: the workspace's, e.g. 0.6.2 or 0.6.3-rc1.
VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ -z "$VERSION" ]; then
  echo "error: no version in Cargo.toml's [workspace.package]" >&2
  exit 1
fi

# versionCode from the version: (major*10000 + minor*100 + patch)*100, plus
# the rc number, or 99 for the release itself, so 0.6.3-rc1 < 0.6.3-rc2 <
# 0.6.3 < 0.6.4-rc1. Play refuses a code it has seen, and this only grows
# as the version does.
android_version_code() {
  local v="$1" core rc=99 major minor patch
  core="${v%%-*}"
  case "$v" in *-rc*) rc="${v##*-rc}" ;; esac
  IFS=. read -r major minor patch <<<"$core"
  if ! [[ "$major$minor$patch$rc" =~ ^[0-9]+$ ]] || [ "$rc" -gt 98 ] && [ "$rc" != 99 ]; then
    echo "error: cannot make a versionCode from version $v" >&2
    return 1
  fi
  echo $(( (major * 10000 + minor * 100 + patch) * 100 + rc ))
}
CODE=$(android_version_code "$VERSION")
echo "  version $VERSION, versionCode $CODE ($MODE)"

STAGE="$OUT/stage-$MODE"
rm -rf "$STAGE"
mkdir -p "$STAGE/lib/arm64-v8a" "$STAGE/classes"
cp "$SO" "$STAGE/lib/arm64-v8a/"
LIBS=lib/arm64-v8a/libkrate_player.so
# Every ABI that was built goes in. Their build times are printed, as an
# old library left from an earlier build would put a stale Player on those
# phones (cargo leaves an up-to-date library untouched, so its age alone
# says nothing).
if [ -f "$SO32" ]; then
  mkdir -p "$STAGE/lib/armeabi-v7a"
  cp "$SO32" "$STAGE/lib/armeabi-v7a/"
  LIBS="$LIBS lib/armeabi-v7a/libkrate_player.so"
fi
for so in "$SO" "$SO32"; do
  [ -f "$so" ] && echo "  $(date -r "$so" '+%Y-%m-%d %H:%M') $so"
done

# Every LOAD segment of every native library 16 KB aligned (2**14 or more),
# which Android 15 phones with 16 KB pages need and Play requires.
check_elf_alignment() {
  local so="$1" bad
  bad=$("$NDKBIN/llvm-objdump" -p "$so" | awk '/LOAD/ { for (i = 1; i <= NF; i++) if ($i == "align") { split($(i+1), p, "\\*\\*"); if (p[2] < 14) print $(i+1) } }')
  if [ -n "$bad" ]; then
    echo "error: $so has LOAD segments aligned to $bad, under 16 KB (2**14)." >&2
    echo "  Build it again with scripts/build-android.sh, which links with -z max-page-size=16384." >&2
    return 1
  fi
  echo "  16 KB ELF alignment: $so"
}
for lib in $LIBS; do
  check_elf_alignment "$STAGE/$lib"
done

# Resources: Krate's icon (the adaptive icon, its themed monochrome layer and
# its sizes), the network rules and the backup rules. A debug build overlays
# android/res-debug (plain http to a hub on this computer).
"$BT/aapt2" compile --dir "$ANDROID_DIR/res" -o "$STAGE/res.zip"
OVERLAY=()
if [ "$MODE" = debug ]; then
  "$BT/aapt2" compile --dir "$ANDROID_DIR/res-debug" -o "$STAGE/res-debug.zip"
  OVERLAY=(-R "$STAGE/res-debug.zip")
fi
LINK=(--manifest "$ANDROID_DIR/AndroidManifest.xml" -I "$PLATFORM"
  --version-code "$CODE" --version-name "$VERSION" --replace-version
  --proguard "$STAGE/aapt2-rules.pro" --auto-add-overlay)
if [ "$MODE" = release ]; then
  # The bundle wants its resources as protocol buffers.
  "$BT/aapt2" link --proto-format -o "$STAGE/base-proto.apk" "${LINK[@]}" \
    "$STAGE/res.zip"
else
  "$BT/aapt2" link -o "$STAGE/base.apk" "${LINK[@]}" "$STAGE/res.zip" "${OVERLAY[@]}"
fi

# core-lambda-stubs: the LambdaMetafactory javac compiles a lambda
# against, which android.jar lacks; d8 and R8 then turn each lambda into a
# class.
javac -source 8 -target 8 -Xlint:-options -nowarn \
  -bootclasspath "$PLATFORM" \
  -classpath "$BT/core-lambda-stubs.jar" \
  -d "$STAGE/classes" $(find "$JAVA_SRC" -name '*.java')
(cd "$STAGE/classes" && jar cf ../classes.jar .)
mkdir -p "$STAGE/dex"
if [ "$MODE" = release ]; then
  mkdir -p "$OUT/release"
  java -cp "$BT/lib/d8.jar" com.android.tools.r8.R8 --release --min-api 26 \
    --lib "$PLATFORM" --pg-conf "$ANDROID_DIR/proguard-rules.pro" \
    --pg-conf "$STAGE/aapt2-rules.pro" --pg-map-output "$OUT/release/mapping.txt" \
    --output "$STAGE/dex" "$STAGE/classes.jar"
else
  "$BT/d8" --min-api 26 --lib "$PLATFORM" --output "$STAGE/dex" "$STAGE/classes.jar"
fi

if [ "$MODE" = debug ]; then
  cp "$STAGE/dex/classes.dex" "$STAGE/classes.dex"
  (cd "$STAGE" && zip -q base.apk classes.dex $LIBS)
  "$BT/zipalign" -f -P 16 4 "$STAGE/base.apk" "$STAGE/aligned.apk"
  if [ ! -f "$KEYSTORE" ]; then
    keytool -genkeypair -keystore "$KEYSTORE" -alias debug -keyalg RSA \
      -keysize 2048 -validity 10000 -storepass krate-debug \
      -dname "CN=Krate Debug" 2>/dev/null
  fi
  "$BT/apksigner" sign --ks "$KEYSTORE" --ks-pass pass:krate-debug \
    --out "$OUT/krate-player.apk" "$STAGE/aligned.apk"
  echo "packaged: $OUT/krate-player.apk ($LIBS)"
  exit 0
fi

# ---- release: the Android App Bundle -------------------------------------

# bundletool: on PATH, a jar named by BUNDLETOOL_JAR, or Gradle's copy with
# the libraries it needs beside it in ~/.gradle.
bundletool() {
  if type -P bundletool >/dev/null 2>&1; then
    command bundletool "$@"
  elif [ -n "${BUNDLETOOL_JAR:-}" ]; then
    java -jar "$BUNDLETOOL_JAR" "$@"
  else
    local c="$HOME/.gradle/caches/modules-2/files-2.1" cp="" a jar
    for a in com.android.tools.build/bundletool com.android.tools.build/aapt2-proto \
      com.google.guava/guava com.google.guava/failureaccess com.google.protobuf/protobuf-java \
      com.google.protobuf/protobuf-java-util com.google.dagger/dagger javax.inject/javax.inject \
      org.bitbucket.b_c/jose4j org.slf4j/slf4j-api com.google.code.gson/gson \
      com.android.tools.build/apksig com.android.tools.build/apkzlib; do
      jar=$(find "$c/$a" -name '*.jar' ! -name '*-sources.jar' ! -name '*-javadoc.jar' 2>/dev/null | sort -V | tail -1)
      if [ -z "$jar" ]; then
        echo "error: no bundletool -- brew install bundletool, or set BUNDLETOOL_JAR" >&2
        return 1
      fi
      cp="$cp:$jar"
    done
    java -cp "${cp#:}" com.android.tools.build.bundletool.BundleToolMain "$@"
  fi
}

# The base module: the manifest under manifest/, resources.pb and res/ at its
# root, the dex under dex/, the libraries under lib/.
MOD="$STAGE/module"
rm -rf "$MOD" && mkdir -p "$MOD/manifest" "$MOD/dex"
(cd "$MOD" && unzip -q ../base-proto.apk)
mv "$MOD/AndroidManifest.xml" "$MOD/manifest/AndroidManifest.xml"
cp "$STAGE/dex/"*.dex "$MOD/dex/"
cp -R "$STAGE/lib" "$MOD/lib"
(cd "$MOD" && zip -q -r ../base.zip .)

cat > "$STAGE/BundleConfig.json" <<'EOF'
{
  "optimizations": {
    "uncompressNativeLibraries": { "enabled": true, "alignment": "PAGE_ALIGNMENT_16K" },
    "splitsConfig": {
      "splitDimension": [
        { "value": "ABI" },
        { "value": "SCREEN_DENSITY" },
        { "value": "LANGUAGE" }
      ]
    }
  }
}
EOF

AAB="$OUT/release/krate-player.aab"
rm -f "$AAB" "$STAGE/unsigned.aab"
bundletool build-bundle --modules="$STAGE/base.zip" --config="$STAGE/BundleConfig.json" \
  --output="$STAGE/unsigned.aab"
bundletool validate --bundle="$STAGE/unsigned.aab" >/dev/null
if ! bundletool dump config --bundle="$STAGE/unsigned.aab" | grep -q PAGE_ALIGNMENT_16K; then
  echo "error: the bundle does not ask for 16 KB aligned native libraries" >&2
  exit 1
fi
if bundletool dump manifest --bundle="$STAGE/unsigned.aab" | grep -q 'android:debuggable="true"'; then
  echo "error: the release bundle is debuggable" >&2
  exit 1
fi

# The upload key: environment first, then ~/.krate/android-upload.properties.
PROPS="${KRATE_UPLOAD_PROPERTIES:-$HOME/.krate/android-upload.properties}"
prop() { [ -f "$PROPS" ] && sed -n "s/^$1=//p" "$PROPS" | head -1; }
UPLOAD_KEYSTORE="${KRATE_UPLOAD_KEYSTORE:-$(prop storeFile)}"
UPLOAD_ALIAS="${KRATE_UPLOAD_KEY_ALIAS:-$(prop keyAlias)}"
export KRATE_UPLOAD_STORE_PASSWORD="${KRATE_UPLOAD_STORE_PASSWORD:-$(prop storePassword)}"
export KRATE_UPLOAD_KEY_PASSWORD="${KRATE_UPLOAD_KEY_PASSWORD:-$(prop keyPassword)}"
if [ -z "$KRATE_UPLOAD_KEY_PASSWORD" ]; then
  KRATE_UPLOAD_KEY_PASSWORD="$KRATE_UPLOAD_STORE_PASSWORD"
fi
if [ -z "$UPLOAD_KEYSTORE" ] || [ ! -f "$UPLOAD_KEYSTORE" ] || [ -z "$UPLOAD_ALIAS" ] \
  || [ -z "$KRATE_UPLOAD_STORE_PASSWORD" ]; then
  cp "$STAGE/unsigned.aab" "$OUT/release/krate-player-unsigned.aab"
  echo "error: no upload key. Make one with scripts/make-android-upload-key.sh," >&2
  echo "  or set KRATE_UPLOAD_KEYSTORE, KRATE_UPLOAD_KEY_ALIAS and KRATE_UPLOAD_STORE_PASSWORD." >&2
  echo "  The unsigned bundle is at $OUT/release/krate-player-unsigned.aab." >&2
  exit 1
fi
cp "$STAGE/unsigned.aab" "$AAB"
# Passwords by environment variable, never on the command line.
jarsigner -keystore "$UPLOAD_KEYSTORE" -storepass:env KRATE_UPLOAD_STORE_PASSWORD \
  -keypass:env KRATE_UPLOAD_KEY_PASSWORD -sigalg SHA256withRSA -digestalg SHA-256 \
  "$AAB" "$UPLOAD_ALIAS" >/dev/null
# Not -strict: a self-signed upload key (every Play upload key is one) is
# "not validated by a chain" there, which Play does not ask for.
jarsigner -verify "$AAB" 2>/dev/null | grep -q "jar verified" || {
  echo "error: the signed bundle does not verify" >&2
  exit 1
}

echo "packaged: $AAB ($(du -h "$AAB" | cut -f1 | tr -d ' '), $LIBS, version $VERSION, code $CODE)"
echo "  R8 mapping for Play Console: $OUT/release/mapping.txt"
