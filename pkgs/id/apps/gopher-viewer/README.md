# Gopher Viewer App (`gopher-viewer`)

Multi-platform RFC 1436 Gopher client state machine.

## Capabilities & Invariants

- **RFC 1436 Gophermap Parser**: Parses tab-separated `(type, display, selector, host, port)` entries up to the `.` terminator across types `i`, `0`, `1`, `7`, `h`, `9`, `g`, `I`.
- **Search Selector (`7`)**: Generates RFC 1436 search result menus echoing the user query.
- **RFC 1436 Dot-Unstuffing**: Unstuffs leading `..` to `.` on Type-0 text documents and `unstuff` commands.
- **Malformed-Line Degradation**: Lines missing tabs or containing ANSI ESC sequences safely degrade to informational type `i` with `degraded: true` and zero `0x1B` bytes.

## Commands

- `open <selector>` — Open Gophermap menu (`/`, `/dir/guides`) or Type-0 text doc (`/doc/1`).
- `follow <index>` — Follow 1-based item index from the active menu.
- `search <query>` — Query Type-7 search selector and render results menu.
- `parse <raw>` — Parse raw Gophermap text with safe malformed-line degradation.
- `unstuff <raw>` — Apply RFC 1436 dot-unstuffing to raw document lines.
- `back` — Return to previous selector in history.
- `quit` — End session.

## Build & Test

```bash
roc test pkgs/id/apps/gopher-viewer/core/main.roc
bash pkgs/id/apps/gopher-viewer/program/build.sh
bash pkgs/id/apps/gopher-viewer/web/build.sh
bash pkgs/id/apps/gopher-viewer/stdio/build.sh
```
