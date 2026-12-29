# Widget parity

Which widgets draw on which system. A tool writes this page from the drawing
code, so it always matches:
`cargo run -p krate-tools --bin check-widget-parity -- --write`.

**17 of 17 widgets work on all three systems.**

| Widget | macOS | Windows | Linux | Everywhere |
| --- | --- | --- | --- | --- |
| `button` | yes | yes | yes | **yes** |
| `canvas` | yes | yes | yes | **yes** |
| `checkbox` | yes | yes | yes | **yes** |
| `grid` | yes | yes | yes | **yes** |
| `image` | yes | yes | yes | **yes** |
| `list-view` | yes | yes | yes | **yes** |
| `progress` | yes | yes | yes | **yes** |
| `radio` | yes | yes | yes | **yes** |
| `scroll` | yes | yes | yes | **yes** |
| `slider` | yes | yes | yes | **yes** |
| `stack` | yes | yes | yes | **yes** |
| `switch` | yes | yes | yes | **yes** |
| `tabs` | yes | yes | yes | **yes** |
| `text` | yes | yes | yes | **yes** |
| `text-area` | yes | yes | yes | **yes** |
| `text-field` | yes | yes | yes | **yes** |
| `tree-view` | yes | yes | yes | **yes** |

## Gaps

- macOS only: none
- Windows and Linux only: none
- Not implemented anywhere: none
