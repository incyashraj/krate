# The words we use

A few words come up everywhere in these docs.

| Word | What it means |
|---|---|
| **`.krate` file** | The app. One file with its code, its permissions, and usually its source and pictures. |
| **Player** | The part of Krate that opens `.krate` files on a computer. |
| **Manifest** | `manifest.toml`, the page inside the file that names the app and lists what it asks for. |
| **Permission** | One thing an app may do, such as `fs.read:notes/**` or `camera.capture`. The code calls it a capability. |
| **Component** | The app's code, compiled to WebAssembly. |
| **SDK** | The library you write an app with. |
| **Hub** | Krate's service at hub.krate.tech. It holds published apps and opens them from a link. |
| **Studio** | Krate Studio, where you make and change apps with AI. |

## What happens when an app opens a file

```mermaid
flowchart LR
    APP["The app asks for notes/today.txt"] --> CHECK["Is it in the manifest,<br/>and did the person allow it?"]
    CHECK -->|yes| OS["Krate opens it"]
    CHECK -->|no| NO["The app is told no"]
```

The app asks Krate. Krate looks at the manifest and at what you allowed. Only
then does it touch the disk. It works the same way for the network, the camera
and everything else that's yours.

The [architecture](architecture.md) page goes one level deeper.
