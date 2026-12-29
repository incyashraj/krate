# Fuzz targets

| Target | What it tests |
|---|---|
| `bundle_open` | Opening a `.krate` file |
| `manifest_parse` | Reading a manifest |
| `logical_path_parse` | Turning an app's file path into a safe one |
| `policy_match` | Deciding whether a permission covers a call |

They run every night. To run them yourself, see
[Fuzzing](../docs/book/src/contributing/fuzzing.md).
