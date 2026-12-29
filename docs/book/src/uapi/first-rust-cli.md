# Your first command-line app

You will build a small Rust program that prints a file, run it with and without
permission, and see what Krate does each time. It takes a few minutes. For an app
with a window, start from the
[template](https://github.com/incyashraj/krate-app-template) instead.

## Get ready

You need [Krate](../quickstart.md#get-krate), Rust, and two pieces for building
WebAssembly components:

```sh
rustup target add wasm32-wasip1
cargo install cargo-component --locked --version 0.21.1
krate doctor
```

`krate doctor` checks the machine and says what is missing. Then get the sample:

```sh
git clone https://github.com/incyashraj/krate.git
cd krate/apps/krate-cat
```

## The code

`src/lib.rs` reads each path it was given and prints the file. The heart of it:

```rust
let file = match fs::open(path, OpenMode::Read) {
    Ok(file) => file,
    Err(FsError::PermissionDenied) => {
        let _ = write_error(&stderr, "permission denied", path);
        return 5;
    }
    // other errors
};
```

`fs`, `stderr` and the arguments all come from the `krate` crate. The program
never calls `std::fs`, so the only files it can reach are the ones Krate hands
it.

## What it asks for

`manifest.toml` lists what the program wants:

```toml
[[capabilities]]
cap = "fs.read:./fixtures/**"
rationale = "Read test fixture files"
required = true
```

Ask Krate to explain it:

```sh
krate manifest explain manifest.toml
```

Printing and reading arguments are allowed by default. Reading the `fixtures`
folder is not, so it says `launch grant needed  yes`.

## Build it

```sh
cargo component build --release --target wasm32-wasip1
```

The result is `target/wasm32-wasip1/release/krate_cat.wasm`.

## Run it

```sh
mkdir -p fixtures
echo "hello from Krate" > fixtures/hello.txt
krate run --auto-grant --manifest manifest.toml \
  target/wasm32-wasip1/release/krate_cat.wasm -- fixtures/hello.txt
```

```text
hello from Krate
```

`--auto-grant` allows everything the manifest lists. Use `--prompt` to be asked
instead, or `--grant 'fs.read:fixtures/**'` to allow one thing.

## Run it without permission

```sh
krate run --manifest manifest.toml \
  target/wasm32-wasip1/release/krate_cat.wasm -- fixtures/hello.txt < /dev/null
```

```text
This app needs permission it was not given, so it did not run.
It needs to:
  - read files in fixtures (fs.read:fixtures/**)
```

It stopped before the program started, with exit code 5.

## Make it one file

```sh
krate pack target/wasm32-wasip1/release/krate_cat.wasm \
  --manifest manifest.toml --output cat.krate
krate inspect cat.krate
```

`cat.krate` is the whole app. It runs the same on macOS, Windows and Linux.

## Check it

`krate check-app .` builds an app folder and tests it the way Studio does. It
stops at the first stage that fails and says how to fix it:

| Stage | Exit code | What it checks |
|---|---|---|
| layout | 10 | The folder has the files an app needs |
| manifest | 11 | The manifest is valid |
| build | 12 | It compiles |
| imports | 13 | It imports only Krate's interfaces |
| run | 14 | It runs |
| shoot | 15 | A windowed app draws a real frame |
| usability | 16 | It stays open, follows a resize and answers a click |
| screens | 17 | It fits a phone, a tablet and a desktop window |
| phone | 18 | It runs at a good speed on the engine a phone uses |

`--json` prints the result for scripts, and `--shoot frame.png` saves the first
frame as a picture.

## Next

- [Rust SDK](rust-sdk.md): everything the crate gives you
- [Create and share an app](../create-and-share.md): publish it and get a link
- [What Krate can do](../limits.md): what works on each system
