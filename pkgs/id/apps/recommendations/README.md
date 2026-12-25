# Recommendations

Multi-platform Roc provenance-tracked recommendations and merged sidebar feed app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Merged sidebar feed combining `recent`, `recommendations` (`reco_edges` provenance envelopes), and `activity`.
- Strictly monotonic versioned provenance envelopes (`family: "recommendation"`, `class: "recommendation"`, RFC 3339 `captured_at`, monotonic `version`, `inputs_ref`, `source_kind` in `cooccur|similar_user`, and `payload: { reason, score }`).
- Strict read-authority isolation: private `obj-private-secret` is visible ONLY to authorized viewer `alice` and never appears for `bob` or `outsider` in `envelopes`, `sidebar.recommendations`, semantic views, or stdio output.
- Opt-out (`opt_out on|off`): excludes all `similar_user` recommendations while retaining public `cooccur` recommendations.
- Search-history privacy isolation: `retention_policies["search-history"].query_text_enabled` defaults strictly to `false`; `search <query>` increments anonymized event count without storing raw query text.
- Challenge game: deterministic escalating rounds predicting the top recommendation for a reader profile from candidate ranking signals (public objects only — never ACL-restricted ones), with score/streak/strikes, hints, and banked harder rounds (see below). Challenge state is additive in records/snapshots; legacy `RECO1` snapshots without it restore to an idle challenge.

## Manifest Contract (`app.toml`)

- **App ID / Version**: `recommendations` (`0.1.0`), genres `productivity`, `collaboration` (`primary_genre = "productivity"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"` (`core/App.roc` core logic, `program/main.roc` world entry)
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/recommendations"`, `wasm_bundle = "web/recommendations-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)

## Build & Verification

- Pure tests (`9` inline `expect` assertions in `core/App.roc`, including challenge win/lose, hint cost, `next` banking, and legacy-snapshot restore): `roc test core/main.roc`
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
- `answer <object_id>` — predict the top recommendation (`obj-` prefix optional)
- `hint` — buy a clue about the dominant ranking signal for 5 points (once per puzzle)
- `next` — after a win/lose, bank the score and start a harder round
- `quit` — leave the challenge back to the feed; outside a challenge, `BYE recommendations` as before

## Challenge Game

`challenge` starts round 1: goal 30 points, 3 lives. Each puzzle shows a reader profile and candidate recommendations with their signals (`cooccur`, `similar_user`, co-visits); `answer <object_id>` picks the one that should rank first. A correct answer scores 10 points + 2 per current streak and grows the streak; a wrong answer adds a strike and resets the streak — 3 strikes lose, reaching the goal wins. `hint` costs 5 points (floor 0) for a real clue about which signal dominates, once per puzzle. After a win or loss, `next` banks the score and escalates: the next round's goal adds a larger increment (round 2: +50, round 3: +70, …) and extra distractor candidates appear. `quit` leaves the challenge. The view (semantic and stdio) always shows phase/round/score/banked/goal/lives/strikes/streak plus a `[Challenge] [Hint] [Next]` button row (also exposed as Ui actions), and `records` carries a `challenge` object with the same state.
