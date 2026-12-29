# Work on the Go SDK

This page is for people who want to help bring Go to Krate. To write an app
today, see [Your first command-line app](first-rust-cli.md).

## Get ready

Install Go, TinyGo and `wasm-tools`, then clone the repository:

```sh
git clone https://github.com/incyashraj/krate.git
cd krate
krate doctor
```

`krate doctor` lists the versions it found.

## The examples

| Example | What it does |
|---|---|
| `packages/sdk-go/examples/krate-clock` | Prints the time |
| `packages/sdk-go/examples/krate-cat` | Prints a file |
| `packages/sdk-go/examples/krate-curl` | Fetches a web address |

Check that the package has the names and files it should:

```sh
node packages/sdk-go/scripts/check-shape.mjs
```

## Build them

```sh
scripts/build-phase2-go-variant-smoke.sh
```

This compiles the three examples with TinyGo. Then see what they import:

```sh
scripts/promote-phase2-go-runtime-fixtures.sh
```

It lists every import that is not Krate's. When that list is empty, the examples
join the tests that already run the Rust and TypeScript ones.

## Where the work is

The helpers in `packages/sdk-go/krate` need TinyGo bindings generated from
[`wit/krate/phase2`](https://github.com/incyashraj/krate/tree/main/wit/krate/phase2),
and TinyGo's own start-up and printing have to stop calling `wasi:*`. Open an
issue before you start, so we can share what we know.
