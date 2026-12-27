# Archivist's Conspiracy: The Missing Folio

In this standalone terminal mystery, the archive's folio has vanished.
Use `clues` and `read <clue>` to collect testimony, `options` for the list
of people, rooms, and objects, and `set <person> <room> <object>` to record
a hypothesis. Use `clear <person>` to revise a conflicting deduction.
`submit` checks the complete grid and names the first contradictory fact
without supplying the answer. `restart` opens a fresh notebook.

Build and verify in Fleet with `bash build.sh` and
`python3 -B smoke.py ./archivists-conspiracy` from this directory using the
ID Explorer starter tooling. The transcript shows a mistaken theory,
revision, and a complete solve. This first case is local; there is no graph or hosted registry integration.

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
