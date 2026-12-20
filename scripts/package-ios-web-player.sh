#!/usr/bin/env bash
#
# Build the App Store form of the Krate Player (IC-1015): the web Player in
# WebKit, as a guideline 4.7 mini-app host (crates/player-ios-web).
#
#   scripts/package-ios-web-player.sh sim      # target/ios-web-sim/KratePlayer.app
#   scripts/package-ios-web-player.sh device   # target/ios-web/KratePlayer.app, unsigned
#
# BUNDLE_ID (default tech.krate.player) names the app; a simulator check can
# install it beside the native Player under another id. A device build is
# signed in Xcode's Organizer or with codesign and the team's App Store
# profile, which must carry the Associated Domains entitlement written
# beside it (KratePlayer.entitlements): applinks for krate.tech and
# hub.krate.tech. The hub serves the matching apple-app-site-association
# once APPLE_TEAM_ID is set (cloud/worker/src/app-links.js).
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/ios-app-contents.sh

case "${1:-sim}" in
  sim) SDK=iphonesimulator TARGET=arm64-apple-ios17.0-simulator OUT=target/ios-web-sim/KratePlayer.app PLATFORM=iphonesimulator ;;
  device) SDK=iphoneos TARGET=arm64-apple-ios17.0 OUT=target/ios-web/KratePlayer.app PLATFORM=iphoneos ;;
  *) echo "usage: $0 sim|device" >&2; exit 2 ;;
esac
BUNDLE_ID="${BUNDLE_ID:-tech.krate.player}"

rm -rf "$OUT" && mkdir -p "$OUT"
# A simulator build carries its entitlements inside the binary, as Xcode
# links them: an app identifier and a keychain group. Without them the
# Keychain refuses the sign-in token and the Player forgets the account at
# every launch, which no phone build does.
LINK=""
if [ "$PLATFORM" = iphonesimulator ]; then
  SIMENT="$OUT/../KratePlayer-sim.entitlements"
  cat > "$SIMENT" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>application-identifier</key>
  <string>SIMULATOR.$BUNDLE_ID</string>
  <key>keychain-access-groups</key>
  <array>
    <string>SIMULATOR.$BUNDLE_ID</string>
  </array>
</dict>
</plist>
EOF
  LINK="-Xlinker -sectcreate -Xlinker __TEXT -Xlinker __entitlements -Xlinker $SIMENT"
fi
# shellcheck disable=SC2086
xcrun -sdk "$SDK" swiftc -O -target "$TARGET" -o "$OUT/KratePlayer" $LINK \
  crates/player-ios-web/main.swift crates/player-ios-web/Store.swift crates/player-ios-web/Onboarding.swift crates/player-ios-web/Motion.swift 2>&1 | grep -v "^$" || true
[ -x "$OUT/KratePlayer" ] || { echo "error: the Swift build failed" >&2; exit 1; }

# The same plist, icon and document types as the native Player, then what
# this form adds: its own bundle id and local networking for a hub on this
# computer. A .krate received in a chat opens here too: the Player knows it
# by its bytes and runs it from the hub by its hash, so only an app the
# hub has checked runs (crates/player-ios-web/main.swift, openFile).
ios_app_contents "$OUT" "$PLATFORM"
P=/usr/libexec/PlistBuddy
$P -c "Set :CFBundleIdentifier $BUNDLE_ID" "$OUT/Info.plist"
$P -c "Set :CFBundleExecutable KratePlayer" "$OUT/Info.plist"
$P -c "Delete :NSAppTransportSecurity" "$OUT/Info.plist" 2>/dev/null || true
$P -c "Add :NSAppTransportSecurity dict" "$OUT/Info.plist"
$P -c "Add :NSAppTransportSecurity:NSAllowsLocalNetworking bool true" "$OUT/Info.plist"
$P -c "Delete :UIFileSharingEnabled" "$OUT/Info.plist" 2>/dev/null || true
# A sign-in from the Account tab comes back to krate-player://signed-in
# (the hub's `from=phone` delivery, cloud/worker/src/index.js deliver).
$P -c "Add :CFBundleURLTypes:1 dict" "$OUT/Info.plist"
$P -c "Add :CFBundleURLTypes:1:CFBundleURLName string tech.krate.player.signed-in" "$OUT/Info.plist"
$P -c "Add :CFBundleURLTypes:1:CFBundleURLSchemes array" "$OUT/Info.plist"
$P -c "Add :CFBundleURLTypes:1:CFBundleURLSchemes:0 string krate-player" "$OUT/Info.plist"
# The scene life cycle: apps built with the iOS 26 SDK that do not adopt it
# are refused at launch. main.swift's KrateSceneDelegate owns the window.
$P -c "Delete :UIApplicationSceneManifest" "$OUT/Info.plist" 2>/dev/null || true
$P -c "Add :UIApplicationSceneManifest dict" "$OUT/Info.plist"
$P -c "Add :UIApplicationSceneManifest:UIApplicationSupportsMultipleScenes bool false" "$OUT/Info.plist"
$P -c "Add :UIApplicationSceneManifest:UISceneConfigurations dict" "$OUT/Info.plist"
$P -c "Add :UIApplicationSceneManifest:UISceneConfigurations:UIWindowSceneSessionRoleApplication array" "$OUT/Info.plist"
$P -c "Add :UIApplicationSceneManifest:UISceneConfigurations:UIWindowSceneSessionRoleApplication:0 dict" "$OUT/Info.plist"
$P -c "Add :UIApplicationSceneManifest:UISceneConfigurations:UIWindowSceneSessionRoleApplication:0:UISceneConfigurationName string Default" "$OUT/Info.plist"
$P -c "Add :UIApplicationSceneManifest:UISceneConfigurations:UIWindowSceneSessionRoleApplication:0:UISceneDelegateClassName string KrateSceneDelegate" "$OUT/Info.plist"

cat > "$OUT/../KratePlayer.entitlements" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.developer.associated-domains</key>
  <array>
    <string>applinks:krate.tech</string>
    <string>applinks:hub.krate.tech</string>
  </array>
  <key>com.apple.developer.applesignin</key>
  <array>
    <string>Default</string>
  </array>
</dict>
</plist>
EOF
if [ "$PLATFORM" = iphonesimulator ]; then
  codesign -s - --force "$OUT" > /dev/null 2>&1 || true
fi
# The Xcode project (crates/player-ios-web/xcode, for Run on a phone and
# Archive for TestFlight) carries its own Info.plist, with Xcode's build
# variables where this one has values. Everything else must be this app's:
# a key changed in ios-app-contents.sh and not there fails here, by name.
XPLIST="crates/player-ios-web/xcode/Info.plist"
if [ -f "$XPLIST" ]; then
  drift=$(/usr/bin/python3 - "$OUT/Info.plist" "$XPLIST" <<'PY'
import plistlib, sys
built, xcode = (plistlib.load(open(p, "rb")) for p in sys.argv[1:3])
own = {"CFBundleExecutable", "CFBundleIdentifier", "CFBundleShortVersionString", "CFBundleVersion",
       "CFBundleIcons", "MinimumOSVersion", "UIDeviceFamily", "CFBundleSupportedPlatforms", "DTPlatformName"}
keys = (set(built) | set(xcode)) - own
print(" ".join(sorted(k for k in keys if built.get(k) != xcode.get(k))))
PY
)
  if [ -n "$drift" ]; then
    echo "error: crates/player-ios-web/xcode/Info.plist differs from the packaged app in:$drift" >&2
    echo "       copy those keys from $OUT/Info.plist" >&2
    exit 1
  fi
fi
echo "packaged: $OUT ($BUNDLE_ID)"
