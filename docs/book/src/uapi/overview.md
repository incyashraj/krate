# API overview

A Krate app calls Krate's own interfaces for everything outside itself: files,
network, windows, sound, printers. The runtime does the work on whichever system
the app is open on, so one build runs on macOS, Windows, Linux and in a browser.

This page is the map. For every function and type, see the
[generated reference](../reference/uapi/index.md). To write an app, start with
the [Rust SDK](rust-sdk.md). For what works on each system, see
[What Krate can do](../limits.md).

## The interfaces

| Package | What an app does with it |
|---|---|
| `krate:io` | Read its arguments and input, print, log |
| `krate:fs` | Read, write, list and watch files it was allowed |
| `krate:net` | HTTP requests, WebSockets, and serving on the local network |
| `krate:time` | Read the clock, sleep |
| `krate:locale` | Language, time zone, dates and numbers |
| `krate:random` | Secure random bytes |
| `krate:resources` | Read the pictures and data packed in its own file |
| `krate:store` | Save settings, an SQL database, secrets, and data shared between people |
| `krate:ui` | Windows, widgets, events, dialogs, clipboard, menus, tray, notifications, sharing |
| `krate:gfx` | 2D drawing, 3D scenes, PDF pages, video |
| `krate:gpu` | The graphics card directly, WebGPU style |
| `krate:audio` | Play sound, record from the microphone |
| `krate:camera` | Pictures from the camera |
| `krate:speech` | Turn speech into text on the device |
| `krate:print` | Send a document or a label to a printer the person picked |
| `krate:serial`, `krate:usb` | Talk to scales, scanners, boards and instruments |
| `krate:process` | Run a program on the computer, allowed by name |

They are defined in WIT, the interface language of WebAssembly components, under
[`wit/krate`](https://github.com/incyashraj/krate/tree/main/wit/krate).

## Two kinds of app

An app says which kind it is in its manifest:

- `krate:app/cli@0.1.0` is a command-line program.
- `krate:app/gui@0.2.0` has windows. It gets everything a command-line program
  gets, plus `ui`, `gfx`, `gpu`, `audio`, `camera` and `speech`.

Both export one function, `run`, which returns an exit code.

## The manifest

`manifest.toml` names the app and lists what it wants to use, with a reason the
person will read:

```toml
[app]
id = "com.example.field-notes"
name = "Field Notes"
version = "1.0.0"
entry = "field_notes.wasm"
world = "krate:app/gui@0.2.0"

[[capabilities]]
cap = "ui.window:create"
rationale = "Open the main window"
required = true

[[capabilities]]
cap = "net.connect:api.example.com:443"
rationale = "Send finished notes to your team"
required = false
```

A `required` permission must be allowed for the app to open. Without an optional
one the app still opens, and that call returns `permission-denied`.

These commands write and check it:

```sh
krate manifest init --id com.example.field-notes --name "Field Notes" \
  --entry field_notes.wasm --cap ui.window:create --output manifest.toml
krate manifest check manifest.toml
krate manifest explain manifest.toml
krate manifest capabilities
```

`explain` says what each permission is for and whether the person will be asked.
`capabilities` prints every permission your version of Krate knows. `check`,
`explain` and `capabilities` take `--format json`.

## Permissions

Some things need no question: printing, reading its own arguments, the clock,
the language, opening a window, drawing, playing sound. Everything else is asked
for by name, and the name says how far it reaches:

| Permission | What it allows |
|---|---|
| `fs.read:notes/**` | Read files inside `notes` |
| `net.connect:api.example.com:443` | Connect to that host on that port |
| `store.sql` | Keep its own database |
| `camera.capture` | Use the camera |
| `device.usb:0fd9:0080` | Talk to that model of USB device |
| `process.run:git` | Run `git` |

The runtime checks each call before it reaches the system:

```text
app  ->  Krate interface  ->  permission check  ->  the operating system
```

A file the person picks in a dialog, or drops on the window, needs no permission.
Their choice is the permission, and the app gets that one file without its path.

To see what an app asks for before running it:

```sh
krate inspect app.krate
```

## Running with permissions

```sh
krate run app.krate --prompt                      # ask me
krate run app.krate --grant 'fs.read:notes/**'    # allow this one
krate run app.krate --auto-grant                  # allow all it declares
krate run app.krate --dump-caps                   # show what would be allowed, then stop
krate run app.krate --log-grants grants.log       # keep a record
```

`--sandbox-root <folder>` sets where the app's relative paths start. A path that
climbs out of it, with `..` or through a link, is refused.

`net.connect` checks the host and port of every request. When a server answers
with a redirect, the app receives the redirect and decides, and the new host is
checked like any other. `krate run` accepts responses up to 1 MiB unless you pass
`--max-http-response-bytes`.

## Errors

Calls that can fail return a typed error such as `not-found`, `timeout` or
`permission-denied`, so an app can say what went wrong in its own words. A denied
call never reaches the system.

## Versions

Each interface carries its version in its name, like `krate:fs/files@0.1.0`. New
abilities arrive as new interfaces beside the old ones. Until Krate 1.0 a minor
release can change an existing one, and the
[changelog](https://github.com/incyashraj/krate/blob/main/CHANGELOG.md) says so.
