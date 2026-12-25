# JWT Structure Inspector

Paste a JSON Web Token to see its header and payload as indented JSON, what each registered claim means, and whether it has expired at a time you choose. The signature is **never verified**: anyone can make a token that decodes the same way, so treat what it says as a claim, not a fact.

Commands:

- `decode <token>` decodes a token; `decode Bearer <token>` works too, as copied from an Authorization header.
- `now <time>` sets the moment that `exp`, `nbf` and `iat` are compared with, as `2026-12-15`, `2026-12-15T08:30:00Z` or Unix seconds like `1797292800`. Times are UTC.
- `example`, `help` and `reset` work across hosts.
- Arcade challenge mode: `challenge` starts a 5-round game over built-in tokens (expired, not-yet-valid, `alg none`, missing `exp`, subject claim) at a fixed `now` of 1797292800. Reach 300 points to win (100/60/30 per try, plus a streak bonus; `hint` costs 25, once per round). `answer <text>` answers (case-insensitive), `next` advances after a finished round, and `lab` or `challenge off` exits. Game state survives snapshot/restore; older snapshots restore with the game off.

Worked example: `example` sets now to 2026-12-15 and decodes an HS256 token whose `exp` is 1893456000, which reports `expires 2030-01-01, not yet expired; at 00:00:00 UTC, in 1113 days`. A token is expired from its `exp` second on, as RFC 7519 section 4.1.4 says, and `alg none` is called out as unsigned.

A part that is not base64url names its first bad character by position in the part and in the whole token, and a part that is not a JSON object names the JSON error and its position in the decoded text. The previous view stays on screen. The token goes nowhere: declared in `app.toml` (`id = "jwt-inspect"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/jwt-inspect`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/jwt-inspect-web.wasm"`, `purity = "pure"`, `permissions = []`), the app makes no network requests, targets all 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), returns `wants = |_model| "{}"`, and includes 35 inline `expect` tests in `core/App.roc`.

Decoding uses the pure Roc packages [id-encoding](../../packages/id-encoding/README.md) and [id-json](../../packages/id-json/README.md). `test-web.mjs` checks the app against Node's base64url, `JSON.stringify` and `Date`.

## Platforms and build

`app.toml` declares `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/jwt-inspect-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
