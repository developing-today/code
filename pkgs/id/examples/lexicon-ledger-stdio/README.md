# Lexicon Ledger terminal puzzle

Study four clues in the journal and map four fictional marks to the
words in the lexicon. The terminal names the marks A through D so the
game works without special glyphs. Enter journal or words to look them
up. Use set <A-D> <word> and clear <A-D> to change a guess, then submit.
A wrong submission doesn't disclose which guesses were correct, and
you can keep revising. Use garden or observatory to switch editions. Progress stays separate
until you quit. Restart clears only the active journal.

This standalone local puzzle is neither hosted nor registered in the app
catalog. Build through Fleet in pkgs/id-explorer/starter-tools.nix, then
verify the real command transcript with python3 -B smoke.py ./lexicon-ledger.

Use save to print a local LL1 token for the active journal. Load <token>
opens that edition and replaces only its saved guesses, keeping the other
journal's progress. Invalid tokens change neither journal. The token
contains your guesses, so do not share it as a spoiler-free summary.

Use `save all` to copy one LLA1 bundle containing both journals and the
selected edition. `load all <bundle>` restores both only if both
checkpoints are valid. The original `save` and `load <LL1 token>`
continue to work for one journal at a time.
