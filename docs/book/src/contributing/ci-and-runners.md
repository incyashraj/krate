# CI and runners

Every pull request and every push to `main` runs the quick checks on GitHub's
machines:

- formatting and clippy, including the iPhone and Android code
- the workspace tests on Linux, and the library tests on macOS and Windows
- the Studio tests
- that the SDK, its generated bindings and the API reference match the interfaces
- that this book builds

They have to pass before a PR is merged.

## The full run

Every night, and before a release, the full run adds:

- the whole test suite on Linux, macOS and Windows
- the apps that were ported to Krate, opened from the same file on all three
- benchmarks
- the dependency and license audit

A maintainer can start one by hand from **Actions**, **CI**, **Run workflow**,
with `full` ticked. If your change touches a system you cannot test on, say so in
the PR and ask for one.

Fuzzing has [its own nightly run](fuzzing.md).

## Run the same checks at home

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace
sh scripts/check-uapi.sh
scripts/check-dependencies.sh
```

`check-uapi.sh` needs `wasm-tools`, and `check-dependencies.sh` needs
`cargo-deny`.

## Use your own machine as a runner

In your fork, the **Self-hosted CI** workflow runs the full set on a computer of
yours. Add one under **Settings**, **Actions**, **Runners**, give it the label
`krate-local`, start it with `./run.sh`, then run the workflow from **Actions**.
A runner takes any job sent to it, so stop it when you are done.
