# Mind Map

Pure multi-platform Roc hierarchical mind map with stable node IDs, cycle-rejecting reparenting, directed cross-links, outline/semantic rendering, and an optional deterministic challenge game about the current map (`core/App.roc`).

## Host & Manifest Contract

From `app.toml`:

- **App ID / Version / Genres:** `id = "mind-map"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program / Web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/mind-map"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default surface / Line mode:** `default_surface = "semantic"`, `line_mode = true`
- **WASM bundle:** `wasm_bundle = "web/mind-map-web.wasm"`
- **Purity / Permissions / Tests:** `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, and 12 inline `expect` checks in `core/App.roc`

## Initial Tree & Invariants

- `init(_seed)` starts with `root = "R"` and four nodes: `Q` (`"Projects"`, parent `"R"`, position `[0, 1]`), `R` (`"Root"`, root parent `null`, position `[1, 0]`), `U` (`"Archive"`, parent `"R"`, position `[2, 1]`), and `V` (`"Archive"`, parent `"R"`, position `[3, 1]`).
- Stable node IDs support identically named siblings (`U` and `V` both `"Archive"`).
- Reparenting walks up the parent chain from `new_parent` and returns `outcome = "refused-cycle"` on self or descendant cycles without mutating the tree; missing nodes or reparenting `root` return `outcome = "refused"`.
- Cross-links are untyped directed pairs (`{ from, to }`) that reject self-links, missing endpoints, or duplicate `(from, to)` pairs (`outcome = "refused"`), and remain intact across reparent and rename operations.
- Outline rendering clips traversal depth to `fuel = 8` in `roc-stdio` `outline` and `fuel = 12` in semantic `view`, while `snapshot`/`restore` preserve arbitrarily deep valid trees regardless of node order.

## Commands

### World / Web JSON (`program.update`)

Events with `pid == 0` are no-ops. For `pid != 0`, `update` decodes JSON objects keyed by `"kind"` (invalid JSON or unknown kinds set `outcome = "refused"`):

- `{"kind":"AddNode","id":"<id>","name":"<name>","parent":"<parent>","x":<u64>,"y":<u64>}` (`outcome = "added"`; defaults empty `name` to `id`)
- `{"kind":"Rename","id":"<id>","name":"<name>"}` (`outcome = "renamed"`; requires non-empty `name`)
- `{"kind":"Reparent","id":"<id>","new_parent":"<parent>"}` (`outcome = "moved"`, `"refused-cycle"`, or `"refused"`)
- `{"kind":"AddCrossLink","source":"<id>","target":"<id>"}` (`outcome = "linked"` or `"refused"`)
- Challenge kinds (lowercase spellings also accepted): `{"kind":"Challenge"}`, `{"kind":"Answer","answer":"<id-or-number>"}`, `{"kind":"Hint"}`, `{"kind":"Next"}`, `{"kind":"Check"}`, and `{"kind":"QuitChallenge"}` (outcomes `challenge`, `challenge-correct`/`challenge-won`, `challenge-hint`, `challenge-next`, `challenge-quit`, or `refused` when not applicable)

### Escape-Free `roc-stdio` Line CLI (`stdio_program`)

Initial reply is `READY mind-map root=R nodes=4`:

- `rename <id> <name>` — Rename a node (`RENAME <id> outcome=<outcome>`).
- `reparent <id> <parent>` — Reparent a node (`REPARENT <id> -> <parent> outcome=<outcome>`).
- `link <src> <dst>` — Add a directed cross-link (`LINK <src>-><dst> outcome=<outcome>`).
- `add <id> <parent> <name>` — Add a child node at `x = len(nodes)`, `y = 2` (`ADD <id> outcome=<outcome>`).
- `outline` — Emit indented outline joined by `;` (`OUTLINE ...`).
- `challenge` — Start (or re-show) a challenge round; see below.
- `answer <id-or-number>` — Answer the current challenge question.
- `hint` — Buy a clue for the current question (see below).
- `next` — After a win or loss, bank the round score and start the harder next round.
- `check` — Re-show the challenge goal/score/lives/streak/round and current question without penalty.
- `reset` / `clear` — Return to the initial tree and challenge state.
- `help` / `usage` — Print command summary.
- `quit` — During a challenge, bank the round score and go back to the map; otherwise emit `BYE`.
- Unknown commands emit `ERR: unknown_command`.

## Challenge Game

`challenge` starts deterministic rounds of questions about the current map, rotating by round and progress through: total node count, parent id of a picked node, root children count, leaf count, depth of a picked node (root is depth 0), and cross-link count. Ordinary editing commands keep working during a round, and questions are always judged against the map as it stands when answered.

- **Goal / win:** round `N` needs `3 + N` correct answers; reaching the goal wins the round (`WIN`).
- **Score / streak:** a correct answer scores `10*N + 5*streak` points and extends the streak.
- **Strikes / lose:** a wrong answer is a strike, resets the streak, and keeps the same question; 3 strikes (lives reach 0) lose the round (`LOSE`).
- **Hint:** `hint` costs `5*N` points, charged against the round score first with any remainder carried as hint debt against future correct answers (so it is never free at score 0), once per question, and gives a concrete clue (e.g. the picked node's depth, or a named example leaf/non-leaf).
- **Next:** after a win or loss, `next` banks the round score into `banked_score` and starts round `N + 1` with a larger goal, higher point values, a shifted question rotation, and 3 fresh lives (a winning streak carries over). `next` mid-round is refused.
- **Quit:** `quit` during a challenge banks the round score and returns to ordinary editing at round 1; `quit` outside a challenge still emits `BYE`.
- **View:** the semantic view shows a Challenge section with the button row `[Challenge] [Hint] [Next]`, the `challenge state=… round=… goal=… progress=… score=… banked=… lives=… streak=…` summary, and the current question, plus `Challenge`/`Hint`/`Next` UI actions alongside the existing Add Node / Cross-Link actions. The status bar carries the same summary.

## Records, Snapshot & Restore

- `records` and `snapshot` both emit the original document plus additive challenge fields: `{"root":<str>,"nodes":[{"id":<str>,"name":<str>,"parent":<str|null>,"position":[<x>,<y>]}],"cross_links":[{"from":<str>,"to":<str>}],"outcome":<str>,"challenge_state":<str>,"challenge_round":<u64>,"score":<u64>,"challenge_score":<u64>,"banked_score":<u64>,"lives":<u64>,"streak":<u64>,"challenge_progress":<u64>,"challenge_hint_used":<bool>,"challenge_hint_debt":<u64>}`, where `score` is the total (`banked_score + challenge_score`).
- `restore` accepts legacy snapshots without the challenge fields, defaulting them to the initial challenge state (`off`, round 1, 3 lives, zero score/streak/progress/debt), and clamps restored challenge numbers to sane ranges. It validates that `root` exists with `parent = null`, all node IDs are unique and non-empty, and every node reaches `root` without cycles or orphans (`valid_parent_tree`); malformed JSON or invalid trees fail closed to `initial`. Reordered JSON object keys are supported.

## Build & Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mind-map/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mind-map/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mind-map/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mind-map/stdio/build.sh
```
