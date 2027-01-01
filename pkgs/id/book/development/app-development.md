# App development: start with a portable guest

Source: `pkgs/id/examples/roc-text-counter/`, `pkgs/id/examples/roc-gemini/demo.roc`, `pkgs/id/examples/tutorials/notes-wall/` (the runnable tutorial app and its verifier), `pkgs/id/apps/qotd/` (the packaged app it mirrors), `pkgs/id/crates/id-cli/src/app_manifest.rs`, `pkgs/id/crates/id-caps/src/{app_level,cap_class}.rs` and the Track D record `doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md` §2.3 — provenance only; this chapter is complete without following it. Part of the #18437 research follow-through (Phase 3).

Start with a guest that owns its state, describes its view, and does not assume which surface presents it. The host runs the guest; a shell presents the result and sends participant input. [Add a Roc guest app](add-a-guest.md) explains the ABI and build steps. [Platform development](platform-development.md) explains the other side: what an execution environment offers and how to check it before joining.

## Build an editable app with the Roc kit

From `pkgs/id`, use `python3 scripts/roc-kit.py` to find reusable modules and
generate a working guest. Discovery and generation use the Python standard
library. Build on a Linux x86-64 Fleet runner with the Roc version in
`nix/roc-version` and Zig on the path.

```sh
python3 scripts/roc-kit.py list runtime.History.undo
python3 scripts/roc-kit.py new examples/field-notes
python3 scripts/roc-kit.py build examples/field-notes
```

Open `examples/field-notes/dist/field-notes.html` in a browser with
WebAssembly enabled. Save two lines in succession, undo the second edit
and reload. With browser storage available the first line returns. History
is session-local. Export the current draft before moving to a different
device. Import checks the app ID and restores the snapshot into a separate
instance before replacing the current draft. The JSON file is unencrypted.

Edit `core/App.roc` inside the generated project. It owns validation,
history and the snapshot format. The guest supplies the field label,
value and byte limit through `Panel.editable_records`. Use `Commands.read`
to handle pasted text, help and reset in the same update loop. Send
`set Pick up bread` on the terminal or type just `Pick up bread` in the
browser's Draft field.

| Goal                                            | Command from `pkgs/id`                                                   |
| ----------------------------------------------- | ------------------------------------------------------------------------ |
| Start a seeded game on the save and record kits | `python3 scripts/roc-kit.py new examples/trail-hunt --template game`     |
| Start a calculator on the workspace kit         | `python3 scripts/roc-kit.py new examples/tally --template tool`          |
| Start a board puzzle played by click or typing  | `python3 scripts/roc-kit.py new examples/glow-grid --template board`     |
| Start a seated card game with hidden hands      | `python3 scripts/roc-kit.py new examples/rook-night --template table`    |
| Rebuild the HTML after edits                    | `python3 scripts/roc-kit.py build examples/field-notes --replace`        |
| Build the Linux terminal executable             | `python3 scripts/roc-kit.py build examples/field-notes --target stdio`   |
| Build the ID world module                       | `python3 scripts/roc-kit.py build examples/field-notes --target program` |
| Search beyond the seven portable packages       | `python3 scripts/roc-kit.py list --all --json Qr.to_svg`                 |
| Find a shared `lib` helper such as `RocJson`    | `python3 scripts/roc-kit.py list lib.RocJson.get_strings_or`             |
| Limit discovery to one named package            | `python3 scripts/roc-kit.py list --all --package id-sim-sdk DenseGrid`   |
| Export a package and its local dependencies     | `python3 scripts/roc-kit.py bundle portable --package id-app-kit`        |

Each normal kit build also writes `<artifact>.provenance.json` beside the
output. This records the pinned Roc version, SHA-256 of the selected compiler
entrypoint, core and adapter entry files, raw guest, and final artifact. The
receipt participates in the same publication lock and rollback as its artifact.
A wrapper digest identifies the wrapper, not all executable dependencies, and
entry-file hashes do not prove the transitive source closure or reproducibility.
Existing output or receipt files require `--replace`; dry-run writes neither.

Run `python3 scripts/roc-kit.py check-build examples/field-notes examples/field-notes/dist/field-notes.html --target web`
in the pinned toolchain to compare the local receipt with the artifact, source
entrypoints and current compiler before using it. A mismatch or missing receipt
fails without executing the artifact. For wrapped HTML/ZIP the final bytes
are checked; the raw guest digest remains recorded evidence, not a second
independent check of the embedded guest. This is not a signed attestation.



To rebuild all three adapters after editing the core, run
`python3 scripts/roc-kit.py build examples/field-notes --target all --replace`.
The kit tests the core once and stages the HTML, Linux executable and world
Wasm before publishing any of them. A failed build leaves the last successful
outputs intact. Only those three files are replaced. Build the multiplayer
room separately when needed.

Use `--output DIR` with `--target all` to choose an existing directory, or
`--output FILE` with a single target. The default target is `web`. By
default, `new` creates all three adapters. Use `new DEST --target core` for just
the model or name one adapter to limit the scaffold. Generated manifests
use relative paths to this tree. The
[package guide](https://github.com/developing-today/code/blob/main/pkgs/id/packages/README.md)
shows how to consume an exported bundle on another platform. Modules
marked `source only` in the catalog stay in the repository.

The generated HTML runs offline on its own. When adding a connected host,
use the [browser read and presence APIs](../../../id-explorer/LIVE-READS.md)
for polling, cancellation and ordered presence updates within one JavaScript
realm. Keep portable replication decisions in
[id-sync](../../packages/id-sync/README.md) so the same logic can run on
other hosts.

## Reuse the core, then add a host service

Start with one command the offline guest can finish. Search for the rule or
data structure before adding it to your app. For example, ask for an exact
member of the runtime kit or a pure simulation helper:

```sh
python3 scripts/roc-kit.py list --json --matched-signatures runtime.History.undo
python3 scripts/roc-kit.py list --all --json --matched-signatures id-sim-sdk.MotionBatch.replay
```

The first lookup is from the bundled kit. The second is source discovery:
do not assume it ships in a generated project. Open the package's public
consumer fixture and test the same import on the pinned Fleet toolchain.
A catalogue hit tells you what you can look up, not what a host can run.

Use the package inventory when you know the library rather than the
function name. From `pkgs/id`:

```sh
python3 scripts/roc-kit.py packages --package id-sim-sdk --json
python3 scripts/roc-kit.py packages --without-consumers --json
python3 scripts/roc-kit.py packages --consumer-manifest packages/id-qr/tests/package.roc --json
python3 scripts/roc_package_import_policy.py --require-zero-dependency id-sim-sdk --json
```

The first command reports the manifest, exported modules, source import
classification, and observed consumer manifests. The second shows gaps
in recognized consumer coverage. The third searches in reverse: it lists
packages that the specified consumer manifest imports. Use a path relative
to `pkgs/id` for the consumer manifest, but an exact package name such as
`id-sim-sdk` for `--require-zero-dependency`, not a directory path.

The standalone audit and package inventory both enforce the required
pure SDK classification. That check is source evidence, not a successful
compile or proof of host support. Keep the consumer fixture and its pinned
Fleet test receipt as separate evidence.

Keep the game or app rules in the pure core. For a score table, let the core
produce a final score from recorded inputs. Put submission, identity, retry,
and the service's acceptance result in the host wrapper. Treat chat the same
way: it can run next to the game without making network access a requirement
for offline play. An unavailable provider should not erase the finished run
or prevent a local replay. Use a local baseline and a separate host test for
permission refusal and retry before calling the connected feature ready.

## Run a live app

Use the Driftline template for a simulation that keeps moving between
inputs. Build all three hosts from `pkgs/id` on the same Fleet runner.

```sh
python3 scripts/roc-kit.py new examples/fast-lane --template live
python3 scripts/roc-kit.py build examples/fast-lane --target all
printf 'frame 2 32 5\nframe 0 32 1\n' | examples/fast-lane/dist/fast-lane
```

**Browser.** Open `examples/fast-lane/dist/fast-lane.html` for offline solo
play. Steer with arrows, WASD, a gamepad or a drag. Dash with Space, the
controller's A button or **Dash**. Hosted Driftline also offers a second
seat. The inviting browser runs the simulation for paired tabs and Iroh
peers. A Cloudflare Durable Object runs it for a cloud room. Both pilots
send controls and share one score. Generating a project leaves that
hosting setup unchanged.

**Terminal.** The line adapter steps on demand. The first `frame` above
steers pilot one right for five ticks, then the second releases the
controls for one tick. Each command takes two masks and a step count
from 1 to 5. Driftline reserves 32 for an absent seat. Use `restart`
to repeat a run.

**Native world.** With `ID_WORLD_ADMIN_TOKEN` set and an `id` build that
includes `sandbox-exec`, allow the guest's requested 40 ms interval and
grant its clock capability.

```sh
id serve --world --world-module examples/fast-lane/dist/fast-lane.wasm \
  --world-min-tick-ms 40 --world-cap time.tick
```

Send `hold MASK` as participant input, refreshing it every 100 ms. Add
left (1), right (2), up (4), down (8) and dash (16). For example,
`hold 18` steers right and dashes. Send `hold 0` to coast or `leave` to
release the seat. Silence parks a pilot after ten ticks. Once a run ends
and both seats clear, send `again`. The [server timer setting](../reference/cli-serve.md#run-a-live-world)
defaults to 1000 ms and applies across the process.

Keep game rules in `core/App.roc`. For a custom host, the
[id-live guide](../../packages/id-live/README.md) covers fixed steps,
input edges, sequence numbers and interpolation between snapshots.

### Package a multiplayer room

The `room` target needs Node 22, the sibling `pkgs/id-explorer` checkout
with its npm dependencies installed, and network access for the pinned,
digest-checked Iroh browser package. The default `web` build stays offline
and does not need these dependencies. From `pkgs/id`, after creating
`fast-lane` above, build a separate service for that game.

```sh
python3 scripts/roc-kit.py build examples/fast-lane --target room
unzip examples/fast-lane/dist/fast-lane-room.zip -d /tmp/fast-lane
../id-explorer/node_modules/.bin/wrangler dev --local --config /tmp/fast-lane/wrangler.jsonc
```

Open the local address, choose **Cloud room** and join the copied link in
another browser profile. [The ZIP guide](../../examples/roc-kit-live/room/README.md)
also covers pairing, the offline copy and the scope of each invitation.
The compiled guest's `app_id` names the service and scopes rooms. Use a
unique lower-kebab-case ID up to 55 characters. Building never deploys it.

## Package the baseline without requesting a provider

A packaged app's manifest declares identity and at least one interface. Start
with a portable view and input path. If that first flow has no external
provider, omit `[capabilities]` or write `request = []` in it. The parser
accepts both forms without adding requests. An interface declaration describes
how the app can be opened; it is not authority to read files, make network
requests, or use hardware. If a later feature needs a provider, declare the
request and handle refusal separately. A manifest request is not a grant. After changing any packaged app manifest, regenerate and commit the generated roster with `python3 -I pkgs/id/scripts/app_roster.py --write`; check it with `python3 -I pkgs/id/scripts/app_roster.py --check`. Main CI catches a missing roster update after merge, while PR checks are advisory.
For the implemented guest-to-host `wants` JSON schema, duplicate-key rejection, `MAX_LOC_WATCHES`, and refusal event shape, see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (web layout capability routes emit `"error": "cap_denied"` alongside `"cap_denied": true` on denials).

### Top-level `app.toml` sections accepted by `AppManifest`

`pkgs/id/crates/id-cli/src/app_manifest.rs` enforces `#[serde(deny_unknown_fields)]` on every manifest struct, so unknown or misspelled keys fail `parse_app_manifest` immediately. The table below lists every top-level section currently parsed by `AppManifest` (with adoption counts across the 387 checked-in `pkgs/id/apps/*/app.toml` manifests as of `34851b0b`):

| Section             | Key fields                                                                                                                                                                                             | Purpose & current packaged adoption                                                                                                                                                                                 |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]` (required)  | `id`, `name`, `version`, optional `description`, `purity`, `default_composition_mode`, `primary_genre`, `genres`, `topics`, `tags`                                                                     | Identity (`id` must be kebab-case and match the folder name) and optional taxonomy slugs (`topics`, `tags`, #32230). Required in all 387 apps (all 387 currently declare genre fields).                             |
| `[program]`         | `kind`, and exactly one of `source` or `module_hash`                                                                                                                                                   | Guest program binding (`source` relative path or 1–64 hex `module_hash`).                                                                                                                                           |
| `[interfaces]`      | `[interfaces.cli]` (`commands`), `[interfaces.web]` (`mode`, `route`, optional `socket`, `context_menu`, `assets`, `pages`), `[interfaces.input]` (`native`, `web`, `tui`, `android` event allowlists) | Surface entry points; at least one of `cli`/`web` is required unless the app declares only `roc-world` with no web bundle. `[interfaces.input]` currently has 0 packaged adopters.                                  |
| `[capabilities]`    | `request`, optional `expr` (alias `requirements`)                                                                                                                                                      | Capability requests and bounded requirement expressions (`IDEA-0446` / `IDEA-0536`). Currently 0 packaged apps declare `[capabilities]`.                                                                            |
| `[resources]`       | `files` (folder-confined relative paths; empty `[]` legal)                                                                                                                                             | Packaged static files for the app folder (used in 2 apps: `atlas-notes`, `meeting-planner`).                                                                                                                        |
| `[platforms]`       | `supported`, `default_surface`, `line_mode`, `wasm_bundle`, `purity`, `permissions`, plus `[platforms.transport]`                                                                                      | Multi-platform target declarations and advisory transport suitability (`#21549`; `[platforms.transport]` used in 1 app: `orbit`).                                                                                   |
| `[accessibility]`   | `input_modalities`, `timing_pressure`, `colour_dependence`, `text_alternatives`                                                                                                                        | Participant accessibility disclosure (`#18854` / `IDEA-0511`, audited by `pkgs/id/accessibility/gate.py`; used in 6 apps: `canopy-courier`, `chip8`, `copper-current`, `echo-bats`, `loom-loop`, `sundial-sprint`). |
| `[curator]`         | `namespace`, `kinds`, `quota`                                                                                                                                                                          | Curator creation-grant request validated by `id_platform_gemini::curator` (`#18845` / `IDEA-0487`; used in 1 app: `gemini-viewer`).                                                                                 |
| `[bridge]`          | `namespace`, `kinds`, `quota`, `channels`, `capture_ttl_seconds`                                                                                                                                       | Bridge channel source set and creation-grant request validated by `id_bridge_irc::bridge` (`#18845`; used in 1 app: `irc`).                                                                                         |
| `[specializations]` | `SpecializationManifest` (`schema_version`, `portable_core`, `default_equivalence`, `entries`)                                                                                                         | Platform specialization declarations (`IDEA-0447` / `IDEA-0533`; 0 packaged apps yet, tutorial keeps sidecar `specializations.toml`).                                                                               |
| `[purity]`          | `level` (`PurityLevel`), optional `composition_mode`, `max_envelope_level`                                                                                                                             | Structured Track G purity declaration (`IDEA-0451` / `IDEA-0536`; 0 packaged apps yet).                                                                                                                             |
| `[performance]`     | `max_blob_bytes`, `max_entity_count`, `max_audio_sources`, `complexity_tier` (`low` / `medium` / `high`)                                                                                               | Optional app-wide static performance budget ceilings (schema only; 0 packaged apps yet).                                                                                                                            |
| `[assets]`          | `default_pack` (BLAKE3), `slots` (`AssetSlot` list), optional `fallbacks`                                                                                                                              | Asset slot contract declarations (`#21983`; declarations only, 0 packaged apps yet).                                                                                                                                |

## Write down what a replay needs

The level is a set of input classes, not a ladder. Add a class when a rerun needs that input, and record outward effects separately. In a world manifest that supports this declaration, the optional `[level]` table records `classes` and `outward`. A declaration is not a capability grant or proof of reproducibility. The bundle install gate compares it against the used-capability scan and refuses declarations that omit a required class or outward effects, or whose derivation cannot be certified. See [Capabilities, ceilings and providers](../concepts/capabilities.md) and #18744.

| Input class         | What to account for                                                                                                                             |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| `declared`          | Content-addressed inputs declared before the run; the capability scan does not infer this class.                                                |
| `journal`           | Ordered participant input and the recorded host events consumed by the guest.                                                                   |
| `graph_snapshot`    | A pinned graph snapshot, not current state; the existing classifier defines this class but does not yet derive it from a registered capability. |
| `external_captures` | Recorded answers from outside the world, with their capture constraints.                                                                        |
| `phase_records`     | Records from earlier phases needed to repeat a later phase.                                                                                     |

An empty derived capability level does not mean there is nothing to record for an interactive replay: the counter has no capability requests, but replaying a session still needs the ordered participant inputs.

Do not reissue a provider request just to replay a historical result. Supply the recorded event through the same update path. Also distinguish a deterministic model from a single-user model: two participants can send the same input against shared state, so a replay must preserve event order and participant identity where the guest uses it.

### Resume a bounded arcade tape

Pong and Brick Breaker provide pure checkpoint continuations:
`PongText.resume_bounded` and `BreakerText.resume_bounded`. Give the helper a
trusted game state, the next text inputs in order, and a caller-selected work
limit. Both adapters also cap a tape at 512 inputs. The next rejected input
is numbered on the existing game clock, not from the start of this chunk.

Keep the last accepted checkpoint until the chunk succeeds. If the helper
refuses the chunk or its sequence cannot advance, report that result before
saving a replacement. A locally replayed finish does not count as a public
leaderboard submission; the host handles identities and acceptance separately.

From `pkgs/id`, dispatch the two existing public consumer suites to Fleet on
your pushed commit. They cover continuing a checkpoint and refusal without
running a browser or posting a score:

```sh
roc test packages/id-pong/tests/package.roc
roc test packages/id-brick-breaker/tests/package.roc
```

### Save, deal and report a seeded game with the shared kits

A one-seat seeded game, such as the Midway puzzles, needs four things that
other games have already built. Reuse them instead of writing them again.
`apps/window-tax/game/Game.roc` uses all of them.

| Need                                              | Reach for                                                                                                                | Package alias in `game/main.roc`                        |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------- |
| Deal from a seed so every index is equally likely | `Rng.park_miller_draw(state, count)`                                                                                     | `rng: "../../../packages/id-rng/package.roc"`           |
| Save as a seed, a level and the accepted keys     | `Tape.write(tag, seed, level, keys)`                                                                                     | `kit: "../../../packages/id-midway-kit/package.roc"`    |
| Restore a save by replaying it, refusing any edit | `Tape.replay(text, tag, limits, start, step, snapshot)`, or `Tape.write_seed` and `replay_seed` for a save with no level | `kit`                                                   |
| Report the result a Midway playthrough reads      | `Record.completion({ app_id, title, phase, level, difficulty, score, fields })`                                          | `kit`                                                   |
| Save every command instead of every key           | `CommandLog.write(tag, seed, log)`, `CommandLog.restore(text, tag, max_count, start, step, snapshot)`                    | `kit`                                                   |
| Save a puzzle's history with a hash               | `HistorySave.write(seed, history, hash)`, `HistorySave.restore(text, start, step, history_of, hash_of)`                  | `kit`                                                   |
| Name the level, and stop a run at the tape budget | `Record.level_name(difficulty)`, `Tape.capped(model, max_path)`                                                          | `kit`                                                   |
| Write the whole `stdio/main.roc`                  | `program = Inspect.stdio(Game.program)`                                                                                  | `midway: "../../../packages/id-midway-kit/package.roc"` |
| Read a saved JSON value with a fallback           | `RocJson.get_string_or`, `get_bool_or`, `get_u64_or`, `get_array_or`, `encode_or`                                        | `lib`                                                   |
| Turn bytes into text, or trim ASCII space         | `RocText.text_of`, `RocText.trim`                                                                                        | `lib`                                                   |

`Tape.replay` returns the restored state only when its replay saves back to
exactly the same text. A tape with a key the game would ignore, a foreign
tag, or a seed or level out of range is refused, so end the call with
`?? init(0)`. A live game that tapes a manual tick as a dot passes a step
that turns `.` into `tick`, as `apps/maze-race/game/Game.roc` does.

From `pkgs/id`, dispatch the kits' consumer suites and your game's tests to a
remote runner, never a laptop:

```sh
roc test packages/id-midway-kit/tests/package.roc
roc test packages/id-rng/tests/package.roc
roc test apps/window-tax/game/main.roc
```

### Build a utility app on the workspace kit

A calculator-style utility app keeps a workspace: the active input, recent
history, saved presets and two pinned slots to compare.
`packages/id-utility-kit` already holds the state and its text commands, so
an app writes only its own calculation. Pick the command module that matches
how the app answers:

| How the app answers      | Module              | Entry point                                                                |
| ------------------------ | ------------------- | -------------------------------------------------------------------------- |
| Rows in `extra_lines`    | `WorkspaceCommands` | `export`, `history`, `preset`, `presets`, `pin`, `compare`, `undo`, `redo` |
| One line in `message`    | `WorkspaceLine`     | `apply(model, words, app_id, hooks)`                                       |
| Switching a view `mode`  | `WorkspaceModes`    | `apply(model, words, hooks)`, or `preset` and `pin` alone                  |
| A `workspace_view` field | `WorkspaceView`     | `apply(model, words, hooks)`                                               |

Each takes the app's own model and needs only the fields it touches, such as
`workspace`, `ok` and `message`. The app passes its own steps as functions,
such as `restore(model, workspace, message)`, which re-runs the calculation
for a restored input. `Workspace.encode_lines` and `decode_lines` save the
workspace one record per line, and `Workspace.format_slot` prints a pinned
slot. A developer tool that proposes graph records uses
`Graph.workspace_proposal`, and writes its backup manifest with
`Backup.manifest_json` from `packages/id-graph`. The book's
[Shared Roc helpers](../reference/roc-shared-helpers.md) page lists every
shared call with its package alias.

## First exercise: a plain-text counter

Use the existing `pkgs/id/examples/roc-text-counter/main.roc` example and the checked-in `pkgs/id/examples/roc-text-counter/text-counter.wasm`; do not fork it by shell. The guest starts at zero, matches only the input `inc`, publishes a structured count, and returns `count=N` from both `view` and `layout`. `wants` returns an empty object. As a deliberately small first exercise, it has no ambient filesystem or network dependency and uses neither a structured screen nor viewport-specific layout.

1. Follow [Join a world and run a guest app](../tutorials/join-a-world.md) for the host and join flow; select the plain-text counter artifact instead of changing its source.
2. Join the same world from two supported interactive shells, such as terminal and browser. Check that both can read the count. From the terminal, send `/input 696e63` (`inc` as UTF-8 hex); plain text at this prompt is chat, not guest input. Send it once and check that the displayed count and published record increase exactly once without restarting the world.
3. From the terminal, send `/input 6e6f6f70` (`noop` as UTF-8 hex). That sends an input event the guest does not recognize, so the count should not change. If the other shell exposes guest input, repeat the check through that control; compare the record, not screenshots or transport frames.
4. Where HTTP or Gemini is available, check the text projection separately using the configured adapter. A readable projection is not evidence that the adapter can send gameplay input; do not report an active input path unless it was exercised. This walkthrough does not establish four-surface conformance.

For replay evidence, preserve the same initial seed and ordered input fixture. The guest records and visible count are the comparison points; one rendering may add a frame or decoration without changing either. See [World commands: administering and verifying](../reference/cli-worlds-admin.md) for the offline replay and verification commands.

## What the automated witnesses cover

These tests pin specific behaviors of the starter. A passing test is evidence for its stated boundary, not certification of every surface.

| Boundary                 | Automated witness                                                                                                                                                                                                                                                                                                                                                      | Limit                                                                                                                                                   |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Guest runtime            | [`shipped_text_counter_keeps_view_and_records_in_sync_after_restore`](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-worlds/tests/starter_text_counter.rs) checks input, an ignored near-match, and matching view and records after restore.                                                                                                     | No transport or renderer.                                                                                                                               |
| Browser WebSocket server | [`browser_websocket_can_upload_and_run_a_text_only_roc_module`](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-web/src/world_ws.rs) uploads the artifact, joins, and observes the plain view move from zero to one.                                                                                                                              | WebSocket protocol, not DOM or browser rendering.                                                                                                       |
| Signed Firefox browser   | [`plain-counter.spec.ts`](https://github.com/developing-today/code/blob/main/pkgs/id/e2e/signed-world-text/plain-counter.spec.ts) follows release verification and consent, then compares plain DOM and records after actual `inc` and an ignored near-match. Select the isolated fixture with `ID_SIGNED_WORLD_E2E_PROGRAM=text-counter` in `signed-world.config.ts`. | The existing nightly Nix check runs it in its own signed loopback process, separate from screen specs. No live deployment, TUI, Gemini, or VM coverage. |
| Native TUI pane          | [`concurrent_live_multi_pane_wasm_renders_screen_text_and_plain_simultaneously`](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-tui-shell/tests/world_mux.rs) shows the plain starter alongside a structured guest in a test terminal buffer.                                                                                                    | In-process pane presentation, not an interactive remote terminal.                                                                                       |
| Held HTTP carrier        | [`shipped_text_counter_accepts_input_on_held_http_session`](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-web/tests/starter_http_counter.rs) observes zero and one over one SSE stream after separate join and input requests, then verifies leave.                                                                                             | In-process HTTP router, not a TLS deployment.                                                                                                           |

No entry above establishes Gemini behavior or the complete four-surface exercise. Keep a separate observation for the adapter you use, and identify whether it merely renders a view or accepts guest input. See the [starter catalogue](../research/research-apps.md#first-witnesses-the-repository-already-ships) for the structured screen and bounded-grid recipes.

## Gemini guest contract witness

The standalone [`roc-gemini` demo](../../examples/roc-gemini/demo.roc) is a small interactive guest using the same eight-function program contract as [`roc-world`](../../examples/roc-world/platform.roc): `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, and `restore`. Its view contains a semantic page and an `inc` action; the guest's built-in expectations check that `inc` advances the count and that the view is semantic. The source-driven docs test compares both platform contracts and the demo's program record, then checks those two behaviors. The standalone platform serves semantic output as Gemtext and exposes Gemini input prompts, as documented by the [`roc-gemini` example](../../examples/roc-gemini/README.md).

Run the guest's behavior checks with:

```sh
roc test pkgs/id/examples/roc-gemini/demo.roc
```

This is a Gemini guest contract witness; it does not establish the unchanged four-surface counter walkthrough, a live TLS request, or complete four-surface conformance. Those checks remain part of the App Development demo.

## Add a specialization without breaking the baseline

Keep the counter's core flow independent of specialised storage. Treat an optional dedicated per-app folder as a new, separately declared requirement of the extension, never an ambient host path. Run the [platform pre-flight](platform-development.md) against the new offer and keep a refusal or a portable path visible when the provider is absent. This chapter does not implement folder writing or claim that any given adapter offers it.

## Worked multi-surface tutorial: `notes-wall`

To write one app once and run it across five surfaces — a terminal binary, the browser Wasm module, HTTP, Gemini and telnet — with one declared platform specialization, walk through `notes-wall` under `pkgs/id/examples/tutorials/notes-wall/`. Every step is executed by a checked-in verifier, so the commands below are the ones that were actually run.

### What you build

`notes-wall` pins up to eight short notes. It understands three line commands: `add <text>`, `clear` and `export`. It is deliberately small, but it uses every part a real app needs: a model, a pure `update`, a portable `Ui` view, an escape-free terminal view, `records`, `snapshot` and `restore`.

```text
pkgs/id/examples/tutorials/notes-wall/
  app.toml                   manifest the shipped parser accepts
  specializations.toml       sidecar specialization declaration (designed format)
  core/main.roc              Roc package: depends on examples/roc-world/package.roc
  core/App.roc               the app: model, update, views, records, snapshot/restore, expects
  program/main.roc build.sh  shim -> roc-world Plaza Wasm (id serve: HTTP, Gemini, Gopher, telnet, SSH)
  web/main.roc     build.sh  shim -> roc-web-wasm standalone browser module
  stdio/main.roc   build.sh  shim -> roc-stdio native x64musl line-mode binary
  verify.sh                  roc test + three builds + validate + run everywhere
  verify_specializations.py  sidecar validator and simulated pre-flight cards
  verify.mjs                 drives the built artifacts on every surface
```

The app lives under `examples/tutorials/`, not `apps/`, on purpose: `apps/` is the default directory `id serve` loads, and host tests and the multi-platform E2E harness count its entries. The verifier serves the tutorial from a scratch `--apps-dir` instead.

### Step 1: write the app once, as a pure package

`core/main.roc` is a Roc `package`, not an app. It depends only on the shared module package `examples/roc-world/package.roc`, which exposes 14 modules — `Screen`, `Key`, `RocJson`, `RocGrid`, `RocCap`, `RocText`, `RocList`, `RocNum`, `RocApart`, `Term`, `Ui`, `Line`, `Viewer`, and `Pointer` — with no platform attached. `core/App.roc` defines the model and exports two records of functions:

- `App.program`, the eight entry points every Plaza-style platform requires (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`; the table is in [Add a Roc guest app](add-a-guest.md)).
- `App.stdio_program`, the three entry points `roc-stdio` requires: `init`, a two-argument `update` (no participant id on a single-user terminal), and an escape-free text `view`.

The rules that keep it portable:

1. **One `update` for every platform.** All input arrives as text. `Line.parse_line` splits a command word from its arguments, so `add buy milk` means the same thing typed into a terminal, posted from an HTML form, or sent through the browser module.
2. **Render a document, not pixels.** `view` returns `Ui.render_json(Ui.doc(...))`, a `semantic/1` document built from headings, text, lists and named actions. Each shell lowers it to its own medium. The app never emits HTML, ANSI escapes or gemtext itself.
3. **Sanitize what users type.** Notes pass through `Line.format_line`, which strips ESC sequences and control characters before they reach any view. One expect proves that an ESC-laden note leaves zero `0x1B` bytes in the terminal view.
4. **Make state portable.** `snapshot` encodes the model as JSON with `RocJson`; `restore` is total: malformed input yields the initial model, never a crash. An expect checks the round trip.
5. **Ask for nothing.** `wants` returns `{}`, and `app.toml` says `purity = "pure"` with `permissions = []`.

Test the package, not the file: `roc test core/main.roc` compiles the package with its dependencies. Run against `core/App.roc` alone, the compiler cannot resolve `lib.*`.

### Step 2: bind it to three platforms with thin shims

Each shim is about ten lines that only choose a platform and hand it the package's program:

```roc
app [program] {
    pf: platform "../../../roc-world/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.program
```

`web/main.roc` is identical except for `roc-web-wasm/platform.roc`; `stdio/main.roc` points at `roc-stdio/platform.roc` and uses `App.stdio_program`. Each shim's `build.sh` sources `examples/roc-toolchain.sh`, which refuses to build unless `roc version` matches `pkgs/id/nix/roc-version`. The Wasm builds then run `wasm-opt -Os` and `wasm-tools strip`/`validate`. Build outputs (`*.wasm`, `*-stdio`) are gitignored in each shim directory and are never committed.

`app.toml` is a normal manifest: `[app]`, `[program] kind = "roc-world"`, `[interfaces.web]` and a `[platforms]` table with `supported` (eight platform ids), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/notes-wall-web.wasm"`, `purity = "pure"` and `permissions = []`.

### Step 3: run it everywhere

```sh
bash pkgs/id/examples/tutorials/notes-wall/verify.sh
```

`verify.sh` runs four stages and stops at the first failure:

| Stage | What runs                                            | What it proves                                                                |
| ----- | ---------------------------------------------------- | ----------------------------------------------------------------------------- |
| 1     | `roc test core/main.roc`                             | the app's 11 expects plus the shared library's expects pass                   |
| 2     | `program/build.sh`, `web/build.sh`, `stdio/build.sh` | the same package compiles for roc-world Wasm, roc-web-wasm and native x64musl |
| 3     | `python3 -B verify_specializations.py`               | the sidecar declaration is well formed (Step 4)                               |
| 4     | `node verify.mjs`                                    | the built artifacts behave the same on every surface                          |

`verify.mjs` drives real artifacts, with no mocks:

- **Terminal (roc-stdio):** pipes `add …`, an ESC-laden `add` and `export` into `stdio/notes-wall-stdio`. It checks the numbered notes, the export line and zero `0x1B` bytes.
- **Web (roc-web-wasm):** instantiates `web/notes-wall-web.wasm` through the shipped browser runtime `examples/roc-web-wasm/web/runtime.mjs`, the same module the browser launcher uses. It checks ABI version 1, that the view is `semantic/1` and contains the note, the `records` JSON, and that a snapshot restored into a fresh instance reproduces the records.
- **HTTP, Gemini and telnet (`id serve`):** stages `app.toml` and `program/notes-wall.wasm` into a scratch `--apps-dir` and starts a real `id serve --ephemeral --no-relay --no-gossip --no-mdns --bind 127.0.0.1 … --html-port 0 --gemini-port 0 --telnet-port 0 --telnet-line-mode`. It reads the ephemeral ports and the Gemini TLS fingerprint from the `platform …` lines the server prints, then probes with the dependency-free clients in `tests/e2e_multiplatform/lib/probes/`. HTML: `GET /native/notes-wall` shows the empty wall, and `POST action=add hello from http` shows the note. Gemini: `/apps/notes-wall` answers status `20`, TOFU-pinned to the printed fingerprint, with the same heading, text, `Status: READY notes-wall notes=0` and `/apps/notes-wall/action/export` action link. Telnet line mode: `add hello from telnet` updates state (`Status: ADDED notes=1`) and renders the lowered list item (`- hello from telnet`) with zero `0x1B` bytes. The server is killed and the scratch directory removed when the run ends.

Measured on 2026-12-06 on branch `feat/id-integrity-and-fanout` (Phase 4 contract baseline plus this change), with the pinned Roc `nightly-2026-10-04-130536d` and an existing `pkgs/id/target/debug/id`: `All (85) tests passed` (11 app expects, 74 from the shared package), three builds, `specializations OK: 1 entry, 8 platforms, 46 catalogue capabilities checked`, `notes-wall verify: ALL 20 CHECKS PASSED`, about 22 s wall time. The `id` binary is not rebuilt by the script; set `ID_BIN` to use another one. A missing artifact or binary fails the run; nothing is skipped silently.

Each surface gets its own instance of the app. HTTP, Gemini and telnet sessions in one `id serve` do not share a model, so the verifier asserts each surface independently. A shared multiplayer world is the `id serve --world` path in [Worlds and the Roc guest runtime](../concepts/worlds.md).

### Step 4: declare one specialization

Sometimes one platform can do something the others cannot. The example here is writing an export into a local folder, which only a native host with filesystem access can do. ID's design (Track D, IDEA-0447) says such divergence must be **declared**, so clients on other platforms learn about it before they connect, instead of discovering a missing feature later.

`specializations.toml` declares exactly one entry, using the Track D §2.3 keys:

```toml
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "local-export-folder"
platform = "roc-world"
kind = "local-fs-access"
divergence = "feature-extended"
summary = "The export action writes the pinned notes into a dedicated per-world folder on the local machine."
affects_other_platforms = false
other_platform_behavior = "Launchpad offers a local JSON download. Terminal, HTTP and Gemini show notes inline only."
requires_capabilities = ["fs.sandbox.write"]
```

Why a sidecar file: `AppManifest` (`id-cli::app_manifest`) now accepts optional `[capabilities.expr]`, `[specializations]`, and `[purity]` sections while retaining `#[serde(deny_unknown_fields)]` (landed in Pass 4, `#18437`), whereas `notes-wall` intentionally keeps its sidecar `specializations.toml` until a dedicated tutorial cutover updates `notes-wall/app.toml` and `verify_specializations.py` (which still checks that `notes-wall/app.toml` does not inline `[specializations]`). Track D's own example names `fs.scoped`, which is not in the shipped capability catalogue. The tutorial uses the shipped name `fs.sandbox.write` (class `fs.sandbox` in `cap_class.rs`).

`verify_specializations.py` enforces this in the tutorial runner, and [`crates/id-caps/src/specialization.rs`](../../crates/id-caps/src/specialization.rs) now implements the matching Rust contract (`parse_specializations_toml`, `validate_specializations`, `evaluate_specializations`, and `SpecializationPreflight::render_parity_card`), exercised directly against this tutorial's `specializations.toml` across all eight platforms by `cargo test -p id-caps --test platform_conformance_kit`. `app.toml` promotion (`[capabilities.expr]`, `[specializations]`, `[purity]`) is now landed in `crates/id-cli/src/app_manifest.rs` with `to_preflight_manifest()`; cutting `notes-wall` over from its sidecar and enforcing runtime `fs.sandbox.write` host exports remain follow-up work. Both validators parse the declaration and fail on:

- a missing or mistyped key, or an unknown one;
- a `kind` or `divergence` outside the closed enums;
- a `platform` not in `app.toml`'s `supported` list;
- a required capability missing from the catalogue it extracts from `crates/id-caps/src/cap_class.rs`;
- an entry that contradicts `default_equivalence = "identical-rules"` (`rules-divergent`, or `affects_other_platforms = true`);
- an `app.toml` that itself carries `[specializations]`.

### What clients on other platforms see

The validator then prints the pre-flight card each platform's client would be shown. In `notes-wall`'s `verify_specializations.py`, these cards remain **simulated** against the tutorial sidecar, while the live wire endpoints are now shipped in Pass 4 (`#18437`): HTTP `GET /.well-known/id/world/{world_id}/preflight` + `POST /api/caps/{preflight,agreement-diff,purity-regression,parity-drift}` (`id-web`), Gemini `/.id-preflight` & `/.id-preflight.json` (`id-platform-gemini`), and `/id-world/1` query-phase `PreflightQuery` / `PreflightManifest` + `Join` agreement pinning (`id-worlds`, `id-cli::commands::world::join`); the standalone `id world preflight` CLI subcommand (`id world preflight --manifest <FILE> [--expect-manifest-digest <HEX>] [--json]`, `#27773`/`#27836`/`#27842`) is now shipped in `crates/id-cli/src/cli/world.rs`, while browser UI rendering remains follow-up work (`IDEA-0668`). For a web client the card reads:

```text
[roc-web-wasm] world notes-wall — feature-extended
  only on roc-world: local-export-folder. Here: Launchpad offers a local JSON download. Terminal, HTTP and Gemini show notes inline only.
```

The `roc-world` card lists the entry as active, with `needs: fs.sandbox.write`. Under the Track D severity scale, `feature-extended` means an explicit pre-connect notice and a single-click proceed. It never blocks the connection; only `rules-divergent` does.

What is real today, and what is not:

| Piece                                                                     | Status                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| The app's identical behaviour on stdio, web Wasm, HTTP, Gemini and telnet | **Shipped and verified**: `verify.mjs` checks 20 assertions against real binaries                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `export` recording the request in the model on every platform             | **Shipped**: a pure `update` branch, covered by expects and the stdio check                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Declaration format, validation, and pre-flight card text                  | **Shipped in Rust + live wire endpoints**: validated and rendered by both `verify_specializations.py` and `id-caps::{specialization,session_synth}`, with live HTTP `/.well-known/id/world/{world_id}/preflight` + `POST /api/caps/*`, Gemini `/.id-preflight[.json]`, and `/id-world/1` `PreflightQuery`/`PreflightManifest` shipped in Pass 4; standalone `id world preflight` is shipped (`#27773`/`#27836`/`#27842`); browser UI rendering remains follow-up (`IDEA-0668`)                                                                   |
| A host actually writing files for `export` on `roc-world`                 | **Not implemented**. The app issues no `fs.sandbox.write` request; wiring it needs the capability path plus runtime host enforcement (`IDEA-0447` / `IDEA-0533`)                                                                                                                                                                                                                                                                                                                                                                                 |
| Hosts refusing undeclared specializations; signed specialization manifest | **Library contract & `app.toml` promotion landed; runtime host refusal follow-up** (`IDEA-0447` / `IDEA-0533`): `id-caps::{specialization,session_synth}` signs and verifies canonical `WorldPreflightManifest` digests, `id-cli::app_manifest` accepts optional `[capabilities.expr]`/`[specializations]`/`[purity]` sections with `to_preflight_manifest()`, and `platform_declaration.rs` reserves the `specializations` extension name; `notes-wall` sidecar cutover and runtime host refusal of undeclared specializations remain follow-up |

## Choosing a purity level and effects

An app's purity is what a fresh re-run must be handed. Today an app declares `purity = "pure"` or `"impure"` and lists `permissions` in `app.toml`, and may also declare an optional `[purity]` table (`PurityLevel` `L1..L6`, evaluated with `composition_purity.rs`, `ceiling_audit.rs`, and `POST /api/caps/purity-regression`); `id-caps` classifies each capability as pure or impure, and its static scan can certify a Roc world as pure. `app_level.rs` adds the finer model: an app's level is the set of input classes a re-run needs (`declared`, `journal`, `graph_snapshot`, `external_captures`, `phase_records`), and composition takes the union. Practical guidance:

- Start pure. `notes-wall` needs nothing from the host, so any platform can run it, and its state is just `snapshot`.
- Every host event is journaled, so even impure worlds replay from module hash, seed and journal. The level matters when you _regenerate_ with fresh inputs, not when you replay.
- Request effects through `wants` and `RocCap`, never through platform-specific code. A refused capability arrives as an event your `update` must handle, so the app degrades instead of crashing.

The design background is [Purity levels: what an app may depend on, and what a re-run needs](../research/research-purity.md).

## Multiplayer and transport classes

The same app meets two kinds of transport:

- **Push transports** (WebSocket web worlds, SSH, telnet) hold a session open. Participants see each other's updates as they happen; `update` receives each participant's id.
- **Pull transports** (Gemini, Gopher, plain HTTP pages) answer one request at a time. Design views that make sense as a fresh page: status in text, actions as links or inputs, nothing that depends on animation.

`notes-wall` passes both tests: every view is a complete page, and every action is a single line command. For real shared state across participants, host the program as a world (`id serve --world`); the capability and journal rules in [Capabilities, ceilings and providers](../concepts/capabilities.md) then apply.

An app that only feels right over push can say so in an optional `[platforms.transport]` table (#21549). It is advisory: no carrier is refused for it, except one below `min_carrier_tier`.

```toml
[platforms.transport]
latency_class = "realtime"        # realtime, interactive, turn-based or async
target_tick_hz = 20               # 1 to 1000; not for async apps
max_comfortable_rtt_ms = 150      # 1 to 60000
min_carrier_tier = 2              # 0 to 3, the join-time security tiers
supports_asymmetric = false       # true when server push plus requests (SSE) is enough
preferred_carriers = ["quic", "ws"]  # from poll, sse, ws, quic; best first
degraded_carriers = ["poll"]
degraded_warning = "Polling makes movement stutter; use a WebSocket or QUIC client."
```

`GET /v1/apps/{app}/manifest` serves it as `transport`. A client compares it with the carrier it would use through `id_caps::transport_suitability::transport_preflight`, which returns warnings (polling a real-time or interactive app, polling slower than the tick, a round trip above the comfortable one, a degraded carrier, a tier below the minimum) and the better carriers to suggest.

Further reading for apps that grow beyond a single self-contained model:

- [Data: store pluralism, graph access patterns, and namespaces](../research/research-data.md) — content-addressed blob objects (`id.blob/v1`), graph-native journals (`id.journal/v1`), and per-namespace store profiles.
- [Graph access, live query, and OCAP: who may ask the graph what](../research/research-graph-access.md) — live queries, external graph edits, and query capabilities.
- [Apps: kinds not yet built, a starter library, and fantasy consoles](../research/research-apps.md) — graph-manipulating app kinds, user-supplied assets, and the starter conformance library.

### Verify a line-mode game before listing another host

A turn-based game can have `line_mode = true` without advertising any of the protocol hosts below. The [generated app roster](../reference/app-roster.md) records manifest declarations, not a live test. The five protocol hosts here are also distinct from the five catalog matrix columns (`web`, `world`, `stdio`, `native`, and `android`).

Start with **Go, Shogi, Sokoban, Minesweeper, or Nonogram Picross**: their manifests declare line mode and stdio, which gives you a reference transcript. Reversi and Backgammon declare line mode but not stdio; don't assume that they have the same reference entry point.

1. Choose an explicit seed, one legal move, one rejected move, and a saved position. Record the initial view, the result of each move, and the restored view on a supported reference host. Use the game's documented commands.
2. Exercise the same sequence against each candidate host on a GitHub-hosted Fleet runner. Compare player-visible board coordinates, next turn, legal actions and restore behavior. Compare semantics rather than HTML, ANSI or protocol framing byte for byte.
3. Advertise only the hosts that passed. Check the [roster generator](../../scripts/app_roster.py), [catalog tests](../../scripts/test_roc_kit_catalog.py), and [store discovery tests](../../../id-explorer/test/store-discovery.test.mjs) on that revision; keep the protocol receipts separate from those metadata checks.

| Candidate                                     | What the receipt needs to show                                                                                                                            |
| --------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [HTML](../../examples/roc-html/README.md)     | Read the board and submit one legal move through the semantic HTML page without Wasm.                                                                     |
| [Gopher](../../examples/roc-gopher/README.md) | Read the full board as a text item or menu, then exercise a usable selector or input route for the move. A rendered menu alone is not interactive parity. |
| [Gemini](../../examples/roc-gemini/README.md) | Fetch the Gemtext view over the native protocol and exercise the move using a link or input prompt.                                                       |
| [Telnet](../../examples/roc-telnet/README.md) | Exercise line mode on loopback with an ordinary line command and readable board output. Do not change the plaintext non-loopback policy for a test.       |
| [SSH](../../examples/roc-ssh/README.md)       | Verify the per-app text route and complete the command sequence with terminal styling disabled.                                                           |

A format-only test or a demo app that passes does not verify a specific game's route. Leave unverified targets off the manifest and say which action or transport is still missing.

## Minimal-boilerplate run, settings, snapshot, and 5-host discovery contracts

New Roc apps built from `roc-kit.py new` start with a complete `app.toml` validated against `crates/id-cli/src/app_manifest.rs` rules (`[interfaces.web]` + `wasm_bundle` for web targets, `[interfaces.cli]` for terminal-only targets, `[program] kind = "roc-core"` with `supported = []` for core-only scaffolds without host adapters, and `[interfaces.web]`/`wasm_bundle`-free `supported = ["roc-world"]` for world-only apps) alongside shared SDK helpers:

- **Deterministic seeds & play/step lifecycle ([id-live](../../packages/id-live/README.md), [id-scene](../../packages/id-scene/README.md)).** `live.Seed` provides xorshift64 draws, bounded draws, stream splitting, and total JSON codecs. `live.TickLoop` and `scene.StepClock` enforce that continuous `step_play` / `advance_play` run only while unpaused and single-step `step_next_tick` runs only while paused, latching `next_tick_assisted` and preserving settings revisions across restarts.
- **Declarative settings, cohorts, and `id.run/v1` envelopes ([id-app-kit](../../packages/id-app-kit/README.md)).** `kit.Commands.parse_host_control` decodes plain lines and JSON controls (`pause`, `resume`, `next_tick`, `restart`, `tick`, `settings`, `frame`). `kit.Settings` validates JSON and `key=value` patches and hashes cohort-affecting keys separately from cosmetic themes. `kit.RunEnvelope` emits canonical `records`, `wants`, and total `id.snapshot/v1` payloads while excluding `"pool"` and `"super-backroom-pool"` (`"pool_has_no_score"`) without excluding unrelated apps such as `"pool-chemistry"`.
- **Zero-dependency simulation snapshots, run/leaderboard graph plans, and theme packs ([id-sim-sdk](../../packages/id-sim-sdk/README.md), [id-graph](../../packages/id-graph/README.md), [id-sprites](../../packages/id-sprites/README.md)).** `id-sim-sdk` is strictly verified `zero-dependency` (`SimSnapshot` adds pure FNV-1a64 checksums and verified `sim1|...` snapshot envelopes). `graph.RunGraph` plans `id.run/v1` headers, frame batches, and `id.leaderboard/v1` claims with pool exclusion. `sprites.Sprites` adds `ThemePack` festival/event slot overrides and slot manifests matched by `resolveThemeManifest` in `packages/id-sprites/web/binding.mjs`.
- **Five-host compatibility matrix & unified discovery.** Run `python3 -I scripts/roc-kit.py matrix --verify --json` from `pkgs/id` to evaluate every `app.toml` across `web`, `world`, `stdio`, `native`, and `android`, keeping `evidence_basis = "manifest-declaration"` strictly separated from historical task observations in [app-receipts.toml](../reference/app-receipts.toml). Launchpad's `GET /try/store/api?discovery=1` (`pkgs/id-explorer/src/store.mjs`) projects the same 5-host capability and run/leaderboard metadata from `pkgs/id-explorer/src/packaged.json` and checked-in manifest/Roc inspections—including `roc-world`-only manifests (note that `eights` and `harbor-hex` have since added `roc-web-wasm` and `roc-stdio` support in their `app.toml` manifests), JS/DO web apps, and `"pool_has_no_score"` exclusions (by `id` or `name`)—without changing the default `GET /try/store/api` `listings` contract.

## What changes as the app matures?

After three months, make the launch and replay receipts a routine contributor check (`id app verify <dir>` plus CI running `verify.sh` on every change to `examples/roc-*`). After one year, keep fixtures for both the baseline and any extension, including refusal when the extension is unavailable, completing the `notes-wall` sidecar cutover to inline `app.toml` `[specializations]` (parser support and HTTP/Gemini/`/id-world/1` pre-flight endpoints landed in Pass 4 `#18437`) alongside browser Parity Card rendering (standalone `id world preflight` is now shipped per `#27773`/`#27836`/`#27842`; IDEA-0447, IDEA-0668). After two years, make upgrades explicitly describe what happens to saved state and input fixtures, backed by a conformance kit that diffs lowered output across shells. After five years, make the guest portable to new shells and self-hosted peers without assuming the original provider or a central server still exists, with `semantic/1` and snapshot formats staying restorable across versions.

## Keep it current

This chapter, the tutorial app and its verifier change together. A change to the shared Roc package, the `roc-web-wasm`/`roc-stdio` platforms, `app.toml` parsing or the protocol shells' routes re-runs `verify.sh`, and updates the measured line above with the new date and commit. The contract is [Keeping this book current](keeping-this-book-current.md).
