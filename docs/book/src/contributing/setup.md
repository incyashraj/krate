# Setting up your environment

You need [Rust](https://rustup.rs/) through rustup, Git, and your system's build
tools. The repository pins its Rust version in `rust-toolchain.toml`, and rustup
installs it the first time you build. On Linux, install the packages listed in
[Building Krate from source](https://github.com/incyashraj/krate/blob/main/docs/build.md)
first.

## Clone and build

```sh
git clone https://github.com/incyashraj/krate.git
cd krate
cargo build --workspace
cargo test --workspace
```

The first build compiles everything and takes a while. After that only what
changed is rebuilt. If it fails, [tell us](https://github.com/incyashraj/krate/issues/new?template=bug_report.md)
your system and the error.

The program you built is `target/debug/krate`. If you have Krate installed too,
plain `krate` still runs the installed one, so use the full path to try your
change.

## Extra tools

You only need these for the work they name:

| Tool | For |
|---|---|
| `cargo-component` 0.21.1 | Building Krate apps |
| `wasm-tools` | Looking inside WebAssembly components |
| `mdbook` 0.4.40 | These docs |
| `node` and `jco` | The TypeScript SDK |
| `go` and `tinygo` | The Go SDK |

`target/debug/krate doctor` says which of the app-building tools you have.

## Before you open a PR

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace
```

## Work on the docs

```sh
cargo install mdbook --locked --version 0.4.40
mdbook serve docs/book
```

Then open <http://localhost:3000>. The page reloads as you edit.
