# krate

The Rust SDK for Krate apps. A Krate app is a WebAssembly component in one small
`.krate` file that runs natively on macOS, Windows and Linux and opens from a
link in any browser.

Start from [krate-app-template](https://github.com/incyashraj/krate-app-template),
which carries this SDK, or read the
[Rust SDK guide](https://krate.tech/docs/uapi/rust-sdk.html).

## The smallest app

```rust,ignore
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

## Everyday calls

```rust,ignore
let args = krate::io::args::all();
let text = krate::fs::read_to_string("notes/today.md")?;
let body = krate::net::get_text("https://api.example.com/today")?;
krate::store::set_text("theme", "dark")?;
let now = krate::locale::local_now();
```

Files, the network and saved data are permissions. The app lists each one in its
manifest with a reason, the person allows it, and the runtime checks every call.

## Apps with windows: the `gui` feature

A command-line app depends on the crate plain. An app with windows turns on
`gui`, which adds `krate::ui`, `krate::gfx`, `krate::gpu`, `krate::audio`,
`krate::camera` and `krate::speech`:

```toml
[dependencies]
krate = { path = "<sdk>/crates/bindings-rust", features = ["gui"] }
```

```rust,ignore
use krate::ui::{events, tree, types, window};

let win = window::create("Hello", types::WindowSize { width: 480, height: 320 })?;
window::show(win)?;
tree::set_root(win, &root)?;
while let Some(event) = events::wait(None) { /* ... */ }
```

The feature decides which kind of app the component declares, so a windowed app
must have it and a command-line app must not. When you need a shape the helpers
do not cover, the generated bindings are at
`krate::bindings::krate::<package>::...`.
