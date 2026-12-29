# Bloodline Ascent

A networked lineage roguelike written in pure Roc where successive heirs climb a **6-floor spire**, inheriting **1 trait + 1 heirloom relic** from fallen ancestors recorded in the bloodline graph, encountering **ancestor death-ghost echoes** (to bless or duel on the exact floor they fell), and challenging the Floor 6 **Spire Sovereign** multi-phase boss.

Built as a featured pure-Roc ID-Graph game wrapping three shared packages:

- `pkgs/id/packages/id-roguelike/` (`RunHistory`, `Progression`) — persistent attempt ledger, aggregate bloodline stats, exact-floor death-ghost markers, meta-currency profile, ascension/heat tracking, and deterministic seeded floor generation.
- `pkgs/id/packages/id-replay-overlay/` (`Overlay`) — multi-generation attempt path timeline, cumulative failure markers, and `id.replay-overlay/v1` canonical JSON export.
- `pkgs/id/packages/id-rpg-core/` (`Health`, `Inventory`, `Combat`) — vitality/shield/mana/stamina pools and status buffs, bounded equipment & heirloom trinket slot, 1v1 `Combat.DuelState` ancestor ghost duels, and 3-phase `Combat.BossFight` vs the **Spire Sovereign**.

## Multi-Host BBS Fit

Pure, zero-I/O, escape-free (`0x1B`-free, `<= 78` columns) line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).

## Manifest & Capabilities

`app.toml` declares app ID `bloodline-ascent` (`name = "Bloodline Ascent"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "rpg", "lineage"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/bloodline-ascent` (`mode = "adapter"`, `wasm_bundle = "web/bloodline-ascent-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = ["graph", "graph.read"]` across all 8 declared platforms.

`game/Game.roc` emits the empty `wants` document `{}` (`wants = |_m| "{}"`).

## Spire Map (5x5 per Floor, 6 Floors)

```text
+-----------+
| . . > . . |
| . X . . . |
| $ . E . S |
| . . . . . |
| . . @ . . |
+-----------+
```

- `@` — Current heir (enters at `(2,4)`).
- `>` — Stairs Up at `(2,0)` on Floors 1–5 (`ascend` / `u`), **sealed until
  that floor's center guard `E` is slain** — sidestepping every foe is not a
  free climb. Ascending restores stamina and `+6 MP`.
- `E` / `X` — Floor Guard (seals the stairs) and Elite foe (optional
  risk/reward). Ascension heat raises foe/boss HP, ATK and DEF (and their
  XP/score), and brings the Sovereign's enrage earlier.
- `S` — Shrine of Dawn (heal, shield, mana, `+2 ATK` buff).
- `$` — Relic Cache (floor-tiered weapon/armor upgrade + heal).
- `G` — Ancestor death-ghost echo projected at the exact `(floor, x, y)` where a fallen heir died (`bless` to heal & buff, or `duel` in a 1v1 `Combat.DuelState`).
- `B` — Floor 6 **Spire Sovereign** boss at `(2,1)` (3 phases: _Crowned Sentinel_ -> _Ashen Regent_ -> _Eclipse Sovereign_, enrage tick 14, _Sovereign Judgment_ telegraphs).

## Controls

Goal: slay each floor guard to unseal the stairs, climb Floors 1–6 and
slay the Floor 6 Spire Sovereign. Every (non-`records`) view shows a live
`GOAL:` line (state-aware: guard sealing the stairs, Sovereign, grade on
ended runs; with `Score`, `Kills`, and `Heat` once ascension rises), a
`DANGER:` line (low HP, adjacent foe, sealed stairs, Sovereign
near/enraged/telegraphing, or `none immediate`), and verbatim declared
button rows that follow the phase — explore:
`Buttons: [North] [South] [East] [West] [Attack]` /
`Buttons: [Loot] [Ascend] [Hint] [Help] [Reset]` (Floor 6: `[Status]`
instead of `[Ascend]`) /
`Buttons: [Guard] [Skill] [Bless] [Duel] [Boon] [Lineage]`; combat:
`Buttons: [Attack] [Guard] [Skill] [Flee] [Hint] [Help] [Reset]` (boss:
no `[Flee]`, the Sovereign bars escape); fallen/won:
`Buttons: [Next] [Heir] [Lineage] [Status] [Hint] [Help] [Reset]`.
Bracket labels are exact accepted command tokens, case-insensitively
(the deck sends the label text itself), so the whole game —
guard/skill, bless/duel, boon — is playable from the button deck alone. Empty input answers with a hint;
unknown/illegal commands (including extra words, which are never silently
ignored or acted on) always answer with visible feedback, never hidden
behind an inspect view. Ended runs show a score grade (`S` ≥900, `A`
≥700, `B` ≥550, `C` ≥400, `D` ≥250, else `E`) in the goal line and in
`records` as `grade`. Stamina (`STA`, shown in the header) gates combat:
attack costs 3, skill 6; guard recovers 12 (MP only in combat, where
the foe counters), moving 1, ascending refills.

| Command                                                                              | Effect                                                                                                                                                                                                                                  |
| ------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `n` / `s` / `e` / `w`, `north`…, `up` / `down` / `left` / `right`, `move`/`go <dir>` | Move across the 5x5 spire floor                                                                                                                                                                                                         |
| `attack` / `a` / `fight` / `hit`                                                     | Strike enemy, ghost duel echo, or Spire Sovereign (3 stamina)                                                                                                                                                                           |
| `guard` / `g` / `block` / `brace` / `wait`                                           | Raises shield **to** 8 (never stacks past it), `+12` stamina; `+4 MP` only in combat (foe counters; ghost-duel guard deals no damage). Explore guard cannot farm MP/shield                                                              |
| `skill` / `k` / `cast` / `spell`                                                     | Spend `10 MP` + 6 stamina for a 180% (+5% per equipped MAG) heirloom strike                                                                                                                                                             |
| `loot` / `t` / `take` / `pray` / `heal`                                              | Open relic cache `$` (armor `+HP` raises max HP), pray at shrine `S`, or bless nearby ghost `G`                                                                                                                                         |
| `ascend` / `u` / `climb` / `stairs`                                                  | Climb stairs `>` at `(2,0)` once the floor guard is slain; restores stamina/`+6 MP`                                                                                                                                                     |
| `flee` / `run` / `retreat`                                                           | Escape a foe (it counters once) or break off a ghost duel; the Sovereign bars escape                                                                                                                                                    |
| `boon`                                                                               | Spend 20 meta currency, once per heir in explore: `+10` max HP and shield                                                                                                                                                               |
| `bless` / `commune`, `duel` / `challenge`                                            | Commune with or 1v1 duel an ancestor death-ghost echo (`G`); only the first ghost honored ever pays score/meta/XP (honored ghosts stay honored across heirs, so sacrifice loops cannot farm meta), and bless ATK does not stack         |
| `hint` / `suggest` / `tip`                                                           | State-sensitive next-move suggestion (combat, ghost, shrine, stairs, boss, next heir)                                                                                                                                                   |
| `status` / `score` / `look` / `goal`                                                 | Read out the goal + score/kills/heat line                                                                                                                                                                                               |
| `heir <choice>`                                                                      | Choose crest (`warden`, `duelist`, `mystic`, `firstborn`, `ember`) or fallen ancestor `#1..N` (`heir #1` works; `heir 0` is invalid). Free crest swap only as setup (Floor 1, explore, no score/boon yet); later it sacrifices the heir |
| `next` / `continue` / `again`                                                        | After a fall/win: next heir keeping lineage (fall: ancestor trait+relic; win: Ember Will + Sovereign Seal at raised heat). Mid-run it only explains — it never sacrifices the heir                                                      |
| `retry` / `newheir`                                                                  | Start the next generation heir (mid-run this sacrifices the current heir)                                                                                                                                                               |
| `lineage` / `ghosts` / `overlay`                                                     | Toggle bloodline ledger, death-ghost echoes, or replay overlay view                                                                                                                                                                     |
| `graph` / `inv` / `legend` / `help`                                                  | Toggle ID-graph triples, equipment/relics, legend, or command help                                                                                                                                                                      |
| `seed <n>`                                                                           | Re-initialize to deterministic seed `<n>` (wipes lineage, keeps chosen crest)                                                                                                                                                           |
| `records`                                                                            | Toggle raw JSON export (`stdio_program` and `view`)                                                                                                                                                                                     |
| `reset`                                                                              | Restart: wipe bloodline back to Gen 1, keeping seed + chosen crest (Ember/Seal must be re-earned). Use `next` to keep lineage after a run ends                                                                                          |
| `restart`                                                                            | Explains `next` (keep lineage) vs `reset` (wipe) instead of silently wiping                                                                                                                                                             |

## Export & Save Schemas

### `records` JSON

Emits a single valid JSON object including:

- `app_id`: `"bloodline-ascent"`
- `seed`, `generation`, `floor`, `max_floor`, `ancestors`, `won`, `phase`, `trait`, `relic`, `hp`, `max_hp`, `kills`, `score`, plus additive `grade`, `heat_level`, `goal`, and `hint` (current suggestion)
- `graph_records`: array of `{ "subject", "predicate", "object" }` triples using `id.bloodline-ascent/v1:bloodline`, `id.bloodline-ascent/v1:heir:<gen>`, `id.bloodline-ascent/v1:ancestor:<attempt>`, `id.bloodline-ascent/v1:ghost:<floor>:<attempt>`, and `id.bloodline-ascent/v1:event:<n>`
- `run_history`: embedded `id.roguelike.ledger/v1` JSON (`RunHistory.encode_ledger_json`)
- `progression`: embedded `id.roguelike.profile/v1` JSON (`Progression.encode_profile_json`)
- `replay_overlay`: embedded `id.replay-overlay/v1` JSON (`Overlay.encode_json`)
- `app_result`: completion block (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` produces `BA1:<seed>:<command_count>:<semicolon_separated_commands>`. New commands are canonicalised before taping (case/bracket-insensitive aliases: `[North]`/`n`/`move n` → `north`, `fight` → `attack`, `heir #1` → `heir 1`, `ghosts bless` → `bless`; empty input as `hint`).
Legacy `BA1` tapes with verbatim tokens (`[north]`, `fight`) still restore byte-identical: `restore` strictly validates the `BA1` tag, canonical decimal `seed` (`< 1000000`) and `command_count`, sanitised non-empty tokens, replays every command from `init(seed)`, and confirms the replayed tape equals the canonical form of each token — so forged tapes smuggling `reset`/`seed`/`tick` (which never tape), uppercase, or empty tokens are rejected to `init(0)`, as is any malformed input. Note the stairs-seal/stamina/ghost-honor rules mean some pre-fix tapes replay to the fixed state (e.g. sealed stairs) instead of the old one, while their snapshot string is preserved.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/bloodline-ascent/game/main.roc
roc check pkgs/id/apps/bloodline-ascent/program/main.roc
roc check pkgs/id/apps/bloodline-ascent/web/main.roc
roc check pkgs/id/apps/bloodline-ascent/stdio/main.roc
bash pkgs/id/apps/bloodline-ascent/program/build.sh
bash pkgs/id/apps/bloodline-ascent/web/build.sh
bash pkgs/id/apps/bloodline-ascent/stdio/build.sh
node pkgs/id/apps/bloodline-ascent/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app bloodline-ascent
```

- `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`.
- `roc test pkgs/id/apps/bloodline-ascent/game/main.roc` runs the 57 inline `expect` checks in `game/Game.roc`.
- `node pkgs/id/apps/bloodline-ascent/test-web.mjs` verifies web WASM movement, canonical `BA1` snapshot taping, and restore across instances against `web/bloodline-ascent-web.wasm`.

## Host ABI & Platform Contracts

Follows the [`roc-world` Host ABI](../../examples/roc-world/ABI.md):

- **`program/main.roc` (`roc-world`):** Binds `../../../examples/roc-world/platform.roc` with `program = Game.program` (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`; `game/Game.roc:138`).
- **`web/main.roc` (`roc-web-wasm`):** Binds `../../../examples/roc-web-wasm/platform.roc` with `program = Game.program`; built by `web/build.sh` (via `pkgs/id/scripts/build-midway.sh`) to `web/bloodline-ascent-web.wasm`, matching `app.toml` `wasm_bundle`.
- **`stdio/main.roc` (`roc-stdio`):** Binds `../../../examples/roc-stdio/platform.roc` with `program = Game.stdio_program` (`game/Game.roc:145`).
- **ABI Callbacks & Capabilities:** `layout` (`game/Game.roc:2078`) delegates to `view(m)`; `wants = |_m| "{}"` (`game/Game.roc:2081`) emits the empty capability envelope while `app.toml` declares `purity = "pure"` and `permissions = ["graph", "graph.read"]` for pure graph-record export via `records` (`game/Game.roc:2496`); `snapshot` (`game/Game.roc:2543`) and `restore` (`game/Game.roc:2552`) implement canonical `BA1` command-log serialization.
- **Text-Surface Adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through `program/main.roc` with `default_surface = "text"` and `line_mode = true`.
