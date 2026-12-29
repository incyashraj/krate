# Create and share an app

Say you run a repair shop. Let's make its job board, send it to someone, and see
what they see. The AI writes the code, so you don't need to know any.

This page uses the terminal. The same steps are buttons in
[Krate Studio](https://krate.tech/studio/).

## What you need

- [Krate](quickstart.md#get-krate).
- One AI coding tool, installed and signed in: Claude Code, Codex, Gemini,
  Copilot or Grok. `krate ai` shows which ones it can see.

Krate offers to install anything else it needs, the first time you make an app.

## Make it

```bash
krate create "a job board for my repair shop: customers, jobs, who is on each one, and what is owed" \
  --agent claude \
  --output repairs.krate
```

You see each step as it happens: writing the code, compiling it, opening it,
clicking through it. If something fails, the AI gets the exact error and fixes
it. At the end:

```text
Created repairs.krate
  requested access:
    - ui.window:create
    - store.sql
    - io.stdout
    - io.args

Send repairs.krate to someone who has Krate and they can double-click it.
```

`repairs.krate` is the whole app. The list under it is what the app will ask
for: a window, and a database of its own to keep the shop's jobs in. The two `io`
lines let Krate test the app. It can't reach your files or the network.

## Try it

```bash
krate run repairs.krate
```

Say yes to the database, add a customer and a job, close the window. Open it
again and everything is where you left it.

Use it the way your friend will: type something silly, make the window small,
add more jobs than fit. If something is off, say so:

```bash
krate revise repairs.krate "add a search box that finds jobs and customers"
```

## Send it

Two ways. Pick whichever suits the person.

**As a link.** Works on any phone or computer, with nothing to install:

```bash
krate publish repairs.krate
```

**As a file.** Attach `repairs.krate` to an email or a message. It opens
natively, with its own name and icon, once they have Krate. Don't want them to
install anything separately? `krate wrap` makes one file for one friend that
brings Krate along:

```bash
krate wrap repairs.krate --for mac
```

## What they see

1. They open the link or double-click the file.
2. Krate shows what the app asks for, in plain words, before the app starts.
3. They allow it, and the job board opens.

If they say no to something the app can't work without, it doesn't open, and
Krate tells them which permission it was. Nothing runs before they answer.

What they type stays on their own device. Your items don't travel with the
file.

## Send an update

Change the app, then publish it again:

```bash
krate publish repairs.krate
```

The link you already sent opens the new version, and people keep their data.

## Use another AI tool

`--agent` takes `claude`, `codex`, `gemini`, `copilot` or `grok`. For anything
else, `--author-cmd` runs a command of yours. It gets the folder to write in as
`KRATE_APP_DIR`, the app's name as `KRATE_APP_NAME` and your words as
`KRATE_REQUEST`, and writes `Cargo.toml`, `src/lib.rs` and `manifest.toml`
there. Krate takes over from that point.

```bash
krate create "a job board for my repair shop: customers, jobs, who is on each one, and what is owed" \
  --author-cmd "<your command>" \
  --output repairs.krate
```

For scripts, `--json` prints the result as data, and `--transcript file.json`
saves a record of the whole build.
