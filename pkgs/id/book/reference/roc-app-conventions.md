# Roc app conventions

Source: `pkgs/id/apps/*/` (the 387 packaged apps), `pkgs/id/packages/id-app-kit/`, `pkgs/id/packages/id-midway-kit/`, `pkgs/id/packages/id-utility-kit/` and `pkgs/id/scripts/roc-check-apps.sh` — provenance only; this chapter is complete without following it.

Every packaged Roc app under `pkgs/id/apps/` has the same shape. Its rules
live in one platform-agnostic package. Each host gets a thin `main.roc`, and
the shared kits supply the plumbing that apps used to copy. Follow this shape
for a new app, so the checks, the roster and the playthroughs can find it
without special cases. `python3 scripts/roc-kit.py new <dir>` defaults to
`--template editor` (a one-line editor), and also accepts `--template live` (a
live two-pilot river game), `--template game` (a seeded game already on `Rng`,
`Tape`, `Record`, `Commands` and `Panel`), `--template tool` (a calculator with
the workspace kit's presets, history, comparison and export), `--template board`
(a seeded board puzzle that reads clicks with `Pointer.read` and typed moves in
a terminal), and `--template table` (a four-seat card game with private hands,
a committed shuffle and a replayed save). [Shared Roc helpers](roc-shared-helpers.md) lists the
calls this page refers to.

## Directory layout

| Path               | What it holds                                                                                                                                                                                                                                                                                                                                                              |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `app.toml`         | The manifest: `[app]`, `[program]`, `[interfaces.web]` and `[platforms]` are present in every packaged app; `AppManifest` also accepts optional `[interfaces.cli]`, `[interfaces.input]`, `[capabilities]`, `[resources]`, `[accessibility]`, `[curator]`, `[bridge]`, `[specializations]`, `[purity]`, `[performance]`, `[assets]`, and `[platforms.transport]` sections. |
| `README.md`        | What the app is and how to play or use it.                                                                                                                                                                                                                                                                                                                                 |
| `core/` or `game/` | The app's own package: `main.roc` (`package [App]` or `package [Game]`) and the module itself. Games use `game/`; other apps `core/`.                                                                                                                                                                                                                                      |
| `program/main.roc` | The `roc-world` host, which the `[program]` section points to.                                                                                                                                                                                                                                                                                                             |
| `web/main.roc`     | The `roc-web-wasm` host. Its `build.sh` writes the `wasm_bundle` named in `[platforms]`.                                                                                                                                                                                                                                                                                   |
| `stdio/main.roc`   | The `roc-stdio` terminal host, usually with a `build.sh`. Midway games build theirs with `scripts/build-midway.sh`.                                                                                                                                                                                                                                                        |

The package's `main.roc` names only the dependencies the module imports.
Point each one at a sibling under `../../../packages/` or at the platform
package `../../../examples/roc-world/package.roc` (alias `lib`).

## The program record

The module exports one record, `program`, that every host wraps. A game's
`Game.program` has this shape:

```roc
program : {
    init : U64 -> Model,
    update : Model, U64, Str -> Model,
    view : Model -> Str,
    layout : Model, U64, U64 -> Str,
    records : Model -> Str,
    wants : Model -> Str,
    snapshot : Model -> Str,
    restore : Str -> Model,
}
```

`wants` returns `"{}"` when the program needs no host capability, the
same text that `RunEnvelope.encode_wants(RunEnvelope.wants_none)` gives; the
`v`, `subscribe` and `requests` keys may all be left out when empty.
`init` takes a seed and must not read a clock or entropy. `update` takes
the participant id and one line or JSON event. Canonical T2/T3 snapshots
round-trip durable state:
`snapshot(restore(snapshot(m))) == snapshot(m)`. Valid legacy
nine-character board inputs are still accepted and canonicalized to T2,
so byte equality is not the oracle for that compatibility path. Transient
feedback and host receipts are not snapshot data, so whole-model equality
is not the round-trip oracle. Invalid or noncanonical inputs fall back to
`init(0)`; a package used for signed replay must expose an explicit
validation receipt when the host needs to distinguish that fallback from
an accepted initial snapshot.

## Host entrypoints

The web and program hosts are always the same four lines.

```roc
app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
```

`program/main.roc` uses `roc-world/platform.roc`. An app with a `core/`
package uses `core:` and `App`. A host on `roc-world/platform-pure.roc`
exports `program_pure`.

A browser that needs a dedicated view may forward `App.web_program` or
`Game.web_program`. Define it in the package as
`web_program = { ..program, view: web_view }`. The guard in
`scripts/roc_app_host_shape.py` checks the forwarding declaration and the
view override during `roc-test.sh`. Apps with both Wasm targets must also
pass `web-world-parity.mjs`, which compares the view and both layouts.
Bridge forwards `App.program` on both targets, so each presents the legal
actions for the current seat. It retains a text layout and stdio view.

The stdio host is where apps differ. Pick the first row that fits:

| The app                                                        | `stdio/main.roc`                                                           |
| -------------------------------------------------------------- | -------------------------------------------------------------------------- |
| A one-seat game whose board is its view                        | `program = Inspect.stdio(Game.program)`                                    |
| The same, plus `state` and `reset`                             | `program = Inspect.stdio_resettable(Game.program)`                         |
| The same, plus `snapshot`, `restore <text>`, `view` and `quit` | `program = Inspect.stdio_full(Game.program, app_id)`                       |
| A two-seat board game answering each line with a status        | `program = Inspect.stdio_turns(Game.program, app_id, summary, seat)`       |
| A live game answering each input with a status line            | `program = Inspect.stdio_status(Game.program, app_id, summary, status)`    |
| Any app with its own line protocol                             | `program = App.stdio_program`, exported from the package next to `program` |

The `Inspect` adapters come from id-midway-kit (alias `midway`). A custom
protocol lives in the package, so its tests run with the app's other tests.

## Commands and views

A one-calculation app's whole `update` is
`Commands.dispatch(model, raw, limit, help_message, { reset, example, apply })`
from id-app-kit. It answers over-long lines, multi-line pastes and `help`
the same way in every app. Use `Commands.dispatch_rows` when the app lists
results in `extra_lines`, and `Commands.route_event` when the host sends
JSON events. A utility app with presets, history, undo and export takes
those commands from id-utility-kit instead of writing them again. A seated
table game's view is `Panel.seated_table`, and a table or board game's
terminal view is `Panel.table_text`.

Read a mouse or touch release with `tap = Pointer.read(event)` from `lib`. Its
`release` is true only for a pointer release whose `x` and `y` are both
whole numbers, so a game tests `tap.release`, then its own rule for
`tap.button` and `tap.is_click`, and uses `tap.x` and `tap.y` as the cell.

## Saves and records

A seeded game saves as a tag, its seed and level, and the keys it accepted:
`Tape.write(tag, seed, level, keys)`, or `Tape.write_seed` with no level. It
restores with `Tape.replay` or `Tape.replay_seed`, which accept a save only
when the replay saves back to exactly the same text. Choose a new
three-character tag for each game and never reuse one, so one game's save
can't load in another.

`records` is the JSON a playthrough reads. A completion game builds it with
`Record.completion`, so every app writes the same `seat`, `humans`,
`difficulty`, `cpu`, `score`, `p1` and `app_result` fields with escaped
strings.

## Randomness, cards and hidden hands

Draw from a seed with `Rng.park_miller_draw` or `Rng.step` (alias `rng`), and
deal with `Cards.draw_order` or `Cards.draw_shuffle` (alias `cards`). A game
that hides cards projects each viewer's view through `HiddenView` (alias
`hidden`), so no hand reaches a viewer who may not see it.

## Tests and checks

Put `expect` blocks in the module itself. Keep the expects a change was
reviewed against, so a refactor shows it changed nothing. Never run builds
or tests on a laptop or a sandbox. Dispatch them to a remote runner:

```sh
bash scripts/roc-check-apps.sh --jobs 4 --tests
```

This runs `roc check` on every entrypoint and `roc test` on every app and
shared package. Before merging a branch, the quick form checks only what it can
break: the apps and packages it changed and every app or package that
imports a changed package, however indirectly.

```sh
bash scripts/roc-check-apps.sh --jobs 4 --tests --changed origin/main
```

A change to a widely shared package, such as `examples/roc-world`, still
reaches nearly every app. `roc-test.sh` also refuses a change that pastes back one of
the shared helpers listed in [Shared Roc helpers](roc-shared-helpers.md).
A warning fails the check, so name unused parameters with a leading
underscore and never shadow a module-level name.

A type declared with `:=`, and a `Try` whose error is such a type, has no
`==`, so an `expect` cannot compare it with `== Ok(2)` or `== Err(Full)`.
Match it instead, as in
`expect match Stack.pop(s) { Ok(n) => n == 2  Err(_) => Bool.False }`, or
compare its fields. Dispatch the `--changed origin/main` check above before
merging a branch, so a break like this never reaches main.

## Host ABI & Platform Contract

Every catalog app listed in the [app roster](app-roster.md) targets up to three living Roc host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
