# Play Console > Policy and programs > App content

Each answer is traced to the code that makes it true, so it can be checked
again before every release.

## Data safety

What the Krate Player itself sends off the phone (Play counts "collected" as
sent off the device; data handled only on the phone is not collected).

Traced from crates/player-android (Java: Net.java, Account.java,
AccountPages.java, StorePages.java, Menu.java; Rust: lib.rs, sync_home.rs)
and the hub that receives it (cloud/worker/src/index.js,
account-delete.js). The Android Player sends no usage counting, no crash
reports, no advertising id and has no third-party SDKs.

**Does your app collect or share any of the required user data types?** Yes.

**Is all of the user data collected by your app encrypted in transit?** Yes.
Release builds allow https only (res/xml/network_security_config.xml:
cleartext off; the localhost exception exists only in debug builds).

**Do you provide a way for users to request that their data is deleted?**
Yes: in the app (Account > Delete account, which calls the hub's
/me/delete) and on the web (see "Delete account URL" below).

### Data types

| Play data type | Collected | Shared | Required or optional | Why (Play's purposes) | Where in the code |
| --- | --- | --- | --- | --- | --- |
| Personal info > Name | Yes | No | Optional (only when signing in) | Account management | Account.java sign-in; the hub keeps the name the sign-in provider gives (privacy page, "Your account") |
| Personal info > Email address | Yes | No | Optional | Account management, Developer communications (support replies) | Account.java /login/email; GitHub/Google/Apple sign-in |
| Personal info > User IDs | Yes | No | Optional | Account management | the hub's account id behind the sign-in token (account.json) |
| Photos and videos > Photos | No | No | | | the profile picture is a link from the sign-in provider, not a photo taken from the phone |
| App activity > Other user-generated content | Yes | No | Optional | App functionality | a report on an app (StorePages.java and Menu.java POST /report/app/: the reason and an optional note), and synced app data (below) |
| App info and performance | No | No | | | no crash or diagnostics upload in the Player |
| Location, Contacts, Messages, Audio, Calendar, Health, Financial, Files | No | No | | | apps reach these only after the person allows them, and the data stays on the phone unless that app also asked for, and was allowed, the network |

Sync (an app's data across a person's devices, sync_home.rs) is encrypted on
the phone so only the person's devices can read it; the hub holds
ciphertext. Declare it anyway, as the safe answer: the row "App activity >
Other user-generated content" above also covers synced app data (purpose App
functionality, optional), and say in its note that it is end-to-end
encrypted.

Apps opened in Krate are content the person chose, like pages in a browser.
Krate's own sheet asks before any of them reaches the camera, the
microphone, location or the network, and the Player keeps that decision
(run_config::consent_answer).

### Delete account URL

The deletion web link Play asks for, under Data safety > Data deletion:

```
https://krate.tech/privacy/#delete
```

That section of the privacy page says the steps without signing in (in the
app: Account > Delete account; on the web: sign in at krate.tech/account and
choose Delete my account), what is deleted and what stays. It names Krate and
needs no app installed. The deletion itself is on
https://krate.tech/account/ (docs/landing/account/index.html), which lists
exactly what goes before anything is deleted (the hub's account-delete.js).

## Content rating (IARC questionnaire)

Category: **All other app types** (Krate is a tool that opens apps; it is not
a game, a social network or a store of media itself).

| Question | Answer | Why |
| --- | --- | --- |
| Violence, fear, sexuality, language, controlled substances, crude humour | No | Krate's own screens have none |
| Gambling (real or simulated) | No | |
| Does the app let users interact or exchange content with each other? | Yes | Apps in the Store are made by people, and an app may let its users share (store.shared, multiplayer rooms) |
| Does it share the user's current physical location with other users? | No | Krate never does; an app may only after the person allows location and the network |
| Does it allow users to purchase digital goods? | No | no purchases anywhere in the Player |
| Is the app a web browser or search engine? | No | |
| Is it primarily a news or educational product? | No | |
| Is user-generated content fully moderated? | No | moderation is by report: Report on every app page and in the running app's menu takes it off the phones' list at once until the desk decides (index.js indexHold) |

Expected result: Teen / PEGI 12 / USK 12, from the user-interaction answer.

## Target audience and content

- Target age groups: **16 to 17** and **18 and over**. Not under 13: apps in
  the Store are made by anyone, and an under-13 group pulls in the Families
  policy. Krate's sign-in says "you confirm you are 13 or older"
  (docs/landing/login/index.html), so 13 to 15 is allowed by the terms too;
  leaving it unticked keeps review simpler, and the Player's own age gate
  (Account > age limit) still applies.
- Appeals to children: **No**.

## Ads

**No, my app does not contain ads.**

## Other App content answers

- App access: **All functionality is available without special access.**
  Opening apps, the Store and the Library need no account; signing in is only
  for sync, publishing and the account pages. If review asks for a login, give
  them a test email account the founder makes; never his own.
- Government app: No. Financial features: None. Health: None.
- News app: No.
- COVID-19: not applicable.
- Advertising ID: **No** (the Player declares no AD_ID permission and has no
  ad SDK).

## Permissions the manifest asks for, and the words for review

None of these needs a Play declaration form. QUERY_ALL_PACKAGES,
MANAGE_EXTERNAL_STORAGE, REQUEST_INSTALL_PACKAGES, USE_EXACT_ALARM and
background location are not used.

| Permission | What uses it |
| --- | --- |
| INTERNET | the Store, opening links, sign-in, sync |
| CAMERA, RECORD_AUDIO | an app that asked for the camera or microphone, after the person allowed it |
| ACCESS_FINE_LOCATION, ACCESS_COARSE_LOCATION | an app that asked for location, in the foreground only |
| BLUETOOTH_SCAN (neverForLocation), BLUETOOTH_CONNECT | an app that talks to a Bluetooth device the person picks |
| POST_NOTIFICATIONS, SCHEDULE_EXACT_ALARM, RECEIVE_BOOT_COMPLETED | an app's reminders, kept across a restart (Reminder.java) |
| USE_BIOMETRIC | an app that asks to unlock with the fingerprint or face |
| VIBRATE | haptics |
