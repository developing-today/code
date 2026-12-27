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

Before rolling, **U** cycles 1–4 humans and **V** sets CPU difficulty.
Roll with **X**. Navigate with **A/D** and toggle holds with **Z** to
preserve dice across rolls. Preview unspent contracts with **W/S**.
**F** banks the preview, even when it scores zero. Banking 30 or more
pays a +5 vault bonus. The bottom button row ([<] [>] [Hold Z]
[Roll X] [Bank F] [Contract S] [Auto B]) drives nav, hold, roll and
bank by tap/click, no keyboard needed. A new roll resets
the preview to the first available contract and preserves holds.

Easy computers bank their first roll. Normal computers keep matching
dice. Hard computers can instead pursue runs or full houses. **B** plays
one human decision automatically. **C** advances a CPU on manual hosts.
Use **reset** to restart the same seed. Snapshots use the `V4` seed-and-path
encoding in `game/Game.roc` (recomputing scores from the initial seed and
recorded move path; malformed snapshots fall back to `init(0)`).

## Platforms and capabilities

Declared in `app.toml` (`id = "vault-dice"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`):

- Route: `/vault-dice` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/vault-dice-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `{"v":1,"subscribe":[],"requests":[]}`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/vault-dice/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 25 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
