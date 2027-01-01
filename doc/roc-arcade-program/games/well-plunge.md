# Well Plunge (`well-plunge`)

> Canonical per-game specification for `#28437` and `#28450`.

> **Manifest Description:** Downwell-inspired vertical shaft descent roguelike with recoil gunboots, aerial stomp combos, destructible sandstone, wall gems, enemy archetypes, depth zones, and side shop caverns.

## Metadata

| Field                  | Value                                                                                                          |
| ---------------------- | -------------------------------------------------------------------------------------------------------------- |
| **Slug**               | `well-plunge`                                                                                                  |
| **Title**              | Well Plunge                                                                                                    |
| **Status**             | `implemented`                                                                                                  |
| **Type**               | `game`                                                                                                         |
| **Genre / Tags / Era** | Vertical shaft descent roguelike / arcade action; gunboots, combos, shop caverns, replay-overlay; modern-indie |
| **Catalog Issue(s)**   | #28437, #28450                                                                                                 |
| **Code Location**      | `pkgs/id/apps/well-plunge/`                                                                                    |
| **Last Verified**      | `2026-12-31`                                                                                                   |

## Core Concept

Plunge down a 100-meter procedurally generated vertical well armed with downward-firing recoil gunboots. Arrest your fall with shots, chain aerial enemy stomps without touching solid ledges for combo cashouts, shatter sandstone blocks for wall gems, avoid spiky armored turtles until you blast them, and duck into side shop caverns every 20 meters to upgrade HP, ammo capacity, boot weapons, and gem magnetism.

## Mechanics

- **Gunboots & Recoil Hover:** Firing gunboots expends ammo (1 for Standard, 2 for Shotgun/Laser) and suspends the diver for the turn while destroying sandstone blocks (`#`) and damaging enemies below. Ammo automatically refills upon landing on solid ground or stomping a stompable enemy.
- **Enemy Archetypes:**
  - **Bat (`B`, 1 HP):** Horizontal drifter; stompable to bounce, refill ammo, and extend aerial combo.
  - **Armored Turtle (`T`, 2 HP):** Ledge patroller with a spiky shell; stomping damages the diver and breaks combo — must be shot with gunboots.
  - **Jellyfish (`J`, 1 HP):** Open-air floater; stompable for extra gems, score, and ammo refill.
- **Aerial Combo Chains:** Chaining midair stomps/kills builds a combo multiplier; landing cashes out `x3+` (`+5g`, `+25 pts`), `x5+` (`+15g`, `+50 pts`), or `x8+` (`+1 HP`, `+100 pts`).
- **Four Depth Zones:** Cavern (`0–24m`), Catacombs (`25–49m`), Aquifer (`50–74m`), and Abyssal Core (`75–99m`), culminating at the Well Floor (`100m`).
- **Side Shop Caverns (`20m`, `40m`, `60m`, `80m`):** Spend gems on Vitality Draught (`hp`), Extended Mag (`ammo`), Shotgun Boots (`shotgun`), Laser Boots (`laser`), and Gem Magnet (`magnet`).

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default Surface / Line Mode:** `text` / `true`
- **Web Route / Wasm Bundle:** `/well-plunge` / `web/well-plunge-web.wasm`
- **Purity & Permissions:** `pure` · `permissions = []` (`wants = |_m| "{}"`)
- **Snapshot / Restore:** Canonical versioned tape `WP1:<base_seed>:<count>:<tape>` with strict validation and tamper/malformed rejection.
- **Records & Replay Overlay:** `records` emits canonical JSON with `app_result` (`result_kind: "score"`) and `replay_overlay` (`id.replay-overlay/v1` multi-attempt frame timelines).

## Code, Tests & Assets Links

- Source: `pkgs/id/apps/well-plunge/`
- Manifest: `pkgs/id/apps/well-plunge/app.toml`
- Game Module & Tests: `pkgs/id/apps/well-plunge/game/Game.roc` (27 inline `expect` tests)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
