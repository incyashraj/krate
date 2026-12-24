//! The context pack an AI author is handed: `KRATE_AUTHORING.md`.
//!
//! The authoring agent used to be given a paragraph of rules and left to guess
//! everything else -- what functions exist, what capabilities a manifest may
//! name, which of the shipped apps is the closest example to adapt. Guessing is
//! the predictable outcome of asking someone to write against an API they
//! cannot see, and it is why the agent was template-bound.
//!
//! This module generates one Markdown file, dropped into the app directory, so
//! the agent builds against real facts:
//!
//! 1. the SDK API surface (every callable `krate::*` function),
//! 2. the capability catalog (every manifest capability name and what it does),
//! 3. the no_std discipline (the rules, with the why),
//! 4. the GUI world's interfaces (ui / gfx / audio / speech), and
//! 5. an index of the shipped example apps, by shape.
//!
//! Sections 1, 2, 4, and 5 are generated from the same sources the runtime
//! compiles against -- the SDK crate, the capability registry, the WIT, and the
//! `apps/` tree -- so the pack cannot drift out of date the way a hand-written
//! reference would. Section 3 is authored prose because it is guidance, not
//! data; the facts it points at (helpers, versions) live in the generated
//! sections beside it.

use std::path::Path;

use crate::sdk_reference;

/// The phase-3 GUI-world WIT, baked in at compile time so the generated GUI
/// reference always matches the interfaces this binary builds against. These
/// four are the interfaces an app reaches through its generated `bindings`
/// rather than through the `krate::*` SDK functions.
const UI_WIT: &str = include_str!("../../../wit/krate/phase4/deps/ui/ui.wit");
const GFX_WIT: &str = include_str!("../../../wit/krate/phase4/deps/gfx/gfx.wit");
const AUDIO_WIT: &str = include_str!("../../../wit/krate/phase4/deps/audio/audio.wit");
const CAMERA_WIT: &str = include_str!("../../../wit/krate/phase4/deps/camera/camera.wit");
const SPEECH_WIT: &str = include_str!("../../../wit/krate/phase4/deps/speech/speech.wit");
// The shared packages too, so the pack's interface index is COMPLETE. The
// authoring study measured what an incomplete index costs: a build that
// cannot answer "what exactly does locale expose?" from the pack opens
// bindings.rs or the SDK source instead, and each such hunt is a full model
// round trip (~14s and ~128k tokens re-read, measured across 15 builds).
const FS_WIT: &str = include_str!("../../../wit/krate/phase4/deps/fs/fs.wit");
const IO_WIT: &str = include_str!("../../../wit/krate/phase4/deps/io/io.wit");
const LOCALE_WIT: &str = include_str!("../../../wit/krate/phase4/deps/locale/locale.wit");
const NET_WIT: &str = include_str!("../../../wit/krate/phase4/deps/net/net.wit");
const RANDOM_WIT: &str = include_str!("../../../wit/krate/phase4/deps/random/random.wit");
const STORE_WIT: &str = include_str!("../../../wit/krate/phase4/deps/store/store.wit");
const TIME_WIT: &str = include_str!("../../../wit/krate/phase4/deps/time/time.wit");

/// Generate the full `KRATE_AUTHORING.md` for an app in `app_dir`.
///
/// `app_dir` is used only to find the workspace root so the example index can
/// read the sibling `apps/` tree; when the apps tree cannot be found (a checkout
/// without it, a released binary), that one section is omitted rather than
/// failing -- the rest of the pack is the load-bearing part.
pub fn generate(app_dir: &Path) -> String {
    let mut out = String::new();
    out.push_str(HEADER);
    out.push_str(&sdk_surface_section());
    out.push_str(&capability_catalog_section());
    out.push_str(DESIGN_PATTERNS_SECTION);
    out.push_str(BACKEND_CLIENT_SECTION);
    out.push_str(SENSES_SECTION);
    out.push_str(APP_DESIGN_SECTION);
    out.push_str(GAME_FEEL_SECTION);
    out.push_str(NO_STD_SECTION);
    out.push_str(&crate::app_icon::pack_section());
    out.push_str(GPU_SECTION);
    out.push_str(WINDOW_LAYOUT_SECTION);
    out.push_str(PACKING_SECTION);
    out.push_str(&gui_world_section());
    out.push_str(&types_section());
    out.push_str(&example_index_section(app_dir));
    out
}

/// Every record, enum, variant and flags the interfaces name, with their
/// fields.
///
/// The single biggest cost in a build, measured across 15 of them: the pack
/// listed every FUNCTION and not one TYPE, so an agent that needed to know
/// what an `Event` holds, or which variants a `PointerButton` has, opened
/// the 22,293-line generated `bindings.rs` and grepped. 45% of all tool
/// calls were that archaeology, worth 280-440 seconds per build by two
/// independent measurements, and the median build spent 59% of its
/// wall-clock before the first line of app code existed.
///
/// The prompt is cached, so this is close to free: 13 KB against a ~48K
/// prompt, about +7%, versus minutes of hunting. It is also generated from
/// the same WIT the app compiles against, so it cannot drift from the
/// truth the way a hand-written list would (K-837).
fn types_section() -> String {
    let mut out = String::from(
        "\n## The types these functions take and return\n\n\
         Every record, enum and variant the interfaces above name, straight \
         from the WIT the SDK is generated from. Field names become \
         snake_case in Rust; `list<u8>` is `Vec<u8>`, `option<t>` is \
         `Option<T>`, `result<t, e>` is `Result<T, E>`. You do not need to \
         open `bindings.rs` to look any of this up -- if a type is not here, \
         it is not in the API.\n",
    );
    for (package, wit) in [
        ("ui", UI_WIT),
        ("gfx", GFX_WIT),
        ("audio", AUDIO_WIT),
        ("camera", CAMERA_WIT),
        ("speech", SPEECH_WIT),
        ("fs", FS_WIT),
        ("io", IO_WIT),
        ("locale", LOCALE_WIT),
        ("net", NET_WIT),
        ("random", RANDOM_WIT),
        ("store", STORE_WIT),
        ("time", TIME_WIT),
    ] {
        let block = wit_types(wit);
        if block.is_empty() {
            continue;
        }
        out.push_str(&format!("\n### krate:{package}\n\n```wit\n{block}```\n"));
    }
    out
}

/// Pull every type definition out of a WIT file, brace-balanced.
///
/// Deliberately textual rather than a WIT parse: the file is the source of
/// truth and its own syntax is the clearest way to state a record's fields.
/// A type whose body does not close is skipped rather than truncated, so a
/// malformed file can never put half a definition in the pack.
fn wit_types(wit: &str) -> String {
    let mut out = String::new();
    let lines: Vec<&str> = wit.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        let is_type = ["record ", "enum ", "variant ", "flags "]
            .iter()
            .any(|kind| trimmed.starts_with(kind));
        if !is_type {
            i += 1;
            continue;
        }
        let mut depth = 0i32;
        let mut block = String::new();
        let mut closed = false;
        for line in &lines[i..] {
            depth += line.matches('{').count() as i32;
            depth -= line.matches('}').count() as i32;
            block.push_str(line.trim_end());
            block.push('\n');
            i += 1;
            if depth <= 0 {
                closed = true;
                break;
            }
        }
        if closed {
            // Comment lines inside a body are the WIT's own explanation and
            // are worth their bytes; a blank trailing line is not.
            out.push_str(block.trim_end());
            out.push_str("\n\n");
        }
    }
    out
}

const HEADER: &str = "\
# Building a Krate app

This file is generated from the SDK, the capability registry, the WIT, and the
shipped example apps, so everything in it is accurate for the exact toolchain
that will build your app. Read it before you write code, and keep it open.

The loop: write code, then run `krate check-app .` in this directory. It builds
the app, checks it imports only Krate APIs, and runs it once. On failure it
names the stage and the fix. Do not stop until it prints `OK`.

For anything visual, `OK` is the floor, not the finish. check-app is a
correctness oracle, not a taste oracle: it will pass a frame with a seam
through the sky and a reflection floating loose. The loop that actually
improves a visual app is: render a frame headless with
`krate run <entry.wasm> --shoot frame.png -- quick`, LOOK at the picture,
name the one specific defect you can see, fix that, render again. Add
`krate run <entry.wasm> --check-layout -- quick` to catch text drawn over
text (it is a `run` flag, not a `check-app` one -- a real build wasted
attempts discovering that). Every pass through that
loop is worth more than another green check.

Say what the app is FOR, so check-app can prove it does it. Beside\n\
`manifest.toml`, write `krate-check.toml`: the app's primary task as steps a\n\
driver can do and what must then be on screen. check-app runs it after the\n\
usability checks and fails if the task cannot be completed, listing what was\n\
on screen instead. Keep it to the one thing the app exists to do:\n\
\n\
```toml\n\
name = \"add an item to the list\"\n\
[[step]]\n\
click = \"Add\"          # the label of a control on screen\n\
[[step]]\n\
type = \"milk\"          # keys go to whatever has focus\n\
[[step]]\n\
key = \"Enter\"\n\
[[step]]\n\
expect_text = \"milk\"   # a label containing this must now be on screen\n\
```\n\
\n\
Steps: `click`, `type`, `compose`, `key`, `paste`, `pick`, `scroll`, `wait_ms`, `expect_text`,\n\
`expect_no_text`, `expect_stored`, `expect_notified`, `expect_requested`,\n\
one per step; `expect_stored = \"milk\"` is checked against the app's own\n\
store on disk (its key-value store and database), `expect_notified =\n\
\"Lunch\"` against the notifications the app handed Krate, and\n\
`expect_requested = \"api.example.com\"` against the requests Krate sent\n\
for it -- not against anything the app says on screen, so an app that\n\
saves, reminds or fetches proves it did.\n\
A `click` step can add `button = \"secondary\"` to right-click (a\n\
context menu), and any step `window = 2` to act on and read the second\n\
window the app opened (a pop-out).\n\
`key = \"Shift+ArrowLeft\"` or\n\
`\"Primary+a\"` (Cmd on a Mac, Ctrl elsewhere) or `\"Primary+Alt+f\"`\n\
(Alt is Option on a Mac) presses a chord,\n\
`paste = \"text\"` pastes it as a person would, and `pick = \"notes.txt\"`\n\
(before the click that opens a picker) answers the app's next file or\n\
folder picker with an empty file or folder of that name, made for the\n\
check. `scroll = \"0 400\"` turns the mouse wheel down 400 pixels over the\n\
middle of the window (`\"0 -400\"` back up, `\"0 400 0.5,0.8\"` at a point):\n\
an app whose list runs past the bottom proves its last rows can be reached\n\
with a `scroll` and then an `expect_text` of the last row. `compose = \"にほん\"`\n\
is a word an input method is still working on, and `type = \"日本\"` after it\n\
the word the person chose: how an editor the app draws proves it can be typed\n\
into in Japanese. check-app turns\n\
the wheel once by itself and fails an app that shows rows below its window\n\
and moves nothing. A task with no expectation is refused: completing it has to\n\
mean something. In an app drawn on a canvas, `click` and `expect_text`\n\
find what the app tells the screen reader (`krate::layout::Said`), at the\n\
place it said. `krate run <app> --task steps.toml` does the steps alone\n\
and fails naming the step that could not be done.\n\
\n\
The one hard rule: a Krate component may import ONLY `krate:*` interfaces.
Reaching the operating system through `std` instead of through Krate pulls
`wasi:*` imports in, and the app is rejected at the import check. Everything
below is in service of writing an app that passes that check.

## The first-build failures, before you write a line

Start `src/lib.rs` with `use krate::prelude::*;`. A Krate app is `no_std`,
and in `no_std` the float methods -- `x.floor()`, `round`, `ceil`, `sqrt`,
`sin`, `cos`, `atan2`, `powf`, `rem_euclid` -- do not exist on `f32` or
`f64`. The prelude brings them back with `std`'s meanings (it holds
`krate::math::F32Ext` and `F64Ext`). Without it the build fails with
\"no method named `floor` found for type `f32`\" -- the first app built
from this file through Claude's connector failed exactly so. Never hand-write a
floor by casting to an integer: that rounds toward zero, wrong for every
negative number.

## Before you doubt: these are all real

Past builds concluded, mid-run, that Krate \"cannot\" do things it does --
one wrote \"Krate apps cannot fetch live currency rates from the internet\"
at step 49 and built a worse app around that wrong belief, while this file
described the network in nine places. Every line below is a real, shipped
capability. Believe this table over your instinct:

- **Live network fetch IS real.** Declare `net.http`. `net::begin` /
  `net::poll` from the SDK, in a CLI app and a GUI app alike.
  A currency converter fetching live rates is a normal Krate app.
- **The real clock IS real, in the person's own time zone.** `time.clock`
  gives epoch milliseconds; `krate::locale::today()` is the local day
  number and `krate::locale::local_now()` the local date and time. Never
  `epoch_ms / 86_400_000` for a day a person sees -- that is the UTC day.
- **The microphone IS real** (`audio.capture`), **the camera IS real**
  (`camera.capture`), **speech-to-text IS real** (`speech`).
- **Remembering things IS real.** `store.kv` / `store.sql` persist across
  runs with no fs grant at all. A `store.kv` value holds up to 1 MiB and
  `set` returns an error past it -- check the result and say so on screen.
  A document the person writes goes in a file (`ui.dialog:file-save`).
  What an app keeps in `store.kv` or its own files follows a signed-in
  person to every device they use, end-to-end encrypted, with no code.
- **Working on the person's own files IS real.** Declare
  `ui.dialog:open-folder`; their pick is the grant.
- **Excel files ARE real.** `krate::sheets` (the `sheets` feature) reads
  the .xlsx, .ods or .csv a person opens into sheets, rows and typed
  cells, and writes the .xlsx or .csv they save.
- **Machines ARE real.** `krate::modbus` (Modbus RTU over the picked
  serial port, Modbus TCP) and `krate::mqtt` (an MQTT 3.1.1 client) read
  PLCs and instruments and publish readings to a broker.

If you catch yourself writing \"Krate apps cannot ...\" about anything in
this file, stop and re-read the section instead. The true wall list is
short: no screen capture, no sending input to other apps, no background
process after the last window closes. An app may open several windows
(a pop-out note, a palette, an inspector): each `window::create` gives its
own id, tree and canvas, and every event names the window it came from.

## This file is complete. Do not go hunting.

Every callable interface is in this file, generated from the same WIT and
SDK source the bindings are built from. Do not open `src/bindings.rs` or
the SDK's own sources (`lib.rs`, `bindings_gui.rs`, `phase3.rs`) to
check a name: they are generated plumbing at under 1% signal, each open
costs a full model round trip, and they contain nothing this file lacks.
If a name is not in this file, it does not exist -- do not invent it. The
only files worth opening besides this one are the single closest example
app and the code you are writing.

";

/// The patterns that separate a modern app from a dated one, and the grant
/// shape that separates a trustworthy manifest from a scary one. Hand-written
/// because these are judgments, not signatures -- the WIT docs carry the
/// per-function detail.
const DESIGN_PATTERNS_SECTION: &str = "\n---\n\n\
# 2b. Two patterns that decide how good the app feels\n\n\
## Working on a folder the person chooses\n\n\
Never declare a wide fs scope like `fs.list:**` -- check-app refuses it, and \
a manifest that reads as \"everything\" fails the person reading it even \
though the sandbox holds. For an app that works on THEIR folder (a tidier, a \
batch renamer, a photo shrinker), declare only `ui.dialog:open-folder` and \
call `ui.dialog.open-folder(window, title)`. The person's pick IS the grant: \
you get `{ name, token }`, and every ordinary fs call works under \
`picked/<token>/...` -- list it, read files, write results, make \
subfolders. No fs capability at all. On a computer the token stays good \
on this app's later runs until the folder is gone or the person takes it back, so an app \
that reopens its folder (a notes vault, a photo library) saves the token in \
`store.kv` and tries `fs::list(\"picked/<token>\")` at start; only when that \
fails does it ask again. To delete a file the way a person expects, \
`krate::ui::trash::move_to_trash(path)` sends it to the computer's Trash \
(Recycle Bin on Windows) wherever the app may delete that path, no new \
permission; in a browser tab or on a phone it answers `Unavailable`, and \
the app then deletes for good or keeps its own bin. `apps/krate-tidy` is the worked \
example: a folder tidier whose manifest has zero fs lines. For output the \
app keeps between runs, use its own folder with a narrow scope like \
`fs.write:./exports/**`.\n\n\
To react when files arrive or change in that folder -- a drop folder, an \
inbox a scanner fills -- `let w = krate::fs::watch::start(\"picked/<token>\")?` \
once, then `krate::fs::watch::changes(w)?` from the event loop: a list of \
`{ path, kind: Created | Modified | Removed, is_dir }` since the last call, \
with `path` ready to pass to `fs::read`. It looks at most four times a \
second (asking sooner returns an empty list), and on a computer it walks \
the folder only when the system says something changed, so calling it \
every frame is fine and a quiet folder costs nothing -- do not poll on a \
timer of your own. Allowed wherever listing the folder is; no extra \
capability.\n\n\
To run a program on the computer -- an editor building with `cargo`, \
formatting with `rustfmt`, talking to `rust-analyzer` -- declare each one by \
its bare name, `process.run:cargo` (no path, no `*`), and `process.terminal` \
for a terminal; the person is asked about each, in words that say a program \
can do what they can. `let p = krate::process::Process::start(\"cargo\", \
&[\"build\", \"--message-format=json\"], \"picked/<token>\")?` runs it in the \
picked folder (or `\".\"`, the app's own); then from the event loop \
`p.read_stdout(65536)?` and `p.read_stderr(65536)?` (never wait: empty when \
nothing new, `ended` when done) and `p.wait(0)?` (`Some(status)` once it \
ended). `p.write(bytes)` feeds stdin (a language server's requests). \
`Process::terminal(\"picked/<token>\", cols, rows)` opens the person's shell: \
type with `write`, draw what `read_stdout` returns (escape sequences \
included), `resize` when the panel changes. Dropping a `Process` kills it, \
and every one ends with the app. A command-line app may call \
`krate::process::run(\"cargo\", &[\"--version\"], \".\")?` and get the whole \
output. On a refusal show `krate::process::words(&err)`: \"the app did not ask \
to run X\", \"X is not installed on this computer\". A computer only: a \
browser tab and a phone refuse every call in words.\n\n\
To talk to a device on a serial line -- a lab instrument, a field sensor, an \
Arduino or other board, a drone or robot over USB serial -- declare \
`device.serial` with a rationale. The app never lists ports and never names \
one: `krate::serial::pick(\"Choose the plate reader\")?` (from a button the \
person taps) shows them the computer's serial devices and answers the one \
they choose, `None` when they cancel. That pick is the grant, for that one \
device, until the `Port` is dropped or the app ends; a second device needs a \
second pick. Then `port.open(&krate::serial::Settings::baud(115_200))?` (8N1, \
reads wait up to a second; build `Settings { baud_rate, data_bits, parity, \
stop_bits, read_timeout_ms }` for anything else), `port.write(b\"READ\\r\\n\")?`, \
and `port.read(256, Some(50))?` from the event loop -- it returns at most \
that many bytes and is empty when the wait ran out, so keep a short wait in \
a windowed app and collect lines yourself. At most 65536 bytes a call and a \
wait of at most 60000 ms. `Err(NotAllowed)` names `device.serial` (not \
declared, or the person said no); `Err(Busy)` is another program holding \
the device; `Err(Disconnected)` is the cable pulled: offer to pick again. \
Show `krate::serial::words(&err)`. On a computer (macOS, Windows, Linux), \
and from a link in Chrome or Edge, where the browser's own device list is the \
pick (Web Serial); Safari, Firefox and a phone answer `Err(Unavailable)` with \
words that say to open the app in Chrome or Edge, or in Krate.\n\n\
To talk raw USB to a device the computer has no driver for -- a radio \
dongle (Crazyradio), an instrument with its own protocol, a board -- \
declare each model the app is for by its vendor and product ids in hex, \
`device.usb:1915:7777`, with a rationale, required (one entry a model; no \
wildcard). A device that shows up as a serial port is `device.serial`, not \
this. The app never lists devices: `krate::usb::pick(\"Choose the radio \
dongle\")?` (from a button) shows the person only connected devices of the \
named models and answers the one they choose, `None` when they cancel; that \
pick is the grant until the `Device` is dropped or the app ends. Then \
`device.claim(0)?` (one interface a pick), `device.bulk_out(0x01, &bytes, \
1_000)?`, `device.bulk_in(0x81, 64, 1_000)?` (empty when the wait ran out; \
rounded up to whole packets), `interrupt_in`/`interrupt_out` the same way, \
and `device.control_out(krate::usb::vendor_request(req, value, 0), &data, \
1_000)?` / `control_in(setup, len, wait)`. Control requests go to the claimed \
interface or one of its endpoints (the low byte of `index` names it), or, \
class and vendor requests, to the whole device: many vendor devices are set \
up that way (a Crazyradio's channel is \
`device.control_out(krate::usb::vendor_device_request(0x01, channel, 0), &[], \
1_000)?`; `class_device_request` likewise), still after `claim`. Of the \
standard requests only GET_STATUS and GET_DESCRIPTOR are sent. At most 65536 bytes a transfer, 4096 a control transfer, \
waits of 1 to 60000 ms; keep waits short in a windowed app and poll from \
the event loop. Keyboards, mice and other HID, storage, audio, video and \
hubs answer `Err(NotForApps)` even when named. `Err(NotAllowed)` names the \
capability; `Err(Busy)` is another program or a driver holding it; \
`Err(Disconnected)`: offer to pick again. Show `krate::usb::words(&err)`. On \
a computer (macOS, Windows, Linux; Linux needs a udev rule, which the words \
give, and Windows the WinUSB driver), and from a link in Chrome or Edge \
(WebUSB): the browser's own device list shows only the models the manifest \
names, and its pick is the person's. That is also how a tab prints raw ZPL or \
ESC/POS: name the label printer's ids and `bulk_out` to it. Safari, Firefox \
and a phone answer `Err(Unavailable)` in words.\n\n\
## Filling the window, whatever size it is\n\n\
A person resizes windows, and every screen is a different shape. An app \
that draws from constants gets scaled up by the host to fit -- blurry \
text, and in a game the world pushed off the edge. This was reported by \
a real person on Windows: the character and the ground were off the \
screen, and changing the window size did not help.\n\n\
Two honest choices, and check-app enforces one of them:\n\n\
1. **Lay out from the window** -- call `canvas2d::canvas_size(canvas)` at \
   the top of every frame and compute positions from the answer. Best for \
   anything list-shaped or text-heavy, where extra room should be used. \
   Redraw on `Event::Resized`.\n\
2. **Fix your coordinate system** -- call \
   `canvas2d::set_design_size(canvas, Size { width: W, height: H })` once \
   after `bind`, then keep drawing in those numbers forever. The host \
   scales them uniformly to any window and centres what is left over, so \
   proportions are never distorted, and pointer events arrive in the same \
   coordinates. Best for games and anything whose layout IS its design.\n\n\
Doing neither is the single commonest way a generated app fails the \
person using it.\n\n\
**Pick 1 unless the layout is genuinely a fixed picture.** A design size is \
right for a game board, a clock face, a diagram -- things where the \
arrangement is the point and extra room should stay empty. It is the wrong \
choice for a dashboard, a feed, a list, a settings pane, or anything with \
cards and rows: those should USE a bigger window, and under a design size \
they instead sit letterboxed with dead bands around them while the text \
scales up soft. When in doubt, lay out from `canvas_size`. It is the \
recoverable mistake; a design size baked into 2000 lines of drawing is not. \
check-app measures it (and runs every app on each screen, below): an app \
made once runs on a phone, a tablet and a desktop, and a fixed layout \
fails a screen it must shrink below 75% of \
its size to fit (too small to read: a 1180x760 layout on a phone shrinks \
to 51%) or fills less than 60% of (a 320x470 card on a desktop fills \
43%). A wide layout is measured with the phone held sideways.\n\n\
**A design size does not excuse you from handling the wheel.** This is the \
trap it sets, and a real generated weather dashboard fell into it: because \
the design box never overflows itself, it looks like there is nothing to \
scroll, so `Event::Wheel` gets left out entirely. But the person is looking \
at a window, not at your box -- they see cards running to the bottom edge, \
they scroll, and nothing moves. Handle `Event::Wheel` in any app with a \
list, a feed, rows, or cards, whichever layout choice you made.\n\n\
## One app on a phone, a tablet and a desktop\n\n\
The same app opens on a phone held upright (390 points wide), a phone \
turned sideways (390 tall), a tablet and a desktop window, and check-app \
runs it on each one: text cut off at the side of a screen, a card or panel \
cut off there, or text smaller than 9 points as it lands on the screen \
fails the app, naming the screen and the thing. A desktop layout squeezed \
into a phone -- a 260-point sidebar beside a row of four cards -- is the \
commonest way to fail it. Lay out with `krate::layout`, from the screen in \
front of you, never from one device's numbers:\n\n\
```rust\n\
use krate::layout::{Rect, Screen};\n\
let screen = Screen::of(win);          // again on every Event::Resized\n\
let mut area = screen.safe_area();     // clear of the notch, home bar, close button\n\
let header = area.take_top(if screen.short() { 44.0 } else { 64.0 });\n\
let nav = screen.nav(area, 240.0);     // sidebar when wide, bottom tabs on a phone\n\
let cards = nav.content.pad(16.0).grid(items.len(), 160.0, 200.0, 12.0);\n\
```\n\n\
- `screen.compact()`: a phone held upright -- one column. Side-by-side \
  panels stack; a sidebar becomes tabs (`nav`); a row of cards wraps \
  (`grid`) or becomes a list.\n\
- `screen.short()`: a phone turned sideways -- keep headers short, put \
  controls beside the content rather than above it.\n\
- `screen.touch`: a finger -- every control at least `screen.tap()` (44) \
  points both ways, nothing that needs hover or a right click.\n\
- `screen.safe_area()`: keep text and controls inside it; a background \
  fills `screen.area()`. On a phone Krate's close button sits at the top \
  right inside the covered top edge, and while the on-screen keyboard is \
  up its height is part of the covered bottom edge: the app gets a \
  `Resized` when the keyboard comes or goes, asks `Screen::of` again, and \
  keeps the field being typed into (and its Save button) above \
  `safe_area().bottom()` -- scroll the form up, or move the field.\n\
- Text: `screen.body()` (17 on a phone, 15 elsewhere) for what is read, 13 \
  the least for anything a person must read.\n\
- A `Rect` is plain numbers: keep the rects you drew buttons in and hit-test \
  taps with `rect.contains(x, y)`, so the layout and the taps never drift.\n\n\
Dark mode and large text are the person's, and check-app runs every app \
once more on a phone in dark mode at the largest text size: a screen that \
stays bright white there, or text that does not grow, fails it. Draw from \
`screen.look` (or `krate::layout::Look::now()`) every frame:\n\n\
```rust\n\
let look = screen.look;                 // dark mode, contrast, text size\n\
let colors = look.palette();            // background, surface, ink, muted, line, accent\n\
canvas2d::clear(canvas, colors.background)?;\n\
canvas2d::draw_text_styled(canvas, \"Today\", at, look.text(28.0), colors.ink, bold)?;\n\
```\n\n\
Size every font with `look.text(points)` (`screen.body()` already does), \
then lay out from the sizes text really takes -- measure it -- so larger \
text wraps or the row grows instead of being cut. Pick your own colours \
if you like, but pick a dark set for `look.dark`; a brand colour can stay \
the same in both.\n\n\
A person who cannot see the screen uses VoiceOver or TalkBack, and a \
canvas is one silent picture to it: describe each frame as you draw it, \
with the rects you drew in. `let mut said = krate::layout::Said::new();` \
then `said.heading(r, \"Inbox\")`, `said.button(r, \"New message\")`, \
`said.text(r, &line)`, `said.toggle(r, \"Sound\", on)`, `said.image(r, \"A \
red bicycle\")`, and `said.send(win)` after `present`. A double-tap on an \
element reaches you as an ordinary tap at its centre, so your controls \
work unchanged. A slider or a scrubber you draw: describe it with \
`said.adjustable(rect, \"Volume\", \"60%\")` -- on a phone a finger that \
moves is a scroll, except on something described as adjustable, where it \
drags it. check-app fails a canvas app that draws text and \
describes none of it. Widget apps need nothing: Krate describes widgets.\n\n\
A game drawn at one fixed size (a design size) is the exception: it is \
scaled to fit and judged on the phone the way Krate turns it -- landscape \
for a wide design -- so draw its text big enough to survive the shrink, \
and give it touch controls (`krate::ui::touch`) as well as keys.\n\n\
## Pixel buffers composited over a scene need faded edges\n\n\
`draw-pixels` puts your buffer on screen as an exact rectangle. If the \
buffer's border pixels are not fully transparent, that rectangle's edge is \
visible as a hard seam over whatever is behind it -- light, glow, smoke \
and sky have no straight edges, so the box gives the trick away instantly. \
Fade alpha to zero across the last few rows and columns of the buffer \
(multiply by x/fade, (w-x)/fade, same for y) so the content dissolves \
before the rectangle ends. Any buffer that fills the whole canvas is \
exempt -- its edges are the window's.\n\n\
## An app about someone's data ships with the data, and says so\n\n\
When the request comes with a spreadsheet or a document, that file IS the \
request. Each sheet arrives converted to CSV beside the original: read the \
CSVs, never the binary. Embed the data (or the meaningful parts of it) as \
constants or seeded storage, so the app opens already showing THEIR numbers \
-- an empty first screen after they handed you their data reads as a bug. \
For data that keeps changing on disk, use the folder picker \
(pick-is-the-grant) instead of baking a path.\n\n\
And name the data plainly in every capability rationale: \"keep your \
budget entries on this computer\" beats \"local storage\". The consent \
wall is the one moment the person decides whether to trust the app; an \
app built around personal finances that asks vaguely loses exactly the \
person it was built for.\n\n\
## Draining input: the difference between smooth and laggy\n\n\
A touch panel reports a drag up to 120 times a second, and every report \
becomes an event. An app that handles ONE event per frame and then draws \
can never catch up while a finger keeps moving: the backlog grows for as \
long as the gesture lasts, and the screen falls seconds behind the thumb. \
This was measured on a real iPhone -- the first swipe felt fine and every \
later one felt broken. Always drain what is queued before drawing:\n\n\
```rust\n\
// Take everything already waiting, then draw once.\n\
loop {\n\
    match events::poll() {\n\
        Some(Event::Wheel(w)) => scroll += w.dy,\n\
        Some(Event::CloseRequested(_)) => return 0,\n\
        Some(_) => {}\n\
        None => break,\n\
    }\n\
}\n\
// Then block for the next one (None) or poll briefly while animating.\n\
match events::wait(if settled { None } else { Some(16) }) { /* ... */ }\n\
```\n\n\
`poll` returns immediately when nothing is queued, so this costs nothing \
when the app is idle and everything when a finger is moving.\n\n\
## Making a game: everything, in one place\n\n\
A game asks for the same six facts every time, and hunting them costs more \
than writing the game. Measured: three attempts at a side-scrolling shooter \
spent their entire budget grepping the WIT for key names, audio, and \
sprites, and one ended with the words \"Now I'll write the game\" as the \
clock ran out. So: all of it, here, copy-ready.\n\n\
**1. The loop.** Poll input at the top, move, draw, present, pace with the \
clock. Never `request-redraw` (see the redraw rule); never bound the loop.\n\n\
**2. Input.** `events::key_held(\"ArrowLeft\")` for held keys -- exact \
names below. `events::poll()` for one-shot events (fire on the press, not \
every frame it is held). Gamepad: `gamepad_held(\"south\")`, \
`gamepad_axis(\"left-x\")`, and `gamepad_connected()` before showing a \
controller prompt. Mouse, asked the same way (`krate::ui::pointer`): \
`position(win)` for where it is, `button_held(PointerButton::Secondary)` \
for any button, `take_motion(win)` for how far it moved since last frame. \
A first-person game calls `capture(win)` on a click: the pointer hides and \
`take_motion` keeps coming however far the mouse goes. Escape or switching \
apps always releases it -- check `captured(win)` each frame and show \
\"click to play\" when it reads false. On a phone, \
`krate::ui::touch::touches(win)` lists every finger (stable `id`, `x`, \
`y`): a left thumb that moves, a right thumb that aims, a tap that fires. \
A window wider than tall plays in landscape on a phone. A text field \
the app draws itself (a name box in a game, a canvas editor) calls \
`krate::ui::text_entry::start(win)` when it takes focus and `stop(win)` \
when it loses it: a phone shows its keyboard, and the typing arrives as \
the usual `TextInput` and key events. Every Krate host (Mac, Windows, \
Linux, a phone, a browser tab) sends a typed letter as BOTH a key event \
and a `TextInput`: take characters only from `TextInput`, and use key \
events for Backspace, Enter, Tab and the arrows. Taking letters from both \
types every letter twice (a generated co-op game's room code did). Apply \
the events in the order they come. Japanese, Chinese and Korean are typed \
as a word that changes until it is chosen: draw it, or the person types \
blind. While the field has the focus, call \
`krate::ui::composition::set_caret(win, x, y, w, h)` with the caret's place \
in the window (where a list of choices opens), and each time around the \
loop ask `composition::composing(win)`: `Some(word)` is `word.text` to draw \
underlined at the caret, with `word.start..word.end` (bytes) under a \
thicker line. It is not in the text yet; the chosen word comes as \
`TextInput`. `events::wait` returns `None` when the word changed, so draw \
again on `None`. On a click elsewhere in the text, and before `stop(win)`, \
insert what `composition::finish(win)` returns. Accents typed as two keys \
and the emoji picker work the same way, with nothing more to do. \
`apps/krate-composition-probe` is a whole small editor doing this. A \
`text-field` or `text-area` widget needs none of it. Keep \
such a field in a \
`krate::layout::Field`: `insert` the `TextInput` text, pass keys to \
`key_with(&k.key, k.modifiers.shift, k.modifiers.meta || \
k.modifiers.control)`, draw `selection()` behind the text. It selects with \
Shift and Cmd/Ctrl+A, copies and cuts with Cmd/Ctrl+C and X, and the \
person's own Cmd+V or Ctrl+V arrives as `TextInput`, all with no clipboard \
permission: never ask for `ui.clipboard:read` just to paste or \
`ui.clipboard:write` just to copy. A game takes touch itself: most \
people open a sent link on a phone, where there are no arrow keys, and a \
browser tab shows no pad. The simplest that always works: each frame, \
`if pointer::button_held(PointerButton::Primary) { pointer::position(win) }` \
is where the finger is (the mouse on a computer), in the game's own \
coordinates when it set a design size -- steer toward a point a little \
above it so the finger never hides the player, act while it is held \
(fire, thrust, jump), and let a press event (`Event::Pointer` with \
`pressed`) start again after game over. `apps/krate-nova` does exactly \
this beside its keys. (Krate's own phone app also lays a pad over a game \
that never reads the pointer or touch; do not rely on it.) On a phone the \
game should also tap back: \
`krate::ui::haptics::play(Feel::Light)` on a button press, `Selection` as \
a choice changes, `Success`/`Warning`/`Error` for outcomes, and \
`impact(strength)` (0 to 1) for a hit or a landing. No capability; a \
computer answers `available()` false and ignores the calls, so call them \
everywhere and never make a tap the only sign something happened. \
Tilt, shake and compass: `krate::ui::motion::read()` gives `gravity`, \
`acceleration` (g), `rotation` (degrees a second) and `heading` in the \
SCREEN's frame however the phone is turned -- x right, y down, z toward \
the person -- so steer with `gravity.x` in portrait and landscape alike; \
a phone lying flat reads gravity (0, 0, -1). It is none on a computer \
(`available()` false): keep keys or the pad as the way to play there. \
Where the phone is: declare `location.read` (required if the app IS \
about place), then call `krate::ui::location::current()` each time a fix \
is wanted -- the first call answers `Err(Finding)` while the phone looks \
and asks the person; keep calling (twice a second is plenty) and draw \
\"Finding where you are\" meanwhile. `Err(NotAllowed)` means they said no: \
say so plainly and keep the rest of the app working; `Err(Unavailable)` \
is location switched off, or a computer with no way to tell (Linux for \
now) -- a Mac and a Windows PC ask and answer as a phone does. A position carries `accuracy` in \
metres -- show it, never pretend a fix is exact. \
Bluetooth LE devices (a heart-rate strap, a sensor, a light): declare \
`bluetooth.connect`, then `krate::ui::bluetooth::choose(win, \"180D\", \
\"Pick your heart-rate monitor\")` from a button the person taps -- it \
shows Krate's own list of nearby devices offering that service and \
answers the one they pick (`None` if they cancel). The app never scans. \
Then `read`, `write` and `subscribe` by service and characteristic UUID, \
and drain `notifications(device)` each frame; on `Err(Disconnected)` or \
`connected()` false, offer to choose again. `Err(NotFound)` from choose \
means nothing nearby offers the service: say so. A Mac shows the same \
list; Windows and Linux answer `available()` false for now, so keep a way \
to type the reading in there. A Share button: \
`krate::ui::share::share(win, Some(text), Some(url), &[SharedFile { name, \
data }])` opens the system's share sheet (Messages, Mail, AirDrop, Notes) \
and answers `Ok(true)` when sent, `Ok(false)` when cancelled; no \
capability. It works on every computer too: a Mac opens its share \
picker, and Windows and Linux, which have none, save the files where the \
person picks and copy the text on their OK -- the same answers. Photos: `krate::ui::photos::pick(win, \
3)` opens the system's photo picker and returns the picks as chosen \
files (read them with `krate::fs::read_chosen(&f.token)`); empty \
means cancelled, no capability. To add a picture: declare `photos.add` \
and call `photos::save(win, &png_or_jpeg_bytes)`. On a computer pick \
opens the file dialog for pictures, and save adds to Photos on a Mac and \
to the Pictures folder on Windows and Linux. A reminder that comes with the app \
closed (a timer, a habit, a meeting): with `ui.notify`, \
`krate::ui::reminders::schedule(\"tea\", \"Tea is ready\", \"Four minutes \
are up.\", 240, false)` -- the same id replaces it, `true` repeats it \
daily at that time, `cancel(id)` takes it back, `pending()` lists this \
app's own; tapping it opens the app. A Mac and Windows deliver them \
too (Windows sets a daily one a year ahead: schedule it again each time \
the app opens); Linux answers `Err(Unavailable)`: keep an in-app timer \
there. Signing the \
person in to a service (GitHub, Google, your own backend): never draw a \
password field. `let (verifier, challenge) = krate::ui::sign_in::pkce();` \
then `sign_in::start(win, &authorize_url, \"krate-signin\")` with the service's \
https authorize address carrying `client_id`, \
`redirect_uri=krate-signin://<your app id>/signed-in` (register that \
address with the service: it is the one that returns on every phone), \
a random `state`, `code_challenge` and `code_challenge_method=S256`. It opens \
the system's sign-in sheet and answers the address the service sent the \
person back to: check its `state`, read its `code`, then POST the code and \
`code_verifier` to the token address with `net.connect` to that host, and \
keep the token in `store.secret`. `Err(Cancelled)` means they closed the \
sheet: offer the button again. A computer other than a Mac answers \
`Err(Unavailable)` for now. A web page inside the app (a help page, a \
checkout, a document): declare `net.connect:<host>:443` for each host it \
shows, then `let page = krate::ui::web_page::open(win, \"https://docs.example.com/help\", \
x, y, w, h)?` in a box of your layout, `place(page, ...)` when the layout \
changes, `state(page)` for its title, `loading` and `problem`, `back`, \
`go` and `close`. It goes only to the granted hosts (a link elsewhere is \
refused and said in `problem`), keeps nothing between openings and \
cannot reach the app. Something private (a vault, a diary, a \
banking screen): show it only after `krate::ui::unlock::check(\"Unlock your \
vault\")` answers `UnlockAnswer::Yes` -- Face ID or the passcode on an \
iPhone, Touch ID or the password on a Mac, Windows Hello on a PC, in \
the system's own sheet. \
`No` keeps it locked; `Unavailable(why)` means this device cannot check: \
say so rather than opening it. Keep what it guards in `store.secret`, and \
lock again when the app goes to the background. No capability. A picture that does not change \
between frames (a screenshot, an avatar, a sprite sheet) is kept once \
with `krate::gfx::canvas_images::keep(canvas, w, h, &rgba)` and drawn \
by handle with `draw`/`draw_round` each frame: `draw_pixels` sends \
every byte every frame, which makes a scrolling list of pictures lag \
on a phone. A video (a tutorial clip, a trailer, a recorded \
workout): put the .mp4 in the app's `assets/` directory, then \
`let v = krate::gfx::video::open(\"clips/intro.mp4\")?` -- or a file \
in a folder the person picked (`\"picked/<token>/talk.mp4\"`), a file \
in the app's own folder it may read, or an \
`https://` address with `net.connect` to its host -- and each frame \
`video::draw(canvas, v, rect)`; the platform decodes it and plays its \
sound, so never decode frames yourself. Build the controls as ordinary \
buttons calling `play`, `pause`, `seek(v, ms)`, `set_looping`, \
`set_muted`, `set_volume(v, 0.0..=1.0)` (a volume slider; muting wins), \
`set_rate(v, 0.25..=4.0)` (a speed menu: 0.5, 1, 1.5, 2; the pitch is \
kept), `start_floating(v)` from a button to float it in a small window \
above every other (picture in picture; a phone answers \
`Err(Unsupported)`), `stop_floating(v)`, and `floating(v)` each frame -- \
it turns false when the person closes that window -- \
and read `state(v)` each frame for `position_millis`, \
`duration_millis`, `ready` (draw \"Loading\" until true), `ended` and \
the picture's `width`/`height` -- fit the rect to that shape. A \
non-empty `problem` says why it cannot play: show it. Every system \
plays H.264 video in .mp4/.mov/.m4v and mp3, m4a, wav, flac and ogg \
sound (a Mac, a phone and a browser tab also play HEVC and WebM); a \
sound file opens and plays through the same calls with no picture.\n\n\
Turned text -- a tab title up its spine, a chart's axis label: \
`krate::gfx::canvas_text::draw_turned(canvas, text, at, size, ink, style, 1)` \
turns it a quarter clockwise (3: anticlockwise), as sharp as level text; \
`at` is the top-left of the turned box (the measured box, width and \
height swapped).\n\n\
Spelling for a text editor of the app's own: \
`krate::ui::spelling::check(text)` lists the words the computer's spell \
checker does not know (`start`, `len` in UTF-8 bytes) -- underline them -- \
`suggest(word)` gives corrections best first and `learn(word)` is \
\"Add to dictionary\". `available()` is false in a browser tab or on a \
phone: then mark nothing. Check the lines on screen, not the whole file.\n\n\
Menus (a notes app, an editor, any app a person expects File and Edit \
in): `krate::ui::menus::set_bar(win, &items)` with a flat list of \
`menus::Item { id, parent, kind, label, enabled, checked, shortcut, role }` \
-- top-level `ItemKind::Submenu` items are the menus (File, Edit, View), \
each item names its menu in `parent` (0 for the top level), a submenu \
comes before its items, ids are unique and not 0 (separators and \
standard items may use 0). Kinds: `Normal`, `Check` (a tick that flips \
as it is chosen), `Radio` (next-door radio items are one group, one \
marked), `Separator`, `Submenu`. `shortcut` is `\"CmdOrCtrl+S\"`, \
`\"CmdOrCtrl+Shift+Z\"`, `\"F5\"` (CmdOrCtrl is Command on a Mac, \
Ctrl elsewhere; a letter needs CmdOrCtrl, Ctrl or Alt): it is shown and \
pressing it chooses the item -- the app does not also get the key. \
`role: Role::Copy` (and `Undo`, `Redo`, `Cut`, `Paste`, `SelectAll`, \
`Quit`, `About`, `Hide`, `Minimize`, `CloseWindow`) with an empty label is \
the system's own item: in a text field it edits the field; in an editor \
the app draws, Copy arrives as the Cmd/Ctrl+C key it already handles. \
Quit ends the app at once, so save as you go. A choice arrives as \
`Event::Action(id)` in the ordinary event loop. `menus::checked(id)` is \
a check or radio item's mark now; `set_checked`/`set_enabled` change one \
item without setting the bar again. On a Mac the bar is the top menu bar \
with the App menu (About, Hide, Quit with the app's name), an Edit menu \
unless you give one, and the Window menu kept; on Windows it sits in the \
window. `set_context(win, &items)` is the right-click menu (Control-click \
on a Mac) at the pointer -- `pointer::position(win)` says where it was \
opened, so \"Delete this note\" knows which note; `popup(win, x, y, &items)` \
opens a menu yourself under a \"...\" button. Linux, a browser tab and a \
phone draw no bar yet and answer `Err(Unsupported)` -- keep every command \
reachable from the app's own buttons too; on Linux the shortcuts still \
work. No capability.\n\n\
A tray icon (a timer, a sync, a clipboard tool that lives in the menu \
bar): declare `ui.tray`, then `let t = krate::ui::tray::show(&tray::Icon \
{ width: 36, height: 36, rgba, template: true }, \"Timer\")?` -- draw a \
black shape on clear for `template` and a Mac tints it for light and \
dark bars -- `tray::set_menu(t, &items)` with the same `menus::Item`s \
(always give it a `Role::Quit` item), `set_title(t, \"12:40\")` for text \
beside it on a Mac, `on_click(t, left_id, right_id)` for clicks as \
`Event::Action`, `set_icon`, `set_tooltip`, `remove`. While an icon shows, \
the app may keep running with its windows closed: on `CloseRequested`, \
`window::close` it and keep looping on `events::wait`; open a window again \
from a \"Show Window\" item. That is the only time an app runs with no \
window -- removing the last icon with no window open ends the app, and a \
check run (headless, nobody to see the icon) ends when its last window \
closes. `tray::available()` is false on a phone and in a browser tab: \
there, keep the window. On Linux the icon needs a StatusNotifier host \
(KDE, XFCE, Cinnamon; GNOME with its AppIndicator extension), otherwise \
`show` says why.\n\n\
An existing web app (a built Vite, React or plain HTML folder): the \
person does not need to rewrite it -- `krate port dist/ --web --name \
\"Notes\" --to notes.krate [--allow api.example.com]` wraps the BUILT \
folder as a signed .krate, its localStorage kept in the app's Krate store. \
To make one yourself, put the files under `assets/web/` and call \
`krate::ui::app_view::open(win, \"web\", \"index.html\", &preload)` \
-- it fills the window and follows its size; `preload` is JSON the page \
reads as `window.krate.preload` (a `localStorage` object in it becomes \
the page's localStorage, each change posted back as \
`{\"krate\":\"ls\",\"op\":\"set\",...}`). The page calls \
`window.krate.post(text)`; the app gets `Event::Action(view)` and reads \
`app_view::receive(view)`; `app_view::post(view, text)` reaches the \
page's `krate.onmessage`. The page's own fetches and websockets reach \
only hosts declared with `net.connect`; everything else (files, the \
store, the camera) it asks the app for over the channel. Mac and Windows \
now; Linux, a phone and a browser tab answer `Err(Unsupported)`.\n\n\
A PDF (a manual, an invoice, a vault's attachment): read its bytes the \
ordinary way, then `let d = krate::gfx::pdf::open(&bytes)?`, \
`page_count(d)`, `page_size(d, i)` in points, and \
`render(d, i, scale)` gives `{ width, height, rgba }` to keep with \
`canvas_images::keep` and draw each frame -- render a page once, not every \
frame, and only the pages on screen. `page_text(d, i)` gives its words \
with boxes in points (top-left), for selecting, copying and searching. A \
browser tab answers \
`Unsupported`: say so.\n\n\
**3. Sprites.** Two ways, both real: `draw_pixels` blits a straight RGBA \
buffer at a rect (fastest for tiles and unrotated sprites), and \
`draw_sprite(canvas, center, dst, angle, w, h, rgba)` rotates one. For a \
tile-based level, build ONE atlas buffer at startup and blit windows out of \
it -- never rebuild pixel data per frame.\n\n\
**4. Sound, the whole recipe.** No file, no asset, no decoder needed: \
generate the samples. Open one stream at startup, load each effect once, \
play handles as things happen.\n\n\
\u{20}\u{20}\u{20}\u{20}// once, at startup\n\
\u{20}\u{20}\u{20}\u{20}let stream = audio::playback::open(audio::types::StreamConfig {\n\
\u{20}\u{20}\u{20}\u{20}    sample_rate: 22050, channels: 1,\n\
\u{20}\u{20}\u{20}\u{20}    format: audio::types::SampleFormat::PcmS16,\n\
\u{20}\u{20}\u{20}\u{20}    buffer_frames: 1024,\n\
\u{20}\u{20}\u{20}\u{20}})?;\n\
\u{20}\u{20}\u{20}\u{20}audio::playback::start(stream)?;\n\
\u{20}\u{20}\u{20}\u{20}// a square-wave blip: NES sound in twelve lines\n\
\u{20}\u{20}\u{20}\u{20}fn blip(hz: f32, ms: u32, duty: f32) -> Vec<u8> {\n\
\u{20}\u{20}\u{20}\u{20}    let n = (22050 * ms / 1000) as usize;\n\
\u{20}\u{20}\u{20}\u{20}    let mut out = Vec::with_capacity(n * 2);\n\
\u{20}\u{20}\u{20}\u{20}    for i in 0..n {\n\
\u{20}\u{20}\u{20}\u{20}        let phase = (i as f32 * hz / 22050.0) % 1.0;\n\
\u{20}\u{20}\u{20}\u{20}        // fade out so it clicks like a chip, not a pop\n\
\u{20}\u{20}\u{20}\u{20}        let env = 1.0 - (i as f32 / n as f32);\n\
\u{20}\u{20}\u{20}\u{20}        let v = if phase < duty { 0.35 } else { -0.35 } * env;\n\
\u{20}\u{20}\u{20}\u{20}        let s = (v * 32767.0) as i16;\n\
\u{20}\u{20}\u{20}\u{20}        out.extend_from_slice(&s.to_le_bytes());\n\
\u{20}\u{20}\u{20}\u{20}    }\n\
\u{20}\u{20}\u{20}\u{20}    out\n\
\u{20}\u{20}\u{20}\u{20}}\n\
\u{20}\u{20}\u{20}\u{20}let shot = audio::playback::load_sound(stream, &blip(880.0, 60, 0.5))?;\n\
\u{20}\u{20}\u{20}\u{20}// in the frame the shot happens:\n\
\u{20}\u{20}\u{20}\u{20}let _ = audio::playback::play_sound(stream, shot, 0.8);\n\n\
Music is the same trick with a note table: keep an index, advance it on a \
clock, play the next note's blip. Streaming your own mix (an emulator, a \
synth) with `write`? Keep it on time: `audio::playback_queue::queued(stream)` \
says how many frames are still waiting -- write only while it is under a \
tenth of a second, or every sound is heard late. Declare `audio.playback` in the manifest \
with a rationale in plain words (\"make the game's sounds\"). One stream \
for the whole app -- opening one costs ~2ms, which a game cannot spend \
mid-frame.\n\n\
**5. Pixel art, generated.** Do not ask for image files. Write small \
functions that fill RGBA buffers from a palette and a compact pattern (a \
`&[&str]` of rows, one character per pixel, is enough) -- that is how a \
16x16 soldier, a tile, and an explosion all get made with no assets. Scale \
by blitting at a bigger rect.\n\n\
**6. Scope.** Ship the vertical slice that actually plays: one level end to \
end, the movement, the shooting, one boss, lives and a game-over screen. A \
half-finished five-level game is worth less than one complete stage, and \
the person can always ask for more.\n\n\
## The key names, exactly\n\n\
`events::key-held(name)` and `key-event` use these strings, and nothing \
else. Getting this wrong is silent -- the app builds, runs, and simply \
never moves -- so they are listed here in full rather than guessed at:\n\n\
- **Arrows**: `ArrowLeft`, `ArrowRight`, `ArrowUp`, `ArrowDown`\n\
- **Letters and digits**: the character itself, lowercase: `\"a\"`, \
`\"w\"`, `\"z\"`, `\"1\"`. Not `KeyA`, not `\"A\"`.\n\
- **Named keys**: `Space`, `Enter`, `Tab`, `Backspace`, `Escape`, \
`Home`, `End`, `PageUp`, `PageDown`, `Delete`\n\
- **Modifiers**: `Shift`, `Control`, `Alt`, `Meta` (Command on a Mac) \
-- hold-to-walk, hold-to-crouch. They also arrive on every event as \
`modifiers`.\n\
- **Function keys**: `F1` to `F12`.\n\n\
A run-and-gun game therefore reads: \
`key_held(\"ArrowLeft\")`, `key_held(\"Space\")` to jump, \
`key_held(\"z\")` to shoot, and the finger as above for a phone. \
`apps/krate-nova` and `apps/krate-bounce` are shipped examples of the \
keys; Nova takes the finger too.\n\n\
## The clock is real: dates, daily resets, elapsed time\n\n\
`time.clock` gives wall-clock time (milliseconds since the Unix epoch) and \
it IS granted -- do not talk yourself out of it. \"Show today's date\", \
\"reset the ticks each morning\", \"how long since X\" are all one pattern: \
take the person's LOCAL day number `krate::locale::today()` (needs \
`time.clock` and `locale.info`), store it with the data (`store.kv`), and \
on load compare -- a new day means reset before drawing. Consecutive days \
are one apart, so a streak is a run of numbers. \
`krate::locale::local_now()` returns `LocalTime { year: i32, month: u8, \
day: u8, hour: u8, minute: u8, second: u8, weekday: u8 (1 = Monday), \
offset_minutes: i32, day_number: i64 }`; \
`local_time(ms)` and `day_number(ms)` do the same for a stored time, and \
`date_of_day(n)` turns a day number back into (year, month, day). Never \
divide epoch milliseconds by 86_400_000 for a day a person sees: that is \
the UTC day, and it rolls over in the middle of the evening in America \
and the morning in Asia (K-1300). \
No timers, no midnight callback, no background work: the reset happens \
whenever the app next opens, which is exactly what a person expects. (A \
generated app once argued this was impossible mid-build, then used the \
clock correctly anyway; the doubt cost twenty minutes. It is possible. \
K-198.)\n\n\
## Motion that reads as polish\n\n\
The SDK ships `krate::motion` (no_std, no capability): `ease_out`, \
`ease_in_out`, `smoothstep`, and a critically-damped `Spring`. Measure dt \
from `time.clock` each frame, tick, draw, and schedule the next frame \
(see the redraw rule below):\n\n\
```rust\n\
use krate::motion::Spring;\n\
let mut x = Spring::rest_at(0.0, 20.0);   // stiffness 10 calm, 30 snappy\n\
// each frame:\n\
x.tick(target, dt);\n\
draw_at(x.value);\n\
if !x.settled(target) { /* request another frame */ }\n\
```\n\n\
The full modern vocabulary, all in `krate::motion`, all free of host calls:\n\n\
- **Bounce**: `BouncySpring::rest_at(v, 30.0, 0.4)` overshoots and rings \
down -- the signature modern arrival. Use it for panels sliding in, a \
selected card popping to size, a value snapping to a detent. `bounce` 0.3 \
is a subtle wink, 0.5 clearly bounces, 0.7 is playful. Springs for input, \
bouncy springs for arrivals people should FEEL.\n\
- **Overshoot ease**: `ease_out_back(t)` for fixed-duration arrivals -- a \
menu that lands with a wink in 220ms. It peaks ~10% past the target, so \
give it room.\n\
- **Staggered reveals**: when a list first appears, each row fades and \
rises a beat after the one before:\n\n\
\u{20}\u{20}\u{20}\u{20}let t = motion::stagger(elapsed_ms, i, 40, 220);\n\
\u{20}\u{20}\u{20}\u{20}let a = motion::ease_out(t);\n\
\u{20}\u{20}\u{20}\u{20}// draw the row at (y + (1.0-a) * 14.0) with ink mixed toward\n\
\u{20}\u{20}\u{20}\u{20}// the background by (1.0-a): motion::mix(bg, ink, a)\n\n\
- **Ambient glow / breathing**: `pulse(now_ms, 2400)` is a 0..1 sine; feed \
it through `mix` for a badge that breathes or an accent that glows. This \
is the ONE motion allowed to loop forever.\n\
- **Flowing gradients**: the canvas has real gradient primitives -- \
`linear-gradient-stops` (any number of stops, any angle) and \
`radial-gradient`. A modern flowing backdrop is those stops with their \
colors moving: each frame, shift every stop's color with \
`motion::mix(c1, c2, motion::pulse(now_ms + phase_per_stop, 6000))` and \
redraw. Slow (5-8s periods), low-contrast color pairs, and it reads as \
alive rather than busy.\n\
- **Press feedback**: on pointer-down over a control, draw it 3-4% \
smaller (inset its rect) for as long as it is held; release springs it \
back. 60ms of feel that separates an app from a screenshot.\n\
- **Soft-blob backdrops** -- for a PIECE, never a tool. This is the look of \
every friendly modern hero screen, which is exactly why it makes a utility \
look generated. Behind a game or a visualiser it is right; behind a list of \
someone's data it is decoration in front of the thing they came to read: \
layer 3-5 big `radial-gradient` discs over a light base, each with a \
saturated `inner` and an `outer` whose ALPHA IS ZERO -- the falloff to \
transparent is what makes them read as soft light instead of circles. \
Overlap them generously, keep radii huge (half the window and up), and \
drift their centers slowly with `pulse` for a living background. \
Gradients are dithered by the runtime, so slow color ramps stay smooth, \
never banded.\n\n\
## The redraw rule: never `request-redraw` from a loop that already draws\n\n\
`window::request-redraw` posts an event that comes straight back to you. \
In a loop that draws every frame on its own schedule, that means the queue \
is never empty, every `events::wait` returns instantly, and the app pins a \
whole CPU core while looking idle -- fans up, battery down, and nothing on \
screen moves any faster. Measured: two shipped animation apps at ~100% of \
a core from exactly this.\n\n\
`request-redraw` exists to WAKE a loop that would otherwise sit blocked in \
`wait(None)` -- an event-driven app that just changed something and needs \
one more frame. A continuously animating loop is never idle, so it must \
never call it. Pace with the clock instead: keep a `next_frame` deadline, \
add 1_000_000_000/60 after each draw, and spend the remainder blocked in \
`events::wait(Some(remaining_ms))` draining input -- and the event that \
wait returns IS input: handle it like one from `poll`, never `let _ =` it. \
`apps/krate-glow` and \
`apps/krate-aurora` both show the exact loop.\n\n\
Rules that keep it tasteful: ease-out for anything arriving, springs for \
anything following input, bounce only where attention belongs (one bounce \
per screen, not one per widget), 150-300ms for interface moves, and \
nothing loops forever except ambient glow and flowing backdrops. Cards get \
`fill-round-rect` + `drop-shadow-round-rect` (shadow first, offset a few \
pixels down); progress is `stroke-arc` from -90 degrees; big numbers read \
best at weight 600-700 with slightly negative letter-spacing via \
`draw-text-styled`.\n";

/// Section 1: the SDK API surface, reusing the same generated reference the
/// authoring contract has always used.
///
/// `pub(crate)` because Krate Mode (`crate::krate_mode`) publishes the same
/// generated section into its paste-in prompt. One generator, two consumers, so
/// the published prompt cannot teach an API the pack has moved on from.
/// The design guidance, for the PUBLISHED prompt as well as the local pack.
///
/// `krate-mode` -- the prompt Studio and every outside AI actually reads --
/// shipped as a pure API reference: every function, and not one sentence
/// about what the app should look like. So an AI got "here are the calls"
/// and invented the rest, which is why generated apps arrived looking
/// interchangeable: a marketing headline, decorative cards, a soft gradient,
/// on whatever the app happened to be.
///
/// The guidance existed the whole time. It was in the local pack and never
/// in the published one.
pub fn design_guidance_section() -> &'static str {
    APP_DESIGN_SECTION
}

pub(crate) fn sdk_surface_section() -> String {
    let functions = sdk_reference::parse_sdk(sdk_reference::GUEST_SDK_SOURCE);
    let mut out = String::from("\n---\n\n# 1. The SDK: every `krate::*` function you can call\n\n");
    out.push_str(
        "This is the whole CLI-and-shared API surface, generated from the SDK source.\n\
         GUI apps also use the interfaces in section 4, reached through the generated\n\
         `bindings` module.\n\n",
    );
    // render_reference carries its own "if it is not here, do not invent it"
    // preamble and the widget-kind list, so it follows directly.
    out.push_str(&sdk_reference::render_reference(&functions));
    out.push_str(SHEETS_SECTION);
    out.push_str(MACHINES_SECTION);
    out
}

/// `krate::sheets` (IC-993), by hand: the generated reference reads only
/// `lib.rs`, and this module lives in its own directory behind a feature.
/// A test holds every name below to the module's source.
const SHEETS_SECTION: &str = "\n\
## Spreadsheets: `krate::sheets` (Excel, LibreOffice, CSV)\n\n\
An app reads the workbook a person opens and writes the one they save. Turn \
on the `sheets` feature of the `krate` dependency -- `features = [\"gui\", \
\"sheets\"]` (a CLI app: `features = [\"sheets\"]`). It runs inside the app, \
`no_std`, with no capability of its own: the bytes come from \
`ui.dialog:file-open` (or a drop) and go back through `ui.dialog:file-save`, \
the same in a browser tab as on a desktop.\n\n\
- `sheets::read(&bytes) -> Result<Workbook, SheetError>` -- an `.xlsx`/`.xlsm` \
(Excel's own, or one another program exported), an `.ods` (LibreOffice) or a `.csv`, \
recognised from the bytes. An old binary `.xls` is `Err(SheetError::OldExcel)`; \
show `e.message()`, which tells the person to save it as `.xlsx`.\n\
- `Workbook { sheets: Vec<Sheet> }`, `book.sheet(\"Orders\")` (ignores case).\n\
- `Sheet { name: String, rows: Vec<Vec<Cell>> }`: `sheet.get(row, col) -> &Cell` \
(from 0; `Cell::Empty` past the end -- never index `rows[r][c]`), \
`sheet.height()`, `sheet.width()`, `sheet.set(row, col, cell)`, \
`sheet.push_row(vec![..])`, `Sheet::new(\"name\")`, \
`Sheet::column_name(27)` -> `\"AB\"`.\n\
- `Cell::{Empty, Text(String), Number(f64), Bool(bool), Date(DateTime), \
Error(String)}`. A formula comes through as the value it last calculated; \
dates are recognised from the cell's format. `cell.to_text()` is what the \
cell shows (`0.1 + 0.2` shows `0.3`, dates `2024-03-15`), `cell.as_number()` \
reads a number or numeric text, `cell.as_str()`, `cell.is_empty()`. Build \
cells with `Cell::from(\"text\")`, `Cell::from(12.5)`, `Cell::from(3)`, \
`Cell::from(true)`.\n\
- `DateTime { year, month, day, hour, minute, second }`: `DateTime::date(2024, \
3, 15).at(9, 30, 0)`, `.to_text()`, `.to_iso()`, `DateTime::parse_iso(s)`, \
`.day_number()` (the same count as `krate::locale::today()`, so \"overdue\" is \
`d.day_number() < krate::locale::today()`), `DateTime::from_serial(45366.0)` / \
`.to_serial()` for Excel's date numbers.\n\
- `sheets::write_xlsx(&workbook) -> Vec<u8>` -- a standard `.xlsx` workbook, \
every type kept, dates as dates, sheet names made acceptable to Excel. \
`sheets::write_csv(&sheet) -> String` and `sheets::read_csv(&text) -> Sheet` \
(cells from CSV are text; `as_number()` reads them).\n\n\
Formatting, merged-cell layout, charts and the formulas themselves are not \
read or written; values are. A value hidden under a merged range is dropped, \
as the sheet shows it.\n\n\
Open a workbook, show it as a table, export a summary:\n\n\
```rust\n\
use alloc::vec;\n\
use krate::gfx::{canvas2d, types as gfx};\n\
use krate::sheets::{self, Cell, Sheet, Workbook};\n\
use krate::ui::dialog;\n\
\n\
// Open: the person's pick is the permission (`ui.dialog:file-open`).\n\
fn open_workbook(win: u64) -> Result<Option<Workbook>, &'static str> {\n\
\x20   let Ok(Some(chosen)) = dialog::open_file(win, \"Open a workbook\", \"xlsx,xlsm,ods,csv\") else {\n\
\x20       return Ok(None); // they cancelled\n\
\x20   };\n\
\x20   let bytes = krate::fs::read_chosen(&chosen.token).map_err(|_| \"That file could not be read.\")?;\n\
\x20   sheets::read(&bytes).map(Some).map_err(|e| e.message())\n\
}\n\
\n\
// Show: a grid of `to_text()`, a page at a time.\n\
fn draw_table(canvas: u64, sheet: &Sheet, first_row: usize, ink: gfx::Color) {\n\
\x20   for r in first_row..sheet.height().min(first_row + 30) {\n\
\x20       let y = 28.0 + (r - first_row) as f32 * 22.0;\n\
\x20       for c in 0..sheet.width().min(8) {\n\
\x20           let text = sheet.get(r, c).to_text();\n\
\x20           let at = gfx::Point { x: 16.0 + c as f32 * 120.0, y };\n\
\x20           let _ = canvas2d::draw_text(canvas, &text, at, 14.0, ink);\n\
\x20       }\n\
\x20   }\n\
}\n\
\n\
// Export: a new sheet, saved where the person says (`ui.dialog:file-save`).\n\
fn export_totals(win: u64, sheet: &Sheet) {\n\
\x20   let mut out = Sheet::new(\"Totals\");\n\
\x20   out.push_row(vec![Cell::from(\"Item\"), Cell::from(\"Total\")]);\n\
\x20   for row in sheet.rows.iter().skip(1) {\n\
\x20       let name = row.first().map(Cell::to_text).unwrap_or_default();\n\
\x20       let total: f64 = row.iter().skip(1).filter_map(Cell::as_number).sum();\n\
\x20       out.push_row(vec![Cell::from(name), Cell::from(total)]);\n\
\x20   }\n\
\x20   let bytes = sheets::write_xlsx(&Workbook { sheets: vec![out] });\n\
\x20   if let Ok(Some(chosen)) = dialog::save_file(win, \"Save the totals\", \"totals.xlsx\", \"xlsx\") {\n\
\x20       let _ = krate::fs::write_chosen(&chosen.token, &bytes);\n\
\x20   }\n\
}\n\
```\n\n\
`apps/krate-sheets-probe` reads an Excel file and a LibreOffice file, \
writes both back, and checks every value. An app that turns a team's \
workbook into an app keeps the data in `store.sql` or `store.kv` after the \
first import, and offers Export so the spreadsheet is never a dead end.\n";

/// `krate::modbus` and `krate::mqtt` (IC-994), by hand for the same reason
/// as the spreadsheet section. A test holds every name below to the source.
const MACHINES_SECTION: &str = "\n\
## Machines: `krate::modbus` and `krate::mqtt` (PLCs, instruments, brokers)\n\n\
An app reads a machine's registers and publishes its readings. Turn on the \
feature of the `krate` dependency -- `features = [\"gui\", \"modbus\"]`, \
`\"mqtt\"`, or both (a CLI app leaves out `\"gui\"`). Neither has a \
capability of its own: Modbus RTU runs over the serial port the person \
picked (`device.serial`), Modbus TCP and MQTT over a TCP connection to the \
host the manifest declares (`net.connect:<host>:502`, \
`net.connect:<host>:1883`). Every call waits at most its timeout and fails \
with words (`e.message()`); nothing a device sends can crash the app.\n\n\
- `modbus::Client::rtu(port, unit)` -- `port` from `krate::serial::pick`, \
already `open`ed with the device's settings; `unit` 1 to 247 (0 sends a \
write to every device and waits for nothing). \
`modbus::Client::tcp(host, 502, unit) -> Result<Client, ModbusError>`.\n\
- `client.read_holding_registers(address, count)` and \
`read_input_registers(..) -> Result<Vec<u16>, ModbusError>` (1 to 125), \
`read_coils(..)` and `read_discrete_inputs(..) -> Vec<bool>` (1 to 2000), \
exactly as many as asked. `write_register(address, u16)`, \
`write_registers(address, &[u16])`, `write_coil(address, bool)`, \
`write_coils(address, &[bool])`. Addresses count from 0: the register a \
manual calls 40001 is holding register 0, 30001 input register 0. \
`set_timeout(ms)` (default 1000), `set_unit(unit)`.\n\
- `ModbusError::{TimedOut, Exception(Exception), BadCrc, BadReply(..), \
BadRequest(..), Link(..)}`; `Exception::IllegalDataAddress` is the device \
saying that register does not exist. A value in two registers: \
`modbus::f32_from(high, low)`, `u32_from`, `i32_from`, `f32_to(value)` \
(if it reads as nonsense, the device keeps the low word first: swap them).\n\
- `mqtt::Client::connect(host, 1883, &mqtt::Options::new(\"client-id\"))` -- \
`.login(user, password)`, `.keep_alive(secs)` (default 60), \
`.timeout(ms)` (default 5000). Clean sessions, MQTT 3.1.1.\n\
- `client.publish(topic, payload, QoS::AtLeastOnce)` waits for the \
broker's receipt (`QoS::AtMostOnce` does not); `publish_retained(..)` \
keeps it as the topic's last value. `subscribe(filter, qos)` (`+` one \
level, `#` everything below) returns the QoS granted; `unsubscribe(filter)`.\n\
- `client.poll() -> Result<Option<Message>, MqttError>` never waits: call it \
every turn of the event loop -- it also sends the keep-alive pings, so call \
it at least once a keep-alive period. `client.receive(wait_ms)` waits for \
one (a CLI app). `Message { topic, payload, qos, retained }`, \
`message.text()`. `client.disconnect()`.\n\
- `MqttError::{Refused(Refusal), TimedOut(..), SubscribeRefused, \
Protocol(..), BadTopic(..), BadOptions(..), TooLarge, Link(..)}`; \
`Refusal::BadLogin` is a wrong user name or password. After `Link` or \
`TimedOut` the connection is gone: connect again.\n\n\
Not there yet, so do not promise it: MQTT over TLS (port 8883) -- an app's \
sockets are plain TCP; MQTT 5; QoS 2; Modbus ASCII. Keep a broker password \
in `krate::secret` (`store.secret`), never in the source.\n\n\
Read a holding register over RTU:\n\n\
```rust\n\
use alloc::string::String;\n\
use krate::{modbus, serial};\n\
\n\
// `device.serial` in the manifest; the person picks the controller.\n\
fn connect_controller() -> Result<Option<modbus::Client>, String> {\n\
\x20   let picked = serial::pick(\"Choose the temperature controller\");\n\
\x20   let Some(port) = picked.map_err(|e| String::from(serial::words(&e)))? else {\n\
\x20       return Ok(None); // they cancelled\n\
\x20   };\n\
\x20   port.open(&serial::Settings::baud(9600))\n\
\x20       .map_err(|e| String::from(serial::words(&e)))?;\n\
\x20   Ok(Some(modbus::Client::rtu(port, 1))) // unit address 1\n\
}\n\
\n\
// Register 40001 (address 0) holds tenths of a degree.\n\
fn read_celsius(controller: &mut modbus::Client) -> Result<f32, String> {\n\
\x20   let regs = controller.read_holding_registers(0, 1).map_err(|e| e.message())?;\n\
\x20   Ok(f32::from(regs[0]) / 10.0)\n\
}\n\
```\n\n\
Publish a reading over MQTT and hear the set point:\n\n\
```rust\n\
use alloc::{format, string::String};\n\
use krate::mqtt::{self, QoS};\n\
\n\
// `net.connect:broker.lab.local:1883` and `store.secret` in the manifest.\n\
fn open_broker() -> Result<mqtt::Client, String> {\n\
\x20   let password = krate::secret::get_text(\"broker\").ok().flatten().unwrap_or_default();\n\
\x20   let options = mqtt::Options::new(\"oven-7\").login(\"lab\", &password);\n\
\x20   let mut broker =\n\
\x20       mqtt::Client::connect(\"broker.lab.local\", 1883, &options).map_err(|e| e.message())?;\n\
\x20   broker\n\
\x20       .subscribe(\"lab/oven-7/setpoint\", QoS::AtLeastOnce)\n\
\x20       .map_err(|e| e.message())?;\n\
\x20   Ok(broker)\n\
}\n\
\n\
fn publish_reading(broker: &mut mqtt::Client, celsius: f32) -> Result<(), String> {\n\
\x20   let text = format!(\"{celsius:.1}\");\n\
\x20   broker\n\
\x20       .publish(\"lab/oven-7/celsius\", text.as_bytes(), QoS::AtLeastOnce)\n\
\x20       .map_err(|e| e.message())\n\
}\n\
\n\
// Every turn of the event loop.\n\
fn hear_setpoint(broker: &mut mqtt::Client, setpoint: &mut f32) -> Result<(), String> {\n\
\x20   while let Some(message) = broker.poll().map_err(|e| e.message())? {\n\
\x20       if let Some(value) = message.text().and_then(|t| t.trim().parse().ok()) {\n\
\x20           *setpoint = value;\n\
\x20       }\n\
\x20   }\n\
\x20   Ok(())\n\
}\n\
```\n\n\
`apps/krate-machines-probe` runs both against a device and a broker \
simulated inside the app. Poll a machine on a timer, not in a tight loop \
(once a second is plenty for most sensors), and show the last good reading \
with its time when a read fails.\n";

/// Section 2: the capability catalog, from the runtime's own registry. Richer
/// than the bare name list the old contract used: it names each capability's
/// phase, whether it is granted to every app by default, and how a scoped one
/// is written.
/// The capability names a plan may promise, one line, comma separated.
///
/// The plan step used to invent `needs` in free text: it had never seen the
/// capability list, so it could promise an app that "reads your calendar"
/// or "runs in the background" and the build would then declare something
/// else or nothing at all. A plan that names what the app will actually
/// declare is a contract; one that paraphrases is a guess.
///
/// Names only, and default-granted ones excluded -- those are granted to
/// every app and must never be declared, so listing them would invite a
/// plan to promise something that is not a decision.
pub(crate) fn plan_capability_names() -> String {
    let mut names: Vec<String> = krate_manifest::supported_capability_specs()
        .iter()
        .filter(|spec| !spec.default_granted())
        .map(|spec| spec.display_pattern())
        .collect();
    names.sort();
    names.dedup();
    names.join(", ")
}

pub(crate) fn capability_catalog_section() -> String {
    let mut out = String::from("\n---\n\n# 2. Capabilities: what a manifest may declare\n\n");
    out.push_str(
        "Declare in `manifest.toml` only the capabilities the app actually uses. A\n\
         name outside this list is refused when the app is packed. The ones marked\n\
         *default* are granted to every app and must NOT be declared -- declaring one\n\
         is an error. Scoped names (`<path-glob>`, `<host>:<port>`) must be narrowed\n\
         to exactly what the app needs, e.g. `fs.read:notes/**`.\n\n\
         People open a shared app from a link in any browser, phones included.\n\
         *Opens from a link?* says which capabilities work there; the rest work in\n\
         Krate on Mac, Windows and Linux, and from a link the app opens and says so\n\
         when it reaches one. When a request does not need a computer-only\n\
         capability, do not use one: an app that fully opens from a link is the one\n\
         people can send. check-app ends with a note naming any it found.\n\n",
    );

    // Group by phase so a CLI author sees the phase-2 set first and a GUI author
    // sees the windowing set clearly separated.
    out.push_str("## Available to every app (CLI and GUI)\n\n");
    out.push_str("| capability | default-granted? | opens from a link? | notes |\n");
    out.push_str("|---|---|---|---|\n");
    for spec in krate_manifest::supported_capability_specs() {
        if !matches!(spec.phase(), krate_manifest::CapabilityPhase::Phase2) {
            continue;
        }
        out.push_str(&capability_row(spec));
    }

    out.push_str("\n## GUI apps only (a window, drawing, sound)\n\n");
    out.push_str("| capability | default-granted? | opens from a link? | notes |\n");
    out.push_str("|---|---|---|---|\n");
    for spec in krate_manifest::supported_capability_specs() {
        if !matches!(spec.phase(), krate_manifest::CapabilityPhase::Phase3) {
            continue;
        }
        out.push_str(&capability_row(spec));
    }

    out.push_str(
        "\nMark `required = true` on a capability the app cannot begin without -- the \
         verification run withholds it and the app must refuse to start (exit 5). A \
         saving app marks `fs.write` required. `ui.window:create` is declared \
         `required = true` by convention, but withholding a window just closes the \
         app, so it is not the withheld gate; a GUI app whose only non-default \
         capability is its window has nothing to withhold, which is fine. Do not mark \
         required a capability the `quick` verification path never reaches, or the app \
         fails its own wall test after building cleanly.\n\n\
         \"Cannot begin without\" means the app it CLAIMS to be, not just a window that \
         opens. A music player without `audio.playback` is not a music player -- it is \
         a silent picture of one -- so mark that capability required. Ask: if this one \
         capability were withheld, would the app still be the thing the request asked \
         for? If no, it is required. A drawing app's canvas, a music player's audio, a \
         recorder's microphone, **a webcam app's camera**: required. A capability the \
         app only uses for a nice-to-have corner is genuinely optional; the app's whole \
         reason for existing is not.\n\n\
         The person is asked about both kinds when the app first opens. An optional \
         one is marked optional and can be said no to: the app then opens without it \
         and the no is kept, so the app must still work, and the control that needs \
         it must say plainly what it cannot do instead of failing silently. A notes \
         app with a voice-memo button marks `audio.capture` optional; a recorder marks \
         it required. A required one said no to means the app does not open.\n",
    );
    out
}

fn capability_row(spec: &krate_manifest::CapabilitySpec) -> String {
    let default = if spec.default_granted() { "yes" } else { "no" };
    // From the Player's own list, so the pack cannot promise a phone what
    // the tab refuses (IC-974).
    // A concrete pattern (`ui.dialog:open-folder`) is judged with its
    // resource, as the consent card judges it; a placeholder pattern by its
    // module and action.
    let pattern = spec.display_pattern();
    let tab = match pattern.parse::<krate_manifest::Capability>() {
        Ok(cap) if !pattern.contains('<') => cap.works_in_a_tab(),
        _ => krate_manifest::works_in_a_tab(spec.module(), spec.action()),
    };
    // Serial and USB from a link need the browser's Web Serial and WebUSB,
    // which Chrome and Edge have (IC-992).
    let chromium = krate_manifest::tab_needs(spec.module(), spec.action()).is_some();
    let link = match (tab, pattern.as_str()) {
        // A folder picked in a tab is read, never written (IC-1010).
        (true, "ui.dialog:open-folder") => "yes, to read it",
        (true, _) if chromium => "in Chrome and Edge",
        (true, _) => "yes",
        (false, _) => "computer only",
    };
    let note = capability_note(&pattern);
    format!("| `{}` | {} | {} | {} |\n", pattern, default, link, note)
}

/// A one-line human note for a capability, keyed by its `module.action` name.
/// Kept short: the full story is in the SDK reference and the no_std section.
fn capability_note(pattern: &str) -> &'static str {
    // The RESOURCE decides the note where it changes the meaning.
    //
    // This was keyed on `spec.name()`, which is module.action with the
    // resource dropped -- so every variant of one capability got one note.
    // `ui.dialog:message` and `ui.dialog:confirm` were annotated "system
    // file dialogs (choose a file)": they are a message box and a yes/no
    // box, no file moves, which is exactly why they are default-granted.
    // An author reading that believed a default-granted capability lets
    // the app choose files, which would make the file-dialog wall look
    // hollow. And `gfx.gpu:compute` was annotated "GPU drawing (canvas2d
    // present today)" while the registry says it is not implemented -- the
    // pack vouching for a declarable capability with nothing behind it,
    // the K-175/K-393 class exactly.
    match pattern {
        "ui.dialog:message" => return "a message box (no file access; default-granted)",
        "ui.dialog:confirm" => return "a yes/no question box (no file access; default-granted)",
        "gfx.gpu:compute" => return "GPU compute -- NOT implemented yet; do not declare it",
        "gfx.gpu:basic" => return "GPU drawing (canvas2d present today)",
        _ => {}
    }
    // Everything else is a property of the family, whatever the resource.
    let family = pattern.split(':').next().unwrap_or(pattern);
    match family {
        "io.stdin" => "read stdin",
        "io.stdout" => "print to stdout",
        "io.stderr" => "print to stderr",
        "io.args" => "read command-line args",
        "io.log" => "structured logging",
        "fs.read" => "read files under a folder",
        "fs.write" => "write files under a folder",
        "fs.list" => "list a folder",
        "fs.remove" => "delete under a folder",
        "fs.mkdir" => "make folders",
        // The limits, with numbers (K-869). The pack listed set() with none,
        // and our own published editor stopped saving a 4.8 MiB document
        // without a word: set returns too-large past 1 MiB and the app
        // ignored it. A document belongs in a file; settings in the store.
        "store.kv" => "the app's own key-value store: keys up to 256 bytes, values up to 1 MiB, 16 MiB per app; set returns an error past these, so check it. Settings and lists go here; a document goes in a file",
        "store.sql" => "the app's own SQL database",
        // Not "OS keychain". The runtime's own module says it is not one:
        // secrets are encrypted at rest under a machine key, which protects
        // a copied disk or a synced folder and does not protect against
        // code already running as the same user (IC-038). This line teaches
        // every AI author what to tell a person, and the person then hears
        // a promise the runtime does not make.
        "store.secret" => "secrets encrypted at rest (passwords, tokens); not the OS keychain",
        "random.bytes" => "entropy (also what getrandom/rand need)",
        "net.connect" => "reach a host and port",
        "net.listen" => "let other devices on the network open the app on one port, 1024 or above (`net.listen:8080`); this computer alone needs only the declaration; the same yes lets the app show its network address and be found by name (`net::listen::Listener`: `open`, `accept`, `addresses`, `announce`)",
        "net.connection" => "an organisation's company connection by name: its API, with a credential Krate adds and the app never sees (section 2c, rule 8)",
        "time.clock" => "wall-clock time",
        "time.monotonic" => "a monotonic timer",
        "time.sleep" => "sleep",
        "locale.info" => "the user's locale",
        "locale.format" => "locale-aware number/date formatting",
        "ui.window" => "open a window (every GUI app declares this)",
        "ui.clipboard" => "read/write the clipboard",
        "ui.menu" => "a system menu",
        "ui.open-url" => "hand a link to the browser",
        "ui.notify" => "a desktop notification",
        "ui.tray" => "an icon in the menu bar or notification area (krate::ui::tray); the app may keep running there with no window",
        "ui.dropzone" => "accept dragged files",
        "ui.dialog" => "system file dialogs (open a file or folder, save a file); the person's pick is the grant",
        "gfx.gpu" => "GPU drawing (canvas2d present today)",
        "audio.playback" => "play sound",
        "audio.capture" => "record from the microphone",
        "store.shared" => "share a key-value bucket with everyone holding its invite code",
        "store.org" => "keep records for the whole team in its organisation's store, with no backend",
        "memory.budget" => "more memory than the default, in MiB (up to 3584); the person sees it at consent",
        "store.group" => "share a key-value store with the same publisher's other apps, in a named group its signed list admits",
        "camera.capture" => "see through the camera",
        "location.read" => "where the phone is; the person is asked on Krate's sheet and by the phone itself",
        "bluetooth.connect" => "Bluetooth devices the person picks in Krate's own list; only the picked one is reachable",
        "photos.add" => "add pictures to the person's photo library (add-only: the app never sees the library)",
        "process.run" => "run one program on the computer, named bare (`process.run:cargo`): found on PATH or ~/.cargo/bin; it can do what the person can",
        "process.terminal" => "the person's own shell in a terminal the app draws",
        "device.serial" => "a serial device the person picks from the computer's own list (an instrument, a sensor, a board); only the picked one is reachable",
        "device.printer" => "print documents and labels to a printer the person picks from the computer's own list, remembered for the app so later prints ask nothing",
        "device.usb" => "a USB device the person picks, of a model named by its vendor and product ids in hex (`device.usb:1915:7777`, one entry a model); raw bulk, interrupt and class or vendor control transfers, never keyboards, mice, storage, audio, video or hubs",
        _ => "",
    }
}

/// Section 2c: the app as a client of the person's own backend. Authored:
/// the individual calls are documented in the WIT sections, but the PATTERN
/// -- token in the secret store, Authorization header on every call, offline
/// degradation -- is a judgment agents were never taught, and the first
/// developer who asked ("does your tech support multiple-user accounts?")
/// already had a backend that made the question easy.
const BACKEND_CLIENT_SECTION: &str = "\n---\n\n\
# 2c. Talking to a backend the person already has\n\n\
Many requests are really \"a client for my existing service\": the person has \
an API with its own logins (their web app's backend, a home server, a SaaS \
they use), and wants a small desktop app that talks to it. Krate does not do \
user accounts itself -- the backend keeps owning identity -- but a Krate app \
makes a first-class client for one. The pattern:\n\n\
1. **Declare** `net.http` (to reach the API) and `store.secret` (to keep the \
sign-in token encrypted at rest). Nothing else; the person sees exactly those \
two lines and both are justified by the request.\n\n\
2. **Sign in the simple way**: a text field where the person pastes an API \
token or key, saved with `store::secret::set(\"api-token\", ...)`. On later \
launches, `secret::get` restores it silently. Do not build OAuth browser \
flows unless the request demands one -- most personal backends and home \
servers hand out tokens, and a paste box ships today.\n\n\
3. **Send it on every call**: build the `net` request with a header \
`{ name: \"authorization\", value: \"Bearer <token>\" }`. App-provided \
headers pass through; only transport headers (host, content-length) are \
host-controlled. POST/PUT/PATCH bodies are plain `list<u8>` -- serialize \
JSON with a no_std-friendly approach (build the string by hand for small \
payloads; that beats pulling a heavy crate through the import check).\n\n\
4. **Never block the UI on the network**: use the non-blocking form -- \
`http-client.begin(request)` then poll its `fetch-status` from the event \
loop (`pending` is a normal answer, not an error). A 401/403 response means \
the token expired: clear it and show the paste box again, with the app still \
usable for whatever it keeps locally.\n\n\
5. **Degrade offline**: cache what the person last saw in `store.kv` and \
render from the cache when requests fail, with a quiet \"offline -- showing \
last synced\" line. An app that opens to an error screen because the wifi \
dropped is worse than the web page it replaced.\n\n\
`apps/krate-fetch` shows the non-blocking request loop; add the header and \
the secret on top of its shape.\n\n\
6. **Live connections are the same grant.** For chat, live feeds, and \
multiplayer, `krate:net/ws` opens a WebSocket to any host the person \
granted -- `ws::open(\"wss://host/path\")` is checked against the same \
`net.connect` line a fetch is, so nothing new appears on the consent \
sheet. It never blocks: `open` returns a handle, and the event loop calls \
`ws::poll(handle)` each tick -- `pending` is the normal answer; `opened` \
arrives once; `message(text|binary)` are the server's messages in order; \
`closed`/`failed` retire the handle. `ws::send(handle, message)` queues \
and returns. Reconnect on `failed` with a short backoff, and keep \
rendering the last known state meanwhile, exactly like rule 5.\n\n\
6b. **A game for friends: Krate's game rooms.** A multiplayer game needs \
no server of its own. Declare `net.connect:hub.krate.tech:443` and open \
`wss://hub.krate.tech/play/<code>` -- the code is the room (4 to 32 \
lower-case letters and digits; prefix it with the game's name so two games \
never share one), and anyone holding it is in. The room only relays: \
every message one player sends reaches all the others, at most 8 KB each. \
It sends the joiner `{\"t\":\"role\",\"p\":N,\"peers\":K,\"present\":[...],\"seats\":S}` \
(your number, how many others, their numbers), and everyone \
`{\"t\":\"peer-joined\",\"p\":N}` and `{\"t\":\"peer-gone\",\"p\":N}`. Two \
seats by default; ask for up to four with `?seats=4` on the address. Each \
newcomer takes the lowest free number, so a dropped player who comes \
back gets their seat again; a full room answers 409 before the socket \
opens -- say \"that game is full\". Someone joining a friend's game adds \
`&join=1`: into a room nobody opened the hub sends \
`{\"t\":\"refused\",\"why\":\"no-house\"}` and closes (code 4404), so a \
mistyped code says \"no game with that code\" and lets them type it again \
instead of starting an empty game; the one who opens it, or comes back \
after a drop, leaves the flag off. The usual shape: the lowest number \
present runs the shared world (enemies, doors, the score) and sends a \
snapshot about ten times a second; everyone else sends their own \
position and what they asked to do. When that player leaves, the next \
lowest carries on from the last snapshot, so the game never stops. Show \
the code big in a lobby with a way to type one in, and keep playing alone \
working with no network at all. Chat is a text message like any other \
(`M <player> <words>`): keep only letters the font draws, cap it near 80 \
characters, allow a few lines in five seconds, and add a line when \
someone joins or leaves. Voice is binary messages in the same room: read \
`krate:audio/capture` at 16 kHz mono (declare `audio.capture`, \
`required = false`), send each 100 ms as 4-bit IMA-ADPCM (about 830 \
bytes, 8 KB a second), play it through the app's own mixer, and keep the \
game whole for someone who says no to the microphone. Hold a key to talk \
by default; open mic is a setting. `apps/krate-hush` is a four-player \
game built this way, voices and chat included.\n\n\
7. **A protocol of your own is still the same grant.** For a game server, \
QUIC, or any TCP or UDP protocol, `krate:net/sockets` connects \
(`tcp-connect`), sends datagrams (`udp-send`) and looks names up \
(`lookup`), each judged against `net.connect:<host>:<port>` before a \
socket exists. Nothing blocks: ask `tcp-status`, `tcp-read` and \
`udp-receive` from the loop. `std::net` cannot open sockets in an app; in \
Rust use the `net-krate` crate's `TcpStream`, `UdpSocket` and \
`lookup_host`, which have std's shape (and tokio and quinn adapters). A \
UDP socket hears only addresses it sent to.\n\n\
7b. **Serving the people on the network.** A factory or lab app that the \
floor's tablets and other computers open in a browser, or a tool other \
programs on this computer talk to, listens on one port: declare \
`net.listen:<port>` (1024 or above; 8080 is the usual choice) with a \
rationale. `krate::net::listen::Listener::open(8080, Scope::LocalNetwork)?` \
lets other devices in -- mark it `required = true`, because the person is \
asked \"let other devices on your network open this app on port 8080\" -- \
and `Scope::ThisComputer` binds 127.0.0.1 only, which needs the declaration \
but no question (mark it `required = false` when that is all the app does). \
Nothing blocks: each turn of the loop, `while let Some(conn) = \
listener.accept()? { ... }` takes the devices that arrived, and \
`conn.read(4096)` (`Data`, `Pending`, `Closed`) and `conn.write(bytes)?` \
work like a dialled connection; write the whole answer, then drop the \
connection -- what was written still arrives. For a page, answer \
`HTTP/1.1 200 OK` with `Content-Type`, `Content-Length` and \
`Connection: close` headers. Show the person what to open on the other \
device -- never ask them to find an IP: `listener.addresses()?` gives this \
computer's private network addresses, main connection first, each a \
`ListenAddress { ip, port, url }` with `url` like \
`http://192.168.1.20:8080/` (empty when the computer is on no network; ask \
again when showing it later). `listener.announce(\"_http._tcp\")?` lets \
the network's devices find it by the app's name, as printers are found, \
and returns `Announcement { name, host, url }` with `url` like \
`http://shop-floor.local:8080/` -- show both, as some Android browsers do \
not open `.local` names. Both need a `Scope::LocalNetwork` listener (the \
same yes; `NotAllowed` for `ThisComputer`), and the announcement goes when \
the listener is dropped. \
Refusals are words \
(`krate::net::listen::words(&err)`): `NotAllowed` names \
`net.listen:<port>`, `InUse` is another program on the port, `BadPort` is \
below 1024, `TooMany` is 32 devices already connected. Every listener closes \
when the app ends. A computer only: a browser tab and a phone answer \
`Unavailable`.\n\n\
8. **An organisation's own API: a company connection.** When the app is \
for an organisation (\"for finance, reading the Finance API\") and its admin \
set that API up as a connection, declare `net.connection:<name>` (the name \
the admin gave it, such as `finance-api`) and nothing else for it: no \
`net.connect`, no `store.secret`, no token box. Make ordinary `net` requests \
to the connection's address (`https://api.acme.com/finance/...`) WITHOUT any \
Authorization header -- Krate adds the organisation's credential on the way \
out, and the app never holds it, so never ask the person for a key and never \
put one in the code. Only the methods and paths the admin allowed are sent \
(GET alone unless they said more); anything else, a person outside its \
audience, or no connection to the hub comes back as `net-error::other` with \
a sentence saying why -- show that sentence as it is. It works only in the \
organisation's own signed app (`krate sign --org <org>`), so a plain local \
run says the connection is not available: handle that error like being \
offline, rule 5. A server that echoes request headers back would show the \
credential to the app, so never display raw response headers.\n\n\
# 2d. Sharing data between people: the shared store\n\n\
For \"my wife and I see the same list\", \"a meal plan the family edits\", \
\"share this with my roommate\" -- declare `store.shared` and use \
`krate:store/shared`. It is a key-value bucket shared between every machine \
that holds a ten-character invite code, synced through krate.tech, with no \
accounts and no backend. The person is told plainly at consent that anyone \
with the code sees the data.\n\n\
The shape of a shared app:\n\n\
1. **Work local-first.** `shared::get`/`set`/`delete`/`keys` always answer \
from this machine and never block on the network. Store each item as its own \
key (`item:<id>` holding a small hand-built JSON value), never the whole \
list under one key -- per-key merging is what lets two people edit at once \
without eating each other's changes.\n\n\
2. **Offer the share in the UI.** `shared::code()` returns none until the \
person creates or joins. Show a small \"Share\" area: a Create button that \
calls `shared::create()` and displays the returned code big enough to read \
across a room, and a text field + Join button that calls `shared::join(code)` \
(it errors with `no-such-share` on a typo -- show that plainly). After \
either, show the code so it can be given to the next person.\n\n\
3. **Sync on a rhythm, redraw on change.** Call `shared::sync()` on launch, \
after each write, and from the event loop every ten seconds or so \
(`events::wait(Some(10_000))` ticks are perfect). It returns `true` when \
another machine changed something -- redraw then. Offline it returns `false` \
and queues; never show an error for being offline, show a quiet \
\"last synced\" note if anything.\n\n\
4. **Deletes are real.** `shared::delete(key)` removes the item everywhere; \
the runtime keeps the tombstone so it cannot come back. Do not implement \
soft-delete flags on top.\n\n\
**Sharing between one maker's own apps, on one computer** -- a budget app \
and a reports app that keep one set of numbers -- is a different thing: \
declare `store.group:<name>` and use `krate::group::{get_text, set_text, \
delete, keys}(group, key, ...)`. Every app in the group must be signed by \
the same publisher, and that publisher names the members with `krate group \
sign --root <key> --group <name> --member <app id> ...`, carried in each app \
by `krate sign --group <file>`. An app the list does not name gets \
`not-a-member`, whatever the person granted -- show that as \"this app is \
not part of <name>\" rather than as a failure. Nothing leaves the \
computer, and it does not sync between machines. Apps that used to share by \
reusing one app id move that data in with `krate group adopt <member.krate> \
--group <name>`.\n\n\
**An organisation's internal app: team data with no backend.** For \"an \
expenses tracker for finance\", \"the stock count the warehouse shares\", \
\"our team's rota\" -- an app a company builds for its own people -- declare \
`store.org` and use `krate::org`. Never write a server, a database or \
sign-in code for it: the organisation's own store on Krate's hub keeps the \
records, and the runtime decides who may see them (members of the \
organisation inside the release's audience). It works only in the \
organisation's private app -- marked and signed for it with \
`krate sign app.krate --org <slug>` and a release key the organisation \
delegated, published with `krate publish app.krate --org <slug>`, approved, \
and opened as that release. Run any other way, every call answers \
`not-an-org-app`: say so in the window rather than failing.\n\n\
1. **Records in collections, fields in records.** \
`org::put(\"expenses\", &id, &[(\"amount\", Value::Number(42.5)), \
(\"note\", Value::Text(note))])` writes only the fields it names; \
`org::put_text(collection, id, field, text)` for one text field; \
`Value::Null` removes a field. One record per item (an expense, a task), \
never the whole list in one record: two people editing different fields or \
different items both keep their change. Limits: names and ids up to 128 \
bytes, a record up to 64 KiB, the app's data up to 50 MiB.\n\n\
2. **Read locally, always.** `org::get(collection, id)` and \
`org::all(collection)` answer from this device and never wait; \
`org::records(collection, since)` pages through what changed after a \
cursor. `org::text(&entry, \"note\")` and `org::field(&entry, name)` read a \
field; `entry.changed_by` names who changed it last, so the app can say \
\"added by dana\". `org::who()` is the signed-in person and their role, \
once a sync has reached the organisation. `org::members()` is everyone \
the app is released to, by sign-in name and role, kept from the last sync: \
offer them in any field that names a person (who approves, who does it), \
and store the sign-in name, never a short form.\n\n\
3. **The runtime syncs; the app shows where it stands.** The runtime \
exchanges changes in the background every five seconds and when the app \
closes. `org::status()` answers at once, from this device, with `link` -- \
`Synced`, `Syncing`, `Offline` or `WaitingForKey` -- plus `pending`, \
`reached_at` and the organisation's name; `org::status_words(&s)` is the \
calm line for it. Offline is not an error: the writes wait and go up \
later. `org::sync()` asks for an exchange now; in a window it never waits \
and a later call says `changed` (read again) once the exchange brought \
something.\n\n\
4. **A refusal is the organisation's answer.** `OrgError::Refused(r)` \
means the person was removed, is outside the release's audience, or the \
version was withdrawn: show `r.message` (plain words, with what to do) and \
stop offering edits. `OverQuota` and `TooLarge` are the limits above; \
`Invalid(words)` names the bad name. The data is end to end encrypted: \
the hub holds ciphertext only, and only the organisation's members' \
devices hold the key -- a new member's computer gets it from another \
member's in the background, so the first sync on a new computer can show \
`pending` until then. Never add encryption of your own on top.\n\n\
5. **In a window, read every second, never wait.** A GUI app reads with \
`org::records` from a kept cursor every second -- local, instant -- and \
asks `org::status()` for its status line as often as it draws. Never call \
`sync` after each write: the runtime sends writes by itself within seconds \
and again on close. `Link::WaitingForKey` means this computer is new to \
the team and its key has not arrived yet: show the line `status_words` \
gives (\"Waiting for your team's key: someone in Acme opens Krate and it \
arrives\") and keep accepting input, never an empty list as if the team \
had nothing. `org::who()` fills once the key has arrived.\n\n\
6. **Model the data so two people never overwrite each other.** Who made \
a record is a field you write (`spent_by`, `made_by`), never \
`changed_by`, which moves to whoever touched it last; an edit writes only \
the fields that changed. A number two people change at once (a stock \
count, a tally) is one field per person, `n:<who>`, summed when read: a \
single `count` field loses one of two simultaneous presses.\n\n\
`apps/krate-team-notes` is the worked organisation app (`apps/krate-expenses` \
and `apps/krate-stock-list` beside it share its kit): every store state as \
a screen with words, the cursor read loop, Undo after a delete, and a \
canvas interface laid out with `krate::layout` for any screen.\n\n";

/// Section 2e: capabilities the runtime has had all along that no app ever
/// used, because nothing taught them. The coverage matrix
/// (Plan/Capability-Coverage-2026-08.md) found microphone capture, speech,
/// sound, notifications, and open-in-browser all shipped and all invisible --
/// the founder himself asked for "microphone support" that already existed.
/// What the pack does not teach, no generated app does.
const SENSES_SECTION: &str = "\n---\n\n\
# 2e. Sound, microphone, notifications, and the browser\n\n\
These are real, shipped capabilities. Use them when the request calls for \
them -- do not avoid them as exotic.\n\n\
**Sound effects** (`audio.playback`, granted by default): open one output \
stream at startup and keep it: `audio::playback::open(StreamConfig { \
sample_rate: 44_100, channels: 1, format: SampleFormat::PcmS16, \
buffer_frames: 1024 })`. For effects, synthesize or embed short PCM, load \
once with `load_sound(stream, &bytes)`, then `play_sound(stream, handle, \
1.0)` on the frame it happens -- it mixes, returns immediately, and playing \
it again overlaps a second copy. A dozen lines of generated square-wave PCM \
makes a click, a beep, a hit; no asset files needed. The handle \
`load_sound` returns is never 0: keep it exactly as returned and pass it \
back unchanged -- a cache that stores `handle + 1` and plays `slot - 1` \
plays nothing at all, silently, because `play_sound`'s error is easy to \
drop. Music is the same calls: render each note once, then play the \
handles on a step clock.\n\n\
**Microphone** (`audio.capture`, an explicit ask -- the person sees \
\"record from the microphone\"): same `open` shape on \
`audio::capture` with `sample_rate: 16_000, channels: 1, format: PcmS16`, \
then `start(stream)`, and in the event loop `read(stream, 32_768)` returns \
whatever arrived since the last read (an empty list is normal). `stop` when \
the person ends the recording. Draw a level meter from the samples so the \
person can SEE it hearing them.\n\n\
**Speech to text** (`krate:speech/transcription`): \
`transcribe(model_asset, &pcm_s16_le, 16_000, None)` turns captured mono \
16kHz PCM into text -- but the whisper model file must be bundled in the \
app's `assets/` directory and named by `model_asset`. Only reach for it \
when the request is really about transcription and a model is provided; \
for \"voice memo\" requests, recording + playback without transcription \
ships today and satisfies most of them.\n\n\
**Speaking aloud** (`krate:speech/synthesis`, under `audio.playback` -- \
speech is sound, no extra permission): `speech::synthesis::say(\"Five \
minutes left\", None, None)` speaks with the computer's own voice and \
returns at once; a second `say` replaces the first rather than queueing. \
`stop()` silences it, `speaking()` says whether it still is (poll it from \
the event loop to light a speaking indicator or to say the next line). \
`voices()` lists `{ id, name, language }` -- pass an `id` to `say` for a \
particular voice, and a rate from 0.5 to 2.0 for speed. No model file, \
nothing downloaded. Linux needs espeak-ng installed; where there is no \
voice, `say` returns `unsupported`, so show the words on screen as well \
and never make a step depend on hearing them.\n\n\
**Notifications** (`ui.notify`, an explicit ask): \
`ui::notify::show(\"Timer done\", \"The pasta is ready\")`. The OS \
attributes it to the app. Use it when the thing the app waits for finishes \
-- a timer, a long job -- because the person has usually switched windows. \
No reply channel exists; do not build flows that depend on the person \
clicking it. One that changes (a download's progress, a count, a timer \
that is now done): `ui::notifications::post(\"upload\", \"Uploading\", \
\"3 of 10 photos\")` -- the same id replaces it, and \
`ui::notifications::withdraw(\"upload\")` takes it back once it no longer \
holds; ids are letters, digits, `-` and `_`. Works on a Mac, Windows, \
Linux, Android, iPhone and in the browser. Treat any notification as a courtesy -- show \
the same state in the window too, and never make a step depend on it \
having appeared.\n\n\
**Open in the browser** (`ui.open-url`, an explicit ask): \
`ui::launch::open_url(\"https://...\")` hands a link to the person's \
browser. Pairs with 2c: a \"get your API token\" button that opens the \
backend's token page beats explaining where to click. Never open a URL the \
person did not just ask for.\n\n\
**Printing** (`krate:ui/print`, no capability -- the system's print dialog \
is the person's choice): draw the page in the window, `canvas2d::present`, \
then `ui::print::window(win, \"Invoice 42\")` prints what the window shows \
and waits for the person. For several pages, draw each one and call \
`ui::print::add_page(win)`, then `ui::print::finish(win, title)`. The \
answer is `Printed`, `Cancelled`, or `OpenedInViewer` (Windows and Linux \
open the pages in the PDF viewer to print from there) -- say which in the \
window, and never claim it printed on `OpenedInViewer`. From a link it is \
the browser's own print dialog, in every browser; a browser does not say \
whether the person cancelled, so a tab answers `Printed` once its dialog \
closes. Draw the page on a white background: paper is white, and a dark \
theme wastes ink.\n\n\
**Printing to a printer the person picks, no dialog each time** \
(`device.printer`, declared required, with a rationale) -- labels on a \
packing bench, a job traveller with every work order, receipts: \
`krate::print::printer(\"Choose the label printer\")?` answers the printer \
the person picked for this app before, and shows the system's list only \
when there is none; the pick is remembered, so every later print goes \
straight out. `None` is a cancel. Offer a \"Change printer\" button that \
calls `krate::print::pick(title)?`, and show `printer.name()` beside it. \
Then `printer.raw(zpl_bytes, 1, \"WO-1042\")?` sends ZPL, EPL or ESC/POS \
to a label or receipt printer byte for byte, and \
`printer.pdf(&pdf_bytes, copies, krate::print::PaperSize::A4, title)?` or \
`printer.png(&png_bytes, ...)` prints a document \
(`PaperSize::Custom(krate::print::PaperMm { width: 100, height: 150 })` for \
label stock). Build the PDF or PNG in the app (a PDF crate, or a canvas \
picture). A job is at most 16 MiB and 1 to 100 copies; PDF bytes must start \
`%PDF-`. The answer is `PrintOutcome::Queued(job)`, `Failed(words)` (the \
system's reason: paused, out of paper) or `Gone(words)` (the printer was \
removed: offer the pick again) -- show `krate::print::outcome_words`, and \
`krate::print::words(&err)` on an `Err` (`NotAllowed` names \
`device.printer`). The app never lists or names printers. A computer only: \
Windows prints PNG and raw label language, not PDF; a browser tab and a \
phone answer `Unavailable` in words. From a link, print what the window \
shows (`krate:ui/print`), and send raw label language to a USB label printer \
named as `device.usb:<vendor>:<product>` (Chrome and Edge).\n\n";

/// Which form a game takes, by the genre or the game a person names (IC-1012).
///
/// One table, read by the plan step (`krate plan`'s prompt), the pack's
/// section 2g, the inlined essentials and Krate Mode, so the four never
/// disagree. A request for "a roblox style granny game" came out a 2D
/// top-down game (K-1412): nothing said a genre decides 2D or 3D, and the
/// only game starter was 2D.
macro_rules! game_forms_table {
    () => {
        "\
- Horror like Granny, Five Nights at Freddy's, Amnesia, Slender or Outlast: \
**3D, first person, low-poly, dark, with fog.**\n\
- Roblox-style, an obby, Fall Guys-style: **3D, third person, blocky \
low-poly.**\n\
- Minecraft-style, voxel, block building or survival sandbox: **3D, first \
person, a blocky voxel world.**\n\
- An FPS or shooter like Doom, Counter-Strike or Call of Duty: **3D, first \
person.**\n\
- Racing, driving, karts: **3D, third person behind the car.**\n\
- Open world, GTA-style, exploring a city or an island: **3D, third person.**\n\
- Flying, space combat: **3D, behind the craft or from its cockpit.**\n\
- A platformer like Mario or Celeste: **2D, side-on**, unless the person \
says 3D.\n\
- Flappy Bird, Geometry Dash, a side-scrolling runner: **2D, side-on.**\n\
- Tetris, Snake, Pong, Breakout, Pac-Man, Space Invaders, Asteroids: \
**2D.**\n\
- Puzzle, match-3, cards, solitaire, chess and board games, word games: \
**2D.**\n\
- A top-down shooter, a Pokemon-style RPG, a tower defence: **2D, \
top-down.**\n"
    };
}

/// The table itself, for the plan step's prompt.
pub const GAME_FORMS: &str = game_forms_table!();

/// Section 2f: game feel. The Ice Climber A/B (one request, two agents)
/// showed the runtime treats every agent the same and the results still
/// differ wildly: the agent with taste shipped a HUD, a palette, and juice;
/// the agent without shipped flat rectangles. Taste can be written down.
/// This section is the floor-raiser for every agent that is not the best
/// one.
const APP_DESIGN_SECTION: &str = concat!(
    "\n---\n\n\
# 2g. What the app should look like\n\n\
## Before any of that: what KIND of app is this?\n\n\
This is the first design decision and the one most often skipped. Everything \
below depends on it, and getting it wrong is why a generated app can be \
technically correct and still look wrong to the person who asked for it.\n\n\
**A TOOL shows someone their own data.** A hex viewer, a log reader, a \
spreadsheet, a file browser, a diff, a monitor, a terminal, a database \
client. The content IS the interface. The person came to read something, and \
every pixel spent on chrome is a pixel not spent on what they came for.\n\n\
**A PIECE has no data of its own.** A game, a toy, a visualiser, a clock, a \
demo. Nothing on screen belongs to the person, so the app is the thing being \
looked at, and it can spend its whole surface on how it feels.\n\n\
Most requests are tools. \"Show me...\", \"a viewer for...\", \"track my...\", \
\"a list of...\" are all tools. If you are unsure, it is a tool.\n\n\
### Designing a tool\n\n\
**A tool is still designed. Restraint is not the same as doing nothing.** \
Everything under this heading tells you what a tool does NOT spend pixels on, \
and it is easy to read the whole list as permission to ship the default. It \
is not. A widget tree with no style block on any node is not a restrained \
tool -- it is an unfinished one, and it is the single commonest way a \
generated tool comes out wrong: a text box and two headings at the host's \
default 13px on the host's default grey, content crammed in the top fifth, \
the rest of the window empty. That app passes every check Krate runs -- it \
builds, it imports only `krate:*`, it runs, it paints a frame -- and it looks \
like nobody opened it. Passing the checks is the floor, not the goal.\n\n\
So a tool has a MINIMUM. Before you call one done, every item here is true:\n\n\
1. The root container names a background, so the window is your colour and \
   not the host's grey: \
   `root.style.box_ = Some(BoxStyle { background: Some(page), border: None, \
   border_width: 0.0, corner_radius: 0.0 })`, with `root.style.grow = 1.0` \
   and `root.style.padding` of 20-28 so the content is not against the \
   frame.\n\
2. At least THREE distinct text treatments exist, set through \
   `node.style.text = Some(TextStyle { color, outline: None, \
   outline_width: 0.0, size: Some(px), bold })`. A tool needs a heading, a \
   body/label ink, and a data ink -- sized and weighted apart. The host's \
   default is 13px for everything, which is a form, and one size for the \
   whole window is the flattest thing you can ship.\n\
3. The data region is visually separated from the controls: a background one \
   shade different, or a `border` with `border_width: 1.0`. A 1px border does \
   this completely and costs nothing.\n\
4. The content region grows with the window (`grow`), so a bigger window \
   shows more and does not leave a lake of empty space under the content.\n\n\
Note the field is `box_`, not `box` -- `box` is a Rust keyword, so the \
generated binding renames it. Getting that wrong is a compile error, not a \
silent one.\n\n\
**Style the widget tree; do not abandon it for a canvas to get a corner.** \
A tool wants real controls: native text editing, host scrolling, focus, \
accessibility. You keep all of that AND get colour, weight, borders and \
corners, because every `WidgetNode` carries a `style` with `text`, `box_` and \
`place`. Painting the whole interface by hand on a canvas throws the controls \
away to gain nothing a style block could not do. What keeps this cheap is two \
helpers, written once and used for every node: an `ink(colour, size, bold) -> \
TextStyle` and a `boxed(background, border, width, radius) -> BoxStyle`. Build \
every node through those instead of spelling out a struct each time and a \
whole app stays consistent for about ten lines. `apps/krate-cards` and \
`apps/krate-inbox` are the worked examples if you have the repo checked out; \
if you do not, those two helpers are the whole idea -- do not go hunting the \
filesystem for them.\n\n\
A canvas is the right answer for a tool only when the content itself has to \
be DRAWN and no widget kind can hold it -- a hex grid, a waveform, a chart, a \
diff gutter. Then draw that region on a canvas and keep the surrounding \
controls as widgets.\n\n\
**Use `place` instead of padding to position things.** \
`node.style.place = Some(Placement::TopRight)` puts a widget where you mean \
it. Pushing something across the window with a few hundred pixels of padding \
changes the PARENT'S size, which moves everything else sharing that space.\n\n\
**The data gets the room; the chrome gets what is left.** Controls go in one \
compact band, not a hero area. A tool that opens with a large heading and a \
row of decorative cards above its actual content has put the furniture in \
front of the window. This is about PROPORTION, not about leaving the chrome \
unstyled: the compact band is still inked and still separated.\n\n\
**Name the app in the title bar, not on the screen.** \
`window::create(\"Hexview\", size)` already names it. A big \"Every byte, in \
view.\" heading inside the window is marketing copy aimed at somebody who has \
already opened the app. Kill the tagline, and the subtitle under it.\n\n\
**Alignment and monospace carry more than colour does.** Columns that line \
up, one text size for the data, and generous ROW spacing rather than generous \
padding. A dense grid that aligns reads as professional; the same grid with \
softer colours and bigger gaps reads as a mock-up of one.\n\n\
**Two or three greys and one accent.** A tool's colour budget goes on \
MEANING -- this byte is ASCII, that one is a control character, this line \
changed. Colour spent decoratively is colour the data needed. If everything \
is tinted, no tint means anything.\n\n\
**No shadows, gradients, glows or rounded cards on a tool.** Those are for \
things that float above other things, and nothing in a data grid floats. A \
1px border, or a background one shade different from its neighbour, separates \
two regions completely -- without softening the edges the eye uses to track a \
column. This rule REPLACES those effects with a border and a shade; it does \
not excuse you from separating the regions at all. A small corner radius \
(4-8) on a control or an input is fine and normal -- what is banned is the \
rounded card wrapping rectangular data.\n\n\
**Size text in fixed pixels, never as a fraction of the window.** A tool is \
resized to see MORE ROWS, not bigger text. A font size computed from the \
canvas size means resizing zooms the app instead of revealing more of it, \
which no real tool does and every person notices at once.\n\n\
### Designing a piece\n\n\
The section after next applies, and applies fully. A game or a visualiser \
that is flat and grey has failed in the other direction: it is supposed to be \
looked at.\n\n\
### A game's FORM comes from its genre\n\n\
Before the first line of a game, decide its form: 2D or 3D, and where the \
camera is -- first person, third person, top-down or side-on. The genre or \
the game the person named decides it, and they judge the result against the \
game in their head: ask for a horror game like Granny, get a flat top-down \
maze, and the app is wrong however well it plays.\n\n",
    game_forms_table!(),
    "\n\
- When a request names a platform style AND a game (\"a roblox style granny \
game\"), the game sets the camera and the style sets the look: first-person \
3D, blocky low-poly.\n\
- A request that names no genre gets that genre's usual form. \"A game\" \
with no other clue is 2D.\n\
- **Never make a 3D game 2D because 2D is easier.** Make the 3D game smaller \
instead: one house, one level, one enemy, a few rooms. A small 3D game is \
what they asked for; a big 2D one is not.\n\
- A 3D game is `scene3d` (section 1): a canvas widget, `scene3d::bind`, then \
`camera`, `light`, `clear`, the meshes and `present` every frame; \
`present` paces the loop to the display, so read input with \
`events::poll` at the top of the frame and never drop an event \
`events::wait` returned. First \
person turns the view with the mouse through `krate::ui::pointer` \
(`capture` on the first click, `take_motion` every frame; Escape gives the \
pointer back), walks with WASD and Shift to run, and on a phone walks with \
the left thumb and looks with the right (`krate::ui::touch::touches`). The \
low-pixel look of a 2000s horror game costs nothing: a texture 16 pixels \
across is magnified with hard edges. Dark and scary is `set_lighting` with \
fog close in and a low `ambient`, and the light pointing where the camera \
looks, like a torch. Words go over the scene in an `Overlay` root: the \
scene's canvas first, then the text. `apps/krate-hollow` in Krate's \
repository is all of this in one file: a first-person house with keys, a \
chaser that hunts by path, and a third-person camera on V.\n\n\
## Not looking like it was generated\n\n\
**This is a rule, not taste. An app showing any tell below is not finished.** \
The person asked for an app, not for evidence that a model made it. The last \
thing you do before packing is to shoot a frame and check it against this \
list; if one line matches, fix it and shoot again. No rule elsewhere in this \
file outranks this one, and \"the checks passed\" is not an answer to it.\n\n\
Banned outright, in a tool: a gradient or glow behind content; a hero heading \
or tagline inside the window; emoji as icons; a pill or badge on every \
row; every corner rounded; text centred that reads left to right; \
placeholder copy (\"Welcome to your dashboard\", \"Get started\", lorem); the \
host's default 13px grey for everything; four cards holding one number each. \
Banned in a piece: unmeasured text, guessed spacing, a square outline round \
a round thing, a flat grey scene that never moves.\n\n\
Required, in a tool: a named page colour; a type scale of three sizes; two \
greys and one accent that means something; the data region separated by a \
border or a shade; the data given the room. Required, in a piece: motion \
that reads as polish (see above), measured text, real rounded rects, a \
shadow under what floats, and something happening in the first second.\n\n\
People can tell, and they do not like it. The tells are consistent, and every \
one comes from reaching for decoration to signal effort:\n\n\
- **A marketing headline on a utility.** \"Every byte, in view.\" over a hex \
editor. Real tools do not advertise themselves to the person already using \
them.\n\
- **Everything rounded.** Rounded cards inside rounded panels inside a \
rounded window, wrapping content that is rectangular.\n\
- **A gradient with no reason.** Purple-to-blue behind a settings list.\n\
- **Emoji as iconography.** A rocket beside \"Run\", a sparkle beside \
anything.\n\
- **Three sizes of the same grey** where one weight change would have done \
the job.\n\
- **Padding everywhere, hierarchy nowhere.** Even spacing around every \
element means nothing is grouped, so the eye has nothing to follow.\n\
- **A card around each thing.** A card is for content that belongs together \
and is separate from its neighbours. Four cards holding one number each are \
four boxes, not a design.\n\n\
The fix is never a different palette. It is asking what the person is looking \
AT, giving that the space, the contrast and the alignment -- and then \
stopping. An interface looks designed when every decision was made for a \
reason you could say out loud.\n\n\
**Look at what you made.** `krate run <entry.wasm> --shoot frame.png -- \
quick`, then actually LOOK at the picture before calling it done. Is the \
content the biggest thing on screen? Could you delete a heading, a card or a \
colour and lose nothing? Is any text blurry or mis-aligned? That pass catches \
more than any rule here.\n\n\
Two failures that picture shows, and they fail in OPPOSITE directions. Ask \
both:\n\n\
- **Over-decorated:** could you delete a heading, a card, a gradient or a \
  colour and lose nothing?\n\
- **Under-built:** is most of the window empty, is the text all one size, is \
  the background the host's default grey, is everything piled at the top? If \
  the screenshot would read as \"unfinished\" to the person who asked, it is \
  not done, and no rule above says to ship it. Go back and give the content \
  room, ink and separation.\n\n\
An app is finished when neither question has an answer. A blank page is not a \
restrained design; it is the absence of one.\n\n\
## Making a PIECE look built, not sketched\n\n\
This section is for a piece -- a game, a toy, a visualiser, a demo. The \
DECORATIVE habits below (shadows, gradients, glows, full rounded cards) are \
the wrong instinct on a tool; see above. But the craft ones apply to \
everything that draws on a canvas, tool included: always \
`measure_text`/`measure_text_styled` rather than guessing a width, \
`stroke_circle` for round outlines, the real `fill_round_rect` rather than a \
hand-built one, and varied font weight. If a tool draws a region on a canvas, \
it obeys those four. The difference between a piece that looks like a \
prototype and one that looks finished is a handful of habits:\n\n\
**Go full-bleed when the design owns its whole surface.** \
`window::set-full-bleed(win, true)` right after create extends your content \
into the title-bar band with the host's window controls overlaid -- the shape \
every modern editor and terminal has. Always `let _ =` it: a host that cannot \
do it says unsupported and keeps the standard title bar. Leave the top ~40 \
pixels free of controls so nothing sits under the overlaid window buttons. \
`apps/krate-glow` shows it. This one is right for a tool as well: a terminal \
or an editor wants its whole surface.\n\n\
**Measure text before you place it.** `canvas2d::measure_text` is the \
difference between a centred label and a nearly-centred one. Never estimate a \
width from the character count -- the face is proportional, so `i` and `W` \
differ about four times. Not optional anywhere: guessed spacing is the most \
visible defect a generated app ships with, and in a monospace grid it is what \
makes columns drift.\n\n\
**Outline round things with `stroke_circle`, never `stroke_rect`.** A rim on \
a bubble, a ring, a dial, an unfilled dot -- all `stroke_circle(canvas, \
center, radius, width, colour)`. Reaching for `stroke_rect` instead puts a \
visible square box around a round shape, which a real generated app shipped \
with.\n\n\
**Use the real rounded-rect call, never a hand-built one.** \
`canvas2d::fill_round_rect(canvas, area, radii, colour)` draws a card or a \
button in one call, correctly antialiased. Do not fake it by filling a \
rectangle and four `fill_circle` corners: the seams show, the edges alias \
differently from the curves, and it costs five calls to look worse. \
`stroke_round_rect` is the bordered version. A radius of 8-12 reads as a \
control, 16-20 as a card, and half the height as a pill.\n\n\
**Put a soft shadow under anything that floats.** \
`canvas2d::drop_shadow_round_rect(canvas, area, radii, blur, colour)`, drawn \
*before* the card itself and offset a few pixels down. Use a low-alpha black \
(alpha 0.15-0.3) and a blur near the corner radius. A card with no shadow on \
a flat background looks painted on; one with a shadow looks placed. A shadow \
under something that does not float -- a table row, a column heading -- looks \
like a mistake, because it is one.\n\n\
**Reach for gradients, with stops.** `linear_gradient_stops(canvas, area, \
angle_degrees, stops)` takes an angle and a list, so a backdrop can run \
diagonally through three colours instead of straight down through two. \
`radial_gradient` with a transparent outer colour is still the way to put a \
soft glow behind something important.\n\n\
**Vary the font weight -- this is what makes text look designed.** \
`draw_text_styled` takes a weight (400 body, 600-700 headings and big \
numbers), italic, and letter spacing. Big numbers read best at 600-700 with \
slightly negative letter spacing. An app whose text is all one weight looks \
like a form no matter how good the colours are; measure with \
`measure_text_styled` so the styled width is the one you place against.\n\n\
**Give things room.** Cramped is a common reason a generated app looks \
wrong: 16-24px of padding inside a card, 12-16px between rows, and a clear \
margin around the window edge. On a tool, spend that budget on row spacing \
rather than on padding around a shrinking grid.\n\n\
**Pick three colours and stop.** A dark background, one bright accent for the \
thing you want clicked, and one ink colour for text. Every extra hue makes it \
look less designed, not more.\n\n\
"
);
const GAME_FEEL_SECTION: &str = "\n---\n\n\
# 2f. Making a game feel finished\n\n\
A playable game and a finished-feeling game differ by a dozen small \
decisions. Make all of them:\n\n\
1. **Fixed-step update.** Run game logic on a fixed tick (16 ms via \
`events::wait(Some(16))`), never \"whenever an event arrives\". Movement \
speeds are per-tick constants; nothing depends on frame timing. \
`events::wait` returns the event it took off the queue: handle it exactly \
as one from `events::poll`. `let _ = events::wait(..)` throws away the \
click or key press that arrived while the loop waited, which is most of \
them, and the game seems to ignore its player (K-1416). A `scene3d` game \
needs no wait at all: `scene3d::present` already holds each frame to the \
display, so poll every event at the top of the frame and draw.\n\n\
2. **Design size + integer scale** (a 2D game). Pick a small logical \
resolution, `set_design_size` once, and draw sprites on an integer grid. \
Pixel art reads as deliberate; fractional scaling reads as broken. A 3D game \
gets the same deliberate look from low-poly shapes and tiny textures (2g, \
\"A game's FORM\").\n\n\
3. **A real palette.** Choose 6-10 colours before drawing -- background \
darkest, one accent for the player, one for danger, one for reward. Give \
sprites a 1px darker outline; it is the difference between \"shapes on a \
gradient\" and \"a game\".\n\n\
4. **Track key STATE, not key repeats.** On key-down set a flag, on key-up \
clear it, move while it is set. OS auto-repeat as a movement source feels \
underwater. Space/Z/arrows for actions; show the controls on the title \
screen and let both arrows and WASD work.\n\n\
5. **A HUD.** Score top-left, lives as icons top-centre or top-right, \
level top-right. Six-digit zero-padded score. The HUD is what makes it \
look like a game in a screenshot.\n\n\
6. **Juice on every player action.** A sound per jump/hit/score (see 2e \
sound effects -- synthesized PCM is enough), a 2-3 frame white flash on \
damage, a 100-150 ms screen shake on big hits, particles on destruction \
(eight 2px squares with velocity and gravity are plenty).\n\n\
7. **Title, pause, game over.** Title screen: name, one-line goal, \
controls, \"press space\". Esc pauses. Game over shows the score and \
restarts on space, showing the best score (rule 9).\n\n\
8. **Ramp the difficulty.** Start winnable for thirty seconds, then speed \
up or add hazards on a schedule. The first death should teach, not \
ambush.\n\n\
9. **Keep what the player earned.** Best score, level reached, unlocks and \
settings (sound, difficulty) go in `store.kv` when they change -- on game \
over, level up, a setting flipped; never every frame -- and are read back at \
start: declare `store.kv`, then `krate::store::get` / `krate::store::set`. \
Krate then carries them to every device the person signs in on, with no \
code of yours. Never keep them only in memory: a best score that is gone \
when the window closes is a bug. Before saving a best, read the stored one \
and write only if it is beaten, so a better score from their other device \
is never lowered. `apps/krate-nova` and `apps/krate-bounce` do exactly \
this.\n\n";

/// Section 3: the no_std discipline. Authored, because it is the reasoning
/// behind the rules, not a list that can be scraped. The concrete facts it
/// leans on (which helpers, which crate versions) are stated here and repeated
/// nowhere, so there is nothing to drift.
/// Drawing with the app's own GPU (IC-1009). Shared with Krate Mode, the
/// guide the Krate connector hands Claude: a model there has no repository
/// to read, so the recipe travels in the words. Before this, Krate Mode
/// carried one Cargo line for `krate:gpu` and nothing else, and the pack
/// one paragraph pointing at a spinning cube.
pub const GPU_SECTION: &str = r#"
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
"#;

const NO_STD_SECTION: &str = "\
\n---\n\n# 3. Passing the import check: std, no_std, and panics\n\n\
Reaching the OS through `std` pulls `wasi:*` imports and the app is rejected. So \
never use `std::fs`, `std::io` (including `println!`/`eprintln!`/`dbg!`), \
`std::time`, `std::env`, `std::process`, `std::net`, or `std::thread`. Use the \
`krate::*` equivalents in section 1 instead.\n\n\
Ordinary in-memory std is fine: `String`, `format!`, `Vec`, `HashMap`, and \
iterators do not reach the OS and do not leak.\n\n\
**The sharp exception is anything that can panic.** A reachable panic makes \
std's failure path reachable -- it formats a message, writes it to stderr, and \
exits, which is `wasi:cli`, `wasi:filesystem`, and `wasi:io` arriving together. \
One panic site can take a component from zero wasi imports to more than thirty. \
The two that catch people:\n\n\
- **Indexing.** `buf[i]` carries a bounds check that can panic. Use `.get(i)` / \
`.get_mut(i)` and handle the `None`.\n\
- **`.to_string()` and `format!`** route through the allocator's out-of-memory \
handler. In a no_std guest, allocate the bytes directly (copy `pure_string` from \
an in-repo sample) instead.\n\n\
Keep `panic = \"abort\"` and `opt-level = \"s\"` in the release profile: that is \
what stops std's unwinding and formatting machinery dragging its own I/O in.\n\n\
## std or no_std -- pick by your dependencies\n\n\
- **No dependencies beyond the SDK, and simple logic?** Plain std is fine. \
The skeleton you were handed is a std guest: its `krate` line carries \
`features = [\"gui\", \"std\"]`, and it imports zero `wasi:*`.\n\
- **Any real dependency (a decoder, a parser, `rand`), or a lot of logic where \
a stray panic is likely?** Make it `#![no_std]`. Even a crate that never \
touches the OS leaks through std's panic path. Every shipped GUI app under \
`apps/` is written this way.\n\n\
Converting the skeleton to `#![no_std]` is a checklist -- miss a step and it \
fails to build with \"no global memory allocator found\", \"`#[panic_handler]` \
required\" or \"duplicate lang item\":\n\
\u{20}\u{20}1. put `#![no_std]` at the top of `src/lib.rs`, then `extern crate alloc;`, \
and take `String`, `Vec`, `format!` and `vec!` from `alloc`: \
`use alloc::{format, string::{String, ToString}, vec, vec::Vec};`\n\
\u{20}\u{20}2. KEEP the `krate` dependency in `Cargo.toml` and drop `\"std\"` from its \
features:\n\
\u{20}\u{20}\u{20}\u{20}\u{20}krate = { path = \"<sdk>/crates/bindings-rust\", features = [\"gui\"] }\n\
Without `std` the SDK provides the allocator, the `#[panic_handler]` and the \
`mem*` intrinsics a `no_std` guest needs; with `std` it leaves them to std. So a \
`#![no_std]` guest that still says `\"std\"` fails with \"`#[panic_handler]` \
function required\", and a std guest that drops `\"std\"` fails with \
\"duplicate lang item `panic_impl`\". The two lines move together.\n\
\u{20}\u{20}3. build strings with a `pure_string`-style helper and allocate directly; \
avoid `format!`, `.unwrap()`, and `a[i]` indexing.\n\n\
`apps/krate-contacts` is a shipped `no_std` GUI app to copy this wiring \
from.\n\n\
**Maths in `no_std`.** `x.floor()`, `sin`, `cos`, `sqrt`, `powf`, `atan2`, \
`rem_euclid` and the rest are `std` methods, so a `no_std` guest reports \
\"no method named `floor` found for type `f32`\". Do not write your own: \
`use krate::math::F32Ext;` (and `F64Ext`, or just `use krate::prelude::*;`) \
gives `f32` and `f64` the same methods with the same meanings. A \
hand-written floor that casts to an integer rounds toward zero, which is \
wrong for every negative number -- it put half of one game's terrain in \
the sky.\n\n\
## Memory: 256 MiB unless the app asks\n\n\
An app gets 256 MiB. A growing `Vec` or `String` briefly holds its old and \
new buffer together, so plan on about half of that for live data. An app \
that needs more -- a photo editor, a large document, a real dataset -- \
declares `memory.budget:<MiB>` (up to 3584); the person sees \"use up to 1 \
GB of memory\" at consent. Allocate anything large with `Vec::try_reserve` \
or `try_reserve_exact` and handle the `Err`: running out is then an error \
the app can explain (\"that photo is too large\"), not a crash.\n\n\
## A dependency that needs randomness (getrandom / rand / uuid)\n\n\
These do not build on a target with no OS entropy unless a backend is \
registered. Do not hand-shim it. Add `features = [\"getrandom-backend\"]` to the \
`krate` dependency, add a `.cargo/config.toml` with \
`rustflags = [\"--cfg\", \"getrandom_backend=\\\"custom\\\"\"]`, and declare the \
`random.bytes` capability. The SDK then routes every draw to the host. \
`apps/krate-diceroll` is a working example.\n\n\
## Texturing a 3D scene\n\n\
`scene3d` fills flat-shaded triangles by default, which looks like 1995. \
Textures are what make it look like a game: upload an image once, then draw \
triangles wearing it.\n\n\
\u{20}\u{20}\u{20}\u{20}// Once, at startup -- never per frame.\n\
\u{20}\u{20}\u{20}\u{20}let tex = scene3d::upload_texture(scene, w, h, &rgba)?;\n\n\
\u{20}\u{20}\u{20}\u{20}// Per frame: uvs are u,v per corner, six floats per triangle.\n\
\u{20}\u{20}\u{20}\u{20}scene3d::textured(scene, &verts, &uvs, tex, white)?;\n\n\
Coordinates outside 0..1 wrap, so a small image tiles across a large surface -- \
one 64x64 tile can cover a whole road or floor. `tint` multiplies the sample, \
so one grey texture becomes a red wall and a blue one without uploading it \
twice.\n\n\
An app with no image files can still generate a texture in code: fill an RGBA \
buffer with a checker, a noise pattern, or stripes, and upload that. A tiled \
procedural texture on the ground and the walls is the single biggest \
improvement available to a 3D scene, and it costs no assets.\n\n\
## Files the person hands the app\n\n\
Two more doors exist beside `open_file`, and both use the same grant model: \
the person's own action IS the permission, the app gets a name and a token, \
never a path, and the token is good for this run only.\n\n\
**Drag and drop** (`ui.dropzone:<mime-type>`, an explicit ask). Declare it \
and the window receives `Event::FileDropped(chosen)` when a file lands on \
it -- `chosen.name` to show, `chosen.token` to open with \
`krate::fs::read_chosen(&token)` (or `krate::fs::open_chosen(&token, \
OpenMode::Read)` to read in pieces). While something is being \
dragged over the window, `Event::FileHovering(true)` arrives, then \
`FileHovering(false)` when it leaves or drops: use it to highlight the \
target, and nothing more -- a hover is not consent, and the app learns \
nothing about the file until it is dropped. An app that declares the \
capability and never handles `FileDropped` has told the person it accepts \
files and will not.\n\n\
**Saving** (`ui.dialog:file-save`, an explicit ask). \
`ui::dialog::save_file(window, \"Save as\", \"notes.txt\", \"txt\")` shows the \
system's save dialog and returns `Ok(None)` when they cancel -- a normal \
outcome, not an error -- or `Ok(Some(chosen))`, whose token you pass to \
`krate::fs::write_chosen(&token, &bytes)` (in a browser tab the person \
gets it as a download of that name). The token names a file the \
person nominated; it creates nothing by itself, so asking and then not \
writing leaves nothing behind. An editor that can open a document and not \
save one is not an editor: any app that reads a file the person chose \
should offer to save one too.\n\n\
Call the dialogs in a `quick` run too. Never write `if quick { Ok(None) }` \
around them: check-app answers them itself (`pick = \"day.xlsx\"` in \
`krate-check.toml`, otherwise as a cancel), so skipping the dialog only \
hides the export or open path from the check -- the one a person uses.\n\n\
Turn `cull_back_faces` on for closed shapes (a cube, a crate, a character) and \
roughly half the triangles stop being drawn. Leave it off for a flat floor or a \
billboard, which have one visible side and vanish when seen from behind.\n\n\
## Showing a picture\n\n\
Do not reach for the `image` crate: it requires `std` unconditionally and drags \
in the whole `wasi:*` surface. Decode PNG/JPEG yourself with `zune-png` / \
`zune-jpeg` / `zune-core` at `0.5`, `default-features = false`, then hand the \
RGBA to `ui::image::set_pixels`. The exact 0.5 API (earlier versions differ, and \
the method names are easy to guess wrong):\n\n\
\u{20}\u{20}\u{20}\u{20}use zune_core::bytestream::ZCursor;\n\
\u{20}\u{20}\u{20}\u{20}// PngDecoder::new takes a ZCursor, not a &[u8] directly:\n\
\u{20}\u{20}\u{20}\u{20}let mut dec = zune_png::PngDecoder::new(ZCursor::new(bytes));\n\
\u{20}\u{20}\u{20}\u{20}let rgba = dec.decode_raw()?;            // Vec<u8>, RGBA\n\
\u{20}\u{20}\u{20}\u{20}let (w, h) = dec.dimensions().unwrap();  // (usize, usize) -- cast to u32\n\n\
The methods are `dimensions()`, `colorspace()`, `depth()` -- not `get_dimensions` \
and friends. `krate:fs/files` plus `ui::dialog::open_file` is how you let the \
person pick the file.\n\n\
Putting pixels on screen is an Image node plus one call. Upsert the node \
once, then hand it RGBA bytes -- `width * height * 4`, row by row from the \
top-left:\n\n\
\u{20}\u{20}\u{20}\u{20}let picture = image::ImagePixels { width, height, rgba };\n\
\u{20}\u{20}\u{20}\u{20}image::set_pixels(win, IMAGE_ID, &picture)?;\n\n\
Recompute and call `set_pixels` again to change what is shown; the node \
stays where the layout put it.\n\n\
## Getting input into a CLI app\n\n\
Command-line arguments (`krate::io::args`) are single-line only: an argument \
may not contain a newline, because Phase 2 delivers all args as one \
newline-joined string. So a short, single-line input (a number, a word, a URL) \
comes in as an argument -- but any multi-line input (a table, a JSON document, \
a block of text) must be read from standard input instead:\n\n\
\u{20}\u{20}\u{20}\u{20}let text = krate::io::stdio::stdin().read_text()?;\n\n\
Read stdin to end, do the work, print the result. This is how a formatter or a \
pretty-printer should take its input -- the same shape as `column`, `jq`, or \
`sort`, where you pipe data in. An app that tries to take a multi-line document \
as an argument will be refused before it runs.\n\n";

/// How an interactive window lays itself out. Its own section so the
/// connector guide (`krate krate-mode`) carries it too: K-1300 was a
/// claude.ai app that showed 3 rows and "+1 more" above empty space,
/// because these rules lived only in the local pack.
pub(crate) const WINDOW_LAYOUT_SECTION: &str = "\
## Making a window that actually works\n\n\
The API list above says what you may call. This says what an interactive app \
has to do with it, because getting this wrong produces an app that builds, \
passes every check, and is useless in a person's hands.\n\n\
**Lay out from the real canvas size, never from constants.** A window can be \
resized. If you hard-code `WIDTH`/`HEIGHT` and hit-test against them, the \
canvas stretches while your click targets stay where they were, and every \
click lands in the wrong place or nowhere. Ask the canvas how big it is, \
compute the layout from that, and recompute when it changes:\n\n\
\u{20}\u{20}\u{20}\u{20}let size = canvas2d::canvas_size(canvas)?;   // width, height right now\n\n\
**Handle the resize event.** The runtime sends `Event::Resized(window-size)` \
when the window changes. Re-read the canvas size, recompute the layout, and \
redraw. An app that ignores it is only correct at its opening size.\n\n\
**Fill the space you were given. Leftover emptiness is a bug, not a style.** \
Laying out from the canvas size is only half the job -- the other half is \
making the content actually consume it. A generated seating planner drew its \
eight tables at a fixed radius from the top and left a third of the window \
dead at the bottom, which reads as unfinished no matter how good the drawing \
is. Three rules that fix this for any app:\n\n\
\u{20}\u{20}1. **Divide the space, then fill each division.** Decide the \
regions as fractions of the real canvas (\"the list takes the left 62%, the \
detail panel the rest\"), not as pixel constants. Then size what is inside \
each region from that region, so a taller window makes rows taller or shows \
more of them -- it never just adds blank space at the bottom.\n\n\
\u{20}\u{20}2. **Grids compute their cell size from the area, never the other \
way round.** For `n` items in a region `w` by `h`: pick the column count \
that best fills it, then `cell = (w - gaps) / cols` and let the cell drive \
the item's radius or height. A table drawn at a hardcoded 90px radius in a \
1400px-wide room is the same bug as a hardcoded window size.\n\n\
\u{20}\u{20}3. **Give the leftover to the element that can use it.** One \
region should be elastic -- usually the list, the canvas, or the feed -- and \
absorb whatever is left after the fixed chrome (header, footer, toolbar) is \
placed. If nothing is elastic, the window grows and the app does not.\n\n\
\u{20}\u{20}A list is the usual elastic region, so it shows as many rows as its \
region holds: `visible = (list_h / row_h).floor()`, computed from the real \
height every frame. Never cap it at a number you picked. A generated habit \
tracker drew 3 rows and \"+1 more (scroll)\" with half its card empty below \
them. Scroll only what truly does not fit, and if the rows fit with room to \
spare, the card ends where the last row ends, or the rows grow to fill it.\n\n\
\u{20}\u{20}This applies inside a row of things as much as to the whole \
window. A generated table measured each column to its widest cell -- \
correctly, with `measure_text` -- summed them, found the total narrower than \
the window, and centred the table. That left a 157px strip down the right \
side with nothing in it for the full height of the window, and the bottom \
row clipped, in an app whose whole subject was fitting to content. Measuring \
to content is the right first step and the wrong last one: once every column \
has its minimum, hand the surplus to whichever column benefits, usually the \
one holding the longest free text.\n\n\
\u{20}\u{20}\u{20}\u{20}let natural: f32 = widths.iter().sum();\n\
\u{20}\u{20}\u{20}\u{20}let surplus = (avail - natural).max(0.0);\n\
\u{20}\u{20}\u{20}\u{20}widths[longest_text_column] += surplus;\n\n\
\u{20}\u{20}4. **Draw inside the region you were given, and derive every \
position from it.** Reserving a band is only half of it -- the drawing has to \
stay in the band. Two generated games got this wrong in two different ways, \
and both looked broken at a glance.\n\n\
\u{20}\u{20}A tic tac toe put its board at y 132 with height 380, so its \
score card started at 536 and ran to 612. Its \"New round\" button was a \
constant, `y: 556` -- computed sensibly on its own, never checked against \
what came before it, and it landed on top of the word \"Draws\". A memory \
game did reserve a footer and gave the rest to the cards correctly, then drew \
its hint text at `size.height - FOOTER_H - 6.0`, meaning \"just above the \
footer\" -- which is *outside* the footer, in the band already given to the \
cards, so the hint printed across the bottom row.\n\n\
\u{20}\u{20}The fix for both is the same. Compute the regions once, in one \
function, and let every draw take its coordinates from the region it belongs \
to:\n\n\
\u{20}\u{20}\u{20}\u{20}// `gfx::Rect` is a plain record -- x, y, width, \
height, no methods --\n\
\u{20}\u{20}\u{20}\u{20}// so name the edge you need as you go.\n\
\u{20}\u{20}\u{20}\u{20}let header_h = 96.0;\n\
\u{20}\u{20}\u{20}\u{20}let footer_h = 84.0;\n\
\u{20}\u{20}\u{20}\u{20}let header = rect(0.0, 0.0, w, header_h);\n\
\u{20}\u{20}\u{20}\u{20}let footer = rect(0.0, h - footer_h, w, footer_h);\n\
\u{20}\u{20}\u{20}\u{20}let board  = rect(0.0, header_h, w, footer.y - \
header_h);\n\n\
\u{20}\u{20}Then the button is `footer.y + 16.0`, never a literal, and the \
hint is *inside* the footer too, not six pixels above it. If a value that \
positions one element is a number you typed rather than a field of a region, \
it is the tic tac toe bug waiting to happen. Two elements may share a region \
only when you stack them within it and their heights add up to less than the \
region's.\n\n\
\u{20}\u{20}Check it the way a person would: text is the thing that shows a \
collision first, so for every string you draw, name the region it sits in. If \
you cannot, it has no home and will land on something.\n\n\
**Measure from the outermost edge, not the shape's own size.** When \
decorations stick out past a shape -- chairs around a table, a badge on a \
card corner, a glow, a selection ring -- the next element must clear the \
*decoration*, not the shape. A generated seating planner placed its guest \
names at `centre.y + table_radius + gap` while its chairs sat at \
`table_radius + chair_radius + 3`, so the first name landed exactly on the \
bottom chair in every table. Compute one `outer` value and lay out against \
it:\n\n\
\u{20}\u{20}\u{20}\u{20}let outer = ring + decoration_r;   // what the shape really occupies\n\
\u{20}\u{20}\u{20}\u{20}let text_y = centre.y + outer + gap;\n\n\
Reserve space for the same `outer` when you compute how big the shape may \
be, so the two calculations cannot disagree. Anything that overlaps text is \
a defect, however good it looks in one window size.\n\n\
**Weight the space by importance.** Within a region, the thing the app is \
*for* gets the most room: a chart app is mostly chart, a list app is mostly \
list. Headers and footers are chrome -- 8-14% of the height each is plenty. \
An app that spends a third of its window on a title is telling the person the \
title matters more than their data.\n\n\
**Never block the window on a request a person is watching.** `net::get` and \
`net::fetch` block until the response is complete, and an app is single \
threaded -- so a slow server freezes everything: no frame, no click, no cancel \
button. Measured against a server that stalled three seconds, a blocking fetch \
did zero work in that time; the same request through the calls below did 258 \
turns of it.\n\n\
Use `net::begin` for anything a person waits on. It returns a handle at once, \
and `net::poll` answers immediately every time:\n\n\
\u{20}\u{20}\u{20}\u{20}let handle = net::begin(req)?;   // returns in ~1ms\n\
\u{20}\u{20}\u{20}\u{20}loop {\n\
\u{20}\u{20}\u{20}\u{20}    match net::poll(handle) {\n\
\u{20}\u{20}\u{20}\u{20}        FetchStatus::Pending => {}            // draw a spinner\n\
\u{20}\u{20}\u{20}\u{20}        FetchStatus::Ready(res) => { show(res); break }\n\
\u{20}\u{20}\u{20}\u{20}        FetchStatus::Failed(e) => { show_error(e); break }\n\
\u{20}\u{20}\u{20}\u{20}        FetchStatus::UnknownHandle => break,\n\
\u{20}\u{20}\u{20}\u{20}    }\n\
\u{20}\u{20}\u{20}\u{20}    drain_events();  draw_frame();          // the app stays alive\n\
\u{20}\u{20}\u{20}\u{20}}\n\n\
`net::cancel(handle)` is what a cancel button calls, and it is safe to call \
twice. The permission check happens at `begin`, so an ungranted host fails \
there rather than at a later poll. Blocking `net::get` is still right for a \
one-shot CLI tool where nobody is looking at a window.\n\n\
**If the app has live data, fetch it when it starts.** Sample data is a \
fallback for when the network fails, never the state a person sees first. An \
app asked for \"open source news\" declared `net.connect:hnrss.org:443`, wrote a \
correct fetch, and put it behind a Refresh button -- so it opened showing \
fifteen hardcoded headlines and looked like it was faking. Fetch on startup, \
show what you got, and fall back to samples only after a real failure, saying \
so.\n\n\
**Do not close yourself. This is the most common way a generated app fails.** \
A real session ends when the person closes the window \
(`Event::CloseRequested`), and only then. Do NOT put a round limit, a frame \
count, or an idle timeout on the interactive loop.\n\n\
Eight apps were written from this pack by an AI and every single one bounded \
its loop -- `const MAX_ROUNDS: u32 = 800` at 50ms a round, so each app quit \
itself after forty seconds while somebody was using it. A flashcard app that \
closes during revision is not a working app, however well the rest is written. \
The bound is only ever correct on the `quick` path, where nobody is watching:\n\n\
\u{20}\u{20}\u{20}\u{20}if quick {\n\
\u{20}\u{20}\u{20}\u{20}    // seed state, draw one frame, print key:value, exit 0\n\
\u{20}\u{20}\u{20}\u{20}}\n\
\u{20}\u{20}\u{20}\u{20}// interactive: loop with no round limit at all\n\
\u{20}\u{20}\u{20}\u{20}loop {\n\
\u{20}\u{20}\u{20}\u{20}    match events::wait(None) {\n\
\u{20}\u{20}\u{20}\u{20}        Some(Event::CloseRequested(_)) => break,\n\
\u{20}\u{20}\u{20}\u{20}        // ... handle the rest, redraw when something changed\n\
\u{20}\u{20}\u{20}\u{20}        _ => {}\n\
\u{20}\u{20}\u{20}\u{20}    }\n\
\u{20}\u{20}\u{20}\u{20}}\n\n\
**Hit-test against what you actually drew.** There is no widget tree behind a \
canvas: a drawn button is only clickable because you compare the pointer \
position to the same rectangle you filled. Keep the layout in one place so the \
drawing and the hit-testing cannot disagree.\n\n\
**Make content taller than the window scroll.** A list that outgrows the window \
is the normal case, not an edge case, and an app that draws six of thirty-two \
rows and a \"+ 26 more\" label has lost the other twenty-six for good. Judge \
this by what the app SHOWS -- rows, cards, a feed, a document -- not by \
whether your own layout maths happens to overflow today: a fixed design size \
never overflows itself, and skipping the wheel on that reasoning ships an app \
that ignores every scroll gesture a person makes at it. The \
runtime sends `Event::Wheel(wheel-event)` for a mouse wheel, a trackpad, or a \
scroll gesture, with `dx` and `dy` in logical pixels (positive `dy` scrolls \
down, further into the list) already normalized across all three systems. Keep \
one scroll offset, add the delta, clamp it, and redraw:\n\n\
\u{20}\u{20}\u{20}\u{20}Some(types::Event::Wheel(w)) => {\n\
\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}// content_height is the height of everything you would draw;\n\
\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}// view_height is the region you draw it into.\n\
\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}let max = (content_height - view_height).max(0.0);\n\
\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}scroll = (scroll + w.dy).clamp(0.0, max);\n\
\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}dirty = true;\n\
\u{20}\u{20}\u{20}\u{20}}\n\n\
Then subtract `scroll` from every row's y when you draw it, and **subtract it \
again when you hit-test** -- the two must use the same number or clicks land on \
the wrong row the moment somebody scrolls.\n\n\
**Text views scroll by pixels too -- never round the offset to whole lines.** \
The natural way to draw a document is by line index, and the natural mistake \
is `first_line = scroll / line_height` with the remainder thrown away: every \
wheel tick then REPLACES a row of text instead of gliding it, which reads as \
a 90s terminal next to any real editor. Keep the offset in pixels and split \
it only at draw time:\n\n\
\u{20}\u{20}\u{20}\u{20}let first = (scroll / line_height) as usize; // which line starts on screen\n\
\u{20}\u{20}\u{20}\u{20}let within = scroll % line_height;\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}// how far INTO it we are\n\
\u{20}\u{20}\u{20}\u{20}let mut y = list_y - within;\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}// first line starts above the top\n\n\
Draw from `first` until y passes the bottom. A partly-visible line at the top \
and bottom is the smoothness; the clip region above trims them.\n\n\
**Clip the list region before you draw the rows.** Without it a row scrolled \
past the top paints over your header. Set the clip to the list's rectangle, \
draw every row including the partly-visible ones, then clear it:\n\n\
\u{20}\u{20}\u{20}\u{20}canvas2d::set_clip(canvas, list_x, list_y, list_w, list_h);\n\
\u{20}\u{20}\u{20}\u{20}// draw every row; the ones outside the rectangle are trimmed\n\
\u{20}\u{20}\u{20}\u{20}canvas2d::clear_clip(canvas);\n\n\
Do not try to skip out-of-view rows by hand instead. It works until rows have \
different heights, and then it cannot be done correctly at all.\n\n";

const PACKING_SECTION: &str = "\
## Packing\n\n\
`krate pack <built.wasm> --manifest manifest.toml --output app.krate` takes \
your development manifest as-is: inside a bundle the component is stored as \
`code.wasm`, and pack rewrites the bundle's copy of `entry` itself, leaving \
your file untouched. No second manifest is needed.\n\n\
## The verification run\n\n\
`check-app` (and `create`) run the app once with every capability granted and \
one argument, requiring exit 0. The argument is the bare word `quick` (not \
`--quick`), except a CLI app that declares `fs.read:` and no window is given a \
sample file path instead. Handle `quick` before any other argument parsing: on \
`quick`, do the real work once against a small built-in sample (or empty \
stdin), print what the app is holding, and exit 0. Never wait for input or open \
a window nobody will close. An app that parses arguments strictly and rejects \
the unknown `quick` fails here after building and packing correctly.\n\n\
**The headless run has a compute budget, and per-pixel work is what hits \
it.** Verification executes on a fuel meter, not a wall clock, so an \
expensive-but-correct render can exhaust it with no loop bug anywhere -- \
the failure says \"fuel budget\" and exit 4. If you are computing pixels \
(noise fields, gradients through `draw-pixels`), three habits keep you \
far from the ceiling, and they are the same habits that make the app fast \
for real: hoist per-column and per-row work out of the per-pixel loop, \
skip pixels that cannot contribute (fully transparent, off-screen), and \
keep the `quick` frame count SMALL. In quick mode `t` advances per frame, \
synthetic time -- 10 frames and 90 animate identically, but every frame \
spends fuel. Draw about 10 and break.\n\n\
**On `quick`, operate your own controls -- do not just print a snapshot.** \
The request names the things a person will do, and `quick` is where the app \
proves it can do them. A shopping list asked for \"add and remove items\" \
should add one and remove one, then report both; printing \
`items:5 remaining:2` describes a list without showing it can be changed, \
and nothing outside the app can tell the difference between working buttons \
and a picture of some. Measured: a shopping list did exactly this and was \
scored a failure while being, as far as anyone could tell, correct.\n\n\
So drive the verbs in the request and report their result:\n\n\
\u{20}\u{20}\u{20}\u{20}items:5      // after seeding\n\
\u{20}\u{20}\u{20}\u{20}added:1      // it added one\n\
\u{20}\u{20}\u{20}\u{20}removed:1    // and removed one\n\
\u{20}\u{20}\u{20}\u{20}saved:yes\n\n\
This is also the only evidence that clicking works at all: there is no \
scripted-input path, so an app that cannot exercise its own controls cannot \
show that they respond.\n\n\
**Every value you print must be read out of the app's own state, at the \
moment you print it.** Never write the numbers as literals. A generated \
countdown timer ended its quick run with:\n\n\
\u{20}\u{20}\u{20}\u{20}out.write(b\"duration:300\\nstarted:yes\\nreset:yes\\nremaining:297\\n\");\n\n\
Every line is a constant. That output is identical whether the timer works or \
whether the Start button is deleted outright -- so it is not a check, it is a \
picture of one, and it reads as passing while measuring nothing. It cost real \
debugging time: the hardcoded `started:yes` was taken as proof the button \
worked, and the hunt went looking in the runtime for a bug that was never \
there. Format the real fields (`timer.remaining_secs()`, \
`list.len()`, `if timer.running {...}`) so a broken app prints something \
different from a working one.\n\n\
**Do not let the last thing you drive undo the rest.** You print once, at the \
end, so the final state has to still show the work. A generated countdown \
timer exercised itself thoroughly -- started, ticked, paused, lengthened, \
shortened, reset -- and reset last, so it printed:\n\n\
\u{20}\u{20}\u{20}\u{20}duration:1500\n\
\u{20}\u{20}\u{20}\u{20}remaining:1500   // the full duration: it looks like it never ran\n\
\u{20}\u{20}\u{20}\u{20}elapsed:1\n\
\u{20}\u{20}\u{20}\u{20}ticks:1\n\
\u{20}\u{20}\u{20}\u{20}reset:yes\n\n\
Every line is true and the app is correct, but `remaining` equals the \
starting value, so the one number a person would check to see a timer \
counting says it did not. Put the undoing operations -- reset, clear, \
cancel, close -- in the middle and end on a state that shows the app \
working, or print the telling value where it is true (`remaining_at_pause`) \
as well as at the end.\n\n\
**Print one `key:value` per line, and make the keys mean something.** This is \
the only way anything outside the app can tell whether it did what was asked. \
`check-app` reads it, CI reads it, and a benchmark reads it. \"print something\" \
is not enough: an app that prints `ok` builds, runs, paints a frame, and proves \
nothing about whether it works.\n\n\
Print the state a person would look at to judge the app. A to-do list prints \
how many items it holds and how many are done; a tip calculator prints the tip \
and the total; a game prints the score, whether it is over, **and the \
position it is in** -- a board, a level, whose turn it is:\n\n\
\u{20}\u{20}\u{20}\u{20}items:5\n\
\u{20}\u{20}\u{20}\u{20}done:2\n\
\u{20}\u{20}\u{20}\u{20}saved:yes\n\n\
Lower-case keys, no spaces around the colon, one pair per line, numbers as \
bare digits. Seed enough state in the `quick` path that the numbers are \
interesting -- a to-do list that prints `items:0` has proved nothing either.\n\n\
**Seed at the scale the request describes.** If the person asked for \
something long, deep or busy, the `quick` path has to actually be long, \
deep or busy, or nothing it prints can show the behaviour they asked \
about. Measured: a log viewer asked to \"keep the newest line in view\" \
seeded 29 lines, which is fewer than fit on screen -- so it had nothing to \
scroll, printed `scrolls:0`, and could not demonstrate the one thing the \
request named. A long list means hundreds of rows, a big file means \
thousands of lines, a busy log means more lines than a window holds. \
Seeding is cheap; generate the rows in a loop rather than typing a \
handful.\n\n\
**Name the key after the plain noun for the thing, and print the number \
bare.** Whatever reads the output has to guess the name otherwise, and it \
guesses the ordinary one -- a tip calculator prints `bill` and `total`, a \
dice roller prints `die1`, `die2` and `total`, a countdown prints \
`remaining`. Reach for the word a person would use for that quantity, not \
the one your variable happens to be called. Measured: six of seven benchmark \
failures were apps that worked perfectly and were scored wrong because of a \
name --\n\n\
\u{20}\u{20}\u{20}\u{20}count:60          not  clicks:60\n\
\u{20}\u{20}\u{20}\u{20}height:178        not  height_cm:178\n\
\u{20}\u{20}\u{20}\u{20}marked:2          not  done-today:2\n\
\u{20}\u{20}\u{20}\u{20}password:hT7x...  not  length:32 with no password\n\
\u{20}\u{20}\u{20}\u{20}elapsed:140       not  elapsed:2:20.18\n\n\
Four rules that follow. Prefer the ordinary word for the quantity: a click \
counter prints `count` rather than `clicks`, a habit tracker prints `marked` \
rather than `done-today`. Put units in the value or leave them out, never in \
the key -- `height:178`, not `height_cm`. Print durations and amounts as \
bare numbers; `elapsed:2:20.18` cannot be compared to anything, so print \
`elapsed:140` and add a formatted `elapsed_text` beside it if it helps a \
person, and never put a currency symbol in a number -- `total:289.93`, not \
`total:$289.93`. If the app generates something -- a password, a colour, an \
id -- print the thing itself, not only facts about it.\n\n\
**Print the position, not only the result.** An outcome says what happened; \
the position says where things stand, and it is the thing a person looks at \
to judge whether the app works. Measured: a tic tac toe app played fourteen \
moves across two rounds and rejected two illegal ones, then printed only \
`winner`, `draws` and `rounds` -- never the board or whose turn it is. \
Everything it reported was true, and you still could not tell from the \
output whether the game had a board.\n\n\
So a game prints its board and whose turn it is; an editor prints the \
current text or its first line; a viewer prints which line is at the top. \
A grid can go on one line with a separator, and that is enough:\n\n\
\u{20}\u{20}\u{20}\u{20}board:X.O|.X.|O..\n\
\u{20}\u{20}\u{20}\u{20}turn:O\n\
\u{20}\u{20}\u{20}\u{20}moves:14\n\
\u{20}\u{20}\u{20}\u{20}winner:X\n\n\
**If you have a count, print the count, not `yes`.** A word like `yes` \
tells a reader the thing happened; a number tells them how much, and \
anything comparing the value can only work with the number. Measured: an \
app that wrapped 230 words into 18 lines printed `wrapped:yes`, which \
proves less than the `18` it already had. Prefer `wrapped:18`, \
`scrolled:1200`, `matched:2`. Keep `yes`/`no` for things that genuinely \
have no quantity -- `saved:yes` is right, because saving either happened or \
did not.\n\n\
**When a name is genuinely ambiguous, print both.** Extra lines cost \
nothing and no reader is confused by them, while a missing one is \
invisible. A search box can print `query` and `search`; a list can print \
`items` and `entries`. This is cheap insurance against the one thing you \
cannot know from the request -- what the reader on the other side decided \
to call it.\n";

/// Section 4: the GUI world interfaces, extracted from the WIT. A GUI app calls
/// these through the SDK's `gui` feature -- `krate::{ui,gfx,audio,speech}::*` --
/// beside the Phase 2 helpers of section 1.
pub(crate) fn gui_world_section() -> String {
    let mut out = String::from("\n---\n\n# 4. The GUI world: ui / gfx / audio / speech\n\n");
    out.push_str(
        "A windowed app reaches these through the SDK, the same crate a CLI app\n\
         uses, with its `gui` feature on:\n\n\
         ```toml\n\
         [dependencies]\n\
         krate = { path = \"<sdk>/crates/bindings-rust\", features = [\"gui\"] }\n\
         ```\n\n\
         Then the interfaces below are `krate::<package>::<interface>::<fn>`, e.g.\n\
         `krate::ui::window::create(\"Title\", size)`,\n\
         `krate::gfx::canvas2d::present(canvas)`, `krate::ui::events::wait(None)`.\n\
         Records live in each package's `types` module (`krate::ui::types::WindowSize`)\n\
         and are re-exported beside the functions that use them. Signatures are WIT,\n\
         so `list<u8>` is a Rust `Vec<u8>`/`&[u8]`, `result<t, e>` is `Result<T, E>`,\n\
         and kebab-case names become snake_case in Rust. The app implements\n\
         `krate::Guest` and ends with `krate::export!(Component);` -- no generated\n\
         `bindings` module of its own, no `mod bindings;`.\n\n\
         The `gui` feature is what makes the component declare the gui world, so a\n\
         windowed app MUST have it and a CLI app MUST NOT.\n\n\
         The shared Phase 2 helpers in section 1 (`krate::store::get(key)`,\n\
         `krate::random::bytes(count)`, `krate::fs`, `krate::net`) work unchanged in a\n\
         GUI app: the gui world imports everything the cli world does. The raw\n\
         bindings are still reachable as `krate::bindings::krate::<package>::...` when a\n\
         shape the helpers do not cover is needed. Every shipped GUI app under `apps/`\n\
         takes this path, so any of them is a model for the wiring.\n\n",
    );
    for (package, wit) in [
        ("gfx", GFX_WIT),
        ("ui", UI_WIT),
        ("audio", AUDIO_WIT),
        ("camera", CAMERA_WIT),
        ("speech", SPEECH_WIT),
    ] {
        out.push_str(&render_wit_interfaces(package, wit));
    }
    out.push_str(
        "\n## The shared packages, exact shapes\n\n\
         The same modules earlier sections describe in prose, but as the exact \
         interfaces the bindings expose -- complete, so there is never a reason \
         to open a bindings file to check a name or a type. Prefer the SDK helpers \
         of section 1; the raw form is `krate::bindings::krate::<package>::<interface>::<fn>`.\n\n",
    );
    for (package, wit) in [
        ("fs", FS_WIT),
        ("io", IO_WIT),
        ("locale", LOCALE_WIT),
        ("net", NET_WIT),
        ("random", RANDOM_WIT),
        ("store", STORE_WIT),
        ("time", TIME_WIT),
    ] {
        out.push_str(&render_wit_interfaces(package, wit));
    }
    out.push_str(
        "\n## Showing a camera feed\n\n\
         A live preview is a poll in the event loop, not a callback. Open once, \
         start once, then read a frame each time round and draw whatever came \
         back:\n\n\
         \u{20}\u{20}\u{20}\u{20}let id = camera::capture::open(\"\", &config)?;  // \"\" = default camera\n\
         \u{20}\u{20}\u{20}\u{20}camera::capture::start(id)?;                  // the indicator light comes on here\n\
         \u{20}\u{20}\u{20}\u{20}// ... each time round the loop:\n\
         \u{20}\u{20}\u{20}\u{20}if let Ok(Some(frame)) = camera::capture::read(id) {\n\
         \u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}last = Some(frame);       // keep it: read() gives each frame once\n\
         \u{20}\u{20}\u{20}\u{20}}\n\
         \u{20}\u{20}\u{20}\u{20}if let Some(f) = &last {\n\
         \u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}// f.width and f.height, NOT the size you asked for.\n\
         \u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}\u{20}canvas2d::draw_pixels(canvas, area, f.width, f.height, &f.bytes)?;\n\
         \u{20}\u{20}\u{20}\u{20}}\n\n\
         Five things that decide whether this works:\n\n\
         **`read` returns `None` constantly, and that is normal.** It means no \
         new frame since you last asked, which happens whenever your loop is \
         faster than the camera. Keep the last frame and redraw it; an app that \
         draws only when `read` returns `Some` flickers between the picture and \
         a blank rectangle.\n\n\
         **Wake up often enough to see frames.** Use \
         `events::wait(Some(16))` while the camera is running, the same way a \
         network poll does it. `events::wait(None)` blocks until somebody \
         clicks, so the preview freezes on the first frame.\n\n\
         **Draw at `frame.width` and `frame.height`, never at the size you \
         asked for.** A camera opens at its nearest supported mode: ask a Mac \
         for 640x480 and you get 1920x1080. Every frame carries its own size \
         for exactly this reason, so the numbers cannot disagree with the \
         bytes. Reading a size once at startup and reusing it is the trap -- \
         the true size is not known until the first frame arrives, so an app \
         that did that laid 1080p bytes out as 480p and showed a black window \
         with the camera light on. `info(id)` exists for sizing a viewfinder \
         before frames start; the frame itself is what you draw with.\n\n\
         **The bytes are already the format `draw_pixels` takes**: straight- \
         alpha RGBA, `width * height * 4`, top-left first. No conversion.\n\n\
         **`stop` when the preview is hidden, and `close` on the way out.** The \
         indicator light is wired to the hardware, so a person can see whether \
         an app that says it stopped looking actually did. A photo button is \
         just the last frame you were already holding -- there is no separate \
         capture call, and taking a still does not need a second stream.\n\n\
         Declare `camera.capture` in the manifest, required if the app IS the \
         camera. It is never granted by default: the person is asked, and on \
         macOS the system asks a second time on its own. If `open` returns \
         `system-denied` rather than `permission-denied`, that second wall is \
         the one blocking -- say so plainly, because the fix is in system \
         settings and no amount of clicking inside your app will help.\n\n\
         ## Never guess how wide text is -- measure it\n\n\
         `canvas2d::measure_text(canvas, text, font_size)` returns `width`, \
         `height`, `ascent`, and `descent` for the run `draw_text` is about to \
         draw. Use it any time a position depends on the size of text: \
         centring a label, right-aligning a number, placing a caret after \
         what has been typed, sizing a card or a pill around its own text, or \
         stacking lines of a paragraph.\n\n\
         **Do not write a `text_width` helper that multiplies character count \
         by a constant.** It is wrong, not approximate. The face is \
         proportional -- `i` and `W` differ about four times in real width -- \
         so `\"iiii\"` and `\"WWWW\"` get the same made-up answer while the \
         drawn pixels differ several times over. That single mistake is why \
         labels are not really centred, captions overflow their cards, and \
         carets sit beside the text instead of after it. The host already \
         knows the true number; ask for it.\n\n\
         \u{20}\u{20}\u{20}\u{20}// centre a label in a box\n\
         \u{20}\u{20}\u{20}\u{20}let m = canvas2d::measure_text(canvas, label, 17.0)?;\n\
         \u{20}\u{20}\u{20}\u{20}let x = box_x + (box_w - m.width) * 0.5;\n\n\
         \u{20}\u{20}\u{20}\u{20}// a caret sitting just after the typed text\n\
         \u{20}\u{20}\u{20}\u{20}let caret_x = text_x + canvas2d::measure_text(canvas, typed, 16.0)?.width;\n\n\
         `draw_text` takes a **baseline** as its origin, which is what `ascent` \
         is for: to put a run's top edge at `y`, draw it at `y + m.ascent`; to \
         centre it vertically in a box of height `h`, draw at \
         `y + (h - m.height) * 0.5 + m.ascent`. Stack paragraph lines by \
         `m.height`.\n\n\
         The measurement is single-line and unwrapped, because `draw_text` is \
         too. To wrap a paragraph, measure words and break the lines yourself.\n\n\
         Start from the closest example in section 5 rather than these signatures \
         alone -- the samples show the call order (bind a canvas, draw, present) that \
         the signatures do not.\n",
    );
    out
}

/// Extract `interface { func... }` shapes from one WIT package into a compact
/// Markdown list. A deliberately small parser: it reads interface headers and
/// function signatures line by line. It does not resolve types -- the goal is an
/// accurate index of what exists and its shape, not a type-checked reference.
fn render_wit_interfaces(package: &str, wit: &str) -> String {
    let mut out = format!("## `{package}`\n\n");
    let mut current_interface: Option<String> = None;
    let mut depth: i32 = 0;
    let mut wrote_any = false;
    // When a function declaration spans several lines (the speech interface
    // wraps its parameters), accumulate them until the terminating `;`.
    let mut pending: Option<String> = None;

    for raw in wit.lines() {
        let line = raw.trim();

        // Continuing a multi-line function signature: keep appending until the
        // declaration ends at a semicolon.
        if let Some(mut acc) = pending.take() {
            acc.push(' ');
            acc.push_str(line);
            if line.contains(';') {
                let iface = current_interface.clone().unwrap_or_default();
                out.push_str(&format!("- `{iface}::{}`\n", normalize_wit_signature(&acc)));
                wrote_any = true;
            } else {
                pending = Some(acc);
            }
            continue;
        }

        // Track brace depth so we only read function declarations that sit
        // directly inside an interface body, not inside a record or variant.
        let opens = line.matches('{').count() as i32;
        let closes = line.matches('}').count() as i32;

        if let Some(name) = line.strip_prefix("interface ") {
            let name = name.trim_end_matches(" {").trim_end_matches('{').trim();
            current_interface = Some(name.to_string());
            depth = opens - closes;
            continue;
        }

        // A function declaration inside an interface: `name: func(...) -> ...;`
        // or `name: async func(...) ...`. Only at one level deep in an
        // interface (records/variants nest deeper and are skipped).
        if current_interface.is_some() && depth == 1 {
            if let Some((sig_name, rest)) = line.split_once(':') {
                let rest = rest.trim();
                if rest.starts_with("func") || rest.starts_with("async func") {
                    let acc = format!("{}: {rest}", sig_name.trim());
                    if line.contains(';') {
                        let iface = current_interface.clone().unwrap_or_default();
                        out.push_str(&format!("- `{iface}::{}`\n", normalize_wit_signature(&acc)));
                        wrote_any = true;
                    } else {
                        // Multi-line: the parameters wrap onto following lines.
                        pending = Some(acc);
                    }
                    continue;
                }
            }
        }

        depth += opens - closes;
        if depth <= 0 {
            current_interface = None;
            depth = 0;
        }
    }

    if !wrote_any {
        out.push_str("_(no callable functions)_\n");
    }
    out.push('\n');
    out
}

/// Tidy a WIT function signature onto one line: collapse all internal
/// whitespace (so a wrapped multi-line declaration reads as one line) and drop
/// the trailing semicolon.
fn normalize_wit_signature(sig: &str) -> String {
    let joined = sig.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.trim_end_matches(';').trim().to_string()
}

/// Section 5: an index of the shipped example apps. The single best teacher --
/// each app is proven working (it ships and passes CI), so the agent reads the
/// closest one and adapts real no_std code rather than writing blind.
fn example_index_section(app_dir: &Path) -> String {
    example_index_section_for(find_apps_dir(app_dir))
}

/// The section body, given an already-resolved apps tree.
///
/// Split out so the no-tree branch -- the one a person who installed a release
/// actually gets -- can be tested. Resolving inside made that untestable here:
/// `find_apps_dir` falls back to the workspace this binary was built in, which
/// always exists on a development machine and never exists on a user's.
fn example_index_section_for(apps_dir: Option<std::path::PathBuf>) -> String {
    let mut out = String::from("\n---\n\n# 5. A complete worked example\n\n");
    out.push_str(
        "This is a whole working GUI app, inlined rather than referenced, because \
         adapting proven code beats writing the `#![no_std]` and `krate:*` discipline \
         from a blank page. Copy its shape: the imports, the panic-free style, the \
         event loop, the redraw-when-dirty pattern.\n\n",
    );
    out.push_str(WORKED_EXAMPLE);
    out.push('\n');

    // The index of every shipped app is only useful when those files are
    // actually on this machine. Printing paths that do not exist is worse than
    // printing nothing: an agent told to read `apps/krate-paint/src/lib.rs`
    // goes looking for it, and `find /` on a machine without the repo is how a
    // two-minute authoring run became an eight-minute one on Windows.
    let Some(apps_dir) = apps_dir else {
        out.push_str(
            "\n## Other examples\n\nKrate ships around thirty more example apps, but \
             their source is **not on this machine** -- it lives in the Krate \
             repository. Do not go looking for an `apps/` directory and do not search \
             the filesystem for one. Everything you need to write this app is in this \
             file: the example above, the API reference in section 1, and the rules in \
             section 3.\n",
        );
        return out;
    };

    let mut examples = collect_examples(&apps_dir);
    examples.sort_by(|a, b| a.name.cmp(&b.name));

    out.push_str("\n## Other examples on this machine\n\n");
    out.push_str(&format!(
        "These are readable at `{}`. Find the row closest to your request and read \
         that app's `src/lib.rs` and `manifest.toml`.\n\n",
        apps_dir.display()
    ));
    out.push_str("| app | kind | capabilities | what it shows |\n");
    out.push_str("|---|---|---|---|\n");
    for ex in &examples {
        out.push_str(&format!(
            "| `{}` | {} | {} | {} |\n",
            ex.name,
            ex.kind,
            if ex.caps.is_empty() {
                "(defaults only)".to_string()
            } else {
                ex.caps.join(", ")
            },
            ex.shape,
        ));
    }
    out.push('\n');
    out
}

/// A whole small GUI app, carried in the pack itself.
///
/// Every other example lives under `apps/` in the repository, which a person who
/// installed a release does not have. Naming those paths sent the agent hunting
/// the filesystem for them. This one is always present, so there is real working
/// code to adapt no matter where the pack is generated.
const WORKED_EXAMPLE: &str = r####"### `src/lib.rs`

```rust
#![no_std]

// The SDK with its `gui` feature: `krate::ui` and `krate::gfx` are the gui
// world, `krate::bindings::krate::io` the Phase 2 interface underneath. With
// its `std` feature off it also owns the allocator, the panic handler and the
// memory intrinsics this `no_std` guest needs; nothing here has to link it.
use krate::bindings::krate::io::{args, stdio};
use krate::gfx::{canvas2d, types as gfx};
use krate::ui::{events, tree, types, window};

// Widget ids are yours to choose. Keep them as constants: the tree refers to
// them and so does `canvas2d::bind`.
const ROOT_ID: u64 = 1;
const CANVAS_ID: u64 = 2;

const WIDTH: f32 = 420.0;
const HEIGHT: f32 = 320.0;

struct Component;

/// The button rectangle, defined once. Drawing and hit-testing both call this,
/// so they cannot disagree about where the button is.
fn button_rect(width: f32, height: f32) -> gfx::Rect {
    gfx::Rect { x: width / 2.0 - 60.0, y: height - 80.0, width: 120.0, height: 40.0 }
}

fn rgb(r: f32, g: f32, b: f32) -> gfx::Color {
    gfx::Color { r, g, b, a: 1.0 }
}

impl krate::Guest for Component {
    // The world exports `run: func() -> s32`. No arguments, no Result: read
    // arguments with `args::raw()` and return 0 for success.
    fn run() -> i32 {
        // check-app runs every app once with the bare word `quick`, and kills
        // it after 60 seconds. `args::raw()` is one string, arguments
        // separated by newlines.
        let raw = args::raw();
        let quick = raw
            .as_bytes()
            .split(|byte| *byte == b'\n')
            .any(|arg| arg == b"quick");

        let size = types::WindowSize { width: WIDTH as u32, height: HEIGHT as u32 };
        let Ok(win) = window::create("Counter", size) else { return 30 };
        if window::show(win).is_err() {
            return 31;
        }
        // A window has no widgets until you build the tree.
        if tree::set_root(win, &node(ROOT_ID, None, types::WidgetKind::Stack)).is_err()
            || tree::upsert_node(
                win,
                &node(CANVAS_ID, Some(ROOT_ID), types::WidgetKind::Canvas),
            )
            .is_err()
        {
            let _ = window::close(win);
            return 32;
        }
        let Ok(canvas) = canvas2d::bind(win, CANVAS_ID) else {
            let _ = window::close(win);
            return 33;
        };

        let mut count: i32 = 0;
        let mut dirty = true;
        // Wait in short rounds rather than blocking forever or spinning.
        //
        // This is the shape that passes the usability stage, and getting it
        // wrong is the most common way a finished app fails its last check.
        // `wait(None)` blocks until an event arrives, so a headless run hangs
        // and is killed at 60 seconds. `poll()` never waits, so the loop spins
        // a core and a quick run ends before the checker can click anything.
        // A timeout does both jobs: idle costs nothing, and a quick run gives
        // the checker its ten seconds and then exits on its own.
        const ROUND_MILLIS: u32 = 33;
        const QUICK_IDLE_ROUNDS: u32 = 300; // ~10 seconds of quiet
        let mut idle: u32 = 0;

        loop {
            if dirty {
                let Ok(size) = canvas2d::canvas_size(canvas) else { break };
                canvas2d::clear(canvas, rgb(0.11, 0.12, 0.15)).ok();

                let mut label = [0u8; 12];
                let text = format_int(count, &mut label);
                canvas2d::draw_text(
                    canvas,
                    text,
                    gfx::Point { x: size.width / 2.0 - 14.0, y: size.height / 2.0 },
                    48.0,
                    rgb(0.93, 0.94, 0.96),
                )
                .ok();

                let b = button_rect(size.width, size.height);
                canvas2d::fill_rect(canvas, b, rgb(0.22, 0.45, 0.85)).ok();
                canvas2d::draw_text(
                    canvas,
                    "Add one",
                    gfx::Point { x: b.x + 20.0, y: b.y + 26.0 },
                    16.0,
                    rgb(1.0, 1.0, 1.0),
                )
                .ok();

                canvas2d::present(canvas).ok();
                dirty = false;
            }

            // One round: wait up to ROUND_MILLIS for an event. An interactive
            // run sits idle at no cost; a quick run counts the quiet rounds
            // and exits on its own after about ten seconds of nothing.
            let event = events::wait(Some(ROUND_MILLIS));
            if quick {
                if event.is_none() {
                    idle += 1;
                    if idle > QUICK_IDLE_ROUNDS {
                        break;
                    }
                } else {
                    idle = 0;
                }
            }

            match event {
                // Always handle this. It is what the window's close button and
                // Ctrl-C both send; an app that ignores it cannot be closed.
                Some(types::Event::CloseRequested(_)) => break,
                // One Pointer event covers press and release; check `pressed`.
                Some(types::Event::Pointer(p)) if p.pressed => {
                    if let Ok(size) = canvas2d::canvas_size(canvas) {
                        let b = button_rect(size.width, size.height);
                        if p.x >= b.x && p.x <= b.x + b.width
                            && p.y >= b.y && p.y <= b.y + b.height
                        {
                            count += 1;
                            dirty = true;
                        }
                    }
                }
                Some(types::Event::Resized(_)) => dirty = true,
                _ => {}
            }
        }

        if quick {
            let out = stdio::stdout();
            let _ = out.write(b"counter: window ran\n");
        }
        let _ = window::close(win);
        0
    }
}

/// Integers to text without `alloc` or `format!`.
fn format_int(mut value: i32, buffer: &mut [u8; 12]) -> &str {
    let negative = value < 0;
    let mut at = buffer.len();
    if value == 0 {
        at -= 1;
        buffer[at] = b'0';
    }
    while value != 0 {
        at -= 1;
        buffer[at] = b'0' + (value % 10).unsigned_abs() as u8;
        value /= 10;
    }
    if negative {
        at -= 1;
        buffer[at] = b'-';
    }
    core::str::from_utf8(&buffer[at..]).unwrap_or("0")
}

/// One widget node with the default style.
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
            // `text` inks the label (K-402), `place` positions the widget in
            // its parent (K-410), and `box` paints its background, border and
            // corners. `None` on all three is the host's own look, which is
            // what this example wants.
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

### `manifest.toml`

**Keep the world the starter chose.** The skeleton you were handed already
declares the right world for this request -- `krate:app/gui@0.2.0` for an app
with a window, `krate:app/cli@0.1.0` for a command-line tool that prints and
exits (check `KRATE_APP_KIND`, or the `world =` line already in the manifest).
Do not change it to match this example: a request for "a command-line tool"
built as a window app fails the checks over and over, because a window must
stay open and a CLI must exit. The example below happens to be a GUI app;
a CLI manifest is identical except `world = "krate:app/cli@0.1.0"` and no
`ui.window` capability.

```toml
[app]
id = "dev.krate.counter"
name = "Counter"
version = "0.1.0"
entry = "target/wasm32-wasip1/release/counter.wasm"
world = "krate:app/gui@0.2.0"

[[capabilities]]
cap = "ui.window:create"
rationale = "Open the counter window"
required = true

[[capabilities]]
cap = "io.stdout"
rationale = "Report the count on a quick run"
required = true

[[capabilities]]
cap = "io.args"
rationale = "Read the quick-run flag used by automated checks"
required = true
```
"####;

/// One row of the example index.
struct Example {
    name: String,
    /// "GUI" or "CLI", from the app's world.
    kind: &'static str,
    /// The non-default capabilities it declares, by name.
    caps: Vec<String>,
    /// A one-line description of the app's shape.
    shape: String,
}

fn collect_examples(apps_dir: &Path) -> Vec<Example> {
    let mut examples = Vec::new();
    let Ok(entries) = std::fs::read_dir(apps_dir) else {
        return examples;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let manifest_path = dir.join("manifest.toml");
        let lib_path = dir.join("src/lib.rs");
        if !manifest_path.exists() || !lib_path.exists() {
            continue;
        }
        let Ok(manifest) = krate_manifest::Manifest::parse_file(&manifest_path) else {
            continue;
        };
        let name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let kind = if manifest
            .capabilities
            .iter()
            .any(|c| c.cap.starts_with("ui.window"))
        {
            "GUI"
        } else {
            "CLI"
        };
        let caps: Vec<String> = manifest
            .capabilities
            .iter()
            .map(|c| format!("`{}`", c.cap))
            .collect();
        let shape = app_shape(&name, &lib_path);
        examples.push(Example {
            name,
            kind,
            caps,
            shape,
        });
    }
    examples
}

/// A one-line shape for an app. Prefers the app's own `//!` doc header when it
/// is descriptive; otherwise falls back to a curated line by name, and finally
/// to a generic note. The curated map keeps the index readable for apps whose
/// header is the no_std boilerplate rather than a description.
fn app_shape(name: &str, lib_path: &Path) -> String {
    if let Some(curated) = curated_shape(name) {
        return curated.to_string();
    }
    if let Ok(source) = std::fs::read_to_string(lib_path) {
        for line in source.lines().take(6) {
            let trimmed = line.trim();
            if let Some(doc) = trimmed.strip_prefix("//!") {
                let doc = doc.trim();
                // Skip the no_std boilerplate header some apps lead with.
                if !doc.is_empty() && !doc.to_lowercase().contains("no_std") {
                    return doc.trim_end_matches('.').to_string();
                }
            }
        }
    }
    String::from("a Krate app")
}

/// Curated one-liners for the apps most useful as starting points. Keyed by
/// directory name. Falls through to the doc-header heuristic for anything not
/// listed, so a new app appears in the index the day it is added.
fn curated_shape(name: &str) -> Option<&'static str> {
    Some(match name {
        "krate-notes" => "GUI list + local save; the flagship, 7 capabilities",
        "krate-checklist" => "GUI checkbox list that saves; the simplest GUI+store shape",
        "krate-contacts" => "GUI over a real SQL database (no_std)",
        "krate-keyvault" => "GUI key-value store over store.kv (persistence)",
        "krate-clip" => "GUI using the clipboard",
        "krate-paint" => "GUI freehand canvas drawing",
        "krate-chart" => "GUI drawing a chart on a canvas",
        "krate-nova" => "GUI canvas game: fills, circles, gradients (no sprites)",
        "krate-nova2" => "GUI canvas game with textured sprites and image assets",
        "krate-bounce" => "GUI canvas game, the smallest playable loop",
        "krate-cubes" => "GUI animated canvas, no input",
        "krate-tidy" => "GUI folder tidier: pick-is-the-grant, zero fs capabilities (no_std)",
        "krate-gram" => {
            "GUI photo feed: canvas-size layout, momentum scroll, springs, shadows (no_std)"
        }
        "krate-spriteproof" => "GUI sprite-drawing proof, the draw-sprite pipeline",
        "krate-hello-gui" => "the smallest GUI app: one window, one label",
        "krate-gpu-probe" => "GUI drawing with its own GPU (krate:gpu): one lit cube, and every check",
        "krate-longlight" => {
            "GUI 3D game on krate:gpu: sky, ray-marched clouds, cascaded shadows, PBR, bloom (no_std)"
        }
        "krate-hollow" => {
            "GUI 3D first-person game on scene3d: mouse-look, touch thumbs, fog, a chaser (no_std)"
        }
        "krate-drift" => "GUI 3D racing game on scene3d, third person behind the car (no_std)",
        "krate-fetch" => "GUI that fetches over the network and shows the result",
        "krate-cat" => "CLI that reads files and prints them (no_std)",
        "krate-curl" => "CLI that fetches a URL over the network (no_std)",
        "krate-clock" => "CLI that prints the time (no_std)",
        "krate-diceroll" => "CLI using rand via the getrandom backend (no_std)",
        _ => return None,
    })
}

/// Find the `apps/` directory by walking up from the app dir to a workspace
/// root. The generated app usually lives in a temp dir far from the repo, so we
/// also try the workspace root of this binary's own crate.
fn find_apps_dir(app_dir: &Path) -> Option<std::path::PathBuf> {
    // Walk up from the app dir first: a `krate create --work-dir` inside the
    // repo will find the sibling apps tree this way.
    let mut current = Some(app_dir);
    while let Some(dir) = current {
        let candidate = dir.join("apps");
        if candidate.join("krate-notes").join("manifest.toml").exists() {
            return Some(candidate);
        }
        current = dir.parent();
    }
    // Fall back to the workspace this binary was built in, so the pack still
    // carries the index when the app dir is a temp dir outside the repo.
    let build_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let candidate = build_root.join("apps");
    if candidate.join("krate-notes").join("manifest.toml").exists() {
        return Some(candidate);
    }
    None
}

/// The essentials of the pack, assembled for INLINING into the prompt.
///
/// The study measured 4 to 11 minutes of every build spent on the agent
/// reading the pack and hunting examples through its own file tools. The
/// EXAMPLE.rs pre-pick cut the hunting; this cuts the reading round-trips to
/// zero for everything except exact SDK signatures: the design patterns, the
/// backend and shared-store shapes, the no_std rules, the capability
/// catalog, and the picked example's full source ride inside the prompt
/// itself. Everything here is the same generated text the pack carries, so
/// nothing can drift.
#[cfg(test)]
pub fn inline_essentials(request: &str) -> String {
    inline_essentials_for(request, closest_example(request))
}

/// The essentials with a chosen model app inlined: the starter the plan
/// picked and the build seeded, when there is one. Inlining the keyword
/// match instead put the 2D Breakout beside a seeded 3D starter, two models
/// pulling one build in two directions (K-1412).
pub fn inline_essentials_for(request: &str, example: &EmbeddedExample) -> String {
    let mut out = String::new();
    out.push_str(
        "

---

THE ESSENTIALS, INLINED. Everything below is authoritative and          identical to the pack on disk -- do not re-read it from files.
",
    );
    out.push_str(&capability_catalog_section());
    out.push_str(DESIGN_PATTERNS_SECTION);
    // What the app should LOOK like.
    //
    // This was written into the pack on disk and into `krate krate-mode`,
    // and left out of here -- so the one path that writes apps for people
    // who never see a prompt, the hosted AI behind Krate Studio in a
    // browser, was the single path that never received it. Every rule about
    // not looking generated (tool versus piece, the seven tells, the
    // spacing and weight numbers) was written for an audience that could
    // not read it, because the author is told a few lines later not to open
    // the pack on disk.
    //
    // It is ~2,200 tokens against a ~22,000-token prompt that is cached
    // after the first round, so it costs about a penny a build.
    out.push_str(APP_DESIGN_SECTION);
    out.push_str(BACKEND_CLIENT_SECTION);
    out.push_str(SENSES_SECTION);
    // Game feel rides the prompt only when the request smells like a game;
    // for everything else it is dead weight. The pack on disk always carries
    // it, so a mis-detected game still finds it in section 2f there.
    let lower = request.to_lowercase();
    if [
        "game",
        "arcade",
        "platform",
        "shooter",
        "puzzle",
        "snake",
        "tetris",
        "breakout",
        "pong",
        "invader",
        "climber",
        "runner",
        "jump",
        "maze",
        "asteroid",
        "flappy",
        "granny",
        "horror",
        "roblox",
        "obby",
        "minecraft",
        "fps",
        "racing",
        "3d",
    ]
    .iter()
    .any(|w| lower.contains(w))
    {
        out.push_str(GAME_FEEL_SECTION);
    }
    out.push_str(NO_STD_SECTION);
    out.push_str(GPU_SECTION);
    out.push_str(WINDOW_LAYOUT_SECTION);
    out.push_str(PACKING_SECTION);
    out.push_str(&format!(
        "
---

# Your model app, inlined: `{}` ({})

         Adapt this proven, working code -- do not write the no_std/krate:*          discipline from a blank page.

### manifest.toml

```toml
{}
```

         ### src/lib.rs

```rust
{}
```
",
        example.name, example.shows, example.manifest, example.lib,
    ));
    out
}

/// One shipped example, carried inside the binary.
///
/// The pack's example index points at `apps/` -- which exists only in a repo
/// checkout. On an installed Krate the agent had exactly one worked example
/// and no model for a game, a database app, a fetch app, or a timer, and the
/// prompt's "find the closest example" sent it hunting a directory that is
/// not there. These five cover the shapes people actually ask for; Krate
/// picks the closest one for the request and writes it into the workspace as
/// `EXAMPLE.rs`, so the agent's model app costs one read on any machine.
pub struct EmbeddedExample {
    pub name: &'static str,
    /// What this example is the model FOR, in the prompt's own words.
    pub shows: &'static str,
    keywords: &'static [&'static str],
    pub lib: &'static str,
    pub manifest: &'static str,
    /// The example's primary task (`krate-check.toml`), when the shipped app
    /// has one. Seeded with the example, or check-app on a workspace that
    /// started from it says "completes its task: not checked" (K-1533).
    pub task: Option<&'static str>,
}

pub const EMBEDDED_EXAMPLES: &[EmbeddedExample] = &[
    EmbeddedExample {
        name: "krate-bounce",
        shows: "a canvas game: its own event loop, key-held movement, collision, redraw pacing",
        keywords: &[
            "game",
            "ball",
            "arcade",
            "jump",
            "physics",
            "gravity",
            "breaker",
            "snake",
            "runner",
            "platform",
            "shoot",
            "invader",
            "tetris",
            "pong",
            "maze",
            "play",
            "score",
            "enemy",
            "level",
            "animate",
            "animation",
            "particle",
            "draw",
            "paint",
            "flappy",
            "brick",
        ],
        lib: include_str!("../../../apps/krate-bounce/src/lib.rs"),
        manifest: include_str!("../../../apps/krate-bounce/manifest.toml"),
        task: None,
    },
    EmbeddedExample {
        name: "krate-checklist",
        shows: "a list app that saves: widget tree, text input, buttons, store.kv persistence",
        // Wide on purpose: this archetype (widgets + input + state +
        // persistence) is the working shape under most form-and-numbers
        // asks too -- tallies, splitters, rate cards, counters -- and it
        // is the model-starter (K-205) for all of them.
        keywords: &[
            "list",
            "todo",
            "task",
            "check",
            "track",
            "habit",
            "note",
            "item",
            "grocery",
            "shopping",
            "journal",
            "log",
            "streak",
            "goal",
            "plan",
            "remember",
            "save",
            "share",
            "family",
            "wife",
            "husband",
            "partner",
            "roommate",
            "together",
            "tally",
            "count",
            "total",
            "tip",
            "split",
            "calculat",
            "rate card",
            "score",
            "point",
            "tracker",
            "form",
            "entry",
            "entries",
            "vote",
            "poll",
            "tap",
            "click to add",
        ],
        lib: include_str!("../../../apps/krate-checklist/src/lib.rs"),
        manifest: include_str!("../../../apps/krate-checklist/manifest.toml"),
        task: None,
    },
    EmbeddedExample {
        name: "krate-contacts",
        shows: "records in a real database: store.sql schema, insert, query, list and detail views",
        keywords: &[
            "database",
            "record",
            "contact",
            "crm",
            "inventory",
            "catalog",
            "sql",
            "address",
            "customer",
            "collection",
            "library",
            "expense",
            "budget",
        ],
        lib: include_str!("../../../apps/krate-contacts/src/lib.rs"),
        manifest: include_str!("../../../apps/krate-contacts/manifest.toml"),
        task: Some(include_str!("../../../apps/krate-contacts/krate-check.toml")),
    },
    EmbeddedExample {
        name: "krate-fetch",
        shows: "a live request without freezing the window: net::begin, then poll each frame, drawing the last known state meanwhile",
        keywords: &[
            "fetch",
            "api",
            "weather",
            "news",
            "internet",
            "http",
            "online",
            "quote",
            "stock",
            "crypto",
            "price",
            "feed",
            "download",
            "search",
            "lookup",
            "currency",
            "exchange",
            "convert",
            "live rate",
            "live data",
        ],
        lib: include_str!("../../../apps/krate-fetch/src/lib.rs"),
        manifest: include_str!("../../../apps/krate-fetch/manifest.toml"),
        task: None,
    },
    EmbeddedExample {
        name: "krate-focus",
        shows: "a timer: the wait(timeout) clock loop, time.monotonic pacing, start/pause/reset",
        keywords: &[
            "timer",
            "pomodoro",
            "clock",
            "countdown",
            "stopwatch",
            "alarm",
            "session",
            "focus",
            "break",
            "interval",
            "minute",
            "remind",
        ],
        lib: include_str!("../../../apps/krate-focus/src/lib.rs"),
        manifest: include_str!("../../../apps/krate-focus/manifest.toml"),
        task: None,
    },
    // Last on purpose: a tie on keywords goes to the later entry, so "a
    // minecraft style game" (one hit here, "game" one hit on krate-bounce)
    // starts in 3D, as the genre says (K-1412).
    EmbeddedExample {
        name: "krate-hollow",
        shows: "a 3D game on scene3d, first person (third person on V): mouse-look with pointer capture, WASD and touch thumbs, a grid level with collision, fog and a dark low-poly look, a chaser that hunts by path, a HUD over the scene -- the shape for any 3D game (horror, FPS, Minecraft- or Roblox-style, exploring)",
        // Game words only: "explore", "driving" or a bare "3d" also name a
        // file explorer, a mileage log and a 3D-printer queue.
        keywords: &[
            "3d game",
            "3d world",
            "in 3d",
            "3d maze",
            "first person",
            "first-person",
            "third person",
            "third-person",
            "fps",
            "horror",
            "scary",
            "creepy",
            "haunted",
            "granny",
            "slender",
            "five nights",
            "freddy",
            "backrooms",
            "roblox",
            "obby",
            "minecraft",
            "voxel",
            "doom",
            "counter-strike",
            "call of duty",
            "zombie",
            "survival",
            "open world",
            "gta",
            "dungeon",
            "walk around",
            "racing",
            "kart",
        ],
        lib: include_str!("../../../apps/krate-hollow/src/lib.rs"),
        manifest: include_str!("../../../apps/krate-hollow/manifest.toml"),
        task: None,
    },
];

/// The embedded example closest to a request, by keyword hits. Ties and
/// no-hits fall to the checklist: a list that saves is the most common shape
/// asked for, and its tree/input/persist trio transfers to almost anything.
/// An embedded example by its exact name -- how the plan step's chosen
/// shape (the MODEL's pick, the system) resolves to a starter. Keyword
/// matching below stays only as the fallback for a bare `krate create`
/// that never ran a plan.
pub fn example_by_name(name: &str) -> Option<&'static EmbeddedExample> {
    EMBEDDED_EXAMPLES.iter().find(|ex| ex.name == name)
}

/// The shape menu the plan prompt offers, generated from the same list the
/// seeding reads, so the two can never drift.
pub fn shape_menu() -> String {
    EMBEDDED_EXAMPLES
        .iter()
        .map(|ex| format!("  {} -- {}", ex.name, ex.shows))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The closest example ONLY when the request actually hit one of its
/// keywords. The seeding decision needs confidence; the unconditional
/// fallback below is fine for a reference file but wrong as a starting
/// src/lib.rs.
pub fn closest_example_matched(request: &str) -> Option<&'static EmbeddedExample> {
    let lower = request.to_lowercase();
    EMBEDDED_EXAMPLES
        .iter()
        .max_by_key(|ex| ex.keywords.iter().filter(|k| lower.contains(**k)).count())
        .filter(|ex| ex.keywords.iter().any(|k| lower.contains(*k)))
}

pub fn closest_example(request: &str) -> &'static EmbeddedExample {
    let lower = request.to_lowercase();
    EMBEDDED_EXAMPLES
        .iter()
        .max_by_key(|ex| ex.keywords.iter().filter(|k| lower.contains(**k)).count())
        .filter(|ex| ex.keywords.iter().any(|k| lower.contains(*k)))
        .unwrap_or(&EMBEDDED_EXAMPLES[1])
}

#[cfg(test)]
mod tests {
    /// The plan may only promise what an app can actually declare.
    ///
    /// Before this the plan step had never seen the capability list, so its
    /// "needs" were free text -- it could promise a calendar or a background
    /// service, and the build would then declare something else or nothing.
    /// The list comes from the same manifest code the packer enforces, so a
    /// capability added or removed there cannot leave the plan behind.
    #[test]
    fn a_plan_may_only_promise_capabilities_that_exist() {
        let names = super::plan_capability_names();
        assert!(!names.is_empty(), "the plan needs a list to choose from");

        // Real, declarable capabilities are offered.
        for expected in ["fs.read", "net.connect", "store.kv", "ui.notify"] {
            assert!(
                names.contains(expected),
                "{expected} is declarable, so a plan must be able to name it: {names}"
            );
        }

        // Default-granted ones are NOT: every app has them and declaring one
        // is an error, so offering them would invite a plan to promise a
        // decision that is not a decision.
        for granted in krate_manifest::supported_capability_specs()
            .iter()
            .filter(|spec| spec.default_granted())
        {
            let pattern = granted.display_pattern();
            assert!(
                !names.split(", ").any(|n| n == pattern),
                "{pattern} is granted to every app and must not be offered: {names}"
            );
        }

        // One line, comma separated: this rides on every plan request, and
        // a multi-line table here would be tokens spent on formatting.
        assert!(!names.contains('\n'), "the plan list stays one line");
    }

    /// A windowed app is taught to reach Phase 3 through the SDK's `gui`
    /// feature, not through a generated bindings copy of its own, and the
    /// old warning against the SDK helpers in GUI apps is gone (IC-298).
    #[test]
    fn the_gui_world_is_taught_through_the_sdk() {
        let section = super::gui_world_section();
        assert!(
            section.contains("features = [\"gui\"]"),
            "the dependency line carries the feature"
        );
        assert!(
            section.contains("krate::ui::window::create("),
            "the paths are the SDK's"
        );
        assert!(
            section.contains("krate::export!(Component);"),
            "and so is the export"
        );
        assert!(
            !section.contains("not the `krate::` SDK helpers"),
            "the SDK helpers work in a GUI app now; the warning against them must be gone"
        );
        assert!(
            section.contains("MUST have it and a CLI app MUST NOT"),
            "the feature decides the world, and the pack says so"
        );
    }

    /// One shape, everywhere (K-338). The gui section teaches the SDK path;
    /// the no_std checklist, the worked example and the repair hints used
    /// to teach the older per-app wiring beside it, and an agent reading
    /// both produced hybrids. The worked example is also the checked-in
    /// app `apps/zz-example-check`, so building that app is building the
    /// example the pack carries -- the example did not compile for months
    /// because nothing did.
    #[test]
    fn the_whole_pack_teaches_the_sdk_wiring_and_the_worked_example_is_a_real_app() {
        let pack = generate(std::path::Path::new("."));
        for old in [
            "extern crate krate as _krate_runtime",
            "with_types_in bindings",
            "use bindings::krate::",
            "impl bindings::Guest",
        ] {
            assert!(
                !pack.contains(old),
                "the pack still teaches the per-app bindings wiring: {old:?}"
            );
        }
        let example = WORKED_EXAMPLE;
        let start = example
            .find("```rust\n")
            .expect("the example has a rust block")
            + 8;
        let end = example[start..]
            .find("\n```")
            .expect("the rust block closes")
            + start;
        let taught = &example[start..end];
        assert!(
            taught.contains("krate::export!(Component);")
                && taught.contains("impl krate::Guest for"),
            "the worked example is on the SDK path"
        );
        let checked_in = include_str!("../../../apps/zz-example-check/src/lib.rs");
        assert_eq!(
            checked_in.trim_end(),
            taught.trim_end(),
            "apps/zz-example-check/src/lib.rs must equal the pack's worked example; copy the block over it"
        );
    }

    /// The authoring pack must not promise a keychain the runtime does not
    /// provide (IC-038).
    ///
    /// `store.secret` is one encrypted file under a machine key. The
    /// runtime's own module and the WIT both say so, and both say what it
    /// does not protect against. The capability note is what every AI
    /// author reads and repeats to the person, and for months it said "OS
    /// keychain" -- so the person heard a promise nobody else in the system
    /// made. Checked against the runtime's own words rather than a fixed
    /// string, so the two cannot drift apart again without this failing.
    #[test]
    fn the_secret_note_says_what_the_runtime_says_and_not_more() {
        let note = super::capability_note("store.secret");
        let lower = note.to_ascii_lowercase();
        assert!(
            !lower.starts_with("os keychain") && !lower.contains("the os keychain ("),
            "the note must not present store.secret AS the OS keychain: {note}",
        );
        assert!(
            lower.contains("not the os keychain") || lower.contains("not an os keychain"),
            "the note must say plainly that this is not the OS keychain, because \
             an author who is not told will assume it: {note}",
        );
        assert!(
            lower.contains("at rest"),
            "the note must name the protection that IS given, at-rest encryption, \
             so the honest claim replaces the false one rather than leaving a gap: {note}",
        );

        // The runtime is the source of truth, and it agrees.
        let wit = include_str!("../../../wit/krate/phase2/deps/store/store.wit");
        let secret_docs = wit
            .split("interface secret")
            .next()
            .expect("the secret interface has docs before it");
        let tail = &secret_docs[secret_docs.len().saturating_sub(600)..];
        assert!(
            tail.contains("at rest") && tail.contains("same user"),
            "the WIT for store.secret should say what it protects and what it does \
             not; if this wording moved, move the note with it: {tail}",
        );
    }

    use super::*;
    use std::path::Path;

    #[test]
    fn wit_extraction_reads_single_line_functions() {
        let wit = "\
package krate:x@0.1.0;
interface canvas {
  /// draw
  fill-rect: func(canvas: u64, area: rect, fill: color) -> result<_, gfx-error>;
  present: func(canvas: u64) -> result<_, gfx-error>;
}
";
        let out = render_wit_interfaces("x", wit);
        assert!(out.contains(
            "canvas::fill-rect: func(canvas: u64, area: rect, fill: color) -> result<_, gfx-error>"
        ));
        assert!(out.contains("canvas::present: func(canvas: u64) -> result<_, gfx-error>"));
    }

    #[test]
    fn wit_extraction_joins_multiline_functions() {
        // The speech interface wraps its parameters across lines; the whole
        // signature must collapse onto one readable line.
        let wit = "\
package krate:s@0.1.0;
interface transcription {
  transcribe: func(
    model-asset: string,
    pcm-s16-le: list<u8>,
  ) -> result<transcript, speech-error>;
}
";
        let out = render_wit_interfaces("s", wit);
        assert!(
            out.contains("transcription::transcribe: func( model-asset: string, pcm-s16-le: list<u8>, ) -> result<transcript, speech-error>"),
            "multi-line signature should join: {out}"
        );
    }

    #[test]
    fn wit_extraction_ignores_record_fields() {
        // A field inside a record is `name: type,` and must not be mistaken for
        // a function. Only `name: func(...)` counts.
        let wit = "\
package krate:t@0.1.0;
interface types {
  record color {
    r: f32,
    g: f32,
  }
}
interface api {
  go: func() -> result<_, e>;
}
";
        let out = render_wit_interfaces("t", wit);
        assert!(!out.contains("color"), "records are not functions: {out}");
        assert!(!out.contains("r: f32"), "fields are not functions: {out}");
        assert!(out.contains("api::go: func() -> result<_, e>"));
    }

    #[test]
    fn the_pack_carries_every_section() {
        // Generated against this repo's own tree, so the example index is
        // present too. Guards that no section silently disappears.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let pack = generate(&root);
        assert!(pack.contains("# 1. The SDK"));
        assert!(pack.contains("# 2. Capabilities"));
        assert!(pack.contains("# 3. Passing the import check"));
        assert!(pack.contains("# 4. The GUI world"));
        assert!(pack.contains("# 5. A complete worked example"));
        // Real, load-bearing facts must appear, from their real sources.
        assert!(pack.contains("random.bytes"), "capability catalog");
        assert!(pack.contains("canvas2d::present"), "gfx WIT");
        assert!(pack.contains("krate-notes"), "example index");
        assert!(pack.contains("getrandom-backend"), "the getrandom remedy");
        // The index is COMPLETE: the shared packages carry exact WIT shapes
        // too, so a build never opens bindings.rs to check a name (the
        // authoring study measured each such hunt at a full round trip).
        assert!(
            pack.contains("The shared packages, exact shapes"),
            "shared-package surface"
        );
        for probe in [
            "## `locale`",
            "## `net`",
            "## `store`",
            "## `time`",
            "## `fs`",
        ] {
            assert!(pack.contains(probe), "missing shared WIT surface: {probe}");
        }
        assert!(
            pack.contains("Before you doubt: these are all real"),
            "the belief table"
        );
        assert!(
            pack.contains("This file is complete. Do not go hunting."),
            "the no-hunt rule"
        );
    }

    #[test]
    fn a_machine_without_the_repo_is_told_not_to_go_looking() {
        // The pack used to say the examples "live under `apps/` in the Krate
        // repository" and the prompt told the agent to read the closest one.
        // On a machine with no repo that became `find / -name krate-paint`,
        // and an authoring run that should take two minutes took eight.
        //
        // `example_index_section` is called with the apps tree already
        // resolved, so this exercises the no-repo branch directly rather than
        // relying on a temp dir -- find_apps_dir falls back to the workspace
        // this binary was built in, which exists here and never exists on a
        // user's machine.
        let pack = example_index_section_for(None);

        assert!(
            pack.contains("not on this machine"),
            "must say plainly that the example sources are absent"
        );
        assert!(
            pack.contains("do not search the filesystem"),
            "must forbid the search that caused the hang"
        );
        // And it must still carry real code, or the agent has nothing to copy.
        assert!(pack.contains("#![no_std]"), "the worked example is inlined");
        assert!(pack.contains("events::wait"), "its event loop is inlined");
    }

    #[test]
    fn the_worked_example_is_always_present() {
        // With or without the apps tree, the pack carries one complete app.
        // This is what replaced pointing at files that may not exist.
        let with_repo = find_apps_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
        assert!(with_repo.is_some(), "this repo has an apps tree");
        for apps in [None, with_repo] {
            let pack = example_index_section_for(apps);
            assert!(pack.contains("### `src/lib.rs`"), "example source");
            assert!(pack.contains("### `manifest.toml`"), "example manifest");
            // The manifest shape a real app needs, not a plausible-looking one.
            assert!(pack.contains("[app]"), "manifest [app] table");
            assert!(
                pack.contains("required = true"),
                "capabilities are required"
            );
        }
    }

    #[test]
    fn the_example_index_reports_apps_by_their_real_world() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let apps = find_apps_dir(&root).expect("apps dir found from workspace root");
        let examples = collect_examples(&apps);
        let notes = examples
            .iter()
            .find(|e| e.name == "krate-notes")
            .expect("krate-notes is indexed");
        assert_eq!(notes.kind, "GUI", "notes opens a window");
        let cat = examples
            .iter()
            .find(|e| e.name == "krate-cat")
            .expect("krate-cat is indexed");
        assert_eq!(cat.kind, "CLI", "cat has no window");
    }

    /// What the HOSTED author is sent, which is not the pack on disk.
    ///
    /// `generate()` writes the pack to a file and `the_pack_carries_every_section`
    /// guards it. But `krate create --agent anthropic` -- the path behind
    /// Krate Studio in a browser, and the only one a person who never opens
    /// a terminal will ever use -- sends `inline_essentials` instead, and
    /// then tells the model NOT to read the pack from disk. So a section
    /// present in `generate()` and absent here reaches nobody, silently,
    /// and no test could see it: the design guidance sat in that gap from
    /// the day it was written.
    ///
    /// Asserted on load-bearing SENTENCES rather than section headers, so
    /// this cannot pass on a heading with the content gutted.
    #[test]
    fn the_inlined_prompt_carries_every_section_the_pack_does() {
        let inlined = inline_essentials("a hex viewer");
        // The design section, the whole reason this test exists.
        assert!(
            inlined.contains("# 2g. What the app should look like"),
            "the hosted author is not told what the app should look like"
        );
        assert!(
            inlined.contains("A TOOL shows someone their own data"),
            "the tool/piece distinction is the first design decision"
        );
        // The other sections that were always here, so a future edit that
        // drops one is caught by the same test.
        assert!(inlined.contains("# 2b."), "design patterns");
        assert!(inlined.contains("# 2c."), "backend client");
        assert!(inlined.contains("# 2e."), "senses");
        assert!(inlined.contains("# 3."), "the import check");
        assert!(inlined.contains("random.bytes"), "capability catalog");

        // Game feel rides only on a game, and must still be there for one.
        let game = inline_essentials("a snake game");
        assert!(game.contains("# 2f."), "a game gets game feel");
        // A game's progress is kept, so it follows the person (IC-981).
        assert!(
            game.contains("Keep what the player earned")
                && game.contains("Never keep them only in memory"),
            "a game is not told to keep its best score and settings in store.kv"
        );
        assert!(
            game.contains("# 2g. What the app should look like"),
            "a game is told how it should look too"
        );
    }

    /// Every door that teaches an app teaches that a game's genre sets its
    /// form, from the one table (K-1412): the pack on disk, the inlined
    /// essentials, and Krate Mode (what the connector and outside AIs read).
    #[test]
    fn every_door_teaches_that_a_genre_sets_a_game_s_form() {
        let doors = [
            (
                "pack",
                super::generate(std::path::Path::new("/nonexistent")),
            ),
            (
                "inlined",
                super::inline_essentials("a roblox style granny game"),
            ),
            ("krate mode", crate::krate_mode::generate()),
        ];
        for (door, text) in doors {
            assert!(
                text.contains("### A game's FORM comes from its genre"),
                "{door}: the form rule is missing"
            );
            assert!(
                text.contains(super::GAME_FORMS),
                "{door}: the table is missing"
            );
            assert!(
                text.contains("Never make a 3D game 2D because 2D is easier"),
                "{door}: the never-downgrade rule is missing"
            );
            assert!(text.contains("pointer"), "{door}: mouse-look is not taught");
            // A dropped wait ate every click of a generated voxel game (K-1416).
            assert!(
                text.contains("never drop an event"),
                "{door}: a 3D loop is not told to keep the event wait returns"
            );
        }
        let game = super::inline_essentials("a minecraft style game");
        assert!(
            game.contains("`let _ = events::wait(..)` throws away"),
            "a game is not told that a dropped wait loses its input"
        );
        assert!(super::GAME_FORMS.contains("Granny, Five Nights at Freddy's"));
        assert!(super::GAME_FORMS.contains("**3D, first person, low-poly, dark, with fog.**"));
        assert!(super::GAME_FORMS
            .contains("Flappy Bird, Geometry Dash, a side-scrolling runner: **2D, side-on.**"));
    }

    /// The 3D starter is a real shipped app: its source is the file the
    /// plan's shape seeds, and it is on the menu with its form named.
    #[test]
    fn the_3d_starter_is_on_the_shape_menu() {
        let menu = super::shape_menu();
        assert!(menu.contains("krate-hollow -- a 3D game on scene3d, first person"));
        let hollow = super::example_by_name("krate-hollow").expect("the 3D starter");
        assert!(hollow.lib.contains("scene3d::bind"));
        assert!(hollow.lib.contains("pointer::capture"));
        assert!(hollow.lib.contains("touch::touches"));
        assert!(hollow.manifest.contains("dev.krate.hollow"));
    }

    /// A TOOL must be told how to STYLE something, not only what to leave out.
    ///
    /// K-716: two apps one session apart through the same agent and the same
    /// pack came out 712 lines with 11 design-API calls, and 47 lines with
    /// zero -- and the empty one was the TOOL the design guidance was
    /// written for. The design section reached the prompt (the test above
    /// proves that), so the hole was in what it SAID: every rule under
    /// "Designing a tool" was a prohibition (no shadows, no gradients, no
    /// rounded cards, no tagline, no window-fraction text), the subsection
    /// named not one drawing or styling call, and the only part of the
    /// section that named concrete calls opened by telling a tool to ignore
    /// it. A bare widget tree on the host's default grey at the host's
    /// default 13px satisfies every rule there, and passes check-app too --
    /// it builds, imports only `krate:*`, runs and paints a frame.
    ///
    /// Worse, `box-style`, `text-style` and `placement` exist in the UI WIT
    /// precisely so a tool can be styled WITHOUT abandoning widgets for a
    /// canvas, and none of those three appeared anywhere in the pack. The
    /// runtime could do it and nothing ever said so.
    ///
    /// So this asserts the guidance is CONCRETE and POSITIVE: the field
    /// names an app actually compiles against, and the instruction that
    /// shipping the host default is not an acceptable outcome. Asserted on
    /// the assembled prompt rather than on this file's source, so nothing
    /// here can be satisfied by the wording of this comment.
    #[test]
    fn a_tool_is_told_how_to_style_and_not_only_what_to_omit() {
        // A tool-shaped request, the kind that failed: no keyword in it
        // reaches a canvas example.
        let inlined = inline_essentials(
            "A JWT decoder: paste a token, see the header and payload decoded as readable fields",
        );

        // The prose must say, in as many words, that a tool is still
        // designed and that the bare default is a failure -- the exact
        // reading that let a blank page through.
        assert!(
            inlined.contains("A tool is still designed"),
            "a tool is not told that restraint still requires design"
        );
        assert!(
            inlined.contains("Passing the checks is the floor, not the goal"),
            "nothing tells the author that check-app passing is not done"
        );
        assert!(
            inlined.contains("A blank page is not a restrained design"),
            "the screenshot pass does not catch the under-built direction"
        );

        // The concrete styling API. These are the calls a tool compiles
        // against, and before K-716 not one of them appeared in the pack.
        for needle in [
            "style.box_",
            "style.text",
            "BoxStyle",
            "TextStyle",
            "background",
            "border_width",
            "corner_radius",
            "Placement",
        ] {
            assert!(
                inlined.contains(needle),
                "the tool guidance never names `{needle}`, so an author cannot style a widget"
            );
        }

        // `box` is a Rust keyword, so the binding renames the field. An
        // author told `style.box` writes a compile error.
        assert!(
            inlined.contains("`box` is a Rust keyword"),
            "the box_ rename is untaught, which is a compile error waiting"
        );

        // The worked examples for a styled widget tree have to be named,
        // the way krate-checklist is named for everything else.
        assert!(
            inlined.contains("apps/krate-cards") || inlined.contains("apps/krate-inbox"),
            "no worked example is named for a styled widget tree"
        );

        // And the canvas craft rules must NOT be fenced off from tools any
        // more: a tool that draws a region still has to measure its text.
        assert!(
            inlined.contains("If a tool draws a region on a canvas, it obeys those four"),
            "the canvas craft rules are still written as piece-only"
        );
    }

    /// The spreadsheet section is hand-written, so every call it teaches is
    /// held to the module's source: a rename there fails here, not in a
    /// generated app (IC-993).
    #[test]
    fn the_sheets_section_names_only_real_calls() {
        let source = [
            include_str!("../../bindings-rust/src/sheets/mod.rs"),
            include_str!("../../bindings-rust/src/sheets/xlsx.rs"),
            include_str!("../../bindings-rust/src/sheets/csv.rs"),
        ]
        .concat();
        let manifest = include_str!("../../bindings-rust/Cargo.toml");
        assert!(
            manifest.contains("\nsheets = ["),
            "the `sheets` feature is gone"
        );
        let pack = sdk_surface_section();
        assert!(pack.contains("## Spreadsheets: `krate::sheets`"));
        for name in [
            "read",
            "read_csv",
            "write_xlsx",
            "write_csv",
            "sheet",
            "get",
            "height",
            "width",
            "set",
            "push_row",
            "new",
            "column_name",
            "to_text",
            "as_number",
            "as_str",
            "is_empty",
            "date",
            "at",
            "to_iso",
            "parse_iso",
            "day_number",
            "from_serial",
            "to_serial",
            "message",
        ] {
            assert!(
                pack.contains(&format!("{name}(")),
                "the section no longer teaches `{name}`; drop it from this list"
            );
            assert!(
                source.contains(&format!("pub fn {name}(")),
                "the guide teaches `{name}(` but krate::sheets has no such function"
            );
        }
        for variant in [
            "Empty",
            "Text(String)",
            "Number(f64)",
            "Bool(bool)",
            "Date(DateTime)",
            "Error(String)",
            "OldExcel",
        ] {
            assert!(source.contains(variant), "{variant}");
        }
        // Both prompts carry it: the pack and the published krate-mode.
        assert!(crate::krate_mode::generate().contains("## Spreadsheets: `krate::sheets`"));
    }

    /// The machines section is hand-written too: every call and variant it
    /// teaches is held to `krate::modbus` and `krate::mqtt` (IC-994).
    #[test]
    fn the_machines_section_names_only_real_calls() {
        let source = [
            include_str!("../../bindings-rust/src/modbus/mod.rs"),
            include_str!("../../bindings-rust/src/modbus/frame.rs"),
            include_str!("../../bindings-rust/src/mqtt/mod.rs"),
        ]
        .concat();
        let manifest = include_str!("../../bindings-rust/Cargo.toml");
        for feature in ["\nmodbus = [", "\nmqtt = ["] {
            assert!(manifest.contains(feature), "the feature {feature} is gone");
        }
        let pack = sdk_surface_section();
        assert!(pack.contains("## Machines: `krate::modbus` and `krate::mqtt`"));
        for name in [
            "rtu",
            "tcp",
            "read_holding_registers",
            "read_input_registers",
            "read_coils",
            "read_discrete_inputs",
            "write_register",
            "write_registers",
            "write_coil",
            "write_coils",
            "set_timeout",
            "set_unit",
            "f32_from",
            "f32_to",
            "message",
            "connect",
            "login",
            "keep_alive",
            "timeout",
            "publish",
            "publish_retained",
            "subscribe",
            "unsubscribe",
            "poll",
            "receive",
            "text",
            "disconnect",
        ] {
            assert!(
                pack.contains(&format!("{name}(")),
                "the section no longer teaches `{name}`; drop it from this list"
            );
            assert!(
                source.contains(&format!("pub fn {name}(")),
                "the guide teaches `{name}(` but krate::modbus / krate::mqtt has no such function"
            );
        }
        for name in ["u32_from", "i32_from"] {
            assert!(source.contains(&format!("pub fn {name}(")), "{name}");
        }
        for variant in [
            "TimedOut",
            "Exception(Exception)",
            "BadCrc",
            "BadReply(",
            "BadRequest(",
            "IllegalDataAddress",
            "Refused(Refusal)",
            "SubscribeRefused",
            "BadTopic(",
            "BadOptions(",
            "TooLarge",
            "BadLogin",
            "AtLeastOnce",
            "AtMostOnce",
            "pub retained: bool",
        ] {
            assert!(source.contains(variant), "{variant}");
        }
        assert!(crate::krate_mode::generate()
            .contains("## Machines: `krate::modbus` and `krate::mqtt`"));
    }
}
