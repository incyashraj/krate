# Why Krate fits Google Play's rules on code

For the founder, and to paste (the block below) where review asks how Krate
runs apps: Play Console > App content, or a reply to a rejection.

The rule (Device and Network Abuse): an app "may not download executable
code (such as dex, JAR, .so files) from a source other than Google Play",
and "this restriction does not apply to code that runs in a virtual machine
or an interpreter where either provides indirect access to Android APIs
(such as JavaScript in a webview or browser)." Interpreted code loaded at
run time "must not allow potential violations of Google Play policies."

## Paste this

```
Krate opens Krate apps: small WebAssembly programs that people share as a link or a .krate file. Krate runs them in its own sandboxed WebAssembly virtual machine (Wasmtime), the same kind of engine a browser uses for JavaScript and WebAssembly. An app never touches Android directly. It can only ask Krate's own capability layer for a fixed set of things (draw on its screen, keep its own data, use the camera, and so on), and each one needs the person's yes on Krate's permission sheet before the app starts. This is indirect access to Android APIs through a virtual machine, the case the Device and Network Abuse policy allows, like JavaScript in a browser.

Krate never downloads or loads dex, JAR or .so files. Its only native code is the libkrate_player.so in this bundle, and Krate updates only through Google Play.

Apps in Krate's Store are made by people. Every app page and every running app has Report, which takes the app off the phones' list at once until we review it, and Block, which removes a maker's apps from that person's Store. Publishing needs a Krate account, and signing in means agreeing to Krate's terms (https://krate.tech/terms/). Account deletion is in the app (Account > Delete account) and on the web, with the steps at https://krate.tech/privacy/#delete.
```

## What makes each line true

- WebAssembly in a VM: krate_runtime runs components on Wasmtime, which
  checks every module before it runs and keeps it inside its own memory.
  On a 64-bit phone Wasmtime compiles the module first, as a browser's
  engine does; on 32-bit phones and on the iPhone it interprets it (Pulley).
  Both are the virtual machine the rule names.
- Indirect access only: the WIT interfaces in wit/ are the whole surface an
  app has; the host side is crates/adapter-android and the capability broker.
  The session policy is what the manifest declared and the person allowed
  (crates/player-android/src/run_config.rs consent_answer).
- No downloaded native code: the bundle's one library is
  lib/<abi>/libkrate_player.so; nothing in the Player calls
  System.load on a downloaded path or DexClassLoader.
- Report and Block: StorePages.java (report sheet, Block maker) and Menu.java
  (Report in the running app's menu) post to the hub's /report/app/, which
  holds the app off the phones' index (cloud/worker/src/index.js indexHold).
- Listing copy says "open" and "run" Krate apps; it never says "download
  apps" or "install apps", so review does not read Krate as a second app
  store.
