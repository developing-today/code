# Core Graph

Multi-platform Roc Rummager collections + Cobweb transclusion + multi-parent graph objects app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Multi-parent graph objects addressed via `id://<id>` URIs.
- Rummager collections filtering private members out of public views with zero metadata leak; a public object's private/missing parents are likewise neither named nor counted in the view or `records`, stdio `list` counts public objects only, `records` carries only the last command word (never a raw payload/body), and unknown policy strings fail closed to `private` (unknown transclusion kinds fail closed to pinned `snapshot`).
- Cobweb live and snapshot transclusion slots (live tracks source edits; snapshot stays pinned; private targets render `unavailable`).
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
- A deterministic `challenge` game over graph objects, parent links and collection visibility, with score/streak/strikes, paid hints (debt when the score cannot pay, capped per round), seed/attempt-rotated questions, escalating rounds, GOAL/DANGER/HINT/GRADE lines and a verbatim, state-aware `Buttons:` row in the semantic view whose tokens are exactly the accepted commands.

## Export public parent links

`graph-plan` in the stdio app prints a native graph proposal on one line.
A Roc host can obtain the same projection with `App.graph_plan(state)`.
Both forms are pure. Saving an object, rendering a view and exporting
a proposal leave the native collection untouched.

Use raw portable descriptor IDs as the object names for the child and
parent. In the stdio session, replace `CHILD` and `PARENT` with those
IDs, then enter the following commands.

```text
object CHILD Child note
object PARENT Parent note
parent CHILD PARENT
graph-plan
```

Only parent links with two public endpoints in the model and canonical
descriptor-shaped IDs are included. Private and missing endpoints, local
nicknames, object bodies and owner metadata stay out of the proposal.
The shape check cannot distinguish a descriptor ID from a byte hash.
The native collection must contain both actual descriptors. The app
refuses oversized plans instead of silently dropping links.

Save only the JSON response line to `proposal.json`. Review the proposed
relationships before applying them to an authorized local collection.

```sh
id graph --store PATH apply < proposal.json
```

For a preview without storage, use the [pure graph package](../../packages/id-graph/README.md)
and an authorized descriptor map with `id graph eval`.

## Challenge game

`challenge` starts a deterministic round of graph questions that cycle
through counting public objects, identifying a correct parent link, and
counting collection members visible to a non-owner. The puzzle graph is
synthetic, so playing never reads or leaks private objects from the model.
Reply with `answer <count|id>` (a parent answer may also be given as
`id://<id>`). Commands and answers are case-insensitive (`CHALLENGE`,
`Answer 05`, `ANSWER ID://OAK-4` all work; object ids and bodies keep
their case). Malformed answers, stray extra arguments (including
`reset junk`) and unknown/empty commands are refused with a notice and
take no strike and change nothing.

- A correct answer scores points (more in later rounds, plus a streak
  bonus) and extends the streak; reaching the round goal wins the round.
- A wrong answer takes a strike and resets the streak; three strikes
  (lives reaching 0) lose the round.
- `hint` costs 5 points plus the round bonus (once per question, at most
  3 per round) for a clue about the current question that does not state
  the answer. A hint is never free or floored away at score 0: the score
  pays what it covers and any shortfall becomes debt, deducted from the
  next points earned. Debt survives `restart`, retry-after-loss, `quit`
  and `next`; only the full `reset`/`clear` wipe (graph and banked score
  included) clears it. Using a hint also costs the flawless S grade.
- After a win, `next` banks the round score and starts a harder round
  with a higher goal and larger numbers. After a loss, `next` retries the
  same round with the unbanked score forfeited (banked score kept) -- a
  loss never banks points or escalates difficulty. `restart` replays the
  current round at any time, keeping the graph, banked score and round
  (unbanked score forfeited); `quit` leaves the game back to the graph
  commands (quitting outside the game still prints `BYE`). `reset`/`clear`
  still wipe everything, graph included.
- Question numbers rotate with the init seed and an attempt counter that
  `restart`, retry-after-loss and `quit` each bump, so memorised answers
  and already-bought hints do not replay on the next attempt. Seed 0,
  attempt 0 is the legacy opening round.
- The semantic view shows the challenge round, goal, score, banked score,
  lives, streak, hints used and debt, GOAL/DANGER/HINT/GRADE lines (grade
  S/A/B on a win by strikes and hints used, F on a loss), and a verbatim,
  state-aware button row -- every token is an accepted command exactly as
  written (argument commands reply with their usage):
  - idle: `Buttons: [object] [parent] [collect] [transclude] [graph-plan] [list] [challenge] [reset] [clear] [help] [usage] [quit]`
  - playing: `Buttons: [object] [parent] [collect] [transclude] [graph-plan] [list] [challenge] [answer] [hint] [restart] [help] [usage] [quit]`
  - won/lost: `Buttons: [object] [parent] [collect] [transclude] [graph-plan] [list] [next] [restart] [help] [usage] [quit]`
    `records` includes the total `score` (banked + current) and a
    `challenge` summary object (including `hints` and `debt`).
- Challenge state is stored additively in the `CG1` snapshot; legacy
  snapshots without the game fields restore to an idle, zeroed game, and
  a default seed/attempt/hints/debt encodes without the new fields
  (byte-identical to the previous format). Tampered game fields are
  clamped to reachable states on restore (unknown status to idle, round
  capped, goal recomputed from the round, a playing score kept below the
  goal, seed/attempt/hints/debt capped), and a capitalized `Private` (or
  any unknown) policy still restores as private.

```text
challenge
answer <count from the question>
answer <parent id from the question>
hint
next
quit
```

## Manifest contract (`app.toml`)

- **App:** `id = "core-graph"`, `name = "Core Graph"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/core-graph"`
- **Platforms:** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/core-graph-web.wasm"`
- **Capabilities** include `graph`, `graph.read` and `graph.get`. The app declares `purity = "impure"`.

## Build and test

From the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/core-graph/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/core-graph/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/core-graph/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/core-graph/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/core-graph/web/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/core-graph/core/main.roc  # 21 inline expects in core/App.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/core-graph/program/build.sh   # roc-world module (program/core-graph.wasm)
nix develop ./pkgs/id --command bash pkgs/id/apps/core-graph/web/build.sh       # standalone roc-web-wasm module (web/core-graph-web.wasm)
nix develop ./pkgs/id --command bash pkgs/id/apps/core-graph/stdio/build.sh     # native x64musl roc-stdio binary (stdio/core-graph-stdio)
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app core-graph
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Host effects** follow the [wants protocol](../../crates/id-caps/WANTS_PROTOCOL.md). The `wants` function in [App.roc](core/App.roc) returns `{}` when idle and one typed `graph.get` request while a public file inspection is pending.

## Inspect a public file

On a host with `graph.get`, enter `inspect` and an exact
`content/raw-blake3-256.<64 lowercase hex digits>` ID. Use a content
hash or the ID of a file descriptor. The host checks access and verifies
the bytes. The preview shows the verified content hash and small UTF-8
text. It leaves the editable graph and public records unchanged. Binary
files, refusals and malformed answers never become graph commands.
Only one read can be pending. A snapshot preserves the pending request.
Replaying a completed run uses the recorded host event.

The standalone line interface has no graph reader. The interactive
command belongs to the WebAssembly and native world editions.

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "core-graph"`, `name = "Core Graph"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/core-graph"`.
- **Platforms & purity:** `supported` lists all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/core-graph-web.wasm"`, `purity = "impure"`, `permissions = ["graph", "graph.read", "graph.get"]`.
- **Source anchors:** `App.program` (`core/App.roc:92-102`), `App.stdio_program` (`104-109`), `layout` (`945-946`), `wants` emitting `RocCap.graph_request` (`950-956`), `records` (`958-959`), `snapshot` (`1016-1017`), `restore` (`1035-1036`), and `21` inline `expect` checks.
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app core-graph` alongside the `roc check` and `roc test` commands above.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T20:05:46Z` (`origin/main` `7ac01f6bd25a`, producer `Gemini`; reconciled inline `expect` count to `21` at `c93c01a5aef8` and flagged unused `graph`/`graph.read` capability over-declaration):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                            | Verified source / contract alignment                                                                                                                                                                                                                                                                                   |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "core-graph"`, `name = "Core Graph"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`                                                                             | Matches `records` `"app_id":"core-graph"` (`core/App.roc:967`) and directory `pkgs/id/apps/core-graph/`.                                                                                                                                                                                                               |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                            | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:102`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) builds `program/core-graph.wasm`.                                                                                              |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/core-graph"`                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) builds `web/core-graph-web.wasm` and runs `wasm_size_budget`.                                                                                                 |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/core-graph-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `App.stdio_program` (`core/App.roc:109`); [`stdio/build.sh`](stdio/build.sh) builds `stdio/core-graph-stdio`. `core/App.roc` has 21 inline `expect` checks (`L513-1644`).                                                                                             |
| `[platforms]` (capabilities) | `purity = "impure"`, `permissions = ["graph", "graph.read", "graph.get"]`                                                                                                                                              | **Note flagged:** `wants` (`core/App.roc:950-956`) emits `{}` when idle and one `RocCap.graph_request` (`graph.get`) with empty subscriptions `[]` while a public file inspection is pending; `graph` and `graph.read` are not emitted in `wants` (see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)). |
