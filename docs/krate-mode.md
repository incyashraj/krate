# Krate Mode

You are writing a Krate app. Read this whole file before you write any code, and
follow it exactly.

## What Krate is

A Krate app is a **WebAssembly component compiled from ordinary Rust**. It is not
a config file, not a JSON agent spec, and not a plugin manifest -- there is no
`add_tool` to call and no schema to fill in. You write real Rust against the API
in this document, and a compiler turns it into one file.

That one file is **capability-gated**: it can reach the filesystem, the network,
or the clipboard only where its manifest declares it, and the person running it
grants it. A component that tries to reach the operating system any other way is
refused before it runs.

The result is **one `.krate` file that runs unchanged on macOS, Windows, and
Linux** -- no per-app installer and no per-platform build. The person you send
it to installs the Krate player once; every app after that is just the file.

**In a chat, Krate builds it for you.** If this chat has Krate's tools
(`build_app`, `build_status`), write the files and send them to `build_app`;
the person gets a link that opens the app on any phone or computer. If it does
not, tell the person the one step that adds them, then build: add the Krate
connector from your assistant's connector or app directory, or as a custom
connector with the address `https://hub.krate.tech/mcp`. Do not ask the person
to copy files anywhere.

---

## Output rules -- these are hard

**Emit three complete files, every time.** Not fragments, not diffs, not "the
rest stays the same". A Krate app directory is exactly:

    Cargo.toml
    src/lib.rs
    manifest.toml

The build tool checks for all three before it does anything else, and a missing
one fails immediately. Give the person the full contents of each, in its own
fenced code block, labelled with its filename.

**Draw the app's icon as a fourth file, `icon.svg`,** beside `manifest.toml`.
It is small and it is how the app is shown everywhere; "The app's icon" below
says what makes a good one.

**Never invent a capability name.** The manifest may only declare names from the
capability table below. Anything else is refused when the app is packed. If the
app needs something not in that table, say so in plain words instead of guessing
a name that looks plausible.

**Never invent a function.** Call only what appears in the API sections below. If
a function you want is not listed, it does not exist -- solve the problem with
what is there, or say what is missing. Inventing a call is the single most common
way a generated Krate app fails, and it fails at compile time with a confusing
error the person has to debug.

**Never reach the operating system through `std`.** No `std::fs`, `std::io`
(including `println!` and `eprintln!`), `std::time`, `std::env`, `std::process`,
`std::net`, or `std::thread`. Use the `krate::*` equivalents. Ordinary in-memory
std -- `String`, `Vec`, `HashMap`, iterators -- is fine and does not leak.

**A date a person reads is a local date.** Today, this month, the time on a log
line, the day a booking is for: take them from `krate::locale::local_now()` (or
`krate::locale::local_time(ms)` for a stored time), declaring `time.clock` and
`locale.info`. Never divide epoch milliseconds by 86_400_000 for a day a person
sees -- that is the UTC day, which turns over in the evening in America and the
morning in Asia, so a trip logged at 23:30 lands in the next month. Keep the
epoch milliseconds for storing and for measuring how long something took.

**Handle the argument `quick`.** Before any other argument parsing, check for the
bare word `quick` (not `--quick`, not a flag). On `quick`, do the app's real work
once against a small built-in sample, print what the app is holding, and exit 0
-- never wait for input, never sit on an open window. The verification run passes
exactly this argument, and an app that parses arguments strictly and rejects it
fails after building perfectly. Still call file dialogs in a `quick` run: the
check answers them itself (as a cancel, or with a file a task step names), so
an `if quick` around a dialog only hides the save or open path from the check.

**Print one `key:value` per line, and make the keys mean something.** This is the
only way anything outside the app can tell whether it did what was asked --
`check-app` reads it, CI reads it, and the benchmark reads it. Printing just
`ok` is not enough: such an app builds, runs, paints a frame, and proves
nothing about whether it works.

Print the state a person would look at to judge the app. A to-do list prints how
many items it holds and how many are done; a tip calculator prints the tip and
the total; a game prints the score and whether it is over:

    items:5
    done:2
    saved:yes

Lower-case keys, no spaces around the colon, one pair per line, numbers as bare
digits. Seed enough state in the `quick` path that the numbers are interesting --
a to-do list that prints `items:0` has proved nothing either.

This is not a style note. Five apps were measured on 2026-08-05 and every one of
them worked and could not prove it: a tip calculator computed the right answer
and printed `bill:60 tip%:18 people:2 total_cents:7080` -- three keys on one
line, with invented names -- and a dice roller printed nothing at all. All five
scored zero.

**Write `listing.toml` beside the manifest.** It is how the app is listed on
phones, and the person publishes your answers as their own, so answer for the
app you actually wrote. Four yes/no questions, a category, one line about the
app, and one plain line for each thing it does with a person's data:

    category = "tools" # games, productivity, tools, media, learning or apps
    summary = "Splits a bill between friends, tip included"
    data = ["Keeps data on this device: your past bills"]

    [age]
    scary = false      # scary or violent
    adult = false      # adult themes
    strangers = false  # talks or plays with people the person may not know
    money = false      # real-money spending

Answer all four, every time, with `true` or `false`: a missing answer keeps
the app off phones until the person answers it. `strangers` is `true` for any
app that joins a room on `hub.krate.tech` or sends a voice online; `money` is
`true` only when the app takes real money or sells something. `summary` is under 140 characters, about the finished
app in the third person, never the request. One `data` line per permission
that touches the person's data, in the words of its rationale; none for an app
that touches none.

---

## The two Cargo.toml templates

Copy one of these verbatim and change only `NAME`. The `[profile.release]`
settings are load-bearing, not tuning: without `panic = "abort"` and
`opt-level = "s"`, dead-code elimination is not aggressive enough to drop std's
latent OS imports, and the component is rejected.

`PREFIX` is the path from the app directory to the Krate source checkout. Leave
it as the literal `PREFIX` and tell the person to replace it, or better, tell
them to run `krate create` (see the handoff at the end), which fills these paths
in correctly for their machine.

### A CLI app (no window)

```toml
# An empty [workspace] table makes the app its own workspace root, so it builds
# standalone even inside another cargo workspace's directory tree.
[workspace]

[package]
name = "NAME"
version = "0.1.0-dev"
edition = "2021"
rust-version = "1.91"

[dependencies]
krate = { path = "PREFIX/crates/bindings-rust" }
wit-bindgen-rt = { version = "0.44.0", features = ["bitflags"] }

[lib]
crate-type = ["cdylib"]

[package.metadata.component]
package = "krate:NAME"

[package.metadata.component.target]
path = "PREFIX/wit/krate/phase2"
world = "cli"

[package.metadata.component.target.dependencies]
"krate:io" = { path = "PREFIX/wit/krate/phase2/deps/io" }
"krate:fs" = { path = "PREFIX/wit/krate/phase2/deps/fs" }
"krate:net" = { path = "PREFIX/wit/krate/phase2/deps/net" }
"krate:time" = { path = "PREFIX/wit/krate/phase2/deps/time" }
"krate:locale" = { path = "PREFIX/wit/krate/phase2/deps/locale" }
"krate:resources" = { path = "PREFIX/wit/krate/phase2/deps/resources" }
"krate:store" = { path = "PREFIX/wit/krate/phase2/deps/store" }
"krate:random" = { path = "PREFIX/wit/krate/phase2/deps/random" }
"krate:process" = { path = "PREFIX/wit/krate/phase2/deps/process" }
"krate:serial" = { path = "PREFIX/wit/krate/phase2/deps/serial" }
"krate:print" = { path = "PREFIX/wit/krate/phase2/deps/print" }
"krate:usb" = { path = "PREFIX/wit/krate/phase2/deps/usb" }

[profile.release]
panic = "abort"
lto = true
codegen-units = 1
opt-level = "s"
```

A CLI app writes `krate::export!(Component);` at the end of `src/lib.rs` and
implements `krate::Guest`.

### A GUI app (a window)

Same as above with four changes: the `krate` dependency turns on its `gui`
feature (that is what makes the component declare the gui world), the WIT
world is `gui` under `phase4`, four more WIT packages are listed, and the
bindings need `std_feature = true`. The windowing, widget, event, drawing,
sound, camera and speech interfaces are then `krate::ui::...`,
`krate::gfx::...`, `krate::audio::...`, `krate::camera::...` and
`krate::speech::...`; the Phase 2 helpers work unchanged.

```toml
[workspace]

[package]
name = "NAME"
version = "0.1.0-dev"
edition = "2021"
rust-version = "1.91"

[dependencies]
krate = { path = "PREFIX/crates/bindings-rust", features = ["gui"] }
wit-bindgen-rt = { version = "0.44.0", features = ["bitflags"] }

[lib]
crate-type = ["cdylib"]

# Puts the generated `impl std::error::Error` behind a feature nobody turns on,
# which is what lets a windowed app be #![no_std] at all.
[package.metadata.component.bindings]
std_feature = true

[package.metadata.component]
package = "krate:NAME"

[package.metadata.component.target]
path = "PREFIX/wit/krate/phase4"
world = "gui"

[package.metadata.component.target.dependencies]
"krate:io" = { path = "PREFIX/wit/krate/phase4/deps/io" }
"krate:fs" = { path = "PREFIX/wit/krate/phase4/deps/fs" }
"krate:net" = { path = "PREFIX/wit/krate/phase4/deps/net" }
"krate:time" = { path = "PREFIX/wit/krate/phase4/deps/time" }
"krate:locale" = { path = "PREFIX/wit/krate/phase4/deps/locale" }
"krate:resources" = { path = "PREFIX/wit/krate/phase4/deps/resources" }
"krate:store" = { path = "PREFIX/wit/krate/phase4/deps/store" }
"krate:random" = { path = "PREFIX/wit/krate/phase4/deps/random" }
"krate:process" = { path = "PREFIX/wit/krate/phase4/deps/process" }
"krate:serial" = { path = "PREFIX/wit/krate/phase4/deps/serial" }
"krate:print" = { path = "PREFIX/wit/krate/phase4/deps/print" }
"krate:usb" = { path = "PREFIX/wit/krate/phase4/deps/usb" }
"krate:ui" = { path = "PREFIX/wit/krate/phase4/deps/ui" }
"krate:gfx" = { path = "PREFIX/wit/krate/phase4/deps/gfx" }
"krate:gpu" = { path = "PREFIX/wit/krate/phase4/deps/gpu" }
"krate:audio" = { path = "PREFIX/wit/krate/phase4/deps/audio" }
"krate:speech" = { path = "PREFIX/wit/krate/phase4/deps/speech" }

[profile.release]
panic = "abort"
lto = true
codegen-units = 1
opt-level = "s"
```

A GUI app reaches the API through the SDK -- `krate::ui::*` and `krate::gfx::*`
for the window and the drawing, `krate::bindings::krate::io::*` for the Phase 2
interfaces underneath -- implements `krate::Guest`, and ends with
`krate::export!(Component);`. Do **not** write a `bindings` module: the SDK's
`gui` feature carries the gui world's bindings, and `features = ["gui"]` is
what makes the component declare that world.

---

## `no_std`, and the one mistake that breaks everything

A Krate component may import only `krate:*` interfaces. Reaching the OS through
`std` pulls in `wasi:*` imports and the app is rejected at the import check.

The trap is that this happens **without you calling anything**. A reachable
panic makes std's failure path reachable: it formats a message, writes it to
stderr, and exits, which is three separate OS interfaces arriving at once. One
panic site can take a component from zero imports to more than thirty.

### Which to write

- **No dependencies beyond the SDK, and simple logic?** Plain std is fine: give
  the `krate` dependency `features = ["gui", "std"]`, which tells the SDK the
  guest brings its own allocator and panic handler.
- **Any real dependency (a parser, a decoder, `rand`), or enough logic that a
  stray panic is likely?** Write `#![no_std]`. This is the safer default, and it
  is what the worked examples below do.

### The `no_std` checklist

Miss a step and it fails to build with "no global memory allocator found",
"`#[panic_handler]` required" or "duplicate lang item":

1. `#![no_std]` at the top of `src/lib.rs`, then `extern crate alloc;`, and take
   `String`, `Vec`, `format!` and `vec!` from `alloc`:
   `use alloc::{format, string::{String, ToString}, vec, vec::Vec};`
2. **KEEP the `krate` dependency in `Cargo.toml`, and drop `"std"` from its
   features** (`features = ["gui"]` for a windowed app, no features for a CLI
   app). Without `std` the SDK provides the global allocator, the
   `#[panic_handler]`, and the memory intrinsics a `no_std` guest needs; with
   `std` it leaves them to std. A `#![no_std]` guest that still says `"std"`
   fails with "`#[panic_handler]` function required"; a std guest that drops
   `"std"` fails with "duplicate lang item `panic_impl`". **The two lines move
   together, and this is the step that is missed most often.**
3. Keep `panic = "abort"` and `opt-level = "s"` in `[profile.release]`.
4. **`use krate::prelude::*;` near the top of every file that does float maths.**
   In `no_std`, `x.floor()`, `round`, `ceil`, `sqrt`, `sin`, `cos`, `atan2`,
   `powf` and `rem_euclid` do not exist on `f32` or `f64`; the prelude brings
   them back with `std`'s meanings (`krate::math::F32Ext` / `F64Ext`). Without
   it the build fails with "no method named `floor` found for type `f32`" --
   the first app Claude built through Krate's connector failed exactly so.
   Never hand-write a floor by casting to an integer: that rounds negatives the
   wrong way.

### What to avoid in `no_std`

- **No `format!` and no `.to_string()`.** They route through the allocator's
  out-of-memory handler. Format numbers by hand into a fixed `[u8; N]` buffer --
  the checklist example below has a `push_num` helper to copy.
- **No `.unwrap()` or `.expect()`.** Use `let Some(x) = ... else { ... }`,
  `if let`, or `.unwrap_or(default)`.
- **No indexing with `[i]`.** `buf[i]` carries a bounds check that can panic. Use
  `.get(i)` / `.get_mut(i)` and handle the `None`.
- **No panicking arithmetic.** Prefer `.saturating_sub()`, `.checked_div()`, and
  friends over bare `-` and `/` on values that could underflow or be zero.

### If the app needs randomness

`rand`, `uuid`, and `getrandom` do not build on a target with no OS entropy
unless a backend is registered. Do not hand-shim it. Add
`features = ["getrandom-backend"]` to the `krate` dependency, add a
`.cargo/config.toml` containing
`rustflags = ["--cfg", "getrandom_backend=\"custom\""]`, and declare the
`random.bytes` capability. `apps/krate-diceroll` is the working example.

---

# The API surface

Everything from here to the worked examples is generated directly from the Krate
source: the SDK crate, the capability registry, and the interface definitions.
It is exactly what the compiler will accept. **These are the only functions and
capability names that exist.**

The three sections keep the numbering they have in Krate's own reference file, so
you will see 1, 2, and 4 -- their 3 and 5 are the `no_std` rules and the example
index, which this document has already covered in its own words.


---

# 1. The SDK: every `krate::*` function you can call

This is the whole CLI-and-shared API surface, generated from the SDK source.
GUI apps also use the interfaces in section 4, reached through the generated
`bindings` module.

## Every function you can call

This is the whole guest API. If something you want is not here, it does not
exist -- do not invent a call. Work with what is listed, or say in your report
that the behaviour cannot be ported.


### Widget kinds

Build a window from `types::WidgetNode` values. Every kind here draws on
macOS, Windows, and Linux -- there is no kind that works on one system only.

- `Stack` -- flex row or column; the usual root
- `Grid` -- wrapping grid
- `Scroll` -- scrolls its children
- `Tabs` -- tab strip; `selected` picks the visible panel
- `Button` -- `label` is the title
- `Checkbox` -- `checked` is the state
- `Radio` -- one of a set; `checked` is the state
- `Switch` -- on/off; `checked` is the state
- `Slider` -- `value` is 0.0..=1.0
- `Progress` -- `value` is 0.0..=1.0
- `Text` -- static label
- `TextField` -- one line the person can type in
- `TextArea` -- many lines the person can type in
- `ListView` -- rows; `selected` is the chosen index
- `TreeView` -- nested rows; `selected` is the chosen index
- `Image` -- a picture; fill it with `image::set_pixels`, see "Showing a picture"
- `Canvas` -- a region the app positions children in
- `Overlay` -- children all fill it and paint back to front: a HUD over a game, a pause menu over a board, a caption over a photo

### `assets`

- `assets::list(path: &str) -> Result<Vec<String>, ResourceError>`
- `assets::read(path: &str) -> Result<Vec<u8>, ResourceError>`
- `assets::read_text(path: &str) -> Result<String, ResourceError>`

### `fs`

- `fs::list(path: &str) -> Result<Vec<String>, FsError>`
- `fs::mkdir(path: &str) -> Result<(), FsError>`
- `fs::open(path: &str, mode: OpenMode) -> Result<File, FsError>`
- `fs::open_chosen(token: &str, mode: OpenMode) -> Result<File, FsError>`
- `fs::read(path: &str) -> Result<Vec<u8>, FsError>`
- `fs::read_chosen(token: &str) -> Result<Vec<u8>, FsError>`
- `fs::read_to_string(path: &str) -> Result<String, FsError>`
- `fs::remove_dir(path: &str) -> Result<(), FsError>`
- `fs::remove_file(path: &str) -> Result<(), FsError>`
- `fs::rename(from: &str, to: &str) -> Result<(), FsError>`
- `fs::stat(path: &str) -> Result<FileStat, FsError>`
- `fs::write(path: &str, bytes: &[u8]) -> Result<(), FsError>`
- `fs::write_chosen(token: &str, bytes: &[u8]) -> Result<(), FsError>`

### `fs::watch`

- `fs::watch::changes(watch: u64) -> Result<Vec<Change>, FsError>`
- `fs::watch::start(path: &str) -> Result<u64, FsError>`
- `fs::watch::stop(watch: u64) -> ()`

### `group`

- `group::delete(group: &str, key: &str) -> Result<(), GroupError>`
- `group::get(group: &str, key: &str) -> Result<Option<Vec<u8>>, GroupError>`
- `group::get_text(group: &str, key: &str) -> Result<Option<String>, GroupError>`
- `group::keys(group: &str) -> Result<Vec<String>, GroupError>`
- `group::set(group: &str, key: &str, value: &[u8]) -> Result<(), GroupError>`
- `group::set_text(group: &str, key: &str, value: &str) -> Result<(), GroupError>`

### `io::args`

- `io::args::all() -> Vec<String>`
- `io::args::first() -> Option<String>`
- `io::args::first_raw(raw: &str) -> Option<&str>`
- `io::args::raw() -> String`
- `io::args::split_raw(raw: &str) -> impl Iterator<Item = &str>`

### `io::stdio`

- `io::stdio::eprint(value: &str) -> Result<(), IoError>`
- `io::stdio::eprintln(value: &str) -> Result<(), IoError>`
- `io::stdio::ewrite(bytes: &[u8]) -> Result<(), IoError>`
- `io::stdio::print(value: &str) -> Result<(), IoError>`
- `io::stdio::println(value: &str) -> Result<(), IoError>`
- `io::stdio::write(bytes: &[u8]) -> Result<(), IoError>`

### `locale`

- `locale::current() -> LocaleId`
- `locale::date_of_day(day_number: i64) -> (i32, u8, u8)`
- `locale::day_number(millis: u64) -> i64`
- `locale::day_of_date(year: i32, month: u8, day: u8) -> i64`
- `locale::format_date(millis: u64, tz: &str, style: DateStyle, loc: &LocaleId) -> String`
- `locale::format_number(value: f64, style: NumberStyle, loc: &LocaleId) -> String`
- `locale::local_now() -> LocalTime`
- `locale::local_time(millis: u64) -> LocalTime`
- `locale::timezone() -> String`
- `locale::today() -> i64`
- `locale::utc_offset(millis: u64) -> i32`
- `locale::weekday_of_day(day_number: i64) -> u8`

### `locale::LocalTime`

- `locale::LocalTime::at_offset(millis: u64, offset_minutes: i32) -> LocalTime`

### `mem`

- `mem::have_room_for(bytes: usize) -> bool`
- `mem::try_grow(v: &mut Vec<T>, additional: usize) -> bool`
- `mem::try_grow_string(s: &mut String, additional: usize) -> bool`
- `mem::try_string(capacity: usize) -> Option<String>`
- `mem::try_vec(capacity: usize) -> Option<Vec<T>>`

### `motion`

- `motion::ease_in_out(t: f32) -> f32`
- `motion::ease_out(t: f32) -> f32`
- `motion::ease_out_back(t: f32) -> f32`
- `motion::mix(a: u32, b: u32, t: f32) -> u32`
- `motion::pulse(now_ms: u64, period_ms: u64) -> f32`
- `motion::smoothstep(t: f32) -> f32`
- `motion::stagger(elapsed_ms: u64, index: usize, step_ms: u64, duration_ms: u64) -> f32`

### `motion::BouncySpring`

- `motion::BouncySpring::rest_at(value: f32, stiffness: f32, bounce: f32) -> BouncySpring`

### `motion::Spring`

- `motion::Spring::rest_at(value: f32, stiffness: f32) -> Spring`

### `net`

- `net::begin(req: Request) -> Result<u64, NetError>`
- `net::cancel(handle: u64) -> ()`
- `net::fetch(req: Request) -> Result<Response, NetError>`
- `net::get(url: &str) -> Result<Vec<u8>, NetError>`
- `net::get_text(url: &str) -> Result<String, NetError>`
- `net::poll(handle: u64) -> FetchStatus`

### `net::listen`

- `net::listen::words(err: &ListenError) -> &str`

### `net::listen::Listener`

- `net::listen::Listener::open(port: u16, scope: Scope) -> Result<Listener, ListenError>`

### `net::ws`

- `net::ws::close(handle: u64) -> ()`
- `net::ws::open(url: &str) -> Result<u64, NetError>`
- `net::ws::send(handle: u64, message: WsMessage) -> Result<(), NetError>`
- `net::ws::send_binary(handle: u64, bytes: &[u8]) -> Result<(), NetError>`
- `net::ws::send_text(handle: u64, text: &str) -> Result<(), NetError>`

### `org`

- `org::all(collection: &str) -> Result<Vec<Entry>, OrgError>`
- `org::delete(collection: &str, id: &str) -> Result<(), OrgError>`
- `org::field(entry: &'a Entry, name: &str) -> Option<&'a Value>`
- `org::get(collection: &str, id: &str) -> Result<Option<Entry>, OrgError>`
- `org::members() -> Result<alloc::vec::Vec<Member>, OrgError>`
- `org::put(collection: &str, id: &str, fields: &[(&str, Value)]) -> Result<(), OrgError>`
- `org::put_text(collection: &str, id: &str, field: &str, text: &str) -> Result<(), OrgError>`
- `org::records(collection: &str, since: Option<&str>) -> Result<Page, OrgError>`
- `org::status() -> Result<Standing, OrgError>`
- `org::status_words(standing: &Standing) -> String`
- `org::sync() -> Result<SyncState, OrgError>`
- `org::text(entry: &'a Entry, name: &str) -> Option<&'a str>`
- `org::who() -> Result<Option<Member>, OrgError>`

### `print`

- `print::outcome_words(outcome: &PrintOutcome) -> &str`
- `print::pick(title: &str) -> Result<Option<Printer>, PrintError>`
- `print::printer(title: &str) -> Result<Option<Printer>, PrintError>`
- `print::remembered() -> Result<Option<Printer>, PrintError>`
- `print::words(err: &PrintError) -> &str`

### `process`

- `process::run(program: &str, args: &[&str], cwd: &str) -> Result<Finished, ProcessError>`
- `process::words(err: &ProcessError) -> &str`

### `process::Process`

- `process::Process::start(program: &str, args: &[&str], cwd: &str) -> Result<Process, ProcessError>`
- `process::Process::start_with_env(program: &str, args: &[&str], cwd: &str, env: &[(&str, &str)]) -> Result<Process, ProcessError>`
- `process::Process::terminal(cwd: &str, cols: u16, rows: u16) -> Result<Process, ProcessError>`

### `random`

- `random::below(bound: u64) -> Result<u64, RandomError>`
- `random::bytes(count: u32) -> Result<Vec<u8>, RandomError>`
- `random::fill(buf: &mut [u8]) -> Result<(), RandomError>`
- `random::shuffle(items: &mut [T]) -> Result<(), RandomError>`
- `random::u64() -> Result<u64, RandomError>`

### `secret`

- `secret::delete(name: &str) -> Result<(), SecretError>`
- `secret::get(name: &str) -> Result<Option<Vec<u8>>, SecretError>`
- `secret::get_text(name: &str) -> Result<Option<String>, SecretError>`
- `secret::names() -> Result<Vec<String>, SecretError>`
- `secret::set(name: &str, secret: &[u8]) -> Result<(), SecretError>`
- `secret::set_text(name: &str, secret: &str) -> Result<(), SecretError>`

### `serial`

- `serial::pick(title: &str) -> Result<Option<Port>, SerialError>`
- `serial::words(err: &SerialError) -> &str`

### `serial::Settings`

- `serial::Settings::baud(baud: u32) -> Settings`

### `shared`

- `shared::code() -> Result<Option<String>, SharedError>`
- `shared::create() -> Result<String, SharedError>`
- `shared::delete(key: &str) -> Result<(), SharedError>`
- `shared::get(key: &str) -> Result<Option<Vec<u8>>, SharedError>`
- `shared::get_text(key: &str) -> Result<Option<String>, SharedError>`
- `shared::join(code: &str) -> Result<(), SharedError>`
- `shared::keys() -> Result<Vec<String>, SharedError>`
- `shared::leave() -> Result<(), SharedError>`
- `shared::set(key: &str, value: &[u8]) -> Result<(), SharedError>`
- `shared::set_text(key: &str, value: &str) -> Result<(), SharedError>`
- `shared::sync() -> Result<bool, SharedError>`

### `sql`

- `sql::execute(statement: &str, params: &[Value]) -> Result<u64, SqlError>`
- `sql::query(statement: &str, params: &[Value]) -> Result<QueryResult, SqlError>`
- `sql::query_one_text(statement: &str, params: &[Value]) -> Result<Option<String>, SqlError>`
- `sql::query_texts(statement: &str, params: &[Value]) -> Result<Vec<String>, SqlError>`
- `sql::transaction(statements: &[String]) -> Result<(), SqlError>`

### `store`

- `store::clear() -> Result<(), StoreError>`
- `store::delete(key: &str) -> Result<(), StoreError>`
- `store::get(key: &str) -> Result<Option<Vec<u8>>, StoreError>`
- `store::get_text(key: &str) -> Result<Option<String>, StoreError>`
- `store::keys() -> Result<Vec<String>, StoreError>`
- `store::set(key: &str, value: &[u8]) -> Result<(), StoreError>`
- `store::set_text(key: &str, value: &str) -> Result<(), StoreError>`

### `time`

- `time::monotonic_nanos() -> u64`
- `time::now_millis() -> u64`
- `time::sleep_millis(millis: u32) -> ()`

### `usb`

- `usb::class_device_request(request: u8, value: u16, index: u16) -> ControlSetup`
- `usb::class_request(request: u8, value: u16, interface: u8) -> ControlSetup`
- `usb::pick(title: &str) -> Result<Option<Device>, UsbError>`
- `usb::vendor_device_request(request: u8, value: u16, index: u16) -> ControlSetup`
- `usb::vendor_request(request: u8, value: u16, interface: u8) -> ControlSetup`
- `usb::words(err: &UsbError) -> &str`

### Methods, called on a value

These are not paths. Get the value first -- `io::stdio::stdout()`,
`fs::open(..)` -- then call the method on it.

- `<>.fract() -> $t`
- `<>.mul_add(a: $t, b: $t) -> $t`
- `<>.powi(n: i32) -> $t`
- `<>.rem_euclid(rhs: $t) -> $t`
- `<>.sin_cos() -> ($t, $t)`

`BouncySpring`

- `<BouncySpring>.settled(target: f32) -> bool`
- `<BouncySpring>.tick(target: f32, dt: f32) -> ()`

`Connection`

- `<Connection>.handle() -> u64`
- `<Connection>.peer() -> Option<String>`
- `<Connection>.read(max_bytes: u32) -> ReadResult`
- `<Connection>.write(bytes: &[u8]) -> Result<u32, NetError>`

`Device`

- `<Device>.bulk_in(endpoint: u8, max: u32, timeout_ms: u32) -> Result<Vec<u8>, UsbError>`
- `<Device>.bulk_out(endpoint: u8, bytes: &[u8], timeout_ms: u32) -> Result<(), UsbError>`
- `<Device>.claim(number: u8) -> Result<(), UsbError>`
- `<Device>.control_in(setup: ControlSetup, length: u16, timeout_ms: u32) -> Result<Vec<u8>, UsbError>`
- `<Device>.control_out(setup: ControlSetup, data: &[u8], timeout_ms: u32) -> Result<(), UsbError>`
- `<Device>.handle() -> u64`
- `<Device>.interrupt_in(endpoint: u8, max: u32, timeout_ms: u32) -> Result<Vec<u8>, UsbError>`
- `<Device>.interrupt_out(endpoint: u8, bytes: &[u8], timeout_ms: u32) -> Result<(), UsbError>`
- `<Device>.name() -> &str`
- `<Device>.product_id() -> u16`
- `<Device>.vendor_id() -> u16`

`File`

- `<File>.read_text() -> Result<String, FsError>`
- `<File>.read_to_end() -> Result<Vec<u8>, FsError>`
- `<File>.write_all(bytes: &[u8]) -> Result<(), FsError>`
- `<File>.write_text(value: &str) -> Result<(), FsError>`

`InputStream`

- `<InputStream>.read_text() -> Result<String, IoError>`
- `<InputStream>.read_to_end() -> Result<Vec<u8>, IoError>`

`Listener`

- `<Listener>.accept() -> Result<Option<Connection>, ListenError>`
- `<Listener>.addresses() -> Result<Vec<ListenAddress>, ListenError>`
- `<Listener>.announce(service_type: &str) -> Result<Announcement, ListenError>`
- `<Listener>.handle() -> u64`
- `<Listener>.port() -> Result<u16, ListenError>`

`OutputStream`

- `<OutputStream>.write_bytes(bytes: &[u8]) -> Result<(), IoError>`
- `<OutputStream>.write_line(value: &str) -> Result<(), IoError>`
- `<OutputStream>.write_text(value: &str) -> Result<(), IoError>`

`Port`

- `<Port>.handle() -> u64`
- `<Port>.name() -> &str`
- `<Port>.open(settings: &Settings) -> Result<(), SerialError>`
- `<Port>.read(max: u32, timeout_ms: Option<u32>) -> Result<Vec<u8>, SerialError>`
- `<Port>.write(bytes: &[u8]) -> Result<(), SerialError>`

`Printer`

- `<Printer>.handle() -> u64`
- `<Printer>.name() -> &str`
- `<Printer>.pdf(bytes: &[u8], copies: u32, paper: PaperSize, title: &str) -> Result<PrintOutcome, PrintError>`
- `<Printer>.png(bytes: &[u8], copies: u32, paper: PaperSize, title: &str) -> Result<PrintOutcome, PrintError>`
- `<Printer>.raw(bytes: &[u8], copies: u32, title: &str) -> Result<PrintOutcome, PrintError>`

`Process`

- `<Process>.close_stdin() -> Result<(), ProcessError>`
- `<Process>.handle() -> u64`
- `<Process>.kill() -> Result<(), ProcessError>`
- `<Process>.read_stderr(max: u32) -> Result<Output, ProcessError>`
- `<Process>.read_stdout(max: u32) -> Result<Output, ProcessError>`
- `<Process>.resize(cols: u16, rows: u16) -> Result<(), ProcessError>`
- `<Process>.wait(timeout_ms: u32) -> Result<Option<ExitStatus>, ProcessError>`
- `<Process>.write(bytes: &[u8]) -> Result<(), ProcessError>`

`Spring`

- `<Spring>.settled(target: f32) -> bool`
- `<Spring>.tick(target: f32, dt: f32) -> ()`

## Spreadsheets: `krate::sheets` (Excel, LibreOffice, CSV)

An app reads the workbook a person opens and writes the one they save. Turn on the `sheets` feature of the `krate` dependency -- `features = ["gui", "sheets"]` (a CLI app: `features = ["sheets"]`). It runs inside the app, `no_std`, with no capability of its own: the bytes come from `ui.dialog:file-open` (or a drop) and go back through `ui.dialog:file-save`, the same in a browser tab as on a desktop.

- `sheets::read(&bytes) -> Result<Workbook, SheetError>` -- an `.xlsx`/`.xlsm` (Excel's own, or one another program exported), an `.ods` (LibreOffice) or a `.csv`, recognised from the bytes. An old binary `.xls` is `Err(SheetError::OldExcel)`; show `e.message()`, which tells the person to save it as `.xlsx`.
- `Workbook { sheets: Vec<Sheet> }`, `book.sheet("Orders")` (ignores case).
- `Sheet { name: String, rows: Vec<Vec<Cell>> }`: `sheet.get(row, col) -> &Cell` (from 0; `Cell::Empty` past the end -- never index `rows[r][c]`), `sheet.height()`, `sheet.width()`, `sheet.set(row, col, cell)`, `sheet.push_row(vec![..])`, `Sheet::new("name")`, `Sheet::column_name(27)` -> `"AB"`.
- `Cell::{Empty, Text(String), Number(f64), Bool(bool), Date(DateTime), Error(String)}`. A formula comes through as the value it last calculated; dates are recognised from the cell's format. `cell.to_text()` is what the cell shows (`0.1 + 0.2` shows `0.3`, dates `2024-03-15`), `cell.as_number()` reads a number or numeric text, `cell.as_str()`, `cell.is_empty()`. Build cells with `Cell::from("text")`, `Cell::from(12.5)`, `Cell::from(3)`, `Cell::from(true)`.
- `DateTime { year, month, day, hour, minute, second }`: `DateTime::date(2024, 3, 15).at(9, 30, 0)`, `.to_text()`, `.to_iso()`, `DateTime::parse_iso(s)`, `.day_number()` (the same count as `krate::locale::today()`, so "overdue" is `d.day_number() < krate::locale::today()`), `DateTime::from_serial(45366.0)` / `.to_serial()` for Excel's date numbers.
- `sheets::write_xlsx(&workbook) -> Vec<u8>` -- a standard `.xlsx` workbook, every type kept, dates as dates, sheet names made acceptable to Excel. `sheets::write_csv(&sheet) -> String` and `sheets::read_csv(&text) -> Sheet` (cells from CSV are text; `as_number()` reads them).

Formatting, merged-cell layout, charts and the formulas themselves are not read or written; values are. A value hidden under a merged range is dropped, as the sheet shows it.

Open a workbook, show it as a table, export a summary:

```rust
use alloc::vec;
use krate::gfx::{canvas2d, types as gfx};
use krate::sheets::{self, Cell, Sheet, Workbook};
use krate::ui::dialog;

// Open: the person's pick is the permission (`ui.dialog:file-open`).
fn open_workbook(win: u64) -> Result<Option<Workbook>, &'static str> {
    let Ok(Some(chosen)) = dialog::open_file(win, "Open a workbook", "xlsx,xlsm,ods,csv") else {
        return Ok(None); // they cancelled
    };
    let bytes = krate::fs::read_chosen(&chosen.token).map_err(|_| "That file could not be read.")?;
    sheets::read(&bytes).map(Some).map_err(|e| e.message())
}

// Show: a grid of `to_text()`, a page at a time.
fn draw_table(canvas: u64, sheet: &Sheet, first_row: usize, ink: gfx::Color) {
    for r in first_row..sheet.height().min(first_row + 30) {
        let y = 28.0 + (r - first_row) as f32 * 22.0;
        for c in 0..sheet.width().min(8) {
            let text = sheet.get(r, c).to_text();
            let at = gfx::Point { x: 16.0 + c as f32 * 120.0, y };
            let _ = canvas2d::draw_text(canvas, &text, at, 14.0, ink);
        }
    }
}

// Export: a new sheet, saved where the person says (`ui.dialog:file-save`).
fn export_totals(win: u64, sheet: &Sheet) {
    let mut out = Sheet::new("Totals");
    out.push_row(vec![Cell::from("Item"), Cell::from("Total")]);
    for row in sheet.rows.iter().skip(1) {
        let name = row.first().map(Cell::to_text).unwrap_or_default();
        let total: f64 = row.iter().skip(1).filter_map(Cell::as_number).sum();
        out.push_row(vec![Cell::from(name), Cell::from(total)]);
    }
    let bytes = sheets::write_xlsx(&Workbook { sheets: vec![out] });
    if let Ok(Some(chosen)) = dialog::save_file(win, "Save the totals", "totals.xlsx", "xlsx") {
        let _ = krate::fs::write_chosen(&chosen.token, &bytes);
    }
}
```

`apps/krate-sheets-probe` reads an Excel file and a LibreOffice file, writes both back, and checks every value. An app that turns a team's workbook into an app keeps the data in `store.sql` or `store.kv` after the first import, and offers Export so the spreadsheet is never a dead end.

## Machines: `krate::modbus` and `krate::mqtt` (PLCs, instruments, brokers)

An app reads a machine's registers and publishes its readings. Turn on the feature of the `krate` dependency -- `features = ["gui", "modbus"]`, `"mqtt"`, or both (a CLI app leaves out `"gui"`). Neither has a capability of its own: Modbus RTU runs over the serial port the person picked (`device.serial`), Modbus TCP and MQTT over a TCP connection to the host the manifest declares (`net.connect:<host>:502`, `net.connect:<host>:1883`). Every call waits at most its timeout and fails with words (`e.message()`); nothing a device sends can crash the app.

- `modbus::Client::rtu(port, unit)` -- `port` from `krate::serial::pick`, already `open`ed with the device's settings; `unit` 1 to 247 (0 sends a write to every device and waits for nothing). `modbus::Client::tcp(host, 502, unit) -> Result<Client, ModbusError>`.
- `client.read_holding_registers(address, count)` and `read_input_registers(..) -> Result<Vec<u16>, ModbusError>` (1 to 125), `read_coils(..)` and `read_discrete_inputs(..) -> Vec<bool>` (1 to 2000), exactly as many as asked. `write_register(address, u16)`, `write_registers(address, &[u16])`, `write_coil(address, bool)`, `write_coils(address, &[bool])`. Addresses count from 0: the register a manual calls 40001 is holding register 0, 30001 input register 0. `set_timeout(ms)` (default 1000), `set_unit(unit)`.
- `ModbusError::{TimedOut, Exception(Exception), BadCrc, BadReply(..), BadRequest(..), Link(..)}`; `Exception::IllegalDataAddress` is the device saying that register does not exist. A value in two registers: `modbus::f32_from(high, low)`, `u32_from`, `i32_from`, `f32_to(value)` (if it reads as nonsense, the device keeps the low word first: swap them).
- `mqtt::Client::connect(host, 1883, &mqtt::Options::new("client-id"))` -- `.login(user, password)`, `.keep_alive(secs)` (default 60), `.timeout(ms)` (default 5000). Clean sessions, MQTT 3.1.1.
- `client.publish(topic, payload, QoS::AtLeastOnce)` waits for the broker's receipt (`QoS::AtMostOnce` does not); `publish_retained(..)` keeps it as the topic's last value. `subscribe(filter, qos)` (`+` one level, `#` everything below) returns the QoS granted; `unsubscribe(filter)`.
- `client.poll() -> Result<Option<Message>, MqttError>` never waits: call it every turn of the event loop -- it also sends the keep-alive pings, so call it at least once a keep-alive period. `client.receive(wait_ms)` waits for one (a CLI app). `Message { topic, payload, qos, retained }`, `message.text()`. `client.disconnect()`.
- `MqttError::{Refused(Refusal), TimedOut(..), SubscribeRefused, Protocol(..), BadTopic(..), BadOptions(..), TooLarge, Link(..)}`; `Refusal::BadLogin` is a wrong user name or password. After `Link` or `TimedOut` the connection is gone: connect again.

Not there yet, so do not promise it: MQTT over TLS (port 8883) -- an app's sockets are plain TCP; MQTT 5; QoS 2; Modbus ASCII. Keep a broker password in `krate::secret` (`store.secret`), never in the source.

Read a holding register over RTU:

```rust
use alloc::string::String;
use krate::{modbus, serial};

// `device.serial` in the manifest; the person picks the controller.
fn connect_controller() -> Result<Option<modbus::Client>, String> {
    let picked = serial::pick("Choose the temperature controller");
    let Some(port) = picked.map_err(|e| String::from(serial::words(&e)))? else {
        return Ok(None); // they cancelled
    };
    port.open(&serial::Settings::baud(9600))
        .map_err(|e| String::from(serial::words(&e)))?;
    Ok(Some(modbus::Client::rtu(port, 1))) // unit address 1
}

// Register 40001 (address 0) holds tenths of a degree.
fn read_celsius(controller: &mut modbus::Client) -> Result<f32, String> {
    let regs = controller.read_holding_registers(0, 1).map_err(|e| e.message())?;
    Ok(f32::from(regs[0]) / 10.0)
}
```

Publish a reading over MQTT and hear the set point:

```rust
use alloc::{format, string::String};
use krate::mqtt::{self, QoS};

// `net.connect:broker.lab.local:1883` and `store.secret` in the manifest.
fn open_broker() -> Result<mqtt::Client, String> {
    let password = krate::secret::get_text("broker").ok().flatten().unwrap_or_default();
    let options = mqtt::Options::new("oven-7").login("lab", &password);
    let mut broker =
        mqtt::Client::connect("broker.lab.local", 1883, &options).map_err(|e| e.message())?;
    broker
        .subscribe("lab/oven-7/setpoint", QoS::AtLeastOnce)
        .map_err(|e| e.message())?;
    Ok(broker)
}

fn publish_reading(broker: &mut mqtt::Client, celsius: f32) -> Result<(), String> {
    let text = format!("{celsius:.1}");
    broker
        .publish("lab/oven-7/celsius", text.as_bytes(), QoS::AtLeastOnce)
        .map_err(|e| e.message())
}

// Every turn of the event loop.
fn hear_setpoint(broker: &mut mqtt::Client, setpoint: &mut f32) -> Result<(), String> {
    while let Some(message) = broker.poll().map_err(|e| e.message())? {
        if let Some(value) = message.text().and_then(|t| t.trim().parse().ok()) {
            *setpoint = value;
        }
    }
    Ok(())
}
```

`apps/krate-machines-probe` runs both against a device and a broker simulated inside the app. Poll a machine on a timer, not in a tight loop (once a second is plenty for most sensors), and show the last good reading with its time when a read fails.

---

# 2. Capabilities: what a manifest may declare

Declare in `manifest.toml` only the capabilities the app actually uses. A
name outside this list is refused when the app is packed. The ones marked
*default* are granted to every app and must NOT be declared -- declaring one
is an error. Scoped names (`<path-glob>`, `<host>:<port>`) must be narrowed
to exactly what the app needs, e.g. `fs.read:notes/**`.

People open a shared app from a link in any browser, phones included.
*Opens from a link?* says which capabilities work there; the rest work in
Krate on Mac, Windows and Linux, and from a link the app opens and says so
when it reaches one. When a request does not need a computer-only
capability, do not use one: an app that fully opens from a link is the one
people can send. check-app ends with a note naming any it found.

## Available to every app (CLI and GUI)

| capability | default-granted? | opens from a link? | notes |
|---|---|---|---|
| `io.stdin` | yes | computer only | read stdin |
| `io.stdout` | yes | yes | print to stdout |
| `io.stderr` | yes | yes | print to stderr |
| `io.args` | yes | yes | read command-line args |
| `io.log` | yes | yes | structured logging |
| `fs.read:<path-glob>` | no | yes | read files under a folder |
| `fs.write:<path-glob>` | no | yes | write files under a folder |
| `fs.list:<path-glob>` | no | yes | list a folder |
| `store.kv` | no | yes | the app's own key-value store: keys up to 256 bytes, values up to 1 MiB, 16 MiB per app; set returns an error past these, so check it. Settings and lists go here; a document goes in a file |
| `store.sql` | no | yes | the app's own SQL database |
| `store.secret` | no | yes | secrets encrypted at rest (passwords, tokens); not the OS keychain |
| `store.shared` | no | yes | share a key-value bucket with everyone holding its invite code |
| `store.org` | no | yes | keep records for the whole team in its organisation's store, with no backend |
| `store.group:<group-name>` | no | computer only | share a key-value store with the same publisher's other apps, in a named group its signed list admits |
| `memory.budget:<MiB>` | no | yes | more memory than the default, in MiB (up to 3584); the person sees it at consent |
| `random.bytes` | no | yes | entropy (also what getrandom/rand need) |
| `process.run:<program>` | no | computer only | run one program on the computer, named bare (`process.run:cargo`): found on PATH or ~/.cargo/bin; it can do what the person can |
| `process.terminal` | no | computer only | the person's own shell in a terminal the app draws |
| `device.serial` | no | in Chrome and Edge | a serial device the person picks from the computer's own list (an instrument, a sensor, a board); only the picked one is reachable |
| `device.printer` | no | computer only | print documents and labels to a printer the person picks from the computer's own list, remembered for the app so later prints ask nothing |
| `device.usb:<vendor-id>:<product-id>` | no | in Chrome and Edge | a USB device the person picks, of a model named by its vendor and product ids in hex (`device.usb:1915:7777`, one entry a model); raw bulk, interrupt and class or vendor control transfers, never keyboards, mice, storage, audio, video or hubs |
| `fs.remove:<path-glob>` | no | yes | delete under a folder |
| `fs.mkdir:<path-glob>` | no | yes | make folders |
| `net.connect:<host>:<port>` | no | yes | reach a host and port |
| `net.listen:<port>` | no | computer only | let other devices on the network open the app on one port, 1024 or above (`net.listen:8080`); this computer alone needs only the declaration; the same yes lets the app show its network address and be found by name (`net::listen::Listener`: `open`, `accept`, `addresses`, `announce`) |
| `net.connection:<connection-name>` | no | computer only | an organisation's company connection by name: its API, with a credential Krate adds and the app never sees (section 2c, rule 8) |
| `time.clock` | yes | yes | wall-clock time |
| `time.monotonic` | yes | yes | a monotonic timer |
| `time.sleep` | yes | yes | sleep |
| `locale.info` | yes | yes | the user's locale |
| `locale.format` | yes | yes | locale-aware number/date formatting |

## GUI apps only (a window, drawing, sound)

| capability | default-granted? | opens from a link? | notes |
|---|---|---|---|
| `ui.window:create` | yes | yes | open a window (every GUI app declares this) |
| `ui.clipboard:read` | no | yes | read/write the clipboard |
| `ui.clipboard:write` | no | yes | read/write the clipboard |
| `ui.menu:system` | no | computer only | a system menu |
| `ui.open-url` | no | yes | hand a link to the browser |
| `ui.notify` | no | yes | a desktop notification |
| `ui.tray` | no | computer only | an icon in the menu bar or notification area (krate::ui::tray); the app may keep running there with no window |
| `ui.dropzone:<mime-type>` | no | yes | accept dragged files |
| `ui.dialog:message` | yes | yes | a message box (no file access; default-granted) |
| `ui.dialog:confirm` | yes | yes | a yes/no question box (no file access; default-granted) |
| `ui.dialog:*` | no | yes | system file dialogs (open a file or folder, save a file); the person's pick is the grant |
| `ui.dialog:file-open` | no | yes | system file dialogs (open a file or folder, save a file); the person's pick is the grant |
| `ui.dialog:file-save` | no | yes | system file dialogs (open a file or folder, save a file); the person's pick is the grant |
| `ui.dialog:open-folder` | no | yes, to read it | system file dialogs (open a file or folder, save a file); the person's pick is the grant |
| `gfx.gpu:basic` | yes | computer only | GPU drawing (canvas2d present today) |
| `gfx.gpu:compute` | no | computer only | GPU compute -- NOT implemented yet; do not declare it |
| `audio.playback` | yes | yes | play sound |
| `audio.capture` | no | yes | record from the microphone |
| `camera.capture` | no | yes | see through the camera |
| `location.read` | no | yes | where the phone is; the person is asked on Krate's sheet and by the phone itself |
| `bluetooth.connect` | no | computer only | Bluetooth devices the person picks in Krate's own list; only the picked one is reachable |
| `photos.add` | no | computer only | add pictures to the person's photo library (add-only: the app never sees the library) |

Mark `required = true` on a capability the app cannot begin without -- the verification run withholds it and the app must refuse to start (exit 5). A saving app marks `fs.write` required. `ui.window:create` is declared `required = true` by convention, but withholding a window just closes the app, so it is not the withheld gate; a GUI app whose only non-default capability is its window has nothing to withhold, which is fine. Do not mark required a capability the `quick` verification path never reaches, or the app fails its own wall test after building cleanly.

"Cannot begin without" means the app it CLAIMS to be, not just a window that opens. A music player without `audio.playback` is not a music player -- it is a silent picture of one -- so mark that capability required. Ask: if this one capability were withheld, would the app still be the thing the request asked for? If no, it is required. A drawing app's canvas, a music player's audio, a recorder's microphone, **a webcam app's camera**: required. A capability the app only uses for a nice-to-have corner is genuinely optional; the app's whole reason for existing is not.

The person is asked about both kinds when the app first opens. An optional one is marked optional and can be said no to: the app then opens without it and the no is kept, so the app must still work, and the control that needs it must say plainly what it cannot do instead of failing silently. A notes app with a voice-memo button marks `audio.capture` optional; a recorder marks it required. A required one said no to means the app does not open.
**Devices from a link.** `device.serial` and `device.usb:<vendor>:<product>` work
in Krate on a computer and also from a link in Chrome or Edge: the browser's own
device list is the person's pick, and for USB it shows only the models the
manifest names. Call `serial::pick` or `usb::pick` from a button the person taps
(a browser shows its list only inside a tap; otherwise Krate asks for one more).
Safari and Firefox answer `Err(Unavailable)` with words that say to open the app
in Chrome or Edge, or in Krate: show `serial::words(&err)` or `usb::words(&err)`.
Printing what the window shows (`ui::print`) uses the browser's print dialog.


## Your own GPU renderer: krate:gpu (a modern-looking 3D game)

`scene3d` and `canvas2d` cover almost every app. Reach for `krate::gpu` when the
app IS a renderer: a 3D game that should look current (a real sky, volumetric
clouds, sun shadows, PBR materials, bloom), a shader piece, a compute job. It
needs no capability -- declare no `gfx.gpu:*` -- and the same app runs on a
computer (Metal, Vulkan, Direct3D 12) and from a link in a browser tab on the
page's WebGPU (Safari 26+, Chrome 121+, Chrome on Android).

It is WebGPU's object model with host handles. `use krate::gpu::gpu as g;` and
`use krate::bindings::krate::gpu::types as t;`. Put a `canvas` widget in the
tree, then `g::create_surface(win, canvas_id)`, `g::request_adapter`,
`g::request_device`, `g::get_surface_capabilities` and pick a format ending in
`-srgb` (otherwise encode sRGB in your last shader). Each frame:
`g::surface_pixel_size` (configure the surface again when it changes),
`g::current_texture` (skip the frame on `Outdated` or `Occluded`), one
`g::create_command_encoder`, one `g::encode_render_pass(enc, &desc, &commands)`
per pass with every draw of that pass in the one list, `g::finish_encoder`,
`g::submit`, `g::present`, and `g::release` the frame's view. `present` paces to
the display.

The rules that decide whether it runs everywhere:

- Shaders are WGSL only. `create_shader_module` returns `Err(ShaderError)` with
  the line, column and message: print them. A browser compiles your WGSL itself
  and is stricter than a computer. Sample with `textureSampleLevel(tex, samp, uv,
  0.0)` (and `textureSampleCompareLevel` for shadows): a plain `textureSample`
  inside an `if` or a loop that depends on a value is refused in a tab and
  accepted on a computer. Never name a variable with a reserved word: `patch`,
  `filter`, `target`, `sample`, `ref`, `type`, `mod`, `self`, `set`, `shared`,
  `smooth`, `layout`, `meta` and `pass` are all refused.
- No push constants (immediates), binding arrays, counted multi-draws or
  timestamps between passes: a tab answers `unsupported`. Per-frame values go in
  one uniform buffer written once a frame with `g::write_buffer`.
- Every host call costs microseconds in a tab. Build every pipeline, buffer,
  texture, sampler and bind group once at start; per frame write the uniforms,
  encode the passes and submit once: a few dozen calls. Thousands of small calls
  a frame run on a computer and crawl on a phone.
- Make the bind group layouts yourself (`create_bind_group_layout`) and share one
  across the pipelines that use it. `layout: None` drops every binding a shader
  does not use, and a bind group with an extra entry is then refused.
- `r32float` textures cannot be filtered: read them with `textureLoad`, and bind
  them as `TextureSampleType::Float(false)`.
- Draw the 3D into a float target (`rgba16float`) capped at about 2 million
  pixels, then tone-map onto the window in the last pass. A Retina or phone
  screen at full size is several times the work for no visible gain.
- Reversed depth (clear 0, compare `Greater`, a projection with the near plane at
  1 and infinity at 0) keeps distant hills from flickering into each other.
- Touch: a finger on a GPU-drawn canvas is a held primary press. Each frame read
  `pointer::button_held(PointerButton::Primary)` and `pointer::position(win)`,
  and steer by how far the finger moved from where it landed, like a stick.
  Take where it landed from the press event (`Event::Pointer` with `pressed`,
  its `x` and `y`), not from the first frame that sees the button held: a quick
  press and drag can both happen between two frames.
- One-shot keys (restart, a toggle) come from `events::poll()` key events, not
  `key_held`, which misses a tap that starts and ends between two frames.

The `quick` check run has no window. Open the device, build every pipeline (a
shader or pipeline mistake shows here, with its line), draw a few frames into a
texture of your own (`RENDER_ATTACHMENT | COPY_SRC`), read it back
(`copy_texture_to_buffer`, `map_buffer`, `read_mapped`) and print its mean
brightness, then drive the game's own controls in code and print what each did
(`climbed:`, `turned_left:`, `rings:`, `crashed:`).

What looks modern, in techniques that fit in one app with no asset files:

- Sky: Hillaire's atmosphere (2020). A 256x64 transmittance table once and a
  ~200x120 sky-view table each frame, both drawn as full-screen passes. Sample
  them for the sky, the sun's colour at any height, sky light on surfaces, and
  haze with distance.
- Clouds: ray-march a slab of air at half resolution through a tiling 3D noise
  texture (64x64x64 rgba8 made at start: value noise carved by Worley cells),
  shaped by a 2D weather map. Five steps toward the sun per sample, Beer's law
  with a powder term, a two-lobe Henyey-Greenstein phase; jitter the start per
  pixel and frame.
- Shadows: two cascades in one 2048x2048, 2-layer `depth32float` texture, a near
  box around the player and a far one for the hills, each snapped to whole
  texels; 3x3 `textureSampleCompareLevel` taps.
- Materials: GGX with Smith visibility and Schlick Fresnel. Terrain coloured by
  height and slope; water as Fresnel between the sky's reflection and a sea bed
  seen through absorbing water, with the sun's highlight on the waves.
- Terrain: a height grid as an `r32float` texture and one index buffer. The
  vertex shader reads the height by `vertex_index`, so there is no vertex buffer.
- Bloom: a 13-tap downsample to 1/32 size and a tent upsample added back, mixed
  in at about 4%, then an ACES curve.

`apps/krate-longlight` in Krate's repository does all of this in about 3,500
lines (a quarter of them shaders), a 280 KB component and a 750 KB .krate, at 58
to 60 fps on an M4 Mac natively and in Chromium and WebKit tabs.
`apps/krate-gpu-probe` is the smallest: one lit cube.

---

# 4. The GUI world: ui / gfx / audio / speech

A windowed app reaches these through the SDK, the same crate a CLI app
uses, with its `gui` feature on:

```toml
[dependencies]
krate = { path = "<sdk>/crates/bindings-rust", features = ["gui"] }
```

Then the interfaces below are `krate::<package>::<interface>::<fn>`, e.g.
`krate::ui::window::create("Title", size)`,
`krate::gfx::canvas2d::present(canvas)`, `krate::ui::events::wait(None)`.
Records live in each package's `types` module (`krate::ui::types::WindowSize`)
and are re-exported beside the functions that use them. Signatures are WIT,
so `list<u8>` is a Rust `Vec<u8>`/`&[u8]`, `result<t, e>` is `Result<T, E>`,
and kebab-case names become snake_case in Rust. The app implements
`krate::Guest` and ends with `krate::export!(Component);` -- no generated
`bindings` module of its own, no `mod bindings;`.

The `gui` feature is what makes the component declare the gui world, so a
windowed app MUST have it and a CLI app MUST NOT.

The shared Phase 2 helpers in section 1 (`krate::store::get(key)`,
`krate::random::bytes(count)`, `krate::fs`, `krate::net`) work unchanged in a
GUI app: the gui world imports everything the cli world does. The raw
bindings are still reachable as `krate::bindings::krate::<package>::...` when a
shape the helpers do not cover is needed. Every shipped GUI app under `apps/`
takes this path, so any of them is a model for the wiring.

## `gfx`

- `canvas2d::bind: func(window: u64, widget: u64) -> result<u64, gfx-error>`
- `canvas2d::canvas-size: func(canvas: u64) -> result<size, gfx-error>`
- `canvas2d::set-design-size: func(canvas: u64, size: size) -> result<_, gfx-error>`
- `canvas2d::set-clip: func(canvas: u64, x: f32, y: f32, w: f32, h: f32) -> result<_, gfx-error>`
- `canvas2d::clear-clip: func(canvas: u64) -> result<_, gfx-error>`
- `canvas2d::clear: func(canvas: u64, fill: color) -> result<_, gfx-error>`
- `canvas2d::fill-rect: func(canvas: u64, area: rect, fill: color) -> result<_, gfx-error>`
- `canvas2d::stroke-rect: func(canvas: u64, area: rect, stroke: color, width: f32) -> result<_, gfx-error>`
- `canvas2d::fill-round-rect: func(canvas: u64, area: rect, radii: corner-radii, fill: color) -> result<_, gfx-error>`
- `canvas2d::stroke-round-rect: func(canvas: u64, area: rect, radii: corner-radii, width: f32, stroke: color) -> result<_, gfx-error>`
- `canvas2d::drop-shadow-round-rect: func(canvas: u64, area: rect, radii: corner-radii, blur: f32, shadow: color) -> result<_, gfx-error>`
- `canvas2d::linear-gradient-stops: func(canvas: u64, area: rect, angle-degrees: f32, stops: list<gradient-stop>) -> result<_, gfx-error>`
- `canvas2d::draw-text-styled: func(canvas: u64, text: string, origin: point, font-size: f32, ink: color, style: text-style) -> result<_, gfx-error>`
- `canvas2d::measure-text-styled: func(canvas: u64, text: string, font-size: f32, style: text-style) -> result<text-metrics, gfx-error>`
- `canvas2d::stroke-arc: func(canvas: u64, center: point, radius: f32, start-degrees: f32, sweep-degrees: f32, width: f32, stroke: color) -> result<_, gfx-error>`
- `canvas2d::draw-pixels-round: func(canvas: u64, area: rect, radii: corner-radii, width: u32, height: u32, rgba: list<u8>) -> result<_, gfx-error>`
- `canvas2d::fill-circle: func(canvas: u64, center: point, radius: f32, fill: color) -> result<_, gfx-error>`
- `canvas2d::stroke-circle: func(canvas: u64, center: point, radius: f32, width: f32, stroke: color) -> result<_, gfx-error>`
- `canvas2d::radial-gradient: func(canvas: u64, center: point, radius: f32, inner: color, outer: color) -> result<_, gfx-error>`
- `canvas2d::linear-gradient: func(canvas: u64, area: rect, top: color, bottom: color) -> result<_, gfx-error>`
- `canvas2d::draw-text: func(canvas: u64, text: string, origin: point, font-size: f32, ink: color) -> result<_, gfx-error>`
- `canvas2d::measure-text: func(canvas: u64, text: string, font-size: f32) -> result<text-metrics, gfx-error>`
- `canvas2d::draw-pixels: func(canvas: u64, area: rect, width: u32, height: u32, rgba: list<u8>) -> result<_, gfx-error>`
- `canvas2d::draw-sprite: func(canvas: u64, center: point, dst: size, angle: f32, width: u32, height: u32, rgba: list<u8>) -> result<_, gfx-error>`
- `canvas2d::present: func(canvas: u64) -> result<_, gfx-error>`
- `canvas-images::keep: func(canvas: u64, width: u32, height: u32, rgba: list<u8>) -> result<u64, gfx-error>`
- `canvas-images::draw: func(canvas: u64, image: u64, area: rect) -> result<_, gfx-error>`
- `canvas-images::draw-round: func(canvas: u64, image: u64, area: rect, radii: corner-radii) -> result<_, gfx-error>`
- `canvas-images::forget: func(canvas: u64, image: u64)`
- `canvas-text::draw-turned: func(canvas: u64, text: string, at: point, font-size: f32, ink: color, style: text-style, quarter-turns: u8) -> result<_, gfx-error>`
- `pdf::open: func(bytes: list<u8>) -> result<u64, gfx-error>`
- `pdf::page-count: func(doc: u64) -> result<u32, gfx-error>`
- `pdf::page-size: func(doc: u64, page: u32) -> result<tuple<f32, f32>, gfx-error>`
- `pdf::render: func(doc: u64, page: u32, scale: f32) -> result<page-pixels, gfx-error>`
- `pdf::page-text: func(doc: u64, page: u32) -> result<list<text-span>, gfx-error>`
- `pdf::close: func(doc: u64)`
- `scene3d::bind: func(window: u64, widget: u64) -> result<u64, gfx-error>`
- `scene3d::clear: func(scene: u64, sky: color) -> result<_, gfx-error>`
- `scene3d::camera: func(scene: u64, eye: list<f32>, look-at: list<f32>, fov-degrees: f32) -> result<_, gfx-error>`
- `scene3d::light: func(scene: u64, direction: list<f32>) -> result<_, gfx-error>`
- `scene3d::triangles: func(scene: u64, vertices: list<f32>, tint: color) -> result<_, gfx-error>`
- `scene3d::place: func(scene: u64, vertices: list<f32>, translate: list<f32>, rotate-degrees: list<f32>, scale: f32, tint: color) -> result<_, gfx-error>`
- `scene3d::upload-texture: func(scene: u64, width: u32, height: u32, rgba: list<u8>) -> result<u64, gfx-error>`
- `scene3d::textured: func(scene: u64, vertices: list<f32>, uvs: list<f32>, texture: u64, tint: color) -> result<_, gfx-error>`
- `scene3d::smooth: func(scene: u64, vertices: list<f32>, normals: list<f32>, uvs: list<f32>, texture: u64, tint: color) -> result<_, gfx-error>`
- `scene3d::set-lighting: func(scene: u64, lighting: lighting) -> result<_, gfx-error>`
- `scene3d::normal-mapped: func(scene: u64, vertices: list<f32>, normals: list<f32>, tangents: list<f32>, uvs: list<f32>, texture: u64, normal-texture: u64, tint: color) -> result<_, gfx-error>`
- `scene3d::unlit: func(scene: u64, vertices: list<f32>, uvs: list<f32>, texture: u64, tint: color) -> result<_, gfx-error>`
- `scene3d::cull-back-faces: func(scene: u64, enabled: bool) -> result<_, gfx-error>`
- `scene3d::present: func(scene: u64) -> result<_, gfx-error>`
- `video::open: func(source: string) -> result<u64, gfx-error>`
- `video::play: func(video: u64) -> result<_, gfx-error>`
- `video::pause: func(video: u64) -> result<_, gfx-error>`
- `video::seek: func(video: u64, millis: u64) -> result<_, gfx-error>`
- `video::set-looping: func(video: u64, looping: bool) -> result<_, gfx-error>`
- `video::set-muted: func(video: u64, muted: bool) -> result<_, gfx-error>`
- `video::set-volume: func(video: u64, volume: f32) -> result<_, gfx-error>`
- `video::set-rate: func(video: u64, rate: f32) -> result<_, gfx-error>`
- `video::start-floating: func(video: u64) -> result<_, gfx-error>`
- `video::stop-floating: func(video: u64)`
- `video::floating: func(video: u64) -> bool`
- `video::state: func(video: u64) -> result<video-state, gfx-error>`
- `video::draw: func(canvas: u64, video: u64, area: rect) -> result<_, gfx-error>`
- `video::draw-round: func(canvas: u64, video: u64, area: rect, radii: corner-radii) -> result<_, gfx-error>`
- `video::close: func(video: u64)`

## `ui`

- `window::create: func(title: string, size: window-size) -> result<u64, ui-error>`
- `window::show: func(window: u64) -> result<_, ui-error>`
- `window::close: func(window: u64) -> result<_, ui-error>`
- `window::set-title: func(window: u64, title: string) -> result<_, ui-error>`
- `window::set-size: func(window: u64, size: window-size) -> result<_, ui-error>`
- `window::set-state: func(window: u64, state: window-state) -> result<_, ui-error>`
- `window::request-redraw: func(window: u64) -> result<_, ui-error>`
- `window::set-full-bleed: func(window: u64, enabled: bool) -> result<_, ui-error>`
- `tree::set-root: func(window: u64, root: widget-node) -> result<_, ui-error>`
- `tree::upsert-node: func(window: u64, node: widget-node) -> result<_, ui-error>`
- `tree::remove-node: func(window: u64, widget: u64) -> result<_, ui-error>`
- `tree::focus-node: func(window: u64, widget: u64) -> result<_, ui-error>`
- `tree::set-enabled: func(window: u64, widget: u64, enabled: bool) -> result<_, ui-error>`
- `image::set-pixels: func(window: u64, widget: u64, pixels: image-pixels) -> result<_, ui-error>`
- `image::clear: func(window: u64, widget: u64) -> result<_, ui-error>`
- `events::poll: func() -> option<event>`
- `events::wait: func(timeout-millis: option<u32>) -> option<event>`
- `events::key-held: func(key: string) -> bool`
- `events::gamepad-connected: func() -> bool`
- `events::gamepad-held: func(button: string) -> bool`
- `events::gamepad-axis: func(axis: string) -> f32`
- `pointer::position: func(window: u64) -> option<tuple<f32, f32>>`
- `pointer::button-held: func(button: pointer-button) -> bool`
- `pointer::take-motion: func(window: u64) -> tuple<f32, f32>`
- `pointer::capture: func(window: u64) -> result<_, ui-error>`
- `pointer::release: func(window: u64)`
- `pointer::captured: func(window: u64) -> bool`
- `screen::facts: func(window: u64) -> screen-facts`
- `web-page::open: func(window: u64, address: string, x: f32, y: f32, width: f32, height: f32) -> result<u64, ui-error>`
- `web-page::place: func(page: u64, x: f32, y: f32, width: f32, height: f32) -> result<_, ui-error>`
- `web-page::go: func(page: u64, address: string) -> result<_, ui-error>`
- `web-page::back: func(page: u64)`
- `web-page::state: func(page: u64) -> result<page-state, ui-error>`
- `web-page::close: func(page: u64)`
- `accessibility::describe: func(window: u64, elements: list<element>) -> result<_, ui-error>`
- `accessibility::screen-reader-on: func() -> bool`
- `appearance::current: func() -> look`
- `haptics::available: func() -> bool`
- `haptics::play: func(feel: feel)`
- `haptics::impact: func(strength: f32)`
- `motion::available: func() -> bool`
- `motion::read: func() -> option<reading>`
- `location::available: func() -> bool`
- `location::current: func() -> result<position, location-error>`
- `bluetooth::available: func() -> bool`
- `bluetooth::choose: func(window: u64, service: string, title: string) -> result<option<device>, bluetooth-error>`
- `bluetooth::read: func(device: u64, service: string, characteristic: string) -> result<list<u8>, bluetooth-error>`
- `bluetooth::write: func(device: u64, service: string, characteristic: string, data: list<u8>, with-response: bool) -> result<_, bluetooth-error>`
- `bluetooth::subscribe: func(device: u64, service: string, characteristic: string) -> result<_, bluetooth-error>`
- `bluetooth::notifications: func(device: u64) -> list<notification>`
- `bluetooth::connected: func(device: u64) -> bool`
- `bluetooth::disconnect: func(device: u64)`
- `text-entry::start: func(window: u64) -> bool`
- `text-entry::stop: func(window: u64)`
- `composition::set-caret: func(window: u64, x: f32, y: f32, width: f32, height: f32)`
- `composition::composing: func(window: u64) -> option<composing-text>`
- `composition::finish: func(window: u64) -> string`
- `touch::touches: func(window: u64) -> list<touch-point>`
- `dialog::message: func(window: u64, title: string, body: string) -> result<_, ui-error>`
- `dialog::confirm: func(window: u64, title: string, body: string) -> result<bool, ui-error>`
- `dialog::open-file: func(window: u64, title: string, filter: string) -> result<option<chosen-file>, ui-error>`
- `dialog::save-file: func(window: u64, title: string, suggested: string, filter: string) -> result<option<chosen-file>, ui-error>`
- `dialog::open-folder: func(window: u64, title: string) -> result<option<chosen-folder>, ui-error>`
- `clipboard::read-text: func() -> result<string, ui-error>`
- `clipboard::write-text: func(text: string) -> result<_, ui-error>`
- `menu::set-items: func(window: u64, items: list<menu-item>) -> result<_, ui-error>`
- `launcher::open-url: func(url: string) -> result<_, launch-error>`
- `photos::pick: func(window: u64, limit: u32) -> result<list<chosen-file>, photos-error>`
- `photos::save: func(window: u64, data: list<u8>) -> result<_, photos-error>`
- `share::share: func(window: u64, text: option<string>, url: option<string>, files: list<shared-file>) -> result<bool, share-error>`
- `sign-in::pkce: func() -> tuple<string, string>`
- `sign-in::start: func(window: u64, authorize-url: string, callback-scheme: string) -> result<string, sign-in-error>`
- `unlock::available: func() -> bool`
- `unlock::check: func(reason: string) -> unlock-answer`
- `notify::show: func(title: string, body: string) -> result<_, notify-error>`
- `notifications::post: func(id: string, title: string, body: string) -> result<_, notify-error>`
- `notifications::withdraw: func(id: string)`
- `reminders::schedule: func(id: string, title: string, body: string, after-seconds: u64, daily: bool) -> result<_, notify-error>`
- `reminders::cancel: func(id: string)`
- `reminders::pending: func() -> list<string>`
- `print::window: func(window: u64, title: string) -> result<print-outcome, ui-error>`
- `print::add-page: func(window: u64) -> result<u32, ui-error>`
- `print::finish: func(window: u64, title: string) -> result<print-outcome, ui-error>`
- `trash::move-to-trash: func(path: string) -> result<_, trash-error>`
- `spelling::available: func() -> bool`
- `spelling::check: func(text: string) -> list<misspelling>`
- `spelling::suggest: func(word: string) -> list<string>`
- `spelling::learn: func(word: string)`
- `menus::set-bar: func(window: u64, items: list<item>) -> result<_, ui-error>`
- `menus::set-context: func(window: u64, items: list<item>) -> result<_, ui-error>`
- `menus::popup: func(window: u64, x: f32, y: f32, items: list<item>) -> result<_, ui-error>`
- `menus::set-enabled: func(id: u64, enabled: bool)`
- `menus::set-checked: func(id: u64, checked: bool)`
- `menus::checked: func(id: u64) -> bool`
- `tray::available: func() -> bool`
- `tray::show: func(icon: icon, tooltip: string) -> result<u64, ui-error>`
- `tray::set-icon: func(tray: u64, icon: icon) -> result<_, ui-error>`
- `tray::set-tooltip: func(tray: u64, tooltip: string) -> result<_, ui-error>`
- `tray::set-title: func(tray: u64, title: string) -> result<_, ui-error>`
- `tray::set-menu: func(tray: u64, items: list<item>) -> result<_, ui-error>`
- `tray::on-click: func(tray: u64, left: u64, right: u64) -> result<_, ui-error>`
- `tray::remove: func(tray: u64)`
- `app-view::open: func(window: u64, folder: string, start: string, preload: string) -> result<u64, ui-error>`
- `app-view::post: func(view: u64, message: string) -> result<_, ui-error>`
- `app-view::receive: func(view: u64) -> list<string>`
- `app-view::close: func(view: u64)`

## `audio`

- `playback::open: func(config: stream-config) -> result<u64, audio-error>`
- `playback::start: func(stream-id: u64) -> result<_, audio-error>`
- `playback::stop: func(stream-id: u64) -> result<_, audio-error>`
- `playback::write: func(stream-id: u64, bytes: list<u8>) -> result<u32, audio-error>`
- `playback::load-sound: func(stream-id: u64, bytes: list<u8>) -> result<u64, audio-error>`
- `playback::play-sound: func(stream-id: u64, sound: u64, gain: f32) -> result<_, audio-error>`
- `playback::stop-sound: func(stream-id: u64, sound: u64) -> result<_, audio-error>`
- `playback-queue::queued: func(stream-id: u64) -> result<u32, audio-error>`
- `capture::open: func(config: stream-config) -> result<u64, audio-error>`
- `capture::start: func(stream-id: u64) -> result<_, audio-error>`
- `capture::stop: func(stream-id: u64) -> result<_, audio-error>`
- `capture::read: func(stream-id: u64, max-bytes: u32) -> result<list<u8>, audio-error>`

## `camera`

- `capture::devices: func() -> result<list<device-info>, camera-error>`
- `capture::open: func(device: string, config: stream-config) -> result<u64, camera-error>`
- `capture::info: func(stream-id: u64) -> result<frame-info, camera-error>`
- `capture::start: func(stream-id: u64) -> result<_, camera-error>`
- `capture::stop: func(stream-id: u64) -> result<_, camera-error>`
- `capture::read: func(stream-id: u64) -> result<option<frame>, camera-error>`
- `capture::close: func(stream-id: u64) -> result<_, camera-error>`

## `speech`

- `transcription::transcribe: func( model-asset: string, pcm-s16-le: list<u8>, sample-rate: u32, language: option<string>, ) -> result<transcript, speech-error>`
- `transcription::match-line: func( model-asset: string, pcm-s16-le: list<u8>, sample-rate: u32, language: option<string>, expected: string, ) -> result<u8, match-error>`
- `transcription::match-line-stream: func( model-asset: string, pcm-s16-le: list<u8>, sample-rate: u32, language: option<string>, expected: string, finish: bool, ) -> result<option<u8>, match-error>`
- `synthesis::voices: func() -> result<list<voice>, say-error>`
- `synthesis::say: func(text: string, voice: option<string>, rate: option<f32>) -> result<_, say-error>`
- `synthesis::stop: func() -> result<_, say-error>`
- `synthesis::speaking: func() -> result<bool, say-error>`


## The shared packages, exact shapes

The same modules earlier sections describe in prose, but as the exact interfaces the bindings expose -- complete, so there is never a reason to open a bindings file to check a name or a type. Prefer the SDK helpers of section 1; the raw form is `krate::bindings::krate::<package>::<interface>::<fn>`.

## `fs`

- `files::open: func(path: string, mode: open-mode) -> result<file, fs-error>`
- `files::open-chosen: func(token: string, mode: open-mode) -> result<file, fs-error>`
- `files::stat: func(path: string) -> result<file-stat, fs-error>`
- `files::%list: func(path: string) -> result<list<string>, fs-error>`
- `files::remove-file: func(path: string) -> result<_, fs-error>`
- `files::remove-dir: func(path: string) -> result<_, fs-error>`
- `files::mkdir: func(path: string) -> result<_, fs-error>`
- `files::rename: func(%from: string, to: string) -> result<_, fs-error>`
- `watch::start: func(path: string) -> result<u64, fs-error>`
- `watch::changes: func(watch-id: u64) -> result<list<change>, fs-error>`
- `watch::stop: func(watch-id: u64)`

## `io`

- `stdio::stdin: func() -> input-stream`
- `stdio::stdout: func() -> output-stream`
- `stdio::stderr: func() -> output-stream`
- `args::raw: func() -> string`
- `log::emit: func(level: log-level, message: string, fields: list<field>)`

## `locale`

- `info::current: func() -> locale-id`
- `info::timezone: func() -> string`
- `info::utc-offset: func(millis: u64) -> s32`
- `format::format-date: func( millis: u64, tz: string, style: date-style, loc: locale-id, ) -> string`
- `format::format-number: func( value: f64, style: number-style, loc: locale-id, ) -> string`

## `net`

- `http-client::get: func(url: string) -> result<list<u8>, net-error>`
- `http-client::fetch: func(req: request) -> result<response, net-error>`
- `http-client::begin: func(req: request) -> result<u64, net-error>`
- `http-client::poll: func(handle: u64) -> fetch-status`
- `http-client::cancel: func(handle: u64)`
- `ws::open: func(url: string) -> result<u64, net-error>`
- `ws::send: func(handle: u64, message: ws-message) -> result<_, net-error>`
- `ws::poll: func(handle: u64) -> ws-event`
- `ws::close: func(handle: u64)`
- `sockets::lookup: func(host: string) -> result<u64, net-error>`
- `sockets::poll-lookup: func(handle: u64) -> lookup-status`
- `sockets::tcp-connect: func(host: string, port: u16) -> result<u64, net-error>`
- `sockets::tcp-status: func(handle: u64) -> connect-status`
- `sockets::tcp-write: func(handle: u64, bytes: list<u8>) -> result<u32, net-error>`
- `sockets::tcp-read: func(handle: u64, max-bytes: u32) -> read-result`
- `sockets::udp-bind: func(ipv6: bool) -> result<u64, net-error>`
- `sockets::udp-local-port: func(handle: u64) -> result<u16, net-error>`
- `sockets::udp-send: func(handle: u64, host: string, port: u16, data: list<u8>) -> result<_, net-error>`
- `sockets::udp-receive: func(handle: u64) -> option<datagram>`
- `sockets::tcp-listen: func(port: u16, scope: listen-scope) -> result<u64, listen-error>`
- `sockets::tcp-accept: func(listener: u64) -> result<option<u64>, listen-error>`
- `sockets::tcp-local-port: func(handle: u64) -> result<u16, listen-error>`
- `sockets::tcp-addresses: func(listener: u64) -> result<list<listen-address>, listen-error>`
- `sockets::tcp-announce: func(listener: u64, service-type: string) -> result<announcement, listen-error>`
- `sockets::close: func(handle: u64)`

## `random`

- `bytes::get: func(count: u32) -> result<list<u8>, random-error>`
- `bytes::next-u64: func() -> result<u64, random-error>`
- `bytes::below: func(bound: u64) -> result<u64, random-error>`

## `store`

- `kv::get: func(key: string) -> result<option<list<u8>>, store-error>`
- `kv::set: func(key: string, value: list<u8>) -> result<_, store-error>`
- `kv::delete: func(key: string) -> result<_, store-error>`
- `kv::keys: func() -> result<list<string>, store-error>`
- `kv::clear: func() -> result<_, store-error>`
- `sql::query: func(statement: string, params: list<value>) -> result<query-result, sql-error>`
- `sql::execute: func(statement: string, params: list<value>) -> result<u64, sql-error>`
- `sql::transaction: func(statements: list<string>) -> result<_, sql-error>`
- `secret::get: func(name: string) -> result<option<list<u8>>, secret-error>`
- `secret::set: func(name: string, secret: list<u8>) -> result<_, secret-error>`
- `secret::delete: func(name: string) -> result<_, secret-error>`
- `secret::names: func() -> result<list<string>, secret-error>`
- `shared::code: func() -> result<option<string>, shared-error>`
- `shared::create: func() -> result<string, shared-error>`
- `shared::join: func(code: string) -> result<_, shared-error>`
- `shared::leave: func() -> result<_, shared-error>`
- `shared::get: func(key: string) -> result<option<list<u8>>, shared-error>`
- `shared::set: func(key: string, value: list<u8>) -> result<_, shared-error>`
- `shared::delete: func(key: string) -> result<_, shared-error>`
- `shared::keys: func() -> result<list<string>, shared-error>`
- `shared::sync: func() -> result<bool, shared-error>`
- `group::get: func(group: string, key: string) -> result<option<list<u8>>, group-error>`
- `group::set: func(group: string, key: string, value: list<u8>) -> result<_, group-error>`
- `group::delete: func(group: string, key: string) -> result<_, group-error>`
- `group::keys: func(group: string) -> result<list<string>, group-error>`
- `org::put: func(collection: string, id: string, fields: list<tuple<string, value>>) -> result<_, org-error>`
- `org::get: func(collection: string, id: string) -> result<option<entry>, org-error>`
- `org::delete: func(collection: string, id: string) -> result<_, org-error>`
- `org::records: func(collection: string, since: option<cursor>) -> result<page, org-error>`
- `org::sync: func() -> result<sync-state, org-error>`
- `org::who: func() -> result<option<member>, org-error>`
- `org::members: func() -> result<list<member>, org-error>`
- `org::status: func() -> result<standing, org-error>`

## `time`

- `clock::now-millis: func() -> u64`
- `clock::monotonic-nanos: func() -> u64`
- `sleep::sleep-millis: func(millis: u32)`


## Showing a camera feed

A live preview is a poll in the event loop, not a callback. Open once, start once, then read a frame each time round and draw whatever came back:

    let id = camera::capture::open("", &config)?;  // "" = default camera
    camera::capture::start(id)?;                  // the indicator light comes on here
    // ... each time round the loop:
    if let Ok(Some(frame)) = camera::capture::read(id) {
        last = Some(frame);       // keep it: read() gives each frame once
    }
    if let Some(f) = &last {
        // f.width and f.height, NOT the size you asked for.
        canvas2d::draw_pixels(canvas, area, f.width, f.height, &f.bytes)?;
    }

Five things that decide whether this works:

**`read` returns `None` constantly, and that is normal.** It means no new frame since you last asked, which happens whenever your loop is faster than the camera. Keep the last frame and redraw it; an app that draws only when `read` returns `Some` flickers between the picture and a blank rectangle.

**Wake up often enough to see frames.** Use `events::wait(Some(16))` while the camera is running, the same way a network poll does it. `events::wait(None)` blocks until somebody clicks, so the preview freezes on the first frame.

**Draw at `frame.width` and `frame.height`, never at the size you asked for.** A camera opens at its nearest supported mode: ask a Mac for 640x480 and you get 1920x1080. Every frame carries its own size for exactly this reason, so the numbers cannot disagree with the bytes. Reading a size once at startup and reusing it is the trap -- the true size is not known until the first frame arrives, so an app that did that laid 1080p bytes out as 480p and showed a black window with the camera light on. `info(id)` exists for sizing a viewfinder before frames start; the frame itself is what you draw with.

**The bytes are already the format `draw_pixels` takes**: straight- alpha RGBA, `width * height * 4`, top-left first. No conversion.

**`stop` when the preview is hidden, and `close` on the way out.** The indicator light is wired to the hardware, so a person can see whether an app that says it stopped looking actually did. A photo button is just the last frame you were already holding -- there is no separate capture call, and taking a still does not need a second stream.

Declare `camera.capture` in the manifest, required if the app IS the camera. It is never granted by default: the person is asked, and on macOS the system asks a second time on its own. If `open` returns `system-denied` rather than `permission-denied`, that second wall is the one blocking -- say so plainly, because the fix is in system settings and no amount of clicking inside your app will help.

## Never guess how wide text is -- measure it

`canvas2d::measure_text(canvas, text, font_size)` returns `width`, `height`, `ascent`, and `descent` for the run `draw_text` is about to draw. Use it any time a position depends on the size of text: centring a label, right-aligning a number, placing a caret after what has been typed, sizing a card or a pill around its own text, or stacking lines of a paragraph.

**Do not write a `text_width` helper that multiplies character count by a constant.** It is wrong, not approximate. The face is proportional -- `i` and `W` differ about four times in real width -- so `"iiii"` and `"WWWW"` get the same made-up answer while the drawn pixels differ several times over. That single mistake is why labels are not really centred, captions overflow their cards, and carets sit beside the text instead of after it. The host already knows the true number; ask for it.

    // centre a label in a box
    let m = canvas2d::measure_text(canvas, label, 17.0)?;
    let x = box_x + (box_w - m.width) * 0.5;

    // a caret sitting just after the typed text
    let caret_x = text_x + canvas2d::measure_text(canvas, typed, 16.0)?.width;

`draw_text` takes a **baseline** as its origin, which is what `ascent` is for: to put a run's top edge at `y`, draw it at `y + m.ascent`; to centre it vertically in a box of height `h`, draw at `y + (h - m.height) * 0.5 + m.ascent`. Stack paragraph lines by `m.height`.

The measurement is single-line and unwrapped, because `draw_text` is too. To wrap a paragraph, measure words and break the lines yourself.

Start from the closest example in section 5 rather than these signatures alone -- the samples show the call order (bind a canvas, draw, present) that the signatures do not.

---

# 2g. What the app should look like

## Before any of that: what KIND of app is this?

This is the first design decision and the one most often skipped. Everything below depends on it, and getting it wrong is why a generated app can be technically correct and still look wrong to the person who asked for it.

**A TOOL shows someone their own data.** A hex viewer, a log reader, a spreadsheet, a file browser, a diff, a monitor, a terminal, a database client. The content IS the interface. The person came to read something, and every pixel spent on chrome is a pixel not spent on what they came for.

**A PIECE has no data of its own.** A game, a toy, a visualiser, a clock, a demo. Nothing on screen belongs to the person, so the app is the thing being looked at, and it can spend its whole surface on how it feels.

Most requests are tools. "Show me...", "a viewer for...", "track my...", "a list of..." are all tools. If you are unsure, it is a tool.

### Designing a tool

**A tool is still designed. Restraint is not the same as doing nothing.** Everything under this heading tells you what a tool does NOT spend pixels on, and it is easy to read the whole list as permission to ship the default. It is not. A widget tree with no style block on any node is not a restrained tool -- it is an unfinished one, and it is the single commonest way a generated tool comes out wrong: a text box and two headings at the host's default 13px on the host's default grey, content crammed in the top fifth, the rest of the window empty. That app passes every check Krate runs -- it builds, it imports only `krate:*`, it runs, it paints a frame -- and it looks like nobody opened it. Passing the checks is the floor, not the goal.

So a tool has a MINIMUM. Before you call one done, every item here is true:

1. The root container names a background, so the window is your colour and not the host's grey: `root.style.box_ = Some(BoxStyle { background: Some(page), border: None, border_width: 0.0, corner_radius: 0.0 })`, with `root.style.grow = 1.0` and `root.style.padding` of 20-28 so the content is not against the frame.
2. At least THREE distinct text treatments exist, set through `node.style.text = Some(TextStyle { color, outline: None, outline_width: 0.0, size: Some(px), bold })`. A tool needs a heading, a body/label ink, and a data ink -- sized and weighted apart. The host's default is 13px for everything, which is a form, and one size for the whole window is the flattest thing you can ship.
3. The data region is visually separated from the controls: a background one shade different, or a `border` with `border_width: 1.0`. A 1px border does this completely and costs nothing.
4. The content region grows with the window (`grow`), so a bigger window shows more and does not leave a lake of empty space under the content.

Note the field is `box_`, not `box` -- `box` is a Rust keyword, so the generated binding renames it. Getting that wrong is a compile error, not a silent one.

**Style the widget tree; do not abandon it for a canvas to get a corner.** A tool wants real controls: native text editing, host scrolling, focus, accessibility. You keep all of that AND get colour, weight, borders and corners, because every `WidgetNode` carries a `style` with `text`, `box_` and `place`. Painting the whole interface by hand on a canvas throws the controls away to gain nothing a style block could not do. What keeps this cheap is two helpers, written once and used for every node: an `ink(colour, size, bold) -> TextStyle` and a `boxed(background, border, width, radius) -> BoxStyle`. Build every node through those instead of spelling out a struct each time and a whole app stays consistent for about ten lines. `apps/krate-cards` and `apps/krate-inbox` are the worked examples if you have the repo checked out; if you do not, those two helpers are the whole idea -- do not go hunting the filesystem for them.

A canvas is the right answer for a tool only when the content itself has to be DRAWN and no widget kind can hold it -- a hex grid, a waveform, a chart, a diff gutter. Then draw that region on a canvas and keep the surrounding controls as widgets.

**Use `place` instead of padding to position things.** `node.style.place = Some(Placement::TopRight)` puts a widget where you mean it. Pushing something across the window with a few hundred pixels of padding changes the PARENT'S size, which moves everything else sharing that space.

**The data gets the room; the chrome gets what is left.** Controls go in one compact band, not a hero area. A tool that opens with a large heading and a row of decorative cards above its actual content has put the furniture in front of the window. This is about PROPORTION, not about leaving the chrome unstyled: the compact band is still inked and still separated.

**Name the app in the title bar, not on the screen.** `window::create("Hexview", size)` already names it. A big "Every byte, in view." heading inside the window is marketing copy aimed at somebody who has already opened the app. Kill the tagline, and the subtitle under it.

**Alignment and monospace carry more than colour does.** Columns that line up, one text size for the data, and generous ROW spacing rather than generous padding. A dense grid that aligns reads as professional; the same grid with softer colours and bigger gaps reads as a mock-up of one.

**Two or three greys and one accent.** A tool's colour budget goes on MEANING -- this byte is ASCII, that one is a control character, this line changed. Colour spent decoratively is colour the data needed. If everything is tinted, no tint means anything.

**No shadows, gradients, glows or rounded cards on a tool.** Those are for things that float above other things, and nothing in a data grid floats. A 1px border, or a background one shade different from its neighbour, separates two regions completely -- without softening the edges the eye uses to track a column. This rule REPLACES those effects with a border and a shade; it does not excuse you from separating the regions at all. A small corner radius (4-8) on a control or an input is fine and normal -- what is banned is the rounded card wrapping rectangular data.

**Size text in fixed pixels, never as a fraction of the window.** A tool is resized to see MORE ROWS, not bigger text. A font size computed from the canvas size means resizing zooms the app instead of revealing more of it, which no real tool does and every person notices at once.

### Designing a piece

The section after next applies, and applies fully. A game or a visualiser that is flat and grey has failed in the other direction: it is supposed to be looked at.

### A game's FORM comes from its genre

Before the first line of a game, decide its form: 2D or 3D, and where the camera is -- first person, third person, top-down or side-on. The genre or the game the person named decides it, and they judge the result against the game in their head: ask for a horror game like Granny, get a flat top-down maze, and the app is wrong however well it plays.

- Horror like Granny, Five Nights at Freddy's, Amnesia, Slender or Outlast: **3D, first person, low-poly, dark, with fog.**
- Roblox-style, an obby, Fall Guys-style: **3D, third person, blocky low-poly.**
- Minecraft-style, voxel, block building or survival sandbox: **3D, first person, a blocky voxel world.**
- An FPS or shooter like Doom, Counter-Strike or Call of Duty: **3D, first person.**
- Racing, driving, karts: **3D, third person behind the car.**
- Open world, GTA-style, exploring a city or an island: **3D, third person.**
- Flying, space combat: **3D, behind the craft or from its cockpit.**
- A platformer like Mario or Celeste: **2D, side-on**, unless the person says 3D.
- Flappy Bird, Geometry Dash, a side-scrolling runner: **2D, side-on.**
- Tetris, Snake, Pong, Breakout, Pac-Man, Space Invaders, Asteroids: **2D.**
- Puzzle, match-3, cards, solitaire, chess and board games, word games: **2D.**
- A top-down shooter, a Pokemon-style RPG, a tower defence: **2D, top-down.**

- When a request names a platform style AND a game ("a roblox style granny game"), the game sets the camera and the style sets the look: first-person 3D, blocky low-poly.
- A request that names no genre gets that genre's usual form. "A game" with no other clue is 2D.
- **Never make a 3D game 2D because 2D is easier.** Make the 3D game smaller instead: one house, one level, one enemy, a few rooms. A small 3D game is what they asked for; a big 2D one is not.
- A 3D game is `scene3d` (section 1): a canvas widget, `scene3d::bind`, then `camera`, `light`, `clear`, the meshes and `present` every frame; `present` paces the loop to the display, so read input with `events::poll` at the top of the frame and never drop an event `events::wait` returned. First person turns the view with the mouse through `krate::ui::pointer` (`capture` on the first click, `take_motion` every frame; Escape gives the pointer back), walks with WASD and Shift to run, and on a phone walks with the left thumb and looks with the right (`krate::ui::touch::touches`). The low-pixel look of a 2000s horror game costs nothing: a texture 16 pixels across is magnified with hard edges. Dark and scary is `set_lighting` with fog close in and a low `ambient`, and the light pointing where the camera looks, like a torch. Words go over the scene in an `Overlay` root: the scene's canvas first, then the text. `apps/krate-hollow` in Krate's repository is all of this in one file: a first-person house with keys, a chaser that hunts by path, and a third-person camera on V.

## Not looking like it was generated

**This is a rule, not taste. An app showing any tell below is not finished.** The person asked for an app, not for evidence that a model made it. The last thing you do before packing is to shoot a frame and check it against this list; if one line matches, fix it and shoot again. No rule elsewhere in this file outranks this one, and "the checks passed" is not an answer to it.

Banned outright, in a tool: a gradient or glow behind content; a hero heading or tagline inside the window; emoji as icons; a pill or badge on every row; every corner rounded; text centred that reads left to right; placeholder copy ("Welcome to your dashboard", "Get started", lorem); the host's default 13px grey for everything; four cards holding one number each. Banned in a piece: unmeasured text, guessed spacing, a square outline round a round thing, a flat grey scene that never moves.

Required, in a tool: a named page colour; a type scale of three sizes; two greys and one accent that means something; the data region separated by a border or a shade; the data given the room. Required, in a piece: motion that reads as polish (see above), measured text, real rounded rects, a shadow under what floats, and something happening in the first second.

People can tell, and they do not like it. The tells are consistent, and every one comes from reaching for decoration to signal effort:

- **A marketing headline on a utility.** "Every byte, in view." over a hex editor. Real tools do not advertise themselves to the person already using them.
- **Everything rounded.** Rounded cards inside rounded panels inside a rounded window, wrapping content that is rectangular.
- **A gradient with no reason.** Purple-to-blue behind a settings list.
- **Emoji as iconography.** A rocket beside "Run", a sparkle beside anything.
- **Three sizes of the same grey** where one weight change would have done the job.
- **Padding everywhere, hierarchy nowhere.** Even spacing around every element means nothing is grouped, so the eye has nothing to follow.
- **A card around each thing.** A card is for content that belongs together and is separate from its neighbours. Four cards holding one number each are four boxes, not a design.

The fix is never a different palette. It is asking what the person is looking AT, giving that the space, the contrast and the alignment -- and then stopping. An interface looks designed when every decision was made for a reason you could say out loud.

**Look at what you made.** `krate run <entry.wasm> --shoot frame.png -- quick`, then actually LOOK at the picture before calling it done. Is the content the biggest thing on screen? Could you delete a heading, a card or a colour and lose nothing? Is any text blurry or mis-aligned? That pass catches more than any rule here.

Two failures that picture shows, and they fail in OPPOSITE directions. Ask both:

- **Over-decorated:** could you delete a heading, a card, a gradient or a colour and lose nothing?
- **Under-built:** is most of the window empty, is the text all one size, is the background the host's default grey, is everything piled at the top? If the screenshot would read as "unfinished" to the person who asked, it is not done, and no rule above says to ship it. Go back and give the content room, ink and separation.

An app is finished when neither question has an answer. A blank page is not a restrained design; it is the absence of one.

## Making a PIECE look built, not sketched

This section is for a piece -- a game, a toy, a visualiser, a demo. The DECORATIVE habits below (shadows, gradients, glows, full rounded cards) are the wrong instinct on a tool; see above. But the craft ones apply to everything that draws on a canvas, tool included: always `measure_text`/`measure_text_styled` rather than guessing a width, `stroke_circle` for round outlines, the real `fill_round_rect` rather than a hand-built one, and varied font weight. If a tool draws a region on a canvas, it obeys those four. The difference between a piece that looks like a prototype and one that looks finished is a handful of habits:

**Go full-bleed when the design owns its whole surface.** `window::set-full-bleed(win, true)` right after create extends your content into the title-bar band with the host's window controls overlaid -- the shape every modern editor and terminal has. Always `let _ =` it: a host that cannot do it says unsupported and keeps the standard title bar. Leave the top ~40 pixels free of controls so nothing sits under the overlaid window buttons. `apps/krate-glow` shows it. This one is right for a tool as well: a terminal or an editor wants its whole surface.

**Measure text before you place it.** `canvas2d::measure_text` is the difference between a centred label and a nearly-centred one. Never estimate a width from the character count -- the face is proportional, so `i` and `W` differ about four times. Not optional anywhere: guessed spacing is the most visible defect a generated app ships with, and in a monospace grid it is what makes columns drift.

**Outline round things with `stroke_circle`, never `stroke_rect`.** A rim on a bubble, a ring, a dial, an unfilled dot -- all `stroke_circle(canvas, center, radius, width, colour)`. Reaching for `stroke_rect` instead puts a visible square box around a round shape, which a real generated app shipped with.

**Use the real rounded-rect call, never a hand-built one.** `canvas2d::fill_round_rect(canvas, area, radii, colour)` draws a card or a button in one call, correctly antialiased. Do not fake it by filling a rectangle and four `fill_circle` corners: the seams show, the edges alias differently from the curves, and it costs five calls to look worse. `stroke_round_rect` is the bordered version. A radius of 8-12 reads as a control, 16-20 as a card, and half the height as a pill.

**Put a soft shadow under anything that floats.** `canvas2d::drop_shadow_round_rect(canvas, area, radii, blur, colour)`, drawn *before* the card itself and offset a few pixels down. Use a low-alpha black (alpha 0.15-0.3) and a blur near the corner radius. A card with no shadow on a flat background looks painted on; one with a shadow looks placed. A shadow under something that does not float -- a table row, a column heading -- looks like a mistake, because it is one.

**Reach for gradients, with stops.** `linear_gradient_stops(canvas, area, angle_degrees, stops)` takes an angle and a list, so a backdrop can run diagonally through three colours instead of straight down through two. `radial_gradient` with a transparent outer colour is still the way to put a soft glow behind something important.

**Vary the font weight -- this is what makes text look designed.** `draw_text_styled` takes a weight (400 body, 600-700 headings and big numbers), italic, and letter spacing. Big numbers read best at 600-700 with slightly negative letter spacing. An app whose text is all one weight looks like a form no matter how good the colours are; measure with `measure_text_styled` so the styled width is the one you place against.

**Give things room.** Cramped is a common reason a generated app looks wrong: 16-24px of padding inside a card, 12-16px between rows, and a clear margin around the window edge. On a tool, spend that budget on row spacing rather than on padding around a shrinking grid.

**Pick three colours and stop.** A dark background, one bright accent for the thing you want clicked, and one ink colour for text. Every extra hue makes it look less designed, not more.

## The app's icon

Every app gets its own icon, and you draw it now, in this same pass. Write `icon.svg` beside `manifest.toml`. Krate paints it into the icon the app wears everywhere: the dock and the Start menu, a phone's home screen, its card on Krate Cloud and the picture in a shared link.

What makes a good small icon:

- One simple, bold symbol of what the app does: a drop for a watering reminder, a tick in a ring for a habit tracker, two cards for a card game. Not a scene, not a collage, not the app's screen shrunk down.
- A full-bleed background in the app's own colours: a filled rect over the whole 512 x 512 canvas. No transparent corners, no border, no rounded corners of your own -- phones and docks round or mask the corners themselves.
- No text, letters or numbers, no thin lines, no tiny detail. It has to read at 29 px, the smallest a phone shows it. Strokes 24 units wide or more; at most three colours besides the background.
- The symbol centred inside the middle 320 x 320, a 96-unit margin on every side, so a circle or rounded mask never cuts it.
- Plain shapes only: rect, circle, ellipse, path, polygon, line, g, and a linearGradient or radialGradient if it needs one. No <text>, no <image>, no links, no scripts, no style sheets, no filters.
- viewBox="0 0 512 512", under 8 KB.

A habit tracker:

    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect width="512" height="512" fill="#0f766e"/><circle cx="256" cy="256" r="148" fill="none" stroke="#99f6e4" stroke-width="36"/><path d="M190 262l46 46 88-100" fill="none" stroke="#ffffff" stroke-width="40" stroke-linecap="round" stroke-linejoin="round"/></svg>

A plant watering reminder:

    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect width="512" height="512" fill="#14532d"/><path d="M256 104c-62 84-114 148-114 210a114 114 0 0 0 228 0c0-62-52-126-114-210z" fill="#4ade80"/><path d="M204 318a52 52 0 0 0 52 52" fill="none" stroke="#dcfce7" stroke-width="26" stroke-linecap="round"/></svg>

A card game:

    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect width="512" height="512" fill="#7f1d1d"/><rect x="140" y="156" width="150" height="210" rx="22" fill="#fde68a" transform="rotate(-12 215 261)"/><rect x="222" y="146" width="150" height="210" rx="22" fill="#ffffff" transform="rotate(10 297 251)"/><path d="M297 206l36 45-36 45-36-45z" fill="#dc2626"/></svg>

If the person attached a logo or a picture for the icon, copy it to `assets/icon.png` and write no icon.svg. When you change an app later, leave icon.svg as it is unless the person asked for a new icon.

## Making a window that actually works

The API list above says what you may call. This says what an interactive app has to do with it, because getting this wrong produces an app that builds, passes every check, and is useless in a person's hands.

**Lay out from the real canvas size, never from constants.** A window can be resized. If you hard-code `WIDTH`/`HEIGHT` and hit-test against them, the canvas stretches while your click targets stay where they were, and every click lands in the wrong place or nowhere. Ask the canvas how big it is, compute the layout from that, and recompute when it changes:

    let size = canvas2d::canvas_size(canvas)?;   // width, height right now

**Handle the resize event.** The runtime sends `Event::Resized(window-size)` when the window changes. Re-read the canvas size, recompute the layout, and redraw. An app that ignores it is only correct at its opening size.

**Fill the space you were given. Leftover emptiness is a bug, not a style.** Laying out from the canvas size is only half the job -- the other half is making the content actually consume it. A generated seating planner drew its eight tables at a fixed radius from the top and left a third of the window dead at the bottom, which reads as unfinished no matter how good the drawing is. Three rules that fix this for any app:

  1. **Divide the space, then fill each division.** Decide the regions as fractions of the real canvas ("the list takes the left 62%, the detail panel the rest"), not as pixel constants. Then size what is inside each region from that region, so a taller window makes rows taller or shows more of them -- it never just adds blank space at the bottom.

  2. **Grids compute their cell size from the area, never the other way round.** For `n` items in a region `w` by `h`: pick the column count that best fills it, then `cell = (w - gaps) / cols` and let the cell drive the item's radius or height. A table drawn at a hardcoded 90px radius in a 1400px-wide room is the same bug as a hardcoded window size.

  3. **Give the leftover to the element that can use it.** One region should be elastic -- usually the list, the canvas, or the feed -- and absorb whatever is left after the fixed chrome (header, footer, toolbar) is placed. If nothing is elastic, the window grows and the app does not.

  A list is the usual elastic region, so it shows as many rows as its region holds: `visible = (list_h / row_h).floor()`, computed from the real height every frame. Never cap it at a number you picked. A generated habit tracker drew 3 rows and "+1 more (scroll)" with half its card empty below them. Scroll only what truly does not fit, and if the rows fit with room to spare, the card ends where the last row ends, or the rows grow to fill it.

  This applies inside a row of things as much as to the whole window. A generated table measured each column to its widest cell -- correctly, with `measure_text` -- summed them, found the total narrower than the window, and centred the table. That left a 157px strip down the right side with nothing in it for the full height of the window, and the bottom row clipped, in an app whose whole subject was fitting to content. Measuring to content is the right first step and the wrong last one: once every column has its minimum, hand the surplus to whichever column benefits, usually the one holding the longest free text.

    let natural: f32 = widths.iter().sum();
    let surplus = (avail - natural).max(0.0);
    widths[longest_text_column] += surplus;

  4. **Draw inside the region you were given, and derive every position from it.** Reserving a band is only half of it -- the drawing has to stay in the band. Two generated games got this wrong in two different ways, and both looked broken at a glance.

  A tic tac toe put its board at y 132 with height 380, so its score card started at 536 and ran to 612. Its "New round" button was a constant, `y: 556` -- computed sensibly on its own, never checked against what came before it, and it landed on top of the word "Draws". A memory game did reserve a footer and gave the rest to the cards correctly, then drew its hint text at `size.height - FOOTER_H - 6.0`, meaning "just above the footer" -- which is *outside* the footer, in the band already given to the cards, so the hint printed across the bottom row.

  The fix for both is the same. Compute the regions once, in one function, and let every draw take its coordinates from the region it belongs to:

    // `gfx::Rect` is a plain record -- x, y, width, height, no methods --
    // so name the edge you need as you go.
    let header_h = 96.0;
    let footer_h = 84.0;
    let header = rect(0.0, 0.0, w, header_h);
    let footer = rect(0.0, h - footer_h, w, footer_h);
    let board  = rect(0.0, header_h, w, footer.y - header_h);

  Then the button is `footer.y + 16.0`, never a literal, and the hint is *inside* the footer too, not six pixels above it. If a value that positions one element is a number you typed rather than a field of a region, it is the tic tac toe bug waiting to happen. Two elements may share a region only when you stack them within it and their heights add up to less than the region's.

  Check it the way a person would: text is the thing that shows a collision first, so for every string you draw, name the region it sits in. If you cannot, it has no home and will land on something.

**Measure from the outermost edge, not the shape's own size.** When decorations stick out past a shape -- chairs around a table, a badge on a card corner, a glow, a selection ring -- the next element must clear the *decoration*, not the shape. A generated seating planner placed its guest names at `centre.y + table_radius + gap` while its chairs sat at `table_radius + chair_radius + 3`, so the first name landed exactly on the bottom chair in every table. Compute one `outer` value and lay out against it:

    let outer = ring + decoration_r;   // what the shape really occupies
    let text_y = centre.y + outer + gap;

Reserve space for the same `outer` when you compute how big the shape may be, so the two calculations cannot disagree. Anything that overlaps text is a defect, however good it looks in one window size.

**Weight the space by importance.** Within a region, the thing the app is *for* gets the most room: a chart app is mostly chart, a list app is mostly list. Headers and footers are chrome -- 8-14% of the height each is plenty. An app that spends a third of its window on a title is telling the person the title matters more than their data.

**Never block the window on a request a person is watching.** `net::get` and `net::fetch` block until the response is complete, and an app is single threaded -- so a slow server freezes everything: no frame, no click, no cancel button. Measured against a server that stalled three seconds, a blocking fetch did zero work in that time; the same request through the calls below did 258 turns of it.

Use `net::begin` for anything a person waits on. It returns a handle at once, and `net::poll` answers immediately every time:

    let handle = net::begin(req)?;   // returns in ~1ms
    loop {
        match net::poll(handle) {
            FetchStatus::Pending => {}            // draw a spinner
            FetchStatus::Ready(res) => { show(res); break }
            FetchStatus::Failed(e) => { show_error(e); break }
            FetchStatus::UnknownHandle => break,
        }
        drain_events();  draw_frame();          // the app stays alive
    }

`net::cancel(handle)` is what a cancel button calls, and it is safe to call twice. The permission check happens at `begin`, so an ungranted host fails there rather than at a later poll. Blocking `net::get` is still right for a one-shot CLI tool where nobody is looking at a window.

**If the app has live data, fetch it when it starts.** Sample data is a fallback for when the network fails, never the state a person sees first. An app asked for "open source news" declared `net.connect:hnrss.org:443`, wrote a correct fetch, and put it behind a Refresh button -- so it opened showing fifteen hardcoded headlines and looked like it was faking. Fetch on startup, show what you got, and fall back to samples only after a real failure, saying so.

**Do not close yourself. This is the most common way a generated app fails.** A real session ends when the person closes the window (`Event::CloseRequested`), and only then. Do NOT put a round limit, a frame count, or an idle timeout on the interactive loop.

Eight apps were written from this pack by an AI and every single one bounded its loop -- `const MAX_ROUNDS: u32 = 800` at 50ms a round, so each app quit itself after forty seconds while somebody was using it. A flashcard app that closes during revision is not a working app, however well the rest is written. The bound is only ever correct on the `quick` path, where nobody is watching:

    if quick {
        // seed state, draw one frame, print key:value, exit 0
    }
    // interactive: loop with no round limit at all
    loop {
        match events::wait(None) {
            Some(Event::CloseRequested(_)) => break,
            // ... handle the rest, redraw when something changed
            _ => {}
        }
    }

**Hit-test against what you actually drew.** There is no widget tree behind a canvas: a drawn button is only clickable because you compare the pointer position to the same rectangle you filled. Keep the layout in one place so the drawing and the hit-testing cannot disagree.

**Make content taller than the window scroll.** A list that outgrows the window is the normal case, not an edge case, and an app that draws six of thirty-two rows and a "+ 26 more" label has lost the other twenty-six for good. Judge this by what the app SHOWS -- rows, cards, a feed, a document -- not by whether your own layout maths happens to overflow today: a fixed design size never overflows itself, and skipping the wheel on that reasoning ships an app that ignores every scroll gesture a person makes at it. The runtime sends `Event::Wheel(wheel-event)` for a mouse wheel, a trackpad, or a scroll gesture, with `dx` and `dy` in logical pixels (positive `dy` scrolls down, further into the list) already normalized across all three systems. Keep one scroll offset, add the delta, clamp it, and redraw:

    Some(types::Event::Wheel(w)) => {
        // content_height is the height of everything you would draw;
        // view_height is the region you draw it into.
        let max = (content_height - view_height).max(0.0);
        scroll = (scroll + w.dy).clamp(0.0, max);
        dirty = true;
    }

Then subtract `scroll` from every row's y when you draw it, and **subtract it again when you hit-test** -- the two must use the same number or clicks land on the wrong row the moment somebody scrolls.

**Text views scroll by pixels too -- never round the offset to whole lines.** The natural way to draw a document is by line index, and the natural mistake is `first_line = scroll / line_height` with the remainder thrown away: every wheel tick then REPLACES a row of text instead of gliding it, which reads as a 90s terminal next to any real editor. Keep the offset in pixels and split it only at draw time:

    let first = (scroll / line_height) as usize; // which line starts on screen
    let within = scroll % line_height;         // how far INTO it we are
    let mut y = list_y - within;            // first line starts above the top

Draw from `first` until y passes the bottom. A partly-visible line at the top and bottom is the smoothness; the clip region above trims them.

**Clip the list region before you draw the rows.** Without it a row scrolled past the top paints over your header. Set the clip to the list's rectangle, draw every row including the partly-visible ones, then clear it:

    canvas2d::set_clip(canvas, list_x, list_y, list_w, list_h);
    // draw every row; the ones outside the rectangle are trimmed
    canvas2d::clear_clip(canvas);

Do not try to skip out-of-view rows by hand instead. It works until rows have different heights, and then it cannot be done correctly at all.

---

# Worked examples

Both of these are real shipped Krate apps, copied here from the repository
verbatim. They compile, they pass the import check, and they run. Start from
whichever is closer to what you were asked for and adapt it -- do not write the
`no_std` discipline from a blank page.

## Example 1 -- a CLI app: `krate-clock`

Prints the time, the timezone, and the locale. This is the smallest complete
shape of a CLI app: `#![no_std]`, `use krate::...`, `impl Guest for Component`,
`krate::export!`. Note that it never calls `println!` -- output goes through
`stdio::stdout()`.

`src/lib.rs`:

```rust
// A Krate guest is no_std: the SDK owns the allocator, panic handler, and
// mem intrinsics, so this app cannot pull std's latent wasi:* imports.
#![no_std]
extern crate alloc;

use krate::{
    io::{
        stdio,
        streams::{OutputStream, OutputStreamExt},
    },
    locale::{self, DateStyle},
    time,
    Guest,
};

struct Component;

impl Guest for Component {
    fn run() -> i32 {
        let millis = time::now_millis();
        let locale = locale::current();
        let timezone = locale::timezone();
        let date = locale::format_date(millis, &timezone, DateStyle::Medium, &locale);

        let stdout = stdio::stdout();
        if !write_pair(&stdout, "app", "krate-clock")
            || !write_pair(&stdout, "timezone", &timezone)
            || !write_pair(&stdout, "locale", &locale.bcp47)
            || !write_pair(&stdout, "date", &date)
            || stdout.flush().is_err()
        {
            return 20;
        }

        0
    }
}

fn write_line(stream: &OutputStream, value: &str) -> bool {
    stream.write_line(value).is_ok()
}

fn write_pair(stream: &OutputStream, key: &str, value: &str) -> bool {
    stream.write_text(key).is_ok() && stream.write_text("=").is_ok() && write_line(stream, value)
}

krate::export!(Component);
```

`manifest.toml`:

```toml
[app]
id = "dev.krate.clock"
name = "krate-clock"
version = "0.1.0-dev"
entry = "target/wasm32-wasip1/release/krate_clock.wasm"
world = "krate:app/cli@0.1.0"

[[capabilities]]
cap = "io.stdout"
rationale = "Print the formatted clock output"
required = true

[[capabilities]]
cap = "time.clock"
rationale = "Read the current wall-clock time"
required = true

[[capabilities]]
cap = "locale.info"
rationale = "Read the user's locale and timezone"
required = true

[[capabilities]]
cap = "locale.format"
rationale = "Format the timestamp through the host locale adapter"
required = true
```

## Example 2 -- a GUI app: `krate-checklist`

A checklist that saves. This is the shape to copy for almost any windowed app,
and it shows every part in one file: opening a window, building the widget tree,
binding a canvas, drawing the whole interface by hand, hit-testing clicks against
the rectangles it drew, handling typed text, saving to the key-value store, and
handling the `quick` verification run.

Read how it stays panic-free: fixed-size arrays instead of `Vec`, `[u8; N]` text
buffers, `.get()` everywhere instead of `[i]`, and `push_num` to format numbers
without `format!`.

`src/lib.rs`:

```rust
//! Krate Checklist -- a modern dark checklist drawn entirely on a canvas.
//!
//! The whole UI is painted by the app into one `gfx.canvas2d`: a bold title, a
//! "N of M done" progress line with a filled bar, item rows as rounded cards
//! each with a drawn checkbox that fills with an accent color when checked, a
//! text field to type a new item, and an accent "Add" button. Clicks are
//! hit-tested against the rectangles the app drew, so a drawn checkbox and a
//! drawn button are really clickable; typed characters flow into the draft.
//! Every toggle and add saves to the key-value store, so the list survives a
//! close.
//!
//! It lays itself out from the canvas it really has, every frame: one column
//! that fills a phone, keeps a short header when the phone is turned sideways,
//! and on a desktop sits centred with bigger rows. Text follows the person's
//! text size, and each frame tells the screen reader what it shows.
//!
//! `#![no_std]` is the discipline that keeps it `krate:*`-only: the SDK owns the
//! allocator and a trapping panic handler, so no path drags in the `wasi:*`
//! import set. Items live in fixed-capacity arrays; text is fixed byte buffers;
//! numbers are formatted by hand. No `Vec`, `format!`, `unwrap`, or panicking
//! index.

#![no_std]
#![allow(clippy::needless_range_loop)]

extern crate alloc;

// Linked purely for its no_std runtime lang items -- the global allocator, the
// trapping panic handler, and the memory intrinsics a wasm guest needs when std
// is not linked. Not called directly; the underscore keeps the import.

use krate::bindings::krate::io::{args, stdio};
use krate::bindings::krate::store::kv as store_kv;
use krate::gfx::{canvas2d, types as gfx};
use krate::layout::{Look, Rect, Said};
use krate::ui::{events, tree, types, window};

const ROOT_ID: u64 = 1;
const CANVAS_ID: u64 = 2;

/// The size the window opens at on a desktop. Only a starting point: every
/// frame is laid out from the canvas it is really given.
const WIDTH: f32 = 480.0;
const HEIGHT: f32 = 680.0;
const TITLE: &str = "Checklist";

/// How many checklist items the app can ever hold. Fixed so nothing allocates.
const MAX_ITEMS: usize = 32;
/// Bytes of text one item can hold. Fixed for the same no-allocation reason.
const ITEM_TEXT_CAP: usize = 128;
/// The one key this app keeps its items under.
const DATA_KEY: &str = "items";

/// The items seeded on the very first run, so a fresh open is not empty.
const SEED_ITEMS: [&str; 3] = ["Buy milk", "Write the pitch", "Ship the demo"];

/// Interactive runs stay open until the person closes the window; automated
/// runs pass `quick` and exit promptly.
const MAX_WAIT_ROUNDS: u32 = 600_000;
const WAIT_ROUND_MILLIS: u32 = 33;
/// Consecutive quiet rounds before a headless run stops waiting (~10s).
const MAX_IDLE_ROUNDS: u32 = 300;

/// Below this height the title and the progress line share one row, so a
/// phone turned sideways still shows several items rather than a header.
const SHORT_H: f32 = 560.0;
/// The widest the column grows, at the default text size. Past it, extra
/// room on a desktop goes to bigger rows and more of them.
const COLUMN_MAX: f32 = 680.0;

struct Component;

/// One checklist item: its text (fixed capacity), whether it is done, and
/// whether the slot is in use. Copyable so the list is a plain fixed array.
#[derive(Clone, Copy)]
struct Item {
    text: [u8; ITEM_TEXT_CAP],
    text_len: usize,
    done: bool,
    used: bool,
}

impl Item {
    const EMPTY: Item = Item {
        text: [0; ITEM_TEXT_CAP],
        text_len: 0,
        done: false,
        used: false,
    };

    fn text_str(&self) -> &str {
        let slice = self.text.get(..self.text_len).unwrap_or(&[]);
        core::str::from_utf8(slice).unwrap_or("")
    }

    fn set_text(&mut self, text: &str) {
        self.text_len = 0;
        for byte in text.as_bytes() {
            if let Some(slot) = self.text.get_mut(self.text_len) {
                *slot = *byte;
                self.text_len += 1;
            }
        }
    }
}

/// The whole checklist: a fixed array of items plus how many slots are live.
struct Checklist {
    items: [Item; MAX_ITEMS],
    len: usize,
}

impl Checklist {
    const fn new() -> Self {
        Self {
            items: [Item::EMPTY; MAX_ITEMS],
            len: 0,
        }
    }

    fn push(&mut self, text: &str, done: bool) {
        if let Some(slot) = self.items.get_mut(self.len) {
            slot.set_text(text);
            slot.done = done;
            slot.used = true;
            self.len += 1;
        }
    }

    fn toggle(&mut self, index: usize) {
        if let Some(item) = self.items.get_mut(index) {
            if item.used {
                item.done = !item.done;
            }
        }
    }

    fn done_count(&self) -> usize {
        let mut n = 0usize;
        let mut i = 0usize;
        while i < self.len {
            if let Some(it) = self.items.get(i) {
                if it.used && it.done {
                    n += 1;
                }
            }
            i += 1;
        }
        n
    }
}

/// The text of the new item being typed, before it is added. A fixed buffer so
/// nothing allocates; append and pop only.
struct Draft {
    text: [u8; ITEM_TEXT_CAP],
    len: usize,
}

impl Draft {
    const fn new() -> Self {
        Self {
            text: [0; ITEM_TEXT_CAP],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        let slice = self.text.get(..self.len).unwrap_or(&[]);
        core::str::from_utf8(slice).unwrap_or("")
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn clear(&mut self) {
        self.len = 0;
    }

    fn push(&mut self, byte: u8) {
        if let Some(slot) = self.text.get_mut(self.len) {
            *slot = byte;
            self.len += 1;
        }
    }

    fn pop(&mut self) {
        self.len = self.len.saturating_sub(1);
    }

    /// Replace the whole draft, used when a native control reports its full
    /// text after any edit.
    fn set(&mut self, text: &str) {
        self.len = 0;
        for byte in text.as_bytes() {
            let printable = byte.is_ascii_graphic() || *byte == b' ';
            if printable {
                self.push(*byte);
            }
        }
    }
}

// ---- persistence: same on-store shape as before, `[x]/[ ] text` lines ----

fn load(list: &mut Checklist) -> bool {
    *list = Checklist::new();
    let Ok(Some(data)) = store_kv::get(DATA_KEY) else {
        return false;
    };
    let mut start = 0usize;
    for i in 0..data.len() {
        if data.get(i).copied() == Some(b'\n') {
            parse_line(data.get(start..i).unwrap_or(&[]), list);
            start = i + 1;
        }
    }
    if start < data.len() {
        parse_line(data.get(start..).unwrap_or(&[]), list);
    }
    true
}

fn parse_line(line: &[u8], list: &mut Checklist) {
    if line.len() < 4 {
        return;
    }
    let done = line.get(1).copied() == Some(b'x');
    let text = line.get(4..).unwrap_or(&[]);
    if let Ok(text) = core::str::from_utf8(text) {
        if list.len < MAX_ITEMS {
            list.push(text, done);
        }
    }
}

fn save(list: &Checklist) -> bool {
    let mut out = [0u8; MAX_ITEMS * (ITEM_TEXT_CAP + 8)];
    let mut len = 0usize;
    let push = |bytes: &[u8], out: &mut [u8], len: &mut usize| {
        for byte in bytes {
            if let Some(slot) = out.get_mut(*len) {
                *slot = *byte;
                *len += 1;
            }
        }
    };
    for i in 0..list.len {
        let Some(item) = list.items.get(i) else {
            continue;
        };
        if !item.used {
            continue;
        }
        push(
            if item.done { b"[x] " } else { b"[ ] " },
            &mut out,
            &mut len,
        );
        push(item.text_str().as_bytes(), &mut out, &mut len);
        push(b"\n", &mut out, &mut len);
    }
    store_kv::set(DATA_KEY, out.get(..len).unwrap_or(&[])).is_ok()
}

// ------------------------------------------------------------------
// Layout: where everything goes, worked out from the canvas each frame
// ------------------------------------------------------------------

/// Every rectangle one frame draws and hit-tests. `draw` and the pointer
/// handler both ask `layout` for it, so a click lands on what was drawn at
/// whatever size the window is now -- a phone, a phone turned sideways, a
/// tablet, a desktop window being dragged wider.
struct Layout {
    w: f32,
    h: f32,
    /// Every font size and every row height is multiplied by this: the
    /// person's text size, and a little more on a big window so the list
    /// uses the room instead of floating small in it.
    s: f32,
    /// The column everything sits in: the whole width on a phone, centred
    /// and capped on a desktop, where a row a metre wide is hard to read.
    col: Rect,
    /// A short screen (a phone turned sideways): the title and the progress
    /// line share one row, so the height goes to the list.
    short: bool,
    title_size: f32,
    title_y: f32,
    sub_y: f32,
    bar_y: f32,
    list_top: f32,
    row_h: f32,
    row_gap: f32,
    /// How many whole rows the list has room for.
    rows: usize,
    field: Rect,
    add: Rect,
}

fn layout(canvas: u64, items: usize) -> Layout {
    let size = canvas2d::canvas_size(canvas).unwrap_or(gfx::Size {
        width: WIDTH,
        height: HEIGHT,
    });
    let w = size.width.max(1.0);
    let h = size.height.max(1.0);
    // The person's text size, kept to a range a row can still hold.
    let t = Look::now().text_scale.clamp(0.8, 2.4);
    // A tablet or a desktop window: room for bigger rows, not just wider ones.
    let roomy = w >= 700.0 && h >= 700.0;
    let s = if roomy { t * 1.15 } else { t };
    let short = h < SHORT_H;
    let margin = if w < 600.0 { 16.0 } else { 32.0 };
    let col_w = (w - 2.0 * margin).min(COLUMN_MAX * s.max(1.0)).max(1.0);
    let col = Rect::new((w - col_w) * 0.5, 0.0, col_w, h);
    let top = if short {
        12.0
    } else if roomy {
        56.0
    } else {
        24.0
    };

    // The title shrinks before it overflows: at the largest text size the
    // word is wider than a phone.
    let mut title_size = if short { 24.0 } else { 34.0 } * s;
    let title_room = if short { col_w * 0.55 } else { col_w };
    let tw = text_width(canvas, TITLE, title_size);
    if tw > title_room {
        title_size *= title_room / tw;
    }
    let title_y = top + title_size;
    let sub_y = if short { title_y } else { title_y + 28.0 * s };
    let bar_y = sub_y + 14.0 * s;
    let list_top = bar_y + 8.0 + if short { 12.0 } else { 22.0 * s };

    // Controls are never shorter than a fingertip, whatever the text size.
    let input_h = (46.0 * s).max(44.0);
    let bottom = if short {
        12.0
    } else if roomy {
        48.0
    } else {
        24.0
    };
    let lowest = h - bottom - input_h;
    // A short screen trades a little row height for one more row.
    let row_h = (if short { 46.0 } else { 52.0 } * s).max(44.0);
    let row_gap = if short { 8.0 } else { 10.0 * s.min(1.5) };
    // Whole rows only, and when they do not all fit, a line kept for
    // "+ N more" so the person knows to scroll.
    let region = lowest - 16.0 - list_top;
    let fits = |room: f32| ((room + row_gap) / (row_h + row_gap)).max(0.0) as usize;
    let mut rows = fits(region);
    if items > rows {
        rows = fits(region - 22.0 * s);
    }
    // The input strip follows the last item, like the next row of the list,
    // until the list is long enough to push it to the bottom edge. Pinned
    // there from the start, a short list on a tall screen left a band of
    // nothing between the items and the field.
    let after_last = list_top + items as f32 * (row_h + row_gap) + 8.0;
    let input_y = after_last.min(lowest);
    let add_w = (92.0 * s).min(col_w * 0.4);
    let add = Rect::new(col.right() - add_w, input_y, add_w, input_h);
    let field = Rect::new(col.x, input_y, col_w - add_w - 12.0, input_h);
    Layout {
        w,
        h,
        s,
        col,
        short,
        title_size,
        title_y,
        sub_y,
        bar_y,
        list_top,
        row_h,
        row_gap,
        rows,
        field,
        add,
    }
}

impl Layout {
    /// The card for the row on screen at `slot` (0 is the top one shown).
    fn row(&self, slot: usize) -> Rect {
        let y = self.list_top + slot as f32 * (self.row_h + self.row_gap);
        Rect::new(self.col.x, y, self.col.w, self.row_h)
    }

    /// The first item shown, held so the list never scrolls past its last
    /// row -- it also pulls the list back after the window grows.
    fn first_shown(&self, first: usize, items: usize) -> usize {
        first.min(items.saturating_sub(self.rows))
    }
}

/// Which item, if any, the row under (x, y) shows.
fn hit_row(lay: &Layout, list: &Checklist, first: usize, x: f32, y: f32) -> Option<usize> {
    let first = lay.first_shown(first, list.len);
    (0..lay.rows)
        .find(|slot| first + slot < list.len && lay.row(*slot).contains(x, y))
        .map(|slot| first + slot)
}

// ------------------------------------------------------------------
// Palette
// ------------------------------------------------------------------

const BG_TOP: gfx::Color = gfx::Color {
    r: 0.075,
    g: 0.086,
    b: 0.125,
    a: 1.0,
};
const BG_BOT: gfx::Color = gfx::Color {
    r: 0.043,
    g: 0.051,
    b: 0.078,
    a: 1.0,
};
const CARD: gfx::Color = gfx::Color {
    r: 0.129,
    g: 0.145,
    b: 0.196,
    a: 1.0,
};
const CARD_DONE: gfx::Color = gfx::Color {
    r: 0.102,
    g: 0.118,
    b: 0.161,
    a: 1.0,
};
const INK: gfx::Color = gfx::Color {
    r: 0.902,
    g: 0.925,
    b: 0.98,
    a: 1.0,
};
const INK_DIM: gfx::Color = gfx::Color {
    r: 0.478,
    g: 0.525,
    b: 0.627,
    a: 1.0,
};
const INK_DONE: gfx::Color = gfx::Color {
    r: 0.435,
    g: 0.475,
    b: 0.561,
    a: 1.0,
};

// ------------------------------------------------------------------
// Rendering
// ------------------------------------------------------------------

/// One frame, laid out from the canvas it is drawn on. As it draws, it tells
/// the screen reader what is where (`Said`), so a person using VoiceOver or
/// TalkBack hears the title, the progress, every item with whether it is
/// done, the field and the button -- and a double-tap on one arrives as an
/// ordinary tap at its centre.
fn draw(
    canvas: u64,
    win: u64,
    list: &Checklist,
    first: usize,
    draft: &Draft,
    field_focus: bool,
) -> Result<(), gfx::GfxError> {
    let lay = layout(canvas, list.len);
    let s = lay.s;
    let col = lay.col;
    let mut said = Said::new();

    // Deep, considered ground -- a soft vertical gradient, not flat black.
    canvas2d::linear_gradient(
        canvas,
        gfx::Rect {
            x: 0.0,
            y: 0.0,
            width: lay.w,
            height: lay.h,
        },
        BG_TOP,
        BG_BOT,
    )?;

    let accent = color(0.42, 0.62, 1.0, 1.0);
    let accent_soft = color(0.42, 0.62, 1.0, 0.16);

    // ---- header: bold title + progress ----
    let ts = lay.title_size;
    draw_text(canvas, TITLE, col.x, lay.title_y, ts, INK)?;
    let tw = text_width(canvas, TITLE, ts);
    said.heading(Rect::new(col.x, lay.title_y - ts, tw, ts * 1.3), TITLE);

    let total = list.len;
    let done = list.done_count();
    let mut buf = [0u8; 32];
    let sub = progress_label(done as u32, total as u32, &mut buf);
    if let Ok(txt) = core::str::from_utf8(sub) {
        let size = 15.0 * s;
        let sw = text_width(canvas, txt, size);
        // On a short screen it sits at the right end of the title's line.
        let sx = if lay.short { col.right() - sw } else { col.x };
        draw_text(canvas, txt, sx, lay.sub_y, size, INK_DIM)?;
        said.text(Rect::new(sx, lay.sub_y - size, sw, size * 1.3), txt);
    }

    // Progress bar track + accent fill.
    let bar_h = 8.0 * s.max(1.0);
    rounded_rect(
        canvas,
        col.x,
        lay.bar_y,
        col.w,
        bar_h,
        bar_h * 0.5,
        color(0.16, 0.18, 0.24, 1.0),
    )?;
    if total > 0 {
        let frac = (done as f32 / total as f32).clamp(0.0, 1.0);
        let fw = (col.w * frac).max(if done > 0 { 10.0 } else { 0.0 });
        if fw > 0.0 {
            rounded_rect(canvas, col.x, lay.bar_y, fw, bar_h, bar_h * 0.5, accent)?;
        }
    }

    // ---- item rows as cards, from the scrolled-to item down ----
    let first = lay.first_shown(first, list.len);
    for slot in 0..lay.rows {
        let index = first + slot;
        if index >= list.len {
            break;
        }
        if let Some(item) = list.items.get(index) {
            if item.used {
                draw_row(canvas, &lay, slot, item, accent, &mut said)?;
            }
        }
    }
    let below = list.len.saturating_sub(first + lay.rows);
    if below > 0 {
        let mut mbuf = [0u8; 24];
        let more = more_label(below as u32, &mut mbuf);
        if let Ok(txt) = core::str::from_utf8(more) {
            let size = 13.0 * s;
            let y = lay.row(lay.rows).y + size;
            draw_text(canvas, txt, col.x, y, size, INK_DIM)?;
            said.text(Rect::new(col.x, y - size, col.w, size * 1.3), txt);
        }
    }

    // ---- input strip: text field + Add button ----
    let field = lay.field;
    if field_focus {
        rounded_rect(
            canvas,
            field.x - 2.0,
            field.y - 2.0,
            field.w + 4.0,
            field.h + 4.0,
            14.0,
            accent_soft,
        )?;
    }
    rounded_rect(
        canvas,
        field.x,
        field.y,
        field.w,
        field.h,
        12.0,
        color(0.11, 0.125, 0.17, 1.0),
    )?;
    stroke_rounded(
        canvas,
        field.x,
        field.y,
        field.w,
        field.h,
        12.0,
        color(0.24, 0.27, 0.35, 1.0),
    )?;

    let size = 16.0 * s;
    let text_x = field.x + 16.0;
    let text_y = field.y + field.h * 0.5 + size * 0.36;
    let room = field.w - 32.0;
    let typed = draft.as_str();
    // A long draft shows its end, where the typing is happening.
    let n = typed.chars().count();
    let keep = most_that_fit(n, |k| {
        text_width(canvas, skip_chars(typed, n - k), size) <= room
    });
    let shown = skip_chars(typed, n - keep);
    if draft.is_empty() {
        draw_fit(
            canvas,
            "Add an item...",
            text_x,
            text_y,
            size,
            INK_DIM,
            room,
        )?;
    } else {
        draw_text(canvas, shown, text_x, text_y, size, INK)?;
    }
    if field_focus {
        let cx = text_x + text_width(canvas, shown, size) + 2.0;
        fill(canvas, cx, field.y + 12.0, 2.0, field.h - 24.0, accent)?;
    }
    said.field(field, "New item", typed);

    // Add button: filled accent rounded rect with a centered label.
    let add = lay.add;
    let can_add = !draft.is_empty();
    let btn = if can_add {
        accent
    } else {
        color(0.2, 0.24, 0.33, 1.0)
    };
    rounded_rect(canvas, add.x, add.y, add.w, add.h, 12.0, btn)?;
    let label_ink = if can_add {
        color(0.05, 0.08, 0.16, 1.0)
    } else {
        INK_DIM
    };
    let label = 17.0 * s;
    let lw = text_width(canvas, "Add", label);
    let ly = add.y + add.h * 0.5 + label * 0.36;
    draw_text(
        canvas,
        "Add",
        add.x + (add.w - lw) * 0.5,
        ly,
        label,
        label_ink,
    )?;
    said.button(add, "Add");

    canvas2d::present(canvas)?;
    said.send(win);
    Ok(())
}

/// One item row: a rounded card, a drawn checkbox that fills with accent when
/// checked (with a drawn tick), and the item text (dimmed + struck when done),
/// cut with an ellipsis when it is wider than the card.
fn draw_row(
    canvas: u64,
    lay: &Layout,
    slot: usize,
    item: &Item,
    accent: gfx::Color,
    said: &mut Said,
) -> Result<(), gfx::GfxError> {
    let r = lay.row(slot);
    let card = if item.done { CARD_DONE } else { CARD };
    shadow(canvas, r.x, r.y, r.w, r.h, 14.0)?;
    rounded_rect(canvas, r.x, r.y, r.w, r.h, 14.0, card)?;

    let check = 24.0 * lay.s.max(1.0);
    let bx = r.x + 16.0;
    let by = r.y + (r.h - check) * 0.5;
    if item.done {
        rounded_rect(canvas, bx, by, check, check, 7.0, accent)?;
        draw_tick(canvas, bx, by, check)?;
    } else {
        rounded_rect(
            canvas,
            bx,
            by,
            check,
            check,
            7.0,
            color(0.17, 0.19, 0.26, 1.0),
        )?;
        stroke_rounded(
            canvas,
            bx,
            by,
            check,
            check,
            7.0,
            color(0.35, 0.39, 0.49, 1.0),
        )?;
    }

    let size = 17.0 * lay.s;
    let tx = bx + check + 16.0;
    let ty = r.y + r.h * 0.5 + size * 0.36;
    let ink = if item.done { INK_DONE } else { INK };
    let drawn = draw_fit(
        canvas,
        item.text_str(),
        tx,
        ty,
        size,
        ink,
        r.right() - 16.0 - tx,
    )?;
    if item.done {
        fill(canvas, tx, ty - size * 0.35, drawn, 1.5, INK_DONE)?;
    }
    said.toggle(r, item.text_str(), item.done);
    Ok(())
}

/// A white checkmark inside a box at (bx, by) of side `s`.
fn draw_tick(canvas: u64, bx: f32, by: f32, s: f32) -> Result<(), gfx::GfxError> {
    let white = color(0.98, 0.99, 1.0, 1.0);
    let p0 = (bx + s * 0.24, by + s * 0.52);
    let p1 = (bx + s * 0.42, by + s * 0.70);
    let p2 = (bx + s * 0.78, by + s * 0.30);
    thick_line(canvas, p0.0, p0.1, p1.0, p1.1, 1.5, white)?;
    thick_line(canvas, p1.0, p1.1, p2.0, p2.1, 1.5, white)?;
    Ok(())
}

// ------------------------------------------------------------------
// Drawing helpers
// ------------------------------------------------------------------

fn fill(canvas: u64, x: f32, y: f32, w: f32, h: f32, c: gfx::Color) -> Result<(), gfx::GfxError> {
    canvas2d::fill_rect(
        canvas,
        gfx::Rect {
            x,
            y,
            width: w,
            height: h,
        },
        c,
    )
}

/// A filled rounded rectangle. One host call, antialiased on the curve --
/// the cross-of-rects-plus-corner-discs version this replaced showed seams
/// where the bands met the discs.
fn rounded_rect(
    canvas: u64,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    c: gfx::Color,
) -> Result<(), gfx::GfxError> {
    canvas2d::fill_round_rect(
        canvas,
        gfx::Rect {
            x,
            y,
            width: w,
            height: h,
        },
        radii(r),
        c,
    )
}

/// A thin rounded-rect outline. The hand-built version drew the corners as
/// 1px dots, so every empty checkbox and text field had four visible gaps.
fn stroke_rounded(
    canvas: u64,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    c: gfx::Color,
) -> Result<(), gfx::GfxError> {
    canvas2d::stroke_round_rect(
        canvas,
        gfx::Rect {
            x,
            y,
            width: w,
            height: h,
        },
        radii(r),
        1.5,
        c,
    )
}

/// A soft shadow under a card, drawn before the card itself.
fn shadow(canvas: u64, x: f32, y: f32, w: f32, h: f32, r: f32) -> Result<(), gfx::GfxError> {
    canvas2d::drop_shadow_round_rect(
        canvas,
        gfx::Rect {
            x,
            y: y + 2.0,
            width: w,
            height: h,
        },
        radii(r),
        10.0,
        color(0.0, 0.0, 0.0, 0.28),
    )
}

fn radii(r: f32) -> gfx::CornerRadii {
    gfx::CornerRadii {
        top_left: r,
        top_right: r,
        bottom_right: r,
        bottom_left: r,
    }
}

fn disc(canvas: u64, cx: f32, cy: f32, r: f32, c: gfx::Color) -> Result<(), gfx::GfxError> {
    canvas2d::fill_circle(canvas, gfx::Point { x: cx, y: cy }, r, c)
}

/// A thick line drawn as a chain of small discs so any angle reads smooth.
fn thick_line(
    canvas: u64,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    width: f32,
    c: gfx::Color,
) -> Result<(), gfx::GfxError> {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = sqrtf(dx * dx + dy * dy).max(0.001);
    let steps = (len / 1.2) as i32 + 1;
    let mut i = 0i32;
    while i <= steps {
        let t = i as f32 / steps as f32;
        disc(canvas, x0 + dx * t, y0 + dy * t, width, c)?;
        i += 1;
    }
    Ok(())
}

fn draw_text(
    canvas: u64,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    c: gfx::Color,
) -> Result<(), gfx::GfxError> {
    canvas2d::draw_text(canvas, text, gfx::Point { x, y }, size, c)
}

/// Draw `s` in at most `room` points: all of it, or the longest leading part
/// that fits and an ellipsis. A row running past its card reads as a broken
/// app; one cut short reads as "there is more". Returns the width drawn, so a
/// strike-through covers exactly the text.
fn draw_fit(
    canvas: u64,
    s: &str,
    x: f32,
    y: f32,
    size: f32,
    c: gfx::Color,
    room: f32,
) -> Result<f32, gfx::GfxError> {
    let full = text_width(canvas, s, size);
    if full <= room {
        draw_text(canvas, s, x, y, size, c)?;
        return Ok(full);
    }
    let ell = text_width(canvas, "\u{2026}", size);
    let n = s.chars().count();
    let keep = most_that_fit(n, |k| {
        text_width(canvas, take_chars(s, k), size) + ell <= room
    });
    let part = take_chars(s, keep).trim_end();
    let pw = text_width(canvas, part, size);
    draw_text(canvas, part, x, y, size, c)?;
    draw_text(canvas, "\u{2026}", x + pw, y, size, c)?;
    Ok(pw + ell)
}

/// The largest `k` in `0..=n` for which `fits(k)` holds, when it holds for
/// every smaller `k` too. A binary search, so a long item costs a handful of
/// measurements rather than one per character.
fn most_that_fit(n: usize, fits: impl Fn(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

/// The first `k` characters of `s`. Counted in characters, not bytes, so a
/// cut never lands inside one.
fn take_chars(s: &str, k: usize) -> &str {
    let end = s.char_indices().nth(k).map_or(s.len(), |(i, _)| i);
    s.get(..end).unwrap_or(s)
}

/// `s` without its first `k` characters.
fn skip_chars(s: &str, k: usize) -> &str {
    let start = s.char_indices().nth(k).map_or(s.len(), |(i, _)| i);
    s.get(start..).unwrap_or("")
}

fn color(r: f32, g: f32, b: f32, a: f32) -> gfx::Color {
    gfx::Color { r, g, b, a }
}

/// Rendered width of a string at a given font size, measured by the host with
/// the same font layout `draw_text` draws with.
///
/// This used to be `chars * size * 0.52`, an invented constant on a
/// proportional face where `i` and `W` differ about four times in real width,
/// so a centred label was not centred and a caret sat beside its text rather
/// than after it. `measure_text` is the true answer; the fallback is only
/// reached if the canvas handle is bad, in which case nothing else draws
/// either.
fn text_width(canvas: u64, s: &str, size: f32) -> f32 {
    match canvas2d::measure_text(canvas, s, size) {
        Ok(m) => m.width,
        Err(_) => 0.0,
    }
}

fn sqrtf(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut g = x;
    let mut i = 0;
    while i < 6 {
        g = 0.5 * (g + x / g);
        i += 1;
    }
    g
}

// ---- number / label formatting into byte buffers, panic-free ----

fn progress_label(done: u32, total: u32, buf: &mut [u8; 32]) -> &[u8] {
    let mut pos = 0usize;
    push_num(buf, &mut pos, done);
    push_bytes(buf, &mut pos, b" of ");
    push_num(buf, &mut pos, total);
    push_bytes(buf, &mut pos, b" done");
    buf.get(..pos).unwrap_or(b"")
}

fn more_label(n: u32, buf: &mut [u8; 24]) -> &[u8] {
    let mut pos = 0usize;
    push_bytes(buf, &mut pos, b"+ ");
    push_num(buf, &mut pos, n);
    push_bytes(buf, &mut pos, b" more");
    buf.get(..pos).unwrap_or(b"")
}

fn push_bytes(buf: &mut [u8], pos: &mut usize, bytes: &[u8]) {
    for b in bytes {
        if let Some(slot) = buf.get_mut(*pos) {
            *slot = *b;
            *pos += 1;
        }
    }
}

fn push_num(buf: &mut [u8], pos: &mut usize, value: u32) {
    if value == 0 {
        if let Some(slot) = buf.get_mut(*pos) {
            *slot = b'0';
            *pos += 1;
        }
        return;
    }
    let mut scratch = [0u8; 10];
    let mut n = value;
    let mut count = 0usize;
    while n > 0 && count < scratch.len() {
        if let Some(slot) = scratch.get_mut(count) {
            *slot = b'0' + (n % 10) as u8;
        }
        n /= 10;
        count += 1;
    }
    let mut i = count;
    while i > 0 {
        i -= 1;
        if let Some(src) = scratch.get(i) {
            if let Some(dst) = buf.get_mut(*pos) {
                *dst = *src;
                *pos += 1;
            }
        }
    }
}

fn number_bytes(value: u32, buf: &mut [u8; 10]) -> &[u8] {
    let mut pos = 0usize;
    push_num(buf, &mut pos, value);
    buf.get(..pos).unwrap_or(b"0")
}

// ------------------------------------------------------------------
// Entry point
// ------------------------------------------------------------------

impl krate::Guest for Component {
    fn run() -> i32 {
        let size = types::WindowSize {
            width: WIDTH as u32,
            height: HEIGHT as u32,
        };
        let Ok(win) = window::create(TITLE, size) else {
            return 30;
        };
        if window::show(win).is_err() {
            return 31;
        }
        if tree::set_root(win, &stack_root()).is_err()
            || tree::upsert_node(win, &canvas_node()).is_err()
        {
            let _ = window::close(win);
            return 32;
        }
        let canvas = match canvas2d::bind(win, CANVAS_ID) {
            Ok(c) => c,
            Err(_) => {
                let _ = window::close(win);
                return 33;
            }
        };
        // No design size: a list should use the room it is given, so every
        // frame is laid out from `canvas_size` (see `layout`) rather than
        // drawn at one size and scaled into the window with bands around it.

        let mut list = Checklist::new();
        if !load(&mut list) || list.len == 0 {
            for seed in SEED_ITEMS {
                list.push(seed, false);
            }
        }
        let mut draft = Draft::new();
        let mut field_focus = false;
        // The first item shown, and wheel travel not yet turned into a row.
        // The list scrolls a whole row at a time, so it never stops on half
        // a card.
        let mut first = 0usize;
        let mut wheel = 0.0f32;

        let raw = args::raw();
        let quick = raw
            .as_bytes()
            .split(|byte| *byte == b'\n')
            .next()
            .is_some_and(|first| first == b"quick");

        let commit_draft = |list: &mut Checklist, draft: &mut Draft| -> bool {
            if draft.is_empty() || list.len >= MAX_ITEMS {
                return false;
            }
            list.push(draft.as_str(), false);
            draft.clear();
            save(list)
        };

        let mut saved_any = false;

        if quick {
            // The automated shot / verification run. Start from a clean, fixed
            // list rather than whatever prior CI runs accumulated, so the frame
            // is a believable, half-done checklist and does not grow every run.
            // Then prove the type + add + toggle + save paths on it.
            list = Checklist::new();
            list.push("Buy milk", true);
            list.push("Write the pitch", false);
            list.push("Ship the demo", false);
            list.push("Book the venue", false);
            draft.set("Record the walkthrough");
            if commit_draft(&mut list, &mut draft) {
                saved_any = true;
            }
            list.toggle(1);
            if save(&list) {
                saved_any = true;
            }
            let _ = draw(canvas, win, &list, first, &draft, false);
            report(&list, saved_any);
            let _ = window::close(win);
            return 0;
        }

        if draw(canvas, win, &list, first, &draft, field_focus).is_err() {
            let _ = window::close(win);
            return 34;
        }

        let mut idle_rounds = 0u32;
        let mut round = 0u32;
        while round < MAX_WAIT_ROUNDS {
            round += 1;
            let event = events::wait(Some(WAIT_ROUND_MILLIS));
            if event.is_none() {
                idle_rounds += 1;
                // Only a headless check gives up on silence. A person who
                // opens this and thinks for a moment must not watch the
                // window close itself.
                if quick && idle_rounds >= MAX_IDLE_ROUNDS {
                    break;
                }
                continue;
            }
            idle_rounds = 0;
            let mut dirty = false;
            let mut done = false;
            match event {
                Some(types::Event::Pointer(p)) if p.pressed => {
                    // The same layout the last frame was drawn from, so the
                    // tap lands on what the person saw.
                    let lay = layout(canvas, list.len);
                    if let Some(index) = hit_row(&lay, &list, first, p.x, p.y) {
                        list.toggle(index);
                        if save(&list) {
                            saved_any = true;
                        }
                        field_focus = false;
                        dirty = true;
                    } else if lay.add.contains(p.x, p.y) {
                        if commit_draft(&mut list, &mut draft) {
                            saved_any = true;
                            first = list.len;
                        }
                        dirty = true;
                    } else if lay.field.contains(p.x, p.y) {
                        field_focus = true;
                        dirty = true;
                    } else {
                        field_focus = false;
                        dirty = true;
                    }
                }
                Some(types::Event::TextChanged(changed)) => {
                    draft.set(&changed.text);
                    field_focus = true;
                    dirty = true;
                }
                Some(types::Event::TextInput(text)) => {
                    for byte in text.as_bytes() {
                        let printable = byte.is_ascii_graphic() || *byte == b' ';
                        if printable {
                            draft.push(*byte);
                        }
                    }
                    field_focus = true;
                    dirty = true;
                }
                Some(types::Event::Key(key)) if key.pressed => {
                    if key.key.as_bytes() == b"Backspace" {
                        draft.pop();
                        field_focus = true;
                        dirty = true;
                    } else if key.key.as_bytes() == b"Enter" || key.key.as_bytes() == b"Return" {
                        if commit_draft(&mut list, &mut draft) {
                            saved_any = true;
                            // Scroll to the end, so the new item is in view.
                            first = list.len;
                        }
                        dirty = true;
                    }
                }
                // Ctrl-scroll means zoom on every desktop; leave it alone.
                Some(types::Event::Wheel(w)) if !w.modifiers.control => {
                    let lay = layout(canvas, list.len);
                    let step = (lay.row_h + lay.row_gap) * 0.5;
                    wheel += w.dy;
                    while wheel >= step {
                        first += 1;
                        wheel -= step;
                    }
                    while wheel <= -step {
                        first = first.saturating_sub(1);
                        wheel += step;
                    }
                    first = lay.first_shown(first, list.len);
                    dirty = true;
                }
                // A new size or a new look: lay the frame out again.
                Some(types::Event::Resized(_)) | Some(types::Event::ThemeChanged(_)) => {
                    dirty = true;
                }
                Some(types::Event::CloseRequested(_)) => {
                    done = true;
                }
                _ => {}
            }
            if dirty {
                first = layout(canvas, list.len).first_shown(first, list.len);
                let _ = draw(canvas, win, &list, first, &draft, field_focus);
            }
            if done {
                break;
            }
        }

        report(&list, saved_any);
        let _ = window::close(win);
        0
    }
}

fn report(list: &Checklist, saved_any: bool) {
    let out = stdio::stdout();
    let _ = out.write(b"items:");
    let mut buf = [0u8; 10];
    let _ = out.write(number_bytes(list.len as u32, &mut buf));
    let _ = out.write(b"\n");
    if saved_any {
        let _ = out.write(b"saved:yes\n");
    }
}

// ----- widget builders (one canvas filling the window) -----

fn stack_root() -> types::WidgetNode {
    node(ROOT_ID, None, types::WidgetKind::Stack)
}

fn canvas_node() -> types::WidgetNode {
    node(CANVAS_ID, Some(ROOT_ID), types::WidgetKind::Canvas)
}

fn node(id: u64, parent: Option<u64>, kind: types::WidgetKind) -> types::WidgetNode {
    types::WidgetNode {
        id,
        parent,
        kind,
        label: None,
        role: None,
        style: types::Style {
            width: None,
            height: None,
            grow: 0.0,
            padding: 0.0,
            text: None,
            place: None,
            box_: None,
        },
        checked: None,
        value: None,
        selected: None,
        text_cursor: None,
    }
}

krate::export!(Component);
```

`manifest.toml`:

```toml
[app]
id = "dev.krate.checklist"
name = "Krate Checklist"
version = "0.1.0-dev"
entry = "target/wasm32-wasip1/release/krate_checklist.wasm"
world = "krate:app/gui@0.2.0"

[[capabilities]]
cap = "ui.window:create"
rationale = "Open the checklist window"
required = true

[[capabilities]]
cap = "io.stdout"
rationale = "Report state on exit for automated runs"
required = true

[[capabilities]]
cap = "io.args"
rationale = "Read the quick-run flag used by automated tests"
required = true

[[capabilities]]
cap = "store.kv"
rationale = "Save your checklist items"
required = true
```

---

# The handoff: you cannot build this, and you must say so

**You have no compiler.** You cannot run the app, you cannot see whether it
compiles, and you cannot check its imports. Do not tell the person their app
works, is tested, or is ready. Say what you wrote and hand it to them to build.

After the three files, end with the build instructions, adapted to their name:

> Save these three files into a folder, then run:
>
>     krate check-app .
>
> That builds the app, checks it imports only Krate APIs, and runs it once. If
> it prints `OK`, the app is real. If it fails, it names the stage and the exact
> fix -- paste that back to me and I will correct the code.
>
> If you do not have Krate yet, get it from https://krate.tech and let
> `krate create "<what you want>"` set the folder up for you first, which also
> fills in the paths marked `PREFIX`.

**When they paste back a failure, fix it against this document** -- the failing
stage names what went wrong, and the rules above say why. Common ones:

- *failed at imports, `wasi:*` found* -- a panic path is reachable. Look for
  `format!`, `.unwrap()`, `[i]` indexing, or a missing `krate` dependency.
- *no global memory allocator found* -- the `krate` dependency was removed from
  `Cargo.toml`. Put it back.
- *unresolved import / no function named ...* -- a function was invented. Find
  the real one in the API sections above.
- *failed at run* -- the app probably did not handle the bare `quick` argument,
  or it opened a window and waited forever.

**If the request is something Krate cannot do, say so instead of writing code.**
Krate apps cannot reach another person's device, run in the background, or read
your email or accounts. Producing a plausible-looking app over invented local
data wastes the person's build and is worse than a straight answer.
