# Telnet Viewer

Multi-platform Roc Telnet client state machine (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- RFC 854 / 857 (`ECHO=1`) / 858 (`SGA=3`) / 1073 (`NAWS=31`) / 1091 (`TTYPE=24`) IAC option negotiation state machine and command log (`WILL`, `WONT`, `DO`, `DONT`, `SB NAWS`, `SB TTYPE`).
- `#13929 Q4` plaintext non-loopback security gate: permits loopback (`127.0.0.1`, `::1`, `localhost`, `127.*`) in plaintext, refuses non-loopback hosts with `plaintext_gate_refused` (`plaintext_non_loopback_refused`) unless `overlay=true` is explicitly enabled.
- Clean NVT text echo (`ECHO:<text>`) with zero ANSI escape sequences (`0x1B`).
- Semantic JSON v1 views (`Ui.render_json`), JSON records (`RocJson.encode`), and total `snapshot`/`restore`.

## Commands

- `connect <host> [port] [overlay=true|false]`
- `iac <will|wont|do|dont> <echo|sga|naws|ttype>`
- `resize <cols> <rows>`
- `ttype <name>`
- `send <text>`
- `disconnect`
- `quit`
