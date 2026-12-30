# Archivist's Conspiracy

A pure-Roc 3-case forensic deduction mystery (_Obra Dinn_ / _Golden Idol_-inspired) built on `pkgs/id/packages/id-archivists-conspiracy/` across all 8 ID platforms.

## Cases

| #   | Slug    | Title                | Engine Modules         | Grid                                                                      |
| --- | ------- | -------------------- | ---------------------- | ------------------------------------------------------------------------- |
| 1   | `folio` | The Missing Folio    | `Case`, `Notebook`     | 3 people (Mara, Orin, Rhea) x 3 rooms x 3 objects, 4 clues                |
| 2   | `bell`  | The Bell at Midnight | `Bell`, `BellNotebook` | 4 people (Edda, Faris, Lio, Uma) x 4 ordered watches x 4 objects, 6 clues |
| 3   | `seal`  | The Misplaced Seal   | `Seal`, `SealNotebook` | 4 people (Ivo, Nera, Sol, Tavi) x 4 rooms x 4 objects, 6 clues            |

## Multi-Host BBS Fit

Pure, zero-I/O, escape-free ASCII (`0x1B`-free, <= 78 cols) line-mode design supporting:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` + `program/build.sh` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` + `stdio/build.sh` — `roc-stdio` native line-mode host entrypoint (`Game.stdio_program`, with `"records"` toggle).

## Manifest & Capabilities

`app.toml` declares app ID `archivists-conspiracy` (`name = "Archivist's Conspiracy"`, `version = "0.1.0"`, `primary_genre = "deduction"`, `genres = ["deduction", "mystery", "puzzle"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/archivists-conspiracy` (`mode = "adapter"`, `wasm_bundle = "web/archivists-conspiracy-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = ["graph", "graph.read"]` across all 8 declared platforms.

`game/Game.roc` emits the empty `wants` document `{}` (`wants = |_m| "{}"`).

## Controls

| Command                                         | Effect                                                                                                              |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `case 1\|2\|3` (`folio`, `bell`, `seal`)        | Switch active case (all 3 notebooks persist in memory)                                                              |
| `cases` / `progress`                            | Spoiler-free archive overview (`open` / `review` / `solved`)                                                        |
| `clues` / `evidence`                            | Witness dossier for the active case (seed-rotated order)                                                            |
| `read <id>` / `clue <id>`                       | Read a specific witness entry and mark it inspected                                                                 |
| `inspect <target>` / `witness <p>` / `room <r>` | Inspect clue, witness, or room/watch and cite related clues                                                         |
| `rooms` / `watches`                             | Room/watch occupancy board                                                                                          |
| `timeline` / `chronology`                       | Case 2 watch-order chronology via `Bell.chronology`                                                                 |
| `options` / `cast` / `roster`                   | Valid people, rooms/watches, and objects for the active case                                                        |
| `set <person> <room\|watch> <object>`           | Record or revise a unique hypothesis row                                                                            |
| `clear <person>`                                | Remove a person's hypothesis row                                                                                    |
| `undo`                                          | Revert last edit (`set`, `clear`, `restart`, or `load`) in active case                                              |
| `hint`                                          | Non-spoiling contradiction hint (flags conflicting placed rows or next unread clue)                                 |
| `submit` / `check` / `accuse`                   | Verify complete grid; incomplete grids name the missing people, contradictions name the first contradicting clue ID |
| `next`                                          | Advance to the next unsolved case; after all 3 are solved, open a fresh archive at seed + 1 (wrapping)              |
| `save` / `load <AC1:case:...:flag>`             | Pure per-case engine AC1 notebook checkpoint                                                                        |
| `graph` / `records`                             | Toggle `id.archivists-conspiracy/v1:...` triples or raw JSON export                                                 |
| `seed <0..999999>`                              | Re-open archive with a deterministic dossier seed                                                                   |
| `restart` / `reset`                             | Clear active case notebook (undoable) / reset entire archive                                                        |
| `help` / `?` / `board` / `status`               | Toggle help or return to active deduction desk                                                                      |

Short object aliases accepted: `clapper` (`BellClapper`), `stamp` (`SealStamp`).

Every screen carries a live header (cases solved x/3, score, rows filled/required for the active case, clues inspected, attempts, hints) and a declared button row (`[Clues clues][Hint hint] [Submit submit][Undo undo] [Cases cases][Help help]`, 76 cols). Score is derived from existing state: +1000 per case solved, +10 per distinct clue inspected (re-reads cannot farm), −25 per hint, −50 per submit beyond one clean submit per case, floored at 0. Solving a case prompts `next` for the following case; solving all 3 shows a `CONSPIRACY SOLVED!` banner with a final grade (S ≥ 3000, A ≥ 2700, B ≥ 2200, else C), and `next` then starts the seed + 1 archive.

## Export & Save Schemas

### `records` JSON

Single-line JSON object containing:

- `app_id`: `"archivists-conspiracy"`
- `seed`, `dossier`, `active_case`, `cases_solved`, `total_cases` (`3`), `attempts`, `hints_used`, `inspected_count`, `outcome` (`"playing"` / `"won"`), `score`
- `case_tokens`: `{ "folio": "AC1:folio:...", "bell": "AC1:bell:...", "seal": "AC1:seal:..." }`
- `graph_records`: `{ "subject", "predicate", "object" }` triples under `id.archivists-conspiracy/v1:` for archive status, case tokens/solves, inspected evidence, and recorded deductions
- `app_result`: standard completion block (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` emits `AC1:<seed>:<count>:<semicolon_separated_commands>`.
`restore` validates the `AC1` header (splitting only the first 3 colons so `load AC1:case:...` commands round-trip losslessly), canonical decimal `seed < 1000000` and `count <= 2000`, replays every command from `init(seed)`, and checks `snapshot(replayed) == raw`. Any malformed or tampered input (including raw single-case `AC1:folio:...` tokens) falls back cleanly to `init(0)`.

## Verification

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/archivists-conspiracy/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/archivists-conspiracy/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/archivists-conspiracy/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/archivists-conspiracy/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/archivists-conspiracy/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/archivists-conspiracy/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/archivists-conspiracy/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app archivists-conspiracy
```

- `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`.
- `roc test pkgs/id/apps/archivists-conspiracy/game/main.roc` runs the 40 inline `expect` checks in `game/Game.roc`.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, 8-field record at `game/Game.roc:62-72`) targeting the
  Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio
  platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc:1602-1603` unconditionally returns
  `"{}"` (zero live subscriptions or capability requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md));
  note the manifest-vs-code discrepancy that `app.toml` declares
  `purity = "pure"` alongside `permissions = ["graph", "graph.read"]` even
  though the guest emits no runtime `graph` requests (exporting triples via
  `records` instead).
