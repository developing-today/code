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

## Output Frame and Replies

Implemented in [`main.roc`](main.roc):

- `init : U64 -> Model` ignores the host `U64` seed/mode code and starts on
  `Garden` with initial reply `Read the journal, then map each mark to a word. Type help.`.
- `view : Model -> Str` emits three newline-delimited plain-text lines:
  `LEXICON LEDGER <reading|solved>` (or `LEXICON LEDGER Observatory <reading|solved>`),
  the mark assignments `A=<word|-> B=<word|-> C=<word|-> D=<word|->`, and the
  current reply line.
- Command and error replies: edition selection replies `Garden journal selected.`,
  `Observatory journal selected.`, or `Switched journals; prior progress kept.`;
  `set` / `clear` reply `Noted.` / `Cleared.`, `ERROR use a mark A-D and a word from words.`,
  or `ERROR use a mark A-D.`; ledger failures reply
  `That word is already assigned. Clear the other mark first.`,
  `Assign all four marks first.`, `Not quite. Revisit the journal.`,
  `This journal is solved. Restart to play again.`, or
  `ERROR invalid ledger command.`; `save` / `save all` snapshot failures reply
  `ERROR invalid ledger state.`; blank lines leave state unchanged; unknown
  input replies `Unknown command. Type help.`.

## Host ABI & Platform Contract

- Targets the native `x64musl` and `arm64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  with strict `ID_DISPLAY` validation (`auto` | `alternate` | `primary` | `text`)
  and escape-free stdout framing (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the 8-callback Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*`
  exports + linear `memory`, `plaza_abi_version() -> 1`, plus paired profile
  getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14
  `web_*` exports + `memory`, `web_abi_version() -> 1`): `roc-stdio` omits
  `layout`, `records`, `wants` (see
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), `snapshot`,
  and `restore`.
- Type-check the guest with the pinned Roc compiler (`../roc-toolchain.sh` /
  `../../nix/roc-version`) via `roc check main.roc` before running
  `bash build.sh` and `python3 -B smoke.py ./lexicon-ledger`.

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + manual `workflow_dispatch`)
- Roc game CI check workflow: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + manual `workflow_dispatch`)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
