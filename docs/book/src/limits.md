# What Krate can do

Everything an app can use on Krate, and where each part works. Checked against
the code of Krate 0.6.3 on 29 December 2026.

"Computers" means the Krate player on macOS, Windows and Linux. "From a link"
means the same app opened in a browser, on a phone or a computer, with nothing
to install. "In the player" means that part works when the same app is opened in
the player.

## Windows and drawing

| An app gets | Computers | From a link |
|---|---|---|
| Real native windows, more than one at once | Yes | One window in the tab |
| Widgets, layouts for phone, tablet and desktop, light and dark | Yes | Yes |
| 2D drawing, pictures and measured text | Yes | Yes |
| The graphics card, and 3D scenes | Yes | Yes |
| Video and sound files, faster or slower, at any volume | Yes | Yes, its own clips and web addresses |
| PDF pages and the text in them | Yes | In the player |
| A menu bar and right-click menus | macOS and Windows | In the player |
| An icon in the menu bar or tray that stays after the window closes | Yes (on Linux, where the desktop shows tray icons) | In the player |
| A web app you already have, wrapped as it is | macOS and Windows | In the player |

Doom runs as one 2.8 MB `.krate`, and Bevy scenes draw both in a window and in
a browser tab.

## Files and data

| An app gets | Computers | From a link |
|---|---|---|
| A folder of its own | Yes | Yes |
| Files and folders the person picks or drops in | Yes | Yes |
| Notice when files in a folder change | Yes | In the player |
| Sending a file to the Trash or Recycle Bin | Yes | In the player |
| Key-value storage, an SQL database and a store for secrets | Yes | Yes |
| Data shared between people, and an organisation's sealed team data | Yes | Yes |
| Excel, OpenDocument and CSV files | Yes | Yes |

## Network and other programs

| An app gets | Computers | From a link |
|---|---|---|
| HTTP and WebSockets, to the hosts the person allows | Yes | Yes |
| Serving a page or an API to other devices on the local network | Yes | In the player |
| Running a program on the computer, each one allowed by name | Yes | In the player |

## Sound, voice and camera

| An app gets | Computers | From a link |
|---|---|---|
| Playing sound | Yes | Yes |
| The microphone and the camera | Yes | Yes |
| Speaking text aloud | Yes (on Linux, with espeak-ng) | Yes |
| Turning speech into text, on the device | macOS, and Windows and Linux on Intel | In the player |

## Devices and printing

| An app gets | Computers | From a link |
|---|---|---|
| The print dialog | Yes | Yes |
| Straight to a printer the person picked once: PDF, PNG, ZPL, EPL, ESC/POS | Yes | In the player |
| Serial devices, such as a scale or an Arduino | Yes | Chrome and Edge on a computer |
| USB devices of a model the app names | Yes | Chrome and Edge on a computer |
| Game controllers | Yes | In the player |
| Bluetooth devices the person picks | macOS | In the player |

## The person's system

| An app gets | Computers | From a link |
|---|---|---|
| Clipboard, dialogs, opening a web address, language and local time | Yes | Yes |
| Notifications | Yes | Yes |
| Reminders that arrive with the app closed | macOS and Windows | In the player |
| Sharing to other apps | macOS share sheet; save or copy on Windows and Linux | Yes |
| Where the device is | macOS and Windows | Yes |
| Touch ID, a password or Windows Hello before something private | macOS and Windows | In the player |
| The system's own sign-in sheet for other services | macOS | In the player |
| The computer's spell checker | Yes (on Linux, with a Hunspell dictionary) | In the player |

An app asks before it uses anything of yours. Harmless things, like opening a
window or playing a sound, need no question.

## Not yet

| Part | What it is for |
|---|---|
| Bluetooth on Windows and Linux | Heart-rate straps, sensors and lights |
| Reminders and location on Linux | A timer that rings with the app closed, a map's dot |
| Screen capture | Screenshot and recording apps |
| HID devices | Security keys and custom input devices |

Need something that isn't on this page? [Tell us](https://krate.tech/contact/).
What people ask for is what gets built next.

## What no app can do

These protect the person who opens an app, and they stay this way:

- **Type or click in other apps.** A Krate app only ever acts in its own
  windows.
- **Read your whole disk.** It reaches its own folder and whatever you pick.
- **Keep running without you knowing.** An app ends when its last window
  closes, and the programs it started end with it. The one exception is an
  icon in your menu bar or tray, which you allow first and can always quit.

If an app asks to run a program on your computer, that program can do what you
can. Krate says so and asks about each one by name.

## Safety

Krate shows what an app asks for before it opens. The player checks those
permissions as the app runs, and a protected call that was not granted never
reaches your system.

Krate is young. We do not claim it is hardened against code written to attack
it, so open apps from people you know, from the gallery, or ones you made. The
[threat model](phase2/threat-model-v0-2.md) says exactly what is covered.

## Languages

Rust is the main language, and the one Studio's AI writes. C and C++ programs
run as Krate apps too, exceptions included. An app is a WebAssembly component,
so other languages can follow. The [Go](uapi/go-sdk.md) and
[TypeScript](uapi/typescript-sdk.md) SDKs are early and cover command-line
programs.

## Systems

The Krate player is published for macOS, Windows and Linux, on Intel and ARM.
On iPhone, Android and any other computer, the same app opens from its link in
the browser.

The release run of Krate 0.6.3 replayed ten `.krate` files on macOS (Apple
silicon), Windows (x86_64) and Ubuntu (x86_64), and all ten passed on each. The
records are public:
[macOS](https://github.com/incyashraj/krate/blob/f5643c9dc541bb7dd514b6d4b1797d318d90f312/evidence/e3/run-51021979836-replay-macos.tsv),
[Windows](https://github.com/incyashraj/krate/blob/f5643c9dc541bb7dd514b6d4b1797d318d90f312/evidence/e3/run-51021979836-replay-windows.tsv),
[Ubuntu](https://github.com/incyashraj/krate/blob/f5643c9dc541bb7dd514b6d4b1797d318d90f312/evidence/e3/run-51021979836-replay-ubuntu.tsv).

## Check for yourself

```sh
krate run app.krate --dump-caps     # what one app asks for
krate manifest capabilities         # every permission this version knows
```
