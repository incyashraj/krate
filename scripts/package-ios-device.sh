#!/usr/bin/env bash
#
# Package and install the iOS player on a real, personally-owned iPhone,
# signed with a free personal team. No paid account needed; the signature
# lasts 7 days and then the app must be reinstalled.
#
# One-time setup (the human's part -- these steps need an Apple ID and a
# password, so no script can do them):
#
#   1. sudo xcode-select -s /Applications/Xcode.app/Contents/Developer
#   2. Xcode > Settings > Accounts > add your Apple ID (a "Personal Team"
#      appears).
#   3. Make a throwaway iOS App project in Xcode with bundle identifier
#      tech.krate.player, team = your Personal Team, plug in the iPhone,
#      run it once on the device. That single run makes Xcode mint the
#      signing certificate, register the device, and write a provisioning
#      profile -- the two artifacts this script reuses.
#   4. On the iPhone: Settings > Privacy & Security > Developer Mode > on
#      (reboots), and trust the computer when asked.
#
# Then:
#   IDENTITY="Apple Development: you@example.com (TEAMID123)" \
#   PROFILE=/path/to/embedded.mobileprovision \
#   scripts/package-ios-device.sh
#
# A wrapper -- one app carried as native code (see crates/player-ios/build.rs)
# -- gets its own identity on the home screen:
#   BUNDLE_ID=tech.krate.cs NAME="Counter-Strike" LANDSCAPE=1 FILES=1
# LANDSCAPE=1 holds the app sideways (games); FILES=1 shows its folder in
# the Files app and Finder, so a person can bring the app's data.
#
# Find the identity name:  security find-identity -v -p codesigning
# Find the profile: ~/Library/Developer/Xcode/DerivedData/<throwaway>/
#   Build/Products/Debug-iphoneos/<app>.app/embedded.mobileprovision
# (or ~/Library/MobileDevice/Provisioning Profiles/, newest file)

set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/ios-app-contents.sh

BIN=target/aarch64-apple-ios/release/krate-player-ios
OUT=target/ios-device/KratePlayer.app
BUNDLE_ID="${BUNDLE_ID:-tech.krate.player}"
NAME="${NAME:-Krate}"
: "${IDENTITY:?set IDENTITY to your Apple Development signing identity}"
: "${PROFILE:?set PROFILE to the .mobileprovision path}"
[ -f "$BIN" ] || { echo "error: build the device binary first:
  cargo build --release -p krate-player-ios --target aarch64-apple-ios" >&2; exit 1; }

rm -rf "$OUT" && mkdir -p "$OUT"
cp "$BIN" "$OUT/KratePlayer"
cp "$PROFILE" "$OUT/embedded.mobileprovision"
ios_app_contents "$OUT" iphoneos

# The entitlements must match what the provisioning profile grants; the
# minimal personal-team set is the application identifier and team id,
# extracted straight from the profile so they cannot disagree.
security cms -D -i "$PROFILE" > /tmp/krate-profile.plist
/usr/libexec/PlistBuddy -x -c 'Print :Entitlements' /tmp/krate-profile.plist \
  > /tmp/krate-entitlements.plist
# A team's wildcard profile grants "TEAMID.*"; the app is signed for one id.
TEAM=$(/usr/libexec/PlistBuddy -c 'Print :Entitlements:com.apple.developer.team-identifier' /tmp/krate-profile.plist)
/usr/libexec/PlistBuddy -c "Set :application-identifier $TEAM.$BUNDLE_ID" /tmp/krate-entitlements.plist
/usr/libexec/PlistBuddy -c 'Delete :keychain-access-groups' /tmp/krate-entitlements.plist 2>/dev/null || true
codesign --force --sign "$IDENTITY" \
  --entitlements /tmp/krate-entitlements.plist "$OUT"
echo "signed: $OUT"

# Install over USB (or trusted Wi-Fi). devicectl ships with Xcode 15+.
# The UUID column, not the model column: device names contain spaces, so
# field splitting lies. The identifier is the only 36-char hex-dash token.
# With several iPhones paired, guessing installed onto somebody else's
# phone once -- so multiple matches now require an explicit DEVICE=<uuid>.
# A phone in use over USB lists as "connected", one in reach as "available
# (paired)": both take an install. Finding none must not end the script
# under `set -e` -- it did, silently, right after "signed", so a named
# DEVICE was never installed to (2026-10-11).
FOUND=$(xcrun devicectl list devices 2>/dev/null \
  | grep -E 'available \(paired\)|connected' | grep iPhone \
  | grep -oE '[0-9A-F]{8}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{12}' || true)
COUNT=$(echo "$FOUND" | grep -c . || true)
if [ -z "${DEVICE:-}" ] && [ "$COUNT" -gt 1 ]; then
  echo "several iPhones are paired; pick one and rerun with DEVICE=<uuid>:" >&2
  xcrun devicectl list devices | grep -E 'available \(paired\)|connected' | grep iPhone >&2
  exit 1
fi
DEVICE="${DEVICE:-$(echo "$FOUND" | head -1)}"
if [ -n "${DEVICE:-}" ]; then
  xcrun devicectl device install app --device "$DEVICE" "$OUT"
  echo "installed on $DEVICE -- the Krate icon is on your home screen"
else
  echo "no iPhone found; plug it in and rerun, or install manually:"
  echo "  xcrun devicectl device install app --device <id> $OUT"
fi
