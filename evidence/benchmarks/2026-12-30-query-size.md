# Query as one .krate: its size

Query is a SQL client with its own database (`apps/krate-query`). This is the
file anybody gets from its public link.

```
$ curl -sL "https://hub.krate.tech/a/vb86eea49e9a?download=1" -o query.krate
$ stat -f %z query.krate
24893
$ shasum -a 256 query.krate
d2cffc3c7ebb7efe9ecc4eac8fda823def57562d90a35c11e42e9943b8145d60  query.krate
```

24,893 bytes is 24.9 KB. Measured 2026-12-30.
