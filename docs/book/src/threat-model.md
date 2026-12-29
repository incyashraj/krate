# Threat model

For people who review security. It says what Krate protects, how, and what it
relies on. Checked against Krate 0.6.3.

The [security page](https://krate.tech/security/) covers the same ground in
plain words, with each permission and what is stored where.

## What is protected

- The person's files, network, devices and accounts, from an app.
- One app's data, from another app.
- An app, from being changed after its publisher signed it.
- An organisation's apps and team data, from everyone outside it, Krate's own
  hub included.

## Who is trusted

| Part | Trusted? |
|---|---|
| The app inside a `.krate` file | No. It gets what the person allows. |
| The `.krate` file itself | No. It is checked before anything in it is used. |
| The Krate player | Yes |
| Wasmtime, which runs the app's code | Yes |
| The operating system, or the browser for a link | Yes |
| Krate's hub | For serving public apps. It holds an organisation's team data only as ciphertext. |

## How an app is held in

**No way around the interfaces.** An app is a WebAssembly component. It has no
system calls, no pointers outside its own memory, and no WASI. It can reach
the outside only through `krate:` interfaces. A component that imports anything
else is refused.

**Every protected call is checked.** The check runs before the call reaches the
system. It needs both halves: the manifest declared the permission, and the
person granted it. Reading from a file that is already open is checked again.

**Files stay in one folder.** Paths are resolved inside the app's own folder.
`..`, and links that lead outside it, are refused. A file or folder the person
picks is reached through a token that lasts for that run.

**The network is by name.** An app reaches the exact hosts and ports it was
granted. Redirects are not followed, so an allowed host can't pass the request
on. Certificates are always checked.

**Processes are separate.** Each open app is its own process with its own
memory, 256 MiB unless it was granted more.

**Stored data is filed by publisher.** A signed app's data sits under its
publisher's key, so another publisher's app can't open it. Secrets are
encrypted with ChaCha20-Poly1305.

## How the file is checked

- Size limits on the archive, each entry, the number of entries and the total
  as it unpacks, so a small file can't fill a disk.
- Entry names that climb out of the archive are refused, and links inside it
  are unpacked as plain files.
- An Ed25519 signature covers the SHA-256 of every file in the app. Krate
  rebuilds that list each time. An app changed after signing doesn't open.
- Release keys can be delegated for a time and withdrawn.
- The publish door runs the same checks as the player, from the same code.

## What stays with you

- **A permission is real access.** An app allowed to read a folder can read
  everything in it. An app allowed to reach a host can send that host what it
  was given.
- **A program the app may run is a full program.** `process.run` is granted by
  name because that program can do what you can.
- **The layers below.** Krate relies on Wasmtime, the operating system and the
  browser to be sound, and on its own host code. A flaw in one of those is how
  an app could get out, so security fixes ship in the next release and the
  player updates itself. For an app from someone you don't know, take the care
  you would with any program.
- **A computer that is already compromised.** Anything running as you can read
  what you can read.

There has been no outside security audit yet. When there is one, it will be
linked here.

## How it is tested

The parts that read untrusted input (the bundle reader, the file paths inside
it, the manifest and the permission matcher) are fuzzed nightly. The tests that
an app is refused what it wasn't granted run on macOS, Windows and Linux, and
dependencies are checked against published advisories on every full run.

## Found something?

Email `yashraj@krate.tech`. You hear back within 72 hours. The policy is in
[SECURITY.md](https://github.com/incyashraj/krate/blob/main/SECURITY.md).
