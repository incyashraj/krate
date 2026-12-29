# Krate TypeScript SDK (early)

Write command-line programs for Krate in TypeScript or JavaScript. `jco` compiles
them into a WebAssembly component that runs like any other Krate app, permissions
included. The SDK covers `io`, `fs`, `net`, `time` and `locale`.

```ts
import { io, net } from "@krate/sdk";

const url = io.args()[0] ?? "http://127.0.0.1/";
const body = net.getText(url);
io.print(body);
```

[Build and run one](https://krate.tech/docs/uapi/first-typescript-cli.html). The
examples are in [`examples/`](examples). For an app with windows, use the
[Rust SDK](https://krate.tech/docs/uapi/rust-sdk.html).
