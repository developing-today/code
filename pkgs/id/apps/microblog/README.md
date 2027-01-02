# Microblog / Microblog

Multi-platform Roc microblog feed with capped-length Unicode scalar posts, replies, quotes, JSON-only polls, viewer petnames, and ATProto DID/handle verification (`core/App.roc`).

## Host & Manifest Contract

From [`app.toml`](app.toml):

- **Identity:** `id = "microblog"`, `name = "Microblog"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/microblog"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/microblog-web.wasm"`
- **Purity & permissions (`app.toml:22-23`):** `purity = "impure"`, `permissions = ["feed", "stream.post"]`
- **Wants & tests ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)):** `wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))` (`core/App.roc:559-560`) wraps `id_raw_wants` (`core/App.roc:562-568`), subscribing to `["feed"]` unless launched in offline preview mode (`local_only`) or refused via `OptionalCap`, and always emitting `"requests":[]` (no `"stream.post"` requests); covered by 16 col-0 inline `expect` tests (`L1235-1540`, including `OptionalCap` refusal, button-only challenge win/lose, junk-input refusal, forged-snapshot rejection, and snapshot round-trip / legacy restore)
- **Adapter build outputs:** `program/microblog.wasm`, `web/microblog-web.wasm`, and `stdio/microblog-stdio`

## Capabilities & Implementation Notes

- **Posts, Replies & Quotes:** Enforces a Unicode scalar cap (`outcome = "refused-oversize"` above the cap, `"bad_args"` when empty, `"posted"` on success; the cap itself is a challenge answer, so it is not stated here). Empty `id` auto-generates an id and empty `author` defaults to a generic name. Duplicate ids are refused (`"duplicate-id"`) and replies/quotes must target an existing post (`"unknown-target"`). Quote posts store `quote_of` (no source digest is stored).
- **Polls (JSON-only in-memory):** `kind = "poll"` (non-empty question, at least two non-empty options) and `kind = "vote"` (existing poll, in-range option) update `model.polls` via JSON commands (`outcome = "poll-created"` / `"voted"`, junk is `"bad_args"` and mutates nothing), but polls are not currently exposed in `roc-stdio` line commands, rendered in `view`, or serialized in `records` / `snapshot` / `restore` (`restore` resets `polls` to `[]`).
- **Viewer Petnames:** Per-`(viewer, target_did)` overrides (`outcome = "petname-set"`, `"bad_args"` if `target_did` or `petname` is empty; empty `viewer` defaults to `"guest"`). Semantic `view` resolves displayed author names for viewer `"guest"`.
- **ATProto DID/Handle Verification:** Requires a well-formed DID, a non-empty handle, `rev >= 1`, and `sig_valid = true` (`outcome = "atproto-rejected"` otherwise) and strictly increasing `rev` when updating an existing DID (a distinct outcome on a stale rev; `"atproto-verified"` on success).
- **Semantic UI & Stdio:** Renders Semantic JSON v1 (`Ui.render_json`) with a compose form, timeline cards, verified DID list, and status bar, plus an escape-free `roc-stdio` line CLI. The view/HUD declare a verbatim, state-aware `Buttons: [...]` row — only currently-valid commands, exactly as typed (idle: `challenge`/`timeline`/`help`/`reset`; playing: `answer 1`-`answer 4`, `hint` until spent, `help`, `challenge off`; game over: `next`/`challenge off`/`help`) — and the form buttons/actions mirror it, so the host default-controls deck, text box, and Quake terminal all drive the same commands.
- **Challenge mode:** `challenge` starts/resumes a 6-round quiz about this app's own commands and behaviour (question topics/answers are deliberately not listed here or in `help`). GOAL: win at least 4/6 to bank your score and advance a level; clear Lv5 to champion. The session seed plus attempt number draw 6 of 12 questions and rotate answer positions, so layouts are not memorisable and restarting rerolls them. Answer with `answer <n>` or a bare `1`-`4`; correct answers score by round plus level/streak bonuses; `hint` costs 25 per level once per round; a wrong answer costs 1 life (3 lives, 2 at Lv4-5) and 25 per extra level; the HUD warns `DANGER: last life` (and must-win-every-round when that applies) and shows an S/A/B/C grade on a win (every grade reachable). After game over, `next` banks a win into the next level (Lv5 win: champion season back at Lv1, banked kept, capped) while a loss retries the same level without banking; `challenge off` or `quit` exits keeping level and banked score, `challenge` during/after a run never restarts it, and `reset` is locked during a run. Existing posts/petnames/identities are untouched by play. Idle records/snapshots stay byte-identical to the pre-existing format and legacy snapshots restore exactly.

## Commands

### World / Web (`program.update`)

Every call increments `events` and records `last_participant` and `last_payload`; `pid == 0` returns immediately without applying commands. For `pid != 0`, `update` tries JSON decoding first and falls back to line commands on non-JSON input:

- `{"kind":"post"|"reply"|"quote","id":"<opt>","author":"<opt>","body":"<text>","reply_to":"<opt>","quote_of":"<opt>"}`
- `{"kind":"poll","question":"<text>","options":["<label>",...]}` (assigns a poll id)
- `{"kind":"vote","poll_id":"<id>","option":<u64>}`
- `{"kind":"petname","viewer":"<opt>","target_did":"<did>","petname":"<name>"}`
- `{"kind":"verify_did"|"atproto_verify","did":"<did>","handle":"<handle>","rev":<u64>,"sig_valid":<bool>}`
- `{"kind":"challenge"|"hint"|"next"|"reset"}` (`{"kind":"challenge","arg":"off"}` exits), and `{"kind":"answer","answer":<1-4>}` (or `"n"`) — challenge mode (below)

### Escape-Free `roc-stdio` Line CLI (`stdio_program`)

Initial reply is `READY microblog posts=0`:

- `post <text>` — Post as `"guest"` (`POSTED outcome=<outcome> count=<n>`).
- `reply <id> <text>` — Reply to `<id>` as `"guest"` (`REPLIED target=<id> outcome=<outcome>`).
- `quote <id> <text>` — Quote `<id>` as `"guest"` (`QUOTED target=<id> outcome=<outcome>`).
- `petname <did> <name>` — Set petname for viewer `"guest"` (`PETNAME did=<did> name=<name>`).
- `verify <did> <handle>` — Verify DID at `rev = 1`, `sig_valid = true` (`VERIFIED did=<did> handle=<handle> outcome=<outcome>`).
- `timeline` / `list` — Summary counts (`TIMELINE posts=<n> identities=<n>`).
- `challenge` — Start/resume the 6-round quiz at your saved level (shows the HUD if a run is already in play or over; never restarts/wipes a run).
- `answer <n>` / bare `1`-`4` — Answer the current question (wrong: −1 life, advance).
- `hint` — Show this round's hint, −25 points per level, once per round.
- `next` — After game over: bank a win into the next level, or retry the same level after a loss (score not banked).
- `challenge off` — Exit challenge mode keeping level/banked (as does `quit` during a run).
- `reset` — Idle only (locked during a run): clear posts, petnames, identities and challenge progression; seed/attempt are kept so layouts do not repeat.
- `help` — Print command summary (including challenge rules).
- `quit` — Exit challenge mode if a run is active/over; otherwise set `outcome = "quit"` and emit `BYE`.
- Unknown commands, capitalised commands, and control commands with wrong argument counts emit `ERR: unknown_command` (with the live HUD during a run) and mutate nothing; empty/orphan/duplicate posts and other junk likewise reply `ERR: ...` without mutating state.

## Records, Snapshot & Restore

- `records` ([`core/App.roc`](core/App.roc)) emits a 9-key top-level JSON object `{"app_id":"microblog","events":<u64>,"last_participant":<u64>,"last_payload":<str>,"outcome":<str>,"posts":[...],"petnames":[...],"identities":[...],"challenge":{...}}`: `posts[]` items carry `id`, `author`, `body`, `reply_to`, `quote_of`, `seq`; `petnames[]` items carry `viewer`, `target_did`, `petname`; `identities[]` items carry `did`, `handle`, `verified`, `rev`; and `challenge` carries `active`, `set`, `round`, `score`, `banked`, `tries`, `streak` (byte-identical to the pre-existing format while `challenge_set == 0`; once a run exists it adds `correct`, `attempt`, `hints`).
- `snapshot` ([`core/App.roc`](core/App.roc)) emits versioned JSON `{"v":"TW1","events":<u64>,"lp":<u64>,"pl":<str>,"outcome":<str>,"posts":[...],"petnames":[...],"identities":[...]}` — byte-identical to the legacy form while never played with seed 0; otherwise, additive flat `ch_set`/`ch_round`/`ch_score`/`ch_banked` (signed, as strings)/`ch_tries`/`ch_streak`/`ch_hint`/`ch_active`/`ch_correct`/`ch_over`/`ch_won`/`ch_msg`/`ch_seed`/`ch_attempt`/`ch_hints`/`sr` fields encode the full challenge state (also present when only seed/attempt are non-zero).
- `restore` ([`core/App.roc`](core/App.roc)) validates `"v" == "TW1"` and reconstructs `posts`, `petnames`, `identities`, and counters (with `polls: []`), dropping forged/duplicate/oversize domain rows; legacy snapshots without `ch_*` fields restore unchanged with the challenge idle, challenge snapshots round-trip exactly, internally inconsistent or out-of-range challenge state (level, rounds/correct/lives, won flag, score/banked caps, forged banner text) is dropped to idle while domain rows survive, the stored reply is derived rather than trusted, and malformed JSON or wrong version falls back to `init(0)`.

## Build & Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/microblog/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/microblog/core/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/microblog/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/microblog/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/microblog/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/microblog/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/microblog/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/microblog/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/microblog/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app microblog
```

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (1,546 lines, 16 col-0 `expect` checks at `L1235–1540`, `program` at `L105–115`, `stdio_program` at `L117–122`, `wants` at `L559–560` wrapping `id_raw_wants` at `L562–568`, `records` at `L570`, `app_id` at `L579`, `snapshot` at `L594`, `restore` at `L614`), platform entrypoints (`program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10`), and standalone build scripts (re-audited `2027-01-02T17:17:00Z` / `2027-01-02T11:17:00-06:00` at `fa7052e9f50c` by `Gemini (executing runtime only exposes the generic name Gemini)`, seed `Gemini|2027-01-02T17:17:00Z`; `compiled_by_producer: false`; note: `app.toml:23` declares `stream.post` while `id_raw_wants` at `core/App.roc:562-568` always emits `"requests":[]`):

| Field                                       | Declared value                                                                                                    | Verified source                                                                                                                                                                                                                                                                                  |
| ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `[app].id` / `name` / `version`             | `microblog` / `Microblog` / `0.1.0`                                                                               | `app.toml:2-4`, [`core/App.roc`](core/App.roc)                                                                                                                                                                                                                                                   |
| `[app].description`                         | Microblog feed with 280-char posts, replies, quotes, polls, viewer petnames, and ATProto DID/handle verification. | `app.toml:5`                                                                                                                                                                                                                                                                                     |
| `[app].primary_genre` / `genres`            | `social` / `["social", "collaboration"]`                                                                          | `app.toml:6-7`                                                                                                                                                                                                                                                                                   |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                          | `app.toml:10-11`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`microblog.wasm`)                                                                                                                                                                              |
| `[interfaces.web].mode` / `route`           | `adapter` / `/microblog`                                                                                          | `app.toml:14-15`, [`web/main.roc`](web/main.roc)                                                                                                                                                                                                                                                 |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`         | `app.toml:18` (8 platforms)                                                                                                                                                                                                                                                                      |
| `[platforms].default_surface` / `line_mode` | `semantic` / `true`                                                                                               | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc), [`stdio/build.sh`](stdio/build.sh) (`microblog-stdio`)                                                                                                                                                                                     |
| `[platforms].wasm_bundle`                   | `web/microblog-web.wasm`                                                                                          | `app.toml:21`, [`web/build.sh`](web/build.sh) (`--output=microblog-web.wasm`)                                                                                                                                                                                                                    |
| `[platforms].purity` / `permissions`        | `impure` / `["feed", "stream.post"]`                                                                              | `app.toml:22-23`; `wants` (`core/App.roc:559-560`) filters `id_raw_wants` (`L562-568`) via `OptionalCap.filter_wants_caps`, subscribing to `"feed"` when `!model.local_only` and always emitting `"requests":[]` (`"stream.post"` is declared but unused at runtime; `16` col-0 `expect` checks) |

## Host ABI & Platform Contracts

`microblog` targets the host ABIs defined in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`, and [`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports), and [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`, driven by host [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) across three thin Roc entrypoints backed by `core/App.roc`:

| Target         | Entrypoint                             | Platform                                                                               | Program Export                                               |
| -------------- | -------------------------------------- | -------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `roc-world`    | [`program/main.roc`](program/main.roc) | [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)       | [`App.program`](core/App.roc) (`core/App.roc:105-115`)       |
| `roc-web-wasm` | [`web/main.roc`](web/main.roc)         | [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) | [`App.program`](core/App.roc) (`core/App.roc:105-115`)       |
| `roc-stdio`    | [`stdio/main.roc`](stdio/main.roc)     | [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)       | [`App.stdio_program`](core/App.roc) (`core/App.roc:117-122`) |

- **Manifest contract ([`app.toml`](app.toml), `app.toml:18-23`):** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/microblog-web.wasm"`, `purity = "impure"`, `permissions = ["feed", "stream.post"]`.
- **Runtime capability declaration (`wants`, [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)):** `core/App.roc:559-560` (`wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))`) wraps `id_raw_wants` (`core/App.roc:562-568`), emitting an empty `subscribe` list in offline preview mode (`local_only = true`, seed `18446744073709551615`) or when refused at runtime, and otherwise subscribing to `"feed"` with no `"requests"` entries (the `"stream.post"` permission in `app.toml:22-23` is not currently requested by `wants`).

## Offline preview

Launch with seed `18446744073709551615` (U64 max) to use seed-zero rules without live subscriptions or requests. Try `post Hello world` as participant 1. Offline snapshots carry `"local_only":true` alongside the usual saved data. Ordinary launches and older saves keep their live subscriptions.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`). Flat `r3` Drive patch-series publication and verification follow the [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md).
