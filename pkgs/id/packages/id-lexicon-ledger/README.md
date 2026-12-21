# Lexicon Ledger puzzle core

Read four environmental observations and map four marks to the words in
the lexicon. Assignments are one-to-one. Clear an entry to free its word
for another glyph. Submit to check a completed mapping without revealing
which entries were right. This is an authored fictional language puzzle,
not a translation service, cryptographic exercise, or hosted game.

Numbers 0–3 identify the marks and candidate meanings. State uses 4 for an
unassigned slot. An invalid move leaves the caller's prior state intact.

The legacy journal and submit functions are the Garden edition.
Use journal_for and submit_for together for the Observatory edition,
whose paired marks use another mapping with the same candidate words.
Keep a separate state per edition so guesses in one do not lock another.

A local LL1 checkpoint contains one edition, its four guesses, and the
submitted-solve flag. Loading refuses impossible submitted solves and
invalid or duplicated guesses. A correct unsubmitted guess is still
unconfirmed after loading. Keep separate tokens if saving both editions;
the text is for local practice and is not leaderboard proof.
