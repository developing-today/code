# Wave 7 Research Dossier #2 — Steam, itch.io & Aptoide Genre Taxonomy vs. `pkgs/id/apps/`

**Date:** 2026-12-19  
**Baseline:** `doc/roc-arcade-program/CENSUS.json` (285 apps, 43 packages) + live disk scan (`pkgs/id/apps/`: **291 directories** on 2026-12-19, including 6 of 8 Wave 4 featured apps landed on disk)  
**Scope:** Modern Steam/itch.io/indie hits (142 cited titles across 6 pillars), Aptoide third-party mobile genres (10 categories), and 12 original ID-Graph-only / online-exclusive game blueprints.  
**Super Arcade grounding:** `pkgs/id-explorer/super/curation.mjs` (`richnessScore`, `rankFrontArcade`, 24-slot front arcade, `pinned` core list), `pkgs/id-explorer/super/tube.mjs` (warehouse districts & canonical single-copy walk-in maps), and `pkgs/id/packages/id-graph/` (`Graph.plan`, `RunGraph`).

> **Final Reconciliation (post-Wave 4/6):** Both `horde-vanguard` and `sand-factory` have now landed, completing **all 8** Wave 4 featured apps (`4d1264a9`). Final verified totals: **293/293** `pkgs/id/apps/` passing `roc_app_census.py --check` (**294** packaged Store entries incl. `notes-wall`), **43/43** pure Roc packages OK, **304** pinned Super cabinets, and **18** apps declaring `graph`/`graph.read` on disk (4 productivity + 5 Wave 3B games + 8 Wave 4 featured apps + `core-graph`).

---

## Executive Snapshot

| Metric | Count | Notes |
| --- | ---: | --- |
| Total `pkgs/id/apps/` in `CENSUS.json` | 285 | 285/285 passing (`doc/roc-arcade-program/CENSUS.md`) |
| Live `pkgs/id/apps/` on disk (2026-12-19) | 291 | +6 Wave 4 featured apps landed (`abyss-ledger`, `core-arena`, `deck-delver`, `echo-spire`, `guildhall-frontier`, `street-brawler`) |
| Wave 4 featured apps still pending on disk | 2 | `horde-vanguard`, `sand-factory` (`REQUIREMENTS.md` R10) |
| Apps declaring `graph` / `graph.read` on disk | 12 | `core-graph`, `obsidian`, `cave-copter`, `comet-rally`, `falling-sand-lab`, `rune-caverns`, `sokoban`, `abyss-ledger`, `core-arena`, `deck-delver`, `echo-spire`, `guildhall-frontier` |
| Apps declaring `players` on disk | 9 | `checkers`, `chess`, `glass-orchard`, `guildhall-frontier`, `irc`, `loomdeep`, `lounge`, `territory`, `tide-lines` |
| Shared pure Roc packages (`pkgs/id/packages/`) | 43 | Includes Wave 2 additions: `id-economy`, `id-replay-overlay`, `id-roguelike`, `id-rpg-core`, `id-social`, `id-utility-kit` |

**Coverage legend used below:**
- **Covered** — Existing playable app(s) deliver the core mechanic with solid depth (typically ≥350–1,800+ LOC).
- **Thin** — Existing app(s) touch the mechanic or adjacent theme, but lack key systems, depth (<350 LOC or missing progression/replay/multi-agent loop), or are strictly single-screen/text-only approximations.
- **Missing** — No equivalent gameplay loop exists yet in `pkgs/id/apps/`.
- **Wave 4 Featured** — Dedicated featured app built or scheduled in Wave 4 (`REQUIREMENTS.md` R10). Status noted as *on disk* vs. *pending*.

---

## 1. Taxonomy Coverage Table Mapped to `pkgs/id/apps/`

### 1.1 Falling-Sand, Physics, Engineering & Factory (25 cited titles)

| Reference Title(s) | Sub-genre | Status | Mapped `pkgs/id/apps/` (exact dir names, LOC / notes) | Gap Analysis |
| --- | --- | --- | --- | --- |
| The Powder Toy, Sandspiel, Sandboxels | Cellular-automata falling-sand sandbox | **Covered** | `falling-sand-lab` (716 LOC, `time.tick,graph,graph.read`), `cells` (535 LOC, Life B3/S23) | Good elemental core (sand, water, oil, fire, wood, acid, wall, smoke); lacks electricity/circuits, phase-change pressure, and shareable blueprint gallery. |
| Sandustry, Falling Sand Idle | Falling-sand + factory / idle extraction | **Wave 4 Featured** (*pending*) | *Pending:* `sand-factory`; partial adjacent: `falling-sand-lab` (716 LOC), `colony` (500 LOC) | Needs belts, crushers, sorters, and idle tick output directly coupled to falling-sand cells. |
| Noita | Falling-sand roguelike action + wand crafting | **Missing** | Adjacent only: `falling-sand-lab` (716 LOC) + `rune-caverns` (439 LOC) | No destructible-pixel cave crawler with programmable spell/wand DAGs. |
| Poly Bridge, Besiege, Crayon Physics | Structural physics / contraption builder | **Thin** | `bridge-builder` (543 LOC, beam/cable deck under budget), `domino-topple` (501 LOC, chain-reaction course), `particle-playground` (485 LOC, gravity wells & bumpers) | `bridge-builder` lacks dynamic joint fracture, rotating hinges, and multi-stage vehicles; no free-form siege contraption editor or drawn rigid-body solver. |
| World of Goo, Algodoo | Soft-body / spring-mass physics sandbox | **Missing** | Adjacent: `bridge-builder` (543 LOC), `marble-roll` (493 LOC) | No spring-mass/soft-body truss building or 2D CAD physics sketchpad. |
| Factorio, Satisfactory, Dyson Sphere Program, Shapez 1/2 | Belt/logistics automation & factory | **Wave 4 Featured** (*pending*) | *Pending:* `sand-factory`; partial adjacent: `colony` (500 LOC), `traffic-flow-sim` (651 LOC), `elevator-dispatch` (531 LOC) | No conveyor/splitter/inserter/recipe graph game or multi-tier throughput optimizer. |
| Oxygen Not Included, RimWorld | Colony survival, thermal/fluid/needs sim | **Thin** | `emberhold` (416 LOC, ore/farm/defense mountain settlement), `colony` (500 LOC, ore-hauling), `cistern-keep` (347 LOC, water gates), `delta-works` (443 LOC, flood channeling), `fish-tank-sim` (464 LOC, ecosystem balance) | Individual systems exist in isolation (water, heat/fire in `wildfire-spread` 463 LOC, SIR in `epidemic-grid` 439 LOC), but none combines colonists, morale, power, gas/liquid pipes, and AI storytelling. |
| Terraria, Minecraft | Digging/crafting/building sandbox | **Thin** | `basalt-borough` (702 LOC, mine basalt/build stairs/light beacons), `tunnel-digger` (615 LOC), `burrow` (437 LOC), `faultline` (247 LOC) | No persistent chunked world, crafting tree, block placement, or multi-player building. |
| Subnautica, Barotrauma, Space Station 13/14 | Vehicle/crew survival & multi-role station sim | **Missing** | Adjacent: `drift-salvage` (309 LOC), `tidal-abbey` (310 LOC), `sky-courier` (410 LOC) | Huge opportunity for multi-role `players` co-op engineering (hull leaks, reactor, oxygen, comms). |
| Kerbal Space Program | Orbital mechanics & rocket engineering | **Thin** | `gravity-slalom` (647 LOC, planetary gravity probe slingshot), `orbit-arcade` (441 LOC), `orbit` (702 LOC) | Gravity wells exist, but no rocket staging, delta-V budgeting (`id-utility-kit`), or launch vehicle builder. |
| Teardown, BeamNG | Voxel destruction & soft-body vehicle physics | **Missing** | Adjacent: `lantern-karts` (349 LOC), `switchback` (335 LOC) | Heavy 3D physics out of scope for text/2D canvas; a 2D structural-voxel demolition heist (`voxel-breach`) is feasible in `id-sim-sdk`. |

### 1.2 Roguelikes/lites, Deckbuilders & Survivors (28 cited titles)

| Reference Title(s) | Sub-genre | Status | Mapped `pkgs/id/apps/` (exact dir names, LOC / notes) | Gap Analysis |
| --- | --- | --- | --- | --- |
| Caves of Qud, Dwarf Fortress | Deep traditional roguelike / systemic worldgen | **Wave 4 Featured** (*on disk*) | `abyss-ledger` (*on disk*, `graph,graph.read`, uses `id-roguelike` + `id-rpg-core` + `id-replay-overlay`); existing: `rune-caverns` (439 LOC, `graph,graph.read`) | `abyss-ledger` closes the class/gear/NPC/quest/boss/ghost gap; procedural faction history & deep emergent material systems remain future expansion. |
| Hades 1/2, Dead Cells, Spelunky 2 | Action roguelite w/ meta-progression | **Thin** | `abyss-ledger` (*on disk*, turn-based meta-progression), `volt-vault` (300 LOC, platformer), `burrow-bell` (292 LOC) | No real-time `time.tick` action platformer roguelite combining procedural biomes, dash/parry combat, and hub meta-progression. |
| Slay the Spire | Roguelike deckbuilder | **Wave 4 Featured** (*on disk*) | `deck-delver` (*on disk*, `graph,graph.read`, branching 8-floor spire, relics, intents, shop, multi-phase bosses) | Covers core loop; add community daily seeds and draft-card sharing via ID Graph. |
| Balatro | Score-multiplier poker roguelike | **Thin** | `holdem` (1,419 LOC), `gilded-draw` (340 LOC), `velvet-twenty-one` (302 LOC), `coral-casino` (407 LOC) | Classic poker/blackjack exist, but no joker/relic synergy multiplier engine (`deck-delver` has combo multipliers, not poker hands). |
| Vampire Survivors, Brotato, Halls of Torment, Nova Drift | Bullet-heaven / horde survivors | **Wave 4 Featured** (*pending*) | *Pending:* `horde-vanguard`; existing adjacent: `twinstick-arena` (890 LOC, 5 fixed waves), `pacifism` (922 LOC, Geometry Wars), `asteroids` (907 LOC) | `twinstick-arena` has solid twin-stick control but fixed waves and no XP-gem level-up draft/weapon evolution tree. |
| Binding of Isaac, Enter the Gungeon, Nuclear Throne, Risk of Rain 1/2/Returns | Twin-stick / room-crawler roguelite shooter | **Thin** | `twinstick-arena` (890 LOC), `vector-tank` (806 LOC), `space-invaders` (940 LOC) | Needs procedural room graph, boss keys, item synergy pools, and escalating timer difficulty (`Risk of Rain` clock). |
| FTL, Into the Breach | Tactical crew/mech roguelike | **Missing** | Adjacent: `tower-defense-grid` (540 LOC), `battleship` (1,090 LOC), `sky-courier` (410 LOC) | Zero telegraphed push/pull grid-tactics roguelike (`Into the Breach`) or pausable ship-subsystem crew manager (`FTL`). |
| Slice & Dice, Luck Be a Landlord, Peglin | Dice/slot/pachinko roguelike | **Thin** | `vault-dice` (431 LOC), `farkle` (713 LOC), `yacht` (702 LOC), `poker-dice` (458 LOC), `summit-dice` (210 LOC), `pinball-table` (783 LOC) | Strong dice primitives (`id-dice-scorecard`) and pinball physics exist, ready for a relic/symbol-synergy roguelike layer. |
| Darkest Dungeon, Streets of Rogue, Backpack Hero/Battles | Party stress-RPG / immersive-sim / inventory-battler | **Missing** | Adjacent: `guildhall-frontier` (*on disk*, uses `id-rpg-core`) | No spatial backpack-grid auto-battler (`Backpack Battles`) or stress/torchlight squad crawler. |
| Buckshot Roulette, Shotgun King, Pawnbarian, Crypt of the NecroDancer | High-concept micro-roguelike hybrids (chess/rhythm/chance) | **Thin** | `chess` (1,965 LOC), `rhythm-lanes` (549 LOC), `liars-dice` (1,012 LOC), `velvet-twenty-one` (302 LOC) | Ideal low-LOC mashups: `rhythm-lanes` + `rune-caverns` (`NecroDancer`), `chess` + `deck-delver` (`Pawnbarian`/`Shotgun King`). |
| Dome Keeper | Dig-mine / wave-defense loop | **Thin** | `tunnel-digger` (615 LOC) + `tower-defense-grid` (540 LOC) | No alternating dig-phase / defend-dome upgrade loop. |

### 1.3 Precision, Replay, Ghost & Multi-Attempt Games (19 cited titles)

| Reference Title(s) | Sub-genre | Status | Mapped `pkgs/id/apps/` (exact dir names, LOC / notes) | Gap Analysis |
| --- | --- | --- | --- | --- |
| Celeste, Super Meat Boy, VVVVVV | Precision platformer w/ multi-attempt ghost overlay | **Wave 4 Featured** (*on disk*) | `echo-spire` (*on disk*, `graph,graph.read`, 12 hazard rooms + `id-replay-overlay` simultaneous ghosts); existing: `volt-vault` (300 LOC), `bellhop-peak` (313 LOC), `rain-diver` (275 LOC), `cloud-cobbler` (558 LOC) | `echo-spire` directly implements R9 multi-ghost replay overlay; gravity-flip (`VVVVVV`) & wall-jump momentum tech can expand it. |
| Trackmania, Neon White | Time-attack racing / speedrun ghost leaderboards | **Thin** | `comet-rally` (301 LOC, `graph,graph.read`), `lantern-karts` (349 LOC), `switchback` (335 LOC), `dockyard-dash` (347 LOC), `slipstream-sleds` (310 LOC), `maze-race` (434 LOC, solver ghost) | `RunGraph` and `id-replay-overlay` now enable asynchronous 64-ghost Trackmania-style lobbies across all racers. |
| Katana ZERO, Hotline Miami, Superhot | Instant-restart lethal combat / time-control | **Missing** | Adjacent: `twinstick-arena` (890 LOC) | No one-hit-kill planning/action puzzle shooter or move-equals-time (`Superhot`) engine. |
| Downwell, Getting Over It, QWOP | High-punishment physics/vertical-descent arcade | **Thin** | `rain-diver` (275 LOC), `bellhop-peak` (313 LOC), `paper-comet` (228 LOC), `honey-run` (288 LOC) | Short arcade loops exist, but lack tight stomp-combo ammo recovery (`Downwell`) or comedic dual-joint torque physics (`QWOP`). |
| Nidhogg, TowerFall, Duck Game, Lethal League, Rounds | Micro-arena competitive brawlers / party versus | **Wave 4 Featured** (*on disk*) | `street-brawler` (*on disk*, `graph,graph.read`, 2.5D beat-'em-up w/ parries & replay overlay); existing: `paddle-ball` (597 LOC), `light-trails` (716 LOC), `artillery-wind` (422 LOC) | `street-brawler` covers melee/parry/boss duels; lacks instant-death 1v1 tug-of-war (`Nidhogg`) or card-drafting rematch duel (`Rounds`). |
| Ultimate Chicken Horse | Competitive level-building platformer | **Missing** | Adjacent: `echo-spire` (*on disk*) | No turn-by-turn hazard-placement party platformer — strong candidate for async ID-Graph rooms. |
| Quantum League, Lemnis Gate | Time-loop clone / asynchronous turn-shooter | **Missing** | Infrastructure ready: `id-replay-overlay` (`Overlay.sample_at`!) | Ideal showcase for `id-replay-overlay`: play 3 consecutive 5-second loops alongside your own recorded clones. |

### 1.4 Programming, Hacking, Terminal & Meta-OS Games (31 cited titles)

| Reference Title(s) | Sub-genre | Status | Mapped `pkgs/id/apps/` (exact dir names, LOC / notes) | Gap Analysis |
| --- | --- | --- | --- | --- |
| Core War, Robocode, Gladiabots, Screeps | Programmable bot arena / shared memory ring | **Wave 4 Featured** (*on disk*) + **Covered** | `loomdeep` (1,883 LOC, `players,time.tick`, shared memory ring colony + rival arena!), `core-arena` (*on disk*, `graph,graph.read`, 13×9 tick VM + `id-replay-overlay`) | Strongest pillar in the modern catalog after Wave 4. Next step: live cross-user ladder tournaments via ID Graph script sharing. |
| Bitburner, Grey Hack, hackmud, Hacknet, Uplink | Persistent hacking / terminal network sim | **Missing** | Adjacent utilities: `ssh-viewer` (917 LOC), `telnet-viewer` (830 LOC), `chmod-bitmask` (308 LOC), `wireguard-planner` (633 LOC), `jwt-inspect` (550 LOC), `regex-glob-test` (1,084 LOC) | Real RFC/tool apps exist, but zero fictionalized network-intrusion RPG/idle/PvP hacking game. |
| TIS-100, SHENZHEN I/O, EXAPUNKS | Assembly / node-graph / microcontroller puzzles | **Thin** | `chip8` (922 LOC, pure CHIP-8 bytecode VM & debugger), `calc-prog` (523 LOC), `core-arena` (*on disk*) | `chip8` is a real VM/debugger, not a staged puzzle campaign with cycle/node/LOC leaderboards. |
| SpaceChem, Opus Magnum | Spatial alchemy / molecular automation puzzle | **Missing** | Adjacent: `pipe-puzzle` (442 LOC), `domino-topple` (501 LOC) | No programmable-arm cycle/cost/area Pareto-frontier puzzle. |
| Human Resource Machine, 7 Billion Humans | Visual instruction-flow worker puzzle | **Missing** | Adjacent: `core-arena` (*on disk*), `elevator-dispatch` (531 LOC) | No visual drag/drop assembly-for-workers puzzle. |
| Turing Complete, NandGame | Logic-gate-to-CPU builder | **Missing** | Adjacent: `pwm-frequency` (474 LOC), `ohms-led-divider` (761 LOC), `resistor-code` (421 LOC), `base-encoding-inspect` (404 LOC) | No interactive NAND → ALU → CPU sandbox or gate-count optimizer. |
| Else Heart.Break(), Quadrilateral Cowboy, Duskers | Diegetic scripting / drone-terminal heist | **Missing** | Adjacent: `core-arena` (*on disk*), `gopher-viewer` (1,474 LOC), `gemini-viewer` (1,501 LOC) | Strong fit for `id-explorer` Launchpad itself: inspect & script host rooms via terminal commands. |
| Papers Please, Orwell, Her Story, Return of the Obra Dinn, Golden Idol | Document-inspection / forensic deduction mystery | **Missing** | Adjacent: `mastermind` (682 LOC), `bulls-and-cows` (248 LOC, upgraded), `codenames` (579 LOC) | Huge white space! Text/semantic UI in Roc excels at dossiers, cross-referenced clips, stamps, and deductive fill-in-the-blank ledgers. |
| Hypnospace Outlaw, Kingsway, Progressbar95, Inscryption, Windowkill | Meta-OS / diegetic window / fourth-wall games | **Missing** | Platform natural fit: `pkgs/id-explorer` desktop/windowing + `html-viewer` (1,717 LOC), `gopher-viewer` (1,474 LOC), `gemini-viewer` (1,501 LOC) | Zero games yet treat the Launchpad OS, window frames, or retro browsers as the playfield itself. |

### 1.5 Spatial, Deductive & Logic Puzzles (17 cited titles)

| Reference Title(s) | Sub-genre | Status | Mapped `pkgs/id/apps/` (exact dir names, LOC / notes) | Gap Analysis |
| --- | --- | --- | --- | --- |
| Sokoban / Stephen's Sausage Roll, A Monster's Expedition | Grid box-pushing / spatial constraint puzzle | **Covered** (Sokoban) / **Thin** (variants) | `sokoban` (669 LOC, `graph,graph.read`, 7 episodes), `traffic-jam` (800 LOC), `fifteen-puzzle` (616 LOC), `lantern-boxes` (253 LOC), `peg-solitaire` (537 LOC) | Classic Sokoban is solid; lacks 3D orientation/rotation/rolling-constraint depth (`Sausage Roll`, `Monster's Expedition`) and rule-rewriting puzzles. |
| Baba Is You, Patrick's Parabox | Rule-mutation / recursive-grid logic | **Missing** | Adjacent: `sokoban` (669 LOC), `prism-quay` (349 LOC, mirror/beam puzzles) | High-prestige indie puzzle gap; pure Roc grid semantics make deterministic rule-block evaluation (`NOUN IS PROP`) clean and provable. |
| 5D Chess | Multiverse / time-travel strategy | **Missing** | Adjacent: `chess` (1,965 LOC), `shogi` (895 LOC), `go` (692 LOC), `checkers` (1,580 LOC) | Strong classical board roster (`chess`, `shogi`, `go`, `checkers`, `reversi`, `backgammon`, `mancala`, `morris-mill`, `cairn`, `harbor-hex`, `connect-four`, `quarry-four`, `twelve-bridges`), no time-branching variant. |
| Outer Wilds, Tunic, Fez, Braid, Blue Prince, Animal Well | Knowledge-locked exploration / time-loop / drafting mansion | **Missing** | Adjacent: `obsidian` (712 LOC, `graph.read`), `rune-caverns` (439 LOC), `tidal-abbey` (310 LOC), `twelve-bridges` (394 LOC) | No knowledge-gated world or roguelike floorplan-drafting mystery (`Blue Prince` maps extraordinarily cleanly onto Roc + `id-graph`). |
| Chants of Sennaar | Language decipherment / glyph translation | **Missing** | Adjacent: `mini-crossword` (774 LOC), `word-search` (452 LOC), `set-daily` (674 LOC) | No conlang/glyph-notebook deduction game — natural synergy with `obsidian`/`notebook` notes. |
| Viewfinder, Manifold Garden, Gorogoa, Framed, Storyteller | Perspective / panel-reordering narrative puzzle | **Missing** | Adjacent: `pair-paths` (729 LOC), `compass-flip` (432 LOC), `shutter-nine` (254 LOC) | `Framed`/`Storyteller` comic-panel sequencing is very feasible in pure Roc + semantic web cards. |
| *(Classic paper-and-pencil logic corpus)* | *Bonus strong coverage in repo* | **Covered** | `nonogram-picross` (820 LOC), `slitherlink` (836 LOC), `masyu` (941 LOC), `kakuro` (917 LOC), `futoshiki` (897 LOC), `fillomino` (622 LOC), `shikaku` (411 LOC), `binairo` (395 LOC), `tents-and-trees` (436 LOC), `minesweeper` (443 LOC), `lantern-logic` (535 LOC), `window-tax` (569 LOC), `pentomino-tiling` (887 LOC), `eight-queens` (285 LOC), `knight-tour` (303 LOC), `river-crossing` (403 LOC), `atc-sequencing` (283 LOC), `cube-drills` (604 LOC) | Exceptional depth in deterministic daily logic puzzles! Opportunity: unify them with a shared daily-seed streak & `RunGraph` challenge board. |

### 1.6 Social, MMO, Grand-Strategy & Async Web (22 cited titles)

| Reference Title(s) | Sub-genre | Status | Mapped `pkgs/id/apps/` (exact dir names, LOC / notes) | Gap Analysis |
| --- | --- | --- | --- | --- |
| OSRS, Albion, Artifactsmmo | Sandbox RPG / crafting / market MMO | **Wave 4 Featured** (*on disk*) | `guildhall-frontier` (*on disk*, `players,graph,graph.read,chat.say`, escrow trades, auction house, quest DAGs, guilds, combat, chat) | Huge leap from baseline; `Artifactsmmo`-style programmable API bots (`core-arena` + `guildhall-frontier`) is a natural next layer. |
| EVE Online, Star Citizen | Player-driven space economy / logistics / corps | **Missing** | Adjacent: `sky-courier` (410 LOC), `harbor-auction` (401 LOC), `id-economy` (2,239 LOC), `id-social` (2,016 LOC) | No multi-sector market arbitrage, ship-loss economy, or territorial corp warfare. |
| Travian, OGame, Evony, Tribal Wars | Tick-based async empire / resource-raid web game | **Missing** | Adjacent: `emberhold` (416 LOC), `territory` (646 LOC, 8-player `players`), `citadel-race` (475 LOC) | Classic browser-game DNA; `id-live` + `id-sync` + `id-economy` make deterministic hourly-tick async empires straightforward. |
| Neptune's Pride, Subterfuge | Slow-burn real-time diplomacy & espionage | **Missing** | Adjacent: `territory` (646 LOC), `irc` (639 LOC), `hanabi` (950 LOC) | Extraordinary fit for `id-explorer` persistent notifications & DMs (`id-social` `Chat.Dm`): 1-week matches at 1 tick/hour. |
| Torn, NationStates | Text-first crime/economy RPG & policy simulator | **Missing** | Adjacent: `poll` (738 LOC), `phpbb` (689 LOC), `twitter` (550 LOC), `lending` (579 LOC) | `NationStates`-style daily dilemma bills mutating community graph stats is a low-LOC, high-retention fit. |
| Second Life, Habbo, Roblox, VRChat | Avatar social world / user-built rooms | **Covered** (at platform layer) | `pkgs/id-explorer/super/` (2.5D arcade hall, avatars, wardrobe, lanterns, postcards, proximity, boards), `lounge` (238 LOC, `players,chat.say`), `irc` (639 LOC), `whiteboard` (905 LOC), `sprite-studio` (629 LOC) | The Super Arcade IS the Habbo/lobby hub. Missing: player-placed furniture/custom minigame scripting inside personal rooms. |
| Foxhole, BattleBit, Rust, DayZ | Persistent war logistics / survival PvPvE | **Missing** | Adjacent: `guildhall-frontier` (*on disk*), `colony` (500 LOC) | Persistent FPS/real-time 3D is out of scope; an async/2D **Foxhole-style shared supply-chain war** maps well to `id-graph`. |
| Realm of the Mad God | Permadeath co-op bullet-hell MMO | **Missing** | Adjacent: `twinstick-arena` (890 LOC), `abyss-ledger` (*on disk*), *pending* `horde-vanguard` | Co-op permadeath boss rushes with shared `id-roguelike` tombstones (`ghosts_on_floor`) would be an instant featured title. |

---

## 1.7 Aptoide / Mobile Third-Party Store Genre Coverage (10 categories)

| Aptoide / Mobile Category | Status | Mapped `pkgs/id/apps/` (exact dir names, LOC) | Gap Analysis |
| --- | --- | --- | --- |
| Hyper-casual runners (endless lane/obstacle) | **Thin** | `cave-copter` (344 LOC, `graph`), `switchback` (335 LOC), `ribbon-rush` (289 LOC), `honey-run` (288 LOC), `river-crossing` (403 LOC), `rain-diver` (275 LOC), `paper-comet` (228 LOC), `orbit-sweep` (271 LOC) | Playable short runs exist, but lack endless escalating speed curves, one-thumb touch tuning, and daily combo/skin unlocks. |
| Merge puzzles (Suika / 2048 / cafe merge) | **Thin** | `tide-merge` (414 LOC, shell merge past 3 lighthouses), `trio-drop` (671 LOC, falling blocks) | Missing physics circle-drop merge (`Suika`), `2048`/`2248` number slide, and persistent recipe/cafe order merge (`Merge Inn`). |
| Idle / incremental tycoons | **Missing** | Adjacent: `compound-growth` (341 LOC utility), `colony` (500 LOC), `emberhold` (416 LOC) | Zero true offline-progress incremental/prestige tycoon (computing elapsed delta on load via `time.now` + `id-economy`). |
| Match-3 / tile-blast / sort puzzles | **Thin** | `pairs-parlor` (281 LOC), `domino-docks` (414 LOC), `compass-flip` (432 LOC), `set-daily` (674 LOC), `bricks` (567 LOC) | Missing classic swap match-3, water/color tube sort, triple-tile Mahjong match, and bubble-shooter/block-blast (`10×10`). |
| Trivia / word daily | **Thin** | `mini-crossword` (774 LOC), `word-search` (452 LOC), `codenames` (579 LOC), `qotd` (868 LOC), `study` (1,015 LOC), `bulls-and-cows` (248 LOC) | Missing Wordle-style 5-letter deduction, trivia blitz with community-authored questions (`poll`/`graph`), and anagram chains. |
| Tower defense | **Covered** (single app) | `tower-defense-grid` (540 LOC, 11×7 maze-rerouting grid, 6 waves) | Needs multiple maps, branching tower upgrades, endless mode, and map sharing via `id-graph`. |
| Drift / arcade racers | **Thin** | `comet-rally` (301 LOC, `graph`), `lantern-karts` (349 LOC), `dockyard-dash` (347 LOC), `slipstream-sleds` (310 LOC), `switchback` (335 LOC) | Solid seed variety; lacks drift-boost physics, lap ghosts via `id-replay-overlay`, and tournament brackets. |
| Physics slingshot | **Thin** | `artillery-wind` (422 LOC), `marble-roll` (493 LOC), `gravity-slalom` (647 LOC), `pinball-table` (783 LOC), `pinwheel-pier` (301 LOC), `brass-darts` (379 LOC) | Missing destructible-fortress `Angry Birds`-style catapult game (closest is `artillery-wind` turn-based hills). |
| Rhythm tap | **Covered** (single app) | `rhythm-lanes` (549 LOC, 4-lane seeded beat chart, tick-judged), `metronome-tap-tempo` (479 LOC utility) | Needs custom chart sharing via `id-graph`, WebAudio synthesis hooks, and multi-player head-to-head sync. |
| Pocket board / card / dice | **Covered** (deepest pillar!) | **Cards:** `bridge` (1,092), `cribbage` (1,270), `eights` (1,028), `euchre-table` (591), `freecell` (983), `gin-rummy` (1,145), `hanabi` (950), `hearts` (1,142), `holdem` (1,419), `oh-hell` (1,202), `orchard-eights` (315), `patience` (884), `pinochle` (1,158), `pyramid-sun` (309), `rummy-500` (1,184), `skat` (1,334), `spades` (1,190), `spider-solitaire` (935), `crest-tricks` (288), `gilded-draw` (340), `harbor-auction` (401), `twin-banco` (314), `velvet-twenty-one` (302). **Board:** `backgammon` (843), `checkers` (1,580), `chess` (1,965), `connect-four` (593), `go` (692), `harbor-hex` (427), `mancala` (585), `mexican-train` (1,039), `morris-mill` (270), `pebble-sow` (280), `reversi` (587), `shogi` (895), `tic-tac-toe` (446), `crown-crossing` (283), `ice-crown` (430), `quarry-four` (393), `tide-lines` (367), `twelve-bridges` (394). **Dice:** `craps` (552), `farkle` (713), `fleet-five` (258), `lantern-lanes` (454), `liars-dice` (1,012), `pig-picnic` (201), `poker-dice` (458), `shutter-nine` (254), `summit-bluff` (417), `summit-dice` (210), `vault-dice` (431), `yacht` (702). | **53+ polished titles** already ship. Main gap is wiring `players` + `id-social` lobbies (only `checkers`, `chess`, `glass-orchard`, `tide-lines` declare `players` today!). |

---

## 2. Aptoide / itch.io / Steam Trend Synthesis (2025–2026)

### 2.1 Steam: Supply Explosion, Hybridization & the "One More Run" Economy
- **Hyper-saturation vs. breakout niches:** Over **20,000 new games** launched on Steam in 2025 (20,282 by Chris Zukowski's tally), accelerating to ~69.5/day in 2026; roughly half finish with ≤10 reviews ([Steam Page Analyzer — Indie Game Sales Statistics](https://www.steampageanalyzer.com/blog/indie-game-sales-statistics)). Discoverability strongly favors high-clarity, instantly legible mechanic hooks.
- **Roguelike Deckbuilders surging (+93% YoY):** 224 tagged games released in 2025, jumping to 316 through September 2026. Critically, **7.8%** of the 2024–2025 cohort cleared 1,000 reviews vs. **4.2%** across all of Steam (1.9× baseline); deeper `$15–$19.99` titles achieved **22.7%** vs. `1.4%` at `$5–$9.99` ([Steam Page Analyzer — Roguelike Deckbuilder 2026 Niche Data](https://www.steampageanalyzer.com/niches/roguelike-deckbuilder)). Breakouts mix deckbuilding with every adjacent verb: coin pushers (*RACCOIN*), claw machines (*Dungeon Clawler*), tower defense (*Emberward*), grid tactics, and auto-battlers ([Steam Deckbuilders Fest 2026 Top Wishlists — GameGrin](https://www.gamegrin.com/news/steam-deckbuilders-fest-top-10-upcoming-games-by-wishlists/); [Steam Deckbuilders category](https://store.steampowered.com/category/deckbuilders)).
- **Co-op "Friendslop" & low-friction social replayability:** Low-cost, chaotic, clip-worthy co-op titles (*PEAK*, *Big Walk*, *Content Warning*) dominated Steam discourse in 2025–2026 ([PC Gamer](https://www.pcgamer.com/games/2025-was-the-year-friendslop-reigned-and-so-many-low-cost-ways-to-have-fun-with-your-pals-couldnt-have-come-at-a-better-time/); [Dot Esports — Best Indie Games 2026](https://dotesports.com/indies/guides/best-indie-games)). For `developing-today/code`, the lesson is clear: deterministic short-session games become social engines the moment you add `id-replay-overlay` failure ghosts and `players` co-op/spectate.
- **Automation & systemic sandboxes retain evergreen demand:** *Satisfactory* and continuous indie automation releases keep simulation/factory tags sticky because players produce shareable blueprints and optimization proofs ([SteamDB — Satisfactory](https://steamdb.info/app/526870/); [SteamDB — Recent Releases](https://steamdb.info/upcoming/?lastweek)).

### 2.2 itch.io: Zero-Install Browser Loops, Narrative/Deduction & Community Jams
- **Attention skew & narrative/sim strength:** Across itch.io's 17 predefined genres, median rating count is **0**, while mean engagement is led by **Visual Novel**, **Interactive Fiction**, **Simulation**, and **Role Playing** — whereas **Action** and **Platformer** are heavily oversupplied and underperform on ratings per upload ([Indie Game Insights — itch.io 2025 Genre Study](https://indiegameinsights.dev/blog/itch_2025)). This validates our prioritization of **deep simulation, deduction/mystery, and RPG systems** over yet another generic platformer.
- **Showcase & curation culture:** The inaugural 2026 itch.io Showcase highlighted 70+ global indie titles ([player.gg — Itch.io Showcase 2026](https://player.gg/events/itch-dot-io-showcase-2026)), while store tags heavily surface `Pixel Art`, `No AI`, `Atmospheric`, `Psychological Horror`, and `Game Jam` micro-experiments ([itch.io Top Tags](https://itch.io/tags); [itch.io Genre Tags](https://itch.io/tags/genres)).
- **Platform takeaway:** Instant browser play (WASM with zero install) is a decisive distribution edge — exactly what our `roc-web-wasm` + `pkgs/id-explorer` arcade provides when paired with rich metadata and real screenshots (Wave 6).

### 2.3 Aptoide & Alternative Mobile Stores: Open Distribution & Snackable Hybrid Loops
- **Alternative store momentum:** Aptoide now exceeds **1M+ apps and 400M users**, expanding to iOS under EU DMA pressure alongside regional stores like Huawei AppGallery and ONE Store ([Mistplay — Mobile Gaming Trends 2025](https://business.mistplay.com/resources/mobile-gaming-trends-2025); [Mobidictum — Aptoide CEO Interview](https://mobidictum.com/aptoide-paulo-trezentos-interview/)).
- **Casual/hybrid-casual dominance in 2026:** In a flat casual market ([AppMagic — Casual Games Report H1 2026](https://appmagic.rocks/research/casual-report-H12026)), Aptoide's live trending and latest charts are dominated by **Suika/merge hybrids** (*Merge Inn*, *Gossip Harbor*, *Merge Cat*), **color/water/arrow sort puzzles** (*Sort Puzzle*, *Pixel Sand Sort*, *Fruit Flow*), **block-blast/tile-match** (*Block Puzzle Jam*, *Tile Discover*), **idle RPG/tycoons** (*Idle CPU*, *Divine Throne*, *Merge Critters*), **tower/room defense** (*Knock Knock: Room Defense*), **physics racers**, and **"No-Wifi / All-in-One" offline mini-game packs** ([Aptoide Home](https://en.aptoide.com/); [Aptoide Casual Trending](https://en.aptoide.com/group/games/sub/casual/trending?page=3); [Aptoide Casual Latest](https://en.aptoide.com/group/games/sub/casual/latest)).
- **Platform takeaway:** Our 291-app Launchpad already beats every "All-in-One Offline Mini-Games" bundle on breadth and purity; filling **merge/sort/idle/match-3** gaps plus adding **mobile touch polish** makes the warehouse immediately competitive on phone viewports.

---

## 3. Twelve Original ID-Graph-Only & Multi-Host Exclusive Game Blueprints

These 12 original concepts **cannot exist as isolated single-player binaries**: each requires the `developing-today` ID Graph (`graph` / `graph.read`), `players` multiplayer, cross-app persistent items/currency/reputation, and/or simultaneous `id-replay-overlay` ghost armies.

> **Platform invariants honored by every blueprint:**
> - Graph mutations are **pure proposals** via `Graph.plan` (≤1,024 ops, ≤8 MiB JSON, safe-integer values, raw descriptor IDs only; host enforces authorization).
> - Leaderboards & run records use `RunGraph` (`id.run/v1`, `id.leaderboard/v1`) and strictly reject `AssistedRun` and excluded titles (`pool`, `super-backroom-pool`).
> - Economy math uses `id-economy` `U64` minor units (no floats, conservation checks, revision-bumped two-phase escrow).
> - Super Arcade placement uses `curation.mjs` `richnessScore` bonuses (`hasReplayOverlay +12`, `hasProgression +10`, `graphIntegrated +8`, GUI base `300`).

---

### Blueprint 1: **Heirloom Bazaar** (Cross-Game Shared Auction House & Reliquary)
- **Pitch:** A single living auction house and museum where verified rare drops, crafted contraptions, high-score trophies, and cursed relics earned in *any* Roc app (`abyss-ledger`, `deck-delver`, `guildhall-frontier`, `falling-sand-lab`, `rune-caverns`) can be appraised, traded, loaned, or auctioned with full provenance chains.
- **Schema Triples (`Graph.plan`):**
  - `Link(item_id, "minted_by_run", run_id, "abyss-ledger floor 10 kill", false)`
  - `Link(item_id, "owned_by", player_id, "", false)`
  - `Link(item_id, "provenance_prev", prior_owner_event_id, "escrow_trade", false)`
  - `TextProperty(item_id, "origin_app", "abyss-ledger")` · `IntProperty(item_id, "rarity_bps", 9850)` · `IntProperty(listing_id, "buyout_minor", 250000)` · `BoolProperty(item_id, "soulbound", false)`
- **Player Loops:** (1) Earn/craft items in source apps → host mints signed provenance node. (2) List, bid, buyout, or propose 2-party swaps with live chat negotiation. (3) Inspect multi-hop ownership lineages & loan relics to guildmates for a % fee.
- **Anti-Cheat / Determinism:** `id-economy` `Currency` supply conservation invariants (`conserved`), `Trade` atomic two-phase escrow (any `offer_changed` clears both locks & bumps `revision`), `Auction` deterministic tie-break `(effective_price ASC, ends_at ASC, id ASC)`, and host verification of source `id.run/v1` mint signatures.
- **Shared Packages:** `id-economy`, `id-graph`, `id-social`, `id-rpg-core` (`Inventory`), `id-sync`.
- **Super Arcade Placement & Tags:** **Arcade Front-Bank / Central Hub Annex** (richness score ≈ `408` if GUI+verified+graph+prog). Tags: `["economy", "auction", "cross-app", "id-graph", "multiplayer", "trading"]`.

---

### Blueprint 2: **Contagion Atlas** (Propagating Blueprint, Dungeon & Virus World Graph)
- **Pitch:** A persistent MMO-lite world map where player-authored puzzle rooms (`sokoban`), cellular viruses/alloys (`falling-sand-lab`), enemy bots (`core-arena`), and dungeon floors (`abyss-ledger`) physically propagate across connected districts — mutating neighboring nodes when players fail to contain or solve them.
- **Schema Triples:**
  - `Link(sector_a, "route_to", sector_b, "freight_corridor", true)`
  - `Link(blueprint_id, "deployed_at", sector_a, "strain_v3", false)`
  - `Link(blueprint_id, "authored_by", player_id, "", false)`
  - `TextProperty(blueprint_id, "app_kind", "core-arena")` · `IntProperty(sector_a, "infection_bps", 4200)` · `IntProperty(blueprint_id, "clear_count", 7)`
- **Player Loops:** (1) Deploy a custom solvable puzzle/bot/sand-strain at a frontier node. (2) Defenders across the network run the node inside its native app to quarantine it. (3) Unbeaten strains replicate down outgoing `route_to` edges on each global tick, shifting district control.
- **Anti-Cheat / Determinism:** Author must submit a **verified deterministic clear proof** (`id.run/v1` seed + input log) before any puzzle/dungeon can propagate (prevents impossible soft-lock traps). Deterministic tick propagation via `id-live` + `id-rng`.
- **Shared Packages:** `id-graph`, `id-sim-sdk`, `id-live`, `id-sync`, `id-roguelike`, `id-replay-overlay`.
- **Super Arcade Placement & Tags:** **Arcade Top-24 (promoted via `graphIntegrated + hasReplayOverlay`)**. Tags: `["mmo-lite", "async", "ugc", "cross-app", "id-graph", "containment"]`.

---

### Blueprint 3: **Vaultbreak** (Async Heist & Counter-Hack Graph Over Real User Vaults)
- **Pitch:** Every player's `core-arena` defense scripts, `wireguard-planner` subnets, `chmod-bitmask` ACLs, and `bulls-and-cows`/logic locks compile into a real graph-linked security vault protecting their cosmetic badges and in-game vault bounty. Other players mount async reconnaissance, heist attempts, and counter-traces.
- **Schema Triples:**
  - `Link(vault_id, "owned_by", player_id, "", false)`
  - `Link(vault_id, "guard_layer", layer_id, "depth=2", false)`
  - `Link(heist_id, "targets_vault", vault_id, "", false)`
  - `Link(heist_id, "replay_ref", overlay_doc_id, "", false)`
  - `IntProperty(vault_id, "bounty_minor", 15000)` · `BoolProperty(heist_id, "trace_detected", true)`
- **Player Loops:** (1) Wire 3–5 defensive layers (firewall subnet, bot trap, code lock) and stake a honeypot bounty. (2) Attackers scan public graph edges, breach layers sequentially, and extract shards. (3) Defenders watch the **full `id-replay-overlay` ghost** of every failed/succeeded breach and patch weaknesses.
- **Anti-Cheat / Determinism:** Commit-reveal SHA-256 vault secrets (`id-hash`), deterministic VM tick cap (`id-live` + `core-arena` pattern), strictly non-destructive (never exposes real user private files/tokens — operates on sandboxed game descriptors only).
- **Shared Packages:** `id-graph`, `id-hash`, `id-replay-overlay`, `id-economy`, `id-social`, `id-mastermind`.
- **Super Arcade Placement & Tags:** **Arcade Top-24 or Security District Featured** (Warehouse District: `cipher-alley`). Tags: `["hacking", "heist", "async-pvp", "programming", "id-graph", "replay-overlay"]`.

---

### Blueprint 4: **Bloodline Ascent** (Network-Wide Ancestor & Lineage Roguelike)
- **Pitch:** A permadeath roguelike where your fallen characters don't just leave a tombstone — they persist in a shared family-tree DAG across **all players**. Descendants inherit mutated traits, haunted curses, equipment heirlooms, and summonable **ancestor ghost replays** from real runs played by friends and strangers.
- **Schema Triples:**
  - `Link(hero_child, "child_of", hero_parent, "inherited:storm_eye", false)`
  - `Link(hero_id, "slain_by", nemesis_id, "floor=7 x=11 y=4", false)`
  - `Link(hero_id, "carried_heirloom", item_id, "", false)`
  - `IntProperty(hero_id, "generation", 14)` · `IntProperty(hero_id, "ascension_heat", 6)` · `TextProperty(hero_id, "death_cause", "ash_wyrm_breath")`
- **Player Loops:** (1) Draft a descendant from your own or a community ancestor node. (2) Delve a seeded dungeon where past ancestors fight/die beside you via `id-replay-overlay`. (3) Either avenge a killer (`slain_by` bounty clears) or pass a stronger relic + mutation down the DAG.
- **Anti-Cheat / Determinism:** `id-roguelike` `RunHistory` immutable append ledger + `Progression` monotonic heat curves (`0..=20`), `RunGraph` provenance checks (no `AssistedRun`), bounded ancestor-trait budget to prevent exponential stat runaway.
- **Shared Packages:** `id-roguelike`, `id-rpg-core`, `id-replay-overlay`, `id-graph`, `id-social`.
- **Super Arcade Placement & Tags:** **Arcade Top-24** (companion cabinet beside `abyss-ledger`). Tags: `["roguelike", "lineage", "ghost-army", "permadeath", "id-graph", "coop-async"]`.

---

### Blueprint 5: **Continental Foundry** (Multi-App Collaborative Supply-Chain Graph)
- **Pitch:** A persistent cooperative grand-logistics game (inspired by *Foxhole* meets *Factorio*) split across specialized Roc apps: miners dig in `tunnel-digger`/`basalt-borough`, chemists tune recipes in `falling-sand-lab`, engineers size power/pipes in `battery-pack-calc`/`solar-tilt-planner`, haulers route in `sky-courier`/`traffic-flow-sim`, and builders reinforce `guildhall-frontier` keeps.
- **Schema Triples:**
  - `Link(depot_id, "supplies", factory_id, "raw_basalt", false)`
  - `Link(shipment_id, "manifest_item", commodity_id, "qty=40", false)`
  - `Link(region_id, "controlled_by", guild_id, "", false)`
  - `IntProperty(shipment_id, "eta_tick", 408210)` · `IntProperty(depot_id, "stock_minor", 1200)`
- **Player Loops:** (1) Check regional shortage board (graph query over deficits). (2) Play *any* linked specialty app to fulfill a work order. (3) Host settles freight arrival, awards guild reputation + trade scrip, and advances front-line siege/defense progress.
- **Anti-Cheat / Determinism:** Conservation laws across every transfer edge via `id-economy` `Currency` + `id-sync` `Outbox`/`Cursor` idempotent event logs (`OrderedLog`), rate-capped per-player hourly contribution so no single bot floods a sector.
- **Shared Packages:** `id-graph`, `id-economy`, `id-sync`, `id-social`, `id-utility-kit`, `id-sim-sdk`.
- **Super Arcade Placement & Tags:** **Warehouse Featured Hub (`freight-line` main station, direct Tube intake)**. Tags: `["logistics", "supply-chain", "coop", "cross-app", "mmo-lite", "id-graph"]`.

---

### Blueprint 6: **Ghost Armada** (100-Replay Simultaneous Ghost-Army Trials)
- **Pitch:** Precision speedrun, maze, and boss-dodge gauntlets where every room renders **up to 64 real past attempts simultaneously** — yours, friends', and server-record holders' — using `id-replay-overlay`. Bonus mechanic: **Spectral Draft** lets you race *against* a curated swarm of ghosts where surviving corpses permanently mark hazard sightlines.
- **Schema Triples:**
  - `Link(attempt_id, "on_track", track_seed_id, "", false)`
  - `Link(attempt_id, "by_player", player_id, "", false)`
  - `Link(track_seed_id, "best_overlay", overlay_doc_id, "", false)`
  - `IntProperty(attempt_id, "clear_ticks", 842)` · `IntProperty(attempt_id, "death_x", 18)` · `IntProperty(attempt_id, "death_y", 7)`
- **Player Loops:** (1) Join daily seeded gauntlet (extends `echo-spire`, `comet-rally`, `maze-race`, `cave-copter`). (2) Scrub, slow-mo (`25`–`1600`×100 speed), filter (`WinnersOnly` / `FailuresOnly` / `ByPlayer`), and race live beside the ghost army. (3) Publish a new personal best or "most dramatic fail" clip to Super Arcade boards.
- **Anti-Cheat / Determinism:** Fixed-point integer kinematics (`id-sim-sdk` `Fixed`), deterministic input replay re-simulated server-side before updating `id.leaderboard/v1`, `RunGraph` blocks `AssistedRun` and excluded tables.
- **Shared Packages:** `id-replay-overlay`, `id-graph`, `id-sim-sdk`, `id-live`, `id-rng`.
- **Super Arcade Placement & Tags:** **Arcade First Bank adjacent (`echo-spire` companion)**. Tags: `["speedrun", "ghosts", "replay-overlay", "precision", "leaderboard", "id-graph"]`.

---

### Blueprint 7: **Echoes of Four** (Time-Loop Clone Co-Op & PvP — *Lemnis Gate* / *Quantum League* meets `id-replay-overlay`)
- **Pitch:** Turn-based real-time tactics played across 4 sequential 10-second time loops. On Loop 1 you pilot Operative A; on Loop 2 Operative A **replays deterministically as a live ghost** while you pilot B to save A, interrupt the rival's Loop 1 ghost, or capture a relay — escalating into a chaotic 4v4 paradox battle.
- **Schema Triples:**
  - `Link(match_id, "round_stream", loop_doc_id, "side=blue loop=3", false)`
  - `Link(match_id, "rival_pair", player_a, "vs", true)`
  - `IntProperty(match_id, "current_loop", 3)` · `IntProperty(loop_doc_id, "seed", 99412)` · `BoolProperty(match_id, "committed", true)`
- **Player Loops:** (1) Commit Loop *k* inputs under SHA-256 hash. (2) Reveal & simulate all previous loops simultaneously with `Overlay.sample_at`. (3) Plan Loop *k+1* using timeline scrubbing to turn past deaths into baits or shields.
- **Anti-Cheat / Determinism:** Simultaneous commit-reveal (`id-hash` `Sha256`) prevents reactive peeking; pure deterministic tick resolution (`id-live` `Frame` + `id-sim-sdk` `ComponentWorld`) guarantees identical playback on every peer.
- **Shared Packages:** `id-replay-overlay`, `id-live`, `id-sim-sdk`, `id-hash`, `id-graph`, `id-social`.
- **Super Arcade Placement & Tags:** **Arcade Top-24 (high novelty multiplayer showcase)**. Tags: `["time-loop", "tactics", "async-pvp", "replay-overlay", "multiplayer", "id-graph"]`.

---

### Blueprint 8: **Archivist's Conspiracy** (Shared Forensic Investigation & Living Mystery Graph)
- **Pitch:** A collaborative *Obra Dinn* / *Golden Idol* / *Her Story* mystery where clues are **real cross-app documents**: a forged ledger in `sheets`, a chat whisper in `irc`, a cropped pixel trail in `image-viewer`/`sprite-studio`, a linked diary in `obsidian`, and an anomaly in `graph-explorer`. Every player pins hypotheses onto the shared evidence graph and votes on theories.
- **Schema Triples:**
  - `Link(clue_id, "cites_doc", artifact_id, "line 14 discrepancy", false)`
  - `Link(theory_id, "links_suspect", npc_id, "motive=debt", false)`
  - `Link(theory_id, "proposed_by", player_id, "", false)`
  - `TextProperty(clue_id, "source_app", "obsidian")` · `IntProperty(theory_id, "confidence_bps", 7800)` · `BoolProperty(case_id, "solved", false)`
- **Player Loops:** (1) Receive a sealed case file with 20+ interlinked app artifacts. (2) Cross-reference timestamps, hashes, and notes; link contradictions in the ID Graph. (3) Submit final indictment triple-set; solved cases archive permanently in the Hall of Cases with credited investigators.
- **Anti-Cheat / Determinism:** Case solution hash committed via `Sha256`/`Blake3` in `case_id` before launch; player submissions checked against exact normalized triple digest with rate-limited guesses (preventing brute force).
- **Shared Packages:** `id-graph`, `id-hash`, `id-social`, `id-journal`, `id-interaction`.
- **Super Arcade Placement & Tags:** **Warehouse Featured (`knowledge-court` / next to `graph-explorer` & `obsidian`)**. Tags: `["mystery", "deduction", "coop", "cross-app", "narrative", "id-graph"]`.

---

### Blueprint 9: **Diplomacy at Dawn** (Slow-Burn Async Space/Sea Espionage — *Neptune's Pride* + *Subterfuge*)
- **Pitch:** Week-long 8-to-24-player strategic campaigns advancing 1 deterministic tick every 30–60 minutes. Every alliance, secret betrayal, intelligence leak, and trade embargo is a real signed graph edge and encrypted/scoped `id-social` DM thread.
- **Schema Triples:**
  - `Link(faction_a, "treaty", faction_b, "non_aggression", true)`
  - `Link(fleet_id, "in_transit_to", star_id, "eta_tick=148", false)`
  - `Link(intel_id, "leaked_from", player_a, "verified_snapshot", false)`
  - `IntProperty(star_id, "garrison", 240)` · `IntProperty(match_id, "tick_interval_ms", 1800000)`
- **Player Loops:** (1) Log in twice a day for 5 minutes: review `id-live` tick delta, negotiate via `Chat.Dm` / `Group` alliances. (2) Issue delayed orders and broker intel trades via `id-economy`. (3) End-of-season graph renders a complete timelapse of treaties, betrayals, and territorial flips.
- **Anti-Cheat / Determinism:** `id-hidden-view` ensures per-viewer fog-of-war projections (no client receives enemy hidden orders), `id-sync` `LogicalClock` + `OrderedLog` preserves exact command cutoffs per tick boundary, and `id-hash` signs leaked intel snapshots so players can prove or forge rumors!
- **Shared Packages:** `id-hidden-view`, `id-social`, `id-economy`, `id-sync`, `id-graph`, `id-live`.
- **Super Arcade Placement & Tags:** **Warehouse Strategy Hall (`grand-hall`) + Arcade Lounge kiosk**. Tags: `["grand-strategy", "diplomacy", "async", "multiplayer", "hidden-info", "id-graph"]`.

---

### Blueprint 10: **CoreMesh Federation** (Inter-Arcade Bot-War & Protocol Tournament Graph)
- **Pitch:** Connects player scripts from `core-arena`, `loomdeep`, and `chip8` into an always-on Swiss tournament federation. Players publish compact bytecode/instruction bots to the graph; leagues auto-pair bots across time zones, detect counter-metas, and stream multi-bot battle replays to the Super Arcade walls.
- **Schema Triples:**
  - `Link(bot_id, "competes_in", season_id, "division=gold", false)`
  - `Link(match_id, "winner", bot_a, "ticks=28", false)`
  - `Link(bot_id, "forked_from", parent_bot_id, "", false)`
  - `TextProperty(bot_id, "vm_kind", "core-arena-v1")` · `IntProperty(bot_id, "elo_x10", 14820)` · `IntProperty(match_id, "seed", 77211)`
- **Player Loops:** (1) Tune bot script in `core-arena`/`loomdeep`, run local sparring. (2) Publish immutable versioned bot node to the Federation graph. (3) Watch nightly bracket replays (`id-replay-overlay`) and fork public retired bots (lineage tracked via `forked_from`).
- **Anti-Cheat / Determinism:** Sandboxed instruction-budget VM (fixed PC cycle cap, zero host I/O), deterministic seeded round-robin executed on authoritative host workers, `id-economy` wager/bounty pots optional with strict play-chip caps.
- **Shared Packages:** `id-replay-overlay`, `id-graph`, `id-roguelike` (`RunHistory`), `id-economy`, `id-live`, `id-rng`.
- **Super Arcade Placement & Tags:** **Arcade Front-Bank / Tournament Wall** (paired with `core-arena` & `loomdeep`). Tags: `["programming", "bot-wars", "tournament", "esports", "replay-overlay", "id-graph"]`.

---

### Blueprint 11: **Arcadia Commons** (Collaborative OS-in-OS Meta-World & Player Rooms)
- **Pitch:** Turns the `id-explorer` Launchpad itself into a living *Hypnospace Outlaw* × *Habbo* × *Blue Prince* floorplan. Every player owns a linkable room node whose doors, puzzles, guestbooks, arcade cabinets, and hidden clues link directly to other players' rooms and real Launchpad apps — forming an emergent player-built labyrinth.
- **Schema Triples:**
  - `Link(room_a, "door_north", room_b, "requires:silver_key", false)`
  - `Link(room_a, "hosts_cabinet", app_id, "variant=mirror_seed", false)`
  - `Link(guestbook_id, "signed_by", player_id, "visit_note", false)`
  - `TextProperty(room_a, "theme", "lantern-pier")` · `BoolProperty(room_a, "public_indexed", true)`
- **Player Loops:** (1) Claim a room, furnish it with sprites from `sprite-studio`, place a custom-variant cabinet (leveraging `tube.mjs` machine-specific seeds), and wire doors/riddles. (2) Visitors explore room chains via `tube.mjs`, sign guestbooks, and collect door keys across apps. (3) Curated chains promote to weekly Super Arcade Tours.
- **Anti-Cheat / Determinism:** Strict `id-social` handle/content filtering + `curation.mjs` URL allowlist (no arbitrary external URLs from room updates — local valid app IDs only), deterministic key-gate evaluation, bounded room-node degree limits.
- **Shared Packages:** `id-graph`, `id-social`, `id-sprites`, `id-layout`, `id-scene`, `id-sync`.
- **Super Arcade Placement & Tags:** **Super Arcade Backroom / Tube Expansion** (native extension of `tube.mjs` + `cabinet-registry.json`). Tags: `["meta-os", "ugc", "rooms", "exploration", "social", "id-graph"]`.

---

### Blueprint 12: **Lexicon Ledger** (Shared Language-Decipherment & Daily World-Lore Game)
- **Pitch:** A *Chants of Sennaar* × *Wikipedia Speedrun* × *NationStates* community puzzle: every week a procedural civilization generates a 120-glyph language embedded in shared app outputs (poems, trade receipts, dungeon epitaphs, policy bills). Players propose glyph translations, stake reputation on definitions, and watch consensus dictionaries unlock new rooms across the network.
- **Schema Triples:**
  - `Link(proposal_id, "defines_glyph", glyph_id, "water/tide", false)`
  - `Link(proposal_id, "supported_by", tablet_id, "line=3", false)`
  - `Link(player_id, "staked_on", proposal_id, "rep=25", false)`
  - `IntProperty(glyph_id, "consensus_bps", 8400)` · `BoolProperty(glyph_id, "canon_locked", false)`
- **Player Loops:** (1) Encounter untranslated tablets while playing `abyss-ledger`, `rune-caverns`, `qotd`, or `tidal-abbey`. (2) Cross-reference context in `obsidian`/`notebook` and submit glyph hypotheses. (3) Once consensus or Oracle verification locks a glyph, **every player's UI** globally swaps that glyph for its translated word — unlocking the season's final vault.
- **Anti-Cheat / Determinism:** Season lexicon generated deterministically from a `Sha256`-committed seed (verifiable post-season so no retroactive rigging); reputation staking uses `id-economy` `Currency` conservation with anti-Sybil per-account stake caps.
- **Shared Packages:** `id-graph`, `id-social`, `id-economy`, `id-hash`, `id-journal`, `id-rng`.
- **Super Arcade Placement & Tags:** **Warehouse Cultural Wing (`scriptorium`) + Arcade Daily Kiosk**. Tags: `["puzzle", "language", "coop", "daily", "cross-app", "id-graph"]`.

---

## 4. Priority Roadmap

| Tier | Horizon & Effort | Deliverables | Existing Assets Reused | Exit / Verification Signal |
| --- | --- | --- | --- | --- |
| **Tier 1 — Quick Wins** | 1–2 sprints (low-to-medium LOC, high ratio of fun/effort) | 1. Finish remaining Wave 4 featured apps: `horde-vanguard` & `sand-factory`.<br>2. Add `players` multiplayer lobby wiring to top 10 existing board/card/dice games (`holdem`, `cribbage`, `spades`, `hearts`, `go`, `shogi`, `backgammon`, `liars-dice`, `codenames`, `hanabi`).<br>3. Ship 4 high-demand mobile/indie gaps: **Suika-style physics merge** (`melon-tide`), **Wordle/deduction daily** (`five-glyph`), **Color/water sort puzzle** (`flask-sort`), **Idle prestige tycoon** (`clockwork-mint`).<br>4. Launch **Blueprint #6 (`Ghost Armada`)** as an overlay wrapper over `echo-spire`, `comet-rally`, `maze-race`, and `cave-copter`. | `id-replay-overlay`, `id-dice-scorecard`, `id-solitaire`, `id-hidden-view`, `id-social`, `id-utility-kit`, `id-economy` | All titles pass `roc_app_census.py --check`, `RunGraph` rejects `AssistedRun`, Super Arcade 24-slot rotation shows `richnessScore` lift, mobile touch tests pass. |
| **Tier 2 — Deep Strategy & Signature Indie Genres** | 3–5 sprints (medium-to-high LOC, featured differentiation) | 1. **Rule-mutation logic** (`axiom-blocks`, *Baba Is You*-style pure Roc evaluator).<br>2. **Grid push/pull tactical roguelike** (`bastion-turn`, *Into the Breach* / *FTL* hybrid).<br>3. **Forensic document mystery** (`case-file-zero`, *Obra Dinn* / *Golden Idol* using cross-app artifacts — **Blueprint #8**).<br>4. **Blueprint #3 (`Vaultbreak`)** async heist/counter-hack game over `core-arena` + `wireguard-planner` layers.<br>5. **Blueprint #7 (`Echoes of Four`)** time-loop clone tactics built directly on `id-replay-overlay`.<br>6. **Blueprint #10 (`CoreMesh Federation`)** automated Swiss tournament ladder for `core-arena` / `loomdeep` / `chip8`. | `id-graph`, `id-hash`, `id-replay-overlay`, `id-roguelike`, `id-rpg-core`, `id-sim-sdk`, `id-live` | Deterministic input-replay re-simulation matches 100% across `roc-stdio` and `roc-web-wasm`; zero client-side hidden-state leaks (`id-hidden-view` oracle tests). |
| **Tier 3 — Persistent MMO-Lite & Cross-App Ecosystem** | 6+ sprints (multi-app graph infrastructure + hosted DO/NATS sync) | 1. **Blueprint #1 (`Heirloom Bazaar`)** live cross-game auction house with verified `id.run/v1` minting.<br>2. **Blueprint #4 (`Bloodline Ascent`)** shared network ancestor DAG powering `abyss-ledger` & `rune-caverns`.<br>3. **Blueprint #2 (`Contagion Atlas`)** propagating UGC puzzle/bot/sand frontier map.<br>4. **Blueprint #5 (`Continental Foundry`)** multi-app cooperative logistics war.<br>5. **Blueprint #9 (`Diplomacy at Dawn`)** week-long async treaty/espionage campaigns.<br>6. **Blueprint #11 (`Arcadia Commons`)** & **Blueprint #12 (`Lexicon Ledger`)** turning Super Arcade & Launchpad into a living player-built world. | Full stack: `id-graph` + `id-economy` + `id-social` + `id-sync` + `id-live` + `id-hidden-view` + `id-sprites` + `pkgs/id-explorer/super/` | End-to-end workerd/DO integration tests: conservation of currency under concurrent trades, zero unauthorized `Graph.plan` writes, bounded tail queries under 10× room traffic, and restart-recovery replay fixtures. |

---

## Appendix — Source Index

### Repository Sources Verified
- `doc/roc-arcade-program/CENSUS.json` & `doc/roc-arcade-program/CENSUS.md` (285 apps, 43 packages baseline)
- `doc/roc-arcade-program/REQUIREMENTS.md` & `doc/roc-arcade-program/STATUS.md`
- `pkgs/id/apps/*/app.toml` & READMEs (live disk scan: 291 apps on 2026-12-19)
- `pkgs/id/packages/id-graph/README.md` (`Graph.plan`, `RunGraph`)
- `pkgs/id/packages/id-economy/README.md` (`Currency`, `Trade`, `Auction`)
- `pkgs/id/packages/id-social/README.md` (`Identity`, `Chat`, `Group`)
- `pkgs/id/packages/id-roguelike/README.md` (`RunHistory`, `Progression`)
- `pkgs/id/packages/id-rpg-core/README.md` (`Health`, `Inventory`, `Npc`, `Quest`, `Combat`)
- `pkgs/id/packages/id-replay-overlay/README.md` (`Overlay`)
- `pkgs/id/packages/id-utility-kit/README.md` (`Workspace`)
- `pkgs/id/packages/id-live/README.md` & `pkgs/id/packages/id-sync/README.md`
- `pkgs/id-explorer/super/curation.mjs`, `pkgs/id-explorer/super/curation.md`, `pkgs/id-explorer/super/tube.md`

### External Sources Consulted (Web Search, 2026-12-19)
- Steam Page Analyzer — *Roguelike Deckbuilder Games on Steam: 2026 Niche Data*: https://www.steampageanalyzer.com/niches/roguelike-deckbuilder
- Steam Page Analyzer — *How Many Copies Do Indie Games Sell? (2025–2026)*: https://www.steampageanalyzer.com/blog/indie-game-sales-statistics
- GameGrin — *Steam Deckbuilders Fest Top 10 Upcoming Games by Wishlists (2026)*: https://www.gamegrin.com/news/steam-deckbuilders-fest-top-10-upcoming-games-by-wishlists/
- Steam Store — *Deckbuilders Category*: https://store.steampowered.com/category/deckbuilders
- SteamDB — *Satisfactory*: https://steamdb.info/app/526870/ & *Recent Releases*: https://steamdb.info/upcoming/?lastweek
- PC Gamer — *2025 was the year friendslop reigned*: https://www.pcgamer.com/games/2025-was-the-year-friendslop-reigned-and-so-many-low-cost-ways-to-have-fun-with-your-pals-couldnt-have-come-at-a-better-time/
- Dot Esports — *Best Indie Games 2026*: https://dotesports.com/indies/guides/best-indie-games
- Indie Game Insights — *What genres were popular on Itch in 2025?*: https://indiegameinsights.dev/blog/itch_2025
- player.gg — *Itch.io Showcase 2026*: https://player.gg/events/itch-dot-io-showcase-2026
- itch.io — *Top Tags* & *Genre Tags*: https://itch.io/tags, https://itch.io/tags/genres
- Mistplay — *7 Mobile Gaming Trends at the Forefront of 2025*: https://business.mistplay.com/resources/mobile-gaming-trends-2025
- Mobidictum — *Rise of alternative app stores with Aptoide*: https://mobidictum.com/aptoide-paulo-trezentos-interview/
- AppMagic — *Casual Games Report H1 2026*: https://appmagic.rocks/research/casual-report-H12026
- Aptoide — *Home*, *Casual Trending*, *Casual Latest*: https://en.aptoide.com/, https://en.aptoide.com/group/games/sub/casual/trending?page=3, https://en.aptoide.com/group/games/sub/casual/latest
