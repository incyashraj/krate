# Your first TypeScript app

You will compile a small JavaScript program into a WebAssembly component and run
it on Krate, with and without permission to read a file.

## Get ready

You need [Krate](../quickstart.md#get-krate), Node.js, and the repository:

```sh
git clone https://github.com/incyashraj/krate.git
cd krate
```

## The code

`test/integration/language-variants-src/krate-ts-cat.mjs` prints each file it is
given. It imports Krate's interfaces directly and exports `run`, which is where
Krate starts it. The same program written with the TypeScript SDK is in
`packages/sdk-ts/examples/krate-cat.ts`.

## Build it

```sh
npx @bytecodealliance/jco componentize \
  test/integration/language-variants-src/krate-ts-cat.mjs \
  --wit wit/krate/phase2 --world-name cli --disable all --out cat.wasm
```

`--disable all` leaves out the system access `jco` would add by default, so the
program has only what Krate gives it.

## Run it

```sh
mkdir -p notes
echo "hello from Krate" > notes/hello.txt
krate run --grant 'fs.read:notes/**' cat.wasm -- notes/hello.txt
```

```text
hello from Krate
```

Leave out `--grant` and Krate refuses to open the file. The program prints
`read failed` and exits with code 21.

## Check the SDK

If you change the SDK itself, this confirms its files and exports are in order:

```sh
npm --prefix packages/sdk-ts run check:shape
```
