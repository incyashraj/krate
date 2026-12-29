# Krate Go SDK (early)

A preview of writing Krate apps in Go: packages for `io`, `fs`, `net`, `time` and
`locale`, with three example programs. The API is here to read and try. Go
programs run on Krate once TinyGo's `wasi:*` calls are replaced with Krate's own
interfaces, and until then the helpers return an error that says so.

```go
package main

import (
    krateio "github.com/incyashraj/krate/packages/sdk-go/krate/io"
    kratenet "github.com/incyashraj/krate/packages/sdk-go/krate/net"
)

func main() {
    args := krateio.Args()
    if len(args) == 0 {
        krateio.Eprintln("usage: fetch <url>")
        return
    }

    body, err := kratenet.GetText(args[0])
    if err != nil {
        krateio.Eprintln(err.Error())
        return
    }

    krateio.Print(body)
}
```

The examples are in [`examples/`](examples). To help finish it, read
[Work on the Go SDK](https://krate.tech/docs/uapi/first-go-cli.html). To ship an
app today, use the [Rust SDK](https://krate.tech/docs/uapi/rust-sdk.html).
