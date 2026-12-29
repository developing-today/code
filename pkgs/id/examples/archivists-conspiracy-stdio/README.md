# Archivist's Conspiracy: The Missing Folio

In this standalone terminal mystery, the archive's folio has vanished.
Use `clues` and `read <clue>` to collect testimony, `options` for the list
of people, rooms (or watches in `bell`), and objects, and
`set <person> <room> <object>` (`set <person> <watch> <object>` in `bell`) to
record a hypothesis. Use `clear <person>` to revise a conflicting deduction.
`submit` checks the complete grid and names the first contradictory fact
without supplying the answer. `restart` opens a fresh notebook for the active
case, `help` prints the active case's command summary, and `quit` exits with
`BYE archivists-conspiracy`.

Build and verify in Fleet with `bash build.sh` and
`python3 -B smoke.py ./archivists-conspiracy` from this directory using the
ID Explorer starter tooling. The transcript shows a mistaken theory,
revision, and a complete solve. This example is local; there is no graph or
hosted registry integration.

Use `save` to copy an AC1 notebook checkpoint. `load <token>` restores
the saved hypotheses, even those that are unfinished or mistaken. A
checkpoint can mark a case closed only when its deductions pass the
case verifier. Invalid checkpoints leave the current notebook unchanged.

Use `cases` to see available investigations. `seal` opens The Misplaced
Seal, a harder four-person case with six witness facts. `folio` returns
to The Missing Folio. Switching keeps each notebook in memory, and
`restart` clears only the active case. Both cases support their own AC1
checkpoints. Select the matching case before loading a token. A checkpoint
for one case cannot replace the other notebook.

Use bell to investigate The Bell at Midnight. Its four chronological
watches replace rooms; options reveals the order. You can switch away
and come back without losing the grid. All three cases support portable saves.
Select the matching case before loading its checkpoint.

In the Bell case, use timeline to read the current hypotheses in watch
order from dawn to midnight. Empty watches stay visible and the view
does not change or validate your notebook.

Use `save all` to copy one ACA1 token for all three notebooks, including
which case is open. Paste `load all <token>` in a fresh session to restore
them together. A damaged or mismatched case leaves every current notebook
unchanged. Individual AC1 saves still work. A bundle contains your
deductions and can spoil the mysteries if shared.

Use `progress` for a spoiler-free overview of all three cases. It shows
the active notebook, how many rows are filled, and which cases are closed.
A full grid marked `review` is ready to submit, not necessarily correct.

## Cases

Use `cases` to list all three investigations:

- `folio` — **The Missing Folio** (3 people).
- `seal` — **The Misplaced Seal** (4 people, six witness facts).
- `bell` — **The Bell at Midnight** (4 people, four chronological watches
  replacing rooms: `dawn`, `midday`, `dusk`, `midnight`; `options` reveals the
  order).

Switching cases keeps each notebook in memory, and `restart` clears only the
active case. In the `bell` case, use `timeline` to read the current hypotheses
in watch order from `dawn` to `midnight`; empty watches stay visible and the
view does not change or validate your notebook.

## Checkpoints and progress

- `save` / `load <token>` — copy or restore a per-case `AC1` notebook
  checkpoint (replies `LOADED AC1` on success or `ERROR invalid AC1 checkpoint`
  on failure). Unfinished or mistaken hypotheses are preserved, and a
  checkpoint can mark a case closed only when its deductions pass the case
  verifier. Select the matching case before loading an `AC1` token; a
  checkpoint for one case cannot replace another notebook, and invalid
  checkpoints leave the current notebook unchanged.
- `save all` / `load all <token>` — copy or restore one `ACA1` bundle
  (`ACA1|<selected>|<folio>|<seal>|<bell>`) covering all three notebooks and
  which case is open (replies `LOADED ACA1` on success or
  `ERROR invalid ACA1 bundle` on failure). The full `load all <token>` command
  is capped at 170 UTF-8 bytes. A damaged or mismatched bundle leaves every
  current notebook unchanged. Bundles contain your deductions and can spoil the
  mysteries if shared.
- `progress` — show a spoiler-free overview of all three cases: the active
  notebook, how many rows are filled (`folio` out of 3, `seal` out of 4, `bell`
  out of 4), and which cases are closed. A full grid marked `review` is ready
  to submit, not necessarily correct.

## Commands, wire formats, and replies

Implemented in [`main.roc`](main.roc):

- **Additional commands**: `help` (prints the active case's command summary) and `quit` (`BYE archivists-conspiracy`). Blank lines leave state unchanged; `cases` lists all three investigations, and `folio` / `seal` / `bell` select the active notebook (`The Missing Folio selected.`, `The Misplaced Seal selected.`, `The Bell at Midnight selected.`).
- **Per-case `options` and `set` syntax**:
  - `folio` (3 rows): `PEOPLE mara orin rhea; ROOMS dock loft gallery; OBJECTS key note ribbon.` (`set <person> <room> <object>`).
  - `seal` (4 rows): `PEOPLE ivo nera sol tavi; ROOMS vault roof archive cellar; OBJECTS lens seal map chalk.` (`set <person> <room> <object>`).
  - `bell` (4 rows): `PEOPLE edda faris lio uma; WATCHES dawn midday dusk midnight; OBJECTS compass quill clapper ledger.` (`set <person> <watch> <object>`).
- **Checkpoints and UTF-8 caps**:
  - Single-case `save` prints `SAVE <token>` (or `ERROR invalid notebook state`); `load <token>` prints `LOADED AC1` or `ERROR invalid AC1 checkpoint`.
  - Bundle `save all` prints `SAVE ALL ACA1|<folio|seal|bell>|<folio_ac1>|<seal_ac1>|<bell_ac1>`. `load all <token>` enforces a `170`-byte UTF-8 cap on the full `load all ...` command line and a `160`-byte UTF-8 cap on `<token>`, replying `LOADED ACA1` or `ERROR invalid ACA1 bundle` (including on bare `load all`).
- **Progress and verification replies**: `progress` prints `PROGRESS active=<folio|seal|bell> folio=<n>/3(<open|review|closed>) seal=<n>/4(<state>) bell=<n>/4(<state>)`. Hypothesis, verification, and inspection replies include `NOTED hypothesis`, `CLEARED hypothesis`, `That room or object is already assigned. Clear the other hypothesis first.` (or `That watch or object ...` in `bell`), `ERROR use a person, room, and object from options.` (or `watch` in `bell`), `CLUES <ids>`, `ERROR unknown clue`, `ERROR unknown person`, `Case closed. Restart to investigate again.`, `Assign each person a distinct room and object.` (or `watch and object` in `bell`), `CONTRADICTION <id>; read that clue again.`, `SOLVED: the witnesses agree with your reconstruction.` (`folio`/`seal`), `SOLVED: the four watches and objects agree.` (`bell`), `ERROR notebook has ambiguous hypotheses` on `timeline`, and `Unknown command. Type help.` on unrecognized input in `seal`/`bell` (`folio` prints the `help` summary).

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the 8-callback Wasm host contracts in
  [`../roc-world/ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)
  (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md)
  (Web Wasm ABI v1): `roc-stdio` omits `layout`, `records`, `wants` (see
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), `snapshot`,
  and `restore`. `init` ignores the host `U64` seed and starts in `FolioCase`.
- Standalone example with no `app.toml` manifest.
- [`smoke.py`](smoke.py) verifies all nine native transcript markers in order:
  `ID_ARCHIVISTS_NATIVE_CASE_OK`, `ID_ARCHIVISTS_NATIVE_NOTEBOOK_OK`,
  `ID_ARCHIVISTS_NATIVE_SEAL_OK`, `ID_ARCHIVISTS_NATIVE_SEAL_RESUME_OK`,
  `ID_ARCHIVISTS_NATIVE_BELL_OK`, `ID_ARCHIVISTS_NATIVE_BELL_RESUME_OK`,
  `ID_ARCHIVISTS_NATIVE_BELL_TIMELINE_OK`, `ID_ARCHIVISTS_NATIVE_BUNDLE_OK`,
  and `ID_ARCHIVISTS_NATIVE_PROGRESS_OK`.

## Scheduled CI coverage

Tracked in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
under the `id` workspace CI workflow
([`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)).
