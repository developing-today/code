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

`game/Game.roc` emits the empty `wants` envelope `{"v":1,"subscribe":[],"requests":[]}`.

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
- `>` — Stairs Up at `(2,0)` on Floors 1–5 (`ascend` / `u`).
- `E` / `X` — Floor Guard and Elite foe.
- `S` — Shrine of Dawn (heal, shield, mana, `+2 ATK` buff).
- `$` — Relic Cache (floor-tiered weapon/armor upgrade + heal).
- `G` — Ancestor death-ghost echo projected at the exact `(floor, x, y)` where a fallen heir died (`bless` to heal & buff, or `duel` in a 1v1 `Combat.DuelState`).
- `B` — Floor 6 **Spire Sovereign** boss at `(2,1)` (3 phases: _Crowned Sentinel_ -> _Ashen Regent_ -> _Eclipse Sovereign_, enrage tick 14, _Sovereign Judgment_ telegraphs).

## Controls

Goal: climb Floors 1–6 and slay the Floor 6 Spire Sovereign. Every
(non-`records`) view shows a live goal/score line (`Score`, `Kills`, and
`Heat` once ascension rises), a `!! DANGER:` warning when HP is low, a foe
is adjacent, or the Sovereign is near/enraged/telegraphing, and a declared
button row that follows the phase — explore:
`[North] [South] [East] [West] [Attack]` / `[Loot] [Ascend] [Hint] [Help]
[Reset]`; combat: `[Attack] [Guard] [Skill] [Hint] [Help] [Reset]`;
fallen/won: `[Next] [Lineage] [Hint] [Help] [Reset]`. Bracket labels are
accepted command tokens, case-insensitively (the deck sends the label text
itself). Empty input answers with a hint; unknown/illegal commands always
answer with visible feedback (never hidden behind an inspect view).

| Command                               | Effect                                                                                        |
| ------------------------------------- | --------------------------------------------------------------------------------------------- |
| `n` / `s` / `e` / `w`, `north`…, `up` / `down` / `left` / `right`, `move`/`go <dir>` | Move across the 5x5 spire floor |
| `attack` / `a` / `fight` / `hit`      | Strike enemy, ghost duel echo, or Spire Sovereign                                             |
| `guard` / `g` / `block` / `defend`    | Raise shield (`+8 SHD`), restore stamina & mana                                               |
| `skill` / `k` / `cast` / `spell`      | Spend `10 MP` for a 180% heirloom strike                                                      |
| `loot` / `t` / `take` / `pray`        | Open relic cache `$`, pray at shrine `S`, or bless nearby ghost `G`                           |
| `ascend` / `u` / `climb` / `stairs`   | Climb stairs `>` at `(2,0)` to the next floor                                                 |
| `bless` / `commune`, `duel` / `challenge` | Commune with or 1v1 duel an ancestor death-ghost echo (`G`)                               |
| `hint` / `suggest` / `tip`            | State-sensitive next-move suggestion (combat, ghost, shrine, stairs, boss, next heir)         |
| `status` / `score` / `look` / `goal`  | Read out the goal + score/kills/heat line                                                     |
| `heir <choice>`                       | Choose crest (`warden`, `duelist`, `mystic`, `firstborn`, `ember`) or fallen ancestor `#1..N` |
| `next` / `continue` / `again`         | After a fall/win: next heir keeping lineage (fall: ancestor trait+relic; win: Ember Will + Sovereign Seal at raised heat). Mid-run it only explains — it never sacrifices the heir |
| `retry` / `newheir`                   | Start the next generation heir (mid-run this sacrifices the current heir)                     |
| `lineage` / `ghosts` / `overlay`      | Toggle bloodline ledger, death-ghost echoes, or replay overlay view                           |
| `graph` / `inv` / `legend` / `help`   | Toggle ID-graph triples, equipment/relics, legend, or command help                            |
| `seed <n>`                            | Re-initialize cleanly to deterministic seed `<n>` (wipes lineage)                             |
| `records`                             | Toggle raw JSON export (`stdio_program` and `view`)                                           |
| `reset`                               | Restart: wipe bloodline back to Gen 1, keeping only the current seed. Use `next` to keep lineage after a run ends |
| `restart`                             | Explains `next` (keep lineage) vs `reset` (wipe) instead of silently wiping                    |

## Export & Save Schemas

### `records` JSON

Emits a single valid JSON object including:

- `app_id`: `"bloodline-ascent"`
- `seed`, `generation`, `floor`, `max_floor`, `ancestors`, `won`, `phase`, `trait`, `relic`, `hp`, `max_hp`, `kills`, `score`, plus additive `heat_level`, `goal`, and `hint` (current suggestion)
- `graph_records`: array of `{ "subject", "predicate", "object" }` triples using `id.bloodline-ascent/v1:bloodline`, `id.bloodline-ascent/v1:heir:<gen>`, `id.bloodline-ascent/v1:ancestor:<attempt>`, `id.bloodline-ascent/v1:ghost:<floor>:<attempt>`, and `id.bloodline-ascent/v1:event:<n>`
- `run_history`: embedded `id.roguelike.ledger/v1` JSON (`RunHistory.encode_ledger_json`)
- `progression`: embedded `id.roguelike.profile/v1` JSON (`Progression.encode_profile_json`)
- `replay_overlay`: embedded `id.replay-overlay/v1` JSON (`Overlay.encode_json`)
- `app_result`: completion block (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` produces `BA1:<seed>:<command_count>:<semicolon_separated_commands>`. Commands are recorded verbatim (bracket button tokens like `[north]` included, empty input as `hint`), so legacy `BA1` tapes still replay to the identical snapshot string.
`restore` strictly validates the `BA1` tag, canonical decimal `seed` (`< 1000000`) and `command_count`, replays every command from `init(seed)`, and confirms `snapshot(replayed) == raw`. Any malformed or tampered input falls back cleanly to `init(0)`.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/bloodline-ascent/game/main.roc
roc check pkgs/id/apps/bloodline-ascent/program/main.roc
roc check pkgs/id/apps/bloodline-ascent/web/main.roc
roc check pkgs/id/apps/bloodline-ascent/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app bloodline-ascent
```
