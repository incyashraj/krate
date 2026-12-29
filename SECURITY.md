# Security policy

## Report a vulnerability

Email `yashraj@krate.tech`. Please do not open a public issue.

Say what is wrong, how to reproduce it, and what someone could do with it. A
suggested fix is welcome too.

You hear back within **72 hours**, and get a first assessment within **7 days**.
We tell you when the fix ships, agree the disclosure date with you, and publish
within 90 days of your report. You are credited unless you ask not to be. There
is no paid bounty yet.

## Supported versions

The [latest release](https://github.com/incyashraj/krate/releases/latest) gets
security fixes. The installer always fetches it, and the app updates itself.

From 1.0 on, an older minor version also gets fixes for 12 months after the next
one ships.

## What is covered

- the `krate` command line and runtime
- the `.krate` format and the validator that checks it
- permissions (`crates/policy`, `crates/runtime`)
- the players for computers and browsers
- Krate Studio
- the installers and release files
- `krate.tech` and `hub.krate.tech`

Anything that lets an app reach something the person did not allow is the most
important thing you can send us.

A flaw in a library Krate uses should go to that library first. If it affects
Krate, tell us too. Please leave out social engineering and denial of service.

## How apps are contained

An app is a WebAssembly component. It imports only Krate's interfaces, and the
runtime checks each protected call against what the person allowed before the
call reaches the system. Each app runs in its own process.

- [How the sandbox works](https://krate.tech/security/), in plain words
- [Threat model](docs/book/src/threat-model.md): what is trusted, what is
  checked, and what stays with the person
