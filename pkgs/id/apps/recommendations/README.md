# Recommendations

Multi-platform Roc provenance-tracked recommendations and merged sidebar feed app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Merged sidebar feed combining `recent`, `recommendations` (`reco_edges` provenance envelopes), and `activity`.
- Strictly monotonic versioned provenance envelopes (`family: "recommendation"`, `class: "recommendation"`, RFC 3339 `captured_at`, monotonic `version`, `inputs_ref`, `source_kind` in `cooccur|similar_user`, and `payload: { reason, score }`).
- Strict read-authority isolation: private `obj-private-secret` is visible ONLY to authorized viewer `alice` and never appears for `bob` or `outsider` in `envelopes`, `sidebar.recommendations`, semantic views, or stdio output.
- Opt-out (`opt_out on|off`): excludes all `similar_user` recommendations while retaining public `cooccur` recommendations.
- Search-history privacy isolation: `retention_policies["search-history"].query_text_enabled` defaults strictly to `false`; `search <query>` increments anonymized event count without storing raw query text.
- Challenge game: seed-rotated escalating rounds predicting the top recommendation for a reader profile from candidate ranking signals (public objects only — never ACL-restricted ones), with score/streak/strikes, paid hints, grades, and banked harder rounds (see below). Challenge state is additive in records/snapshots; legacy `RECO1` snapshots without it restore to an idle challenge, and forged challenge values are clamped/made coherent on restore.

## Manifest Contract (`app.toml`)

- **App ID / Version**: `recommendations` (`0.1.0`), genres `productivity`, `collaboration` (`primary_genre = "productivity"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"` (`core/App.roc` core logic, `program/main.roc` world entry)
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/recommendations"`, `wasm_bundle = "web/recommendations-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`core/App.roc:224-225` `wants = |_model| "{}"`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))

## Build & Verification

- Pure tests (`13` inline `expect` assertions in `core/App.roc`, including button-only challenge win/lose to completion, hint cost scaling, invalid-answer rejection, seed rotation, `next` banking, legacy-snapshot restore, and forged-snapshot sanitisation): `roc test core/main.roc`
- Build targets:
  - `bash program/build.sh` → `program/recommendations.wasm`
  - `bash web/build.sh` → `web/recommendations-web.wasm`
  - `bash stdio/build.sh` → `stdio/recommendations-stdio`

## Commands

- `viewer <name>`
- `opt_out <on|off>`
- `search <query>`
- `add_rec <object_id> <reason>`
- `feed`
- `policy`
- `challenge` — start (or resume) the challenge game
- `answer <object_id>` — predict the top recommendation (`obj-` prefix optional); a non-candidate is rejected with the choice list (no strike, no reveal)
- `hint` — buy a clue about the dominant ranking signal for 5 points in round 1, +5 per later round (once per puzzle; refused, never free, when unaffordable)
- `next` — after a win/lose, bank the score and start a harder round
- `restart` — fresh round 1 with the puzzle order rotated, preserving viewer/opt-out/feed setup
- `quit` — leave the challenge back to the feed (next run's order rotates); outside a challenge, `BYE recommendations` as before

## Challenge Game

`challenge` starts round 1: goal 30 points, 3 lives, opening puzzle rotated by the init seed (seed 0 = legacy opening). Each puzzle shows a hypothetical reader profile (the viewer's own opt-out does not change the answer) and candidate recommendations with their signals (`cooccur`, `similar_user`, co-visits); `answer <object_id>` picks the one that should rank first. A correct answer scores 10 points + 2 per current streak and grows the streak; a wrong candidate adds a strike and resets the streak — 3 strikes lose, reaching the goal wins, and both endings report a grade (S flawless win, A win with a hint, B/C win after 1/2 strikes, D loss at ≥ half the goal, F other loss). A non-candidate answer is rejected without a strike, an advance, or revealing the top pick. `hint` costs 5 points in round 1 (+5 per later round) for a real clue about which signal dominates, once per puzzle, and is refused when unaffordable — never free. After a win or loss, `next` banks the score and escalates: the next round's goal adds a larger increment (round 2: +50, round 3: +70, …), extra distractor candidates appear (never duplicating a candidate already shown), and hints get pricier. `restart` starts a fresh rotated run preserving viewer/opt-out/feed setup; `quit` leaves the challenge and rotates the next run's order. Both views always show phase/round/score/banked/goal/lives/strikes/streak/hints/grade plus a state-aware `Buttons:` row of verbatim commands — idle offers `[challenge] [viewer alice] [viewer bob] [opt_out on|off] [feed] [policy]`, play offers one `[answer <object_id>]` per candidate plus `[hint]` only when unused and affordable and `[restart] [quit]`, and a finished round offers `[next] [restart] [quit]` — mirrored as Ui actions, so the game is fully button-only playable. `records` carries a `challenge` object with the same state (including `hints` and `grade`).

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
- **Capability protocol (`core/App.roc:224-225`)**: returns `wants = |_model| "{}"`
  per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching
  [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`, 13 inline `expect` checks).

## Manifest Drift Audit

Audited at base `e6b22780c3ffe178a497f8c2624412f7d1be7dff` (run `20270101-202050z`, model `Gemini`, `2027-01-01T20:20:50Z` / `2027-01-01T14:20:50-06:00`, seed `Gemini|2027-01-01T20:20:50Z|2027-01-01T14:20:50-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "recommendations"`, `name = "Recommendations"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "productivity"`, `genres = ["productivity", "collaboration"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/recommendations"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/recommendations-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 225-225); **13** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
