# Diplomacy at Dawn

A **featured** pure-Roc async grand strategy & espionage ledger set across a connected 12-province realm. Five rival Houses — player-controlled **House Aurelia** against four deterministic AI Houses (**Bramble**, **Cipher**, **Dusk**, **Ember**) — issue simultaneous orders each dawn over up to 12 turns.

Built on two shared ID packages:

- `pkgs/id/packages/id-economy/` (`Currency`) — integer minor-unit `CRW` crown ledger across `treasury`, all 5 House accounts, `spy_guild`, and `mercenaries`, strictly conserved on every command and turn (`Currency.conserved`).
- `pkgs/id/packages/id-social/` (`Identity`, `Chat`, `Group`) — envoy profiles, private `Dm` diplomatic dispatches, Herald `Global` announcements (including betrayals), and the `Aurelia Concord` treaty coalition group.

## Multi-Host Fit

Pure, zero-I/O, escape-free (`0x1B`-free), <= 78-column ASCII line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` native line-mode entrypoint (`Game.stdio_program`, with `"records"` toggle).

## Manifest & Capabilities

`app.toml` declares app ID `diplomacy-at-dawn` (`name = "Diplomacy at Dawn"`, `version = "0.1.0"`, `primary_genre = "strategy"`, `genres = ["strategy", "diplomacy", "espionage"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/diplomacy-at-dawn` (`mode = "adapter"`, `wasm_bundle = "web/diplomacy-at-dawn-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = ["graph", "graph.read"]` across all 8 declared platforms.

`game/Game.roc` returns `"{}"` from `wants` (no host subscriptions or capability requests), and `layout` delegates directly to `view`.

## 12-Province Realm

- **Aurelia (`A`)**: `solace` (`SOL`, 3, +25), `goldfen` (`GFN`, 2, +15)
- **Bramble (`B`)**: `thornwall` (`THN`, 3, +25), `briar` (`BRI`, 2, +15)
- **Cipher (`C`)**: `glassport` (`GLS`, 3, +25), `inkwell` (`INK`, 2, +15)
- **Dusk (`D`)**: `mistvale` (`MST`, 3, +25), `ashford` (`ASH`, 2, +15)
- **Ember (`E`)**: `cinder` (`CND`, 3, +25), `forge` (`FRG`, 2, +15)
- **Neutral (`-`)**: `crown` (`CRN`, 1, +30), `rivergate` (`RVG`, 1, +20)

Victory: control **>= 7 provinces** after any dawn, or lead House Power after the final turn. Defeat: lose all provinces, let an AI House reach 7, or trail after the final turn. Campaigns run at levels 1-5: higher levels give rival Houses more starting crowns and fewer turns (12 down to 8). Score is House Power plus a win bonus (more for winning early and at higher levels) minus hint/undo debt, graded S-F; the view shows a `GOAL:` line, `DANGER` warnings (rival at 5+/7, Aurelia down to one province, final turn), and the live score/grade.

## Controls

| Command                                         | Effect                                                                          |
| ----------------------------------------------- | ------------------------------------------------------------------------------- |
| `move <from> <to>` (`m`)                        | March armies to an adjacent province (reinforce friendly, attack hostile)       |
| `support <from> <target>` (`sup`, `s`)          | Support hold or attack on an adjacent province (cut if attacked from elsewhere) |
| `fortify <prov>` (`fort`)                       | +2 DEF this turn (`15 CRW` -> `treasury`, refunded if replaced)                 |
| `recruit <prov>` (`rec`)                        | +1 army at dawn if uncaptured (`30 CRW` -> `mercenaries`, refunded if replaced) |
| `hold <prov>`                                   | Clear/hold order on province (refunds paid fortify/recruit cost)                |
| `treaty <house>` (`ally`)                       | Sign non-aggression pact (adds House to `id-social` coalition + DM dispatch)    |
| `break <house>`                                 | Formally dissolve an active treaty (-25 trust, no betrayal penalty)             |
| `spy <house>`                                   | Pay `25 CRW` to `spy_guild` to reveal enemy orders & sabotage risk              |
| `msg <house> <text>` (`send`)                   | Send private diplomatic DM via `id-social` `Chat.post` (+2 trust)               |
| `resolve` / `dawn` / `end`                      | Simultaneously resolve all 5 Houses' orders, detect betrayals, pay taxes        |
| `orders` / `audit` / `social` / `graph` / `map` | Toggle inspection overlays                                                      |
| `hint`                                          | Suggest a concrete order (max 3 per campaign, +40 score debt each)              |
| `undo`                                          | Take back the last command (max 3 per campaign, +25 score debt each)            |
| `next` / `rematch`                              | After game over: a win escalates (seed+1, level+1), a loss retries easier       |
| `seed <n>` / `reset` / `help` / `records`       | Reseed/reset (level and debt are kept), help, or toggle raw JSON export         |

Input is case-insensitive and aliases (`m SOL RVG`, `ally b`, `dawn`, `?`, ...) are canonicalised before dispatch and before the command tape records them. Extra words and invalid commands are rejected with an explanatory notice and never act (`reset junk` does not wipe the campaign). Hint/undo debt is carried through `reset`/`seed`/`next` and cannot be refunded by undoing, so score cannot be farmed by replaying.

The view declares a state-aware button row whose labels work verbatim typed: `Buttons: [resolve] [orders] [map] [hint] [help]` while playing, `Buttons: [next] [reset] [records] [help]` after game over.

## Export & Save Schemas

- **`records` JSON**: emits `app_id`, `seed`, `turn`, `provinces`, `conserved`, `betrayals`, `won`, `score`, `grade`, `level`, `hint_debt`, `hints_used`, `undos_used`, `graph_records` (`id.diplomacy-at-dawn/v1:...` triples), and `app_result` (`"result_kind":"completion"`).
- **Snapshot / Restore**: canonical `DD1:<seed>:<count>:<tape>` plus an additive `:<level>:<debt>:<undos>:<hints>` suffix when the setup is non-default (omitted at level 1 with no debt/hints/undos, so plain legacy snapshots stay byte-identical). Legacy tapes with raw aliases/case are canonicalised on restore; forged suffixes are clamped to reachable values and debt never drops below what the tape earned. Malformed input falls back to `init(0)`.

## Verification

From the repository root (remote CI is the supported verification path; `roc test` runs the 52 inline `expect` tests in `game/Game.roc`):

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/diplomacy-at-dawn/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/diplomacy-at-dawn/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/diplomacy-at-dawn/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/diplomacy-at-dawn/stdio/main.roc
bash pkgs/id/apps/diplomacy-at-dawn/program/build.sh
bash pkgs/id/apps/diplomacy-at-dawn/web/build.sh
bash pkgs/id/apps/diplomacy-at-dawn/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app diplomacy-at-dawn
```

`program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`.
