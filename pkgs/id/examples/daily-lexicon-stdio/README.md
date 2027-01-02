# Daily Lexicon terminal puzzle

Guess the day's five lowercase letters in six tries. `=` means the letter is
correct in that position, `~` means it belongs elsewhere, and `.` means no
remaining copy of that letter. Invalid guesses don't consume a turn.

Launch the existing binary using `python3 run.py` to pick the UTC day
automatically, `python3 run.py --day 1` for a reproducible practice day
(`0`–`18446744073709551615`), or `--binary <path>` to point at a binary
outside `./daily-lexicon`. The bare binary opens practice day `0` and
accepts a bare five-letter `<word>` or `guess <word>`, `day <index>`
(canonical unsigned 64-bit decimal, no leading zeros), `restart`, `look`
(or a blank line), `help`, and `quit` (`BYE daily-lexicon`). A win
replies `SOLVED` and a loss replies `OUT OF GUESSES: <word>`; the board
does not reveal the answer prematurely. The small public bank repeats
every 32 days. Use `save` to copy a portable local `DL1:<day>:<words>`
checkpoint (`-` when no attempts exist, otherwise comma-separated
guesses) and `load <token>` (`restore` enforces a `60`-byte UTF-8 cap
and exact canonical round-trip matching, replying `LOADED DL1` or
`ERROR invalid DL1 checkpoint`). Invalid loads do not change play. The
token contains actual guesses, so keep it private to avoid spoilers.
`share` prints `Share: Daily Lexicon day=<day> <playing|won|lost> <n>/6`
followed by space-separated feedback rows; it doesn't send anything or
prove a score. There is no hosted leaderboard, account, or puzzle download.

Run the pinned native build and actual command transcript through Fleet:
`cd ../id/examples/daily-lexicon-stdio && bash build.sh &&
python3 -B smoke.py ./daily-lexicon` inside `pkgs/id-explorer/starter-tools.nix`.

Use `letters` to read a compact alphabet summary of your submitted guesses
(`LETTERS exact=<...> misplaced=<...> absent=<...> untried=<...>`, using
`-` for empty groups). A stronger mark wins if a letter had different marks
in one or several guesses; this is not a count of copies or a new clue.
Browsing doesn't spend an attempt or alter a checkpoint.

Implemented in [`main.roc`](main.roc) with [`run.py`](run.py),
[`build.sh`](build.sh), and [`smoke.py`](smoke.py) (prints
`ID_DAILY_LEXICON_NATIVE_OK`, `ID_DAILY_LEXICON_CHECKPOINT_OK`, and
`ID_DAILY_LEXICON_LETTERS_OK`). Each `view` frame prints eight lines: header
`DAILY LEXICON day=<day> <playing|won|lost> remaining=<R>`, six attempt rows
(`<word>  <marks>` or `.....  ..... `), and the reply line. Startup prints
`Guess a five-letter word. = exact, ~ misplaced, . absent. Type help.`; other
replies include `MARKS <marks>`, `Round finished. Use restart or day <index>.`,
`Unknown command. Type help.`, `ERROR expected a nonnegative UTC day index`,
`ERROR guess must be five lowercase ASCII letters`, and `ERROR invalid word
bank entry`.

## Host ABI & Platform Contract

- Targets the native `x64musl` and `arm64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  with strict `ID_DISPLAY` validation (`auto` | `alternate` | `primary` | `text`)
  and escape-free stdout framing (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
  `init : U64 -> Model` ignores the host `U64` seed/mode code and always opens UTC day `0`.
- Distinct from the 8-callback Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*`
  exports + `memory`, `plaza_abi_version() -> 1`, plus paired startup profile
  getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14
  `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required exports
  plus 2 optional diagnostic exports `web_error_ptr`/`web_error_len`): the 3-callback
  `roc-stdio` platform omits `layout`, `records`, `wants` (see
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  `snapshot`, and `restore`.
- Type-check the guest with the pinned Roc compiler (`../roc-toolchain.sh` /
  `../../nix/roc-version`) via `roc check main.roc` before running
  `bash build.sh` and `python3 -B smoke.py ./daily-lexicon`.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): `id roc game`, scheduled daily at `07:17 UTC` (`17 7 * * *`) plus manual `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [id-check.yml](../../../../.github/workflows/id-check.yml): `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`) plus manual `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md): flat `r3` Drive patch-series publication and verification contract.
