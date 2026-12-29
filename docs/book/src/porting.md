# Porting an app you already have

Already have an app? `krate port` reads it, tells you what would change, and
then an AI rewrites it as a Krate app. You see the plan first, and your own
project is never touched. Porting is in beta.

Is it a web app you're happy with? Wrap it as it is. Build it, then:

```sh
krate port --web ./my-site/dist --to my-app.krate
```

It opens in its own window on macOS and Windows. Name the hosts it talks to
with `--allow`. The rest of this page is about rewriting an app as a native
one.

## Check the fit before porting

List the behavior users depend on, then map each dependency to a Krate API:

| Part of your app | Question to answer |
|---|---|
| Business logic, parsers, calculations | Can it compile to a WebAssembly component without OS-specific dependencies? |
| User interface | Can you implement its interactions with Krate widgets/canvas rather than DOM, AppKit or Win32 calls? |
| Files and saved state | Which paths need user approval, and which data belongs in the app's own storage? |
| Network | Which hosts/ports are needed, and are HTTP or WebSocket interfaces sufficient? |
| Native libraries and subprocesses | Is there a portable replacement for each native library? A program already on the computer can be run with `process.run:<program>`, which the person allows by name. |
| OS integration | Is every required feature in the [current capability list](limits.md)? |

From Electron, look at what uses Node and the page itself. From Tauri, look at
your Rust commands, the plugins and what the web view does. Your logic usually
moves across. The interface gets rebuilt with Krate's own.

## From Krate Studio

Studio's home screen has a second way in under the prompt box: **Have an
app already? Open its folder and I'll port it.** Pick the project folder,
and Studio shows the same plan the command below prints: the verdict,
every finding with its file and line, and the permissions the ported app
would ask for. Nothing is built or changed at that point. Press **Port it**
and the AI rewrites the app against the Krate SDK, with the same progress,
stop button and finished card as a build. Your original folder is never
touched; the result is a new `.krate` in your apps folder, and you can
change it afterwards the way you change any app Studio made.

The same door is in the web Studio at [krate.tech/app](https://krate.tech/app).
There you pick the folder in the browser; it is uploaded once (source files
only -- `.git`, `node_modules`, `target` and build output are left behind,
and the upload is deleted when the job ends) and the plan comes back before
anything is built. Porting counts as one build on your account, like a
prompt does.

## What a port is

A port is a rewrite, not a recompile. The AI reads your source for what
the app does and writes that behaviour against the Krate SDK. So a
dependency that does something Krate provides itself is work, not a wall:
eframe, egui, iced and GTK become Krate's widget tree and canvas, reqwest
becomes `net`, rusqlite becomes `store.sql`, chrono becomes `time.clock`,
and none of them survives into the `.krate`. The plan names each one and
what replaces it.

The same is true of the language. A project in Python, JavaScript, Go or
Swift is rewritten in Rust, keeping the screens, the actions and the data
it saves; the plan says so in a finding called "Written in python: the
port rewrites it in Rust". One port carries about 120 KB of source text
(around 3,000 lines). Past that the plan says the size and asks you to
port it in pieces.

What the plan stops on: a native library with no Krate equivalent, and anything on
the ["not yet" list](limits.md#not-yet). PDF pages come from `krate:gfx/pdf`,
and programs on the computer run through `krate:process`.

## Look first

```sh
krate port ./my-project
```

You get a verdict, the capabilities the app appears to need, and a list
of findings with the file and line that caused each one. The default scan
does not create an output workspace.

Run it on a small CLI that reads a file and you get back something like
this:

```
Verdict: needs changes
Profile: krate-cli-v1-candidate
Languages: rust

Likely capabilities
  - fs.read:<path> / fs.write:<path>

Findings
  [CHANGE, medium confidence] Local filesystem use
    Map each path to an app-scoped Krate file capability and remove
    ambient filesystem access.
    at src/main.rs:1

Read-only scan: 2 files seen, 2 text files scanned, 392 bytes read
```

That last line is the receipt. It says exactly how much of your project
was read.

For a machine-readable version:

```sh
krate port ./my-project --format json --output plan.json
```

## Prepare a workspace

```sh
krate port ./my-project --prepare ./port-work
```

This builds a separate directory to work in. Your original project is
still untouched. Inside you get:

| File | What it is |
|---|---|
| `PORTING.md` | The plan, written for a person |
| `AGENT_TASK.md` | The same plan, written for an AI coding agent |
| `JOURNEYS.md` | The user journeys the port has to preserve |
| `candidate/` | A Krate app skeleton that already compiles |
| `reference-source/` | A snapshot used to detect drift |
| `port-plan.json` | The plan as data |

The candidate compiles from the first minute, so you always have
something that builds while you move logic across.

## Let an agent do the transformation

```sh
krate port ./my-project --prepare ./port-work --agent claude --to my-app.krate
```

The agent works inside the prepared workspace, not in your project. When
it finishes, Krate re-scans your original source and stops if the
contents changed while the agent was running, so a port never silently
races your own edits.

With `--to`, the result is built, inspected, packaged, and permission
tested before you get the file. Add `--transcript port.log` to keep a
record of what happened.

If you use a different agent, `--author-cmd` runs any command you like
inside the workspace with `KRATE_PORT_SOURCE`, `KRATE_PORT_PLAN`,
`KRATE_PORT_CANDIDATE` and `KRATE_PORT_TASK` set.

## Check it against the original

Give Krate inputs you ran through your original app and exactly what it
printed, and the port is checked against them before you get the file:

```json
{
  "schema": "krate.port.oracle.v1",
  "cases": [
    {
      "id": "invoice-total",
      "args": ["input/qty.txt"],
      "files": { "input/qty.txt": "2\n3\n5\n" },
      "stdout": "total=100\n"
    }
  ]
}
```

```sh
krate port ./my-project --agent claude --oracle cases.json --to my-app.krate
```

Each case runs in its own folder with its files written in. Stdout and the
exit code (`exit`, default 0) must match exactly. A case that differs is
handed to the agent as a repair, with what was expected and what came out.

Every port ends with one line saying how it ended and where its workspace
is. `--json` prints the same ending as JSON on the last line.

| Ending | Exit | What you have |
|---|---|---|
| `Ported` | 0 | the `.krate`, and the evidence it was judged on in the workspace |
| `Not verified` | 7 | a `.krate` that builds and runs, but nothing compared it with your original |
| `Blocked on <requirement>` | 8 | no `.krate`; the requirement that failed, and the workspace to pick up from |

Without `--prepare`, the workspace is kept under `~/.krate/ports/`.

## What ports well

The work is mostly at the edges. Pure logic moves across almost
unchanged. What needs attention is every place the app reaches the
operating system, because that is what the capability wall governs.

Ambient filesystem access becomes a scoped grant or a file picker.
Running a program on the computer becomes `process.run:<program>`, allowed by
name. If it needs something on the ["not yet" list](limits.md#not-yet), the plan
says so before you start.

Read [What Krate can do](limits.md) before you start a port. It is
the fastest way to find out if the thing you are porting is a fit.

## Try it before you send it

Use it the way your users do. `JOURNEYS.md` lists the things people did in the
original: open real files, edit and save, restart, type something wrong, resize
the window, say no to a permission. Try them side by side with the old app.

Something missing? Tell us what you need it to do in
[GitHub Discussions](https://github.com/incyashraj/krate/discussions).
