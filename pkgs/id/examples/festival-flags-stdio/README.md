Festival Flags
==============

Guess the arrangement of four flags using digits 1 through 6. An exact
flag is in the correct place; a misplaced flag is present elsewhere.
Rounds harbor, orchard and summit each allow ten accepted guesses.
Repeated digits are allowed; incorrect input does not use a guess.
The session starts on `harbor`; choose `harbor`, `orchard`, or `summit`,
or type `restart`, `look` (or a blank line), `help`, or `quit`
(`BYE festival-flags`). The terminal only shows `Flags were <digits>`
after a round ends. These are fixed local puzzles, not secure secrets.

On the development shell, run `bash build.sh` then `./festival-flags`,
or verify with `python3 -B smoke.py ./festival-flags` (prints
`ID_FESTIVAL_FLAGS_NATIVE_OK`, `ID_FESTIVAL_FLAGS_HINT_OK`,
`ID_FESTIVAL_FLAGS_CHECKPOINT_OK`, `ID_FESTIVAL_FLAGS_RECORDS_OK`, and
`ID_FESTIVAL_FLAGS_PALETTE_OK`).

Type hint to get one arrangement consistent with public feedback so far.
The suggestion does not use a guess and is not guaranteed to be correct.

Use `checkpoint` to print an `FF1|<round>|<guesses>` token (`-` when no
guesses exist, otherwise up to `10` comma-separated 4-digit guesses).
Paste it with `load|FF1|<round>|<guesses>` (`restore` enforces a
`96`-byte UTF-8 cap on the command line and replies `CHECKPOINT restored`
or `Invalid checkpoint. Current round unchanged.`). The token contains
previous guesses, not the answer or any hint text. Malformed tokens and
moves after a finished round leave the game unchanged.

Type `records` (`RECORDS harbor=<n|-> orchard=<n|-> summit=<n|->
<unassisted|practice>`) to see the fewest guesses in an unassisted win
for each round in this terminal session. A `hint` or checkpoint load
makes the current round `practice`; `restart` returns to `unassisted`
play. Records are not written into checkpoints and are not public rankings.

Type `palette` for flag names (`PALETTE 1 red, 2 gold, 3 green, 4 blue,
5 violet, 6 white.`). You can enter four lowercase names separated by
spaces (up to `96` UTF-8 bytes), for example `red gold red green`. Digit
guesses still work. The board, clues, and checkpoint always use the
matching digits.

Implemented in [`main.roc`](main.roc) with [`build.sh`](build.sh) and
[`smoke.py`](smoke.py).

## Output Frame and Replies

Implemented in [`main.roc`](main.roc):

- `init : U64 -> Model` ignores the host `U64` seed/mode code and starts on
  `harbor` with initial reply `Arrange four flags, using digits 1 through 6 or names from palette.`.
- `view : Model -> Str` emits escape-free newline-delimited frames:
  `FESTIVAL <round>`, the `Mastermind.show` board, an optional
  `Flags were <digits>` line once the round is revealed, and the current reply
  line (or `FESTIVAL <round>` followed by `Round unavailable.` if the round
  state is unavailable).
- Guess and hint replies: accepted guesses reply `Flags placed.`, malformed
  guesses reply `Use four digits from 1 through 6, or four names from palette.`,
  guesses after a finished round reply `Round finished. Choose another or restart.`,
  and `hint` replies `Try <digits>: consistent with the clues so far.`,
  `Hints are only available during a round.`, or `No hint is available.`.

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
  `bash build.sh` and `python3 -B smoke.py ./festival-flags`.

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + manual `workflow_dispatch`)
- Roc game CI check workflow: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + manual `workflow_dispatch`)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
