# Archivist's Conspiracy

Zero-dependency evidence, deduction verifiers, and local notebook checkpoints
for three fictional mystery cases. [`package.roc`](package.roc) exposes six
modules: `Case` and `Notebook` (The Missing Folio), `Seal` and `SealNotebook`
(The Misplaced Seal), and `Bell` and `BellNotebook` (The Bell at Midnight).

This package has no clock, host, saved-game storage, or graph dependency.
Host/terminal adoption for the newer cases and ID Graph evidence remain
separate milestones.

## The Missing Folio (`Case`, `Notebook`)

`Case` (`Case.evidence`, `Case.submit`) implements the first pure case. The
investigator reads four witness entries (`Case.evidence : List(Evidence)`) and
assigns `Mara`, `Orin`, and `Rhea` to unique rooms and objects. Submit a full
grid via `Case.submit : List(Assignment) -> Try({}, Failure)`; the verifier
returns the first conflicting clue (`Contradiction(Str)`) or `IncompleteGrid`,
not the solution. Tests exhaust all 36 complete grids and verify exactly one
is consistent.

- **Exported `Case` types**:
  - `Person := [Mara, Orin, Rhea].{}`
  - `Room := [Dock, Loft, Gallery].{}`
  - `Object := [Key, Note, Ribbon].{}`
  - `Assignment := { person : Person, room : Room, item : Object }.`
  - `Evidence := { id : Str, text : Str }.`
  - `Failure := [IncompleteGrid, Contradiction(Str)].`
- **`Notebook`** (`Notebook.save : Snapshot -> Try(Str, Failure)`,
  `Notebook.load : Str -> Try(Snapshot, Failure)`) uses a bounded 20-byte
  local `AC1:folio` checkpoint token. Partial hypotheses can be wrong as long
  as they assign each person, room, and object at most once; an asserted solve
  must pass `Case.submit`. The token uses stable person ordering (`Mara`,
  `Orin`, `Rhea`) independent of edit order and is not a public proof or graph
  record.
  - Exported types: `Snapshot := { rows : List(Case.Assignment), solved : Bool }.`,
    `Failure := [Invalid].`

## The Misplaced Seal (`Seal`, `SealNotebook`)

`Seal` (`Seal.evidence : List(Case.Evidence)`,
`Seal.submit : List(Assignment) -> Try({}, Failure)`) is a second pure case
with four people, four rooms, four objects, and six linked witness facts.
Tests visit all 576 complete grids and verify one solution.

- **Exported `Seal` types**:
  - `Person := [Ivo, Nera, Sol, Tavi].`
  - `Room := [Vault, Roof, Archive, Cellar].`
  - `Object := [Lens, SealStamp, Map, Chalk].`
  - `Assignment := { person : Person, room : Room, item : Object }.`
  - `Failure := [IncompleteGrid, Contradiction(Str)].`
- **`SealNotebook`** (`SealNotebook.save : Snapshot -> Try(Str, Failure)`,
  `SealNotebook.load : Str -> Try(Snapshot, Failure)`) uses a fixed 22-byte
  `AC1:seal` checkpoint. Pairs follow `Ivo`, `Nera`, `Sol`, `Tavi`; each
  stores room then object (or `--` for an empty row). Unfinished theories can
  be wrong without duplicating people, rooms, or objects; `solved: Bool.True`
  requires a valid solution.
  - Exported types: `Snapshot := { rows : List(Seal.Assignment), solved : Bool }.`,
    `Failure := [Invalid].`

## The Bell at Midnight (`Bell`, `BellNotebook`)

`Bell` (`Bell.evidence : List(Case.Evidence)`,
`Bell.submit : List(Assignment) -> Try({}, Failure)`,
`Bell.chronology : List(Assignment) -> Try(List(Entry), Failure)`) adds a
third pure case whose four watches are ordered: witness clues depend on
earlier and immediately-next watches. `Bell.chronology` renders a player's
hypotheses in watch order, keeps empty slots visible, rejects ambiguous
duplicates, and neither verifies nor exposes the solution. The package test
checks all 576 complete grids.

- **Exported `Bell` types**:
  - `Person := [Edda, Faris, Lio, Uma].`
  - `Watch := [Dawn, Midday, Dusk, Midnight].`
  - `Object := [Compass, Quill, BellClapper, Ledger].`
  - `Assignment := { person : Person, watch : Watch, item : Object }.`
  - `Failure := [IncompleteGrid, Contradiction(Str)].`
  - `Entry := { watch : Watch, hypotheses : List(Assignment) }.`
- **`BellNotebook`** (`BellNotebook.save : Snapshot -> Try(Str, Failure)`,
  `BellNotebook.load : Str -> Try(Snapshot, Failure)`) uses its own 22-byte
  `AC1:bell` checkpoint with watch/object pairs in `Edda`, `Faris`, `Lio`,
  `Uma` order (`--` for empty rows).
  - Exported types: `Snapshot := { rows : List(Bell.Assignment), solved : Bool }.`,
    `Failure := [Invalid].`

## Manifest and consumer tests

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-archivists-conspiracy/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-archivists-conspiracy/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-archivists-conspiracy/tests/package.roc
```

- [`package.roc`](package.roc) — exports `[Case, Notebook, Seal, SealNotebook, Bell, BellNotebook]` with zero package dependencies (`0` inline `expect` assertions across all six library modules).
- [`tests/package.roc`](tests/package.roc) — mounts `deduction: "../package.roc"` and runs 43 consumer `expect`s across six suites:
  - [`tests/Consumer.roc`](tests/Consumer.roc) (7 `expect`s)
  - [`tests/NotebookConsumer.roc`](tests/NotebookConsumer.roc) (6 `expect`s)
  - [`tests/SealConsumer.roc`](tests/SealConsumer.roc) (7 `expect`s)
  - [`tests/SealNotebookConsumer.roc`](tests/SealNotebookConsumer.roc) (6 `expect`s)
  - [`tests/BellConsumer.roc`](tests/BellConsumer.roc) (11 `expect`s)
  - [`tests/BellNotebookConsumer.roc`](tests/BellNotebookConsumer.roc) (6 `expect`s)

## Host ABI & Platform Contract

- **Pure Roc library**: [`package.roc`](package.roc) declares `package [Case, Notebook, Seal, SealNotebook, Bell, BellNotebook] {}` with zero host dependencies and no `app.toml` manifest.
- **Platform & capability boundary**: This library does not bind a host platform or request runtime capabilities; host adapters that embed it are governed by [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)), [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), and [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Fleet Schedule & CI Governance

- **Fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and recurring fleet cadences.
- **ID CI check workflow**: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, `41 8 * * *`, daily `08:41 UTC` + `workflow_dispatch`, `5`–`60` minute per-job timeouts) — repository CI workflow covering `pkgs/id` checks.
- **Roc game CI workflow**: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, `17 7 * * *`, daily `07:17 UTC` + `workflow_dispatch`, `5`–`180` minute per-job timeouts) — repository CI workflow exercising Roc game apps and shared packages.
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
