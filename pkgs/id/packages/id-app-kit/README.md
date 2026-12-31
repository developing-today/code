# ID app kit

Use a single update loop and results model with the terminal, semantic UI and
records consumers. The kit composes `id-foundation` and the pure `Line`, `Ui`
and `RocJson` modules. There are no host imports. For a complete editable core,
see [Draft Pad](https://github.com/developing-today/code/blob/main/pkgs/id/examples/roc-kit-starter/core/App.roc) in the ID source tree.

```roc
import kit.Commands
import kit.Panel

data : Panel.Data
data = { app_id: "count", title: "Count", lines: ["2"], ok: Bool.True, message: "Added" }

expect Commands.read(" add  2 ", 160) == Submit(["add", "2"])
expect Commands.read("?", 160) == Help
expect Commands.read("re\nset", 160) == Multiline
expect Panel.text(data) == "Count\n2\nAdded"
expect Str.contains(Panel.with_help(data, "Try two"), "How to use")
```

## Commands

Use `Commands.read(raw, 160)` for an input field or a terminal line. It checks
the raw UTF-8 byte budget first, counting a final LF or CRLF. Embedded line
breaks and a bare CR produce `Multiline`. Show `Commands.multiline_message`
and preserve the current state for this case. Handle `TooLong` separately.

After terminal sanitization and trimming, the whole line `help` or `?` gives
`Help`. Return usage instructions without changing the user's inputs.
`example` and `reset` produce `Example` and `Reset`. Other text is split on
runs of spaces without quoting. Empty input produces `Submit([])`. Check
the argument count before treating `Commands.arg` as a required value.

Most one-calculation apps answer those cases the same way, so
`Commands.dispatch(model, raw, limit, help_message, { reset, example, apply })`
is their whole `update`: it reports `TooLong` and `Multiline` on the model's
`ok` and `message`, shows `help_message` for `Help`, and calls `reset(0)`,
`example(model)` or `apply(model, words)` for the rest.
`Commands.dispatch_rows` does the same for apps that list results in
`extra_lines`, and clears them on those answers. Use `Commands.succeed(model, message)`
and `Commands.fail(model, message)` to update a model's `ok` flag and
`message` without repeating record-update boilerplate.

Apps that take events from a host rather than typed lines use
`Commands.route_event(model, pid, event, { json, line })`: it counts the
event in `events`, records `last_participant` and `last_payload`, ignores
participant 0 (the host), and hands JSON to `json(model, doc)` and anything
else to `line(model, text)`.

The original `Commands.parse` remains available for hosts that already enforce
a single line. It delivers help as ordinary words and removes line breaks
during sanitization, so use `read` for pasted input.

## Results

`Panel.render` accepts a custom action list. `Panel.with_actions` appends app-specific actions after the standard example/reset controls, `Panel.ok_data` and `Panel.error_data` construct success/error payloads, `Panel.with_lines`, `Panel.append_line`, `Panel.with_message`, and `Panel.clear_lines` update result lines and status messages without mutating metadata, and `Panel.has_results`, `Panel.is_error`, and `Panel.line_count` inspect panel state. `Panel.standard` supplies example
and reset. `Panel.with_help` starts with those two actions and adds **How to
use** when there are results or an error. Handle its `help` action via
`Commands.read`.

`Panel.seated_table({ title, app_id, viewer, message, table, journal, status, width, height })`
is the whole view of a seated table game: a heading for the viewer, the last
message, the table rows, the last 12 journal lines and a status bar with the
viewport size (80x24 when a size is 0), with New match and Help actions.
`Panel.table_text(status, rows, message)` is the terminal view of a table or
board game: the status line, each row indented by two spaces, then the last
message. `Panel.journal_append(journal, line, limit)` sanitizes an entry
with `Line.format_line` and retains only the last `limit` lines, and
`Panel.journal_read(doc, limit)` reads and sanitizes the `"journal"` array
from a `RocJson` document under the same limit (returning `[]` when absent).

On failure, set `ok` to false, put the correction in `message` and retain
the previous result in `lines`. The semantic panel and `Panel.text` show the
error first and label any previous result. `Panel.records` keeps the original
field values in JSON and returns an empty object if encoding fails.

Use `Panel.editable_records(data, entry)` to add a single input field.
`Panel.with_status(body, message, ok)` appends an escaped plain-text status
line to a snapshot body, and `Panel.split_status(snapshot_text)` extracts
`{ body, has_status, message, ok }` (returning `has_status: Bool.False` for
older snapshots without a status line). `Panel.keep_status(program)` wraps a program's `snapshot`/`restore` pair with `with_status` and `split_status`, preserving existing restore behavior on older or malformed snapshots.
For example, pass `{ label: "Draft", verb: "set", submit: "Save", limit: 120,
value: draft }` as the entry. A host can display the label, current value
and submit button from the `input` object and send `set` followed by a
space and the new text. The numeric limit counts UTF-8 bytes of the value.
Still validate the command and the value in the update loop.

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-app-kit/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-app-kit/tests/package.roc
```

The [package manifest](package.roc) runs `43` inline `expect` assertions across five library modules (`Commands.roc` 30, `RunEnvelope.roc` 9, `Panel.roc` 2, `Settings.roc` 2, `Campaign.roc` 0), and the [consumer suite](tests/package.roc) runs `93` `expect` assertions across `Consumer` (90) and `CampaignSave0110z` (3; `136` total), checking save, undo and score text across all four campaign statuses.

## Settings and RunEnvelope

- `Commands.parse_host_control` decodes unified `pause`, `resume`, `next_tick`, `restart [seed]`, `tick [dt]`, `frame ...`, and `settings ...` commands from plain lines or JSON control objects, with classification and wire-name helpers `is_known_control`, `is_step_control`, `is_lifecycle_control`, and `control_name`.
- `Settings` validates declarative schemas (`BoolField`, `IntRangeField`, `EnumField`, `TextField`): `defaults` builds initial entries, `has_field`, `cohort_keys`, and `affects_cohort` query schema metadata, `apply_patch` applies JSON or `key=value` patches (returning `InvalidSettings`, `UnknownField(Str)`, or `InvalidValue(Str)`), `reset_field` restores a single key (or `UnknownField(Str)`) and `reset_all` resets all fields to defaults, `get_bool` / `get_int` / `get_str` read typed values with fallbacks, `dirty_keys`, `dirty_count`, and `is_default` inspect overrides, `compute_cohort` builds normalized cohort keys excluding cosmetic fields, and `encode_schema_json` / `encode_settings_json` / `encode_delta_json` emit canonical JSON.
- `RunEnvelope` encodes `id.run/v1` metadata (`solo_run`, `advance_tick`, `with_paused`, `with_offline`, `with_adjusted`, `provenance_label`, `result_kind_label`, `is_excluded_app`), `app_result` (`solo_points`, `gated_result`, `is_ranked`, `score_plan`, `encode_app_result`, `encode_run_records`, `starter_records`; gating `next_tick_assisted`, `adjusted`, `offline`, and excluding `pool` / `super-backroom-pool` without touching `pool-chemistry`), `wants` subscriptions (`wants_none`, `wants_with_tick`, `has_any_wants`, `encode_wants`), and total `id.snapshot/v1` envelopes (`snapshot_from_meta`, `is_snapshot_for`, `encode_snapshot`, `decode_snapshot`, and `decode_snapshot_for` returning `InvalidSnapshot` on malformed or mismatched-app input).

## Practice campaigns

`Campaign` holds the eight-job practice run that the household calculators
share, such as Concrete Gravel Calc, Paint Plan and Trip Cost. It works on
any model with the flat `game_*` and `prev_*` fields and `has_prev`, and
changes only those fields:

- `started`, `cleared`, `save_prev` and `undone` start a run, end it, fill
  the one-step undo slot and take it back.
- `score_text` is the usual score line.
- `text`, `attach`, `split`, `valid_words`, `from_words` and `restore` save
  the run as one `game ...` line after the calculator's own save and read it
  back, refusing out-of-range numbers.

The app keeps its own jobs, answers, hints and messages.

## Pure games with optional live services

[Trio Drop](https://github.com/developing-today/code/blob/main/pkgs/id/apps/trio-drop/game/Game.roc) keeps movement, score and
snapshots independent of the player. The same guest works without a network.

```roc
import kit.RunEnvelope

run_meta = RunEnvelope.solo_run("trio-drop", 1, 0)
result = RunEnvelope.solo_points(run_meta, 84, Bool.True, "Game over")
records = RunEnvelope.encode_run_records(run_meta, result, [])
expect RunEnvelope.score_plan(run_meta, result) == Offer({ app_id: "trio-drop", metric: "points", cohort: "default", score: 84 })
```

For a variable ruleset, set `settings` and `cohort` on the run before making
the result. Use `Settings.compute_cohort` to omit cosmetic options. Games
with a clock or adjustable rules should carry their actual run lifecycle
into the record, including assistance, offline and adjustment flags.

A native wrapper can match `score_plan` directly. A browser can read
`id.run/v1` records from the existing guest ABI. Both use the same gate.
`Pending` waits for completion. `PrivateOnly` keeps the result local.
`Offer` exposes only the app, metric, cohort and score to a host prompt.
It never grants authority to publish or certifies a score. Check the host's
app allowlist, session, replay status and eligibility independently. Prompt
once on a fresh finish with explicit user consent. Do not submit on render,
replay or restore. A local session identifier must distinguish repeated runs
even when seed and tick match. The host can attach discussion by trusted app
ID without sharing results, player names, inputs or snapshots.

## Exported types and test suites

Each module in [`package.roc`](package.roc) (`[Campaign, Commands, Panel, Settings, RunEnvelope]`) exposes the following public type aliases:

- **`Commands`**: `HostControl : [Pause, Resume, NextTick, Restart(U64), SettingsDelta(Str), Tick(U64), FrameStep({ one : U64, two : U64, steps : U64 }), Unknown]`.
- **`Panel`**: `Data : { app_id : Str, title : Str, lines : List(Str), message : Str, ok : Bool }`, `Action : { id : Str, action : Str, label : Str }`, `Entry : { label : Str, verb : Str, submit : Str, limit : U64, value : Str }`.
- **`Settings`**: `FieldKind : [BoolField(Bool), IntRangeField({ default : I64, min : I64, max : I64 }), EnumField({ default : Str, options : List(Str) }), TextField({ default : Str, max_bytes : U64 })]`, `Field : { key : Str, label : Str, kind : FieldKind, affects_cohort : Bool }`, `SettingValue : [BoolVal(Bool), IntVal(I64), StrVal(Str)]`, `Entry : { key : Str, value : SettingValue }`.
- **`RunEnvelope`**:
  - `Provenance : [Audited, Verified, SelfReported, Offline]`
  - `ResultKind : [Score(U64), Match, Completion, None(Str)]`
  - `RunMeta : { app_id : Str, run_schema : Str, seed : U64, tick : U64, seq : U64, round : U64, paused : Bool, last_step_mode : Str, next_tick_assisted : Bool, adjusted : Bool, offline : Bool, settings : List(Settings.Entry), settings_rev : U64, cohort : Str }`
  - `AppResult : { app_id : Str, result_kind : ResultKind, metric : Str, cohort : Str, provenance : Provenance, leaderboard_eligible : Bool, excluded_reason : Str, players : List(Str), outcome : Str, summary : Str }`
  - `WantsSpec : { time_tick_ms : U64, players : Bool, time_now : Bool, schedule : Bool }`
  - `SnapshotEnvelope : { format : Str, app_id : Str, seed : U64, tick : U64, seq : U64, round : U64, paused : Bool, next_tick_assisted : Bool, adjusted : Bool, offline : Bool, rev : U64, settings_json : Str, payload : Str }`
  - `ScoreOffer : { app_id : Str, metric : Str, cohort : Str, score : U64 }`
  - `ScorePlan : [Pending, PrivateOnly, Offer(ScoreOffer)]`

[`package.roc`](package.roc) depends on [`../id-foundation/package.roc`](../id-foundation/package.roc) and [`../../examples/roc-world/package.roc`](../../examples/roc-world/package.roc), and carries 43 inline `expect` assertions across [`Commands.roc`](Commands.roc) (30), [`RunEnvelope.roc`](RunEnvelope.roc) (9), [`Panel.roc`](Panel.roc) (2), [`Settings.roc`](Settings.roc) (2), and [`Campaign.roc`](Campaign.roc) (0). The consumer package [`tests/package.roc`](tests/package.roc) mounts `kit: "../package.roc"` and `lib: "../../../examples/roc-world/package.roc"` and runs 93 `expect` assertions across [`tests/Consumer.roc`](tests/Consumer.roc) (90) and [`tests/CampaignSave0110z.roc`](tests/CampaignSave0110z.roc) (3) (136 total across package and consumer suites).

## Host ABI & Platform Contract

[`package.roc`](package.roc) declares `package [Campaign, Commands, Panel, Settings, RunEnvelope]` depending only on pure Roc packages (`../../examples/roc-world/package.roc` and `../id-foundation/package.roc`), with zero host FFI exports, zero `roc_fx_*` symbols, and zero runtime capability requirements (`purity = "pure"`, `permissions = []`). Downstream apps embedding `id-app-kit` inherit no extra host surface or capability grants under [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), or the [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governance contract.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
