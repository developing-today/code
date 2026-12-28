# Riichi Mahjong

Pure-Roc 8-platform **Riichi Mahjong** (`kind = "roc-world"`, route `/riichi-mahjong`) with provably fair SHA-256 wall commitments (via `id-hash`), deterministic deals (via `id-rng`), 100,000-point table conservation, and a solvable-by-construction **Shanghai Solitaire** mode.

## Modes

1. **Riichi Mode** (`mode riichi`, default)
   - 4 seats: `East` (human), `South`, `West`, `North` (deterministic AI).
   - 136-tile wall: Man (`1m`-`9m`), Pin (`1p`-`9p`), Sou (`1s`-`9s`), Winds (`Ew`, `Sw`, `Ww`, `Nw`), Dragons (`Wh`, `Gr`, `Rd`), 4 copies each.
   - **SHA-256 wall commitment**: emitted before the first draw (`Sha256.hash_str("${wall_salt}|${wall_tiles}")`) and revealed at round end for provable fairness (`verify`).
   - 4-meld + pair & Chiitoitsu tenpai/win checker with yaku scoring: Riichi, Menzen Tsumo, Tanyao, Yakuhai, Pinfu, Toitoi, Chiitoitsu, Honitsu, Chinitsu, Iipeiko, and Dora.
   - Exact han/fu -> points transfer conserving 100,000 total table points across all 4 seats and the riichi pot (including exhaustive draw Ryukyoku).
2. **Shanghai Solitaire Mode** (`mode shanghai`)
   - 3-layer turtle layout (36 tiles, 18 matching pairs), built by reverse-peeling free slots so every seed is solvable.
   - Free-tile rule: uncovered from above and open on the left or right side.
   - Supports `pair <id1> <id2>`, `hint`, and `undo`.

## Commands

| Command                         | Action                                                       |
| ------------------------------- | ------------------------------------------------------------ |
| `draw` / `d`                    | Draw next tile from the live wall                            |
| `discard <n\|code>`             | Discard tile by 1-based hand index or code (e.g. `1m`, `ew`) |
| `pon` / `chi [low]`             | Claim an AI discard to open a meld                           |
| `riichi`                        | Pending Riichi: next discard must keep tenpai, then -1000 to pot (again cancels). AI seats also riichi/ron — dealing in costs points; `next` only after round over |
| `tsumo` / `ron`                 | Declare a winning hand (requires at least 1 yaku)            |
| `pass` / `p`                    | Pass on a claim offer and continue AI turns                  |
| `hand` / `discards`             | Inspect closed hand/waits or all 4 discard rivers            |
| `wall` / `verify`               | Inspect wall status and verify SHA-256 wall commitment       |
| `next`                          | Deal the next round while keeping conserved points           |
| `mode shanghai` / `mode riichi` | Switch between Shanghai Solitaire and Riichi mode            |
| `pair <id1> <id2>`              | Remove a matching free pair in Shanghai mode                 |
| `hint` / `undo`                 | Show a free matching pair or undo last removal               |
| `seed <n>` / `reset`            | Start a deterministic table with seed `<n>` or reset         |
| `board` / `help` / `records`    | Show main table, help, or toggle JSON records (`stdio`)      |

## Persistence & Records

- **Snapshots**: canonical versioned format `RM1:<seed>:<count>:<tape>` (`restore` falls back cleanly to `init(0)` on any malformed input).
- **Records JSON**: includes `"app_result"` (`"result_kind":"completion"`), `"mode"`, `"wall_commit"`, `"points_conserved"`, `"score"`, and `"shanghai_cleared"`.
- **Views**: escape-free ASCII (`0x1B`-free, <= 78 columns).

## Architecture (8-file layout)

- `app.toml` — manifest (`id = "riichi-mahjong"`, `version = "0.1.0"`, route `/riichi-mahjong`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/riichi-mahjong-web.wasm"`, `purity = "pure"`, `permissions = []`) declaring all 8 supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`
- `game/main.roc` — pure package declaring `id-hash` and `id-rng`
- `game/Game.roc` — game state, Riichi rules, SHA-256 wall commit, AI, Shanghai mode, views, JSON records, `RM1` snapshots, and 34 `expect` tests
- `program/main.roc` — `roc-world` entrypoint
- `web/main.roc` & `web/build.sh` — `roc-web-wasm` entrypoint and build script
- `stdio/main.roc` — `roc-stdio` entrypoint (with `"records"` JSON toggle)
- `README.md` — this guide

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/riichi-mahjong/game/main.roc
roc check pkgs/id/apps/riichi-mahjong/program/main.roc
roc check pkgs/id/apps/riichi-mahjong/web/main.roc
roc check pkgs/id/apps/riichi-mahjong/stdio/main.roc
python3 pkgs/id/scripts/roc_app_census.py --check --app riichi-mahjong
```

## Solo play (2026-12-24)

`cpu` plays the seat on turn (own hand + public info only), `hint` advises the seat on turn privately, `next`/`rematch` starts a new match after the end. A declared button row in the view drives the default-controls deck, text box, and Quake terminal.
