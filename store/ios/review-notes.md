# Notes for App Review

Paste the block under "Notes" into App Store Connect > the version's page >
App Review Information. It is written to the guidelines a reviewer checks
first for an app like Krate: 2.5.2 and 4.7. `store/ios/check.py` counts it
against the 4000-character limit.

Sign-in information: see "Demo account" below. Contact: the founder's name,
phone and email go in the fields beside the notes, not in the notes.

## Notes (4000)

```
Krate opens HTML5 mini apps and games that people make with Krate and publish. It is built for guideline 4.7.

How it works
- Each app is HTML5, JavaScript and WebAssembly. It runs inside WKWebView (Apple's WebKit), loaded from hub.krate.tech. No native code is downloaded, and the app's own features never change after review.
- An app reaches the iPhone only through standard web APIs that WebKit gives any page. Krate adds no native bridge for apps. Before any app runs, Krate shows a sheet listing what it wants (for example "use the camera") and the person taps Allow and open or Cancel. Then WebKit's own permission prompt appears as usual.
- Links to other websites open in Safari, never inside Krate.

4.7.1 Safety and moderation
- Every app on Krate's list passed checks at publishing: its file is checked, its name, summary and data lines are checked against content rules, and the maker answers four age questions.
- The welcome on first open says that continuing agrees to the Terms of Use, which have no tolerance for objectionable content or abusive users.
- Report: touch and hold the top of any running app, then Report. Or tap Report on any app page. No account needed.
- Block: the Report sheet has "Block [maker]". Their apps leave the list on that iPhone.
- A reported app comes off the list at once until we review it. Reports reach the Krate team directly.
- Contact: Account > Report a problem (answered by email), krate.tech/help/, or yashraj@krate.tech.

4.7.4 Index
- Everything Krate opens is in its list: the Discover tab, its categories and search. Every app has its own page and a universal link (hub.krate.tech/a/...).
- An app that is shared by link but not on the list does not open in Krate. Krate offers to open it in Safari instead.

4.7.5 Age
- Every app has an age rating, 4+ to 18+, made from the maker's answers. Krate's own rating is 13+.
- An app rated above 13+ does not open until the person says their age, once, in a simple sheet. After that Krate opens only what their age allows (under 13: up to 9+). An app with no rating counts as 18+.
- Account > Content and safety lets a person lower the limit.

Payments
- Krate sells nothing and shows no prices. Apps are opened, never bought. There is no payment feature for apps, and an app that takes real money is never listed on phones.

Accounts
- No account is needed to open apps. Signing in (Sign in with Apple, GitHub, Google, or an email code) adds sync across devices, encrypted on the phone.
- Delete account: Account tab > your name > Delete account. Type the phrase shown and tap Delete. Everything listed on that screen is deleted at once. An account made with Sign in with Apple is also revoked at Apple through its REST API, so Krate leaves the person's Apple ID list. Steps without the app: https://krate.tech/privacy/#delete

Things to try
1. Open the Discover tab and tap Open on any app. The permission sheet appears first.
2. Touch and hold the top of the running app for Close, Restart, Share, Allowed and Report.
3. Library keeps every app opened, to open again in one tap.
4. Add the "Recently opened" widget to the Home Screen.

Background refresh is used only to check, now and then, whether a newer version of an app in Library is out, so Krate can tell the person.
```

## Demo account

Apple asks for a demo account when an app has sign-in. Krate does not need
one to be used, but give one so a reviewer can try sync and account
deletion without their own:

1. Make a GitHub account for review only (for example `krate-review`), with
   a password and no two-factor sign-in, and nothing else on it.
2. Sign in to it once in Krate on a phone, so it exists on the hub.
3. Put its username and password in App Review Information > Sign-in
   information.
4. After each review, sign in again and check it still works: a reviewer
   may have deleted it, and that is fine, just make it again.

Never give your own account. A reviewer can also tap Sign in with Apple
with their own Apple ID.

## If App Review pushes back

Most likely question: "Your app appears to be an app store" (guideline
4.7, 3.2.2, or the developer agreement's 3.3.1(B)). Answer with these
points, in this order, in plain words:

1. The software is HTML5, JavaScript and WebAssembly run by WebKit, as 4.7
   describes. Nothing is installed; nothing is sold.
2. 4.7 asks for an index of all the software offered, with universal
   links. Krate's list is that index, and Krate opens nothing that is not
   in it.
3. Every 4.7.1 to 4.7.5 point is listed in the notes, with where to tap.
4. Krate never calls its list a store on iPhone: it is Discover. Offer to
   rename anything else that reads like one.

If it is about notifications or another native feature: Krate's App Store
build gives apps no native API beyond what WebKit offers any page
(4.7.2). App notifications are off in the App Store build until Apple
approves them.
