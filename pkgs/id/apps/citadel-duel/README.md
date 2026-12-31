# Citadel Duel

Best-of-5 competitive tactical melee arena duel written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Battle scaled AI champions across a 9x5 walled courtyard with twin central stone pillars (`#`). Read the opponent's telegraphed intent each tick to strike, lunge, dash, or guard-parry for riposte damage and stun windows.

- **5 Champion Tiers**: `1` Vanguard (1150 Elo), `2` Blade-Dancer (1300 Elo), `3` Iron Warden (1480 Elo), `4` Shadow Duelist (1650 Elo), `5` Grandmaster (1820 Elo).
- **Guard & Parry**: Guarding against an incoming Strike or Lunge negates all damage, stuns the foe for 1 tick, deals 16 riposte damage, and records a tactical parry assist.
- **Lunge & Pillar Slam**: Lunge closes 2 tiles for 22 damage (costs 2 stamina) and awards a `+10` pillar-slam bonus + assist if the foe is pinned next to a stone pillar.
- **Best of 5**: First to 3 round wins decides the match (`won` / `lost` / `draw`).

## Controls

| Command | Effect |
| --- | --- |
| `north`/`w`, `south`/`s`, `west`/`a`, `east`/`d` | Step 1 tile and recharge stamina |
| `strike` / `j` | Melee slash (range 1, 24 dmg, costs 1 stamina) |
| `lunge` / `k` | Dash-thrust toward foe (range 2, 22 dmg, costs 2 stamina) |
| `guard` / `l` | Brace shield (parries Strike/Lunge for 16 riposte + stun!) |
| `dash` / `e` | Evade 2 tiles away from opponent (costs 1 stamina) |
| `wait` / `.` | Hold position and recover `+2` stamina |
| `tier <1..5>` | Restart match against chosen champion Elo tier |
| `forfeit` | Concede match (`outcome: "lost"`) |
| `reset` / `seed <n>` | Restart match or switch seed |
| `records` / `help` / `back` | Toggle JSON telemetry, help overlay, or arena view |

## `app_result` Schema

`records(model)` emits canonical `app_result` with `app_id: "citadel-duel"`, `result_kind: "match"`, `outcome` (`"won"`/`"lost"`/`"draw"`/`"in_progress"`), `kills`, `deaths`, `assists`, `opponent_elo`, `score`, and `leaderboard_eligible`.
