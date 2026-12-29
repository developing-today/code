# Cryptogram

A deterministic single-player cryptogram for Plaza targeting `roc-world`,
`roc-web-wasm`, line-oriented `roc-stdio`, and the text-protocol adapters
(`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`). Each deal enciphers a short
public-domain quote with a seeded monoalphabetic substitution in which no
letter stands for itself. Spaces and punctuation stay in place. You decode the
quote by reading each cipher letter as a plain letter; the puzzle is solved
when every cipher letter in the quote is read correctly, and the author is
shown then. Each round has a move budget (`2 × distinct letters + 10`,
shrinking by 2 per level): run out of moves (or `give up`) and the round is
lost, the quote is revealed, and the grade is F. Solving grades S (no hints,
near-par moves) through C. `next` after a finish starts the next, harder
level; `reset`/`retry` replays the same setup.

## Manifest and capabilities

`app.toml` declares `id = "cryptogram"`, `name = "Cryptogram"`,
`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "word"]`,
`[program]` `kind = "roc-world"` / `source = "program/"`,
`route = "/cryptogram"` (`mode = "adapter"`),
`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "text"`, `line_mode = true`,
`wasm_bundle = "web/cryptogram-web.wasm"`, `purity = "pure"`, and
`permissions = []`. `game/Game.roc:456` implements `wants = |_model| "{}"` (no
host subscriptions or capability requests).

## Rules and controls

The same text commands work on every surface. Input is canonicalised first
(trimmed, spaces collapsed, upper-cased; aliases `h`, `u`, `retry`, `quit`,
`X Y`, and `X = Y` are accepted). The view declares a verbatim
`Buttons: hint | undo | new | reset | give up` row while playing and
`Buttons: next | reset | new` once finished; every label works typed as-is.

- `X=Y` or `map X Y`: read cipher letter X as plain letter Y (1 move).
- `X=.` or `clear X`: forget the reading of X (1 move).
- `hint`: fix the first cipher letter, in reading order, that is not yet read
  correctly, clearing any other cipher letter read as that plain letter.
  Capped at 3 per setup and costing 75 points each — the cap and debt are
  kept across `undo`, `reset`, and `new`, so they can never be refunded, and
  hints alone cannot solve a quote. Score can go negative (debt).
- `undo`: take back the last move (costs a move, never refunds hints).
- `reset` / `retry`: start the same puzzle again, keeping level and hint debt.
- `new`: deal the next seed at the same level, keeping hint debt.
- `give up`: lose the round now. `next`: after a finish, advance a level
  (smaller move budget) with a fresh hint allowance. `help` explains.

The key line lists each cipher letter with its reading (`?` when unread) and
how often it appears, most frequent first, as a frequency hint. A `!` marks a
conflict, where one plain letter is used for two cipher letters. There is no
live right-count or live score — that would be a per-letter oracle; mid-round
only the known hint debt is shown, and the full score/grade appear at the
finish. A `DANGER` line warns when 3 or fewer moves remain. Illegal input
(extra words such as `reset junk`, a letter not in the quote, reading a letter
as itself, repeating the current reading, clearing an unread letter, moves
after the finish, inputs over 64 bytes) changes no game state and shows an
explanatory notice instead of failing silently.

## Deal seed

`init(seed)` picks quote `seed % 12` from the table in `game/Game.roc` and
builds the key with a xorshift Fisher-Yates shuffle seeded by
`seed XOR 6364136223846793005`; each fixed point is then swapped with its
successor, which always leaves a derangement. The same seed always deals the
same puzzle.

## State and records

`snapshot` emits JSON `{ version: 1, seed, history, guesses, hints, won }`
plus additive `level`/`moves`/`lost` fields only when non-default, so an idle
snapshot is byte-identical to the legacy form and legacy snapshots still
restore (level 1, moves = history length, not lost). `history` holds canonical
`"map X Y"`, `"clear X"`, or `"hint"` strings and `guesses` is a 26-character
string (`.` for unread, uppercase `A`–`Z` for mapped); the transient notice is
never stored. `restore` verifies the fields, `version == 1`, a clean replay of
every `history` entry, exact `guesses`/`won`, `hints` within the cap and at
least the replayed hint count, and bounded `level`/`moves`; any invalid or
inconsistent snapshot falls back to `init(0)`.

`records` emits JSON with `app_id` (`"cryptogram"`), `seed`, `ciphertext`,
`decoded`, `mapping` (frequency-ordered array of `{ cipher, plain, count, conflict }`,
with `plain` set to `""` when unread), `conflicts`, `mapped_letters`,
`total_letters`, `hints`, `score` (mid-round only the hint debt; full signed
score once finished), `moves`, `moves_left`, `level`, `grade` (`""` until
finished), `author` (`""` until finished), `won`, `lost`, and `app_result`
(`{ app_id: "cryptogram", result_kind: "completion", players: ["player"], outcome: "won" | "lost" | "in_progress", score, summary }`).
The key, the quote, the author, and any right-count stay out of public records
until the round is finished.

## Build and test

From the repository root (remote CI is the supported verification path;
`game/Game.roc` contains 36 `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cryptogram/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cryptogram/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cryptogram/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cryptogram/stdio/build.sh
node pkgs/id/apps/cryptogram/test-web.mjs
```

- `program/build.sh` outputs `program/cryptogram.wasm` and `web/build.sh`
  outputs `web/cryptogram-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
  `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`);
  `web/build.sh` also checks `wasm_size_budget cryptogram cryptogram-web.wasm`.
- `stdio/build.sh` outputs `stdio/cryptogram-stdio` (`--target=x64musl`).
- All three `build.sh` scripts reject any CLI arguments (`exit 2`), and
  `test-web.mjs` throws on unexpected arguments (`process.argv.length !== 2`).
- `test-web.mjs` loads `web/cryptogram-web.wasm` via
  `../../examples/roc-web-wasm/web/runtime.mjs` (`WebWasmApp`), checks each
  seeded deal's derangement against an independent 12-quote oracle, verifies
  quote/author secrecy until won, rejects illegal commands without changing
  state, and asserts snapshot round-trips after accepted moves.

Build outputs (`program/cryptogram.wasm`, `web/cryptogram-web.wasm`, and
`stdio/cryptogram-stdio`) are gitignored. All game rules and transitions live
in `game/Game.roc`; `program/main.roc` and `web/main.roc` expose
`Game.program`, while `stdio/main.roc` exposes `Game.stdio_program`.

## Host ABI & Platform Contracts

Verified line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), and the living host specifications:

- **Host ABI specifications:** Implements the 8-field `Game.program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) at [`game/Game.roc`](game/Game.roc) lines 31–41 for [`roc-world`](../../examples/roc-world/ABI.md) ([`program/main.roc`](program/main.roc) line 8 -> [`platform.roc`](../../examples/roc-world/platform.roc)) and [`roc-web-wasm`](../../examples/roc-web-wasm/ABI.md) ([`web/main.roc`](web/main.roc) line 8 -> [`platform.roc`](../../examples/roc-web-wasm/platform.roc), bundle `web/cryptogram-web.wasm`), plus the 3-field `Game.stdio_program` adapter at lines 42–47 for the native `x64musl` 3-callback [`roc-stdio`](../../examples/roc-stdio/README.md) host ([`stdio/main.roc`](stdio/main.roc) line 8 -> [`platform.roc`](../../examples/roc-stdio/platform.roc), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Wants & capabilities:** [`game/Game.roc`](game/Game.roc) line 456 implements `wants = |_model| "{}"` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).
- **Text-protocol adapters & tests:** The remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the deterministic `text` surface (`line_mode = true`), backed by 36 inline `expect` tests in [`game/Game.roc`](game/Game.roc).
