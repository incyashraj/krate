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
#
# Since IC-1019 the app also carries the Recently opened widget
# (PlugIns/KrateWidgets.appex, crates/player-ios-web/widget) and the App
# Intents metadata for Siri and Shortcuts. The Player and the widget share
# the App Group group.tech.krate.player; a device build's two signatures
# each need it (KratePlayer.entitlements, KrateWidgets.entitlements).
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
  SIMENT="$PWD/$OUT/../KratePlayer-sim.entitlements"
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
  <key>com.apple.security.application-groups</key>
  <array>
    <string>group.tech.krate.player</string>
  </array>
</dict>
</plist>
EOF
  LINK="-Xlinker -sectcreate -Xlinker __TEXT -Xlinker __entitlements -Xlinker $SIMENT"
  WIDGETENT="$OUT/../KrateWidgets-sim.entitlements"
  cat > "$WIDGETENT" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>application-identifier</key>
  <string>SIMULATOR.$BUNDLE_ID.widgets</string>
  <key>com.apple.security.application-groups</key>
  <array>
    <string>group.tech.krate.player</string>
  </array>
</dict>
</plist>
EOF
  WIDGETLINK="-Xlinker -sectcreate -Xlinker __TEXT -Xlinker __entitlements -Xlinker $WIDGETENT"
fi
# The Swift files: the same list the Xcode project's Krate target compiles.
SOURCES="main.swift Store.swift Onboarding.swift Motion.swift Notify.swift Reach.swift"
# Whole-module, with the constant values App Intents reads (Siri's and the
# Shortcuts app's "Open <app> in Krate", IC-1019), the way Xcode builds it.
BUILD="$(cd "$(dirname "$OUT")" && pwd)/KratePlayer-build"
rm -rf "$BUILD" && mkdir -p "$BUILD"
printf '%s' '["AnyResolverProviding","AppEntity","AppEnum","AppExtension","AppIntent","AppIntentsPackage","AppShortcutProviding","AppShortcutsProvider","AppUnionValue","AppUnionValueCasesProviding","DynamicMigration_v1","DynamicOptionsProvider","EntityQuery","ExtensionPointDefining","IntentValueQuery","Resolver","StaticMigration_v1","TransientEntity","_AssistantIntentsProvider","_GenerativeFunctionExtractable","_IntentValueRepresentable"]' > "$BUILD/protocols.json"
FILES=""
for f in $SOURCES; do FILES="$FILES $PWD/crates/player-ios-web/$f"; done
printf '%s\n' $FILES > "$BUILD/sources.list"
BIN="$(cd "$OUT" && pwd)/KratePlayer"
# shellcheck disable=SC2086
(cd "$BUILD" && xcrun -sdk "$SDK" swiftc -O -wmo -target "$TARGET" -module-name KratePlayer -o "$BIN" $LINK \
  -emit-const-values -const-gather-protocols-list "$BUILD/protocols.json" $FILES) 2>&1 | grep -v "^$" || true
[ -x "$OUT/KratePlayer" ] || { echo "error: the Swift build failed" >&2; exit 1; }
find "$BUILD" "$OUT" -maxdepth 1 -name '*.swiftconstvalues' > "$BUILD/constvalues.list"
[ -s "$BUILD/constvalues.list" ] || { echo "error: no App Intents constant values were written" >&2; exit 1; }
xcrun appintentsmetadataprocessor --toolchain-dir "$(xcode-select -p)/Toolchains/XcodeDefault.xctoolchain" --module-name KratePlayer \
  --sdk-root "$(xcrun -sdk "$SDK" --show-sdk-path)" --xcode-version "$(xcodebuild -version | awk '/Build version/ {print $3}')" \
  --platform-family iOS --deployment-target 17.0 --bundle-identifier "$BUNDLE_ID" --output "$OUT" --target-triple "$TARGET" \
  --binary-file "$OUT/KratePlayer" --source-file-list "$BUILD/sources.list" --swift-const-vals-list "$BUILD/constvalues.list" \
  --compile-time-extraction --deployment-aware-processing --no-app-shortcuts-localization 2>&1 | grep -v "Starting App Intents" || true
rm -f "$OUT"/*.swiftconstvalues
[ -d "$OUT/Metadata.appintents" ] || { echo "error: App Intents metadata was not written" >&2; exit 1; }

# The widget (crates/player-ios-web/widget): an app extension in PlugIns,
# linked the way Xcode links one, sharing the App Group with the Player.
APPEX="$OUT/PlugIns/KrateWidgets.appex"
mkdir -p "$APPEX"
# shellcheck disable=SC2086
xcrun -sdk "$SDK" swiftc -O -wmo -target "$TARGET" -module-name KrateWidgets -application-extension -parse-as-library \
  -Xlinker -e -Xlinker _NSExtensionMain ${WIDGETLINK:-} -o "$APPEX/KrateWidgets" crates/player-ios-web/widget/Widgets.swift 2>&1 | grep -v "^$" || true
[ -x "$APPEX/KrateWidgets" ] || { echo "error: the widget build failed" >&2; exit 1; }
cp crates/player-ios-web/widget/Info.plist "$APPEX/Info.plist"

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
# Background refresh for the Player's own notifications (IC-1019: a new
# version of a Library app, a listing decision), Notify.swift's Watch.
$P -c "Add :UIBackgroundModes:1 string fetch" "$OUT/Info.plist"
$P -c "Add :BGTaskSchedulerPermittedIdentifiers array" "$OUT/Info.plist"
$P -c "Add :BGTaskSchedulerPermittedIdentifiers:0 string tech.krate.player.refresh" "$OUT/Info.plist"
# The widget's plist, with the values Xcode fills in.
WP="$APPEX/Info.plist"
$P -c "Set :CFBundleExecutable KrateWidgets" "$WP"
$P -c "Set :CFBundleIdentifier $BUNDLE_ID.widgets" "$WP"
$P -c "Set :CFBundleShortVersionString $($P -c "Print :CFBundleShortVersionString" "$OUT/Info.plist")" "$WP"
$P -c "Set :CFBundleVersion $($P -c "Print :CFBundleVersion" "$OUT/Info.plist")" "$WP"
$P -c "Add :MinimumOSVersion string 17.0" "$WP"
$P -c "Add :CFBundleSupportedPlatforms array" "$WP"
$P -c "Add :CFBundleSupportedPlatforms:0 string $([ "$PLATFORM" = iphonesimulator ] && echo iPhoneSimulator || echo iPhoneOS)" "$WP"
$P -c "Add :UIDeviceFamily array" "$WP"
$P -c "Add :UIDeviceFamily:0 integer 1" "$WP"
$P -c "Add :DTPlatformName string $PLATFORM" "$WP"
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

# Siri's phrases for the App Shortcuts, as Xcode's build writes them.
xcrun appintentsnltrainingprocessor --infoplist-path "$OUT/Info.plist" --temp-dir-path "$BUILD/ssu" \
  --bundle-id "$BUNDLE_ID" --product-path "$OUT" --extracted-metadata-path "$OUT/Metadata.appintents" \
  --source-file "$OUT/Info.plist" --archive-ssu-assets > "$BUILD/ssu.log" 2>&1 || true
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
  <key>com.apple.security.application-groups</key>
  <array>
    <string>group.tech.krate.player</string>
  </array>
</dict>
</plist>
EOF
# The widget's own, for signing PlugIns/KrateWidgets.appex first.
cp crates/player-ios-web/widget/KrateWidgets.entitlements "$OUT/../KrateWidgets.entitlements"
if [ "$PLATFORM" = iphonesimulator ]; then
  codesign -s - --force "$APPEX" > /dev/null 2>&1 || true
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
