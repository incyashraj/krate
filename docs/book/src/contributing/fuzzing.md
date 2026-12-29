# Fuzzing

Fuzzing feeds random input to the code that reads things from strangers, looking
for a crash. Krate fuzzes four places:

| Target | What it tests |
|---|---|
| `bundle_open` | Opening a `.krate` file |
| `manifest_parse` | Reading a manifest |
| `logical_path_parse` | Turning an app's file path into a safe one |
| `policy_match` | Deciding whether a permission covers a call |

They run every night on GitHub, and each night starts from the inputs earlier
ones found.

## Run them yourself

```sh
cargo install cargo-fuzz --locked
rustup toolchain install nightly --profile minimal
scripts/run-phase2-fuzz-smoke.sh
```

That gives each target 30 seconds. To stay on one for longer:

```sh
cargo +nightly fuzz run bundle_open -- -max_total_time=300
```

A crash is saved under `fuzz/artifacts/`. If it could let an app past its
permissions, [report it privately](https://github.com/incyashraj/krate/blob/main/SECURITY.md).
Otherwise open an issue and attach the file.
