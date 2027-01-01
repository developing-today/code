# Mind Map

Pure multi-platform Roc hierarchical mind map with stable node IDs, cycle-rejecting reparenting, directed cross-links, outline/semantic rendering, and an optional deterministic challenge game about the current map (`core/App.roc`).

## Host & Manifest Contract

From `app.toml`:

- **App ID / Version / Genres:** `id = "mind-map"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program / Web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/mind-map"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default surface / Line mode:** `default_surface = "semantic"`, `line_mode = true`
- **WASM bundle:** `wasm_bundle = "web/mind-map-web.wasm"`
- **Purity / Permissions / Tests:** `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, and 24 inline `expect` checks in `core/App.roc`

## Initial Tree & Invariants

- `init(seed)` starts with `root = "R"` and four nodes: `Q` (`"Projects"`, parent `"R"`, position `[0, 1]`), `R` (`"Root"`, root parent `null`, position `[1, 0]`), `U` (`"Archive"`, parent `"R"`, position `[2, 1]`), and `V` (`"Archive"`, parent `"R"`, position `[3, 1]`).
- Stable node IDs support identically named siblings (`U` and `V` both `"Archive"`).
- Reparenting walks up the parent chain from `new_parent` and returns `outcome = "refused-cycle"` on self or descendant cycles without mutating the tree; missing nodes or reparenting `root` return `outcome = "refused"`.
- Cross-links are untyped directed pairs (`{ from, to }`) that reject self-links, missing endpoints, or duplicate `(from, to)` pairs (`outcome = "refused"`), and remain intact across reparent and rename operations.
- The seed rotates the challenge question sequence (seeds `0`/`1` keep the legacy sequence and snapshot format; other seeds persist as an additive `challenge_seed` snapshot segment, and the retry-attempt rotation / champion finish persist as additive `challenge_attempt` / `challenge_finished` segments only when set).
- Outline rendering clips traversal depth to `fuel = 8` in `roc-stdio` `outline` and `fuel = 12` in semantic `view`, while `snapshot`/`restore` preserve arbitrarily deep valid trees regardless of node order.

## Commands

### World / Web JSON (`program.update`)

Events with `pid == 0` are no-ops. For `pid != 0`, `update` decodes JSON objects keyed by `"kind"` (invalid JSON or unknown kinds set `outcome = "refused"`):

- `{"kind":"AddNode","id":"<id>","name":"<name>","parent":"<parent>","x":<u64>,"y":<u64>}` (`outcome = "added"`; defaults empty `name` to `id`)
- `{"kind":"Rename","id":"<id>","name":"<name>"}` (`outcome = "renamed"`; requires non-empty `name`)
- `{"kind":"Reparent","id":"<id>","new_parent":"<parent>"}` (`outcome = "moved"`, `"refused-cycle"`, or `"refused"`)
- `{"kind":"AddCrossLink","source":"<id>","target":"<id>"}` (`outcome = "linked"` or `"refused"`)
- Challenge kinds (kind names are case-insensitive): `{"kind":"Challenge"}`, `{"kind":"Answer","answer":"<id-or-number>"}` (a bare JSON number answer also works), `{"kind":"Hint"}`, `{"kind":"Next"}`, `{"kind":"Restart"}`, `{"kind":"Check"}`, `{"kind":"QuitChallenge"}`, plus deck kinds `{"kind":"Outline"}`, `{"kind":"Help"}`, and `{"kind":"Reset"}`/`{"kind":"Clear"}` (outcomes `challenge`, `challenge-correct`/`challenge-won`, `challenge-hint`, `challenge-next`, `challenge-restart`, `challenge-quit`, `outline`, `help`, or `refused` when not applicable; junk kinds are `refused` with no game-state change)

### Escape-Free `roc-stdio` Line CLI (`stdio_program`)

Initial reply is `READY mind-map root=R nodes=4`. Command words are case-insensitive (`Challenge`, `ANSWER 04` work; ids/names keep their case) and arity is exact — extra or missing words are `ERR: usage ...` with no state change, so `reset now` never wipes and `answer 4 5` never scores:

- `rename <id> <name>` — Rename a node (`RENAME <id> outcome=<outcome>`).
- `reparent <id> <parent>` — Reparent a node (`REPARENT <id> -> <parent> outcome=<outcome>`).
- `link <src> <dst>` — Add a directed cross-link (`LINK <src>-><dst> outcome=<outcome>`).
- `add <id> <parent> <name>` — Add a child node at `x = len(nodes)`, `y = 2` (`ADD <id> outcome=<outcome>`).
- `outline` — Emit indented outline joined by `;` (`OUTLINE ...`); refused whenever a challenge is live or awaiting `next`/`restart`/`quit`, where it would give the answers (including a retry's) away.
- `challenge` — Start (or re-show) a challenge round; see below.
- `answer <id-or-number>` — Answer the current challenge question.
- `hint` — Buy a clue for the current question (see below).
- `next` — After a win, bank the round score and start the harder next round; after a loss, retry the same round with the unbanked score forfeited.
- `restart` — Retry the current round from any live/finished challenge state, forfeiting the unbanked score and streak (banked score, round, and hint debt are kept).
- `check` — Re-show the challenge goal/score/lives/streak/debt/grade/round and current question without penalty.
- `reset` / `clear` — Return to the initial tree only: banked score, round, streak, hint debt, attempt rotation, champion finish, and seed are all preserved, so quit-then-reset cannot wipe a hint bill or replay an easier round; refused during a challenge.
- `help` / `usage` — Print command summary.
- `quit` — During a challenge, go back to the map (after a win the score banks and the round advances; mid-round or after a loss the unbanked score is forfeited, while banked score, round, and hint debt survive); otherwise emit `BYE`.
- Unknown commands emit `ERR: unknown_command`.

## Challenge Game

`challenge` starts deterministic rounds of questions about the current map, rotating by seed, round, and progress through: total node count, parent id of a picked node, root children count, leaf count, depth of a picked node (root is depth 0), and cross-link count. While a round is live (or awaiting `next`/`restart`/`quit`) map edits are locked, `outline` is refused, and the semantic view hides the tree, cross-links, and exact node/link counts, so the map tools cannot act as an exact-answer oracle or move an answer mid-question or pre-read a retry. Every retry (`restart`, `next` after a loss, `quit` mid-round/after a loss) advances an attempt counter that rotates the question sequence again, so eliminated guesses and memorised sequences cannot be farmed. Numeric answers compare by value (leading zeros are fine); a non-numeric reply to a numeric question is a usage error with no strike, while id answers stay exact and case-sensitive.

- **Goal / win:** round `N` needs `3 + N` correct answers; reaching the goal wins the round (`WIN`).
- **Score / streak:** a correct answer scores `10*N + 5*streak` points and extends the streak.
- **Strikes / lose:** a wrong answer is a strike, resets the streak, and keeps the same question; 3 strikes (lives reach 0) lose the round (`LOSE`).
- **Hint:** `hint` costs `5*N` points, charged against the round score first with any remainder carried as hint debt against future correct answers (so it is never free at score 0, and debt survives quit/restart/retry), once per question, and gives a concrete clue that does not name the exact answer (e.g. the picked node's depth, or a named example leaf/non-leaf).
- **Next / restart:** after a win, `next` banks the round score into `banked_score` and starts round `N + 1` with a larger goal, higher point values, a shifted question rotation, and 3 fresh lives (a winning streak carries over; winning round 1000 banks, sets the champion/finished flag, and can never be replayed — `challenge` and `reset` cannot resurrect it). After a loss, `next` retries round `N` with the unbanked score forfeited — losing never banks points or escalates rewards. `restart` retries the current round the same way from any live/finished state. `next` mid-round is refused.
- **Quit:** `quit` after a win banks and advances the round; mid-round or after a loss it forfeits the unbanked score. Banked score, round progression, and hint debt always survive, so quit-and-restart cannot replay an easier set for profit. `quit` outside a challenge still emits `BYE`.
- **Grades:** `S` ≥500, `A` ≥300, `B` ≥150, `C` ≥70, `D` >0, `F` at 0 — all reachable in ordinary play (S by winning round 3).
- **View:** the semantic view shows a Challenge section with a verbatim, state-aware button row (idle `Buttons: challenge | outline | check | reset | help | quit`; playing `Buttons: hint | restart | check | quit | help`; won/lost `Buttons: next | restart | check | quit | help`; champion drops `challenge`) — every entry is a complete lowercase command accepted as-is in the text box/terminal in exactly that state, with no dead or capitalised buttons — plus `GOAL:`/`DANGER:` (including a one-strike warning)/`SCORE:`/`Grade:` lines, the `challenge state=… round=… goal=… progress=… score=… banked=… lives=… streak=… debt=… grade=…` summary, and the current question. The UI action deck is likewise state-aware with lowercase verbatim labels and kinds the update actually accepts (`add`/`link` only while idle). The status bar carries the same summary (with counts hidden whenever a challenge is not idle).

## Records, Snapshot & Restore

- `records` and `snapshot` both emit the original document plus additive challenge fields: `{"root":<str>,"nodes":[{"id":<str>,"name":<str>,"parent":<str|null>,"position":[<x>,<y>]}],"cross_links":[{"from":<str>,"to":<str>}],"outcome":<str>,"challenge_state":<str>,"challenge_round":<u64>,"score":<u64>,"challenge_score":<u64>,"banked_score":<u64>,"lives":<u64>,"streak":<u64>,"challenge_progress":<u64>,"challenge_hint_used":<bool>,"challenge_hint_debt":<u64>}`, where `score` is the total (`banked_score + challenge_score`); seeds above 1 append a `,"challenge_seed":<u64>` segment, a nonzero attempt appends `,"challenge_attempt":<u64>`, and a finished challenge appends `,"challenge_finished":true`, so idle/legacy snapshots stay byte-identical to the previous format.
- `restore` accepts legacy snapshots without the challenge fields, defaulting them to the initial challenge state (`off`, round 1, 3 lives, zero score/streak/progress/debt). It never trusts a typed snapshot: the stored `score` total is ignored and recomputed, cross-links must name real distinct nodes exactly once (bogus/duplicate links are dropped), the outcome must be one the app emits, empty node names default to the id, positions are clamped, and challenge fields are forced into a reachable, mutually consistent state (progress capped at the goal, live-at-goal becomes `won`, live-with-no-lives becomes `lost` with streak cleared, idle carries no round score/progress, hint debt capped at one hint's cost, score/banked capped at the exact maximum the round/progress could have earned, streak capped likewise, attempt clamped, and a finished flag honoured only for an idle round-1000 champion). It validates that `root` exists with `parent = null`, all node IDs are unique and non-empty, and every node reaches `root` without cycles or orphans (`valid_parent_tree`); malformed JSON or invalid trees fail closed to `initial`. Reordered JSON object keys are supported.

## Build & Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mind-map/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mind-map/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mind-map/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mind-map/stdio/build.sh
```

## Host ABI & Platform Contracts

`mind-map` binds three Roc platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside the multi-protocol adapter targets declared in [`app.toml`](app.toml) (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/mind-map"`, `wasm_bundle = "web/mind-map-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `App.program` at `core/App.roc:58-68`): Binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) targeting the Wasm32 8-callback Plaza guest ABI v1 specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm`** (`web/main.roc` -> `App.program` at `core/App.roc:58-68`): Binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) targeting the 8-callback Web Wasm ABI v1 specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) for `/mind-map`.
- **`roc-stdio`** (`stdio/main.roc` -> `App.stdio_program` at `core/App.roc:70-75`): Binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) targeting the native `x64musl` 3-callback stdio host (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `core/App.roc:971-972` defines `wants = |_model| "{}"` (with `layout` at `L966-967`, `records` at `L974-975`, `snapshot` at `L977-978`, and `restore` at `L1008-1009`), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) under [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Manifest Drift & Census Verification

- **Census verification:** Run `python3 pkgs/id/scripts/roc_app_census.py` (see [`roc_app_census.py`](../../scripts/roc_app_census.py)) inside `nix develop ./pkgs/id` to verify manifest metadata, build outputs, and all 24 inline `expect` checks in `core/App.roc`.
- **Scheduled CI & exchange contract:** Covered by [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (see [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)).
