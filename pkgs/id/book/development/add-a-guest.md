# Add a Roc guest app

Source: `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/crates/id-cli/src/cli/world.rs` and `pkgs/id/apps/tic-tac-toe/app.toml` in https://github.com/developing-today/code/blob/main/pkgs/id/examples/roc-world/platform.roc — provenance only; this chapter is complete without following it.

A guest app is a Roc program compiled to an import-free WebAssembly module and run by the host under the Plaza ABI v1 contract. This chapter covers writing one, checking it offline, and putting it in front of users through the program gallery. The runtime model behind it is [Worlds and the Roc guest runtime](../concepts/worlds.md); the host-side commands are in [World commands: administering and verifying](../reference/cli-worlds-admin.md).

## Where guest apps live

Worked examples live in `pkgs/id/examples/`. Each app is a directory holding its Roc source, a `README.md`, a build script, and — for most apps — a checked-in `.wasm` build of the guest, so the host conformance suites run without a Roc toolchain installed.

| Directory                                        | What it demonstrates                                                                                                                                                                                                                                                                                                     |
| ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `examples/roc-counter/`                          | The smallest complete world: guests send `inc`, all participants see the count, and `records` mirrors the count to the host.                                                                                                                                                                                             |
| `examples/roc-text-counter/`                     | The same counter on the legacy plain-text presentation, importing no platform modules.                                                                                                                                                                                                                                   |
| `examples/roc-chat/`                             | Chat over the capability protocol: `chat.say` and `chat.history` through `RocCap`.                                                                                                                                                                                                                                       |
| `examples/roc-grid/`                             | The `RocGrid` library: a 4×3 byte grid with bounds-checked reads.                                                                                                                                                                                                                                                        |
| `examples/roc-mind-map/`                         | Stable IDs with duplicate labels, a typed cross-link, refused cycles, preserved positions.                                                                                                                                                                                                                               |
| `examples/roc-burrow/`                           | An excavation game on a semantic text grid: dig/walk commands, a clear quota gating the exit, literal-vector host replay.                                                                                                                                                                                                |
| `examples/roc-screen/`                           | The `Screen` and `Key` libraries: a structured screen document instead of text.                                                                                                                                                                                                                                          |
| `examples/lounge/`                               | The capability system end to end: subscriptions, arrival greetings through `chat.say`, and refusal counting.                                                                                                                                                                                                             |
| `examples/territory/`                            | A complete multiplayer game: at most 8 seated players on a 16×8 grid, adjacency-only claiming, seats that persist across leave, rejoin and restart.                                                                                                                                                                      |
| `examples/roc-cap-demo/`                         | A capability-dependent Roc library plus its app, with two compile-must-fail negative tests for the library import gate.                                                                                                                                                                                                  |
| `examples/roc-import-policy/`                    | Not an app: the compile-fixture matrix for the import gate, executed by the `id-caps` integration test `roc_import_policy`.                                                                                                                                                                                              |
| `examples/rust-world/`, `examples/rust-counter/` | Not Roc: the Rust twin SDK (`plaza_sdk`) and its counter example, emitting the same Plaza exports.                                                                                                                                                                                                                       |
| `examples/rust-cells/`                           | A second Rust Plaza guest. Step a bounded 5×5 glider with `step`, edit its initial board with `toggle X Y`, or restart it with `reset`. Its Wasm oracle checks each generation, screen output and resume into a fresh instance. Build this standalone example from source.                                               |
| `examples/rust-orbit/`                           | A Rust Plaza arcade guest for `orbit-arcade/edge-descent` (#13606). Queue one steer/fire order per tick, advance the single logical clock with manual `Tick` inputs, and clear the wave before the formation reaches the cannon row. Its Wasm oracle and the `ORBIT_WASM` host test replay the literal vector.           |
| `examples/rust-colony/`                          | A Rust Plaza hauling guest for `colony/two-deliveries` (#13605). Mine adjacent ore one at a time, walk it to the stockpile and deposit it until two ore are delivered; a full pack refuses mining. Its Wasm oracle and the `COLONY_WASM` host test replay the literal vector.                                            |
| `examples/rust-sketch/`                          | Not Roc: the `sketch/redo-as-new-stroke` guest (#13608) on `plaza_sdk` — draft vertices stay transient, confirmed strokes are immutable, undo leaves a tombstone, and copy assigns a fresh ID with provenance. Its host load/play fixture is `tests/sketch_host_play.rs` (#13656); `just test-sketch` runs both.         |
| `apps/tic-tac-toe/`                              | One of the 393 packaged apps, outside `examples/`: an `app.toml` plus `program/main.roc`. Packaging is an `app.toml` declaring `[program] kind = "roc-world"` and the `[interfaces.web]` binding where the app takes a web surface.                                                                                      |
| `examples/tutorials/notes-wall/`                 | The App development tutorial app: one pure `core/` package with `program/`, `web/` and `stdio/` shims, a sidecar `specializations.toml`, and `verify.sh`, which builds it and runs it on stdio, web Wasm, HTTP, Gemini and telnet. Walked through in [App development: start with a portable guest](app-development.md). |

## Scaffold a new app

```sh
id world new <DIR>
```

`id world new` is a local command; it contacts no node. It creates `<DIR>` — which must be absent or empty — and writes three files into it:

- `main.roc` — the guest source, implementing the eight entry points below.
- `build.sh` — the build script for the guest module.
- `README.md` — the app's readme.

The `--name <NAME>` flag sets the world name in the scaffold; its default is `world`.

Start from the scaffold, or copy `examples/roc-counter/` when the new app is closer to a counter than to the scaffold. Keep the app's directory self-contained: source, build script, readme, fixtures and the checked-in `.wasm` build live together, as they do in every directory in the table above.

## The platform package: `examples/roc-world`

Every Roc guest builds against the one shared platform package in `examples/roc-world/`:

- `platform.roc` is the platform definition. It exposes nine pure-Roc modules to apps: `Screen`, `Key`, `RocJson`, `RocGrid`, `RocCap`, `RocText`, `Term`, `Ui` and `Line`, each a `.roc` file beside it in the same directory. `Ui` builds the portable `semantic/1` view document that every shell lowers; `Line` parses line commands and formats escape-free text. A second platform file, `platform-no-caps.roc`, exposes the platform with no capability module; it exists so the import gate's negative tests have a platform under which a capability-dependent library must fail to compile. A third, `platform-pure.roc`, drops `RocCap` and the `wants` entry point for apps that request no capabilities.
- `package.roc` exposes those nine modules plus `RocList`, `RocNum`, `RocApart`, `Viewer` and `Pointer` (14 modules total: `Screen`, `Key`, `RocJson`, `RocGrid`, `RocCap`, `RocText`, `RocList`, `RocNum`, `RocApart`, `Term`, `Ui`, `Line`, `Viewer`, `Pointer`) as a plain Roc package, so app logic can be written once and compiled against several platforms (see the next section).
- `host/` holds the freestanding Zig host adapter: `host/src/host.zig`, `host/src/native_worker.zig` and the generated `host/src/roc_platform_abi.zig`. `build-host.sh` and `build-native.sh` at the package root build it.
- `ABI.md` in the same directory is the written Plaza ABI v1 contract.
- The app readmes pin the Roc toolchain as `nightly-2026-10-04-130536d` and the host's Zig as `0.16`. The host-side compiler lookup honours the `ID_ROC_BIN` and `ID_ROC_PLATFORM` environment variables and the matching serve and world flags; their defaults and fallbacks are in [Configuration and environment](../reference/configuration.md).

A guest program provides all eight entry points the platform requires. Some may be stubs, but all eight must exist:

| Entry point | Signature, in words                       | Contract                                                                      |
| ----------- | ----------------------------------------- | ----------------------------------------------------------------------------- |
| `init`      | seed → model                              | The seed is the `U64` the host starts the world with.                         |
| `update`    | model, participant id, event text → model | Participant id `0` is reserved for host events, including capability results. |
| `view`      | model → text                              | Legacy text, or a portable screen document.                                   |
| `layout`    | model, width, height → text               | Viewport-sized rendering.                                                     |
| `records`   | model → text                              | A JSON object projection; the host mirrors it and serves it to readers.       |
| `wants`     | model → text                              | Subscriptions and one-shot capability requests, as JSON.                      |
| `snapshot`  | model → text                              | The whole state as text, for journal checkpoints.                             |
| `restore`   | text → model                              | The inverse of `snapshot`.                                                    |

`update` and `view` are pure. The platform requires no `Task`, and the guest has no host functions to call: all effects go through the capability protocol below.

## One app, several platforms

Most packaged apps under `apps/` are no longer a single `program/main.roc`. They follow a split layout, with `apps/qotd/` as the smallest packaged example:

- `core/main.roc` is a Roc `package` that depends on `examples/roc-world/package.roc`; `core/App.roc` holds the model, `update`, the `Ui` view, `records`, `snapshot` and `restore`, and exports `App.program` (the eight entry points) and `App.stdio_program` (`init`, a two-argument `update`, and an escape-free text `view`).
- Thin shims, each about ten lines, bind that package to a platform: `program/main.roc` → `examples/roc-world/platform.roc` (Plaza Wasm, served by `id serve` over the web, HTML, Gopher, Gemini, telnet and SSH shells), `web/main.roc` → `examples/roc-web-wasm/platform.roc` (a standalone browser module driven by `examples/roc-web-wasm/web/runtime.mjs`), and `stdio/main.roc` → `examples/roc-stdio/platform.roc` (a native `x64musl` and `arm64musl` line-mode binary). Each shim has its own `build.sh`; build outputs (`*.wasm`, `*-stdio`) are gitignored.
- `app.toml` gains a `[platforms]` table: `supported`, `default_surface`, `line_mode`, `wasm_bundle`, `purity`, `permissions`, and optional `[platforms.transport]` (#21549). The shipped parser (`id-cli/src/app_manifest.rs`) enforces `#[serde(deny_unknown_fields)]` and now also accepts optional `[accessibility]`, `[curator]`, `[bridge]`, `[specializations]`, `[purity]`, `[performance]`, and `[assets]` tables (though the `notes-wall` tutorial still keeps its sidecar `specializations.toml` pending tutorial cutover).

The protocol shells lower the same `Ui` document through `id-render` (`lower_semantic_html`, `lower_semantic_terminal`, `lower_semantic_gopher`, `lower_semantic_gemini`); the matching Roc reference platforms are `examples/roc-{html,gopher,gemini,telnet,ssh}/`. Run `roc test core/main.roc` (the package, not `core/App.roc` alone) to execute an app's expects. The walk-through, with a runnable verifier, is [App development: start with a portable guest](app-development.md).

## Make a game playable by touch

In the store's player, a guest that returns a semantic view (`Ui.button`, `Ui.form`) is tappable as it is. A guest that returns text can only be typed at, which on a phone means not played. Give such a game a touch screen in `pkgs/id-explorer/player/touch/`:

- Add an entry under the app's id to `puzzles.mjs`, `arcade.mjs` or `tables.mjs`. It is a pure function from the guest's records and text to a screen: a status line, a board, and groups of buttons whose `do` is a command the guest already reads. `view.mjs` lists the fields and does the drawing.
- Read boards and state from `records` rather than from the text, so that rewording a message never breaks the buttons. Publish what the screen needs there: Shogi lists its `legal_moves`, Cage Sudoku its `cells` and `cages`.
- A tool that waits for a command such as `split 42.50 3 18` gets labelled fields instead: one line per job in `tools.mjs`, like `"Split a bill: split {Bill|42.50} {People|3} {Tip, %|18}"`. The starting values must be a working example, because the build submits them.
- `node test/play-catalog.mjs built/try <app-id>` plays the staged game with nothing but its touch screen. It fails when a state has nothing to press, or when a button sends something the game does not understand. The store's build runs it for every game.

## The Plaza ABI v1 contract

The compiled module is import-free WebAssembly: no WASI, no filesystem, network, clock or randomness imports. The module exports `memory` plus the `plaza_*` exports defined in `ABI.md`. The required exports are `memory`, `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view` and `plaza_out_len`. Optional exports are `plaza_abi_version` (returns `1`), the paired profile getters `plaza_compiler_dialect_version` and `plaza_state_codec_version`, `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot` and `plaza_restore` (the last two are a pair, both present or both absent), and `plaza_error_ptr` / `plaza_error_len` for diagnostics, at most 4096 bytes.

The host runner is `id_worlds::sandbox::{Sandbox, WorldInstance}` on wasmtime. Fuel and memory are bounded by the world's runtime limits; the limits and their defaults are stated in [World commands: administering and verifying](../reference/cli-worlds-admin.md).

### The capability protocol

Effects are requested, never performed directly. `plaza_wants` — surfaced in Roc as the guest's `wants` entry point — returns a UTF-8 JSON document of the form `{"v":1, "subscribe":[...], "requests":[{"id":"r1","cap":"time.now","args":{}}]}` parsed with duplicate-key rejection (`id_core::json_unique::parse_json_without_duplicate_keys`), preventing last-wins collapsing of `v`, `subscribe`, `requests`, or request `args`. When `args` is present on a request it must be a JSON object or `null` (scalars and arrays are rejected). The document is at most 64 KiB (`MAX_WANTS_BYTES`), with at most 64 subscriptions and 64 requests (`MAX_WANTS_ENTRIES`), at most 4 distinct tick intervals (`MAX_TICK_INTERVALS`), and at most 4 concurrent `loc.watch` subscriptions (`MAX_LOC_WATCHES`, minimum interval `MIN_LOC_WATCH_INTERVAL_MS = 5000` ms). The host answers each request with a participant-`0` `update` event (capped at 64 KiB, `MAX_EVENT_BYTES`) carrying a `cap` result: `ok` with a value, or `ok: false` with one of the seven stable error codes (`cap_denied`, `unknown_cap`, `bad_args`, `failed`, `actor_denied`, `outside_ceiling`, `result_too_large`) and an optional advisory `"reason"` string. Host events are journaled, so a replay feeds the same events back through `update` in the same order.

In Roc, do not build these documents by hand. `RocCap` is the client library: it allocates request ids (`r0`, `r1`, …), tracks which requests are outstanding, and routes result events back to the caller. It provides request builders including `chat_request`, `now_request`, `players_request`, `world_request`, `history_request`, `records_request`, `schedule_at_request` and `schedule_cancel_request`. The provider catalog itself — capability names, argument schemas and bounds — is owned by `id_caps::world_caps` and documented in full in [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md); a request for a capability the world was not granted returns a refusal event, never a silent execution.

### Generate typed capability declarations

To inspect a declared interface before putting it in a guest, run this example
from `pkgs/id` in the pinned development environment. In this repository,
dispatch the build and compiler checks through Fleet. The declaration file
below is a standalone v1 requirements document, not an `app.toml`.

```sh
# roc-cap-declarations-recipe
work=$(mktemp -d)
cat > "$work/clock-and-random.toml" <<'EOF'
schema_version = 1
required = { op = "all_of", items = [{ cap = "time.now" }, { cap = "random.u64" }] }
EOF
cargo run --locked --quiet -p id-caps --example roc_cap_decls -- \
  --pair unscoped_impure "$work/clock-and-random.toml" > "$work/capability-declarations.txt"

cat > "$work/http-request.toml" <<'EOF'
schema_version = 1
required = { cap = "http.fetch" }
EOF
cargo run --locked --quiet -p id-caps --example roc_cap_decls -- \
  --requests unscoped_impure "$work/http-request.toml" > "$work/http-request-declaration.txt"
if cargo run --locked --quiet -p id-caps --example roc_cap_decls -- \
  --pair unscoped_impure "$work/http-request.toml" > "$work/unsupported-pair.txt"; then
  printf 'Unexpected typed result for this provider.\n' >&2
  exit 1
fi
test ! -s "$work/unsupported-pair.txt"

test "$(roc version)" = "Roc compiler version $(cat nix/roc-version)"
mkdir "$work/roc-fixtures"
ID_ROC_PINNED="$(command -v roc)" ID_ROC_FIXTURE_DIR="$work/roc-fixtures" \
  cargo test --locked -p id-caps --test roc_capreq_compiler -- --ignored
printf 'Generated declarations: %s\n' "$work"
```

The paired output has a closed `CapReq` and `CapResult`, including `Refused`.
This example knows the time and random scalar success shapes. HTTP can produce a
request declaration, but not a typed result here. The paired command refuses
rather than printing half a declaration. The compiler suite checks that a
consumer cannot omit the refusal branch. These declarations describe types;
generating them neither decodes a live response nor grants clock, random or
network access.

## Verify offline: the dev loop

Four commands check a guest without a network, a running serve or a second participant. All four require `sandbox-exec`. In a `world-state`-only build they remain visible and return an execution-unavailable error; they do not disappear from the help tree. See [Building and testing](building.md) for the feature definitions.

| Command                                                       | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id world dev <DIR>`                                          | Runs the fully offline scratch-world loop over a directory: compile, instantiate, feed inputs and fixtures, and print one JSON report. Its flags include `--platform <DIR>`, `--roc <BIN>`, `--seed <N>` (default `1`), repeatable `--input <TEXT>` and `--fixture <FILE>`, `--fuzz <FILE>` with `--fuzz-seed <N>` (default `42`) and `--fuzz-cases <N>` (default `32`), and a `--watch` mode bounded by `--watch-max-cycles <N>` (default `1000`) and `--watch-debounce-ms <N>` (default `150`). |
| `id world doctor`                                             | Checks the authoring environment — the Roc compiler, the platform, a journal, a capability ceiling and an execution profile — and exits non-zero only when a check fails; warnings do not fail it. `--json` prints the report as JSON.                                                                                                                                                                                                                                                            |
| `id world replay --module <FILE> --fixture <FILE> --seed <N>` | Replays a recorded fixture against a compiled module. All three flags are required. The verdict line prints first; a record mismatch exits non-zero. `--allow-partial` accepts a partial fixture.                                                                                                                                                                                                                                                                                                 |
| `id world verify --module <FILE> --fixture <FILE> --seed <N>` | The double-replay determinism check over the same three required flags: the module is replayed twice and the first divergence exits non-zero.                                                                                                                                                                                                                                                                                                                                                     |

`id world measure --module <FILE>` also runs offline, under the same `sandbox-exec` capability: it measures a compiled module's fuel use and prints one JSON object.

A guest is verified when all of the following hold:

1. `just roc-test` passes — the recipe runs `scripts/roc-test.sh`: the Roc library `expect` tests for `RocJson`, `Screen`, `Key` and `Term`, the key-parity and term-parity corpora, the `roc-cap-demo` positive and negative builds, and (with cargo present) the `roc-import-policy` matrix, all with the pinned Roc compiler. An app split into `core/` plus shims also passes `roc test core/main.roc`.
2. `id world dev` over the app directory reports no failure, including its fuzz cases.
3. A recorded session fixture replays clean under `id world replay`, and `id world verify` finds no divergence between its two replays.
4. The checked-in `.wasm` build in the app directory is the build of the current source. The host conformance suites load that file; a stale `.wasm` tests the previous version of the app.
5. `id world contract` passes for the shell surface the app presents. Run without a check file, it prints the shell contract; with `--check <FILE>` it fails on any violation.

### The nightly cross-target checks

An app in `apps/` ships the same Roc program to the browser (`web/`), to a shared world (`program/`) and to a terminal (`stdio/`). The packaging parity gate (`scripts/roc_app_packaging_parity.py`) requires a `build.sh` beside every entry point the app declares, and the nightly `id roc game` workflow builds every target and holds each to a contract, in four shards each:

| Check            | Script                                                                    | What it requires                                                                                                                                                                                                                           |
| ---------------- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| World checkpoint | `examples/roc-world/test/world-contract.mjs`                              | A snapshot restored into a fresh instance gives back the same snapshot and records, from the opening state and after each input, so the host can trim the world's journal.                                                                 |
| Web/world parity | `examples/roc-world/test/web-world-parity.mjs`                            | The browser module and the world program, given the same inputs from two seats, show the same view, layout at a phone and a desktop viewport, records, wants and snapshot after every step. An empty wants and no wants count as the same. |
| Terminal         | `examples/roc-stdio/test/stdio-contract.py`                               | The terminal binary draws a first screen, takes help, an empty line and junk bytes, leaves on `quit` and at end of input with status 0, writes no escape byte, and draws the same output on a second identical session.                    |
| Web              | `examples/roc-web-wasm/test/web-contract.mjs`, `scripts/roc-web-tests.sh` | Two instances on one seed agree, records and wants are JSON, and a restored snapshot is faithful; then the app's own `test-web.mjs`, where it has one, runs against the built module.                                                      |

The contract scripts take app ids to check only those (`node examples/roc-world/test/web-world-parity.mjs my-app`), after the targets are built with the app's own `build.sh` files. A target the pinned compiler cannot build yet is named in the packaging gate's `UNBUILT` list with its issue, and comes off the list with its `build.sh`.

With toy data, a minimal session looks like this: scaffold with `id world new toy-counter`, write a guest whose `records` returns `{"count":0}` at seed `1`, run `id world dev toy-counter --input inc`, and confirm the report shows the count the toy guest's own rules predict. The example names and inputs here are invented; no real world, token or capability is involved.

## Install, host and the gallery admission path

A compiled guest reaches users by two routes:

- **Direct install on a host.** An operator hosts a world with `id serve --world` and installs the module with `id world install`, or pre-loads it at startup with `serve --world-module <FILE>`. A source-only host (started with `--world-source-only`) accepts Roc source installs only. The operator commands are in [serve and publications](../reference/cli-serve.md) and [World commands: administering and verifying](../reference/cli-worlds-admin.md).
- **The program gallery.** A gallery is a directory an operator serves with `serve --gallery-dir <DIR>` (environment fallback `ID_GALLERY_DIR`). Programs enter it as signed single-file program bundles — the bundle format is owned by `id_worlds::program_bundle`, with export and verification fully offline — and `serve` verifies every bundle file in the gallery directory at startup; a bundle that does not verify is not served. Admission decisions after that are operator actions, recorded on the gallery's public transparency list and performed with the `id gallery` command family (parent flag `--dir <DIR>`, required): `approve`, `pending`, `transparency`, `remove`, `refuse`, `reinstate`, `posture`, `response-hours`, `tag`, `tombstone`, `tombstones` and `sync-tombstones`, each specified in [Gallery, match-audit and walk](../reference/cli-gallery-walk.md). The host-side admission and operator logic lives in `id_worlds::program_gallery`, `id_worlds::program_gallery_admission` and `id_worlds::program_gallery_operator`; the web surface the gallery is read through is in [The web UI: pages and HTTP API](../reference/web-ui.md).

A Roc library that a guest imports goes through a second gate, separate from gallery admission: the library import gate in `id-caps` (`library_manifest`, `library_resolution`, `library_gate`, `library_attach`). A library declares the capabilities it needs in its manifest; resolution and the gate refuse an import whose declared capabilities exceed what the importing world may use. The worked example is `examples/roc-cap-demo/`, whose two negative fixtures must fail compilation, and the fixture matrix in `examples/roc-import-policy/` is executed by the `id-caps` test named in the previous section. A new library-dependent app adds its case to that matrix in the same change.

## The book, in the same change

A new example app is recorded where the book lists the apps: this chapter's table, and [Guest apps and shells as consumers](../library/guests-and-shells.md) where the app consumes a library surface. A change to the platform's exposed modules, the ABI exports or the capability protocol updates this chapter and [Worlds and the Roc guest runtime](../concepts/worlds.md) in the same change. The full contract is [Keeping this book current](keeping-this-book-current.md).

## Canonical living specifications and CI

- **Plaza Host ABI v1 (`roc-world`):** [`examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) defines `16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`), and `8` `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), implemented in [`examples/roc-world/host/src/host.zig`](../../examples/roc-world/host/src/host.zig) and [`crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`) & native stdio (`roc-stdio`):** [`examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines `14` `web_*` exports (`12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) plus linear `memory`, `web_abi_version() -> 1`, and the same `8` `roc_*` guest callbacks ([`examples/roc-web-wasm/host/src/host.zig`](../../examples/roc-web-wasm/host/src/host.zig)). The native `x64musl` and `arm64musl` stdio platform [`examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) binds `3` pure callbacks (`roc_init`, `roc_update`, `roc_view`), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) specify guest capability `wants` declarations, ceilings, and provider side-contracts.
- **Scheduled CI & patch-series exchange:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks scheduled workflows including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`); patch bundles follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
