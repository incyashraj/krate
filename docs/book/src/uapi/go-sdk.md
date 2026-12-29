# Go SDK (early)

The Go SDK is a preview of what writing Krate apps in Go will look like. It has
packages for `io`, `fs`, `net`, `time` and `locale`, and three example programs.
You can read it and try the API today. Go programs do not run on Krate yet,
because the TinyGo compiler still adds `wasi:*` imports that Krate refuses.

To ship an app now, use the [Rust SDK](rust-sdk.md). C and C++ run too.

## What the code looks like

```go
package main

import (
    krateio "github.com/incyashraj/krate/packages/sdk-go/krate/io"
    kratenet "github.com/incyashraj/krate/packages/sdk-go/krate/net"
)

func main() {
    args := krateio.Args()
    if len(args) == 0 {
        _ = krateio.Eprintln("usage: fetch <url>")
        return
    }

    body, err := kratenet.GetText(args[0])
    if err != nil {
        _ = krateio.Eprintln(err.Error())
        return
    }

    _ = krateio.Print(body)
}
```

The SDK and its examples are in
[`packages/sdk-go`](https://github.com/incyashraj/krate/tree/main/packages/sdk-go).

## Help finish it

What is left is replacing TinyGo's `wasi:*` calls with Krate's own interfaces.
[Try the build](first-go-cli.md) to see where it stands, and say hello in
[Discussions](https://github.com/incyashraj/krate/discussions) if you want to
take it on.
