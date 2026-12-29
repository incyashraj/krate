# Quickstart

Install Krate, open an app, make one, send it.

Just want to look first? Every app in the [gallery](https://krate.tech/cloud/)
opens in your browser with nothing to install.

## Get Krate

On a Mac or Linux, in a terminal:

```sh
curl -fsSL https://krate.tech/install.sh | sh
```

On Windows, in PowerShell:

```powershell
irm https://krate.tech/install.ps1 | iex
```

Prefer a normal download? [Get it here](https://krate.tech/download/).

## Open an app

```sh
krate run krate.tech/chart.krate
```

A window opens with a rainfall chart in it. That is the whole app: one small
file, the same one on every system.

Apps from other people open the same way. Double-click the `.krate` file, or
run it by name:

```sh
krate run app.krate
```

If the app wants something of yours, like a folder or the network, Krate asks
you first.

## Make an app

**In Studio.** Open [Krate Studio](https://krate.tech/studio/), on your computer
or in the browser, and say what you want. Studio plans it with you, builds it
and shows it to you. Then keep changing it by asking.

**In a Claude chat.** [Add Krate to Claude](https://krate.tech/claude/) and ask
for the app there.

**In a terminal,** with Claude Code, Codex, Gemini, Copilot or Grok already
installed and signed in:

```sh
krate create "a regex tester with a pattern box and live matches" \
  --agent claude --output regex.krate
krate run regex.krate
```

The first time, Krate offers to install the build tools it needs. After that a
build takes a few minutes: it writes the app, compiles it, opens it, clicks
through it, and hands you the file.

**By hand,** with the [Rust SDK](uapi/rust-sdk.md).

## Change it

```sh
krate revise regex.krate "add a list of common patterns on the left"
```

The app carries its own source, so this changes the app you have. It doesn't
start again from nothing.

## Send it

The file is the app. Email it, message it, put it in a shared folder. The
other person double-clicks it.

Or make it a link that opens in any browser:

```sh
krate publish regex.krate
```

You sign in once, and you get a link to send. Publish again after a change and
the same link opens the new version.

## See what an app asks for

You can read an app's permissions without opening it:

```sh
krate inspect app.krate
```

## Next

- [Create and share an app](create-and-share.md), with a checklist app from
  start to finish
- [What Krate can do](limits.md)
- [Porting an app you already have](porting.md)
- [Set up the Krate source](contributing/setup.md), if you want to work on
  Krate itself
