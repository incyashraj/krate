# Krate on the App Store: the kit

Everything App Store Connect asks for, ready to paste.

- `listing.md` -- name, subtitle, promotional text, description, keywords,
  URLs, category, screenshots.
- `app-privacy.md` -- the App Privacy answers, each traced to the code.
- `age-rating.md` -- the age questionnaire answers and how Krate keeps to
  its rating.
- `review-notes.md` -- the notes for App Review, the demo account, and
  what to say if review pushes back.
- `check.py` -- run it before every upload. It checks the privacy
  manifests, usage strings, private API, entitlements, field lengths and
  that the App Store build has no testing switches.

```
python3 store/ios/check.py --online
```

Every line should say `ok`.

## Before the first upload (once)

1. **Agreements.** App Store Connect > Business: accept the Free Apps
   agreement if it is not already active. You will see "Active" beside it.
2. **EU trader status.** App Store Connect > Business > your account >
   Digital Services Act: say whether you are a trader. If you are, your
   address, phone and email show on the EU listing.
3. **Make the app record.** Apps > the plus > New App. Platform iOS, name
   `Krate: apps from a link`, language English (U.S.), bundle ID
   `tech.krate.player`, SKU `krate-player`. If the bundle ID is not in the
   list, register it first at developer.apple.com > Identifiers with Sign in
   with Apple, Associated Domains and App Groups (`group.tech.krate.player`)
   turned on, and the same for `tech.krate.player.widgets` with App Groups.
4. **Sign in with Apple key, for account deletion.** developer.apple.com >
   Keys > the plus > Sign in with Apple, for `tech.krate.player`. Download
   the .p8 once and keep it safe. Tell Claude when you have it: the hub
   needs it to revoke a person's Apple sign-in when they delete their
   account (Apple asks for that), and that is hub work still to do.
5. **The demo account.** Make it as `review-notes.md` says.

## Each upload

1. Bump `MARKETING_VERSION` (and the build number) in the Xcode project.
2. Run `python3 store/ios/check.py --online` and fix anything it says.
3. Open `crates/player-ios-web/xcode/Krate.xcodeproj` in Xcode, pick Any iOS
   Device, then Product > Archive. The Organizer opens with the archive.
4. Distribute App > App Store Connect > Upload. Xcode signs with team
   DBYD4AW5Q8. After a few minutes the build shows under TestFlight.
5. Export compliance: if asked, answer that Krate uses only the encryption
   built into iOS (the plist already says so, so usually nothing is asked).
6. On the version page, paste `listing.md`'s blocks, add the screenshots,
   and pick the build.
7. App Privacy: answer from `app-privacy.md`. Age rating: from
   `age-rating.md`; the result should be 13+.
8. App Review Information: paste the notes from `review-notes.md`, add the
   demo account, and your name, phone and email.
9. Add for Review, then Submit. Review usually answers within two days.

## Before you submit, on a real iPhone

Install the TestFlight build and, as a stranger would:

- Tap a hub.krate.tech/a/ link in Messages: Krate opens the app.
- Open an app from the list: the permission sheet comes first.
- Open an app rated 16+: Krate asks your age once.
- Report an app and block its maker.
- Sign in with Apple, then delete the account from Account > your name.

If any of these does not work, do not submit.

## Things that are your call

- **App notifications are off in the App Store build.** Guideline 4.7.2 says
  mini apps may not get native features without Apple's permission. Turn
  them on (`NoticeBridge.offered` in `crates/player-ios-web/Notify.swift`)
  only after Apple says yes, for example through the Mini Apps Partner
  Program.
- **Only apps on the list open in Krate.** A link-only app opens in Safari
  instead (4.7.4 asks for an index of everything the app offers).
- **No "Store" on iPhone.** The developer agreement says interpreted code
  must not "create a store or storefront for other Applications", so the
  list is called Discover everywhere on iPhone: the tab, Home's button, the
  quick action, the Siri phrases and the widget. Android keeps "Store".
