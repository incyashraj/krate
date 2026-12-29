# Krate docs

Krate turns an app into one small file. Send it, and it opens from a link in
any browser, phones included, or runs natively on Mac, Windows and Linux.

You make the app by asking an AI for it, or by writing it yourself in Rust, C
or C++. Krate packs it into a single `.krate` file. That one file is what
everybody gets, whichever computer or phone they have.

You see what an app asks for before it opens, and it gets only what you allow.

## Where to start

- **[Quickstart](quickstart.md)**: open an app, make one, send it. A few minutes.
- **[Create and share an app](create-and-share.md)**: the same path, step by step.
- **[What Krate can do](limits.md)**: everything an app can use, and on which
  systems.
- **[Porting](porting.md)**: bring an app you already have.
- **[Organisations](organisations.md)**: private apps for a team, with approvals.

Would you rather not install anything? Open [Krate Studio](https://krate.tech/app/)
in your browser and describe the app you want.

## How it works

An app is compiled to WebAssembly. It never talks to macOS, Windows or Linux
directly. It asks Krate, and Krate does the work on whichever system it is on.

```mermaid
flowchart LR
    A["Your app"] --> B["one .krate file"]
    B --> C["Krate on Mac, Windows, Linux"]
    B --> D["a link in any browser"]
    C --> E["the system's own windows, files and devices"]
```

That is why one file is enough. There is no separate build, installer or
signature for each system, and no copy of a browser inside every app. In our
[measured comparison](https://krate.tech/reports/), a Krate app opened a
50,000-line document in 237.1 ms and held it in 178.5 MiB. The Electron app
doing the same job on the same Mac took 611.5 ms and 2,299.4 MiB.

[Architecture](architecture.md) goes through each part, and the
[threat model](threat-model.md) covers how an app is kept inside its
permissions.

## What you get

- **Krate Studio** makes and changes apps with AI, on Mac, Windows, Linux and
  in the browser.
- **The `krate` command** creates, runs, checks, packs, signs and publishes
  apps from a terminal.
- **The Krate player** opens `.krate` files on macOS, Windows and Linux.
- **Krate Cloud** gives every published app a link and a page. Publish an
  update, and the link people already have opens the new version.
- **A [Claude connector](https://krate.tech/claude/)** makes an app right inside
  a Claude chat, and an MCP server does the same for other AI tools.
