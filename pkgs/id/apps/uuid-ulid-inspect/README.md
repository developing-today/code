# UUID & ULID Inspector

Decode a UUID or a ULID offline. For a UUID the panel shows the version and variant read from the bits, and for versions 1, 6 and 7 the embedded time in UTC, the clock sequence and the node. For a ULID it shows the millisecond time, the 80 random bits and the same 128 bits written as a UUID. Every UUID is also shown as a ULID, so the two forms convert both ways.

Enter `inspect 01AN4Z07BY79KA1307SR9X4MV3` on the line-based host: that ULID carries 1,465,824,320,894 Unix milliseconds, which is 2016-06-13T13:25:20.894Z. `inspect 017F22E2-79B0-7CC3-98C4-DC0C0C07398F` decodes the RFC 9562 version 7 example as 2022-02-22T19:22:22.000Z. `compare` takes two identifiers and says which sorts first and how far apart their times are; `sort` orders 2 to 8 identifiers as 128-bit numbers. `save` keeps the inspected identifier (up to 8) and `forget` clears them. The `example`, `help` and `reset` commands work across hosts.

`challenge [seed]` starts an arcade game over a rotating pool of eight identifier questions (kind/version, earlier ULID, embedded year, spot the invalid, nil UUID): reach 300 points in 5 rounds to win, with a grade from S to C. `answer <text>` is case-insensitive and accepts variants like `v4`, `version 4` and `uuid-v4`; a correct answer scores 100/60/30 by attempt plus a streak bonus, `hint` costs 25 once per round, `next` advances after a resolved round, and `lab` (or `challenge off`) exits. The view shows an `[Example] [Challenge] [Hint] [Next] [Help] [Reset]` button row and a DANGER warning on the last attempt.

A UUID may be 36 characters with dashes, 32 hex digits, wrapped in braces or prefixed with `urn:uuid:`, in either case. A ULID is 26 Crockford base-32 characters, and the first must be 0 to 7 so the value fits in 128 bits. Version 1 and 6 times keep their full 100-nanosecond precision. The nil and max UUIDs are named. The app makes no identifiers and no network requests. Commands are single-line and capped at 400 UTF-8 bytes (`core/App.roc`).

## Platforms, build, and test

Per `app.toml` (`id = "uuid-ulid-inspect"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/uuid-ulid-inspect` with `mode = "adapter"`), this pure, permission-free app (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/uuid-ulid-inspect-web.wasm"`) targets `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` from the shared `core/App.roc` package:

```sh
roc test core/main.roc        # 49 in-source expect checks in core/App.roc
bash program/build.sh         # builds program/uuid-ulid-inspect.wasm (roc-world)
bash web/build.sh             # builds web/uuid-ulid-inspect-web.wasm (roc-web-wasm)
bash stdio/build.sh           # builds stdio/uuid-ulid-inspect-stdio (roc-stdio)
node test-web.mjs             # BigInt/Date differential oracle against web/uuid-ulid-inspect-web.wasm
```
