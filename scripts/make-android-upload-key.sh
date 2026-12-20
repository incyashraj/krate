#!/usr/bin/env bash
#
# Make Krate's Google Play upload key, once, on your own machine.
#
#   scripts/make-android-upload-key.sh
#
# Google Play signs the apps people install with its own key (Play App
# Signing). This is the other key: the one you sign each bundle with before
# you upload it, so Play knows it came from you. If it is ever lost, Play
# Console can reset it (Test and release > App integrity > Upload key
# certificate > Request upload key reset), but that takes days, so back it up.
#
# keytool asks for the password itself: you type it, nothing here sees it,
# and it never lands in your shell history. The keystore goes in
# ~/.krate/android-upload.jks, and ~/.krate/android-upload.properties tells
# scripts/package-android.sh release where it is. Both stay on this
# machine, outside the repo.
set -euo pipefail

DIR="$HOME/.krate"
KEYSTORE="$DIR/android-upload.jks"
PROPS="$DIR/android-upload.properties"
ALIAS="krate-upload"

if [ -z "${JAVA_HOME:-}" ] && command -v brew >/dev/null; then
  JAVA_HOME="$(brew --prefix openjdk@21 2>/dev/null)/libexec/openjdk.jdk/Contents/Home"
fi
KEYTOOL="${JAVA_HOME:+$JAVA_HOME/bin/}keytool"
command -v "$KEYTOOL" >/dev/null || { echo "error: no keytool -- brew install openjdk@21" >&2; exit 1; }

if [ -e "$KEYSTORE" ]; then
  echo "There is already an upload key at $KEYSTORE. Nothing was changed."
  echo "Its fingerprint:"
  "$KEYTOOL" -list -v -keystore "$KEYSTORE" -alias "$ALIAS" | grep -E "SHA256:" || true
  exit 0
fi

mkdir -p "$DIR"
chmod 700 "$DIR"

echo "Making Krate's upload key. keytool will ask for a password twice:"
echo "pick a long one and keep it in your password manager."
echo
"$KEYTOOL" -genkeypair -v \
  -keystore "$KEYSTORE" -storetype PKCS12 \
  -alias "$ALIAS" -keyalg RSA -keysize 4096 -validity 10000 \
  -dname "CN=Krate, O=Krate, C=CH"
chmod 600 "$KEYSTORE"

echo
read -r -s -p "Type the same password once more, so package-android.sh can sign with it: " PASS
echo
if ! "$KEYTOOL" -list -keystore "$KEYSTORE" -storepass:env PASS >/dev/null 2>&1; then
  # keytool -storepass:env reads the variable by name.
  export PASS
  if ! "$KEYTOOL" -list -keystore "$KEYSTORE" -storepass:env PASS >/dev/null 2>&1; then
    echo "That password does not open the key. The key is made; write the properties file by hand:" >&2
    echo "  $PROPS with storeFile, keyAlias, storePassword and keyPassword lines." >&2
    exit 1
  fi
fi
umask 077
cat > "$PROPS" <<EOF
storeFile=$KEYSTORE
keyAlias=$ALIAS
storePassword=$PASS
keyPassword=$PASS
EOF
chmod 600 "$PROPS"
unset PASS

echo
echo "Done. Your upload key is $KEYSTORE"
echo "Its SHA-256 fingerprint (Play Console shows the same one under App integrity):"
"$KEYTOOL" -list -v -keystore "$KEYSTORE" -alias "$ALIAS" \
  -storepass "$(sed -n 's/^storePassword=//p' "$PROPS")" | grep -E "SHA256:"
echo
echo "Back up both files now, somewhere other than this Mac (your password"
echo "manager takes attachments):"
echo "  $KEYSTORE"
echo "  $PROPS"
echo
echo "Then build the bundle: scripts/build-android.sh && scripts/package-android.sh release"
