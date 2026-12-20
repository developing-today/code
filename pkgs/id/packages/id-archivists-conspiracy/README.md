# Archivist's Conspiracy: The Missing Folio

A pure first case for a fictional deduction game. The investigator reads
four witness entries and assigns Mara, Orin, and Rhea to unique rooms and
objects. Submit a full grid; the verifier returns the first conflicting
notebook entry, not the solution. Tests exhaust all 36 complete grids and
verify exactly one is consistent.

This package has no clock, host, saved game, or graph dependency. A
terminal game, additional cases, checkpointing, and ID Graph evidence
remain separate milestones.

`Notebook.save` and `Notebook.load` use a bounded local AC1 token for this
case. Partial hypotheses can be wrong as long as they assign each person,
room, and object at most once. An asserted solve must pass the actual case
verifier. The token uses stable person ordering independent of edit order;
it is not a public proof or a graph record.
