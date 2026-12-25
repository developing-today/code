# Cloud Cobbler

Cross twelve floating skies to the perch (P). Each sky awards one star for reaching the perch, a second for collecting every sunstone (*) or finishing at or below par, and a third for doing both — 36 stars in a journey, graded S/A/B/C/D at the twelfth perch. The board always shows a `GOAL:` line, a `DANGER:` line, and a state-aware `Buttons: [...]` row listing only commands that are live right now; the button deck, the text box and the terminal all drive the same verbs. The game waits for your input on every turn.

- `stitch` lays a temporary bridge across the gap (~) immediately east of you. Cross before it dissolves four ticks later; on a chain of gaps, stitch again for the next one. Stitching where there is no gap, or where a bridge already lies, still costs the tick.
- `east` moves one tile. A cloud is safe, a wall (#) blocks you in place, and a gap without a bridge ends the attempt.
- `shift` switches lanes in the same column after the first sky. Shift only onto a solid tile — shifting onto a gap always falls — and changing lanes releases your stitch.
- `wait` advances one turn. Lightning strikes storm tiles (!) when you enter on a strike tick; the DANGER line names the strike residue and the board warns **Thunder next!** The seed sets the storm phase, so different seeds strike on different ticks.
- Night falls at tick 48 (sooner on later journeys): still crossing then ends the attempt. `undo` rewinds the last action, including a fall; `reset` retries this sky, keeping banked stars, banked score, journey and storm phase.
- `next` banks the sky's stars and score after reaching the perch, so the score never drops when you advance. Retry before continuing for a better tally. After the twelfth perch, `next` starts a harder journey — tighter pars, earlier nightfall — with stars reset so the 36-star total cannot be farmed; banked score carries over.

Commands are canonicalised before they reach the tape: case, brackets and aliases collapse to one verb, so `EAST`, `[D east]`, `East` and `right` are the same move, and `Retry` / `Switch lane` / `Next sky` match their buttons. A command that cannot apply — unknown word, `next` before the perch, `undo` with nothing to undo, `shift` on the one-lane first sky, moving after a fall — is rejected with a notice on the board and in `records`, without advancing the tick.

On the text board, @ marks your position, P is the perch, ~ is a gap, = is a bridge, * is a sunstone, # is a wall and ! is a storm. Browser graphics follow the same lane strings and game records. Ask the stdio host for `records` to see both lanes, the ledger, the grade and the live buttons; it answers `NOTICE ...` for rejected commands and `help` lists the verbs.

All hosts use one pure Roc game. Snapshots are replay-canonical: version 2 keeps a bounded move history for this sky, the stage and the banked star count, and restore replays the moves and rejects a noncanonical result or a star count no journey could have banked by that sky. Version 3 additionally carries banked score, journey, storm phase and any pending notice. A version 1 copy remains playable on the introductory sky with its original bridge deadline, provided it is internally consistent; undo becomes available after retrying or moving on, because the older file contains no move history. The idle first sky still snapshots in the original version 1 form.

## Platforms & Capabilities

Declared in `app.toml` (`id = "cloud-cobbler"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`) and `game/Game.roc` (49 inline `expect` checks):

- **Route:** `/cloud-cobbler` (`[interfaces.web]`, `mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "screen"`, `line_mode = true`
- **Web WASM bundle:** `web/cloud-cobbler-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`)
- **Build scripts:** `program/build.sh`, `web/build.sh`, `stdio/build.sh`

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
