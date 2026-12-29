# Building Krate from source

This page is for working on Krate itself. To make or open apps,
[get Krate Studio](https://krate.tech/studio/) or a [release](https://github.com/incyashraj/krate/releases/latest).

```bash
git clone https://github.com/incyashraj/krate
cd krate

cargo build --workspace
cargo test --workspace
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
```

You need the Rust toolchain named in `rust-toolchain.toml`, Git, your
platform's build tools, and `cargo-component` for building apps. Check
your machine with `krate doctor`.

## Linux

Install these first. On Debian or Ubuntu:

```bash
sudo apt-get install build-essential pkg-config libssl-dev cmake \
  libasound2-dev libwayland-dev libxkbcommon-dev libudev-dev
```

On Fedora:

```bash
sudo dnf install gcc-c++ pkgconf openssl-devel cmake \
  alsa-lib-devel wayland-devel libxkbcommon-devel systemd-devel
```

What each one is for, and how the build fails without it:

- **libasound2-dev**: sound and the microphone. Without it, `alsa-sys` stops with a
  `pkg-config` error.
- **libwayland-dev**: windows. Without it, the build script of `wayland-sys`
  panics.
- **libxkbcommon-dev**: the keyboard.
- **libudev-dev**: gamepads.
- **cmake**: builds whisper.cpp for speech-to-text. Skip the whole thing with
  `--no-default-features` if you do not need it.

### Running an app on Linux, without building anything

To open a `.krate` you need one package, and only on an X11 desktop:

```bash
sudo apt install libxkbcommon-x11-0
```

Ubuntu splits the keyboard library in two. `libxkbcommon0` ships with Ubuntu
Desktop; the X11 bridge in `libxkbcommon-x11-0` does not, and X11 windows need
it. Fedora calls it `libxkbcommon-x11`, and on Arch it is part of
`libxkbcommon`. A Wayland-only session never loads it.

If it is missing, Krate names the package to install.

## Windows

Visual Studio Build Tools with the "Desktop development with C++" workload.
You also need:

- **libclang**, for the default feature set: whisper's bindgen needs it.
  Without it, build with `--no-default-features`.
- **A pagefile.** With 16 GB of RAM and no pagefile, the release build runs out
  of memory and stops with no message. Set the pagefile to automatic.

Build just the CLI:

```bash
cargo build --release -p krate-cli
target/release/krate --version
```

## Installing the runtime alone, from a terminal

macOS and Linux:

```bash
curl -fsSL https://krate.tech/install.sh | sh
```

Windows PowerShell, no administrator rights needed:

```powershell
irm https://krate.tech/install.ps1 | iex
```

`irm` is a PowerShell alias, so that line does not work in Command Prompt.
From `cmd.exe`, type `powershell` first and then paste it.

Then run an app, from a file or straight from a URL:

```bash
krate run notes.krate --prompt
```

`--prompt` shows you each thing the app asks for and waits for your answer.

The `krate-app` zip on the
[latest release](https://github.com/incyashraj/krate/releases/latest) is the
signed, notarised macOS opener, and
[`scripts/install-krate-desktop.ps1`](../scripts/install-krate-desktop.ps1) /
[`scripts/install-krate-desktop.sh`](../scripts/install-krate-desktop.sh)
register the `.krate` file type for the bare CLI on Windows and Linux.
