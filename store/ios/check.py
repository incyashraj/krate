#!/usr/bin/env python3
"""What App Store Connect and App Review check on the iPhone Player that a
machine can check here, before an upload:

  - each bundle (the app and the widget) has a privacy manifest, says it
    does no tracking, and declares every required-reason API its own Swift
    calls, with a reason Apple lists for it;
  - every permission WebKit can ask the iPhone for has a usage string that
    says what and why, and no usage string is left for something no path
    asks for (Bluetooth, Face ID, contacts...);
  - the plist's other review keys: export compliance, background modes
    that each have a feature, no arbitrary loads, the refresh task named
    the way the Swift registers it;
  - no private-API patterns in the Swift;
  - the entitlements: universal links on the hub, the App Group in both,
    Sign in with Apple;
  - Krate's own age rating in the code is the one age-rating.md answers;
  - listing.md's fields within Apple's limits, with no prices in the name,
    subtitle or keywords, and no em or en dashes in any copy here;
  - with a device build present (scripts/package-ios-web-player.sh device),
    that the App Store build carries neither the testing hub nor the app
    notification bridge (guideline 2.3.1 and 4.7.2).

  python3 store/ios/check.py              exits 1 on anything wrong
  python3 store/ios/check.py --online     also reads the hub's live
                                          apple-app-site-association
  python3 store/ios/check.py --self-test  proves each scanner bites
"""
import json
import plistlib
import re
import sys
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SRC = ROOT / "crates" / "player-ios-web"
APP_SWIFT = ["main.swift", "Store.swift", "Onboarding.swift", "Motion.swift", "Notify.swift", "Reach.swift"]
WIDGET_SWIFT = ["widget/Widgets.swift"]
TEAM = "DBYD4AW5Q8"
BUNDLE = "tech.krate.player"

# Apple's required-reason API categories, the calls that put code in each
# (developer.apple.com/documentation/bundleresources/describing-use-of-required-reason-api),
# and the reasons an app (not an SDK) may give. CACurrentMediaTime reads
# mach_absolute_time, so it is counted as boot time too.
REQUIRED_REASON = {
    "NSPrivacyAccessedAPICategoryUserDefaults": (
        [r"\bUserDefaults\b", r"NSUserDefaults"], {"CA92.1", "1C8F.1", "AC6B.1"}),
    "NSPrivacyAccessedAPICategoryFileTimestamp": (
        [r"\.creationDate\b", r"\.modificationDate\b", r"creationDateKey", r"contentModificationDateKey",
         r"FileAttributeKey\.(creationDate|modificationDate)", r"\bgetattrlist", r"\b[fl]?stat\(", r"\bfstatat\("],
        {"DDA9.1", "C617.1", "3B52.1"}),
    "NSPrivacyAccessedAPICategorySystemBootTime": (
        [r"\bsystemUptime\b", r"\bmach_absolute_time\b", r"\bCACurrentMediaTime\b"], {"35F9.1", "8FFB.1", "3D61.1"}),
    "NSPrivacyAccessedAPICategoryDiskSpace": (
        [r"volumeAvailableCapacity", r"volumeTotalCapacity", r"systemFreeSize", r"\.systemSize\b",
         r"\bstatv?fs\(", r"\bfstatv?fs\("], {"85F4.1", "E174.1", "7D9E.1", "B728.1"}),
    "NSPrivacyAccessedAPICategoryActiveKeyboards": (
        [r"\bactiveInputModes\b"], {"3EC4.1", "54BD.1"}),
}

# What a review scan reads as private API or a way around review.
PRIVATE = [
    (r"NSSelectorFromString\(", "a selector made from a string"),
    (r"NSClassFromString\(", "a class looked up by name"),
    (r"method_exchangeImplementations|class_replaceMethod|method_setImplementation", "method swizzling"),
    (r"\bdlopen\(|\bdlsym\(", "loading code by name"),
    (r"perform\(\s*Selector\(", "a selector performed by name"),
    (r"(value|setValue)\([^)]*forKey(Path)?:\s*\"_", "an underscored key"),
    (r"#selector\(\s*_|@objc\(_", "an underscored selector"),
    (r"\"(App-Prefs|prefs):", "an undocumented Settings URL scheme"),
    (r"\"_UI[A-Za-z]+\"", "a private UIKit class name"),
    (r"UIGetScreenImage|GSEvent|SBApplication", "a private system call"),
]

# Usage strings: what WebKit can ask the iPhone for on an app's behalf
# (getUserMedia, geolocation, Save to Photos, speech), and what nothing
# here can ask for, so it must not carry a string.
NEEDED = ["NSCameraUsageDescription", "NSMicrophoneUsageDescription", "NSLocationWhenInUseUsageDescription",
          "NSPhotoLibraryAddUsageDescription", "NSSpeechRecognitionUsageDescription"]
UNUSED = ["NSBluetoothAlwaysUsageDescription", "NSBluetoothPeripheralUsageDescription", "NSFaceIDUsageDescription",
          "NSContactsUsageDescription", "NSCalendarsUsageDescription", "NSRemindersUsageDescription",
          "NSPhotoLibraryUsageDescription", "NSMotionUsageDescription", "NSHealthShareUsageDescription",
          "NSHealthUpdateUsageDescription", "NSLocationAlwaysAndWhenInUseUsageDescription",
          "NSUserTrackingUsageDescription", "NFCReaderUsageDescription", "NSHomeKitUsageDescription"]

# App Store Connect's field limits (characters; keywords count bytes).
LIMITS = {"Name": 30, "Subtitle": 30, "Promotional text": 170, "Description": 4000, "Keywords": 100,
          "What's New": 4000}
DASHES = ["\u2014", "\u2013"]
PRICE = re.compile(r"\bfree\b|\$|€|£|\bprice|\bsale\b|\bdiscount", re.I)


def strip_comments(text):
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    return "\n".join(re.sub(r"//.*$", "", line) for line in text.splitlines())


def used_categories(sources):
    code = "\n".join(strip_comments(s) for s in sources)
    return {cat for cat, (pats, _) in REQUIRED_REASON.items() if any(re.search(p, code) for p in pats)}


def private_hits(source):
    code = strip_comments(source)
    return [why for pat, why in PRIVATE if re.search(pat, code)]


def manifest_problems(manifest, used):
    out = []
    if manifest.get("NSPrivacyTracking") is not False:
        out.append("NSPrivacyTracking is not false")
    if manifest.get("NSPrivacyTrackingDomains"):
        out.append("NSPrivacyTrackingDomains is not empty")
    declared = {}
    for e in manifest.get("NSPrivacyAccessedAPITypes", []):
        declared[e.get("NSPrivacyAccessedAPIType")] = set(e.get("NSPrivacyAccessedAPITypeReasons", []))
    for cat in sorted(used):
        if cat not in declared:
            out.append(f"{cat} is used and not declared")
        elif not declared[cat] or not declared[cat] <= REQUIRED_REASON[cat][1]:
            out.append(f"{cat} declares reasons {sorted(declared[cat])}, not ones Apple lists for an app")
    for cat in sorted(set(declared) - used):
        out.append(f"{cat} is declared but no code here calls it")
    for e in manifest.get("NSPrivacyCollectedDataTypes", []):
        if e.get("NSPrivacyCollectedDataTypeTracking") is not False:
            out.append(f"{e.get('NSPrivacyCollectedDataType')} is marked as tracking")
        if not e.get("NSPrivacyCollectedDataTypePurposes"):
            out.append(f"{e.get('NSPrivacyCollectedDataType')} has no purpose")
    return out


def listing_fields(text):
    out = {}
    for name in LIMITS:
        m = re.search(r"## " + re.escape(name) + r"\b.*?\n```\n(.*?)\n```", text, re.S)
        if not m:
            sys.exit(f"listing.md has no {name} block")
        out[name] = m.group(1)
    return out


class Report:
    def __init__(self):
        self.bad = False

    def say(self, ok, words):
        self.bad |= not ok
        print(f"{'ok ' if ok else 'BAD'} {words}")


def check(online):
    r = Report()
    app_src = [(SRC / f).read_text() for f in APP_SWIFT]
    widget_src = [(SRC / f).read_text() for f in WIDGET_SWIFT]

    # Privacy manifests.
    for name, path, sources in [("app", SRC / "xcode" / "PrivacyInfo.xcprivacy", app_src),
                                ("widget", SRC / "widget" / "PrivacyInfo.xcprivacy", widget_src)]:
        if not path.exists():
            r.say(False, f"{name} privacy manifest: {path.relative_to(ROOT)} is missing")
            continue
        used = used_categories(sources)
        problems = manifest_problems(plistlib.load(open(path, "rb")), used)
        r.say(not problems, f"{name} privacy manifest ({', '.join(c.split('Category')[1] for c in sorted(used)) or 'no required-reason APIs'})"
              + "".join(f"\n      {p}" for p in problems))
    pbx = (SRC / "xcode" / "Krate.xcodeproj" / "project.pbxproj").read_text()
    r.say(pbx.count("PrivacyInfo.xcprivacy in Resources */,") == 2, "both privacy manifests are in the Xcode targets' resources")
    pkg = (ROOT / "scripts" / "package-ios-web-player.sh").read_text()
    r.say("PrivacyInfo.xcprivacy" in pkg and pkg.count("PrivacyInfo.xcprivacy") >= 2, "the package script copies both privacy manifests")

    # The plist the Xcode project builds (the App Store upload).
    plist = plistlib.load(open(SRC / "xcode" / "Info.plist", "rb"))
    for key in NEEDED:
        words = plist.get(key, "")
        r.say(len(words) >= 60 and "Krate" in words, f"{key}: {'says what and why' if words else 'missing'}")
    left = [k for k in UNUSED if k in plist]
    r.say(not left, "no usage string for something nothing asks for" + (f": {left}" if left else ""))
    r.say(plist.get("ITSAppUsesNonExemptEncryption") is False, "ITSAppUsesNonExemptEncryption is false (system encryption only)")
    modes = plist.get("UIBackgroundModes", [])
    r.say(set(modes) <= {"fetch"}, f"background modes {modes}: each has a feature (fetch: Notify.swift Watch)")
    task = re.search(r'static let task = "([^"]+)"', (SRC / "Notify.swift").read_text())
    r.say(bool(task) and plist.get("BGTaskSchedulerPermittedIdentifiers") == [task.group(1)],
          "BGTaskSchedulerPermittedIdentifiers is the task the Swift registers")
    ats = plist.get("NSAppTransportSecurity", {})
    r.say(not ats.get("NSAllowsArbitraryLoads") and not ats.get("NSAllowsArbitraryLoadsInWebContent"), "no arbitrary loads")
    r.say("UILaunchScreen" in plist, "a launch screen")

    # Private API.
    for f, s in zip(APP_SWIFT + WIDGET_SWIFT, app_src + widget_src):
        hits = private_hits(s)
        r.say(not hits, f"no private-API patterns in {f}" + (f": {hits}" if hits else ""))

    # Entitlements.
    ent = plistlib.load(open(SRC / "xcode" / "Krate.entitlements", "rb"))
    wid = plistlib.load(open(SRC / "widget" / "KrateWidgets.entitlements", "rb"))
    r.say("applinks:hub.krate.tech" in ent.get("com.apple.developer.associated-domains", []), "universal links on hub.krate.tech")
    group = "group.tech.krate.player"
    r.say(group in ent.get("com.apple.security.application-groups", []) and group in wid.get("com.apple.security.application-groups", []),
          "the App Group in the app and the widget")
    r.say(ent.get("com.apple.developer.applesignin") == ["Default"], "Sign in with Apple (guideline 4.8)")

    # Age rating: the code and the answer sheet agree.
    rating = re.search(r"static let storeRating = (\d+)", app_src[0])
    sheet = re.search(r"Krate's age rating: \*\*(\d+)\+\*\*", (HERE / "age-rating.md").read_text())
    r.say(bool(rating and sheet) and rating.group(1) == sheet.group(1),
          f"Settings.storeRating ({rating and rating.group(1)}+) is age-rating.md's ({sheet and sheet.group(1)}+)")

    # The listing and every page of copy here.
    for name, value in listing_fields((HERE / "listing.md").read_text()).items():
        n = len(value.encode()) if name == "Keywords" else len(value)
        r.say(n <= LIMITS[name], f"{name}: {n}/{LIMITS[name]}")
        if name in ("Name", "Subtitle", "Keywords"):
            r.say(not PRICE.search(value), f"{name} carries no price words (2.3.7)")
    notes = re.search(r"## Notes \(4000\)\n\n```\n(.*?)\n```", (HERE / "review-notes.md").read_text(), re.S)
    r.say(bool(notes) and len(notes.group(1)) <= 4000, f"review notes: {len(notes.group(1)) if notes else 'missing'}/4000")
    for md in sorted(HERE.glob("*.md")):
        t = md.read_text()
        r.say(not any(d in t for d in DASHES), f"{md.name} has no em or en dash")

    # The App Store build itself, when one is here.
    binary = ROOT / "target" / "ios-web" / "KratePlayer.app" / "KratePlayer"
    if binary.exists():
        blob = binary.read_bytes()
        r.say(b"krateNotify" not in blob, "the device build hands apps no native notification API (4.7.2)")
        r.say(b"Testing options are on" not in blob, "the device build has no hidden testing hub (2.3.1)")
    else:
        print("--  no device build at target/ios-web; run scripts/package-ios-web-player.sh device to check it")

    if online:
        try:
            req = urllib.request.Request("https://hub.krate.tech/.well-known/apple-app-site-association", headers={"User-Agent": "Mozilla/5.0 (store-check)"})
            with urllib.request.urlopen(req, timeout=15) as res:
                ctype = res.headers.get("content-type", "")
                aasa = json.loads(res.read())
            details = aasa["applinks"]["details"]
            ids = [i for d in details for i in d.get("appIDs", [])]
            paths = [c.get("/") for d in details for c in d.get("components", [])]
            r.say(f"{TEAM}.{BUNDLE}" in ids and "/a/*" in paths and "json" in ctype,
                  f"the hub's apple-app-site-association names {TEAM}.{BUNDLE} for /a/* ({ctype})")
        except Exception as e:  # noqa: BLE001
            r.say(False, f"the hub's apple-app-site-association did not read: {e}")
    return 1 if r.bad else 0


def self_test():
    """Each scanner on input that carries the hazard, and on input that does not."""
    fails = []

    def expect(cond, words):
        if not cond:
            fails.append(words)

    expect(private_hits('let s = NSSelectorFromString("_hidden")'), "NSSelectorFromString is caught")
    expect(private_hits('v.value(forKey: "_statusBar")'), "an underscored key is caught")
    expect(private_hits('open(URL(string: "App-Prefs:root=WIFI")!)'), "App-Prefs: is caught")
    expect(not private_hits('// NSSelectorFromString in a comment\nlet x = 1'), "a comment is not code")
    expect(not private_hits('layer.value(forKeyPath: "transform.rotation.z")'), "a public key path passes")
    expect(used_categories(["let d = UserDefaults.standard"]) == {"NSPrivacyAccessedAPICategoryUserDefaults"}, "UserDefaults is found")
    expect("NSPrivacyAccessedAPICategoryFileTimestamp" in used_categories(["let t = attrs[.modificationDate]"]), "a file timestamp is found")
    expect("NSPrivacyAccessedAPICategoryDiskSpace" in used_categories(["values.volumeAvailableCapacityForImportantUsage"]), "disk space is found")
    expect(not used_categories(["// UserDefaults.standard"]), "a comment uses nothing")
    used = {"NSPrivacyAccessedAPICategoryUserDefaults"}
    good = {"NSPrivacyTracking": False, "NSPrivacyAccessedAPITypes": [
        {"NSPrivacyAccessedAPIType": "NSPrivacyAccessedAPICategoryUserDefaults", "NSPrivacyAccessedAPITypeReasons": ["CA92.1"]}]}
    expect(not manifest_problems(good, used), "a right manifest passes")
    expect(manifest_problems({"NSPrivacyTracking": False}, used), "an undeclared API fails")
    expect(manifest_problems({**good, "NSPrivacyTracking": True}, used), "tracking fails")
    sdk_reason = {"NSPrivacyTracking": False, "NSPrivacyAccessedAPITypes": [
        {"NSPrivacyAccessedAPIType": "NSPrivacyAccessedAPICategoryUserDefaults", "NSPrivacyAccessedAPITypeReasons": ["C56D.1"]}]}
    expect(manifest_problems(sdk_reason, used), "an SDK-only reason fails")
    expect(PRICE.search("Krate Free") and not PRICE.search("apps from a link"), "price words are caught")
    for f in fails:
        print(f"FAIL {f}")
    print("store/ios/check.py self-test: " + ("ok" if not fails else f"{len(fails)} failed"))
    return 1 if fails else 0


if __name__ == "__main__":
    if "--self-test" in sys.argv:
        sys.exit(self_test())
    sys.exit(check("--online" in sys.argv))
