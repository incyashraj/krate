# Krate on Google Play: the kit

Everything the Play Console asks for, ready to paste or upload.

- `listing.md` -- app name, short and full description, category, contact,
  which graphic goes where. `python3 store/android/check.py` counts every
  field against Play's limits and checks the image sizes.
- `graphics/icon-512.png`, `graphics/feature-graphic-1024x500.png`
- `screenshots/phone-*.png` -- from the release build on the emulator, in
  the order Play shows them.
- `app-content.md` -- Data safety, content rating, target audience, ads,
  and what each permission is for, every answer traced to the code.
- `policy-rationale.md` -- why Krate fits Play's rule on downloaded code,
  with the text to paste if review asks.

## Building the bundle

```
scripts/make-android-upload-key.sh          # once: the upload key, in ~/.krate
scripts/build-android.sh                     # the player library, 16 KB aligned
scripts/package-android.sh release           # target/android/release/krate-player.aab
```

The release build reads the key from `~/.krate/android-upload.properties`
(or KRATE_UPLOAD_KEYSTORE, KRATE_UPLOAD_KEY_ALIAS,
KRATE_UPLOAD_STORE_PASSWORD, KRATE_UPLOAD_KEY_PASSWORD). It fails, and says
why, if a library is not 16 KB aligned, if the bundle is debuggable, or if
bundletool's validation does not pass. It writes
`target/android/release/mapping.txt` for Play Console's crash reports
(App bundle explorer > the version > Downloads > ReTrace mapping file).

versionName is the workspace version in Cargo.toml; versionCode is made from
it ((major*10000 + minor*100 + patch)*100, plus the rc number or 99 for the
release), so bump the workspace version before each upload.

## App links

Once Play has the app, Play Console > Test and release > App integrity > App
signing shows the **App signing key certificate** SHA-256 (and, for apps
made in 2026, more than one). Put every one, comma separated, in
`ANDROID_CERT_SHA256` in cloud/worker/wrangler.toml, and add the upload key's
too if the krate.tech APK is signed with it. The hub then serves
https://hub.krate.tech/.well-known/assetlinks.json and tapped hub links open
in Krate.
