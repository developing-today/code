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
- Commands are case-insensitive and may carry a Quake-terminal leading `/` (`/CHALLENGE`, `ANSWER TWO`); button labels are verbatim commands (`[answer 1]`, `[hint]`, …) identical in the semantic action row, the text box, the terminal, and stdio. Unknown or empty commands and stray arguments to argument-less commands (`hint please`, `next now`, `answer 2 extra`) are loud `ERR …` replies that change no game state — never silent `OK`s. Viewer commands (`open`/`back`/`parse`/…) remain usable mid-challenge and neither drop nor reset it.

## Arcade Challenge Mode

`challenge` starts a 6-round escalating multiple-choice quiz on the Gemini protocol as implemented/documented in this app. It is purely additive: idle viewer behaviour is unchanged, challenge state appears in `records`/`snapshot` while a challenge is active (including the game-over screen) or while banked score is held, and legacy snapshots without a `challenge` key restore exactly as before (seed 0, nothing banked).

- **Rounds** (one answer each; a wrong answer costs 1 life, resets the streak, and advances; seed 0 at level 1 uses this documented order/option layout):
  1. Default Gemini port in `gemini://capsule.local:1965/` — answer `2` (1965).
  2. Gemtext link line type — answer `3` (`=> url label`).
  3. Status `20`/`2x` success semantics — answer `1`.
  4. Sensitive input status `11` (masked with `*`) — answer `4`.
  5. Redirect (`30`/`31`) hop cap before `too_many_redirects` — answer `2` (5 hops).
  6. TOFU `tofu_mismatch` handling (halt, keep old pin) — answer `2`.
- **Seed & escalation:** the init seed is no longer ignored — it rotates the question order and the option positions, and every won level rotates them again, so a memorised answer sequence only works for seed 0 at level 1. Level 2 has 2 lives, level 3+ has 1 life, and hints cost 25 pts × level.
- **Commands while playing:** `answer <n>` or bare `1`–`4` / `one`–`four` (`answer` also accepts `a`–`d`, exactly one token); `hint` (−25 pts × level, once per round; **denied when the score cannot pay — no free hints**, re-reading an already-paid hint does not re-charge); `next` mid-game skips the round at the cost of 1 life. `challenge off` or `quit` exits back to the viewer. When no challenge is active, `answer`/`1`–`4`/`one`–`four`/`hint`/`next` keep their legacy idle reply (`OK ev=<cmd>`) and `quit` still replies `BYE`.
- **Scoring, banking & outcome:** 3 lives at level 1; correct = 100 pts + 25 per current streak (perfect seed-0 run = 975). Win = at least 4/6 correct when round 6 ends, graded by score (S ≥ 800, A ≥ 600, B ≥ 450, else C); running out of lives loses immediately. **Only a win banks its score**: `next` after a win banks it into a harder run, `challenge`/`quit`/`challenge off` after a win bank it too, while a loss or a mid-run exit forfeits the run score and `next` after a loss retries the same level instead of escalating. Banked score (and a non-zero seed) survive snapshot/restore while idle in the viewer; tampered challenge snapshots are clamped to reachable ranges (level ≤ 20, lives ≤ the level maximum, correct/streak ≤ 6, score/banked ≤ 999999, grade ∈ S/A/B/C/-, a lives-0 run restores as game over).
- **View:** a `CHALLENGE goal=… score=… round=R/6 correct=C/6 lives=… streak=… level=… hint_cost=…` HUD line, a `DANGER: last life` warning at 1 life, win/lose banners, and the declared verbatim button row `[answer 1] [answer 2] [answer 3] [answer 4] [hint] [next] [help] [challenge off]` (game over: `[next] [challenge] [help] [challenge off]`; idle semantic + stdio views advertise `[challenge] [help]`). The semantic action row mirrors the same verbatim commands and only offers `follow 1` when a link actually exists.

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

- **Manifest:** `pkgs/id/apps/gemini-viewer/app.toml` (`id = "gemini-viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/gemini-viewer"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/gemini-viewer-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["net.connect"]`, `[curator]` (`namespace = "gemini/captures"`, `kinds = ["gemini-page", "gemini-link"]`, `quota = 512`). Note: `core/App.roc` currently implements `wants = |_model| "{}"` (checked by an inline `expect`) using simulated capsule responses while network and curator grants are declared at the manifest/host layer.
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (19 `expect` checks via `roc test pkgs/id/apps/gemini-viewer/core/main.roc`, including challenge win/lose paths to completion, denied free hints, win-only banking with loss-retry, banked/seed snapshot survival, seed rotation, uppercase/Quake/word commands with loud invalid-input ERRs, mid-challenge viewer use, tampered-snapshot clamps, and legacy snapshot restore)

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
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
