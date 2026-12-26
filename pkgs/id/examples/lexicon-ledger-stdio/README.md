# Lexicon Ledger terminal puzzle

Study four clues in the journal and map four fictional marks to the
words in the lexicon. The terminal names the marks A through D so the
game works without special glyphs. Enter journal or words to look them
up. Use set <A-D> <word> and clear <A-D> to change a guess, then submit.
A wrong submission doesn't disclose which guesses were correct, and
you can keep revising. Each word can be assigned to at most one mark at a time, all four marks
must be filled before `submit` (`SOLVED: your journal agrees with every
mark.`), and a solved journal rejects further edits until `restart`.
The session starts on `garden`; use `garden` or `observatory` to switch
editions, `look` (`Current ledger.`), `help`, or `quit`
(`BYE lexicon-ledger`). Progress stays separate until you quit.
`restart` clears only the active journal.

This standalone local puzzle is neither hosted nor registered in the app
catalog. Build through Fleet in pkgs/id-explorer/starter-tools.nix, then
verify the real command transcript with python3 -B smoke.py ./lexicon-ledger.

Use `save` to print a local `LL1` token for the active journal. `load <token>`
(replies `LOADED LL1` or `ERROR invalid LL1 checkpoint.`) opens that edition
and replaces only its saved guesses, keeping the other journal's progress.
Invalid tokens change neither journal. The token contains your guesses, so
do not share it as a spoiler-free summary.

Use `save all` to copy one `LLA1|<G|O>|<garden-LL1>|<observatory-LL1>`
bundle containing both journals and the selected edition (`G` or `O`).
`load all <bundle>` enforces an exact `32`-byte UTF-8 length, requires
the garden checkpoint before the observatory checkpoint, and restores
both only if both checkpoints are valid (replies `LOADED LLA1` or
`ERROR invalid LLA1 bundle.`). The original `save` and `load <LL1 token>`
continue to work for one journal at a time.

Implemented in [`main.roc`](main.roc) with [`build.sh`](build.sh) and
[`smoke.py`](smoke.py) (prints `ID_LEXICON_LEDGER_NATIVE_OK`,
`ID_LEXICON_LEDGER_EDITIONS_OK`, `ID_LEXICON_LEDGER_CHECKPOINT_OK`, and
`ID_LEXICON_LEDGER_BUNDLE_OK`).

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1).
