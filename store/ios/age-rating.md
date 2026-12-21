# Age rating (App Store Connect > App Information > Age Ratings)

Krate's age rating: **13+**

This number is in the code too: `Settings.storeRating` in
`crates/player-ios-web/main.swift`. `store/ios/check.py` fails if the two
ever differ, because guideline 4.7.5 asks the app itself to keep anyone
from reaching content above its rating.

## How Krate keeps to 13+ (what to tell App Review)

- Every app published to Krate's list answers four questions at publish
  time: scary or violent parts, adult themes, chat with strangers,
  real-money spending. The hub turns them into 4+, 9+, 13+, 16+ or 18+
  (`ratingOf` in `cloud/worker/src/phone-index.js`), and refuses an app
  that plays online with strangers unless it says so.
- On iPhone, an app rated above 13+ does not open until the person says
  their age. Krate asks once ("How old are you?", four bands), keeps the
  answer on the phone, and from then on opens only what that age allows.
  Someone under 13 gets apps up to 9+. An app that never answered the
  questions counts as 18+.
- The age limit can be lowered under Account > Content and safety > Age
  rating, and never set above the age the person gave.
- Name, summary and data lines are checked for sexual, hateful,
  self-harm and gambling words at the publish door, and any reported app
  comes off the list at once until it is reviewed.

## The questionnaire

Answer as below. Apple should then calculate 13+. If it calculates a
different number, stop and tell Claude: the code's `storeRating` must
change with it, and the gate's wording too.

### In-app controls

| Question | Answer | Why |
|---|---|---|
| Parental Controls | No | The age limit has no passcode, so it is not a parent's tool. |
| Age Assurance | No | Krate uses a declared age, which Apple's definition does not count as confirming it. If Krate adopts the Declared Age Range API later, this becomes Yes. |

### Capabilities

| Question | Answer | Why |
|---|---|---|
| Unrestricted Web Access | No | The web view only loads Krate apps from hub.krate.tech. Any other link opens in Safari. |
| User-Generated Content | Yes | The apps are made and published by people. |
| Social Media | No | No feeds, follows or profiles to post to. |
| Messaging and Chat | Yes | Some games and apps people make let players talk; those are rated 13+ by the publish check. |
| Shared Location | No | Location stays on the phone for the app that asked. |
| Advertising | No | No ads anywhere. |

### Mature themes

| Question | Answer |
|---|---|
| Profanity or Crude Humor | Infrequent |
| Horror or Fear Themes | Infrequent |
| Alcohol, Tobacco or Drug Use or References | None |
| Dating and Relationships | None |

### Medical or wellness

| Question | Answer |
|---|---|
| Medical or Treatment Information | None |
| Health or Wellness Topics | None |

### Sexuality or nudity

| Question | Answer |
|---|---|
| Mature or Suggestive Themes | None |
| Sexual Content or Nudity | None |
| Graphic Sexual Content and Nudity | None |

### Violence

| Question | Answer |
|---|---|
| Cartoon or Fantasy Violence | Infrequent |
| Realistic Violence | Infrequent |
| Prolonged Graphic or Sadistic Realistic Violence | None |
| Guns or Other Weapons | Infrequent |

### Chance-based activities

| Question | Answer |
|---|---|
| Gambling | No |
| Simulated Gambling | None |
| Contests | None |
| Loot Boxes | No |

## Made for Kids

**No.** Krate is not in the Kids category: apps come from many makers and
Kids apps may not carry user-made content.
