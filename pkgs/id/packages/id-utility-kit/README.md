# id-utility-kit

A zero-dependency pure Roc package providing shared workspace state for standalone utilities and tools: named presets, a bounded calculation history ring buffer, isolated side-by-side comparison slots A and B, bounded undo/redo over the active input/summary snapshot, escaping helpers, and safe exporters.

Use `util: "../package.roc"` in a sibling consumer such as [the tests](tests/package.roc).

## Module: `Workspace`

- **Exported type aliases**: `Snapshot`, `Preset`, `Entry`, `Slot` (`Empty`, `Pinned(Entry)`), and `State`.
- **Initialization**: `Workspace.initial(history_cap)` (uses `Workspace.default_undo_cap` = `64`; `Workspace.default_history_cap` = `32` is also exported for callers) and `Workspace.with_caps(active, history_cap, undo_cap)`.
- **Presets**: `save_preset(ws, name, input, summary)` trims outer ASCII whitespace, rejects blank names with `Err(EmptyPresetName)`, and updates existing entries in place on duplicate name. `load_preset(ws, name)` commits the saved snapshot to `active` (undoable, clearing redo). `delete_preset(ws, name)` removes a preset or returns `Err(PresetNotFound)`. `list_presets(ws)` returns presets in insertion order; `has_preset(ws, name)` checks for a trimmed preset name and `preset_count(ws)` returns the saved preset count.
- **History ring buffer**: `record_entry(ws, label, input, summary)` appends with a monotonic `seq` starting at `1` and evicts the oldest entries beyond `history_cap`. `recent_entries(ws)` returns entries newest-first. `history_count(ws)` returns retained entry count, `latest_entry(ws)` returns `Try(Entry, [EmptyHistory])`, `find_entry(ws, seq)` looks up an entry by sequence (`Try(Entry, [HistoryEntryNotFound])`), and `clear_history(ws)` empties history without resetting `next_seq` or touching pinned slots.
- **Comparison slots A & B**: `pin_slot_a(ws, entry)` and `pin_slot_b(ws, entry)` store independent value copies in `slot_a` and `slot_b`. `swap_slots(ws)` swaps `slot_a` and `slot_b` in place, `clear_slots(ws)` resets both to `Empty`, `format_slot(label, slot)` formats a slot as `"Slot <label>: (empty)"` or `"Slot <label>: #<seq> <input> -> <summary>"`, and `has_comparison(ws)` is `Bool.True` only when both slots are pinned.
- **Undo / Redo**: `commit(ws, snapshot)` pushes the previous `active` onto the bounded `undo_stack` and clears `redo_stack`. `undo(ws)` / `redo(ws)` return `Err(NothingToUndo)` / `Err(NothingToRedo)` when empty. `can_undo` and `can_redo` report stack availability; `undo_depth(ws)` and `redo_depth(ws)` return the current stack depths. `is_pristine(ws)` checks whether a workspace is untouched (empty active/presets/history/slots and `next_seq == 1`), and `is_single_calculation(ws, command)` checks whether it holds only one recorded calculation matching `command` with no presets, slots, or redo history.
- **Escaping helpers**: `escape_json`, `quote_json`, `escape_csv` (RFC 4180), and `escape_markdown_cell`.
- **Exporters**:
  - `to_csv(ws)`: RFC 4180 CSV across `active`, `presets`, pinned `slot_a`/`slot_b`, and `recent_entries`.
  - `to_markdown(ws)`: Markdown summary with escaped table cells.
  - `to_json(ws)`: Canonical `id.utility-workspace/v1` JSON object.
  - `to_graph_records(ws, app_id)`: Newline-delimited ID-graph triple lines (`subject<TAB>predicate<TAB>json_object`) for all presets and the latest recorded history entry, using injective percent-encoding on subject components so whitespace and punctuation cannot split lines or collide.
- **Line-oriented save / restore (`ws1`)**:
  - `encode_lines(command, ws) : Str, State -> Str`: Emits a `ws1` header followed by tab-separated records (`state`, `caps`, `active`, then each `preset`, `history`, `slot_a`, `slot_b`, `undo`, and `redo` snapshot) with single-line escaping.
  - `decode_lines(text, base) : Str, State -> Try({ command : Str, state : State }, [BadSnapshot])`: Restores a save written by `encode_lines` starting from `base`. Enforces a 64 KiB (`65536`-byte) UTF-8 ceiling, requires `state`, `caps`, and `active` exactly once, and requires `next_seq >= 1` (otherwise `Err(BadSnapshot)`).

## Module: `WorkspaceCommands`

The `export`, `history`, `presets`, `undo` and `redo` text commands, with one
wording for each outcome, for any app model that has `workspace`, `ok`,
`message` and `extra_lines` fields:

- `WorkspaceCommands.export(model, words, app_id)` handles `export csv|md|json|graph` and puts the text in `extra_lines`.
- `WorkspaceCommands.history(model, words)` handles `history` and `history clear`.
- `WorkspaceCommands.presets(model, words)` lists saved presets.
- `WorkspaceCommands.preset(model, words, current, summary, restore)` handles `preset save|load|del <name>`; `current` and `summary` are the calculation to save (`current` empty when there is none), and a loaded preset goes to `restore` as for `undo`.
- `WorkspaceCommands.pin(model, words, current, summary)` handles `pin a|b`, and `WorkspaceCommands.compare(model, words)` lists both slots and whether their inputs match. `Workspace.current_entry(workspace, current, summary)` is the entry a pin stores.
- `WorkspaceCommands.pin_history(model, words, current, entry_of)` also takes `pin a <seq>`, `pin b <seq>` and `pin clear`; `entry_of(current)` builds the entry for the current calculation, so an app can pin its own `active_entry`.
- `WorkspaceCommands.undo(model, words, restore)` and `redo(model, words, restore)` step the workspace and pass it, with its message, to the app's `restore(model, workspace, message)`, which re-runs the app's calculation.

`Workspace.encode_lines(command, state)` and `Workspace.decode_lines(text, base)` write and read the one-line-per-record `ws1` save.

## Wire one calculation into a utility

Keep the calculator itself pure. When calculation succeeds, call
`Workspace.finish_calculation` once. It commits the input and summary
that the user sees and records the same result in history:

```roc
import util.Workspace

initial_workspace = Workspace.initial(32)
saved_result = Workspace.finish_calculation(
    initial_workspace,
    "Count",
    { input: "two lots of 3", summary: "6" },
)
```

Commit only on a deliberate user action, not when rendering. A rejected
input can show a validation message without committing or recording an
entry. Undo restores the active snapshot only; it does not delete the
history entry, preset, or comparison slot. Keep the sequence from
`Workspace.recent_entries`, not its row index, and pass it to
`Workspace.pin_recent(ws, SlotA, seq)` or `SlotB`. An evicted selection
returns `Err(HistoryEntryNotFound)`. Once pinned, the snapshot remains
visible after eviction.
Choose a history cap of zero to retain no entries while still advancing
sequence numbers. Use `Workspace.encode_lines` / `Workspace.decode_lines` (or an app-specific
snapshot/restore format) for persistence; `Workspace.to_json` exports data
but is not a restore API.

## Wire one calculation into a utility

Keep the calculator itself pure. When calculation succeeds, commit the
input and summary that the user sees, then record that result in history:

```roc
import util.Workspace

initial_workspace = Workspace.initial(32)
committed = Workspace.commit(initial_workspace, { input: "two lots of 3", summary: "6" })
saved_result = Workspace.record_entry(committed, "Count", "two lots of 3", "6")
```

Commit only on a deliberate user action, not when rendering. A rejected
input can show a validation message without committing or recording an
entry. Undo restores the active snapshot only; it does not delete the
history entry, preset, or comparison slot. Pin the entry returned from
`Workspace.recent_entries` if it should remain visible even after eviction.
Choose a history cap of zero to retain no entries while still advancing
sequence numbers. Use an app-specific snapshot/restore format for
persistence; `Workspace.to_json` exports data but is not a restore API.

## Tests

```sh
cd pkgs/id/packages/id-utility-kit
roc test tests/package.roc
```

The [consumer suite](tests/package.roc) runs `Consumer` and `WorkspaceUndoSlots0225z` for
undo and redo tracking, empty stack rejection and clearing redo on a new commit.

## WorkspaceLine

`WorkspaceLine.apply(model, words, app_id, hooks)` is the same command set
for apps that answer in one `message` line rather than in `extra_lines`, with
`pin a|b` and `compare` besides. It returns `Handled(model)` or
`NotWorkspace`. `hooks` holds the app's `snapshot`, `summary`, `active`,
`replay` and `compare` functions; see the module header for what each
returns. Apps with their own dispatcher may call the same single-line
`history_with_row`, `undo`, `redo` and `export` helpers directly; history
row presentation stays with the caller and undo/redo use its replay hook. The
`undo_with_label` and `redo_with_label` variants retain the same replay
semantics but render decoded active values through the caller’s label hook.

## WorkspaceModes

`WorkspaceModes.apply(model, words, hooks)` is the command set for apps that
switch a view `mode` as they answer: `presets`, `history`, `compare` and
`export` set `mode` to `Presets`, `History`, `Compare` or
`Export(Csv | Md | Json | Graph)`. It returns `Ok(model)` or
`Err(NotWorkspace)`. `hooks` holds the app's `preset` and `pin` handlers, its
`restore(model, workspace, message)` step for `undo` and `redo`, and its
`presets_message(workspace)`. `history`, `export`, `history_message`,
`compare_message` and `active_entry` are there on their own too.
`WorkspaceModes.preset(model, words, first, restore)` and
`WorkspaceModes.pin(model, words, first)` are the usual `preset` and `pin`
handlers. `first` names the step to take before saving or pinning, such as
`"Run a rent calculation"`. `WorkspaceModes.preset_with` takes the app's own
usage line for an unknown subcommand as a fifth argument.

## WorkspaceView

`WorkspaceView.apply(model, words, hooks)` is the command set for apps that
show answers in a `workspace_view` field: `Lines(rows)` for presets, history,
compare and export, and `Calc` after saving a preset. It returns
`Handled(model)` or `NotWorkspace`. `hooks` holds `app_id` and the app's
`snapshot`, `summary`, `entry(model, input)` and
`restore(model, workspace, input, message)` functions.

## Original workspace consolidation cohort (#29671)

The original 22-app scope is the sorted set of apps with a `handle_export`
definition on main at `a98910fab3ec810b144b3afb5bcfe33d104f121c`, immediately
before issue #29671 was filed (2026-12-24). This avoids counting subsequent
consumers as part of that denominator:

| Shared command layer   | Original apps                                                                                                                                                          |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| WorkspaceLine (2)      | Aquarium Stocking, Case Slug Convert                                                                                                                                   |
| WorkspaceCommands (11) | Fence Post Calc, Floor Pack, Frame Mitre Calc, Paint Plan, Print Fit, Rain Harvest Calc, Shift Hours, Stair Stringer, Text Counter, Tile Grout Calc, Tyre Size Compare |
| WorkspaceModes (8)     | EV Charging Planner, Laundry Symbols, Power Cost, Race Pace Splits, Rent Affordability, Solar Tilt Planner, Sourdough Hydration, UPS Runtime                           |
| Held (1)               | Compost Ratio (#31311); remains independently owned, not migrated by this tranche                                                                                      |

The scoped wrappers retain domain-specific messages and challenge controls.
The automated witness tests the shared kit and all original migrated cores,
requires actual shared command calls, and reports the remaining hold without
silently counting it as a pass. Run on Fleet against the pushed ref:

```sh
nix develop ./pkgs/id --command bash pkgs/id/scripts/workspace-cohort.sh --allow-held-compost
```

The explicit hold mode reports `WORKSPACE_COHORT_21_TESTED_1_HELD` while Compost is
unmigrated. Omit the option for a strict check that refuses an incomplete
cohort. A complete cohort still requires review of all handler bodies and
the original census; this script checks the named consumer tests and shared
calls, not every internal implementation path or platform ABI.
