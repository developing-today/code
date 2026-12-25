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

Declared in `app.toml` (`id = "vault-dice"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`):

- Route: `/vault-dice` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/vault-dice-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `{}`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/vault-dice/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 44 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
