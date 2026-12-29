<p align="center">
  <img src="docs/landing/krate-logo.png" width="112" alt="Krate logo">
</p>

<h1 align="center">Krate</h1>

<p align="center">
  <strong>Make and send apps like pictures.</strong>
</p>

<p align="center">
  A Krate app is one small <code>.krate</code> file. Send it as a link and it opens in any browser,<br>
  phones included, with nothing to install. On macOS, Windows and Linux the same file runs natively.<br>
  Every app is sandboxed and asks before it uses anything of yours. Open source, in Rust, on Wasmtime.
</p>

<p align="center">
  <a href="https://github.com/incyashraj/krate/actions/workflows/ci.yml">
    <img src="https://github.com/incyashraj/krate/actions/workflows/ci.yml/badge.svg" alt="CI status">
  </a>
  <a href="https://github.com/incyashraj/krate/releases/latest">
    <img src="https://img.shields.io/github/v/release/incyashraj/krate" alt="Latest release">
  </a>
  <a href="LICENSE-MIT">
    <img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2563eb" alt="MIT or Apache 2.0 license">
  </a>
  <a href="https://discord.gg/XaEegAxDCb">
    <img src="https://img.shields.io/badge/Discord-join%20the%20community-5865F2?logo=discord&logoColor=white" alt="Join the Krate Discord">
  </a>
</p>

<p align="center">
  <a href="https://krate.tech/app/"><b>Make an app in your browser</b></a>
  ·
  <a href="https://krate.tech/download/">Download</a>
  ·
  <a href="https://krate.tech/docs/quickstart.html">Quickstart</a>
  ·
  <a href="https://krate.tech/docs/">Docs</a>
  ·
  <a href="https://github.com/incyashraj/krate/discussions">Discussions</a>
</p>

## Open one now

Click a picture. The app opens in your browser, on this device.

<table align="center">
  <tr>
    <td align="center"><a href="https://hub.krate.tech/run/v5bb680ba590"><img src="evidence/longlight/shots/gallery-card.png" width="380" alt="Long Light, a hang glider flying through a ring of light over mountains"></a><br><b>Long Light</b>, a 3D hang-gliding game. 775 KB.</td>
    <td align="center"><a href="https://hub.krate.tech/run/vb86eea49e9a"><img src="docs/landing/showcase/query.webp" width="380" alt="Query, a SQL client with a table list and a results grid"></a><br><b>Query</b>, a SQL client with its own database. 24 KB.</td>
  </tr>
  <tr>
    <td align="center"><a href="https://hub.krate.tech/run/vfa289b2c48e"><img src="docs/landing/showcase/trace.webp" width="380" alt="Trace, a log viewer with request volume and expandable errors"></a><br><b>Trace</b>, a log and trace viewer. 24 KB.</td>
    <td align="center"><a href="https://hub.krate.tech/run/v3e49e60c37f"><img src="docs/landing/showcase/aurora.webp" width="380" alt="Aurora, northern lights over a mirrored lake"></a><br><b>Aurora</b>, northern lights drawn pixel by pixel. 19 KB.</td>
  </tr>
</table>

Each one is a single file, and its source is in [apps/](apps/). There are more in
the [gallery](https://krate.tech/cloud/). C runs too: id Software's 1993
[Doom](apps/krate-doom) is one 2.8 MB `.krate`.

## Measured

The same 50,000-line document, on the same Apple M4 Mac, in Krate and in
MarkText 0.17.1, an Electron editor.

| | MarkText (Electron) | Krate |
|---|---:|---:|
| Memory with the document open | 2,299.4 MiB, four processes | **178.5 MiB, one process** |
| Opening to a visible window | 611.5 ms | **237.1 ms** |
| The app on disk | 284.6 MiB | **36.6 KiB**, plus an 88.6 MiB runtime every app shares |

Both ARM64, 25 August 2026, median of ten warm opens. The
[analysis](evidence/benchmarks/marktext-vs-krate/runs/20260825T085644Z/analysis.md)
has the method, and the [benchmark kit](evidence/benchmarks/marktext-vs-krate/README.md)
lets you run it yourself.

## Make an app

**By asking.** [Krate Studio](https://krate.tech/studio/) runs in your browser
and on Mac, Windows and Linux. Say what you want, watch it get built, keep
changing it by asking, then press Share for a link. In the browser your first
app is on us. On your computer Studio is free, with the AI you already have:
Claude, Codex, GitHub Copilot, Grok or Gemini.

<p align="center">
  <a href="https://krate.tech/studio/">
    <img src="docs/landing/readme/studio-build.gif" width="860" alt="A real build in Krate Studio: one sentence, a plan, the AI writing and checking the app, then the finished colour palette app">
  </a>
  <br>
  <sub>A real build in one take: one sentence in, a 24 KB app out. The AI's 2 min 47 s of work is sped up.</sub>
</p>

**In a Claude chat.** Add Krate as a connector (`https://hub.krate.tech/mcp`)
and ask for the app. Claude writes it, Krate builds and checks it, and you get a
link. [How it works](https://krate.tech/docs/pages/make-an-app-with-claude.html).
There is a [plugin for Claude Code](https://github.com/incyashraj/krate-claude-plugin),
and [docs/mcp-setup.md](docs/mcp-setup.md) covers Cursor and Claude Desktop.

**In Rust.** Press **Use this template** on
[krate-app-template](https://github.com/incyashraj/krate-app-template). It is a
small working app, and its CI opens the same `.krate` on Linux, macOS and
Windows. The [Rust SDK](https://krate.tech/docs/uapi/rust-sdk.html) has the rest.

**From an app you already have.** `krate port ./my-project` reads the project,
changes nothing, and tells you what moves across and what needs work.
[Porting guide](https://krate.tech/docs/porting.html).

## Install

macOS and Linux:

```sh
curl -fsSL https://krate.tech/install.sh | sh
```

Windows, in PowerShell:

```powershell
irm https://krate.tech/install.ps1 | iex
```

Or [download the app](https://krate.tech/download/). Krate runs on macOS (Apple
silicon and Intel), Windows (x64 and ARM64) and Linux (x86_64 and arm64).

Now [open an app](https://krate.tech/docs/quickstart.html#open-an-app). This one
is Long Light, a 3D hang gliding game:

```sh
krate run hub.krate.tech/a/v5bb680ba590
```

Then make your own, see what it asks for, run it and send it:

```sh
krate create "a job board for my repair shop: customers, jobs, who is on each one, and what is owed" --agent claude --output repairs.krate
krate inspect repairs.krate
krate run repairs.krate
krate publish repairs.krate
```

`krate publish` gives you a link. Publish again and the same link opens the
update. Change an app with `krate revise repairs.krate "add a search box that finds jobs and customers"`:
a `.krate` can carry its own source, so the AI edits the app you have.

## How it works

<p align="center">
  <img src="docs/landing/og-v5.png" width="760" alt="Krate: make and send apps like pictures. Opens from a link in any browser, phones included, and natively on Mac, Windows and Linux">
</p>

A `.krate` holds a WebAssembly component, its pictures and data, and a list of
what the app wants to use with a reason for each. The Krate runtime supplies the
rest: windows, drawing, the graphics card, files, storage, network, sound,
camera, printers and USB. That is why the app is small and the same bytes open
everywhere.

- An app has no direct route to the operating system. It imports Krate's
  interfaces and no `wasi:*` ones, and `krate check-app` fails a build that does.
- A folder, a host on the network, the camera: each is asked for by name, and
  the runtime checks every call against what the person allowed.
- A file you pick is handed over as that one file. The app never learns its path.
- A signed app can only be updated by whoever signed it.

[What an app can do on each system](https://krate.tech/docs/limits.html),
[the architecture](https://krate.tech/docs/architecture.html),
[how the sandbox works](https://krate.tech/security/) and
[where Krate is going](https://krate.tech/docs/roadmap.html).

## For a team

[Krate for organisations](https://krate.tech/orgs/) gives a company private apps
that only its people can open, reviewed before they go out. It has company
sign-in (OpenID Connect or SAML 2.0), groups kept in step by SCIM, policies for
company computers, an audit trail, and team data encrypted on members' own
computers. [Read the guide](https://krate.tech/docs/organisations.html).

## Build from source

```sh
git clone https://github.com/incyashraj/krate
cd krate
cargo build --workspace
cargo test --workspace
```

You need the Rust version in `rust-toolchain.toml` and `cargo-component`.
[docs/build.md](docs/build.md) lists the packages for each system.

```text
apps/       Apps built with Krate, and the ones used to test it
cloud/      The hub (hub.krate.tech) and the build service behind Studio in a browser
crates/     The runtime, command line, permissions, SDK, and each system's adapter
docs/       The website, the book and design records
evidence/   Measurements and test records
scripts/    Build, install, test and release tools
studio/     Krate Studio, the desktop app
wit/        Krate's interface definitions
```

Krate follows semantic versioning. Until 1.0 a minor release can change the SDK
or the file format, and the [changelog](CHANGELOG.md) says when one does.

## Contribute

Code, docs, design, examples and bug reports are all welcome. Start with
[CONTRIBUTING.md](CONTRIBUTING.md) and the
[good first issues](https://github.com/incyashraj/krate/labels/good%20first%20issue).
Ask anything in [Discussions](https://github.com/incyashraj/krate/discussions) or
on [Discord](https://discord.gg/XaEegAxDCb), and show us what you made. To report
a security problem, see [SECURITY.md](SECURITY.md).

Krate sends an anonymous count of installs, apps made, opened and published, and
whether each worked. It never includes app names, prompts, paths or anything
about you. `krate telemetry status` shows what is sent and `krate telemetry off`
stops it.

## License

| Piece | License |
| --- | --- |
| The player, `.krate` format, command line, runtime and SDK | [MIT](LICENSE-MIT) OR [Apache 2.0](LICENSE-APACHE) |
| Krate Studio (`studio/`) and the hub (`cloud/worker/`) | [Business Source License 1.1](studio/LICENSE), Apache 2.0 from 2030 |

You can read, build and use Studio and the hub for anything except a product
that competes with them.

Krate is made by Krate Labs and maintained by
[Yashraj Pardeshi](https://github.com/incyashraj). It stands on
[Wasmtime](https://wasmtime.dev/), the
[Bytecode Alliance](https://bytecodealliance.org/) and the Rust community.
