# App Privacy answers (App Store Connect > App Privacy)

Each answer below is traced to the code that sends the data, so it can be
checked again when the code changes. The app's privacy manifest
(`crates/player-ios-web/xcode/PrivacyInfo.xcprivacy`) declares the same
types; `store/ios/check.py` keeps its API list honest, and this page is
the one to update with it.

Privacy Policy URL: `https://krate.tech/privacy/`

## Do you or your third-party partners collect data from this app?

**Yes.** Krate has no third-party partners: no SDKs, no ads, no analytics
company, no crash reporter. Everything below goes only to krate.tech.

## Tracking

**No tracking.** No data is linked with other companies' data, shared with
a data broker, or used for advertising. There is no advertising identifier
and no App Tracking Transparency prompt, because there is nothing to ask.

## Data types to tick

For each, answer: linked to the user as stated, **not** used for tracking.

| Apple's type | Linked | Purposes | Where it comes from |
|---|---|---|---|
| Contact Info: Name | Yes | App Functionality | Sign-in (Apple, GitHub, Google or email): `/me` keeps the name the provider gives. Only if you sign in. |
| Contact Info: Email Address | Yes | App Functionality | The same sign-in, and the email a signed-out person types on the support form. |
| Identifiers: User ID | Yes | App Functionality | The Krate account id, sent with every signed-in request. |
| User Content: Other User Content | Yes | App Functionality | Data an app shares through an invite code the person chose to use (store.shared), and the reason and note in a report (`/report/app`). |
| Location: Coarse Location | Yes | App Functionality | Only the country a report was sent from, which Cloudflare gives the hub from the connection, kept with the report to spot one person sending many. Never from the phone's location. |
| User Content: Customer Support | Yes | App Functionality | Messages to support (`/support/new`). |
| Diagnostics: Other Diagnostic Data | Yes | App Functionality | The support form adds the iPhone model, iOS version and Krate version, to help find a problem. |
| Usage Data: Product Interaction | No | Analytics, App Functionality | Opening an app tells krate.tech which app opened (`POST /tab` from the web player) with a daily visitor code the hub makes; it is not tied to the account. It drives the open counts makers see. |

Leave everything else unticked. In particular:

- **Precise Location, Photos or Videos, Audio Data, Contacts, Health,
  Financial Info, Sensitive Info, Browsing History, Search History,
  Purchases:** not collected by Krate. When an app you open uses the camera, the
  microphone, your location or a photo, it happens on the phone, after
  you allow it on that app's sheet. Store searches are answered and not
  kept.
- **Crash Data, Performance Data:** none sent. There is no crash upload.
- **Device ID:** none. Notifications are made on the phone; there is no
  push token.

## Two judgment calls to know about

1. **The iPhone has no account sync.** Account sync (end-to-end
   encrypted) is on Android only. What an iPhone app keeps stays on the
   phone, except data it shares through an invite code the person chose to
   use, which is declared above under Other User Content because it leaves
   the phone and is kept. Declaring it is the safe answer.
2. **Apps you open can have their own network.** An app reaches the
   internet only if it asked for it and you allowed it on its sheet, and
   what it sends is that app's, the way a page in Safari is the page's.
   Apple's rule for web traffic exempts "enabling the user to navigate the
   open web", which is close but not exact, so the review notes say this
   in words. Nothing here needs a box ticked for it.

## When the code changes

Tick a new type the day the Player starts sending it, and say it on
`docs/landing/privacy/index.html` in the same change. The things that
would change these answers: a crash reporter, push notifications (a
device token), any analytics SDK, or keeping search terms.
