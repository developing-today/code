# Shared Roc helpers

Every helper below used to be copied into dozens of apps. Call the shared
function instead of writing it again. `scripts/roc_shared_helper_guard.py`
runs in `roc-test.sh` and fails when an app pastes a known copy back in.
`scripts/roc_helper_census.py` lists what is still copied.

Paths in the alias column are written from an app package's `main.roc`, such
as `apps/<app>/game/main.roc`.

## Text, lists and numbers (`lib`)

Alias: `lib: "../../../examples/roc-world/package.roc"` (exposes all 14 pure
shared modules: `Screen`, `Key`, `RocJson`, `RocGrid`, `RocCap`, `RocText`,
`RocList`, `RocNum`, `RocApart`, `Term`, `Ui`, `Line`, `Viewer`, and `Pointer`;
by contrast, `platform.roc` exposes 9 modules for `x64musl` and `wasm32` with
16 `plaza_*` exports, and the capability-free `wasm32`-only sibling
`platform-pure.roc` exposes 8 modules — omitting `RocCap`, `wants`, and
`plaza_wants` while retaining the three v1 startup getters `plaza_abi_version`,
`plaza_compiler_dialect_version`, and `plaza_state_codec_version`).

| Need                                                  | Call                                                              |
| ----------------------------------------------------- | ----------------------------------------------------------------- |
| Bytes to text, or `""` if not UTF-8                   | `RocText.text_of(bytes)`                                          |
| Read a byte at an index, or `0` if out of bounds      | `RocText.byte_at(bytes, index)`                                   |
| Trim ASCII space, tab, CR and LF                      | `RocText.trim(text)`                                              |
| ASCII lower or upper case                             | `RocText.lowercase(text)`, `RocText.uppercase(text)`              |
| First space-separated word and the rest               | `RocText.split_first_word(text)`                                  |
| Pad text with spaces on the left or right             | `RocText.pad_left(text, width)`, `RocText.pad_right(text, width)` |
| A number with leading zeros                           | `RocText.zero_pad(n, width)`                                      |
| A number that must write back as the same text        | `RocText.canonical_u64(text)`                                     |
| One to `n` digits, or a fallback                      | `RocText.digits_u64_or(text, n, fallback)`                        |
| Keep any text on one saved line                       | `RocText.escape_line(text)`, `RocText.unescape_line(text)`        |
| The indices `0` to `n - 1`, or a run of integers      | `RocList.indices(n)`, `RocList.range(start, end)`                 |
| Replace one list item, ignoring an index past the end | `RocList.replace_at(items, index, item)`                          |
| Small `U64` min, max, distance and floor subtraction  | `RocNum.min_u64`, `max_u64`, `abs_diff`, `sub_floor`              |
| Keep a step out of a dispatcher that compiles too big | `RocApart.run(either, value, step)`                               |

## JSON (`lib` and `json`)

| Need                                                                             | Call                                                                        |
| -------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| Read a member with a fallback                                                    | `RocJson.get_string_or`, `get_bool_or`, `get_array_or`, `get_u64_or`        |
| Read a member's number with `U64.from_str`, or a fallback                        | `RocJson.get_number_u64_or(value, key, fallback)`                           |
| Whether a member's number reads with `U64.from_str`                              | `RocJson.has_number_u64(value, key)`                                        |
| A number value read with `U64.from_str`, or a fallback                           | `RocJson.as_number_u64_or(value, fallback)`                                 |
| A string value, or a fallback                                                    | `RocJson.as_string_or(value, fallback)`                                     |
| Read a member's number as at most N digits, or a fallback                        | `RocJson.get_digits_u64_or(value, key, max_digits, fallback)`               |
| A member, or `Null`                                                              | `RocJson.get_or_null(value, key)`                                           |
| A member's array as strings, or a fallback                                       | `RocJson.get_strings_or(value, key, fallback)`                              |
| An array of strings                                                              | `RocJson.from_strings(items)`                                               |
| Encode, or a fallback when too large                                             | `RocJson.encode_or(value, fallback)`                                        |
| Quote a string as a JSON token                                                   | `JsonText.quote(text)` with `json: "../../../packages/id-json/package.roc"` |
| A mouse or touch release: button, click, cell                                    | `Pointer.read(event)`, then `.release`, `.button`, `.is_click`, `.x`, `.y`  |
| A click event for a test to feed to `update`                                     | `Pointer.click(button, x, y)`                                               |
| Pre-v2 viewer projection identity (`Seat`, `Role`, `Spectator`, `PublicArchive`) | `Viewer.is_eq`, `participant_id`, `is_seat`, `has_role`, `is_public`        |

## Seeds, hashes and games

| Need                                                                   | Call                                                                                                                                                                         | Alias                                                    |
| ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| Deal an unbiased index from a seed                                     | `Rng.park_miller_draw(state, count)`                                                                                                                                         | `rng: "../../../packages/id-rng/package.roc"`            |
| Advance a xorshift state                                               | `Rng.step(state)`                                                                                                                                                            | `rng`                                                    |
| Draw an index as `{ rng, index }`, with 0 when none can be drawn       | `Rng.park_miller_sample(state, count)`                                                                                                                                       | `rng`                                                    |
| SHA-256 as lowercase hex                                               | `Sha256.hash_bytes(bytes)`                                                                                                                                                   | `hash: "../../../packages/id-hash/package.roc"`          |
| BLAKE3 as 64-character lowercase hex                                   | `Blake3.hash_bytes(bytes)`, `Blake3.hash_str(text)`                                                                                                                          | `hash`                                                   |
| Deal a deck by drawing without replacement                             | `Cards.draw_shuffle(state)`, `Cards.draw_order(cards, state)`                                                                                                                | `cards: "../../../packages/id-cards/package.roc"`        |
| Write or read a card in the app's own letters                          | `Cards.name_in(card, ranks, suits)`, `Cards.parse_in(text, ranks, suits)`                                                                                                    | `cards`                                                  |
| Show a seat only its own hand, or every hand but its own               | `HiddenView.own_only(viewer, hands)`, `HiddenView.others_only(viewer, hands)`                                                                                                | `hidden: "../../../packages/id-hidden-view/package.roc"` |
| Hide hands or single cards by the game's own rule                      | `HiddenView.by_visibility(viewer, seats, hands)`, `HiddenView.by_card_visibility(viewer, masks, hands)`                                                                      | `hidden`                                                 |
| Refuse a command, or report that it worked, on `ok` and `message`      | `Commands.fail(model, message)`, `Commands.succeed(model, message)`                                                                                                          | `kit`                                                    |
| Add to or restore a table game's journal, keeping the last `limit`     | `Panel.journal_append(journal, line, limit)`, `Panel.journal_read(doc, limit)`                                                                                               | `kit: "../../../packages/id-app-kit/package.roc"`        |
| Run, undo, save and restore a calculator's eight-job practice campaign | `Campaign.started(model)`, `Campaign.save_prev(model)`, `Campaign.undone(model)`, `Campaign.attach(base, model)`, `Campaign.restore(text, base, valid, with_game, fallback)` | `kit`                                                    |
| Save, replay and report a seeded Midway game                           | `Tape.write`, `Tape.replay` (or `write_seed`, `replay_seed` with no level), `Record.completion`                                                                              | `kit: "../../../packages/id-midway-kit/package.roc"`     |
| Parse a tape header or feed each key byte to `step`                    | `Tape.read(text, tag, limits)`, `Tape.play(state, keys, step)`                                                                                                               | `kit`                                                    |
| A Midway game's whole `stdio/main.roc`                                 | `program = Inspect.stdio(Game.program)`, or `Inspect.stdio_resettable` for `state` and `reset`                                                                               | `midway: "../../../packages/id-midway-kit/package.roc"`  |
| The same with saves: `snapshot`, `restore`, `view` and `quit`          | `Inspect.stdio_full(Game.program, app_id)`                                                                                                                                   | `midway`                                                 |
| A two-seat board game's `stdio/main.roc` line protocol                 | `program = Inspect.stdio_turns(Game.program, app_id, summary, seat)`                                                                                                         | `midway`                                                 |
| A live game's status-line `stdio/main.roc`                             | `program = Inspect.stdio_status(Game.program, app_id, summary, status)`                                                                                                      | `midway`                                                 |
| Save every command, or the history with a hash                         | `CommandLog.write`/`restore`, `HistorySave.write`/`restore`                                                                                                                  | `midway`                                                 |
| The level word, and the key-path cap                                   | `Record.level_name(difficulty)`, `Tape.capped(model, max_path)`                                                                                                              | `midway`                                                 |

`HiddenView` returns `Redacted(length)` for a hidden hand and `FaceDown` for a
hidden card, and conceals everything when the viewer or a mask is out of
range. It only shapes what is shown: the host must still bind the viewer to
a seat, and the full model must never be sent. Likewise, `Viewer` (`examples/roc-world/Viewer.roc`, exposed by `package.roc` and excluded from both `platform.roc`'s 9-module surface and `platform-pure.roc`'s 8-module capability-free `wasm32`-only surface) mirrors the pre-v2 viewer projection vocabulary in [`ABI.md`](../../examples/roc-world/ABI.md#viewer-projection-contract-pre-v2) without enabling ABI v2 entrypoints, changing `plaza_abi_version() -> 1`, or authenticating the caller.

The book's [app development guide](../development/app-development.md) walks
through the Midway kit.

## App commands (`kit`)

Alias: `kit: "../../../packages/id-app-kit/package.roc"`. A one-calculation
app's whole `update` is
`Commands.dispatch(model, raw, limit, help_message, { reset, example, apply })`,
which answers over-long lines, multi-line pastes and `help` itself.
`Commands.dispatch_rows` is the same for apps that list results in
`extra_lines`. A host-driven app's whole `update` is
`Commands.route_event(model, pid, event, { json, line })`, which counts the
event, ignores the host and routes JSON and text to the app's handlers.
A seated table game's whole `layout` is
`Panel.seated_table({ title, app_id, viewer, message, table, journal, status, width, height })`,
which shows the viewer's table, the last 12 journal lines and the viewport
size, with New match and Help actions.
Its terminal view is `Panel.table_text(status, rows, message)`: the status
line, each row indented by two spaces, then the last message.

## Utility workspaces (`util`)

Alias: `util: "../../../packages/id-utility-kit/package.roc"`.

| Need                                                                        | Call                                                                                               |
| --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Save and restore a workspace on one line per record                         | `Workspace.encode_lines(command, state)`, `Workspace.decode_lines(text, base)`                     |
| The `export`, `history`, `presets`, `undo` and `redo` commands              | `WorkspaceCommands.export`, `history`, `presets`, `undo`, `redo`                                   |
| `preset save`, `load` and `del`                                             | `WorkspaceCommands.preset(model, words, current, summary, restore)`                                |
| The same commands, plus `pin` and `compare`, answered in one `message` line | `WorkspaceLine.apply(model, words, app_id, hooks)`                                                 |
| The same commands for apps that switch a view `mode`                        | `WorkspaceModes.apply(model, words, hooks)`                                                        |
| `preset` and `pin` alone, for apps that switch a view `mode`                | `WorkspaceModes.preset(model, words, first, restore)`, `WorkspaceModes.pin(model, words, first)`   |
| The same commands for apps that show a `workspace_view`                     | `WorkspaceView.apply(model, words, hooks)`                                                         |
| `pin a`/`pin b` and `compare`, listed in `extra_lines`                      | `WorkspaceCommands.pin(model, words, current, summary)`, `WorkspaceCommands.compare(model, words)` |
| `pin a <seq>`, `pin b <seq>` and `pin clear` too                            | `WorkspaceCommands.pin_history(model, words, current, entry_of)`                                   |
| A pinned slot as one line                                                   | `Workspace.format_slot(label, slot)`                                                               |
| Build a history/pin entry from current state, command, and summary          | `Workspace.current_entry(ws, current, summary)`                                                    |
| Whether a workspace is untouched, or holds one calculation                  | `Workspace.is_pristine(state)`, `Workspace.is_single_calculation(state, command)`                  |

`WorkspaceCommands` works on any model with `workspace`, `ok`, `message`
and `extra_lines` fields. Undo and redo take the app's own
`restore(model, workspace, message)` step. `WorkspaceLine` needs only
`workspace`, `ok` and `message`, and takes the app's `snapshot`, `summary`,
`active`, `replay` and `compare` functions as hooks. In `WorkspaceModes.preset`
and `pin`, `first` names the step to take before saving or pinning, such as
"Run a rent calculation".

## Graph proposals and backups (`graph`)

Alias: `graph: "../../../packages/id-graph/package.roc"`.

- A tool app's `id.workspace/v1` proposal: `Graph.workspace_proposal({ app_id,
snapshot, persistence_hint, rev, pinned, presets })`.
- A single app instance's `id.backup/v2` node backup manifest (verified by
  `crates/id-core/src/idbundle_v2.rs`): `Backup.artifact(name, media_type, text)`,
  `Backup.manifest_json(app_id, backup_id, entries)`, and
  `Backup.digest(backup_id, instances, entries)`.

## Checks

Dispatch these to a remote runner from `pkgs/id`, never a laptop:

```sh
bash scripts/roc-test.sh
bash scripts/roc-check-apps.sh --tests
```

`roc-check-apps.sh` runs `roc check` on every app entrypoint and, with
`--tests`, `roc test` on every app package. The nightly Roc game workflow
runs it. `--changed origin/main` limits both to what a branch changed and
everything that imports it.
