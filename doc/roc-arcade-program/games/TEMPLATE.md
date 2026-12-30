# `<Game / App Title>` (`<slug>`)

> Canonical per-game specification for `doc/roc-arcade-program/games/<slug>.md`, matching `#28437` and `pkgs/id/apps/<slug>/` (or `pkgs/id/examples/<slug>/` / `pkgs/id-explorer/` for host-native apps). Keep essay-level detail for every mechanic, concept, feature, protocol contract, numeric tuning target, and UX/accessibility guideline.

## Metadata

| Field                  | Value                                                                                                                                                                        |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Slug**               | `<slug>`                                                                                                                                                                     |
| **Title**              | `<Display Name>`                                                                                                                                                             |
| **Status**             | `implemented-on-main` \| `branch-ci-gated` \| `prototype` \| `planned`                                                                                                       |
| **Type**               | `game` \| `utility` \| `tool` \| `world-furniture` \| `platform-demo`                                                                                                        |
| **Genre / Tags / Era** | `<primary genre>`; `<tags from #28438 199-tag taxonomy>`; `<era>`                                                                                                            |
| **Catalog Issue(s)**   | `#28437`, `<Set #28445-#28455>`, `#28438` / `#28443` / `#28444`                                                                                                              |
| **Program Issue(s)**   | `#28315`, `<child #28316-#28324>`, `<Super #27657+>`                                                                                                                         |
| **Code Location**      | `pkgs/id/apps/<slug>/` (or branch/example path)                                                                                                                              |
| **Drive Provenance**   | Essay (`1CugsgkniYeoTeDmWuqjV7NqkcL75WQd9_AMtB0ymr1g`), Feedback (`1TuxeCX6uve_iTQhUVsXLz2oGrQPeq554mqS75AS3dnc`), Baseline (`1BaVg2Q7_RGFIbxw2ObwsYUhuToUq86xcZM6MLc_u6mM`) |
| **Last Verified**      | `YYYY-MM-DD` (commit SHA or CI run)                                                                                                                                          |

## Core Concept

Summarize the player fantasy, core loop, design inspirations, and what distinguishes this title inside the `id` / Super Arcade ecosystem.

## Mechanics

- **Primary Actions & Controls:** keyboard, pointer/touch, text/CLI line-mode, and gamepad bindings.
- **Rules & State Transitions:** win/loss/draw conditions, turn or tick cadence, edge cases, and deadlock/stalemate handling.
- **Progression & Replayability:** levels/episodes/ascensions, daily seeds, procedural generation rules, and unlocks.
- **Multiplayer / Social (if applicable):** seating/turn order, spectators, lobby/matchmaking, chat, trade, or shared world persistence.

## Features

- **In-Game UI:** HUD, pause/settings/restart/next-tick controls, replay viewer/ghost overlay, leaderboards.
- **Persistence:** run logs, personal bests, board states, undo history, and ID Graph storage.
- **Audio & Atmosphere:** synthesized SFX/MML cues, visual theming, day/night or Super cabinet integration.

## Tech & Protocol Contracts

- **`app.toml` Targets:** `platforms.supported` (e.g., `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface`, `line_mode`, `wasm_bundle`.
- **Purity & Permissions:** `platforms.purity` (`pure` | `impure`), `platforms.permissions` (e.g., `time.tick`, `graph`, `graph.read`, `players`, `chat.say`).
- **Graph Schema:** `id.<slug>/v1` object/event types, immutable revision chaining, and replay transcript structure.
- **Determinism & Replay Contract:** fixed-order integer/fixed-point simulation, seeded RNG, exact validator object ID pinned per run, and mocked impure input injection so replays run side-effect-free faster than real time.
- **Iroh Signing & P2P:** signed events/runs verifiable against official Launchpad keys or peer-server chains; DHT/relay discovery for external rooms and replays.
- **Offline Audit Flag:** runs produced offline or without live server verification MUST carry an explicit offline/unverified marker (distinguishing local/offline replay validation from official server live-verification).

## Numeric Values & Tuning Targets

| Parameter                | Value / Range         | Notes                                                     |
| ------------------------ | --------------------- | --------------------------------------------------------- |
| Tick / frame budget      | `<Hz / ms>`           | Same-metro target `10 ms`, local apply `<1 ms` (`#28444`) |
| Board / arena / run size | `<dimensions / caps>` | e.g., rooms, columns, players, episodes                   |
| Score / economy / timers | `<values>`            | Starting values, caps, decay, cooldowns                   |
| Replay / journal budget  | `<bytes / ticks>`     | Checkpoint cadence and cap                                |

## UX & Accessibility Rules

- Crisp contrast, readable text fallback / `line_mode` parity for screen readers and BBS/SSH/telnet terminals.
- Full keyboard navigation, no dark iframe flash (`#28021`), single-tap touch affordances on Android Launchpad.
- Honest offline/disconnected states (asterisk, frozen/greyscale peers, Maintenance sign, return-online revalidation).
- Safe/reversible actions (undo where appropriate, clear confirmation for destructive resets, explicit version label on historical scores).

## Code, Tests & Assets Links

- Source: `<paths>`
- Manifest: `<path>/app.toml`
- Tests: `<paths & commands>`
- Shared Roc Packages: `<pkgs/id/packages/*>`
- Cabinet / Media Assets: `<SVG icon / PNG screenshots>`
- Super Integration: `<pkgs/id-explorer/super/*>`
