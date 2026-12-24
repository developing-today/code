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

Use Bell.chronology to render a player’s hypotheses in watch order.
It keeps empty slots visible, rejects ambiguous duplicates and does not
verify or expose the puzzle solution.
