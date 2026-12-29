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
krate run hub.krate.tech/a/v5bb680ba590
```

Long Light opens, a 3D hang gliding game. Drag or press an arrow to fly. The
whole game is one file under 1 MB, the same one on every system, and it opens
[in a browser](https://hub.krate.tech/run/v5bb680ba590) too.

For something to work with, try [Query](https://hub.krate.tech/run/vb86eea49e9a), a SQL client with its own
database, or [Trace](https://hub.krate.tech/run/vfa289b2c48e), a log viewer.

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
krate create "a job board for my repair shop: customers, jobs, who is on each one, and what is owed" \
  --agent claude --output repairs.krate
krate run repairs.krate
```

The first time, Krate offers to install the build tools it needs. After that a
build takes five to twelve minutes: it writes the app, compiles it, opens it, clicks
through it, and hands you the file.

**By hand,** with the [Rust SDK](uapi/rust-sdk.md).

## Change it

```sh
krate revise repairs.krate "add a search box that finds jobs and customers"
```

The app carries its own source, so this changes the app you have. It doesn't
start again from nothing.

## Send it

The file is the app. Email it, message it, put it in a shared folder. The
other person double-clicks it.

Or make it a link that opens in any browser:

```sh
krate publish repairs.krate
```

You sign in once, and you get a link to send. Publish again after a change and
the same link opens the new version.

## See what an app asks for

You can read an app's permissions without opening it:

```sh
krate inspect app.krate
```

## Next

- [Create and share an app](create-and-share.md), with a repair shop's job
  board from start to finish
- [What Krate can do](limits.md)
- [Porting an app you already have](porting.md)
- [Set up the Krate source](contributing/setup.md), if you want to work on
  Krate itself
