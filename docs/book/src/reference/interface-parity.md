# Interface parity

What each interface for windows, drawing, sound and devices offers. A tool
writes this page from the runtime's code, so it always matches:
`cargo run -p krate-tools --bin check-interface-parity -- --write`.

**17 of 19 interfaces work in full. The rest work except for the calls counted below.**

A call that isn't there yet returns `Unsupported`, so an app can check for it.
The [widget table](widget-parity.md) shows the same for buttons, lists and the
rest.

| Interface | Functions | State |
| --- | --- | --- |
| `audio.capture` | 4 | **works** |
| `audio.playback` | 7 | **works** |
| `audio.playback_queue` | 1 | **works** |
| `camera.capture` | 7 | **works** |
| `gfx.canvas2d` | 25 | **works** |
| `gfx.canvas_text` | 1 | **works** |
| `gfx.scene3d` | 14 | **works** |
| `speech.synthesis` | 4 | **works** |
| `speech.transcription` | 3 | **works** |
| `ui.clipboard` | 2 | **works** |
| `ui.dialog` | 4 | **works** |
| `ui.events` | 6 | **works** |
| `ui.image` | 2 | **works** |
| `ui.launcher` | 1 | **works** |
| `ui.menu` | 1 | **works** |
| `ui.notify` | 1 | **works** |
| `ui.print` | 3 | **works** |
| `ui.tree` | 5 | 4 of 5 calls work |
| `ui.window` | 8 | 7 of 8 calls work |

