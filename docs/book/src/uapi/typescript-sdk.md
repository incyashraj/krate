# TypeScript SDK (early)

You can write command-line programs for Krate in TypeScript or JavaScript. The
compiler, `jco`, packs a JavaScript engine in with your code, and the result runs
like any other Krate app, permissions included. The engine makes each program
about 13 MB.

The SDK covers `io`, `fs`, `net`, `time` and `locale`. For an app with windows,
use the [Rust SDK](rust-sdk.md).

## What the code looks like

```typescript
import { io, net } from "@krate/sdk";

const url = io.args()[0];

if (!url) {
  io.eprintln("usage: fetch <url>");
  throw new Error("missing url");
}

io.print(net.getText(url));
```

Reach files and the network through the SDK. Node's own modules, such as
`node:fs`, are not there.

The package and its examples are in
[`packages/sdk-ts`](https://github.com/incyashraj/krate/tree/main/packages/sdk-ts).
It is not on npm yet, so use it from a copy of the repository.

[Build and run one](first-typescript-cli.md).
