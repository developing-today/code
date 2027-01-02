# JWT Structure Inspector

Paste a JSON Web Token to see its header and payload as indented JSON, what each registered claim means, and whether it has expired at a time you choose. The signature is **never verified**: anyone can make a token that decodes the same way, so treat what it says as a claim, not a fact.

Commands:

- `decode <token>` decodes a token; `decode Bearer <token>` works too, as copied from an Authorization header.
- `now <time>` sets the moment that `exp`, `nbf` and `iat` are compared with, as `2026-12-15`, `2026-12-15T08:30:00Z` or Unix seconds like `1797292800`. Times are UTC.
- `example`, `help` and `reset` work across hosts (commands are case-insensitive; `decode bearer <token>` works too).
- Arcade challenge mode: `challenge` (alias `play`) starts a 5-round game over built-in tokens at a fixed `now` of 1797292800; the seed rotates which token each round gets and picks one of two question sets (variant 0, seeds 0-4, is the legacy set; seed 0 keeps the original order), so order and answers vary by seed and by game. Finish all 5 rounds at or over the level goal to win (400/475/525 pts for levels 1/2/3; 100/60/30 per try, plus a streak bonus any wrong answer resets; level-1 tries shrink 3/3/2/2/1, and higher levels cut tries further). Grades run S/A/B/C/D/F (S at goal+100, F under half the goal, including on a loss). Winning escalates the next game a level via `next`/`challenge`; losing eases it a level (floor 1) with an extra round-1 try (relief, consumed by quitting that game), while quitting a live game keeps the level with no relief. `hint` adds 25 pts of hint debt, once per round, deducted from later awards — never free at score 0 or on a failed round, unpaid debt carries across games and survives reset/restore, and hints are refused at 100 pts owed. Only the header/payload JSON is shown during a round — the Claims verdict lines and lint warnings that would spell out answers are withheld — and lab commands (`decode`, `now`, `leeway`, `lint`, `example`, presets, …) are locked while a game is on. `answer <text>` answers (case-insensitive, alias `a`), `next` advances after a finished round, `quit` abandons a live game and is recorded (level and hint debt kept), and `lab`/`challenge off` exits. Commands are case-insensitive with aliases, every rejection is a loud `ERROR:` with zero state change (steps/history included), and the state-aware declared row (e.g. `Buttons: [hint] [quit] [help] [reset]` in a live round, with `[hint]` omitted at the debt cap) lists verbatim commands the text box/terminal also accepts; every view shows `GOAL:`/`SCORE:`/`GRADE:`/`DANGER:` labels. `reset` preserves presets, pin, leeway, level and record, and resetting a live game records a quit. Game state survives snapshot/restore; crafted snapshots claiming an unreachable game (including seed-picked variants and hint-debt erasure) restore with the game off and per-game fields zeroed, and older snapshots restore additively (legacy text snapshots byte-identical, default encode unchanged).

Worked example: `example` sets now to 2026-12-15 and decodes an HS256 token whose `exp` is 1893456000, which reports `expires 2030-01-01, not yet expired; at 00:00:00 UTC, in 1113 days`. A token is expired from its `exp` second on, as RFC 7519 section 4.1.4 says, and `alg none` is called out as unsigned.

A part that is not base64url names its first bad character by position in the part and in the whole token, and a part that is not a JSON object names the JSON error and its position in the decoded text. The previous view stays on screen. The token goes nowhere: declared in `app.toml` (`id = "jwt-inspect"`, `name = "JWT Structure Inspector"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/jwt-inspect"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/jwt-inspect-web.wasm"`, `purity = "pure"`, `permissions = []`), the app makes no network requests, targets all 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), returns `wants = |_model| "{}"`, and includes 52 inline `expect` tests in `core/App.roc`.

Decoding uses the pure Roc packages [id-encoding](../../packages/id-encoding/README.md) and [id-json](../../packages/id-json/README.md). `test-web.mjs` checks the app against Node's base64url, `JSON.stringify` and `Date`.

## Manifest & Platforms

Declared in `app.toml`:

- **Identity:** `id = "jwt-inspect"`, `name = "JWT Structure Inspector"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/jwt-inspect"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/jwt-inspect-web.wasm"`)
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc:86` declares `wants = |_model| "{}"` under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); 52 inline `expect` checks in `core/App.roc`)
- **Build & test:** From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/jwt-inspect/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/jwt-inspect/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/jwt-inspect/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/jwt-inspect/stdio/build.sh
node pkgs/id/apps/jwt-inspect/test-web.mjs
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl`/`arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`core/App.roc:86`)**: `wants = |_model| "{}"` declares
  zero subscriptions or host capability requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md),
  matching `purity = "pure"` and `permissions = []` in `app.toml`.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T10:03:24Z` (`origin/main` `4f5de27259fb`, producer `Gemini`, corrected false `expect` count `53` -> `52` and line range `L1375-1911` -> `L1510-1911` — `L1375` is `expected_ch_seed`, not an `expect` test; 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                             | Verified source / contract alignment                                                                                                                                                                                                   |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "jwt-inspect"`, `name = "JWT Structure Inspector"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`                                                                | Matches `app_id = "jwt-inspect"` (`core/App.roc:73`) and directory `pkgs/id/apps/jwt-inspect/`.                                                                                                                                        |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                             | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:22`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/jwt-inspect.wasm`.   |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/jwt-inspect"`                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/jwt-inspect-web.wasm`.                                 |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/jwt-inspect-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L16`) binds `App.stdio_program` (`core/App.roc:29`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/jwt-inspect-stdio`. `core/App.roc` has 52 inline `expect` checks (`L1510-1911`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                                   | `wants = \|_model\| "{}"` (`core/App.roc:85-86`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                              |
