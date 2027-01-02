# Forums Forums

Multi-platform Roc forums & bulletin board app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Nested boards/sub-boards, topics, threaded replies capped at display depth <= 32.
- Tombstone moderation hiding posts without renumbering, backed by an append-only audit log.
- Polls (out-of-range votes rejected, polls persist in snapshots/records), data-only theme validation (case-insensitive: any markup, handlers or `javascript:`/`data:text/html` payloads rejected), moderation that rejects unknown actions and missing targets without writing audit entries, and `app_result` stream compatibility.
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
- **Moderation Triage challenge** (below): an arcade mode over the forum's own moderation rules.

## Moderation Triage challenge

Type `challenge` (or tap `[Challenge]`) to play 6 escalating forum-moderation rounds — spam flood, pin-worthy answer, flame war, polite criticism, executable theme, tombstone arithmetic at level 1, then fresh harder variant question sets at higher levels (even levels set B, odd levels ≥3 set C), so memorised level-1 answers stop working. The view and replies always declare a `GOAL:` line and a state-aware `Buttons:` row; every label works typed verbatim (case and brackets ignored, aliases canonicalised before recording), and the text box / Quake terminal drive the same commands. The seed rotates the option order (seed 0 keeps the legacy rotation). Extra words, empty input and out-of-range picks are loud `ERROR`s that consume no life, points or hint; picks are final — there is no undo refunding lives, tries, hints or score.

- **Lives & scoring:** 3 lives; a wrong pick costs a life and decays that round's points (100 → 60 → 30 at level 1, faster from level 2, faster still from level 5), correct picks add a streak bonus (+10 per consecutive correct, capped) and a capped level bonus. Per-round wrong picks are remembered across reset/retry/quit/restart until a WIN is banked, so resetting after a wrong pick restores lives but never refunds that round's decay or grade (no elimination-oracle farming). At 1 life the HUD shows `DANGER`. The HUD also shows banked score, hints used/cap, hint debt, wrongs and best possible grade.
- **Hint:** `hint` costs 20 at level 1 (30/40/50 at higher levels), once per round and capped per level (3, or 2 from level 3). It is paid from score — banked score included, so `reset`/retry cannot refund a hint bought at the start of a banked level; any unpaid part becomes **debt** repaid from future points — hints are never free at score 0. Debt, hints-used and wrong-pick decay survive `reset`, a lost set's retry, `quit` and a fresh `challenge` restart until a WIN is banked (only banking a WIN, or restarting after one, refreshes the hint cap), so they cannot be farmed away. The `[Hint]` button disappears when unavailable.
- **Win/lose:** clearing all 6 rounds is a WIN with a grade (S = flawless, hint-free and debt-free, then A/B/C/D); losing all 3 lives is a LOSE (grade F) and reveals the correct move.
- **Next:** after a WIN, `next` banks the score into a harder level (fresh variant question set, options re-rotated, pricier/capped hints, faster point decay, level bonus capped, level capped at 20); after a LOSE it retries the level from the banked score with hints/debt/wrong-pick decay carried over. `challenge` restarts at level 1 (debt, hints-used and wrong-pick decay still carry over unless the last set was won).
- **Reset vs quit:** `reset` replays the current level from the banked score, preserving forum state, seed, hints used, debt and wrong-pick decay; `quit` returns to the forum tools with boards/topics/posts/polls untouched (idle `quit` still exits the app). Forum and unknown commands are paused with feedback while a challenge runs, so nothing misfires. Tool replies also declare the idle `Buttons:` row.
- **Buttons:** idle declares `Buttons: [Challenge] [Help]`; mid-set `Buttons: [1] [2] [3] [4] [Hint] [Reset] [Quit] [Help]` (`[Hint]` only while available, no dead `[Next]`); after a set `Buttons: [Next] [Challenge] [Reset] [Quit] [Help]`.
- **Snapshots:** challenge state and polls are stored additively (`challenge_*` / `polls` fields, omitted when empty/zero). Idle with no debt, seed 0 and no carried hints/wrongs adds nothing, so legacy snapshots restore byte-identically; legacy mid-set snapshots without debt/seed/wrongs fields restore as debt 0 / seed 0 / wrongs 0 (level 1 keeps the legacy question set and rotation). Forged snapshots are bounded (level/score/lives/tries/streak/hints/debt/seed/wrongs and post/event counters capped, an active set with 0 lives restores as lost, a won set restores with at least 1 life, executable themes restore as `default`, feedback carrying a fake button row is replaced).

## Manifest metadata (`app.toml`)

- **App:** `forums` (`name = "Forums"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/forums`)
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/forums-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["boards", "stream.post"]` ([`app.toml`](app.toml) `app.toml:22-23`; [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md): `core/App.roc:1268-1274` returns `subscribe: []` when `model.local_only` is true and `subscribe: ["boards"]` otherwise (with empty `requests`), so `"stream.post"` is not currently requested; 21 `expect` tests in `core/App.roc`)

## Hosts and checks

```sh
roc test core/main.roc
python3 -I ../../scripts/roc_app_census.py --check --app forums
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contracts

`forums` targets three Roc platform bindings sharing `core/App.roc` (`app.toml` declares `kind = "roc-world"`, `source = "program/"`, `route = "/forums"`, `wasm_bundle = "web/forums-web.wasm"`, `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, and `permissions = ["boards", "stream.post"]`):

- **Server / multi-surface host ([`program/main.roc`](program/main.roc) -> `App.program` at [`core/App.roc`](core/App.roc):131-141)**: binds to [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) and implements the `roc-world` host ABI documented in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) for `roc-world`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.
- **Browser WebAssembly ([`web/main.roc`](web/main.roc) -> `App.program` at [`core/App.roc`](core/App.roc):131-141)**: binds to [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) and implements the `roc-web-wasm` browser ABI documented in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`mode = "adapter"`).
- **Line-oriented stdio ([`stdio/main.roc`](stdio/main.roc) -> `App.stdio_program` at [`core/App.roc`](core/App.roc):143-148)**: binds to [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) and exposes the native `x64musl` and `arm64musl` 3-callback `roc-stdio` interface backed by the same `core/App.roc` state machine, driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Host subscriptions & capability requests ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md))**: [`core/App.roc`](core/App.roc) lines 1284–1285 define `wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))` wrapping `id_raw_wants` (`L1287–1293`), returning `"{\"v\":1,\"subscribe\":[],\"requests\":[]}"` when `model.local_only` is true (or refused via `OptionalCap`) and `"{\"v\":1,\"subscribe\":[\"boards\"],\"requests\":[]}"` otherwise (the `"stream.post"` permission declared in [`app.toml`](app.toml) lines 22–23 alongside `purity = "impure"` is not currently requested by `wants`; 23 col-0 inline `expect` checks in `core/App.roc` `L1497–1923`).

## Offline preview

Launch with seed `18446744073709551615` (U64 max) to use seed-zero rules without live subscriptions or requests. Try `board announcements` as participant 1. Offline snapshots carry `"local_only":true` alongside the usual saved data. Ordinary launches and older saves keep their live subscriptions.

## Scheduled CI coverage

- [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — nightly Roc app build and contract checks (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
- [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

## Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/forums/app.toml`, `core/App.roc` (1,933 lines, 23 col-0 inline `expect` tests at `L1497–1923`), `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and standalone build scripts (`program/build.sh:9`, `web/build.sh:9`, `stdio/build.sh:9`), audited `2027-01-02T18:11:22Z` / `2027-01-02T12:11:22-06:00` at `origin/main` `663af9fa8cc9` by `Gemini (executing runtime only exposes the generic name Gemini)` (seed `Gemini|2027-01-02T18:11:22Z`; `compiled_by_producer: false`):

| Manifest Key                  | Declared Value (`app.toml`)                                                                                           | Verified Source / Contract                                                                                                                        | Status                 |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| `[app].id`                    | `"forums"`                                                                                                            | `core/App.roc:1305` (`"app_id":"forums"` in `records` `L1295–1306`)                                                                               | Match                  |
| `[app].name`                  | `"Forums"`                                                                                                            | Forums & bulletin board app                                                                                                                       | Match                  |
| `[app].version`               | `"0.1.0"`                                                                                                             | Initial release manifest version                                                                                                                  | Match                  |
| `[app].primary_genre`         | `"social"`                                                                                                            | Shared boards, topics, threaded replies, and polls                                                                                                | Match                  |
| `[app].genres`                | `["social", "collaboration"]`                                                                                         | Collaborative multi-surface forums                                                                                                                | Match                  |
| `[program].kind`              | `"roc-world"`                                                                                                         | `program/main.roc:10` binds `App.program` (`core/App.roc:131–141`)                                                                                | Match                  |
| `[program].source`            | `"program/"`                                                                                                          | `program/main.roc` and `program/build.sh` (`--output=forums.wasm` at `L9`)                                                                        | Match                  |
| `[interfaces.web].mode`       | `"adapter"`                                                                                                           | `web/main.roc:10` binds `App.program` to `roc-web-wasm`                                                                                           | Match                  |
| `[interfaces.web].route`      | `"/forums"`                                                                                                           | Canonical adapter route matching `app.id`                                                                                                         | Match                  |
| `[platforms].supported`       | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10` (`App.stdio_program` at `core/App.roc:143–148`, `stdio/build.sh:9` `forums-stdio`)  | Match                  |
| `[platforms].default_surface` | `"semantic"`                                                                                                          | Semantic JSON v1 (`Ui.render_json`) and state-aware `Buttons:` row                                                                                | Match                  |
| `[platforms].line_mode`       | `true`                                                                                                                | Line-command board/topic/moderation/challenge protocol                                                                                            | Match                  |
| `[platforms].wasm_bundle`     | `"web/forums-web.wasm"`                                                                                               | `web/build.sh:9` outputs `--output=forums-web.wasm`                                                                                               | Match                  |
| `[platforms].purity`          | `"impure"`                                                                                                            | `wants` (`core/App.roc:1284–1285`) wraps `id_raw_wants` (`L1287–1293`) via `OptionalCap.filter_wants_caps`, subscribing to `["boards"]`           | Match                  |
| `[platforms].permissions`     | `["boards", "stream.post"]`                                                                                           | `id_raw_wants` (`core/App.roc:1292`) subscribes to `"boards"` with `requests: []`; `"stream.post"` is never requested at runtime                  | Discrepancy (see note) |

**Discrepancy note**: `app.toml:23` declares `permissions = ["boards", "stream.post"]`, while `core/App.roc:1284–1293` (`wants` -> `id_raw_wants`) only subscribes to `["boards"]` with `requests: []` (or `subscribe: []` when `model.local_only` is true or refused via `OptionalCap`) and never emits `"stream.post"` capability requests. Tracked for maintainer reconciliation.
