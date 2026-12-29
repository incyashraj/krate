# Rust SDK

The Rust SDK is the `krate` crate in
[`crates/bindings-rust`](https://github.com/incyashraj/krate/tree/main/crates/bindings-rust).
It gives Rust code short names for everything a Krate app can use, and it is what
Studio's AI writes with.

## Start a project

Press **Use this template** on
[krate-app-template](https://github.com/incyashraj/krate-app-template). It is a
small windowed app that carries the SDK in its `sdk/` folder, so it builds with
nothing else checked out.

To add the SDK to your own crate, point at a copy of the repository:

```toml
[dependencies]
krate = { path = "../krate/crates/bindings-rust", features = ["gui"] }
```

Use the path or the template. The crate called `krate` on crates.io is somebody
else's project.

The `gui` feature is for apps with windows. Leave it out for a command-line
program.

## The smallest app

```rust
#![no_std]
extern crate alloc;

use krate::{io::stdio, Guest};

struct App;

impl Guest for App {
    fn run() -> i32 {
        match stdio::println("Hello from Krate") {
            Ok(()) => 0,
            Err(_) => 1,
        }
    }
}

krate::export!(App);
```

`run` is where the app starts, and the number it returns is its exit code.
`no_std` keeps Rust's standard library from importing the operating system. The
SDK brings the allocator, so `alloc` types such as `String` and `Vec` work.

## What is in it

| Module | Use it for |
|---|---|
| `krate::io` | Arguments, input, output, logging |
| `krate::fs` | Files and folders, and files the person picked |
| `krate::net` | HTTP, WebSockets, serving on the local network |
| `krate::store`, `krate::sql`, `krate::secret` | Settings, a database, secrets |
| `krate::shared`, `krate::group`, `krate::org` | Data shared by invite code, between your own apps, or across a team |
| `krate::assets` | Pictures and data packed with the app |
| `krate::time`, `krate::locale`, `krate::random` | Clock, language and local time, random bytes |
| `krate::print`, `krate::serial`, `krate::usb` | Printers, serial devices, USB devices |
| `krate::modbus`, `krate::mqtt` | Two protocols industrial devices speak |
| `krate::sheets` | Read and write `.xlsx`, `.ods` and `.csv` |
| `krate::process` | Run a program the person allowed |
| `krate::ui`, `krate::gfx`, `krate::gpu` | Windows, widgets, drawing, 3D (with `gui`) |
| `krate::audio`, `krate::camera`, `krate::speech` | Sound, microphone, camera, speech to text (with `gui`) |

## A window

```rust
use krate::ui::{events, tree, types, window};

let size = types::WindowSize { width: 480, height: 320 };
let win = window::create("Field Notes", size)?;
window::show(win)?;
tree::set_root(win, &root)?;
while let Some(event) = events::wait(None) {
    // react to clicks, keys and resizes
}
```

The template has a complete one, with buttons and saved data.

## Arguments

Arguments go after `--`:

```sh
krate run app.krate -- notes.txt
```

```rust
let args = krate::io::args::all();
let first = krate::io::args::first();
```

## Files

```rust
let text = krate::fs::read_to_string("notes/today.md")?;
krate::fs::write("notes/today.md", text.as_bytes())?;
```

These need `fs.read:notes/**` and `fs.write:notes/**` in the manifest. A file the
person picks in a dialog needs neither: read it with `krate::fs::read_chosen` and
save with `krate::fs::write_chosen`.

## Network

```rust
let body = krate::net::get_text("https://api.example.com/today")?;
```

This needs `net.connect:api.example.com:443`. `krate::net::fetch` sends any
method with headers and a body and returns the status, headers and body. In an
app with a window, use `krate::net::begin` and `poll`, so a slow server never
holds up a frame.

## Saved data

```rust
krate::store::set_text("theme", "dark")?;
let theme = krate::store::get_text("theme")?;
```

This needs `store.kv`. For tables and queries use `krate::sql` with `store.sql`.
Each app has its own.

## Check it

```sh
krate check-app .
```

It builds the app, checks its imports, runs it, and drives its window the way a
person would. If something fails it says what to fix. The stages are listed in
[Your first command-line app](first-rust-cli.md#check-it).

## Crates from crates.io

Crates that do not reach for the operating system work in a Krate app as they
are. One that opens files or sockets through `std` brings in `wasi:*` imports,
and `check-app` names them. The [porting guide](../porting.md) says what to use
in their place.

Every function is documented in the
[API reference](../reference/uapi/index.md).
