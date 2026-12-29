# Krate in the official MCP Registry

Published as `tech.krate/krate` since 2026-11-21, proved by the HTTP key at
krate.tech/.well-known/mcp-registry-auth. To publish a new version: bump `version` here with `MCP_SERVER_VERSION`, then `mcp-publisher login http --domain krate.tech` and `mcp-publisher publish` from this folder. `server.json` here is the entry for the hub's remote MCP
server (`https://hub.krate.tech/mcp`, streamable HTTP, OAuth sign-in) in the
official MCP Registry, https://registry.modelcontextprotocol.io.

It follows the 2025-12-11 schema
(https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json)
and validates against it. A remote-only server needs no `packages` entry, so
there is no npm or PyPI ownership check; the registry checks only that the
publisher controls the namespace in `name`
(https://github.com/modelcontextprotocol/registry/blob/main/docs/modelcontextprotocol-io/remote-servers.mdx).

Keep `version` in step with `MCP_SERVER_VERSION` in `../src/mcp.js`, and publish
again whenever it changes. `description` is capped at 100 characters by the
schema.

## Which name, which proof

The name is `tech.krate/krate`: the reverse-DNS form of krate.tech. That
namespace needs proof that the publisher controls krate.tech, by DNS or by HTTP
(https://github.com/modelcontextprotocol/registry/blob/main/docs/modelcontextprotocol-io/authentication.mdx).
It is the better name: people see that the name and the server address belong
to the same publisher.

The fallback is `io.github.incyashraj/krate`, proved by signing in to GitHub as
incyashraj with `mcp-publisher login github`. Change `name` to that before
publishing if you take this route.

## Steps to publish

1. Install the publisher:

   ```sh
   brew install mcp-publisher
   ```

2. Make a key pair, outside the repository. macOS's own `openssl` cannot make
   Ed25519 keys; use Homebrew's OpenSSL 3:

   ```sh
   mkdir -p ~/.krate-mcp-registry && cd ~/.krate-mcp-registry
   OPENSSL=/opt/homebrew/opt/openssl@3/bin/openssl   # brew install openssl@3
   $OPENSSL genpkey -algorithm Ed25519 -out key.pem
   PUBLIC_KEY="$($OPENSSL pkey -in key.pem -pubout -outform DER | tail -c 32 | base64)"
   echo "v=MCPv1; k=ed25519; p=${PUBLIC_KEY}"
   ```

   `key.pem` is the private key. Never commit it.

3. Prove krate.tech, one of two ways:

   - **DNS:** add a TXT record on the apex `krate.tech` (not on a
     subdomain) with the value the last command printed:
     `v=MCPv1; k=ed25519; p=<PUBLIC_KEY>`. Then:

     ```sh
     MCP_PRIVATE_KEY="$($OPENSSL pkey -in key.pem -noout -text | sed -n '/priv:/,/pub:/p' | sed '1d;$d' | tr -d ' :\n')" \
       mcp-publisher login dns --domain krate.tech
     ```

   - **HTTP:** serve that same line as the whole body of
     `https://krate.tech/.well-known/mcp-registry-auth` (status 200, no
     redirect). It is one file, `docs/landing/.well-known/mcp-registry-auth`,
     and a site deploy. Check it the way the registry fetches it:

     ```sh
     curl -sS -H 'Accept: text/plain' -A 'mcp-registry/1.0' https://krate.tech/.well-known/mcp-registry-auth
     ```

     Then:

     ```sh
     MCP_PRIVATE_KEY="$($OPENSSL pkey -in key.pem -noout -text | sed -n '/priv:/,/pub:/p' | sed '1d;$d' | tr -d ' :\n')" \
       mcp-publisher login http --domain krate.tech
     ```

4. Publish, from this folder:

   ```sh
   cd cloud/worker/mcp-registry
   mcp-publisher publish
   ```

5. Check it is listed:

   ```sh
   curl "https://registry.modelcontextprotocol.io/v0.1/servers?search=tech.krate/krate"
   ```

The Claude Code plugin ([krate-claude-plugin](https://github.com/incyashraj/krate-claude-plugin))
carries the same address in its `plugin.json`.
