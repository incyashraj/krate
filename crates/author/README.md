# krate-author

The step that turns a request into the source of a Krate app. `krate create` and
Krate Studio use an AI agent for it. This crate holds the built-in generator,
which writes the same app every time, so the whole path can be tested without an
AI.

## The path

1. **Write.** Produce `Cargo.toml`, `src/lib.rs` and `manifest.toml` from the
   request. The built-in kinds are a word counter, a checklist and a voice-driven
   teleprompter.
2. **Build.** `cargo-component` compiles it. A `wasi:*` import fails here.
3. **Pack.** `krate pack` puts the code and manifest into one `.krate`.
4. **Prove the permissions.** Run it with its permission and it works. Run it
   without and it stops before starting, with exit code 5.

Run all four:

```sh
scripts/author-krate.sh
```

It writes a transcript of every step, the app's output and the finished `.krate`
under `evidence/authoring/`.

## Use your own agent

```sh
scripts/author-krate.sh --author-cmd '<command that writes the app>'
```

The command gets `KRATE_APP_DIR`, `KRATE_APP_NAME` and `KRATE_REQUEST` in its
environment, and writes the three files into `KRATE_APP_DIR`. Build, pack and
permissions are then checked the same way. `krate create --author-cmd` takes the
same kind of command.
