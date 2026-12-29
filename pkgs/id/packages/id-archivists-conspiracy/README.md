# Archivist's Conspiracy: The Missing Folio

A pure first case (`Case`) for a fictional deduction game. The investigator
reads four witness entries (`Case.evidence`) and assigns Mara, Orin, and Rhea
to unique rooms and objects. Submit a full grid (`Case.submit`); the verifier
returns the first conflicting notebook entry, not the solution. Tests exhaust all 36 complete grids and
verify exactly one is consistent.

This package has no clock, host, saved game, or graph dependency. A
terminal game, additional cases, checkpointing, and ID Graph evidence
remain separate milestones.

`Notebook.save` and `Notebook.load` use a bounded local AC1 token for this
case. Partial hypotheses can be wrong as long as they assign each person,
room, and object at most once. An asserted solve must pass the actual case
verifier. The token uses stable person ordering (`Mara`, `Orin`, `Rhea`) independent of edit order;
verifier. The token uses stable person ordering independent of edit order;
it is not a public proof or a graph record.

## The Misplaced Seal

`Seal` is a second pure case with four people, four places, four objects
and six linked witness facts. Tests visit all 576 complete grids and
verify one solution. The existing Missing Folio and its AC1 notebook
remain separate. The terminal does not offer this second case yet.

The pure Misplaced Seal notebook (`SealNotebook.save` / `SealNotebook.load`) uses a fixed 22-byte AC1:seal checkpoint.
Pairs follow Ivo, Nera, Sol, Tavi; each stores room then object (or -- for an empty row).
Unfinished theories can be wrong, but must not duplicate rooms, objects, or people.
The solved flag requires a valid solution. The Folio format is unchanged.

The Bell at Midnight adds a third pure case. Its four watches are
ordered: witness clues depend on earlier and immediately-next times.
The verifier requires distinct people, watches, and objects and reports
the first violated clue. The package test checks all 576 complete grids.

The pure Bell notebook (`BellNotebook.save` / `BellNotebook.load`) uses its own 22-byte AC1:bell checkpoint, with
watch/object pairs in Edda, Faris, Lio, Uma order. Empty rows use --.
Wrong unfinished theories are allowed; a solved flag requires a valid
grid. Earlier case tokens remain unchanged. Host adoption is separate.

Use `Bell.chronology` to render a player’s hypotheses in watch order.
`BellNotebook.save` and `BellNotebook.load` use their own 22-byte `AC1:bell` checkpoint, with
watch/object pairs in Edda, Faris, Lio, Uma order. Empty rows use `--`.
`Bell` (`Bell.evidence`, `Bell.submit`, `Bell.chronology`) adds a third pure case. Its four watches are
`SealNotebook.save` and `SealNotebook.load` use a fixed 22-byte `AC1:seal` checkpoint.
Pairs follow Ivo, Nera, Sol, Tavi; each stores room then object (or `--` for an empty row).
`Seal` (`Seal.evidence`, `Seal.submit`) is a second pure case with four people, four places, four objects
`Notebook.save` and `Notebook.load` use a bounded 20-byte local `AC1:folio` token for this
This package has no clock, host, saved game, or graph dependency. Additional cases and
bounded local AC1 checkpoints live in this package; host/terminal adoption for the newer
cases and ID Graph evidence remain separate milestones.
`Case` implements the first pure case for a fictional deduction game. The investigator reads
four witness entries (`Case.evidence`) and assigns Mara, Orin, and Rhea to unique rooms and
objects. Submit a full grid via `Case.submit`; the verifier returns the first conflicting
notebook entry (`Contradiction`), not the solution. Tests exhaust all 36 complete grids and
`BellNotebook.save` and `BellNotebook.load` use their own 22-byte `AC1:bell` checkpoint, with watch/object pairs in Edda, Faris, Lio, Uma order. Empty rows use `--`. Wrong unfinished theories are allowed; a solved flag requires a valid grid. Earlier case tokens remain unchanged. Host adoption is separate.
Use `Bell.chronology` to render a player’s hypotheses in watch order. It keeps empty slots visible, rejects ambiguous duplicates and does not verify or expose the puzzle solution.
`Bell` (`Bell.evidence`, `Bell.submit`) adds a third pure case. Its four watches are ordered: witness clues depend on earlier and immediately-next times. The verifier requires distinct people, watches, and objects and reports the first violated clue. The package test checks all 576 complete grids.

## The Bell at Midnight

`SealNotebook.save` and `SealNotebook.load` use a fixed 22-byte `AC1:seal` checkpoint. Pairs follow Ivo, Nera, Sol, Tavi; each stores room then object (or `--` for an empty row). Unfinished theories can be wrong, but must not duplicate rooms, objects, or people. The solved flag requires a valid solution. The Folio format is unchanged.
`Seal` (`Seal.evidence`, `Seal.submit`) is a second pure case with four people, four places, four objects and six linked witness facts. Tests visit all 576 complete grids and verify one solution. The existing Missing Folio and its AC1 notebook remain separate. The terminal does not offer this second case yet.

## The Missing Folio

`Case` (`Case.evidence`, `Case.submit`) is a pure first case. The investigator reads four witness entries and assigns Mara, Orin, and Rhea to unique rooms and objects. Submit a full grid; the verifier returns the first conflicting notebook entry, not the solution. Tests exhaust all 36 complete grids and verify exactly one is consistent.
`Notebook.save` and `Notebook.load` use a bounded local AC1 token for this case. Partial hypotheses can be wrong as long as they assign each person, room, and object at most once. An asserted solve must pass the actual case verifier. The token uses stable person ordering independent of edit order; it is not a public proof or a graph record.
This package has no clock, host, saved-game storage, or graph dependency. A terminal host integration and ID Graph evidence remain separate milestones.
Zero-dependency evidence, deduction verifiers, and local notebook checkpoints for three fictional mystery cases. `package.roc` exposes six modules: `Case` and `Notebook` (The Missing Folio), `Seal` and `SealNotebook` (The Misplaced Seal), and `Bell` and `BellNotebook` (The Bell at Midnight).
Use Bell.chronology to render a player’s hypotheses in watch order.
It keeps empty slots visible, rejects ambiguous duplicates and does not
verify or expose the puzzle solution.

# Archivist's Conspiracy

## Fleet Schedule & CI Governance

- **Fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and recurring fleet cadences.
- **ID CI check workflow**: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks.
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
