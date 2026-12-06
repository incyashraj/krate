# Long Light: a modern-graphics game from one .krate (IC-1009), 2026-12-05

`apps/krate-longlight` is an original game: fly a hang glider through rings
of light over islands at the end of the day. Nothing in it comes from another
game, and it carries no asset files: the islands, trees, cloud noise, glider,
font and every pixel are made by its own code and its own WGSL, drawn through
`krate:gpu`. No third-party code or art, so no licence to track. (Bevy's
atmosphere, `bevy-volumetric-clouds` and the 34 MB Bevy component were not
used: Bevy's 8.7 MB packed scene is over the hub's 5 MiB publish door, and
its frame costs ~17 ms of blocking maps in a tab.)

What it draws, per frame:

- a physically based sky (Hillaire 2020): a transmittance table once, a
  200x120 sky-view table each frame; the sun's colour, sky light and haze on
  everything come from the same two tables
- ray-marched volumetric clouds at half resolution (64^3 Perlin-Worley noise,
  a 2D weather map, 5 light steps, two-lobe phase, powder), with their
  shadows on the land and sea
- two cascades of sun shadows (2048x2048 each, 3x3 compare taps): the long
  shadows of the hills at a 6 degree sun
- GGX/Smith/Schlick PBR on islands (by height, slope and meadow patches),
  ~9,000 instanced trees, the glider and the rings
- a sea that reflects the sky by Fresnel, shows the sea bed through
  absorbing water near the shore, and carries the sun's highlight
- bloom (13-tap down to 1/32, tent up), an ACES curve, a vignette, dither
- a 5x7 pixel font for the score

The 3D renders into `rgba16float` capped at ~2.1 million pixels and is
scaled onto the window; about 30 host calls a frame whatever the scene holds.

## Made the way an AI makes an app

The pack an author reads (`krate authoring-context`) and the check it runs
(`krate check-app`): the app passed all eight check-app stages (layout,
manifest, build, imports, run, usability, screens, phone). Its `quick` run
builds all 17 pipelines, draws three frames offscreen and reads one back,
and flies every control in code:

```
pipelines:17
frames:3
brightness:131
climbed:6.0        dived:9.5        turned_right:0.28   turned_left:-0.28
rings:3            crashed:yes      trees:400
```

What the pack did not teach, fixed in the pack (`crates/cli/src/
authoring_context.rs` GPU_SECTION, also carried by Krate Mode, the guide the
Krate connector hands Claude):

- Krate Mode said nothing about `krate:gpu` beyond its Cargo line.
- The browser's shader rules (sample with a level inside branches; reserved
  words such as `patch`, which this app's own shader hit at the shader door),
  no push constants, the per-call cost in a tab, explicit bind group layouts,
  r32float is not filterable, a capped float target, reversed depth.
- Touch on a GPU canvas, and taking a drag's origin from the press event (a
  press and a drag can land between two frames: WebKit's did).
- One-shot keys from events, not `key_held` (a tap between two frames is
  missed: this app's F and R were).
- How to make the `quick` run prove a GPU app with no window.
- The techniques, in a paragraph each, so a model with no repository has the
  recipe.

## Numbers (M4 Mac, 2026-12-05)

The file: `longlight.krate` is 745,679 bytes (the 278 KB component, its
source and the SDK source it builds against, so it can be changed later).
That is 15% of the hub's 5 MiB publish door and 4.4% of a tab's 16 MB file
door (K-1391). World generation at start:
140-160 ms.

Natively, a 1280x720 window on the Retina panel (2560x1440 surface, the 3D at
1932x1086), 40 s of the autopilot, measured by the app's own once-a-second
count (the display was locked, a Rust build on two cores):

| Player | mean fps | lowest second |
| --- | --- | --- |
| installed Krate Player v0.5.5-rc10 | 59.7 | 57.4 |
| this branch's CLI (0.6.1) | 57.5 | 57.3 |

Headless with pacing off, 1280x720: 96-137 fps (7-10 ms a frame, of which ~7
ms is the headless read-back: the time did not move from 120 thousand to 2
million pixels).

In a browser tab, opened from its link through the hub Worker's own publish
door with the Player from `cloud/worker/player-dist`
(`crates/adapter-web/player/longlight-proof.mjs`), one engine at a time,
1280x800 at 2x (a 2496x1368 canvas, the 3D at 1957x1072), the 50 seconds after
the first five, the app's own count:

| Engine | mean fps | lowest second | frame | presents |
| --- | --- | --- | --- | --- |
| Chromium 153.0.8010.12 | 58.7 | 31 | 17.0 ms | 2,979 |
| WebKit 26.6 | 59.7 | 52.1 | 16.2 ms | 2,972 |
| Chromium, phone-shaped (844x390 at 3x, touch) | 57.0 | | | |

Load average 3.4-4.4 during the runs. No WebGPU error, console error, trap
or "needs a computer" notice in any run. Raw: `chromium.json`, `webkit.json`.

## Every control, in both engines

From the app's own once-a-second line (`yaw`, `alt`, `speed`, `sun`, `x`,
`z`, `crashes`), in Chromium and WebKit alike:

- untouched, it flies itself through the rings (4 in 50 s; 15 in 150 s
  headless, no crash)
- ArrowRight / D bank right (+42 degrees in 1.8 s), ArrowLeft left (-40)
- ArrowDown dives (99 -> 121 km/h, 200 -> 175 m), ArrowUp trades it back
  (121 -> 96 km/h)
- a mouse drag right banks right (+48 to +50 degrees); on the phone-shaped
  tab a finger dragged right banks right (+60 degrees)
- F shows the frame rate; E raises the sun (6 -> 15 degrees), Q lowers it to
  the horizon (the sunset shots)
- R starts again from the start; diving into the sea crashes, counts, and
  the flight starts again
- the `quick` check run passes in both tabs as on a computer

## What the game found in Krate, fixed here

- A finger on a `krate:gpu` canvas in a tab scrolled instead of pressing: a
  GPU-drawn game could not be steered on a phone. `drawn_at_design` now
  counts a GPU hole (scene or surface) as a game's canvas (web_ui.rs; test
  `a_finger_steers_a_gpu_drawn_canvas_and_touches_reports_it`, which fails
  without the fix: "a drag on a GPU canvas scrolled").
- `krate:ui/touch` had no host in a tab: asking for touches put up "wanted
  to use something only Krate on a computer has" over the game. Hosted now
  (hosts.js, `touches` in bindings.rs).

## Screenshots

`shots/`: native (`--shoot`, the start and 40 s in), Chromium and WebKit tabs
at 12/30/48 s, the sunset (Q held: sun on the horizon, the clouds lit from
below) and the phone-shaped tab. A window capture of the live native window
could not be taken: the display was locked, and `screencapture -l` returned
the first frame for this app and for the GPU probe's spinning cube alike.

## Run it

```
cd apps/krate-longlight && cargo component build --release
krate pack target/wasm32-wasip1/release/krate_longlight.wasm --manifest manifest.toml --output longlight.krate
krate run longlight.krate                  # play
krate run longlight.krate -- auto          # it flies itself
node --experimental-wasm-modules crates/adapter-web/player/longlight-proof.mjs chromium longlight.krate out.json shots/
```

## 2026-12-06: a game to play, not only to look at

What a first-time player meets now:

- A title while it flies itself ("LONG LIGHT", the goal, your best), and the
  first touch, key or drag takes over with a fresh score.
- An arrow at the screen's edge pointing to the next ring when it is off
  screen or behind, with its distance; the distance under the ring when it
  is in view.
- Streaks: each ring in a row pays one more point, up to five ("X3" beside
  the score, "+3" as it lands); a missed ring says so and breaks the streak.
- Warnings while you fly: "PULL UP!" when the ground is under three seconds
  ahead, "TOO SLOW - LOWER THE NOSE" near a stall; a climb-rate needle
  (M/S) that turns green in rising air.
- A crash waits for you: score, rings, longest streak, distance flown, best,
  "NEW BEST!", and Space, a click, a tap or the pad's A flies again.
- Pause (Esc, P, the pad's Start, or the II button, a thumb wide on a phone)
  with the goal and every control; a tap goes on.
- Sound, all synthesised: wind that rises with airspeed, a bell per ring
  that climbs a pentatonic scale with the streak, a miss, a crash, a splash,
  a warning beep and a fanfare for a new best. M mutes.
- The keyboard eases like a stick instead of slamming to full bank; I
  inverts the pitch; C cycles the camera (behind, close, far) and the wheel
  moves it in and out; U hides every word (for filming); `nohud` starts so.
- The best score and the settings are kept in the app's own store (an
  optional consent line); without it everything works and nothing is kept.
- Words size to the screen's density, and panels shrink to fit a phone.

Found on the way, fixed in the Player: a tab smaller than the window an app
asks for fitted the window silently, so the app never learned its size and a
phone's tap on a button the app drew landed a window's width away. The tab
now tells the app its size when it fits the window
(`a_window_the_tab_fits_tells_the_app_its_size`, which fails with the fix
switched off).

Measured on the M4 with `longlight-proof.mjs` (chromium.json, webkit.json):
every check passes in Chromium 153 and WebKit 26.6, 30 new ones included:
pause holds the glider still, H, C, the wheel, M, I, U, the saved settings,
the crash summary and Space, the phone's II and tap, the store keeping a
counter across two runs, and the sound reaching the tab (1 stream, 11
sounds, running). 58.4 fps in Chromium and 59.6 in WebKit at 2496x1368,
56.8 in a phone-shaped touch tab. `quick` (the check run) now also proves
three rings in a row pay 1+2+3, the crash holds, a new run starts clean,
the ring pointer projects, and the store keeps its counter. check-app: all
eight stages. Not yet run: natively in a window with sound, a real phone.
Shots: `shots/chromium-tab-{title,paused,summary,nohud,phone-paused}.jpg`,
`shots/webkit-tab-summary.jpg`.
