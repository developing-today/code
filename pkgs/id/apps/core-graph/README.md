# Core Graph

Multi-platform Roc Rummager collections + Cobweb transclusion + multi-parent graph objects app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Multi-parent graph objects addressed via `id://<id>` URIs.
- Rummager collections filtering private members out of public views with zero metadata leak.
- Cobweb live and snapshot transclusion slots (live tracks source edits; snapshot stays pinned; private targets render `unavailable`).
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
- A deterministic `challenge` game over graph objects, parent links and collection visibility, with score/streak/strikes, paid hints, escalating rounds and `[Challenge] [Hint] [Next]` actions in the semantic view.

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
`id://<id>`).

- A correct answer scores points (more in later rounds, plus a streak
  bonus) and extends the streak; reaching the round goal wins the round.
- A wrong answer takes a strike and resets the streak; three strikes
  (lives reaching 0) lose the round.
- `hint` costs 5 points (once per question) for a clue about the current
  question that does not state the answer.
- After a win or a loss, `next` banks the round score and starts a harder
  round with a higher goal and larger numbers; `quit` leaves the game back
  to the graph commands (quitting outside the game still prints `BYE`).
- The semantic view shows the challenge round, goal, score, banked score,
  lives, streak and status, plus a `[Challenge] [Hint] [Next]` button row
  backed by `challenge`/`hint`/`next` UI actions. `records` includes the
  total `score` (banked + current) and a `challenge` summary object.
- Challenge state is stored additively in the `CG1` snapshot; legacy
  snapshots without the game fields restore to an idle, zeroed game.

```text
challenge
answer 5
answer oak-4
hint
next
quit
```

## Manifest contract (`app.toml`)

- **App:** `id = "core-graph"`, `name = "Core Graph"`, `version = "0.1.0"`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/core-graph"`
- **Platforms:** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/core-graph-web.wasm"`
- **Capabilities:** `purity = "impure"`, `permissions = ["graph", "graph.read"]` (note: `core/App.roc` `wants` currently subscribes only to `"graph"` with `"requests": []`)

## Build and test

```sh
roc test core/main.roc  # 12 inline expects in core/App.roc
bash program/build.sh   # roc-world module (program/core-graph.wasm)
bash web/build.sh       # standalone roc-web-wasm module (web/core-graph-web.wasm)
bash stdio/build.sh     # native x64musl roc-stdio binary (stdio/core-graph-stdio)
```
