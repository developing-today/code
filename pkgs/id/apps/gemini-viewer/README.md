# Gemini Viewer App (`gemini-viewer`)

Multi-platform Gemini client state machine for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, `permissions = ["net.connect"]`) with Gemtext parser, TLS SHA-256 TOFU pinning, and full Gemini status handling.

## Capabilities & Invariants

- **Full Gemtext Parser**: Parses `#`, `##`, `###` headings, `=> url [label]` links, `* ` list items, `> ` quotes, ` ``` ` preformatted toggle blocks, and plain text paragraphs with zero ANSI ESC bytes.
- **TLS TOFU SHA-256 Trust Pinning**: Records `first_use` on first visit, `matched` on revisit with matching fingerprint, and halts loudly with `tofu_mismatch` (`halted: true`) on certificate rotation/mismatch without overwriting the pin.
- **Complete Gemini Status Handling**:
  - `10` (input) & `11` (sensitive input — masks input with `*`, never stores or echoes cleartext).
  - `20` (success + Gemtext body).
  - `30`/`31` (redirects with strict cap of 5 -> `too_many_redirects`).
  - `40`..`49` (temporary failure, empty body), `50`..`59` (permanent failure e.g. `51`, empty body), `60`..`69` (client cert required, empty body).

## Commands

- `open <url> [fp]` — Open Gemini capsule URL with TOFU fingerprint check.
- `pin <host:port> <fp>` — Pin SHA-256 certificate fingerprint.
- `verify_tofu <host:port> <fp>` — Verify fingerprint against TOFU store (`first_use` / `matched` / `tofu_mismatch`).
- `redirect <url>` — Follow redirect hop (enforces strict cap of 5 -> `too_many_redirects`).
- `status <code_int> [meta]` — Process Gemini status code with mandatory empty-body rules.
- `input <text>` — Submit input for status `10` or masked `*` sensitive input for status `11`.
- `parse <gemtext>` — Parse arbitrary Gemtext body.
- `follow <idx>` — Follow 1-based link index from current Gemtext page.
- `back` — Return to previous URL in history.
- `challenge` — Start the arcade challenge (below); `challenge off` exits it.
- `help` — List viewer commands (or challenge commands while playing).
- `quit` — End session (while a challenge is active, exits to the viewer instead).

## Arcade Challenge Mode

`challenge` starts a 6-round escalating multiple-choice quiz on the Gemini protocol as implemented/documented in this app. It is purely additive: idle viewer behaviour and idle `records` are byte-identical to before, challenge state appears in `records`/`snapshot` only while a challenge is active (including the game-over screen), and legacy snapshots without a `challenge` key restore exactly as before.

- **Rounds** (one answer each; a wrong answer costs 1 life, resets the streak, and advances):
  1. Default Gemini port in `gemini://capsule.local:1965/` — answer `2` (1965).
  2. Gemtext link line type — answer `3` (`=> url label`).
  3. Status `20`/`2x` success semantics — answer `1`.
  4. Sensitive input status `11` (masked with `*`) — answer `4`.
  5. Redirect (`30`/`31`) hop cap before `too_many_redirects` — answer `2` (5 hops).
  6. TOFU `tofu_mismatch` handling (halt, keep old pin) — answer `2`.
- **Commands while playing:** `answer <n>` or bare `1`–`4`; `hint` (−25 pts × level, score floored at 0, once per round; repeats are free); `next` mid-game skips the round at the cost of 1 life, while `next` after game over banks the score and starts a harder run (level +1: 2 lives at level 2, 1 life from level 3, pricier hints); `challenge off` or `quit` exits back to the viewer. `challenge` after game over starts a fresh level-1 run, banking the finished score first. When no challenge is active, `answer`/`1`–`4`/`hint`/`next` keep their legacy idle reply (`OK ev=<cmd>`) and `quit` still replies `BYE`.
- **Scoring & outcome:** 3 lives at level 1; correct = 100 pts + 25 per current streak (perfect run = 975). Win = at least 4/6 correct when round 6 ends, graded by score (S ≥ 800, A ≥ 600, B ≥ 450, else C); running out of lives loses immediately. The view shows a `CHALLENGE goal=… score=… round=R/6 lives=… streak=…` HUD line, a `DANGER: last life` warning at 1 life, win/lose banners, and the declared button row `[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]` (game over: `[Next] [Challenge] [Help]`); the idle view advertises `[Challenge] [Help]`.

## Build & Test

```bash
roc test pkgs/id/apps/gemini-viewer/core/main.roc
bash pkgs/id/apps/gemini-viewer/program/build.sh
bash pkgs/id/apps/gemini-viewer/web/build.sh
bash pkgs/id/apps/gemini-viewer/stdio/build.sh
```

## Curator filing (#18845)

The viewer is also a curator: it declares a creation grant in `app.toml` under `[curator]` (namespace `gemini/captures`, kinds `gemini-page` and `gemini-link`, `quota = 512`). The host issues the grant from that declaration and files each fetched capture with `id_platform_gemini::curator::file_capture`: the page becomes one `gemini-page` object and each `=>` link line outside a preformatted block becomes one `gemini-link` from it. Every filed object carries a provenance record naming the fetched URL and the SHA-256 of the captured bytes, and its citation is that record's digest. A spent quota stops filing and is returned as a `QuotaExhausted` event for the host to journal.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/gemini-viewer/app.toml` (`id = "gemini-viewer"`, `version = "0.1.0"`, `route = "/gemini-viewer"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/gemini-viewer-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["net.connect"]`, `[curator]` (`namespace = "gemini/captures"`, `kinds = ["gemini-page", "gemini-link"]`, `quota = 512`). Note: `core/App.roc` currently implements `wants = |_model| "{}"` (checked by `expect` on line 1323) using simulated capsule responses while network and curator grants are declared at the manifest/host layer.
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (13 `expect` checks via `roc test pkgs/id/apps/gemini-viewer/core/main.roc`, including challenge win/lose paths, hint cost, `next`-after-over, mid-challenge snapshot round-trip, and legacy snapshot restore)
