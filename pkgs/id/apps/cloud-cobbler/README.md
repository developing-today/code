# Cloud Cobbler

Reach the red flag in twelve skies. Each crossing awards one star, with an extra star for collecting every sunstone and another for finishing at or below par. There are 36 stars in total. The game waits for your input on every turn.

- `stitch` lays a temporary bridge across the gap immediately east of you. Walk east before the bridge expires four turns later. On a chain of gaps, stitch again for the next one.
- `east` moves one tile. A cloud is safe. A gap without a bridge ends the attempt.
- `shift` switches lanes in the same column after the first sky. Shift only onto a solid tile. Changing lanes releases your stitch.
- `wait` advances one turn. Lightning strikes storm tiles when you enter on every third turn. Wait before entering when the forecast says **Strike next**.
- `undo` rewinds the last action, including a fall. `reset` retries this sky and keeps earlier stars. Attempting more than 48 turns requires an undo or retry.
- `next` banks your stars after reaching the perch. For a higher score, retry before continuing. The twelfth perch shows the final total.

On the text board, @ marks your position, P is the flag, ~ is a gap, = is a bridge, * is a sunstone, # is a wall and ! is a storm. Browser graphics follow the same lane strings and game records. The command field and the Roc stdio host accept the same words. Ask the stdio host for `records` to see both lanes and the ledger.

All three hosts use one pure Roc game. Version 2 snapshots keep a bounded move history for this sky, the stage and the banked star count. Restore replays the moves and rejects a noncanonical result. A version 1 copy remains playable on the introductory sky with its original bridge deadline. Undo becomes available after retrying or moving on, because the older file contains no move history.

## Platforms & Capabilities

Declared in `app.toml` (`id = "cloud-cobbler"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`) and `game/Game.roc` (24 inline `expect` checks):

- **Route:** `/cloud-cobbler` (`[interfaces.web]`, `mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "screen"`, `line_mode = true`
- **Web WASM bundle:** `web/cloud-cobbler-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`)
- **Build scripts:** `program/build.sh`, `web/build.sh`, `stdio/build.sh`
