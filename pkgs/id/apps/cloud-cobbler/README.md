# Cloud Cobbler

Cross twelve floating skies to the perch (P). Each sky awards one star for reaching the perch, a second for collecting every sunstone (*) or finishing at or below par, and a third for doing both — 36 stars in a journey, graded at the twelfth perch: S from 33 stars, A from 27, B from 22, C from 17, D from 14, and F below that (every band is reachable; a bare crossing of all twelve skies banks 12). The board always shows a `GOAL:` line, a `DANGER:` line, a `SCORE:` / `GRADE:` line, and a state-aware `Buttons:` row listing the exact command tokens that are live right now, printed verbatim with no brackets — the default-controls deck, the text box and the Quake-style terminal all send precisely what fires. The game waits for your input on every turn; there is no host tick to type.

- `stitch` lays a temporary bridge across the gap (~) immediately east of you. Cross before it dissolves four ticks later; on a chain of gaps, stitch again for the next one. Stitching where there is no gap, or where a bridge already lies, still costs the tick.
- `east` moves one tile. A cloud is safe, a wall (#) blocks you in place, and a gap without a bridge ends the attempt.
- `shift` switches lanes in the same column after the first sky. Shift only onto a solid tile — shifting onto a gap always falls — and changing lanes releases your stitch.
- `wait` advances one turn. Lightning strikes storm tiles (!) when you enter on a strike tick; the DANGER line names the strike residue and the board warns **Thunder next!** The seed sets the storm phase, so different seeds strike on different ticks.
- `hint` gives local, factual advice about the tile east and the other lane (never a solution tape) for 25 debt, charged every time, including repeats. It does not advance the tick.
- Night falls at tick 48 (sooner on later journeys): still crossing then ends the attempt. `undo` rewinds the last action, including a fall, for 25 debt per rewind. `forfeit` (or `quit` / `exit`) mid-sky is recorded as a loss immediately. `reset` retries this sky: free on a fresh sky, otherwise 25 debt (50 after the perch, where retrying is star farming), the storm phase advances so a memorised tape cannot simply be replayed, and a reset after a fall or forfeit eases the retry — par +1 and nightfall +4 per relief step, up to two steps — while capping that sky at two stars, so deliberately falling cannot farm medals. Banked stars, banked score, journey and the whole debt/loss ledger survive every reset, quit and restore; debt is subtracted from the score and keeps eating into future earnings until it is out-earned.
- `next` banks the sky's stars and score after reaching the perch, so the score never drops when you advance. After the twelfth perch, `next` starts a harder journey — tighter pars, earlier nightfall — with stars reset so the 36-star total cannot be farmed; banked score and debt carry over. Journey and banked score saturate at their snapshot bounds (99 and 534600) rather than overflowing into a save that rejects itself.

Commands are exact tokens, case-insensitive with surrounding whitespace trimmed: `EAST` and `right` are the same move as `east`, and single-letter aliases (`s`/`d`/`a`/`w`/`h`/`u`/`n`/`r`) work in the terminal. Anything else — bracketed labels like `[east]`, punctuation junk like `east!` or `e-a-s-t`, multi-word phrases, `tick` — is rejected with an `ERROR:` line on the board, `ok: 0` in `records`, and no change to tick, tape, score or ledger. Inapplicable commands (`next` before the perch, `undo` with nothing to undo, `shift` on the one-lane first sky, `forfeit` on a fresh sky, moving/hinting after a fall or perch) ERROR the same way. Only the tokens in the current `Buttons:` row are guaranteed live; `undo` appears only with a tape to rewind and `forfeit` only once an attempt is under way.

On the text board, @ marks your position, P is the perch, ~ is a gap, = is a bridge, * is a sunstone, # is a wall and ! is a storm. Browser graphics follow the same lane strings and game records. Ask the stdio host for `records` to see both lanes, the ledger (debt, losses, attempts, relief), the grade and the live buttons; it answers `ERROR ...` for rejected commands, `help` lists the verbs, and `quit` mid-sky records the forfeit before saying bye.

All hosts use one pure Roc game. Snapshots are replay-canonical and legacy shapes are preserved byte-identically while the ledger is clean: version 2 keeps a bounded move history for this sky, the stage and the banked star count, and restore replays the moves and rejects a noncanonical result or a star count no journey could have banked by that sky. Version 3 additionally carries banked score, journey, storm phase and any pending notice. Version 4 is additive: it carries the debt/loss/attempt/relief ledger and a forfeit flag (a forfeit is not on the move tape), and it preserves a version-1 position that has a pending notice or debt instead of dropping it back to the start. A version 1 copy remains playable on the introductory sky with its original bridge deadline, provided it is internally consistent; undo becomes available after retrying or moving on, because the older file contains no move history. The idle first sky still snapshots in the original version 1 form. Every forged field is bounds-checked before any arithmetic uses it, and ledger combinations no real play can produce (free relief, an unpaid hint notice, a forfeit with no recorded loss) are rejected.

## Platforms & Capabilities

Declared in `app.toml` (`id = "cloud-cobbler"`, `name = "Cloud Cobbler"`, `version = "0.1.0"`, `primary_genre = "platformer"`, `genres = ["platformer", "puzzle"]`, `[program]` `kind = "roc-world"`, `source = "program/"`) and `game/Game.roc` (78 inline `expect` checks):

- **Route:** `/cloud-cobbler` (`[interfaces.web]`, `mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "screen"`, `line_mode = true`
- **Web WASM bundle:** `web/cloud-cobbler-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `game/Game.roc:630`)
- **Build scripts:** `program/build.sh`, `web/build.sh`, `stdio/build.sh`

Run tests and platform builds from the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cloud-cobbler/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cloud-cobbler/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cloud-cobbler/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cloud-cobbler/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (custom `{ init, update, view }` wrapper over `Game.program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & Capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol))**:
  [`game/Game.roc`](game/Game.roc) (lines 629–630) implements `wants = |_model| "{}"`,
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).
