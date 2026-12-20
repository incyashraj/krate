#!/usr/bin/env bash
#
# The parts of KratePlayer.app that do not depend on where it runs: the
# Info.plist, the home-screen icon and the loading cover's mark. Sourced by
# scripts/package-ios-sim.sh and scripts/package-ios-device.sh, so the
# simulator build is the same app as the phone build.
#
# The simulator used to get a ten-line plist of its own: no microphone,
# camera or location usage strings (iOS ends an app that asks without one,
# so Hush's voice chat closed Krate), no .krate document type (a file
# could not be opened in Krate), no krate: link scheme and no icon.
#
#   ios_app_contents OUT PLATFORM     PLATFORM: iphoneos | iphonesimulator
#
# Reads BUNDLE_ID, NAME, LANDSCAPE and FILES as the device script documents.

# The .krate file type, for both iPhone Players. The type carries the
# extension AND the media type the hub serves (application/vnd.krate, with
# the older x-krate), so an app that sends files by type -- WhatsApp,
# Telegram, Mail -- keeps it a Krate app instead of "data". A chat often
# drops the name too ("nova", 16 KB, data), so Krate also takes any file
# (public.data) as an Alternate handler, the way a file viewer does, and
# knows a .krate by its bytes once it is open (krate_bundle::looks_like_krate;
# anything else is told "This isn't a Krate app").
ios_krate_file_types() {
  printf '%s' "<key>CFBundleDocumentTypes</key><array>\
<dict><key>CFBundleTypeName</key><string>Krate app</string><key>CFBundleTypeRole</key><string>Viewer</string><key>LSHandlerRank</key><string>Owner</string><key>LSItemContentTypes</key><array><string>dev.krate.bundle</string></array></dict>\
<dict><key>CFBundleTypeName</key><string>A file that may be a Krate app</string><key>CFBundleTypeRole</key><string>Viewer</string><key>LSHandlerRank</key><string>Alternate</string><key>LSItemContentTypes</key><array><string>public.data</string></array></dict>\
</array>\
<key>UTExportedTypeDeclarations</key><array><dict><key>UTTypeIdentifier</key><string>dev.krate.bundle</string><key>UTTypeDescription</key><string>Krate app</string><key>UTTypeConformsTo</key><array><string>public.data</string></array><key>UTTypeTagSpecification</key><dict><key>public.filename-extension</key><array><string>krate</string></array><key>public.mime-type</key><array><string>application/vnd.krate</string><string>application/x-krate</string></array></dict></dict></array>"
}

ios_app_contents() {
  local out=$1 platform=$2
  local bundle_id="${BUNDLE_ID:-tech.krate.player}" name="${NAME:-Krate}"
  local version
  version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
  version=${version%%-*}

  # The home-screen icon: the desktop app's 1024 px mark on a full-bleed
  # square (iOS rounds the corners itself), compiled into an asset catalog --
  # loose PNGs were upscaled from 60 pt and showed blurry and over-cropped.
  # The mark the loading cover shows (the site's logo, transparent).
  cp docs/landing/krate-logo.png "$out/KrateMark.png"
  xcrun actool crates/player-ios/icons/Assets.xcassets --compile "$out" \
    --platform "$platform" --minimum-deployment-target 15.0 --app-icon AppIcon \
    --target-device iphone --output-partial-info-plist "${TMPDIR:-/tmp}/krate-icon.plist" >/dev/null

  local extra=""
  if [ "${LANDSCAPE:-0}" = 1 ]; then
    extra="$extra<key>UISupportedInterfaceOrientations</key><array><string>UIInterfaceOrientationLandscapeRight</string><string>UIInterfaceOrientationLandscapeLeft</string></array><key>UIRequiresFullScreen</key><true/><key>UIStatusBarHidden</key><true/><key>UIViewControllerBasedStatusBarAppearance</key><false/>"
  else
    # Every way up but upside down: the app's own view controller picks
    # portrait for its screens and landscape for a wide window (a game).
    extra="$extra<key>UISupportedInterfaceOrientations</key><array><string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationLandscapeRight</string><string>UIInterfaceOrientationLandscapeLeft</string></array><key>UIRequiresFullScreen</key><true/>"
  fi
  if [ "${FILES:-0}" = 1 ]; then
    extra="$extra<key>UIFileSharingEnabled</key><true/>"
  fi
  # Krate itself owns .krate files: "Open in Krate" from Messages, Mail,
  # AirDrop and Files. iOS copies an opened file into Documents/Inbox (not in
  # place), which is what the player reads. Same type id as the Mac app.
  # And the krate: scheme, so a hub link opens in Krate rather than Safari
  # (krate://hub.krate.tech/a/<id>, see crates/player-ios/src/main.rs).
  if [ "$bundle_id" = tech.krate.player ]; then
    extra="$extra$(ios_krate_file_types)"
    extra="$extra<key>CFBundleURLTypes</key><array><dict><key>CFBundleURLName</key><string>tech.krate.player.link</string><key>CFBundleURLSchemes</key><array><string>krate</string></array></dict></array>"
  fi
  extra="$extra<key>LSSupportsOpeningDocumentsInPlace</key><false/>"

  cat > "$out/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleExecutable</key><string>KratePlayer</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleShortVersionString</key><string>${version:-0.1.9}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>MinimumOSVersion</key><string>15.0</string>
  <key>CADisableMinimumFrameDurationOnPhone</key><true/>
  <key>UIBackgroundModes</key><array><string>audio</string></array>
  <key>UIDeviceFamily</key><array><integer>1</integer></array>
  <key>UILaunchScreen</key><dict><key>UIColorName</key><string>LaunchBackground</string></dict>
  <key>NSCameraUsageDescription</key><string>An app you opened in Krate asked to use the camera, and you allowed it on Krate's sheet. It sees through it only while it is open.</string>
  <key>NSMicrophoneUsageDescription</key><string>An app you opened in Krate asked to use the microphone, and you allowed it on Krate's sheet. It hears only while it is open.</string>
  <key>NSFaceIDUsageDescription</key><string>An app you opened in Krate asked you to prove it is you before it shows something private. Face ID answers only yes or no; the app never sees your face.</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>An app you opened in Krate asked to turn speech into text. Apple's recognizer does it, on this phone where it can.</string>
  <key>NSPhotoLibraryAddUsageDescription</key><string>An app you opened in Krate asked to add a picture to your Photos, and you allowed it on Krate's sheet. It can add pictures, never see your library.</string>
  <key>NSBluetoothAlwaysUsageDescription</key><string>An app you opened in Krate asked to reach a Bluetooth device, and you allowed it on Krate's sheet. It reaches only the device you pick.</string>
  <key>NSLocationWhenInUseUsageDescription</key><string>An app you opened in Krate asked where you are, and you allowed it on Krate's sheet. It is told only while it is open.</string>
  $extra
  <key>CFBundleIcons</key><dict>
    <key>CFBundlePrimaryIcon</key><dict>
      <key>CFBundleIconFiles</key><array><string>AppIcon60x60</string></array>
      <key>CFBundleIconName</key><string>AppIcon</string>
    </dict>
  </dict>
</dict></plist>
PLIST
}
