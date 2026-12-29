# Hexview

A hex viewer for looking inside any file, as a command-line tool and a window in
one Krate app. The terminal output comes from [hexyl](https://github.com/sharkdp/hexyl)
by David Peter, adapted under its MIT license from version 0.17.0 (revision
`6ecc29b9c8c84d08a7e860f7f69c22b113b480ea`). The window is new. This is an
independent adaptation; `NOTICE` and `LICENSE-MIT` travel with the source and
inside the app.

## In the window

A hex and ASCII grid with hexyl's colors, a byte inspector, paging, selection,
and search by text or by bytes (`hex: 89 50 4e 47`). It reads one page at a time,
so files over 1 GiB are fine. It never writes to your file.

- **Open file** picks a file. Click a byte to inspect it.
- Cmd or Ctrl with F searches, with G jumps to an offset, with C copies as hex.
- Arrow keys, Home, End, Page Up and Page Down move around.

## In a terminal

Positions, squeezing, byte ranges and skips, 1 to 16 panels, groups of 1 to 8
bytes, either endianness, bases 2, 8, 10 and 16, borders, a color gradient, plain
output and C arrays. In 92 comparisons on macOS its output matched hexyl's byte
for byte.

It differs from hexyl in a few places. Color is on unless you pass
`--color never`, it prints two panels unless you pass `--panels`, and it reads
files from the folder it was granted.

## Build and run

From the repository root, with `krate` installed:

```sh
cargo component build --release --manifest-path apps/krate-hexview/Cargo.toml
krate pack --manifest apps/krate-hexview/manifest.toml --output /tmp/Hexview.krate \
  apps/krate-hexview/target/wasm32-wasip1/release/krate_hexview.wasm
krate run /tmp/Hexview.krate --prompt
```

For a dump in the terminal, put the file in a folder called `input`:

```sh
krate run --headless --auto-grant /tmp/Hexview.krate -- \
  --dump --color never -n 256 input/example.bin
```

Pass `-` to read standard input.

## Tests

```sh
cargo test --manifest-path apps/krate-hexview/Cargo.toml
```

`tests/parity.py` compares the terminal output with a native hexyl,
`tests/viewer.py` checks the window, and `tests/benchmark.py` times both. Each
one lists its options with `--help`.
