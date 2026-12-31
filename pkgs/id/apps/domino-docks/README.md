# Domino Docks

Choose two edge-adjacent crates and claim them with a single domino. Each crate pays its face value, and matching colors earn four extra points. Screen brackets show the selected pair and the preview below the board gives its value; the `DANGER` line warns qualitatively when playing the selection would leave the next seat a rich pair (10 or more), without doing the reply arithmetic for you. The header names the round, phase (Opening, Mid-dock, Closing dock, Endgame) and the pairs and crates left, and the line under the scores names the leader and the last domino taken, so the squeeze tightens visibly as the dock empties.

Seat A claims first and often takes an extra domino, so the later docks start with harbour credit — B +2, C +4, D +8 in round 1 — instead of A winning almost every even match. W and S jump eight choices at a time. A and D wrap around the legal pairs one by one. Every move removes two crates. Isolated crates stay on the dock when the last pair disappears. The richest dock wins, with a draw for a shared lead, and dock A earns an S–F grade from the margin (S also needs at most one hint).

The seed shifts the cargo layout. Easy takes a seeded legal placement. Normal seeks the biggest immediate return. Hard also looks ahead to reduce the best pair available to the next player.

## Controls

Four seats share a board. Before the first move, U cycles the number of humans from one through four. Humans take A first, then B, C and D. V cycles the computer level. A/D cycle legal moves, W/S skip eight, and X plays the selection. H (`hint`) jumps to the richest pair, but only three hints per seat per round and each costs 2 points of debt against that dock. B (`auto`) and C (`cpu`) advance a CPU seat only — they never play a human seat for you, on hosts without automatic play.

`reset` opens a fresh dock (the seed advances, so a known layout cannot be farmed) while keeping the configured seats, level and round — and any spent hints and hint debt. After a finished match, `next` starts the next round on a fresh dock: rival harbour credit rises by 1 (capped at +3 over round 1), hints refill and debt settles. With one human the result is called as `YOU WIN`, `YOU LOSE` or `DRAW`, with dock A's grade.

Invalid commands — unknown words, two commands at once, `next` mid-match, setup changes after move 1, `auto` on a human seat, a fourth hint — change nothing and answer with a loud `NOTICE` line saying why.

The pure Roc world drives the browser, program and stdio hosts. Snapshots store settings, the cursor and an ordered list of legal move indices; round, hint counts and hint debt ride in an additive checksummed suffix, and a round-1 hint-free snapshot is byte-identical to the legacy format, which still restores. Restore replays those moves and checks that the snapshot is canonical, so forged fields fail. Invalid data starts a fresh game.

## Host ABI & Platform Contracts

`app.toml` declares `id = "domino-docks"`, `name = "Domino Docks"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/domino-docks"`, and `[platforms]` supporting `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/domino-docks-web.wasm"`, `purity = "pure"`, `permissions = []`).

- **Host ABI & WANTS Protocol**: `game/Game.roc` exports `program` conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md), with `game/Game.roc:455-456` declaring `wants = |_m| "{}"` (matching `purity = "pure"`, `permissions = []`) and 15 inline `expect` checks.
- **Adapter Bindings**: `program/main.roc` and `web/main.roc` both export `program = Game.program`, while `stdio/main.roc` exports `program = Inspect.stdio(Game.program)`. Each `build.sh` delegates to `pkgs/id/scripts/build-midway.sh`.

Run from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/domino-docks/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/domino-docks/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/domino-docks/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/domino-docks/stdio/build.sh
```

Word/button controls (`left/right/up/down/play/hint/auto/cpu/humans/level/next/reset`) mirror WASD/X/H/B/C/U/V/N in any case, bracketed or not, so the button deck, text box and Quake terminal all drive the same moves. The `Buttons:` row in the view only declares lower-case labels that work in the current state: setup adds `[humans] [level]`, a CPU turn offers `[cpu] [reset]`, an exhausted hint allowance drops `[hint]`, and a finished match offers `[next] [reset]`.
