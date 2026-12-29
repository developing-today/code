# Vault Dice

Each seat completes six turns. Roll up to three times per turn and bank
a different contract each time. The highest total wins. Tied leaders draw.

| Contract | Payout                                            |
| -------- | ------------------------------------------------- |
| Sum      | Total of all five dice                            |
| Pairs    | Twice each distinct face appearing at least twice |
| Triple   | Sum plus 8 for three or more matching dice        |
| Run      | 25 for four consecutive faces or 35 for five      |
| House    | 30 for a triple and a separate pair               |
| Crown    | 40 for four matching dice or 50 for five          |

Before rolling, **u** cycles 1–4 humans and **v** sets CPU difficulty.
Roll with **x**. Navigate with **a/d** and toggle holds with **z** to
preserve dice across rolls. Preview unspent contracts with **w/s**.
**f** banks the preview, even when it scores zero — a zero bank wastes
that contract for the game. Banking 30 or more pays a +5 vault bonus.
A new roll resets the preview to the first available contract and
preserves holds. Commands are exact and lowercase: junk, extra
arguments, capitals, or a command that is not valid right now is a
loud `ERROR` notice with no state change.

The last view line is a verbatim, state-aware `Buttons:` row listing
exactly the commands valid right now (for example
`Buttons: u v x b reset` before the first roll, `Buttons: c reset` on
a CPU turn, `Buttons: next reset` when the game is over), so the
default-controls deck and tap/click need no keyboard.

Easy computers bank their first roll. Normal computers keep matching
dice. Hard computers can instead pursue runs or full houses. **b**
plays one human decision automatically, but it is not a free oracle:
each **b** costs 5 grade points. **c** advances a CPU on manual hosts.

Campaign: Level 1 par is 90 and par rises 10 per level. The final
grade (S–F) scores the best human total, minus grade debt, against
par. After the final bank, **next** (or **reset**) starts a new-seed
game keeping the humans/difficulty setup: a win at or above par
raises the level, a win below par repeats it, and a loss or draw
eases it. **reset** before any roll only re-keeps the setup on the
same seed; mid-game **reset** is a forfeit loss — level eases, the
seed changes, and 15 grade points of debt carry into the next game,
so seed-shopping cannot farm a grade. Snapshots use the seed-and-path
encoding in `game/Game.roc`: legacy `V4` snapshots still restore and
default campaign states still encode byte-identically as `V4`, while
`V5` additively carries level/games/forfeits/autos with reachable-state
bounds; malformed or forged snapshots fall back to `init(0)`.

## Platforms and capabilities

Declared in `app.toml` (`id = "vault-dice"`, `name = "Vault Dice"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`, `[program] kind = "roc-world"`, `source = "program/"`):

- Route: `/vault-dice` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/vault-dice-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`game/Game.roc:410-411` defines `wants = |_m| "{}"`; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))

## Tests and builds

Run from the repository root inside the pinned `pkgs/id` Nix development shell (all three build scripts delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh)):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/vault-dice/game/main.roc  # 44 expect checks in game/Game.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/vault-dice/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/vault-dice/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/vault-dice/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program` at `game/Game.roc:28`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program` at `game/Game.roc:28`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  and [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)
  (`Inspect.stdio(Game.program)`) targeting the native `x64musl` 3-callback
  stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity (`app.toml` vs `game/Game.roc`)**: conforms to
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md);
  `app.toml` declares `purity = "pure"` and `permissions = []`, matching
  `wants = |_m| "{}"` at `game/Game.roc:410-411` (checked by the inline `expect`
  at `game/Game.roc:492`, 44 inline `expect` checks total).
