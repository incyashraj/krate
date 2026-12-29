# Architecture

An app never talks to the operating system. It talks to Krate, and Krate talks
to whichever system it is on. Everything else follows from that.

```mermaid
flowchart TD
    SRC["Your code<br/>Rust, C or C++"] --> WASM["A WebAssembly component"]
    WASM --> FILE["One .krate file"]
    FILE --> PLAYER["The Krate player<br/>Mac, Windows, Linux"]
    FILE --> TAB["A browser tab<br/>any phone or computer"]
    PLAYER --> CHECK["Permission check"]
    TAB --> CHECK
    CHECK --> OS["Windows, files, network, devices"]
```

## The app file

A `.krate` is a zip archive. Inside:

| Entry | What it is |
|---|---|
| `manifest.toml` | The app's name, version, and every permission it asks for |
| `code.wasm` | The app itself, as a WebAssembly component |
| `assets/` | Images, sounds and data, if it has any |
| `source/` | The code it was built from, so the app can be changed later |
| A signature | Who published it, and proof that nothing changed since |

Only the first two are required. The same bytes run everywhere, so an app is
built once, signed once and sent once.

## The interfaces

Everything an app can do goes through interfaces whose names start with
`krate:`. `krate:fs/files` opens files, `krate:net/http-client` makes web
requests, `krate:ui` opens windows, `krate:gpu` draws with the graphics card.
Each is written in WIT, the interface language of the WebAssembly component
model, so the types are the same in every programming language.

A component that imports anything else, such as the operating system's own
calls, is refused when it is packed.

The [API reference](reference/uapi/index.md) lists every function.

## The player

The player loads the component into
[Wasmtime](https://wasmtime.dev/), which compiles it to machine code for the
computer it is on. The result is cached, so the next start is quicker.

Each app runs in its own process with its own memory. Between the app and the
system sit three layers:

1. **The host functions** receive each call the app makes.
2. **The permission check** compares it with what the manifest declared and
   what the person allowed. A call that isn't covered stops here.
3. **The adapter** for macOS, Windows or Linux does the work with that system's
   own windows, graphics, files and devices.

An app drawn on a Mac and on Windows uses the same layout and drawing code. The
adapters differ; the app can't tell.

## In a browser

When an app is published, Krate also prepares it for the browser, once. The
link opens a page that loads those files, shows the same permission list, and
gives the app the browser's version of each interface: a tab for a window, the
browser's storage for the database, WebGPU for the graphics card.

Before anything runs, the page checks that every module it was given is one of
the modules inside the app that was published.

[What Krate can do](limits.md) shows which parts work in a tab.

## Where the code is

| Folder | What it holds |
|---|---|
| [`crates/cli`](https://github.com/incyashraj/krate/tree/main/crates/cli) | The `krate` command |
| [`crates/runtime`](https://github.com/incyashraj/krate/tree/main/crates/runtime) | Loading and running apps, and every host function |
| [`crates/policy`](https://github.com/incyashraj/krate/tree/main/crates/policy) | Matching a call against what was allowed |
| [`crates/bundle`](https://github.com/incyashraj/krate/tree/main/crates/bundle) | Reading, writing, checking and signing `.krate` files |
| `crates/adapter-*` | macOS, Windows, Linux and the browser |
| [`crates/bindings-rust`](https://github.com/incyashraj/krate/tree/main/crates/bindings-rust) | The Rust SDK |
| [`wit/krate`](https://github.com/incyashraj/krate/tree/main/wit/krate) | The interfaces |
| [`studio`](https://github.com/incyashraj/krate/tree/main/studio) | Krate Studio |
| [`cloud`](https://github.com/incyashraj/krate/tree/main/cloud) | The hub, the build service and krate.tech |

For what holds an app inside its permissions, and what each layer relies on,
read the [threat model](threat-model.md).
