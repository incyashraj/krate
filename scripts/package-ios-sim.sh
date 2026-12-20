#!/usr/bin/env bash
#
# Package the iOS player for the simulator: KratePlayer.app with the same
# Info.plist, icon and document types as the phone build
# (scripts/ios-app-contents.sh), ad-hoc signed. Simulator apps need no
# certificate; a device build is scripts/package-ios-device.sh.
#
# Build first (the chrome apps with cargo component, then the player):
#   for a in krate-home krate-wall; do (cd apps/$a && cargo component build --release); done
#   RUSTC=$HOME/.rustup/toolchains/<pin>/bin/rustc cargo build --release \
#     -p krate-player-ios --target aarch64-apple-ios-sim
# Then install and open, without Simulator.app on screen:
#   xcrun simctl boot <device>; xcrun simctl install booted target/ios-sim/KratePlayer.app
#   xcrun simctl launch booted tech.krate.player
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/ios-app-contents.sh

BIN=target/aarch64-apple-ios-sim/release/krate-player-ios
OUT=target/ios-sim/KratePlayer.app
[ -f "$BIN" ] || { echo "error: build the player first" >&2; exit 1; }
rm -rf "$OUT" && mkdir -p "$OUT"
cp "$BIN" "$OUT/KratePlayer"
ios_app_contents "$OUT" iphonesimulator
codesign -s - --force "$OUT" > /dev/null 2>&1 || true
echo "packaged: $OUT"
