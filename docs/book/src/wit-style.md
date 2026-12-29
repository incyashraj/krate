# WIT Style Guide

Krate's interfaces are written in WIT, the interface language of WebAssembly
components. They are the contract between an app and every system Krate runs on:
people build apps against them, and each system has to keep the promise. This
guide keeps that contract small, clear and portable.

## The Rule

Every WIT change should pass this sentence:

> A Rust, Go, or TypeScript app can call this API, and Linux, macOS, and Windows
> can implement it without guessing what the words mean.

If a type only makes sense on one host, it does not belong in a shared interface yet. Keep
it inside that adapter, or write an ADR.

## Package Names

Use one package per module:

```wit
package krate:fs@0.1.0;
package krate:net@0.1.0;
```

Rules:

- Use `krate:<module>@<semver>`.
- Use short nouns for modules: `fs`, `net`, `time`, `locale`.
- Do not put host names in package names.
- Do not use marketing names in WIT. WIT is an ABI, not a product page.

The app world imports versioned module interfaces:

```wit
package krate:app@0.1.0;

world cli {
  import krate:io/stdio@0.1.0;
  import krate:fs/files@0.1.0;

  export run: func() -> s32;
}
```

## Interface Names

Use interface names for one clear job:

```wit
interface files
interface http-client
interface clock
interface format
```

Rules:

- Use kebab-case.
- Use nouns for groups of stateful operations: `files`, `streams`.
- Use a noun phrase for a service: `http-client`.
- Avoid buckets like `utils`, `common`, `helpers`, or `misc`.

If an interface needs three unrelated paragraphs to explain it, split it.

## Function Names

Use small verbs or verb phrases:

```wit
open: func(path: string, mode: open-mode) -> result<file, fs-error>;
format-date: func(millis: u64, timezone: string, style: date-style, locale: locale-id) -> string;
```

Rules:

- Use kebab-case.
- Prefer verbs: `open`, `read`, `write`, `flush`, `rename`.
- Include the object only when it removes ambiguity: `remove-file`,
  `remove-dir`, `format-date`.
- Do not expose host syscall names.
- Do not encode permission checks in names. The capability system handles that.

Bad:

```wit
win32-create-file-w: func(path: string) -> result<u32, fs-error>;
```

Good:

```wit
open: func(path: string, mode: open-mode) -> result<file, fs-error>;
```

## Records, Enums, And Variants

Use records for data with named fields:

```wit
record file-stat {
  size: u64,
  modified-millis: u64,
  is-dir: bool,
}
```

Use enums for closed sets with no attached data:

```wit
enum http-method {
  get,
  post,
  put,
}
```

Use variants when at least one case needs data:

```wit
variant net-error {
  invalid-url,
  dns-failure(string),
  permission-denied,
  other(string),
}
```

Rules:

- Use kebab-case for type names, fields, and cases.
- Prefer explicit units in field names: `modified-millis`,
  `timeout-millis`.
- Keep records flat unless nesting gives a real domain boundary.
- Do not add an enum case unless every host can produce or consume it.
- Use `other(string)` only as a temporary escape hatch. If it becomes common,
  promote the case to a real variant.

## Resources Vs Functions

Use a resource when the host owns state across calls:

```wit
resource file {
  read: func(n: u32) -> result<list<u8>, fs-error>;
  write: func(bytes: list<u8>) -> result<u32, fs-error>;
  stat: func() -> result<file-stat, fs-error>;
}
```

Use a plain function when the call has no lasting host-owned handle:

```wit
stat: func(path: string) -> result<file-stat, fs-error>;
get: func(url: string) -> result<list<u8>, net-error>;
```

Choose a resource when:

- The app needs repeated operations on the same host object.
- The host must control lifetime.
- The value cannot be copied safely into app memory.
- Future calls need a cursor, buffer, stream, socket, window, or device session.

Choose a function when:

- The call is request-response.
- All data can be copied in and out.
- There is no cleanup beyond returning the result.

## Error Style

Most calls should return `result<T, module-error>`.

```wit
read: func(n: u32) -> result<list<u8>, io-error>;
open: func(path: string, mode: open-mode) -> result<file, fs-error>;
```

Use typed errors so apps can handle normal failures:

```wit
variant fs-error {
  not-found,
  permission-denied,
  invalid-path,
  io(string),
}
```

Rules:

- Every capability-protected module must have `permission-denied`.
- Use module-specific errors: `fs-error`, `net-error`, `io-error`.
- Use variants for expected failures.
- Trap only for runtime bugs, invalid ABI state, or exhausted runtime resources.
- Do not return raw OS error numbers. Translate them at the adapter boundary.

For example, a missing file is not a trap. It is `fs-error.not-found`.

## Capability Names

Capabilities are not WIT syntax, but every protected WIT call needs a matching
capability shape.

Examples:

| WIT call | Capability |
|---|---|
| `fs.files.open(path, read)` | `fs.read:<path-or-glob>` |
| `fs.files.open(path, write)` | `fs.write:<path-or-glob>` |
| `net.http-client.get(url)` | `net.connect:<host>:<port>` |
| `time.clock.now-millis()` | `time.clock` |
| `io.stdio.stdout()` | `io.stdout` |

Rules:

- The capability name should describe the permission, not the function name.
- Resource scopes should be human-readable: paths, host:port pairs, device IDs.
- Only harmless things are allowed without asking: printing, arguments, locale,
  the clock, a window. Files, network and devices always ask.
- If a WIT call reaches the host OS, decide its capability before merging it.

## Comments

Use WIT comments for anything that will help an app author:

```wit
/// Return the current wall-clock time in milliseconds since Unix epoch.
now-millis: func() -> u64;
```

Rules:

- Write comments for public interfaces, records, resources, and non-obvious
  functions.
- Say what the API means, not how the current Rust adapter happens to work.
- Mention units, ordering, encoding, and limits.
- Keep comments stable. The generated API reference publishes them.

## Versioning

Apps already in people's hands were built against these files, so:

- Add new abilities as a new interface beside the old ones. An app built before
  it existed keeps working.
- Removing a function, changing a field type, or renaming a case is breaking. It
  needs an ADR and a new module version.
- An app's world imports exact module versions.

Before merging a new interface, read it as someone writing an app for a phone and
for a desktop. The names should make sense for both.

## The Three Systems Test

Before adding a type, write down how it maps to Linux, macOS and Windows. If it
is also for phones, it should map naturally to at least three of Windows, Linux,
macOS, Android and iOS. A type that only fits one system belongs in that
system's adapter.

## Review Checklist

Before a WIT PR merges:

- Package and interface names are kebab-case and versioned.
- Every function has a clear host behavior.
- Every protected call has a capability shape.
- Errors are typed and include `permission-denied` where needed.
- Resources are used only for host-owned state.
- Units are named in fields and docs.
- The generated API reference is updated.
- The relevant sample app still reads naturally through the Rust SDK.
- Any hard-to-reverse choice has an ADR.

Small WIT is good WIT. Add the narrow thing we can support everywhere, then grow
it after real apps prove the missing shape.
