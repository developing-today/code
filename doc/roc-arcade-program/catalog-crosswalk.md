# ROC Arcade Catalog Crosswalk (`#28437` — All 1,413 Verbatim Entries)

> Machine-generated and verified by `pkgs/id/scripts/reconcile_roc_arcade_catalog.py` (100% offline deterministic).
> Reconciles every single entry across Master Epic `#28437`, Spec 1/3 `#28438` (199 Line-48 tags), and Sets 1–10 (`#28445`–`#28446`, `#28448`–`#28455`; 1,214 numbered entries `#1`–`#1214`, including all 148 hardware targets `#646`–`#793` in `#28451`).

## Live Repository Snapshot

| Metric | Value |
| --- | ---: |
| Total Reconciled `#28437` Entries | **1413** (`1214` numbered + `199` tags) |
| Existing `pkgs/id/apps/*/app.toml` Manifests | **393** |
| Registered VMs (`system-registry.mjs`) | **25** |
| Vendored Commercial-Safe Cartridges (`vendored-cartridges.json`) | **1438** |
| Enriched Launchpad Metadata Entries (`app-metadata.json`) | **394** (160 distinct vocab tokens) |
| Hardware Platform Targets (`#28451` -> `platforms/HARDWARE_TARGETS.md`) | **148 / 148** |

## Zero-Loss Classification Summary (1,413 / 1,413)

| Bucket | Count | Scope | Semantics |
| --- | ---: | --- | --- |
| `implemented:<slug>` | **22** | Numbered (`#1`–`#1214`) | Verified existing app in `pkgs/id/apps/<slug>/app.toml` directly fulfilling classic/public-concept/generic entry |
| `vm-supported:<systemId>` | **2** | Numbered (`#1`–`#1214`) | Verified registered VM in `pkgs/id-explorer/platforms/system-registry.mjs` (outside Set 6 hardware list) |
| `platform-target` | **148** | Numbered (`#646`–`#793`) | Complete `#28451` hardware/platform targets documented in [`platforms/HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `alias-of:#<id>` | **15** | Numbered (`#1`–`#1214`) | Verified exact duplicate or speech-to-text alias pointing to canonical non-alias entry |
| `reference-ip` | **1016** | Numbered (`#1`–`#1214`) | Named commercial or external IP reference (never cloned); annotated with original genre & verified closest Roc counterparts |
| `planned-original:<slug>` | **11** | Numbered (`#1`–`#1214`) | Non-trademarked original concept on the roadmap (auto-upgrades to `implemented:<slug>` when manifest lands) |
| `tag-present` | **38** | Tags (`T1`–`T199`) | Direct exact/canonical tag or genre present verbatim in `pkgs/id-explorer/src/app-metadata.json` |
| `tag-mapped` | **161** | Tags (`T1`–`T199`) | Mapped to 1+ verified existing tokens in `app-metadata.json` with taxonomy bridge note |
| **TOTAL** | **1413** | **100% Zero Loss** | `1,214` numbered entries + `199` Line-48 tags = **`1,413`** |

## Per-Issue Breakdown (`#28438`, `#28445`–`#28455`)

| Issue | Slice | Total | Breakdown |
| --- | --- | ---: | --- |
| `#28438` | T1-T199 (Line-48 tags) | 199 | `tag-mapped`: 161, `tag-present`: 38 |
| `#28445` | #1-#125 | 125 | `alias-of`: 10, `implemented`: 10, `planned-original`: 1, `reference-ip`: 104 |
| `#28446` | #126-#221 | 96 | `planned-original`: 3, `reference-ip`: 93 |
| `#28448` | #222-#397 | 176 | `reference-ip`: 176 |
| `#28449` | #398-#542 | 145 | `implemented`: 3, `reference-ip`: 142 |
| `#28450` | #543-#645 | 103 | `alias-of`: 1, `reference-ip`: 102 |
| `#28451` | #646-#793 | 148 | `platform-target`: 148 |
| `#28452` | #794-#876 | 83 | `implemented`: 2, `planned-original`: 2, `reference-ip`: 77, `vm-supported`: 2 |
| `#28453` | #877-#950 | 74 | `implemented`: 1, `reference-ip`: 73 |
| `#28454` | #951-#1075 | 125 | `reference-ip`: 125 |
| `#28455` | #1076-#1214 | 139 | `alias-of`: 4, `implemented`: 6, `planned-original`: 5, `reference-ip`: 124 |

## Direct Implementations (`implemented:<slug>`)

| Entry | Issue | Verbatim Entry | App Slug | App Name | Notes |
| --- | --- | --- | --- | --- | --- |
| `#7` | `#28445` | space ship fighting games | `star-swarm` | Star Swarm | Original 8-platform Roc spaceship combat arcade game (`pkgs/id/apps/star-swarm`). |
| `#29` | `#28445` | Bot Wars | `core-arena` | Core Arena | Original 8-platform programmable Bot-Wars VM arena (`pkgs/id/apps/core-arena`). |
| `#41` | `#28445` | Sokoban | `sokoban` | Sokoban Episodes | Exact 8-platform pure-Roc Sokoban puzzle episodes (`pkgs/id/apps/sokoban`). |
| `#45` | `#28445` | KenKen | `kenken` | KenKen | Exact 8-platform pure-Roc KenKen arithmetic grid puzzle (`pkgs/id/apps/kenken`). |
| `#46` | `#28445` | Poker Dice | `poker-dice` | Poker Dice | Exact 8-platform pure-Roc Poker Dice (`pkgs/id/apps/poker-dice`). |
| `#47` | `#28445` | Go | `go` | Go | Exact 8-platform pure-Roc Go board game (`pkgs/id/apps/go`). |
| `#48` | `#28445` | Reversi | `reversi` | Reversi | Exact 8-platform pure-Roc Reversi board game (`pkgs/id/apps/reversi`). |
| `#49` | `#28445` | Mastermind | `mastermind` | Mastermind | Exact 8-platform pure-Roc Mastermind deduction game (`pkgs/id/apps/mastermind`). |
| `#50` | `#28445` | Solitaire | `patience` | Patience | Exact 8-platform pure-Roc Klondike Solitaire (`pkgs/id/apps/patience`). |
| `#86` | `#28445` | Falling Sand Idle | `sand-factory` | Sand Factory | Original 8-platform falling-sand factory/idle simulator (`pkgs/id/apps/sand-factory`). |
| `#429` | `#28449` | Space Invaders | `space-invaders` | Space Invaders | Playable pure-Roc Space Invaders formation shooter (`pkgs/id/apps/space-invaders`). |
| `#430` | `#28449` | Asteroids | `asteroids` | Asteroids | Playable pure-Roc Asteroids vector shooter (`pkgs/id/apps/asteroids`). |
| `#438` | `#28449` | Missile Command | `missile-command` | Missile Command | Playable pure-Roc Missile Command interceptor arcade (`pkgs/id/apps/missile-command`). |
| `#796` | `#28452` | Core War | `core-arena` | Core Arena | Core War programmable deterministic-tick bot arena (`pkgs/id/apps/core-arena`). |
| `#840` | `#28452` | Bot Battles | `core-arena` | Core Arena | Programmable Bot Battles fulfilled by `pkgs/id/apps/core-arena`. |
| `#879` | `#28453` | Rogue | `rogue-fov-dungeon` | Rogue FOV Dungeon | Classic public-concept Rogue turn-based FOV dungeon crawler (`pkgs/id/apps/rogue-fov-dungeon`). |
| `#1081` | `#28455` | systems to allow multiplayer hosted by users or custom games and rooms | `lounge` | Lounge | User-hosted presence/room lobby fulfilled by `pkgs/id/apps/lounge` + Super/Launchpad rooms. |
| `#1084` | `#28455` | custom apps in the game | `launchpad` | ID Launchpad | Custom apps inside the world fulfilled by `pkgs/id/apps/launchpad` + Super cabinets. |
| `#1085` | `#28455` | games that operate tactics over long time periods | `diplomacy-at-dawn` | Diplomacy at Dawn | Long-horizon async grand-strategy tactics fulfilled by `pkgs/id/apps/diplomacy-at-dawn`. |
| `#1086` | `#28455` | guilds parties | `guildhall-frontier` | Guildhall Frontier | Guilds, parties, trades, and quests fulfilled by `pkgs/id/apps/guildhall-frontier`. |
| `#1088` | `#28455` | pvp | `guildhall-frontier` | Guildhall Frontier | Direct PvP duels and competitive combat fulfilled by `pkgs/id/apps/guildhall-frontier` (plus `citadel-duel`/`street-brawler`). |
| `#1191` | `#28455` | Diplomacy | `diplomacy-at-dawn` | Diplomacy at Dawn | Simultaneous-order grand-strategy diplomacy fulfilled by `pkgs/id/apps/diplomacy-at-dawn`. |

## Direct VM Support (`vm-supported:<systemId>`)

| Entry | Issue | Verbatim Entry | VM `systemId` | Vendored Cartridges | Notes |
| --- | --- | --- | --- | ---: | --- |
| `#862` | `#28452` | PICO-8 | `pico8` | 107 | PICO-8 fantasy console VM natively registered in system-registry.mjs (clean-room Zig WASM core + vendored .p8 cartridges). |
| `#863` | `#28452` | TIC-80 | `tic80` | 29 | TIC-80 fantasy computer VM natively registered in system-registry.mjs (clean-room Zig WASM core + vendored .tic/.lua cartridges). |

## Planned Original Concepts (`planned-original:<slug>`)

| Entry | Issue | Verbatim Entry | Planned Slug | Original Genre | Notes |
| --- | --- | --- | --- | --- | --- |
| `#28` | `#28445` | Space Evolution | `space-evolution` | Sci-Fi Evolution Sim | Original non-trademarked space fleet & tech evolution simulator concept. |
| `#139` | `#28446` | How to Fish | `harbor-angling` | Fishing Simulation | Original relaxing physics-based angling and tide-table simulation concept. |
| `#148` | `#28446` | Groundwork Simulator | `groundwork-excavation` | Earthmoving Physics Sim | Original terrain excavation and heavy-equipment physics sandbox concept. |
| `#149` | `#28446` | Space Simulator | `orbital-space-sim` | Orbital Mechanics Sim | Original deterministic orbital transfer & spacecraft staging simulator concept. |
| `#841` | `#28452` | Battle Bot Tactics | `battle-bot-tactics` | Tactical Bot Arena | Original tactical grid robot-programming skirmish concept (complementing `core-arena`). |
| `#874` | `#28452` | Network & Cyber Security Simulator | `network-cyber-sim` | Network Security Sim | Original packet-routing and blue-team/red-team cybersecurity defense simulator. |
| `#1080` | `#28455` | games with popular or interesting  multiplayer mechanics | `multiplayer-mechanics-lab` | Multiplayer Mechanics Showcase | Original sandbox showcasing async, asymmetric, and real-time multiplayer primitives. |
| `#1082` | `#28455` | extensions | `in-game-extensions-kit` | In-Game Extensions | Original composable in-world scripting/extension runtime showcase. |
| `#1083` | `#28455` | plugins | `sandbox-plugin-host` | Plugin Architecture | Original sandboxed plugin-host capability demo integrated with ID Graph. |
| `#1087` | `#28455` | mounts | `frontier-mounts` | Mounts & Overland Travel | Original mount-taming, stables, and overland travel RPG module. |
| `#1089` | `#28455` | player killers | `bounty-frontier` | Open-World PvP / Bounties | Original risk-reward frontier bounty & outlaw PvP mode. |

## Verified Duplicate & STT Aliases (`alias-of:#<id>`)

| Entry | Issue | Verbatim Entry | Canonical Target | Target Title | Reason |
| --- | --- | --- | --- | --- | --- |
| `#2` | `#28445` | core wars | `#796` | Core War | Plural/lowercase seed duplicate of #796 (Core War). |
| `#6` | `#28445` | travian | `#398` | Travian: Legends | Lowercase seed duplicate of #398 (Travian: Legends). |
| `#8` | `#28445` | screeps | `#794` | Screeps: World | Lowercase seed duplicate of #794 (Screeps: World). |
| `#9` | `#28445` | greyhack | `#805` | Grey Hack | Concatenated lowercase duplicate of #805 (Grey Hack). |
| `#12` | `#28445` | watchdogs | `#915` | Watch Dogs | Concatenated lowercase duplicate of #915 (Watch Dogs). |
| `#15` | `#28445` | heart.break | `#852` | Else Heart.Break() | Voice-note shorthand duplicate of #852 (Else Heart.Break()), per REQUIREMENTS.md STT register. |
| `#30` | `#28445` | Bot War | `#29` | Bot Wars | Singular duplicate of #29 (Bot Wars). |
| `#34` | `#28445` | Travian Legends | `#398` | Travian: Legends | Punctuation variant duplicate of #398 (Travian: Legends). |
| `#39` | `#28445` | BattleBit | `#222` | BattleBit Remastered | Shorthand duplicate of #222 (BattleBit Remastered). |
| `#55` | `#28445` | Diablo 2 | `#1112` | Diablo II | Arabic-numeral spelling duplicate of #1112 (Diablo II). |
| `#640` | `#28450` | Crazy Taxi (modern ports) | `#461` | Crazy Taxi | Modern-ports variant duplicate of #461 (Crazy Taxi). |
| `#1076` | `#28455` | Guild Wars 1/2/3 | `#244` | Guild Wars 2 | Voice-note franchise umbrella duplicating #244 (Guild Wars 2) and #1163 (Guild Wars). |
| `#1100` | `#28455` | leader of legends | `#1111` | League of Legends | Voice-transcription typo ('leader of legends') for #1111 (League of Legends), per REQUIREMENTS.md STT register. |
| `#1101` | `#28455` | trackmania especially | `#382` | Trackmania | Voice-note emphasis duplicate ('trackmania especially') of #382 (Trackmania). |
| `#1102` | `#28455` | dota dota2 | `#1110` | Dota 2 | Combined voice-note duplicate ('dota dota2') of #1110 (Dota 2) and #1109 (DotA). |

## Complete 1,214-Entry Crosswalk Table (`#1`–`#1214`)

| ID | Issue | Verbatim Entry | Classification | Genre / Target Detail | Closest Roc Apps / VM |
| --- | --- | --- | --- | --- | --- |
| `#1` | `#28445` | roblox | `reference-ip` | UGC Sandbox Platform | `launchpad`, `guildhall-frontier` |
| `#2` | `#28445` | core wars | `alias-of:#796` | Alias of Core War | `#796` |
| `#3` | `#28445` | Star citizen | `reference-ip` | Space Sim MMO | `star-sector-bbs`, `star-swarm`, `orbit-arcade` |
| `#4` | `#28445` | r2wars | `reference-ip` | Assembly Bot Wars (OSS) | `core-arena` |
| `#5` | `#28445` | Eve online | `reference-ip` | Single-Shard Sci-Fi MMO | `star-sector-bbs`, `heirloom-bazaar`, `guildhall-frontier` |
| `#6` | `#28445` | travian | `alias-of:#398` | Alias of Travian: Legends | `#398` |
| `#7` | `#28445` | space ship fighting games | `implemented:star-swarm` | Star Swarm | `star-swarm` |
| `#8` | `#28445` | screeps | `alias-of:#794` | Alias of Screeps: World | `#794` |
| `#9` | `#28445` | greyhack | `alias-of:#805` | Alias of Grey Hack | `#805` |
| `#10` | `#28445` | artifactsmmo | `reference-ip` | Sandbox / Falling-Sand / Hacking | `falling-sand-lab`, `sand-factory`, `core-arena` |
| `#11` | `#28445` | noita | `reference-ip` | Falling-Sand Action Roguelike | `falling-sand-lab`, `sand-factory`, `abyss-ledger` |
| `#12` | `#28445` | watchdogs | `alias-of:#915` | Alias of Watch Dogs | `#915` |
| `#13` | `#28445` | Minecraft | `reference-ip` | Voxel Sandbox / Survival Craft | `sand-factory`, `colony`, `falling-sand-lab` |
| `#14` | `#28445` | hacknet | `reference-ip` | Terminal Hacking Simulation | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#15` | `#28445` | heart.break | `alias-of:#852` | Alias of Else Heart.Break() | `#852` |
| `#16` | `#28445` | hackmud | `reference-ip` | Text-MUD Hacking MMO | `core-arena`, `star-sector-bbs`, `dragon-inn-door` |
| `#17` | `#28445` | quadrilateral cowboy | `reference-ip` | Cyberpunk Heist Programming | `vaultbreak`, `core-arena`, `signal-circuit` |
| `#18` | `#28445` | gunpoint | `reference-ip` | Stealth Circuit-Rewiring Puzzle | `vaultbreak`, `signal-circuit` |
| `#19` | `#28445` | Signs of Danger | `reference-ip` | Sandbox / Falling-Sand / Hacking | `falling-sand-lab`, `sand-factory`, `core-arena` |
| `#20` | `#28445` | SCRAPSODY | `reference-ip` | Sandbox / Falling-Sand / Hacking | `falling-sand-lab`, `sand-factory`, `core-arena` |
| `#21` | `#28445` | Dive The Depths | `reference-ip` | Sandbox / Falling-Sand / Hacking | `falling-sand-lab`, `sand-factory`, `core-arena` |
| `#22` | `#28445` | Spelunky 2 | `reference-ip` | Cave-Descent Action Roguelike | `well-plunge`, `abyss-ledger`, `echo-spire` |
| `#23` | `#28445` | The Powder Toy | `reference-ip` | Falling-Sand Cellular Physics (OSS) | `falling-sand-lab`, `sand-factory`, `particle-playground` |
| `#24` | `#28445` | sand:box | `reference-ip` | Falling-Sand Element Sandbox | `falling-sand-lab`, `sand-factory` |
| `#25` | `#28445` | Sandspiel | `reference-ip` | Browser Falling-Sand Sandbox | `falling-sand-lab`, `sand-factory` |
| `#26` | `#28445` | Risk of Rain | `reference-ip` | Action Roguelike | `horde-vanguard`, `abyss-ledger`, `well-plunge` |
| `#27` | `#28445` | Baba Is You | `reference-ip` | Rule-Manipulation Sokoban Puzzle | `axiom-blocks`, `sokoban` |
| `#28` | `#28445` | Space Evolution | `planned-original:space-evolution` | Sci-Fi Evolution Sim | `space-evolution` (roadmap) |
| `#29` | `#28445` | Bot Wars | `implemented:core-arena` | Core Arena | `core-arena` |
| `#30` | `#28445` | Bot War | `alias-of:#29` | Alias of Bot Wars | `#29` |
| `#31` | `#28445` | Diablo | `reference-ip` | Isometric Action RPG | `abyss-ledger`, `gauntlet-crawl`, `bloodline-ascent` |
| `#32` | `#28445` | osu! | `reference-ip` | Rhythm Target-Tapping | `rhythm-lanes`, `beat-cascade`, `hex-pulse` |
| `#33` | `#28445` | Evony | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#34` | `#28445` | Travian Legends | `alias-of:#398` | Alias of Travian: Legends | `#398` |
| `#35` | `#28445` | Second Life | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#36` | `#28445` | IMVU | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#37` | `#28445` | There.com | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#38` | `#28445` | Pokémon | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#39` | `#28445` | BattleBit | `alias-of:#222` | Alias of BattleBit Remastered | `#222` |
| `#40` | `#28445` | Starfield | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#41` | `#28445` | Sokoban | `implemented:sokoban` | Sokoban Episodes | `sokoban` |
| `#42` | `#28445` | Mega Man | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#43` | `#28445` | Dreams | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#44` | `#28445` | Sandy Jam: Sand Puzzle | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#45` | `#28445` | KenKen | `implemented:kenken` | KenKen | `kenken` |
| `#46` | `#28445` | Poker Dice | `implemented:poker-dice` | Poker Dice | `poker-dice` |
| `#47` | `#28445` | Go | `implemented:go` | Go | `go` |
| `#48` | `#28445` | Reversi | `implemented:reversi` | Reversi | `reversi` |
| `#49` | `#28445` | Mastermind | `implemented:mastermind` | Mastermind | `mastermind` |
| `#50` | `#28445` | Solitaire | `implemented:patience` | Patience | `patience` |
| `#51` | `#28445` | No Man's Sky | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#52` | `#28445` | Geometry Wars | `reference-ip` | Twin-Stick Vector Arena Shooter | `twinstick-arena`, `pacifism`, `asteroids` |
| `#53` | `#28445` | Jotunnslayer: Hordes of Hel | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#54` | `#28445` | Fall Guys | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#55` | `#28445` | Diablo 2 | `alias-of:#1112` | Alias of Diablo II | `#1112` |
| `#56` | `#28445` | Risk of Rain 2 | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#57` | `#28445` | Risk of Rain Returns | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#58` | `#28445` | Powder Game | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#59` | `#28445` | Cortex Command | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#60` | `#28445` | Rain World | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#61` | `#28445` | Magicraft | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#62` | `#28445` | Spell Disk | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#63` | `#28445` | Scholar of the Arcane Arts | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#64` | `#28445` | Cleanfall | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#65` | `#28445` | Casualties: Unknown | `reference-ip` | Action Roguelike / Sandbox / Classic | `abyss-ledger`, `horde-vanguard`, `falling-sand-lab` |
| `#66` | `#28445` | Caves of Qud | `reference-ip` | Traditional Sci-Fi Roguelike | `rogue-fov-dungeon`, `abyss-ledger`, `emberhold` |
| `#67` | `#28445` | Dwarf Fortress | `reference-ip` | Deep Colony & Roguelike Sim | `colony`, `ant-colony-sim`, `rogue-fov-dungeon` |
| `#68` | `#28445` | Terraria | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#69` | `#28445` | Barony | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#70` | `#28445` | Nuclear Throne | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#71` | `#28445` | Enter the Gungeon | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#72` | `#28445` | Dead Cells | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#73` | `#28445` | Hades | `reference-ip` | Action Roguelike | `abyss-ledger`, `horde-vanguard`, `bloodline-ascent` |
| `#74` | `#28445` | Hades II | `reference-ip` | Action Roguelike | `abyss-ledger`, `horde-vanguard`, `bloodline-ascent` |
| `#75` | `#28445` | Slay the Spire | `reference-ip` | Roguelike Deckbuilder | `deck-delver` |
| `#76` | `#28445` | Outer Wilds | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#77` | `#28445` | Tunic | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#78` | `#28445` | GREED | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#79` | `#28445` | Ratsukade | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#80` | `#28445` | Dungreed | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#81` | `#28445` | Magicite | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#82` | `#28445` | Rasterfall | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#83` | `#28445` | Sandboxels | `reference-ip` | Falling-Sand Web Sandbox | `falling-sand-lab`, `sand-factory` |
| `#84` | `#28445` | Sandpire | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#85` | `#28445` | Sandustry | `reference-ip` | Falling-Sand Factory Automation | `sand-factory`, `falling-sand-lab` |
| `#86` | `#28445` | Falling Sand Idle | `implemented:sand-factory` | Sand Factory | `sand-factory` |
| `#87` | `#28445` | The Swapper | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#88` | `#28445` | Crayon Physics Deluxe | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#89` | `#28445` | GUNDIG | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#90` | `#28445` | Vampire Survivors | `reference-ip` | Bullet Heaven / Survivors-like | `horde-vanguard`, `horde-survival` |
| `#91` | `#28445` | Nova Drift | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#92` | `#28445` | Unexplored 2: The Wayfarer's Legacy | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#93` | `#28445` | Returnal | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#94` | `#28445` | Endless Dungeon | `reference-ip` | Roguelike / Falling-Sand / Deckbuilder | `abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `sand-factory` |
| `#95` | `#28445` | Balatro | `reference-ip` | Poker-Hand Roguelike Deckbuilder | `deck-delver`, `holdem`, `poker-dice` |
| `#96` | `#28445` | Darkest Dungeon | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#97` | `#28445` | Darkest Dungeon 2 | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#98` | `#28445` | FTL: Faster Than Light | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#99` | `#28445` | The Binding of Isaac | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#100` | `#28445` | Streets of Rogue | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#101` | `#28445` | Wildermyth | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#102` | `#28445` | Against the Storm | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#103` | `#28445` | Mewgenics | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#104` | `#28445` | Ball X Pit | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#105` | `#28445` | Wall World | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#106` | `#28445` | Slice & Dice | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#107` | `#28445` | Into the Breach | `reference-ip` | Turn-Based Mecha Tactics Roguelike | `bastion-turn`, `hex-tactics` |
| `#108` | `#28445` | Blitz | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#109` | `#28445` | Ogre Chambers 2222 | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#110` | `#28445` | Lovecraft's Untold Stories | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#111` | `#28445` | Perseus: Titan Slayer | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#112` | `#28445` | Dungeon Souls | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#113` | `#28445` | It's Hard Being A Dog | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#114` | `#28445` | SULFUR | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#115` | `#28445` | Pathogenic | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#116` | `#28445` | Realm of the Mad God Exalt | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#117` | `#28445` | Hero Siege | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#118` | `#28445` | Aethermancer | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#119` | `#28445` | Sephiria | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#120` | `#28445` | SWORN | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#121` | `#28445` | Astral Ascent | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#122` | `#28445` | Elin | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#123` | `#28445` | Everything is Crab | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#124` | `#28445` | Mothergunship | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#125` | `#28445` | Crab Champions | `reference-ip` | Roguelike / Bullet-Heaven / Tactics | `abyss-ledger`, `horde-vanguard`, `bastion-turn`, `deck-delver` |
| `#126` | `#28446` | Garry's Mod | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#127` | `#28446` | Portal | `reference-ip` | Spatial Portal Puzzle | `mirror-vault`, `mirror-lasers`, `gravity-flip` |
| `#128` | `#28446` | Portal 2 | `reference-ip` | Spatial Portal Puzzle | `mirror-vault`, `mirror-lasers`, `gravity-flip` |
| `#129` | `#28446` | BeamNG.drive | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#130` | `#28446` | People Playground | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#131` | `#28446` | Half-Life 2 | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#132` | `#28446` | Half-Life: Alyx | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#133` | `#28446` | R.E.P.O. | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#134` | `#28446` | Totally Accurate Battle Simulator | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#135` | `#28446` | PEAK | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#136` | `#28446` | Human Fall Flat | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#137` | `#28446` | Kerbal Space Program | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#138` | `#28446` | Teardown | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#139` | `#28446` | How to Fish | `planned-original:harbor-angling` | Fishing Simulation | `harbor-angling` (roadmap) |
| `#140` | `#28446` | Ravenfield | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#141` | `#28446` | Meltdown Crew | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#142` | `#28446` | Dirt Town | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#143` | `#28446` | Standard Procedures | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#144` | `#28446` | Cairn | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#145` | `#28446` | Dumpster Gang | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#146` | `#28446` | SCRAPSCRAP | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#147` | `#28446` | Put Out The Sun | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#148` | `#28446` | Groundwork Simulator | `planned-original:groundwork-excavation` | Earthmoving Physics Sim | `groundwork-excavation` (roadmap) |
| `#149` | `#28446` | Space Simulator | `planned-original:orbital-space-sim` | Orbital Mechanics Sim | `orbital-space-sim` (roadmap) |
| `#150` | `#28446` | Besiege | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#151` | `#28446` | Poly Bridge | `reference-ip` | Bridge Structural Physics Puzzle | `bridge-builder` |
| `#152` | `#28446` | Poly Bridge 2 | `reference-ip` | Bridge Structural Physics Puzzle | `bridge-builder` |
| `#153` | `#28446` | Poly Bridge 3 | `reference-ip` | Bridge Structural Physics Puzzle | `bridge-builder` |
| `#154` | `#28446` | World of Goo | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#155` | `#28446` | World of Goo 2 | `reference-ip` | Physics Sandbox / Contraption Puzzle | `bridge-builder`, `particle-playground`, `arc-sling` |
| `#156` | `#28446` | Oxygen Not Included | `reference-ip` | Colony Sim / Factory Automation | `sand-factory`, `colony`, `ant-colony-sim` |
| `#157` | `#28446` | RimWorld | `reference-ip` | Colony Management Sim | `colony`, `ant-colony-sim` |
| `#158` | `#28446` | Factorio | `reference-ip` | Factory Automation Sim | `sand-factory`, `colony` |
| `#159` | `#28446` | Satisfactory | `reference-ip` | 3D Factory Automation Sim | `sand-factory`, `colony` |
| `#160` | `#28446` | Dyson Sphere Program | `reference-ip` | Interstellar Factory Automation | `sand-factory`, `star-sector-bbs` |
| `#161` | `#28446` | Space Engineers | `reference-ip` | Colony Sim / Factory Automation | `sand-factory`, `colony`, `ant-colony-sim` |
| `#162` | `#28446` | Stormworks: Build and Rescue | `reference-ip` | Colony Sim / Factory Automation | `sand-factory`, `colony`, `ant-colony-sim` |
| `#163` | `#28446` | From the Depths | `reference-ip` | Colony Sim / Factory Automation | `sand-factory`, `colony`, `ant-colony-sim` |
| `#164` | `#28446` | Trailmakers | `reference-ip` | Colony Sim / Factory Automation | `sand-factory`, `colony`, `ant-colony-sim` |
| `#165` | `#28446` | Scrap Mechanic | `reference-ip` | Colony Sim / Factory Automation | `sand-factory`, `colony`, `ant-colony-sim` |
| `#166` | `#28446` | Hardspace: Shipbreaker | `reference-ip` | Colony Sim / Factory Automation | `sand-factory`, `colony`, `ant-colony-sim` |
| `#167` | `#28446` | Red Faction: Guerrilla | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#168` | `#28446` | Control | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#169` | `#28446` | Boneworks | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#170` | `#28446` | Bonelab | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#171` | `#28446` | Blade & Sorcery | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#172` | `#28446` | Exanima | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#173` | `#28446` | Toribash | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#174` | `#28446` | Gang Beasts | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#175` | `#28446` | Stick Fight: The Game | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#176` | `#28446` | Rounds | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#177` | `#28446` | SpiderHeck | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#178` | `#28446` | Heave Ho | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#179` | `#28446` | Getting Over It with Bennett Foddy | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#180` | `#28446` | QWOP | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#181` | `#28446` | SnowRunner | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#182` | `#28446` | MudRunner | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#183` | `#28446` | Expeditions: A MudRunner Game | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#184` | `#28446` | Wreckfest | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#185` | `#28446` | Just Cause 3 | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#186` | `#28446` | Just Cause 4 | `reference-ip` | Physics Combat / Destruction / Off-Road | `stunt-bike-trials`, `street-brawler`, `bridge-builder` |
| `#187` | `#28446` | Universe Sandbox | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#188` | `#28446` | WorldBox | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#189` | `#28446` | Algodoo | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#190` | `#28446` | OE-Cake | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#191` | `#28446` | Timberborn | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#192` | `#28446` | Captain of Industry | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#193` | `#28446` | Stationeers | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#194` | `#28446` | Barotrauma | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#195` | `#28446` | Space Station 13 | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#196` | `#28446` | Space Station 14 | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#197` | `#28446` | Cataclysm: Dark Days Ahead | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#198` | `#28446` | Project Zomboid | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#199` | `#28446` | NEO Scavenger | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#200` | `#28446` | Kenshi | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#201` | `#28446` | Mount & Blade II: Bannerlord | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#202` | `#28446` | Starsector | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#203` | `#28446` | Aurora 4X | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#204` | `#28446` | Children of a Dead Earth | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#205` | `#28446` | TerraTech | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#206` | `#28446` | Main Assembly | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#207` | `#28446` | Instruments of Destruction | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#208` | `#28446` | Abriss | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#209` | `#28446` | Brick Rigs | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#210` | `#28446` | SimplePlanes | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#211` | `#28446` | Juno: New Origins | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#212` | `#28446` | Astroneer | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#213` | `#28446` | Deep Rock Galactic | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#214` | `#28446` | Enshrouded | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#215` | `#28446` | Valheim | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#216` | `#28446` | Vintage Story | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#217` | `#28446` | Starbound | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#218` | `#28446` | Core Keeper | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#219` | `#28446` | Necesse | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#220` | `#28446` | Subnautica | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#221` | `#28446` | The Legend of Zelda: Tears of the Kingdom | `reference-ip` | Sandbox / Colony / Survival Craft | `colony`, `falling-sand-lab`, `sand-factory`, `star-sector-bbs` |
| `#222` | `#28448` | BattleBit Remastered | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#223` | `#28448` | PlanetSide 2 | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#224` | `#28448` | Infinity: Battlescape | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#225` | `#28448` | Holdfast: Nations At War | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#226` | `#28448` | Tales of War | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#227` | `#28448` | MAG | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#228` | `#28448` | Battlefield 6 | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#229` | `#28448` | Battlefield 2042 | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#230` | `#28448` | PUBG: BATTLEGROUNDS | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#231` | `#28448` | Foxhole | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#232` | `#28448` | Anvil Empires | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#233` | `#28448` | Squad | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#234` | `#28448` | Hell Let Loose | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#235` | `#28448` | War of Rights | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#236` | `#28448` | Rising Storm 2: Vietnam | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#237` | `#28448` | Arma 3 | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#238` | `#28448` | Arma Reforger | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#239` | `#28448` | Rust | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#240` | `#28448` | DayZ | `reference-ip` | Large-Scale Warfare / Survival MP | `diplomacy-at-dawn`, `ghost-armada`, `citadel-duel` |
| `#241` | `#28448` | Albion Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#242` | `#28448` | Old School RuneScape | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#243` | `#28448` | RuneScape | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#244` | `#28448` | Guild Wars 2 | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#245` | `#28448` | World of Warcraft | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#246` | `#28448` | Final Fantasy XIV | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#247` | `#28448` | Black Desert Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#248` | `#28448` | The Elder Scrolls Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#249` | `#28448` | Mortal Online 2 | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#250` | `#28448` | Pax Dei | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#251` | `#28448` | Ashes of Creation | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#252` | `#28448` | Dune: Awakening | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#253` | `#28448` | Dual Universe | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#254` | `#28448` | Starbase | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#255` | `#28448` | VRChat | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#256` | `#28448` | Wurm Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#257` | `#28448` | Haven & Hearth | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#258` | `#28448` | Tibia | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#259` | `#28448` | Ultima Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#260` | `#28448` | Dark Age of Camelot | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#261` | `#28448` | Lineage II | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#262` | `#28448` | New World: Aeternum | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#263` | `#28448` | Throne and Liberty | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#264` | `#28448` | Conqueror's Blade | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#265` | `#28448` | Chivalry 2 | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#266` | `#28448` | Mordhau | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#267` | `#28448` | War Thunder | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#268` | `#28448` | Enlisted | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#269` | `#28448` | Entropia Universe | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#270` | `#28448` | Elite Dangerous | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#271` | `#28448` | SCUM | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#272` | `#28448` | ARK: Survival Ascended | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#273` | `#28448` | Conan Exiles | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#274` | `#28448` | Once Human | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#275` | `#28448` | World War II Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#276` | `#28448` | Joint Operations: Typhoon Rising | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#277` | `#28448` | Light No Fire | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#278` | `#28448` | Chrono Odyssey | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#279` | `#28448` | BitCraft | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#280` | `#28448` | Stars Reach | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#281` | `#28448` | Salem | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#282` | `#28448` | Vendetta Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#283` | `#28448` | World of Warcraft Classic | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#284` | `#28448` | Final Fantasy XI | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#285` | `#28448` | Lost Ark | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#286` | `#28448` | Star Wars: The Old Republic | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#287` | `#28448` | Star Wars Galaxies | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#288` | `#28448` | EverQuest | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#289` | `#28448` | EverQuest II | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#290` | `#28448` | Lineage | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#291` | `#28448` | Aion | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#292` | `#28448` | Aion 2 | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#293` | `#28448` | ArcheAge | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#294` | `#28448` | MapleStory | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#295` | `#28448` | Ragnarok Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#296` | `#28448` | Dofus | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#297` | `#28448` | Wakfu | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#298` | `#28448` | Neverwinter | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#299` | `#28448` | Dungeons & Dragons Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#300` | `#28448` | The Lord of the Rings Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#301` | `#28448` | DC Universe Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#302` | `#28448` | Star Trek Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#303` | `#28448` | Champions Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#304` | `#28448` | City of Heroes | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#305` | `#28448` | Phantasy Star Online 2: New Genesis | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#306` | `#28448` | Tower of Fantasy | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#307` | `#28448` | Blade & Soul | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#308` | `#28448` | Aura Kingdom | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#309` | `#28448` | Eden Eternal | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#310` | `#28448` | Elsword | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#311` | `#28448` | Echo of Soul | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#312` | `#28448` | Fallen Earth | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#313` | `#28448` | Anarchy Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#314` | `#28448` | Project: Gorgon | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#315` | `#28448` | Embers Adrift | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#316` | `#28448` | Pantheon: Rise of the Fallen | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#317` | `#28448` | Monsters & Memories | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#318` | `#28448` | Villagers & Heroes | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#319` | `#28448` | Toram Online | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#320` | `#28448` | AdventureQuest Worlds | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#321` | `#28448` | Habbo | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#322` | `#28448` | Animal Jam | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#323` | `#28448` | Palia | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#324` | `#28448` | Sky: Children of the Light | `reference-ip` | MMORPG / Virtual World | `guildhall-frontier`, `heirloom-bazaar`, `dragon-inn-door` |
| `#325` | `#28448` | Battlefield V | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#326` | `#28448` | Battlefield 1 | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#327` | `#28448` | Battlefield 4 | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#328` | `#28448` | Battlefield 3 | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#329` | `#28448` | Battlefield 2 | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#330` | `#28448` | Squad 44 | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#331` | `#28448` | Arma 2 | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#332` | `#28448` | Battle Cry of Freedom | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#333` | `#28448` | Mount & Blade: Warband | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#334` | `#28448` | Red Orchestra 2: Heroes of Stalingrad | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#335` | `#28448` | World of Tanks | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#336` | `#28448` | World of Warships | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#337` | `#28448` | World of Warplanes | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#338` | `#28448` | Delta Force | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#339` | `#28448` | Tribes 3: Rivals | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#340` | `#28448` | Tribes: Ascend | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#341` | `#28448` | Insurgency: Sandstorm | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#342` | `#28448` | Verdun | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#343` | `#28448` | Tannenberg | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#344` | `#28448` | Isonzo | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#345` | `#28448` | Beyond the Wire | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#346` | `#28448` | Gray Zone Warfare | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#347` | `#28448` | Escape from Tarkov | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#348` | `#28448` | Arena Breakout: Infinite | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#349` | `#28448` | Call of Duty: Warzone | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#350` | `#28448` | Fortnite | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#351` | `#28448` | Apex Legends | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#352` | `#28448` | Naraka: Bladepoint | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#353` | `#28448` | Z1 Battle Royale | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#354` | `#28448` | Totally Accurate Battlegrounds | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#355` | `#28448` | Crab Game | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#356` | `#28448` | Tetris 99 | `reference-ip` | Battle-Royale Falling-Block Puzzle | `tetromino-well`, `chain-blobs` |
| `#357` | `#28448` | F-Zero 99 | `reference-ip` | Tactical Shooter / Extraction / Battle Royale | `twinstick-arena`, `citadel-duel`, `tetromino-well` |
| `#358` | `#28448` | Pac-Man 99 | `reference-ip` | Battle-Royale Maze Arcade | `chomper-maze` |
| `#359` | `#28448` | ARK: Survival Evolved | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#360` | `#28448` | Atlas | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#361` | `#28448` | Last Oasis | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#362` | `#28448` | Myth of Empires | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#363` | `#28448` | V Rising | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#364` | `#28448` | 7 Days to Die | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#365` | `#28448` | Eco | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#366` | `#28448` | Empyrion: Galactic Survival | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#367` | `#28448` | Unturned | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#368` | `#28448` | Hurtworld | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#369` | `#28448` | Deadside | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#370` | `#28448` | Miscreated | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#371` | `#28448` | Reign of Kings | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#372` | `#28448` | Life is Feudal: MMO | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#373` | `#28448` | Renown | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#374` | `#28448` | Palworld | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#375` | `#28448` | Fallout 76 | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#376` | `#28448` | Grand Theft Auto Online | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#377` | `#28448` | FiveM | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#378` | `#28448` | RedM | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#379` | `#28448` | San Andreas Multiplayer | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#380` | `#28448` | Multi Theft Auto | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#381` | `#28448` | OpenTTD | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#382` | `#28448` | Trackmania | `reference-ip` | Precision Time-Attack Ghost Racing | `apex-chrono`, `slipstream-sleds`, `gravity-slalom` |
| `#383` | `#28448` | Riders Republic | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#384` | `#28448` | Forza Horizon 5 | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#385` | `#28448` | The Crew Motorfest | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#386` | `#28448` | The Crew 2 | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#387` | `#28448` | iRacing | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#388` | `#28448` | Assetto Corsa | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#389` | `#28448` | Zwift | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#390` | `#28448` | Steep | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#391` | `#28448` | Sea of Thieves | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#392` | `#28448` | Skull and Bones | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#393` | `#28448` | Destiny 2 | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#394` | `#28448` | Warframe | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#395` | `#28448` | The Division 2 | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#396` | `#28448` | Dragon Ball Xenoverse 2 | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#397` | `#28448` | Dark and Darker | `reference-ip` | Survival MP / Open-World Racing / Co-op | `apex-chrono`, `guildhall-frontier`, `slipstream-sleds` |
| `#398` | `#28449` | Travian: Legends | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#399` | `#28449` | OGame | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#400` | `#28449` | Tribal Wars | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#401` | `#28449` | Grepolis | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#402` | `#28449` | Ikariam | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#403` | `#28449` | Supremacy 1914 | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#404` | `#28449` | Call of War | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#405` | `#28449` | Conflict of Nations: World War 3 | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#406` | `#28449` | Neptune's Pride | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#407` | `#28449` | Solaris | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#408` | `#28449` | Subterfuge | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#409` | `#28449` | Torn | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#410` | `#28449` | Utopia | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#411` | `#28449` | NationStates | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#412` | `#28449` | Politics & War | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#413` | `#28449` | eRepublik | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#414` | `#28449` | Prosperous Universe | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#415` | `#28449` | Starborne | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#416` | `#28449` | Hades' Star | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#417` | `#28449` | Infinite Lagrange | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#418` | `#28449` | Rise of Kingdoms | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#419` | `#28449` | Lords Mobile | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#420` | `#28449` | Clash of Clans | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#421` | `#28449` | Forge of Empires | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#422` | `#28449` | Rail Nation | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#423` | `#28449` | Sim Companies | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#424` | `#28449` | AirlineSim | `reference-ip` | Async / Browser Grand Strategy & Tycoon | `diplomacy-at-dawn`, `star-sector-bbs`, `heirloom-bazaar` |
| `#425` | `#28449` | Pac-Man | `reference-ip` | Classic Maze-Chase Arcade | `chomper-maze` |
| `#426` | `#28449` | Ms. Pac-Man | `reference-ip` | Classic Maze-Chase Arcade | `chomper-maze` |
| `#427` | `#28449` | Galaga | `reference-ip` | Formation Space Shooter Arcade | `star-swarm`, `space-invaders` |
| `#428` | `#28449` | Galaxian | `reference-ip` | Formation Space Shooter Arcade | `star-swarm`, `space-invaders` |
| `#429` | `#28449` | Space Invaders | `implemented:space-invaders` | Space Invaders | `space-invaders` |
| `#430` | `#28449` | Asteroids | `implemented:asteroids` | Asteroids | `asteroids` |
| `#431` | `#28449` | Asteroids Deluxe | `reference-ip` | Golden-Age Classic Arcade Cabinet | `chomper-maze`, `star-swarm`, `defender-scroll`, `berzerk-rooms` |
| `#432` | `#28449` | Defender | `reference-ip` | Horizontal Scrolling Rescue Shooter | `defender-scroll` |
| `#433` | `#28449` | Stargate | `reference-ip` | Horizontal Scrolling Rescue Shooter | `defender-scroll` |
| `#434` | `#28449` | Robotron: 2084 | `reference-ip` | Twin-Stick Arena Arcade | `twinstick-arena`, `pacifism` |
| `#435` | `#28449` | Centipede | `reference-ip` | Segmented Grid Arcade Shooter | `centipede-trail` |
| `#436` | `#28449` | Millipede | `reference-ip` | Segmented Grid Arcade Shooter | `centipede-trail` |
| `#437` | `#28449` | Tempest | `reference-ip` | Vector Tube Shooter Arcade | `tempest-tunnel` |
| `#438` | `#28449` | Missile Command | `implemented:missile-command` | Missile Command | `missile-command` |
| `#439` | `#28449` | Donkey Kong | `reference-ip` | Single-Screen Ladder Platformer | `girder-climb` |
| `#440` | `#28449` | Donkey Kong Jr. | `reference-ip` | Single-Screen Ladder Platformer | `girder-climb` |
| `#441` | `#28449` | Mario Bros. | `reference-ip` | Golden-Age Classic Arcade Cabinet | `chomper-maze`, `star-swarm`, `defender-scroll`, `berzerk-rooms` |
| `#442` | `#28449` | Frogger | `reference-ip` | Golden-Age Classic Arcade Cabinet | `chomper-maze`, `star-swarm`, `defender-scroll`, `berzerk-rooms` |
| `#443` | `#28449` | Dig Dug | `reference-ip` | Subterranean Tunnel Arcade | `tunnel-digger` |
| `#444` | `#28449` | Joust | `reference-ip` | Flapping Aerial Duel Arcade | `joust-flap` |
| `#445` | `#28449` | Q*bert | `reference-ip` | Golden-Age Classic Arcade Cabinet | `chomper-maze`, `star-swarm`, `defender-scroll`, `berzerk-rooms` |
| `#446` | `#28449` | BurgerTime | `reference-ip` | Golden-Age Classic Arcade Cabinet | `chomper-maze`, `star-swarm`, `defender-scroll`, `berzerk-rooms` |
| `#447` | `#28449` | Tron | `reference-ip` | Light-Cycle Trail Arcade | `light-trails`, `snake-arena` |
| `#448` | `#28449` | Discs of Tron | `reference-ip` | Golden-Age Classic Arcade Cabinet | `chomper-maze`, `star-swarm`, `defender-scroll`, `berzerk-rooms` |
| `#449` | `#28449` | Sinistar | `reference-ip` | Golden-Age Classic Arcade Cabinet | `chomper-maze`, `star-swarm`, `defender-scroll`, `berzerk-rooms` |
| `#450` | `#28449` | Berzerk | `reference-ip` | Room-Clearing Robot Maze Shooter | `berzerk-rooms` |
| `#451` | `#28449` | Frenzy | `reference-ip` | Room-Clearing Robot Maze Shooter | `berzerk-rooms` |
| `#452` | `#28449` | Battlezone | `reference-ip` | First-Person Vector Tank Arcade | `vector-tank` |
| `#453` | `#28449` | Moon Patrol | `reference-ip` | Golden-Age Classic Arcade Cabinet | `chomper-maze`, `star-swarm`, `defender-scroll`, `berzerk-rooms` |
| `#454` | `#28449` | Pole Position | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#455` | `#28449` | Out Run | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#456` | `#28449` | Hang-On | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#457` | `#28449` | Space Harrier | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#458` | `#28449` | After Burner | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#459` | `#28449` | Daytona USA | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#460` | `#28449` | Sega Rally Championship | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#461` | `#28449` | Crazy Taxi | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#462` | `#28449` | Cruis'n USA | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#463` | `#28449` | Spy Hunter | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#464` | `#28449` | Tapper | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#465` | `#28449` | Paperboy | `reference-ip` | Classic Arcade Racing & Action | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `marble-roll` |
| `#466` | `#28449` | Marble Madness | `reference-ip` | Isometric Marble Rolling Arcade | `marble-roll` |
| `#467` | `#28449` | Gauntlet | `reference-ip` | Top-Down Arcade Dungeon Crawler | `gauntlet-crawl` |
| `#468` | `#28449` | Gauntlet Legends | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#469` | `#28449` | Ghosts 'n Goblins | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#470` | `#28449` | Ghouls 'n Ghosts | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#471` | `#28449` | 1942 | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#472` | `#28449` | 1943: The Battle of Midway | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#473` | `#28449` | Xevious | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#474` | `#28449` | Zaxxon | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#475` | `#28449` | Time Pilot | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#476` | `#28449` | Gyruss | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#477` | `#28449` | Gradius | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#478` | `#28449` | R-Type | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#479` | `#28449` | Raiden | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#480` | `#28449` | DoDonPachi | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#481` | `#28449` | Ikaruga | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#482` | `#28449` | Metal Slug | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#483` | `#28449` | Metal Slug X | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#484` | `#28449` | Metal Slug 3 | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#485` | `#28449` | Contra | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#486` | `#28449` | Super C | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#487` | `#28449` | Smash TV | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#488` | `#28449` | Total Carnage | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#489` | `#28449` | Bubble Bobble | `reference-ip` | Single-Screen Bubble Platformer | `bubble-keep` |
| `#490` | `#28449` | Arkanoid | `reference-ip` | Brick-Breaker Paddle Arcade | `bricks`, `paddle-ball` |
| `#491` | `#28449` | Qix | `reference-ip` | Area-Slicing Territory Arcade | `stix-slice` |
| `#492` | `#28449` | Pengo | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#493` | `#28449` | Mappy | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#494` | `#28449` | Mr. Do! | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#495` | `#28449` | Crystal Castles | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#496` | `#28449` | Elevator Action | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#497` | `#28449` | Rolling Thunder | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#498` | `#28449` | Rampage | `reference-ip` | Classic Shmup / Run-n-Gun / Arcade Puzzle | `star-swarm`, `gauntlet-crawl`, `bricks`, `stix-slice` |
| `#499` | `#28449` | Double Dragon | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#500` | `#28449` | Final Fight | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#501` | `#28449` | Streets of Rage | `reference-ip` | Side-Scrolling Beat-'em-up | `street-brawler` |
| `#502` | `#28449` | Golden Axe | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#503` | `#28449` | Teenage Mutant Ninja Turtles | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#504` | `#28449` | Teenage Mutant Ninja Turtles: Turtles in Time | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#505` | `#28449` | The Simpsons Arcade Game | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#506` | `#28449` | X-Men | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#507` | `#28449` | Captain Commando | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#508` | `#28449` | Cadillacs and Dinosaurs | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#509` | `#28449` | Alien vs. Predator | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#510` | `#28449` | Dungeons & Dragons: Shadow over Mystara | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#511` | `#28449` | Street Fighter II | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#512` | `#28449` | Street Fighter III: 3rd Strike | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#513` | `#28449` | Street Fighter Alpha 3 | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#514` | `#28449` | Mortal Kombat | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#515` | `#28449` | Mortal Kombat II | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#516` | `#28449` | Ultimate Mortal Kombat 3 | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#517` | `#28449` | Killer Instinct | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#518` | `#28449` | Marvel vs. Capcom 2 | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#519` | `#28449` | Tekken 3 | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#520` | `#28449` | Soulcalibur | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#521` | `#28449` | King of Fighters '98 | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#522` | `#28449` | Samurai Shodown II | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#523` | `#28449` | Fatal Fury | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#524` | `#28449` | Garou: Mark of the Wolves | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#525` | `#28449` | Darkstalkers | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#526` | `#28449` | Virtua Fighter 2 | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#527` | `#28449` | Punch-Out!! | `reference-ip` | Classic Beat-'em-up & Fighting Arcade | `street-brawler`, `citadel-duel` |
| `#528` | `#28449` | NBA Jam | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#529` | `#28449` | NFL Blitz | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#530` | `#28449` | Windjammers | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#531` | `#28449` | Pang / Buster Bros. | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#532` | `#28449` | Snow Bros. | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#533` | `#28449` | Track & Field | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#534` | `#28449` | Star Wars | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#535` | `#28449` | Star Wars Trilogy Arcade | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#536` | `#28449` | Time Crisis | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#537` | `#28449` | House of the Dead | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#538` | `#28449` | Virtua Cop | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#539` | `#28449` | Dance Dance Revolution | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#540` | `#28449` | Beatmania IIDX | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#541` | `#28449` | Taiko no Tatsujin | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#542` | `#28449` | Geometry Dash | `reference-ip` | Arcade Sports / Light-Gun / Rhythm | `rhythm-lanes`, `beat-cascade`, `hex-pulse`, `paddle-ball` |
| `#543` | `#28450` | Downwell | `reference-ip` | Vertical-Descent Action Roguelike | `well-plunge` |
| `#544` | `#28450` | Donut Dodo | `reference-ip` | Modern Arcade Revival | `well-plunge`, `echo-spire`, `chomper-maze` |
| `#545` | `#28450` | Annalynn | `reference-ip` | Modern Arcade Revival | `well-plunge`, `echo-spire`, `chomper-maze` |
| `#546` | `#28450` | Goliath Depot | `reference-ip` | Modern Arcade Revival | `well-plunge`, `echo-spire`, `chomper-maze` |
| `#547` | `#28450` | Larcin Lazer | `reference-ip` | Modern Arcade Revival | `well-plunge`, `echo-spire`, `chomper-maze` |
| `#548` | `#28450` | Serious Scramblers | `reference-ip` | Modern Arcade Revival | `well-plunge`, `echo-spire`, `chomper-maze` |
| `#549` | `#28450` | Singled Out | `reference-ip` | Modern Arcade Revival | `well-plunge`, `echo-spire`, `chomper-maze` |
| `#550` | `#28450` | Pix the Cat | `reference-ip` | Modern Arcade Revival | `well-plunge`, `echo-spire`, `chomper-maze` |
| `#551` | `#28450` | Neon Drive | `reference-ip` | Modern Arcade Revival | `well-plunge`, `echo-spire`, `chomper-maze` |
| `#552` | `#28450` | Jamestown+ | `reference-ip` | Modern Arcade Revival | `well-plunge`, `echo-spire`, `chomper-maze` |
| `#553` | `#28450` | Horizon Chase Turbo | `reference-ip` | Arcade Outrun-Style Racing | `apex-chrono`, `slipstream-sleds`, `lantern-karts` |
| `#554` | `#28450` | Horizon Chase 2 | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#555` | `#28450` | OutRun 2006: Coast 2 Coast | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#556` | `#28450` | Slipstream | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#557` | `#28450` | Hotshot Racing | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#558` | `#28450` | Art of Rally | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#559` | `#28450` | Sonic Racing: CrossWorlds | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#560` | `#28450` | Forza Horizon 6 | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#561` | `#28450` | JDM: Japanese Drift Master | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#562` | `#28450` | Quickdrive | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#563` | `#28450` | Ace Combat 7: Skies Unknown | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#564` | `#28450` | Ace Combat 8: Wings of theve | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#565` | `#28450` | Project Wingman | `reference-ip` | Modern Arcade Racing & Flight Combat | `apex-chrono`, `slipstream-sleds`, `lantern-karts`, `cave-copter` |
| `#566` | `#28450` | Hotline Miami | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#567` | `#28450` | Hotline Miami 2: Wrong Number | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#568` | `#28450` | Katana ZERO | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#569` | `#28450` | Ghostrunner | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#570` | `#28450` | Ghostrunner 2 | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#571` | `#28450` | Neon White | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#572` | `#28450` | ULTRAKILL | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#573` | `#28450` | DOOM Eternal | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#574` | `#28450` | Mullet MadJack | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#575` | `#28450` | Post Void | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#576` | `#28450` | Superhot | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#577` | `#28450` | Severed Steel | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#578` | `#28450` | Anger Foot | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#579` | `#28450` | Broforce | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#580` | `#28450` | Cuphead | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#581` | `#28450` | Blazing Chrome | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#582` | `#28450` | Huntdown | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#583` | `#28450` | Streets of Rage 4 | `reference-ip` | Modern Side-Scrolling Beat-'em-up | `street-brawler` |
| `#584` | `#28450` | Teenage Mutant Ninja Turtles: Shredder's Revenge | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#585` | `#28450` | Mighty Morphin Power Rangers: Rita's Rewind | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#586` | `#28450` | Fight'N Rage | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#587` | `#28450` | River City Girls | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#588` | `#28450` | Castle Crashers | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#589` | `#28450` | Scott Pilgrim vs. The World: The Game | `reference-ip` | Fast Action / Boomer Shooter / Beat-'em-up | `street-brawler`, `twinstick-arena`, `well-plunge` |
| `#590` | `#28450` | Nex Machina | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#591` | `#28450` | Resogun | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#592` | `#28450` | Geometry Wars: Retro Evolved | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#593` | `#28450` | Geometry Wars 3 | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#594` | `#28450` | Super Stardust HD | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#595` | `#28450` | Assault Android Cactus | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#596` | `#28450` | Brotato | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#597` | `#28450` | Halls of Torment | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#598` | `#28450` | HoloCure - Save the Fans! | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#599` | `#28450` | Megabonk | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#600` | `#28450` | ZeroRanger | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#601` | `#28450` | Crimzon Clover: World EXplosion | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#602` | `#28450` | Blue Revolver | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#603` | `#28450` | Mushihimesama | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#604` | `#28450` | Devil Blade Reboot | `reference-ip` | Twin-Stick / Bullet-Heaven / Modern Shmup | `horde-vanguard`, `twinstick-arena`, `pacifism`, `star-swarm` |
| `#605` | `#28450` | Super Hexagon | `reference-ip` | Radial Rhythm-Dodge Survival | `hex-pulse` |
| `#606` | `#28450` | Thumper | `reference-ip` | Rhythm & Rhythm-Action | `hex-pulse`, `rhythm-lanes`, `beat-cascade` |
| `#607` | `#28450` | Sayonara Wild Hearts | `reference-ip` | Rhythm & Rhythm-Action | `hex-pulse`, `rhythm-lanes`, `beat-cascade` |
| `#608` | `#28450` | Hi-Fi RUSH | `reference-ip` | Rhythm & Rhythm-Action | `hex-pulse`, `rhythm-lanes`, `beat-cascade` |
| `#609` | `#28450` | Crypt of the NecroDancer | `reference-ip` | Rhythm & Rhythm-Action | `hex-pulse`, `rhythm-lanes`, `beat-cascade` |
| `#610` | `#28450` | Rift of the NecroDancer | `reference-ip` | Rhythm & Rhythm-Action | `hex-pulse`, `rhythm-lanes`, `beat-cascade` |
| `#611` | `#28450` | Dead as Disco | `reference-ip` | Rhythm & Rhythm-Action | `hex-pulse`, `rhythm-lanes`, `beat-cascade` |
| `#612` | `#28450` | A Dance of Fire and Ice | `reference-ip` | Rhythm & Rhythm-Action | `hex-pulse`, `rhythm-lanes`, `beat-cascade` |
| `#613` | `#28450` | Rhythm Doctor | `reference-ip` | Rhythm & Rhythm-Action | `hex-pulse`, `rhythm-lanes`, `beat-cascade` |
| `#614` | `#28450` | Muse Dash | `reference-ip` | Rhythm & Rhythm-Action | `hex-pulse`, `rhythm-lanes`, `beat-cascade` |
| `#615` | `#28450` | Spin Rhythm XD | `reference-ip` | Rhythm & Rhythm-Action | `hex-pulse`, `rhythm-lanes`, `beat-cascade` |
| `#616` | `#28450` | Street Fighter 6 | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#617` | `#28450` | Tekken 8 | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#618` | `#28450` | Guilty Gear -Strive- | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#619` | `#28450` | Dragon Ball FighterZ | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#620` | `#28450` | Mortal Kombat 1 | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#621` | `#28450` | Rivals of Aether | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#622` | `#28450` | Rivals of Aether II | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#623` | `#28450` | MARVEL Tōkon: Fighting Souls | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#624` | `#28450` | Windjammers 2 | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#625` | `#28450` | Lethal League Blaze | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#626` | `#28450` | TowerFall Ascension | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#627` | `#28450` | Duck Game | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#628` | `#28450` | Nidhogg | `reference-ip` | Modern Fighting & Local Arena | `street-brawler`, `citadel-duel` |
| `#629` | `#28450` | Pac-Man Championship Edition DX+ | `reference-ip` | Modern Arcade Puzzle & Precision Platformer | `echo-spire`, `gravity-flip`, `tetromino-well`, `chain-blobs` |
| `#630` | `#28450` | Tetris Effect: Connected | `reference-ip` | Falling-Block Rhythm Puzzle | `tetromino-well`, `rhythm-lanes` |
| `#631` | `#28450` | Puyo Puyo Tetris 2 | `reference-ip` | Color-Chain & Falling-Block Puzzle | `chain-blobs`, `tetromino-well` |
| `#632` | `#28450` | Luftrausers | `reference-ip` | Modern Arcade Puzzle & Precision Platformer | `echo-spire`, `gravity-flip`, `tetromino-well`, `chain-blobs` |
| `#633` | `#28450` | Super Crate Box | `reference-ip` | Modern Arcade Puzzle & Precision Platformer | `echo-spire`, `gravity-flip`, `tetromino-well`, `chain-blobs` |
| `#634` | `#28450` | VVVVVV | `reference-ip` | Gravity-Flipping Precision Platformer | `gravity-flip` |
| `#635` | `#28450` | Celeste | `reference-ip` | Precision Platformer with Death Replay | `echo-spire`, `gravity-flip` |
| `#636` | `#28450` | Super Meat Boy | `reference-ip` | Precision Platformer with Multi-Replay | `echo-spire` |
| `#637` | `#28450` | OlliOlli World | `reference-ip` | Modern Arcade Puzzle & Precision Platformer | `echo-spire`, `gravity-flip`, `tetromino-well`, `chain-blobs` |
| `#638` | `#28450` | Tony Hawk's Pro Skater 1 + 2 | `reference-ip` | Modern Arcade Puzzle & Precision Platformer | `echo-spire`, `gravity-flip`, `tetromino-well`, `chain-blobs` |
| `#639` | `#28450` | Bomb Rush Cyberfunk | `reference-ip` | Modern Arcade Puzzle & Precision Platformer | `echo-spire`, `gravity-flip`, `tetromino-well`, `chain-blobs` |
| `#640` | `#28450` | Crazy Taxi (modern ports) | `alias-of:#461` | Alias of Crazy Taxi | `#461` |
| `#641` | `#28450` | Jet Set Radio | `reference-ip` | Modern Arcade Puzzle & Precision Platformer | `echo-spire`, `gravity-flip`, `tetromino-well`, `chain-blobs` |
| `#642` | `#28450` | Arcade Sundown | `reference-ip` | Modern Arcade Puzzle & Precision Platformer | `echo-spire`, `gravity-flip`, `tetromino-well`, `chain-blobs` |
| `#643` | `#28450` | Windblown | `reference-ip` | Modern Arcade Puzzle & Precision Platformer | `echo-spire`, `gravity-flip`, `tetromino-well`, `chain-blobs` |
| `#644` | `#28450` | Rayman Legends Retold | `reference-ip` | Modern Arcade Puzzle & Precision Platformer | `echo-spire`, `gravity-flip`, `tetromino-well`, `chain-blobs` |
| `#645` | `#28450` | Skull Horde | `reference-ip` | Modern Arcade Puzzle & Precision Platformer | `echo-spire`, `gravity-flip`, `tetromino-well`, `chain-blobs` |
| `#646` | `#28451` | Nintendo Game & Watch | `platform-target` | handheld (Segmented monochrome LCD (~4:3 / dual-screen)) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#647` | `#28451` | Nintendo Game Boy | `platform-target` | handheld (160x144 (10:9) 4-shade reflective DMG LCD) | `vm:gb` |
| `#648` | `#28451` | Game Boy Pocket | `platform-target` | handheld (160x144 (10:9) high-contrast monochrome LCD) | `vm:gb` |
| `#649` | `#28451` | Game Boy Light | `platform-target` | handheld (160x144 (10:9) EL-backlit monochrome LCD) | `vm:gb` |
| `#650` | `#28451` | Game Boy Color | `platform-target` | handheld (160x144 (10:9) 15-bit RGB reflective TFT) | `vm:gbc`, `vm:gb` |
| `#651` | `#28451` | Game Boy Advance | `platform-target` | handheld (240x160 (3:2) 15-bit RGB TFT) | `vm:gba`, `vm:gb`, `vm:gbc` |
| `#652` | `#28451` | Game Boy Advance SP | `platform-target` | handheld (240x160 (3:2) frontlit/backlit TFT clamshell) | `vm:gba`, `vm:gb`, `vm:gbc` |
| `#653` | `#28451` | Game Boy Micro | `platform-target` | handheld (240x160 (3:2) 2.0-inch backlit TFT) | `vm:gba` |
| `#654` | `#28451` | Nintendo DS | `platform-target` | handheld (Dual 256x192 (4:3) TFT + bottom resistive touch + mic) | `vm:gba` |
| `#655` | `#28451` | Nintendo DS Lite | `platform-target` | handheld (Dual 256x192 (4:3) brighter TFT + touch) | `vm:gba` |
| `#656` | `#28451` | Nintendo DSi | `platform-target` | handheld (Dual 256x192 (4:3) TFT + touch + cameras (no GBA slot)) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#657` | `#28451` | Nintendo 3DS | `platform-target` | handheld (400x240 (5:3) autostereoscopic top + 320x240 (4:3) touch bottom) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#658` | `#28451` | New Nintendo 3DS XL | `platform-target` | handheld (400x240 (5:3) 4.88-inch top + 320x240 (4:3) touch bottom) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#659` | `#28451` | Nintendo 2DS | `platform-target` | handheld (400x240 (5:3) 2D top + 320x240 (4:3) touch bottom) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#660` | `#28451` | New Nintendo 2DS XL | `platform-target` | handheld (400x240 (5:3) 2D XL top + 320x240 (4:3) touch bottom) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#661` | `#28451` | Nintendo Switch | `platform-target` | hybrid-console (1280x720 (16:9) 6.2-inch touch / 1080p docked) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#662` | `#28451` | Nintendo Switch Lite | `platform-target` | handheld (1280x720 (16:9) 5.5-inch touch LCD) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#663` | `#28451` | Nintendo Switch OLED | `platform-target` | hybrid-console (1280x720 (16:9) 7.0-inch OLED touch / 1080p docked) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#664` | `#28451` | Sega Game Gear | `platform-target` | handheld (160x144 (10:9) backlit 12-bit color LCD) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#665` | `#28451` | Sega Nomad | `platform-target` | handheld (320x224 (~4:3) backlit TFT Genesis portable) | `vm:genesis` |
| `#666` | `#28451` | Atari Lynx | `platform-target` | handheld (160x102 (~16:10) backlit color LCD (reversible)) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#667` | `#28451` | NEC TurboExpress | `platform-target` | handheld (256x239 (~4:3) backlit active-matrix LCD) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#668` | `#28451` | SNK Neo Geo Pocket | `platform-target` | handheld (160x152 (~1:1) monochrome LCD) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#669` | `#28451` | Neo Geo Pocket Color | `platform-target` | handheld (160x152 (~1:1) 146-color reflective TFT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#670` | `#28451` | Bandai WonderSwan | `platform-target` | handheld (224x144 (~14:9) monochrome LCD (portrait & landscape)) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#671` | `#28451` | WonderSwan Color | `platform-target` | handheld (224x144 (~14:9) 241-color STN LCD) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#672` | `#28451` | SwanCrystal | `platform-target` | handheld (224x144 (~14:9) high-contrast TFT LCD) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#673` | `#28451` | Sony PlayStation Portable (PSP) | `platform-target` | handheld (480x272 (16:9) 4.3-inch backlit TFT) | `vm:psx` |
| `#674` | `#28451` | PSP Go | `platform-target` | handheld (480x272 (16:9) 3.8-inch slider TFT) | `vm:psx` |
| `#675` | `#28451` | PlayStation Vita | `platform-target` | handheld (960x544 (16:9) 5.0-inch OLED/LCD + front/rear touch) | `vm:psx` |
| `#676` | `#28451` | Nokia N-Gage | `platform-target` | handheld (176x208 (~5:6 portrait) 12-bit color TFT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#677` | `#28451` | Tiger Game.com | `platform-target` | handheld (200x160 (5:4) 4-shade monochrome + resistive touch) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#678` | `#28451` | Gizmondo | `platform-target` | handheld (320x240 (4:3) 2.8-inch TFT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#679` | `#28451` | Tapwave Zodiac | `platform-target` | handheld (480x320 (3:2) 3.8-inch HVGA + touch) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#680` | `#28451` | GP32 | `platform-target` | linux-handheld (320x240 (4:3) 3.5-inch TFT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#681` | `#28451` | GP2X | `platform-target` | linux-handheld (320x240 (4:3) 3.5-inch backlit TFT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#682` | `#28451` | OpenPandora | `platform-target` | linux-handheld (800x480 (5:3) touch + full QWERTY keyboard) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#683` | `#28451` | Playdate | `platform-target` | handheld (400x240 (5:3) 1-bit reflective sharp memory LCD) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#684` | `#28451` | Steam Deck | `platform-target` | pc-handheld (1280x800 (16:10) 7.0-inch 60Hz IPS touch) | `vm:wasm4`, `vm:microw8`, `vm:chip8`, `vm:superchip`, `vm:xochip`, `vm:tic80`, `vm:pico8`, `vm:liko12`, `vm:pyxel`, `vm:lowres-nx`, `vm:uxn`, `vm:vircon32`, `vm:zzt`, `vm:makecode-arcade`, `vm:zmachine`, `vm:glulx`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:dos`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64` |
| `#685` | `#28451` | Steam Deck OLED | `platform-target` | pc-handheld (1280x800 (16:10) 7.4-inch 90Hz HDR OLED touch) | `vm:wasm4`, `vm:microw8`, `vm:chip8`, `vm:superchip`, `vm:xochip`, `vm:tic80`, `vm:pico8`, `vm:liko12`, `vm:pyxel`, `vm:lowres-nx`, `vm:uxn`, `vm:vircon32`, `vm:zzt`, `vm:makecode-arcade`, `vm:zmachine`, `vm:glulx`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:dos`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64` |
| `#686` | `#28451` | ASUS ROG Ally | `platform-target` | pc-handheld (1920x1080 (16:9) 7.0-inch 120Hz VRR IPS touch) | `vm:dos`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#687` | `#28451` | ASUS ROG Ally X | `platform-target` | pc-handheld (1920x1080 (16:9) 7.0-inch 120Hz VRR IPS touch (24GB RAM)) | `vm:dos`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#688` | `#28451` | ASUS ROG Xbox Ally | `platform-target` | pc-handheld (1920x1080 (16:9) 7.0-inch 120Hz VRR touch) | `vm:dos`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#689` | `#28451` | ASUS ROG Xbox Ally X | `platform-target` | pc-handheld (1920x1080 (16:9) 7.0-inch 120Hz VRR touch) | `vm:dos`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#690` | `#28451` | Lenovo Legion Go | `platform-target` | pc-handheld (2560x1600 (16:10) 8.8-inch 144Hz IPS touch) | `vm:dos`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#691` | `#28451` | Lenovo Legion Go S | `platform-target` | pc-handheld (1920x1200 (16:10) 8.0-inch 120Hz VRR touch) | `vm:dos`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#692` | `#28451` | MSI Claw | `platform-target` | pc-handheld (1920x1080 (16:9) 7.0-inch 120Hz VRR IPS touch) | `vm:dos`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#693` | `#28451` | Acer Predator Atlas 8 | `platform-target` | pc-handheld (1920x1200 (16:10) 8.0-inch+ IPS touch) | `vm:dos`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#694` | `#28451` | GPD Win | `platform-target` | pc-handheld (1280x720 (16:9) 5.5-inch touch clamshell) | `vm:dos`, `vm:zmachine`, `vm:glulx`, `vm:zzt`, `vm:pico8`, `vm:tic80`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis` |
| `#695` | `#28451` | GPD Win 2 | `platform-target` | pc-handheld (1280x720 (16:9) 6.0-inch touch clamshell) | `vm:dos`, `vm:zmachine`, `vm:glulx`, `vm:zzt`, `vm:pico8`, `vm:tic80`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx` |
| `#696` | `#28451` | GPD Win 3 | `platform-target` | pc-handheld (1280x720 (16:9) 5.5-inch slider touch) | `vm:dos`, `vm:zmachine`, `vm:glulx`, `vm:zzt`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64` |
| `#697` | `#28451` | GPD Win 4 | `platform-target` | pc-handheld (1920x1080 (16:9) 6.0-inch slider touch) | `vm:dos`, `vm:zmachine`, `vm:glulx`, `vm:zzt`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64` |
| `#698` | `#28451` | GPD Win Mini | `platform-target` | pc-handheld (1920x1080 (16:9) 7.0-inch 120Hz VRR clamshell) | `vm:dos`, `vm:zmachine`, `vm:glulx`, `vm:zzt`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64` |
| `#699` | `#28451` | GPD Win Max 2 | `platform-target` | pc-handheld (2560x1600 (16:10) 10.1-inch touch clamshell) | `vm:dos`, `vm:zmachine`, `vm:glulx`, `vm:zzt`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64` |
| `#700` | `#28451` | GPD XD | `platform-target` | android-handheld (1280x720 (16:9) 5.0-inch IPS touch clamshell) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80` |
| `#701` | `#28451` | AYANEO Pocket Micro | `platform-target` | android-handheld (960x640 (3:2) 3.5-inch IPS (4x integer GBA)) | `vm:gba`, `vm:gb`, `vm:gbc`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx` |
| `#702` | `#28451` | AYANEO Pocket Air Mini | `platform-target` | android-handheld (1280x960 (4:3) compact IPS touch) | `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:gb`, `vm:gbc`, `vm:gba` |
| `#703` | `#28451` | AYANEO Pocket DS | `platform-target` | android-handheld (Dual-screen clamshell (16:9 main OLED + 4:3 secondary touch)) | `vm:nes`, `vm:snes`, `vm:genesis`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80` |
| `#704` | `#28451` | AYANEO Flip DS | `platform-target` | pc-handheld (7.0-inch 1080p 120Hz main + 3.5-inch 960x640 touch bottom) | `vm:dos`, `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#705` | `#28451` | AYN Odin 2 | `platform-target` | android-handheld (1920x1080 (16:9) 6.0-inch IPS touch) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:dos`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#706` | `#28451` | AYN Odin 2 Mini | `platform-target` | android-handheld (1920x1080 (16:9) 5.0-inch Mini-LED touch) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#707` | `#28451` | AYN Odin 2 Portal | `platform-target` | android-handheld (1920x1080 (16:9) 7.0-inch 120Hz OLED touch) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:dos`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#708` | `#28451` | AYN Odin 3 Portal | `platform-target` | android-handheld (1920x1080+ (16:9) 7.0-inch 120Hz+ OLED touch) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:dos`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#709` | `#28451` | AYN Thor | `platform-target` | android-handheld (16:9 high-refresh OLED touch handheld) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#710` | `#28451` | Retroid Pocket 4 Pro | `platform-target` | android-handheld (1334x750 (16:9) 4.7-inch IPS touch) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80` |
| `#711` | `#28451` | Retroid Pocket 5 | `platform-target` | android-handheld (1920x1080 (16:9) 5.5-inch AMOLED touch) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:dos`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#712` | `#28451` | Retroid Pocket 6 | `platform-target` | android-handheld (1920x1080 (16:9) 5.5-inch+ AMOLED touch) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:dos`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#713` | `#28451` | Retroid Pocket Classic | `platform-target` | android-handheld (1240x1080 (~8:7 / 1:1) 3.92-inch vertical AMOLED touch) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:pico8`, `vm:tic80`, `vm:chip8` |
| `#714` | `#28451` | Retroid Pocket Mini V2 | `platform-target` | android-handheld (1240x1080 (~8:7/4:3) 3.92-inch AMOLED touch) | `vm:gb`, `vm:gbc`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80` |
| `#715` | `#28451` | Retroid Pocket Flip 2 | `platform-target` | android-handheld (1920x1080 (16:9) 5.5-inch AMOLED clamshell touch) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#716` | `#28451` | Retroid Pocket Nova | `platform-target` | android-handheld (16:9 high-DPI touch display) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80` |
| `#717` | `#28451` | Retroid Pocket Duo | `platform-target` | android-handheld (Dual-screen touch display (main + companion screen)) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80` |
| `#718` | `#28451` | Anbernic RG35XX | `platform-target` | linux-handheld (640x480 (4:3) 3.5-inch IPS (no touch)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:chip8`, `vm:pico8` |
| `#719` | `#28451` | Anbernic RG35XX Plus | `platform-target` | linux-handheld (640x480 (4:3) 3.5-inch IPS (no touch)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80` |
| `#720` | `#28451` | Anbernic RG35XX Pro | `platform-target` | linux-handheld (640x480 (4:3) 3.5-inch IPS (no touch)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80` |
| `#721` | `#28451` | Anbernic RG35XXSP | `platform-target` | linux-handheld (640x480 (4:3) 3.5-inch IPS clamshell) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:pico8`, `vm:tic80` |
| `#722` | `#28451` | Anbernic RG34XXSP | `platform-target` | linux-handheld (720x480 (3:2) 3.4-inch IPS clamshell (3x integer GBA)) | `vm:gba`, `vm:gb`, `vm:gbc`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:pico8`, `vm:tic80` |
| `#723` | `#28451` | Anbernic RG28XX | `platform-target` | linux-handheld (640x480 (4:3) 2.8-inch IPS micro) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:chip8`, `vm:pico8` |
| `#724` | `#28451` | Anbernic RG Cube | `platform-target` | android-handheld (720x720 (1:1) 3.95-inch IPS touch) | `vm:gb`, `vm:gbc`, `vm:nes`, `vm:snes`, `vm:pico8`, `vm:tic80`, `vm:wasm4`, `vm:chip8` |
| `#725` | `#28451` | Anbernic RG CubeXX | `platform-target` | linux-handheld (720x720 (1:1) 3.95-inch IPS (no touch)) | `vm:gb`, `vm:gbc`, `vm:nes`, `vm:snes`, `vm:pico8`, `vm:tic80`, `vm:wasm4`, `vm:chip8` |
| `#726` | `#28451` | Anbernic RG476H | `platform-target` | android-handheld (1280x960 (4:3) 4.7-inch 120Hz IPS touch) | `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:pico8`, `vm:tic80` |
| `#727` | `#28451` | Anbernic RG477M | `platform-target` | android-handheld (1280x960 (4:3) 4.7-inch 120Hz metal-shell IPS touch) | `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:pico8`, `vm:tic80` |
| `#728` | `#28451` | Anbernic RG Slide | `platform-target` | android-handheld (1280x960 (4:3) 4.7-inch 120Hz slide-out touch) | `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:pico8`, `vm:tic80` |
| `#729` | `#28451` | Anbernic RG Rotate | `platform-target` | android-handheld (Rotatable 4:3 / TATE portrait-landscape touch display) | `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:pico8`, `vm:tic80` |
| `#730` | `#28451` | Anbernic RG DS Plus | `platform-target` | android-handheld (Dual 4:3 touch displays (clamshell)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64` |
| `#731` | `#28451` | Anbernic RG DDS | `platform-target` | android-handheld (Dual-display clamshell with touch support) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64` |
| `#732` | `#28451` | Miyoo Mini | `platform-target` | linux-handheld (640x480 (4:3) 2.8-inch IPS (no Wi-Fi, no analog)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:pico8`, `vm:chip8` |
| `#733` | `#28451` | Miyoo Mini Plus | `platform-target` | linux-handheld (640x480 (4:3) 3.5-inch IPS (Wi-Fi, no analog)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:pico8`, `vm:chip8` |
| `#734` | `#28451` | Miyoo A30 | `platform-target` | linux-handheld (640x480 (4:3) 2.8-inch IPS horizontal (Wi-Fi)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:pico8`, `vm:chip8` |
| `#735` | `#28451` | Miyoo Flip V2 | `platform-target` | linux-handheld (640x480 (4:3) 3.5-inch IPS clamshell (Wi-Fi)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80` |
| `#736` | `#28451` | TrimUI Smart Pro | `platform-target` | linux-handheld (1280x720 (16:9) 4.96-inch IPS (Wi-Fi)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80`, `vm:wasm4` |
| `#737` | `#28451` | TrimUI Brick | `platform-target` | linux-handheld (1024x768 (4:3) 3.2-inch high-DPI IPS (Wi-Fi)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:pico8`, `vm:tic80`, `vm:chip8` |
| `#738` | `#28451` | TrimUI Brick Pro | `platform-target` | linux-handheld (1024x768+ (4:3) hi-DPI vertical IPS (Wi-Fi)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:pico8`, `vm:tic80`, `vm:chip8` |
| `#739` | `#28451` | TrimUI Brick Hammer | `platform-target` | linux-handheld (1024x768 (4:3) 3.2-inch metal-chassis IPS (Wi-Fi)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:pico8`, `vm:tic80`, `vm:chip8` |
| `#740` | `#28451` | Analogue Pocket | `platform-target` | fpga-handheld (1600x1440 (10:9) 3.5-inch LTPS LCD (10x GB integer)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis` |
| `#741` | `#28451` | ModRetro Chromatic | `platform-target` | fpga-handheld (160x144 (10:9) pixel-exact custom backlit IPS) | `vm:gb`, `vm:gbc` |
| `#742` | `#28451` | Evercade EXP-R | `platform-target` | linux-handheld (800x480 (16:9) 4.3-inch IPS + TATE vertical buttons) | `vm:nes`, `vm:snes`, `vm:genesis`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:psx` |
| `#743` | `#28451` | Super Pocket | `platform-target` | linux-handheld (320x240 (4:3) 2.8-inch IPS vertical) | `vm:nes`, `vm:snes`, `vm:genesis`, `vm:gb`, `vm:gbc` |
| `#744` | `#28451` | MagicX Zero 40 | `platform-target` | android-handheld (480x800 (3:5 portrait) 4.0-inch IPS touch) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:pico8`, `vm:tic80` |
| `#745` | `#28451` | MagicX One35 | `platform-target` | android-handheld (960x640 (3:2) 3.5-inch IPS touch (landscape/portrait)) | `vm:gba`, `vm:gb`, `vm:gbc`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:pico8` |
| `#746` | `#28451` | Mangmi Air X | `platform-target` | android-handheld (1920x1080 (16:9) 5.5-inch IPS touch) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64`, `vm:pico8`, `vm:tic80` |
| `#747` | `#28451` | BatleXP G350 | `platform-target` | linux-handheld (640x480 (4:3) 3.5-inch IPS (RK3326)) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:pico8`, `vm:chip8` |
| `#748` | `#28451` | PocketSprite | `platform-target` | micro-handheld (96x64 (3:2) 1.0-inch OLED) | `vm:gb`, `vm:gbc`, `vm:chip8` |
| `#749` | `#28451` | FunKey S | `platform-target` | micro-handheld (240x240 (1:1) 1.54-inch IPS clamshell) | `vm:gb`, `vm:gbc`, `vm:gba`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:pico8`, `vm:chip8` |
| `#750` | `#28451` | Powkiddy RGB30 | `platform-target` | linux-handheld (720x720 (1:1) 4.0-inch IPS (RK3566, Wi-Fi)) | `vm:pico8`, `vm:tic80`, `vm:wasm4`, `vm:gb`, `vm:gbc`, `vm:nes`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:chip8` |
| `#751` | `#28451` | Magnavox Odyssey | `platform-target` | home-console (Analog 4:3 CRT (3 monochrome spots + vertical line + screen overlays)) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#752` | `#28451` | Pong | `platform-target` | home-console (4:3 monochrome/color CRT (ball + 2 paddles + 7-seg score)) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#753` | `#28451` | Atari 2600 | `platform-target` | home-console (160x192 (~4:3 NTSC) 128-color CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#754` | `#28451` | Atari 5200 | `platform-target` | home-console (320x192 (~4:3) 256-color ANTIC/GTIA CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#755` | `#28451` | Atari 7800 | `platform-target` | home-console (160x240 / 320x240 (4:3) 256-color CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#756` | `#28451` | Atari Jaguar | `platform-target` | home-console (320x240+ (4:3) 16/24-bit color CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#757` | `#28451` | Intellivision | `platform-target` | home-console (159x96 (~4:3) 16-color CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#758` | `#28451` | ColecoVision | `platform-target` | home-console (256x192 (4:3) 16-color CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#759` | `#28451` | Vectrex | `platform-target` | home-console (Monochrome vector CRT (3:4 vertical, physical color overlays)) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#760` | `#28451` | FairChild Channel F | `platform-target` | home-console (128x64 (4:3) 8-color CRT (first ROM cartridge console)) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#761` | `#28451` | Nintendo Entertainment System (NES / Famicom) | `platform-target` | home-console (256x240 (4:3) 54-color PPU CRT) | `vm:nes` |
| `#762` | `#28451` | Super Nintendo Entertainment System (SNES / Super Famicom) | `platform-target` | home-console (256x224 / 512x448 (4:3) 15-bit RGB PPU CRT) | `vm:snes` |
| `#763` | `#28451` | Nintendo 64 | `platform-target` | home-console (320x240 / 640x480 (4:3) 3D RDP CRT) | `vm:n64` |
| `#764` | `#28451` | Nintendo GameCube | `platform-target` | home-console (640x480 (4:3/16:9) 480p progressive CRT/LCD) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#765` | `#28451` | Wii | `platform-target` | home-console (640x480 (4:3/16:9) 480p) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#766` | `#28451` | Wii U | `platform-target` | home-console (1080p (16:9) TV + 854x480 (16:9) GamePad touch screen) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#767` | `#28451` | Sega SG-1000 | `platform-target` | home-console (256x192 (4:3) 16-color CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#768` | `#28451` | Sega Master System | `platform-target` | home-console (256x192 / 256x224 (4:3) 64-color VDP CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#769` | `#28451` | Sega Genesis / Mega Drive | `platform-target` | home-console (320x224 (4:3) 512-color VDP CRT) | `vm:genesis` |
| `#770` | `#28451` | Sega CD | `platform-target` | home-console (320x224 (4:3) Genesis VDP + ASIC scaling/rotation) | `vm:genesis` |
| `#771` | `#28451` | Sega 32X | `platform-target` | home-console (320x224 (4:3) 15-bit framebuffer + Genesis VDP) | `vm:genesis` |
| `#772` | `#28451` | Sega Saturn | `platform-target` | home-console (320x224 to 704x480 (4:3) quad-polygon/2D VDP) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#773` | `#28451` | Sega Dreamcast | `platform-target` | home-console (640x480 (4:3) crisp 480p VGA) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#774` | `#28451` | NEC TurboGrafx-16 / PC Engine | `platform-target` | home-console (256-512x239 (4:3) 512-color CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#775` | `#28451` | TurboDuo | `platform-target` | home-console (256-512x239 (4:3) Super CD-ROM2 CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#776` | `#28451` | SNK Neo Geo AES | `platform-target` | home-console (320x224 (4:3) 4,096-color arcade CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#777` | `#28451` | Neo Geo CD | `platform-target` | home-console (320x224 (4:3) 4,096-color CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#778` | `#28451` | 3DO Interactive Multiplayer | `platform-target` | home-console (320x240 / 640x480 (4:3) 16/24-bit CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#779` | `#28451` | Philips CD-i | `platform-target` | home-console (384x280 (4:3) interactive video CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#780` | `#28451` | Commodore CDTV | `platform-target` | home-console (320x256 to 640x512 (4:3) OCS Amiga CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#781` | `#28451` | Amiga CD32 | `platform-target` | home-console (320x256 to 640x512 (4:3) AGA 24-bit palette CRT) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#782` | `#28451` | Sony PlayStation (PS1) | `platform-target` | home-console (320x240 / 640x480 (4:3) 3D GPU CRT) | `vm:psx` |
| `#783` | `#28451` | PlayStation 2 (PS2) | `platform-target` | home-console (640x448 / 480p (4:3/16:9)) | `vm:psx` |
| `#784` | `#28451` | PlayStation 3 (PS3) | `platform-target` | home-console (1280x720 / 1920x1080 (16:9) HDMI) | `vm:psx` |
| `#785` | `#28451` | Microsoft Xbox | `platform-target` | home-console (480p / 720p (4:3/16:9)) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#786` | `#28451` | Xbox 360 | `platform-target` | home-console (1280x720 / 1920x1080 (16:9) HDMI) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#787` | `#28451` | Ouya | `platform-target` | home-console (1920x1080 (16:9) HDMI Android TV) | `vm:nes`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:snes`, `vm:genesis`, `vm:psx`, `vm:n64` |
| `#788` | `#28451` | Analogue Nt | `platform-target` | fpga-console (1080p HDMI / RGB 240p (4:3 integer)) | `vm:nes` |
| `#789` | `#28451` | Analogue Super Nt | `platform-target` | fpga-console (1080p HDMI (4:3 / 8:7 integer)) | `vm:snes` |
| `#790` | `#28451` | Analogue Mega Sg | `platform-target` | fpga-console (1080p HDMI (4:3 integer)) | `vm:genesis` |
| `#791` | `#28451` | Analogue Duo | `platform-target` | fpga-console (1080p HDMI (4:3 integer)) | [`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |
| `#792` | `#28451` | Analogue 3D | `platform-target` | fpga-console (4K HDMI with CRT filter modes (4:3)) | `vm:n64` |
| `#793` | `#28451` | MiSTer FPGA | `platform-target` | multi-fpga (240p analog RGB / 1080p HDMI (integer multi-aspect)) | `vm:nes`, `vm:snes`, `vm:genesis`, `vm:gb`, `vm:gbc`, `vm:gba`, `vm:psx`, `vm:n64`, `vm:dos`, `vm:chip8` |
| `#794` | `#28452` | Screeps: World | `reference-ip` | Programmable MMO Strategy | `core-arena`, `diplomacy-at-dawn` |
| `#795` | `#28452` | Screeps: Arena | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#796` | `#28452` | Core War | `implemented:core-arena` | Core Arena | `core-arena` |
| `#797` | `#28452` | Robocode | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#798` | `#28452` | Gladiabots | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#799` | `#28452` | Battlecode | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#800` | `#28452` | Halite | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#801` | `#28452` | CodinGame | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#802` | `#28452` | Leek Wars | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#803` | `#28452` | CodeCombat | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#804` | `#28452` | Bitburner | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#805` | `#28452` | Grey Hack | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#806` | `#28452` | HackOS | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#807` | `#28452` | Idle Hacking: An Inaction RPG | `reference-ip` | Programming Battle / Hacking Sim | `core-arena`, `vaultbreak` |
| `#808` | `#28452` | TIS-100 | `reference-ip` | Assembly Logic-Node Puzzle | `signal-circuit`, `core-arena` |
| `#809` | `#28452` | SHENZHEN I/O | `reference-ip` | Circuit & Microcontroller Puzzle | `signal-circuit`, `wireworld-lab` |
| `#810` | `#28452` | EXAPUNKS | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#811` | `#28452` | SpaceChem | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#812` | `#28452` | Infinifactory | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#813` | `#28452` | Opus Magnum | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#814` | `#28452` | Molek-Syntez | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#815` | `#28452` | Last Call BBS | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#816` | `#28452` | Human Resource Machine | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#817` | `#28452` | 7 Billion Humans | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#818` | `#28452` | The Farmer Was Replaced | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#819` | `#28452` | The Miner Was Replaced | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#820` | `#28452` | JOY OF PROGRAMMING | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#821` | `#28452` | Turing Complete | `reference-ip` | Boolean Logic-Gate Computer Builder | `signal-circuit`, `wireworld-lab` |
| `#822` | `#28452` | CRUMB Circuit Simulator | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#823` | `#28452` | MHRD | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#824` | `#28452` | Silicon Zeroes | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#825` | `#28452` | Prime Mover | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#826` | `#28452` | Logic World | `reference-ip` | Assembly / Circuit / Logic-Gate Puzzle | `signal-circuit`, `wireworld-lab`, `core-arena` |
| `#827` | `#28452` | NandGame | `reference-ip` | Interactive Logic-Gate Tutorial | `signal-circuit`, `wireworld-lab` |
| `#828` | `#28452` | Autonauts | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#829` | `#28452` | Autonauts vs Piratebots | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#830` | `#28452` | Colobot | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#831` | `#28452` | Craftomation 101 | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#832` | `#28452` | while True: learn() | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#833` | `#28452` | Bots Are Stupid | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#834` | `#28452` | Comet 64 | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#835` | `#28452` | Copy Editor: A RegEx Puzzle | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#836` | `#28452` | Move Code Lines | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#837` | `#28452` | Database Detective | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#838` | `#28452` | SQL Murder Mystery | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#839` | `#28452` | Code Rivals: Robot Programming Battle | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#840` | `#28452` | Bot Battles | `implemented:core-arena` | Core Arena | `core-arena` |
| `#841` | `#28452` | Battle Bot Tactics | `planned-original:battle-bot-tactics` | Tactical Bot Arena | `battle-bot-tactics` (roadmap) |
| `#842` | `#28452` | Clank-Robotics | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#843` | `#28452` | Battle RC | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#844` | `#28452` | Plasma | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#845` | `#28452` | Terranny | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#846` | `#28452` | Carnage Heart | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#847` | `#28452` | Carnage Heart EXA | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#848` | `#28452` | Mindrover | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#849` | `#28452` | RobotWar | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#850` | `#28452` | CROBOTS | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#851` | `#28452` | Omega | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#852` | `#28452` | Else Heart.Break() | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#853` | `#28452` | Hack 'n' Slash | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#854` | `#28452` | Desynced | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#855` | `#28452` | Shapez | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#856` | `#28452` | Shapez 2 | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#857` | `#28452` | Robo Instructus | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#858` | `#28452` | Signal State | `reference-ip` | Modular Signal-Routing Puzzle | `signal-circuit` |
| `#859` | `#28452` | Abi-Dos | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#860` | `#28452` | Virtual Circuit Board | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#861` | `#28452` | Retro Gadgets | `reference-ip` | Automation / Programming / Bot-Battle Sim | `core-arena`, `signal-circuit`, `sand-factory` |
| `#862` | `#28452` | PICO-8 | `vm-supported:pico8` | VM (107 carts) | `vm:pico8` |
| `#863` | `#28452` | TIC-80 | `vm-supported:tic80` | VM (29 carts) | `vm:tic80` |
| `#864` | `#28452` | Uplink | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#865` | `#28452` | NITE Team 4 | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#866` | `#28452` | Hacker Evolution | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#867` | `#28452` | Hacker Evolution: Untold | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#868` | `#28452` | Hacker Evolution Duality | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#869` | `#28452` | Street Hacker | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#870` | `#28452` | Slavehack | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#871` | `#28452` | Hacker Experience | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#872` | `#28452` | s0urce.io | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#873` | `#28452` | Terminal Hacker: Override | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#874` | `#28452` | Network & Cyber Security Simulator | `planned-original:network-cyber-sim` | Network Security Sim | `network-cyber-sim` (roadmap) |
| `#875` | `#28452` | Project DeepWeb | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#876` | `#28452` | Duskers | `reference-ip` | Cybersecurity & Terminal Hacking Sim | `core-arena`, `vaultbreak`, `signal-circuit` |
| `#877` | `#28453` | Cogmind | `reference-ip` | Traditional ASCII / CLI Roguelike | `rogue-fov-dungeon`, `abyss-ledger`, `emberhold` |
| `#878` | `#28453` | NetHack | `reference-ip` | Traditional ASCII Roguelike (OSS) | `rogue-fov-dungeon`, `abyss-ledger`, `emberhold` |
| `#879` | `#28453` | Rogue | `implemented:rogue-fov-dungeon` | Rogue FOV Dungeon | `rogue-fov-dungeon` |
| `#880` | `#28453` | Angband | `reference-ip` | Traditional ASCII / CLI Roguelike | `rogue-fov-dungeon`, `abyss-ledger`, `emberhold` |
| `#881` | `#28453` | Brogue | `reference-ip` | Traditional ASCII / CLI Roguelike | `rogue-fov-dungeon`, `abyss-ledger`, `emberhold` |
| `#882` | `#28453` | ADOM | `reference-ip` | Traditional ASCII / CLI Roguelike | `rogue-fov-dungeon`, `abyss-ledger`, `emberhold` |
| `#883` | `#28453` | Dungeon Crawl Stone Soup | `reference-ip` | Traditional ASCII / CLI Roguelike | `rogue-fov-dungeon`, `abyss-ledger`, `emberhold` |
| `#884` | `#28453` | Tales of Maj'Eyal | `reference-ip` | Traditional ASCII / CLI Roguelike | `rogue-fov-dungeon`, `abyss-ledger`, `emberhold` |
| `#885` | `#28453` | SanctuaryRPG: Black Edition | `reference-ip` | Traditional ASCII / CLI Roguelike | `rogue-fov-dungeon`, `abyss-ledger`, `emberhold` |
| `#886` | `#28453` | Stone Story RPG | `reference-ip` | Traditional ASCII / CLI Roguelike | `rogue-fov-dungeon`, `abyss-ledger`, `emberhold` |
| `#887` | `#28453` | Warsim: The Realm of Aslona | `reference-ip` | Traditional ASCII / CLI Roguelike | `rogue-fov-dungeon`, `abyss-ledger`, `emberhold` |
| `#888` | `#28453` | A Dark Room | `reference-ip` | Minimalist Text Idle/Incremental | `ember-engine-idle`, `brass-lantern-if` |
| `#889` | `#28453` | Candy Box | `reference-ip` | Text-Based Idle / Incremental | `ember-engine-idle`, `brass-lantern-if` |
| `#890` | `#28453` | Candy Box 2 | `reference-ip` | Text-Based Idle / Incremental | `ember-engine-idle`, `brass-lantern-if` |
| `#891` | `#28453` | Universal Paperclips | `reference-ip` | Exponential Idle/Incremental | `ember-engine-idle` |
| `#892` | `#28453` | Kittens Game | `reference-ip` | Text-Based Idle / Incremental | `ember-engine-idle`, `brass-lantern-if` |
| `#893` | `#28453` | Evolve Idle | `reference-ip` | Text-Based Idle / Incremental | `ember-engine-idle`, `brass-lantern-if` |
| `#894` | `#28453` | Observation | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#895` | `#28453` | Stories Untold | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#896` | `#28453` | Mu Complex | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#897` | `#28453` | Digital: A Love Story | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#898` | `#28453` | Analogue: A Hate Story | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#899` | `#28453` | Emily is Away | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#900` | `#28453` | Orwell | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#901` | `#28453` | Orwell: Ignorance is Strength | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#902` | `#28453` | Hypnospace Outlaw | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#903` | `#28453` | Her Story | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#904` | `#28453` | Telling Lies | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#905` | `#28453` | Immortality | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#906` | `#28453` | Mainlining | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#907` | `#28453` | Song of Farca | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#908` | `#28453` | Cyber Manhunt | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#909` | `#28453` | Cyber Manhunt 2 | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#910` | `#28453` | Do Not Feed the Monkeys | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#911` | `#28453` | Papers Please | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#912` | `#28453` | Midnight Protocol | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#913` | `#28453` | Invisible Inc. | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#914` | `#28453` | Heat Signature | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#915` | `#28453` | Watch Dogs | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#916` | `#28453` | Watch Dogs 2 | `reference-ip` | Investigation / OS-Desktop / Stealth Hacking | `archivists-conspiracy`, `vaultbreak`, `brass-lantern-if` |
| `#917` | `#28453` | Ostranauts | `reference-ip` | Diegetic Cockpit / Submarine / Radar Sim | `sonar-hunt`, `drift-salvage`, `lunar-lander` |
| `#918` | `#28453` | HighFleet | `reference-ip` | Diegetic Cockpit / Submarine / Radar Sim | `sonar-hunt`, `drift-salvage`, `lunar-lander` |
| `#919` | `#28453` | Objects in Space | `reference-ip` | Diegetic Cockpit / Submarine / Radar Sim | `sonar-hunt`, `drift-salvage`, `lunar-lander` |
| `#920` | `#28453` | Tin Can | `reference-ip` | Diegetic Cockpit / Submarine / Radar Sim | `sonar-hunt`, `drift-salvage`, `lunar-lander` |
| `#921` | `#28453` | Nauticrawl | `reference-ip` | Diegetic Cockpit / Submarine / Radar Sim | `sonar-hunt`, `drift-salvage`, `lunar-lander` |
| `#922` | `#28453` | Iron Lung | `reference-ip` | Diegetic Cockpit / Submarine / Radar Sim | `sonar-hunt`, `drift-salvage`, `lunar-lander` |
| `#923` | `#28453` | Voices of the Void | `reference-ip` | Diegetic Cockpit / Submarine / Radar Sim | `sonar-hunt`, `drift-salvage`, `lunar-lander` |
| `#924` | `#28453` | Signal Simulator | `reference-ip` | Diegetic Cockpit / Submarine / Radar Sim | `sonar-hunt`, `drift-salvage`, `lunar-lander` |
| `#925` | `#28453` | Windowkill | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#926` | `#28453` | Drag and Shoot | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#927` | `#28453` | WindowFrame | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#928` | `#28453` | HopSlide | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#929` | `#28453` | Flappy Windows | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#930` | `#28453` | Outcore: Desktop Adventure | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#931` | `#28453` | Folder Dungeon | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#932` | `#28453` | Cursorblade | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#933` | `#28453` | There Is No Game: Wrong Dimension | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#934` | `#28453` | OneShot | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#935` | `#28453` | Doki Doki Literature Club | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#936` | `#28453` | IMSCARED | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#937` | `#28453` | KinitoPET | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#938` | `#28453` | Buddy Simulator 1984 | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#939` | `#28453` | Inscryption | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#940` | `#28453` | Pony Island | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#941` | `#28453` | The Hex | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#942` | `#28453` | Calendula | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#943` | `#28453` | No Players Online | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#944` | `#28453` | Kingsway | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#945` | `#28453` | Progressbar95 | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#946` | `#28453` | Broken Reality | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#947` | `#28453` | Needy Streamer Overload | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#948` | `#28453` | Desktop Dungeons | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#949` | `#28453` | Rusty's Retirement | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#950` | `#28453` | Screenbound | `reference-ip` | Multi-Window / Meta-Desktop / Fourth-Wall | `archivists-conspiracy`, `ember-engine-idle`, `deck-delver` |
| `#951` | `#28454` | Superliminal | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#952` | `#28454` | Viewfinder | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#953` | `#28454` | Antichamber | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#954` | `#28454` | Manifold Garden | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#955` | `#28454` | Patrick's Parabox | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#956` | `#28454` | Maquette | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#957` | `#28454` | Monument Valley | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#958` | `#28454` | Monument Valley 2 | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#959` | `#28454` | Hyperbolica | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#960` | `#28454` | 4D Golf | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#961` | `#28454` | 4D Toys | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#962` | `#28454` | Miegakure | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#963` | `#28454` | 5D Chess with Multiverse Time Travel | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#964` | `#28454` | Fez | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#965` | `#28454` | Braid | `reference-ip` | Non-Euclidean / 4D / Perspective Puzzle | `mirror-vault`, `mirror-lasers`, `axiom-blocks` |
| `#966` | `#28454` | Return of the Obra Dinn | `reference-ip` | Deductive Mystery Investigation | `archivists-conspiracy` |
| `#967` | `#28454` | The Case of the Golden Idol | `reference-ip` | Deductive Mystery Investigation | `archivists-conspiracy` |
| `#968` | `#28454` | The Rise of the Golden Idol | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#969` | `#28454` | The Roottrees Are Dead | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#970` | `#28454` | Funeral For The Sun | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#971` | `#28454` | Chants of Sennaar | `reference-ip` | Language-Deciphering Puzzle | `lexicon-ledger`, `cryptogram` |
| `#972` | `#28454` | Heaven's Vault | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#973` | `#28454` | Animal Well | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#974` | `#28454` | Blue Prince | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#975` | `#28454` | Lorelei and the Laser Eyes | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#976` | `#28454` | Leap Year | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#977` | `#28454` | Void Stranger | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#978` | `#28454` | Stephen's Sausage Roll | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#979` | `#28454` | A Monster's Expedition | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#980` | `#28454` | Can of Wormholes | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#981` | `#28454` | Bonfire Peaks | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#982` | `#28454` | Recursed | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#983` | `#28454` | Gorogoa | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#984` | `#28454` | Framed | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#985` | `#28454` | Framed 2 | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#986` | `#28454` | Storyteller | `reference-ip` | Deduction / Language / Sokoban Puzzle | `archivists-conspiracy`, `lexicon-ledger`, `sokoban`, `axiom-blocks` |
| `#987` | `#28454` | Superhot: Mind Control Delete | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#988` | `#28454` | Metal: Hellsinger | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#989` | `#28454` | BPM: Bullets Per Minute | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#990` | `#28454` | Trombone Champ | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#991` | `#28454` | Katamari Damacy | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#992` | `#28454` | Donut County | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#993` | `#28454` | Untitled Goose Game | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#994` | `#28454` | I Am Bread | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#995` | `#28454` | Surgeon Simulator | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#996` | `#28454` | Octodad: Dadliest Catch | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#997` | `#28454` | Manual Samuel | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#998` | `#28454` | A Difficult Game About Climbing | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#999` | `#28454` | Chained Together | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#1000` | `#28454` | Keep Talking and Nobody Explodes | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#1001` | `#28454` | Spaceteam | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#1002` | `#28454` | Screencheat | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#1003` | `#28454` | SpyParty | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#1004` | `#28454` | Quantum League | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#1005` | `#28454` | Lemnis Gate | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#1006` | `#28454` | Achron | `reference-ip` | Rhythm-Action / Physics Comedy / Asymmetric Co-op | `hex-pulse`, `vaultbreak`, `rhythm-lanes` |
| `#1007` | `#28454` | Shotgun King: The Final Checkmate | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1008` | `#28454` | Pawnbarian | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1009` | `#28454` | Luck Be a Landlord | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1010` | `#28454` | Peglin | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1011` | `#28454` | Ballionaire | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1012` | `#28454` | Buckshot Roulette | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1013` | `#28454` | Liar's Bar | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1014` | `#28454` | Lethal Company | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1015` | `#28454` | Content Warning | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1016` | `#28454` | Phasmophobia | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1017` | `#28454` | Pacific Drive | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1018` | `#28454` | Dredge | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1019` | `#28454` | Strange Horticulture | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1020` | `#28454` | Potion Craft: Alchemist Simulator | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1021` | `#28454` | Unpacking | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1022` | `#28454` | A Little to the Left | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1023` | `#28454` | Wilmot's Warehouse | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1024` | `#28454` | Backpack Hero | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1025` | `#28454` | Backpack Battles | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1026` | `#28454` | Dome Keeper | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1027` | `#28454` | Dave the Diver | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1028` | `#28454` | Cult of the Lamb | `reference-ip` | Tactical / Inventory Roguelike & Co-op Horror | `deck-delver`, `abyss-ledger`, `pentomino-tiling` |
| `#1029` | `#28454` | Echo | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1030` | `#28454` | Receiver | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1031` | `#28454` | Receiver 2 | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1032` | `#28454` | Hellish Quart | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1033` | `#28454` | Your Only Move Is HUSTLE | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1034` | `#28454` | Divekick | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1035` | `#28454` | Nidhogg 2 | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1036` | `#28454` | Samurai Gunn | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1037` | `#28454` | Ultimate Chicken Horse | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1038` | `#28454` | Move or Die | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1039` | `#28454` | Pico Park | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1040` | `#28454` | It Takes Two | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1041` | `#28454` | Split Fiction | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1042` | `#28454` | Brothers: A Tale of Two Sons | `reference-ip` | Precision / Turn-Based Duel & Party Co-op | `citadel-duel`, `street-brawler`, `bastion-turn` |
| `#1043` | `#28454` | Death Stranding | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1044` | `#28454` | Shadow of the Colossus | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1045` | `#28454` | The Unfinished Swan | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1046` | `#28454` | What Remains of Edith Finch | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1047` | `#28454` | Echo Point Nova | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1048` | `#28454` | Cruelty Squad | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1049` | `#28454` | Sanabi | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1050` | `#28454` | Carrion | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1051` | `#28454` | Gravity Rush | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1052` | `#28454` | Gravity Rush 2 | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1053` | `#28454` | Portal Reloaded | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1054` | `#28454` | The Talos Principle | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1055` | `#28454` | The Talos Principle 2 | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1056` | `#28454` | The Witness | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1057` | `#28454` | Cocoon | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1058` | `#28454` | Inside | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1059` | `#28454` | Limbo | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1060` | `#28454` | Slay the Princess | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1061` | `#28454` | Disco Elysium | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1062` | `#28454` | Citizen Sleeper | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1063` | `#28454` | Pentiment | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1064` | `#28454` | Norco | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1065` | `#28454` | Kentucky Route Zero | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1066` | `#28454` | 1000xResist | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1067` | `#28454` | Signalis | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1068` | `#28454` | Mouthwashing | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1069` | `#28454` | Arctic Eggs | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1070` | `#28454` | Shroom and Gloom | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1071` | `#28454` | Order of the Sinking Star | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1072` | `#28454` | Hungry Horrors | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1073` | `#28454` | Heck Deck | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1074` | `#28454` | Red Handed | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1075` | `#28454` | Autoball | `reference-ip` | Narrative Indie / Spatial Puzzle / Horror | `brass-lantern-if`, `archivists-conspiracy`, `mirror-vault` |
| `#1076` | `#28455` | Guild Wars 1/2/3 | `alias-of:#244` | Alias of Guild Wars 2 | `#244` |
| `#1077` | `#28455` | baldurs gate | `reference-ip` | CRPG / VRMMO / Anime-Inspired World | `guildhall-frontier`, `dragon-inn-door`, `bloodline-ascent` |
| `#1078` | `#28455` | Neverwinter nights | `reference-ip` | CRPG / VRMMO / Anime-Inspired World | `guildhall-frontier`, `dragon-inn-door`, `bloodline-ascent` |
| `#1079` | `#28455` | Skyrim | `reference-ip` | CRPG / VRMMO / Anime-Inspired World | `guildhall-frontier`, `dragon-inn-door`, `bloodline-ascent` |
| `#1080` | `#28455` | games with popular or interesting  multiplayer mechanics | `planned-original:multiplayer-mechanics-lab` | Multiplayer Mechanics Showcase | `multiplayer-mechanics-lab` (roadmap) |
| `#1081` | `#28455` | systems to allow multiplayer hosted by users or custom games and rooms | `implemented:lounge` | Lounge | `lounge` |
| `#1082` | `#28455` | extensions | `planned-original:in-game-extensions-kit` | In-Game Extensions | `in-game-extensions-kit` (roadmap) |
| `#1083` | `#28455` | plugins | `planned-original:sandbox-plugin-host` | Plugin Architecture | `sandbox-plugin-host` (roadmap) |
| `#1084` | `#28455` | custom apps in the game | `implemented:launchpad` | ID Launchpad | `launchpad` |
| `#1085` | `#28455` | games that operate tactics over long time periods | `implemented:diplomacy-at-dawn` | Diplomacy at Dawn | `diplomacy-at-dawn` |
| `#1086` | `#28455` | guilds parties | `implemented:guildhall-frontier` | Guildhall Frontier | `guildhall-frontier` |
| `#1087` | `#28455` | mounts | `planned-original:frontier-mounts` | Mounts & Overland Travel | `frontier-mounts` (roadmap) |
| `#1088` | `#28455` | pvp | `implemented:guildhall-frontier` | Guildhall Frontier | `guildhall-frontier` |
| `#1089` | `#28455` | player killers | `planned-original:bounty-frontier` | Open-World PvP / Bounties | `bounty-frontier` (roadmap) |
| `#1090` | `#28455` | hack//sign ghost in the shell | `reference-ip` | CRPG / VRMMO / Anime-Inspired World | `guildhall-frontier`, `dragon-inn-door`, `bloodline-ascent` |
| `#1091` | `#28455` | infinite dendogram | `reference-ip` | CRPG / VRMMO / Anime-Inspired World | `guildhall-frontier`, `dragon-inn-door`, `bloodline-ascent` |
| `#1092` | `#28455` | overgeared | `reference-ip` | CRPG / VRMMO / Anime-Inspired World | `guildhall-frontier`, `dragon-inn-door`, `bloodline-ascent` |
| `#1093` | `#28455` | Darwin's game | `reference-ip` | CRPG / VRMMO / Anime-Inspired World | `guildhall-frontier`, `dragon-inn-door`, `bloodline-ascent` |
| `#1094` | `#28455` | overlord | `reference-ip` | CRPG / VRMMO / Anime-Inspired World | `guildhall-frontier`, `dragon-inn-door`, `bloodline-ascent` |
| `#1095` | `#28455` | a wild last boss appeared | `reference-ip` | CRPG / VRMMO / Anime-Inspired World | `guildhall-frontier`, `dragon-inn-door`, `bloodline-ascent` |
| `#1096` | `#28455` | bofuri | `reference-ip` | CRPG / VRMMO / Anime-Inspired World | `guildhall-frontier`, `dragon-inn-door`, `bloodline-ascent` |
| `#1097` | `#28455` | Shangri la frontier | `reference-ip` | CRPG / VRMMO / Anime-Inspired World | `guildhall-frontier`, `dragon-inn-door`, `bloodline-ascent` |
| `#1098` | `#28455` | starcraft | `reference-ip` | RTS / MOBA / Ghost Racing / ARPG | `apex-chrono`, `bastion-turn`, `citadel-duel`, `abyss-ledger` |
| `#1099` | `#28455` | warcraft 3 | `reference-ip` | RTS / MOBA / Ghost Racing / ARPG | `apex-chrono`, `bastion-turn`, `citadel-duel`, `abyss-ledger` |
| `#1100` | `#28455` | leader of legends | `alias-of:#1111` | Alias of League of Legends | `#1111` |
| `#1101` | `#28455` | trackmania especially | `alias-of:#382` | Alias of Trackmania | `#382` |
| `#1102` | `#28455` | dota dota2 | `alias-of:#1110` | Alias of Dota 2 | `#1110` |
| `#1103` | `#28455` | heroes of the Storm | `reference-ip` | RTS / MOBA / Ghost Racing / ARPG | `apex-chrono`, `bastion-turn`, `citadel-duel`, `abyss-ledger` |
| `#1104` | `#28455` | Hytale | `reference-ip` | RTS / MOBA / Ghost Racing / ARPG | `apex-chrono`, `bastion-turn`, `citadel-duel`, `abyss-ledger` |
| `#1105` | `#28455` | Trackmania Nations Forever | `reference-ip` | Precision Time-Attack Ghost Racing | `apex-chrono`, `slipstream-sleds` |
| `#1106` | `#28455` | Trackmania 2 | `reference-ip` | Precision Time-Attack Ghost Racing | `apex-chrono`, `slipstream-sleds` |
| `#1107` | `#28455` | Warcraft III: Reforged | `reference-ip` | RTS / MOBA / Ghost Racing / ARPG | `apex-chrono`, `bastion-turn`, `citadel-duel`, `abyss-ledger` |
| `#1108` | `#28455` | StarCraft II | `reference-ip` | RTS / MOBA / Ghost Racing / ARPG | `apex-chrono`, `bastion-turn`, `citadel-duel`, `abyss-ledger` |
| `#1109` | `#28455` | DotA | `reference-ip` | RTS / MOBA / Ghost Racing / ARPG | `apex-chrono`, `bastion-turn`, `citadel-duel`, `abyss-ledger` |
| `#1110` | `#28455` | Dota 2 | `reference-ip` | RTS / MOBA / Ghost Racing / ARPG | `apex-chrono`, `bastion-turn`, `citadel-duel`, `abyss-ledger` |
| `#1111` | `#28455` | League of Legends | `reference-ip` | RTS / MOBA / Ghost Racing / ARPG | `apex-chrono`, `bastion-turn`, `citadel-duel`, `abyss-ledger` |
| `#1112` | `#28455` | Diablo II | `reference-ip` | RTS / MOBA / Ghost Racing / ARPG | `apex-chrono`, `bastion-turn`, `citadel-duel`, `abyss-ledger` |
| `#1113` | `#28455` | Diablo II: Resurrected | `reference-ip` | RTS / MOBA / Ghost Racing / ARPG | `apex-chrono`, `bastion-turn`, `citadel-duel`, `abyss-ledger` |
| `#1114` | `#28455` | s&box | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1115` | `#28455` | Resonite | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1116` | `#28455` | NeosVR | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1117` | `#28455` | ChilloutVR | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1118` | `#28455` | Rec Room | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1119` | `#28455` | Core | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1120` | `#28455` | Overwatch 2 | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1121` | `#28455` | Halo Infinite | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1122` | `#28455` | Halo: The Master Chief Collection | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1123` | `#28455` | Counter-Strike 2 | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1124` | `#28455` | Counter-Strike: Source | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1125` | `#28455` | Counter-Strike 1.6 | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1126` | `#28455` | Team Fortress 2 | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1127` | `#28455` | Quake Live | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1128` | `#28455` | Quake III Arena | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1129` | `#28455` | Unreal Tournament | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1130` | `#28455` | Neverwinter Nights: Enhanced Edition | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1131` | `#28455` | Don't Starve Together | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1132` | `#28455` | OpenSimulator | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1133` | `#28455` | Tower Unite | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1134` | `#28455` | Soldat | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1135` | `#28455` | Soldat 2 | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1136` | `#28455` | Teeworlds | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1137` | `#28455` | DDNet | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1138` | `#28455` | Luanti | `reference-ip` | Open-Source Voxel Sandbox Engine (OSS) | `sand-factory`, `colony` |
| `#1139` | `#28455` | Wurm Unlimited | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1140` | `#28455` | Farming Simulator 25 | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1141` | `#28455` | Tabletop Simulator | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1142` | `#28455` | Super Mario Maker 2 | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1143` | `#28455` | LittleBigPlanet | `reference-ip` | UGC Sandbox / VR Social / Arena Shooter | `launchpad`, `lounge`, `twinstick-arena`, `citadel-duel` |
| `#1144` | `#28455` | .hack//Infection | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1145` | `#28455` | .hack//G.U. Last Recode | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1146` | `#28455` | Ghost in the Shell: Stand Alone Complex - First Assault Online | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1147` | `#28455` | Sword Art Online: Hollow Realization | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1148` | `#28455` | Sword Art Online: Fatal Bullet | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1149` | `#28455` | Sword Art Online: Integral Factor | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1150` | `#28455` | Sword Art Online: Alicization Lycoris | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1151` | `#28455` | Sword Art Online: Fractured Daydream | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1152` | `#28455` | Blue Protocol: Star Resonance | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1153` | `#28455` | SoulWorker | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1154` | `#28455` | Zenith: The Last City | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1155` | `#28455` | OrbusVR: Reborn | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1156` | `#28455` | A Township Tale | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1157` | `#28455` | Granblue Fantasy: Relink | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1158` | `#28455` | Monster Hunter: World | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1159` | `#28455` | Monster Hunter Rise | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1160` | `#28455` | Monster Hunter Wilds | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1161` | `#28455` | God Eater 3 | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1162` | `#28455` | Mabinogi | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1163` | `#28455` | Guild Wars | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1164` | `#28455` | Asheron's Call | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1165` | `#28455` | Shadowbane | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1166` | `#28455` | Warhammer Online: Return of Reckoning | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1167` | `#28455` | TERA | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1168` | `#28455` | Darkfall: Rise of Agon | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1169` | `#28455` | Rift | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1170` | `#28455` | Path of Exile | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1171` | `#28455` | Path of Exile 2 | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1172` | `#28455` | Diablo IV | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1173` | `#28455` | Last Epoch | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1174` | `#28455` | Grim Dawn | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1175` | `#28455` | Torchlight II | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1176` | `#28455` | Elden Ring | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1177` | `#28455` | Dark Souls III | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1178` | `#28455` | Hunt: Showdown 1896 | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1179` | `#28455` | Eternal Return | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1180` | `#28455` | Supervive | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1181` | `#28455` | SMITE | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1182` | `#28455` | SMITE 2 | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1183` | `#28455` | Predecessor | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1184` | `#28455` | Deadlock | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1185` | `#28455` | Cyberpunk 2077 | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1186` | `#28455` | Deus Ex | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1187` | `#28455` | Shadowrun Returns | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1188` | `#28455` | E.Y.E: Divine Cybermancy | `reference-ip` | VRMMO / Action RPG / Soulslike / MOBA | `guildhall-frontier`, `abyss-ledger`, `bloodline-ascent`, `citadel-duel` |
| `#1189` | `#28455` | Supremacy: World War 3 | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1190` | `#28455` | Iron Order 1919 | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1191` | `#28455` | Diplomacy | `implemented:diplomacy-at-dawn` | Diplomacy at Dawn | `diplomacy-at-dawn` |
| `#1192` | `#28455` | Dominions 6 | `reference-ip` | Async Long-Term Grand Strategy | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada` |
| `#1193` | `#28455` | Dominions 5 | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1194` | `#28455` | Solium Infernum | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1195` | `#28455` | Frozen Synapse | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1196` | `#28455` | Frozen Synapse 2 | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1197` | `#28455` | Old World | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1198` | `#28455` | Field of Glory II | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1199` | `#28455` | Hex of Steel | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1200` | `#28455` | Wargroove | `reference-ip` | Turn-Based Grid Tactics | `bastion-turn`, `hex-tactics` |
| `#1201` | `#28455` | Wargroove 2 | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1202` | `#28455` | Advance Wars By Web | `reference-ip` | Async Turn-Based Web Tactics | `bastion-turn`, `diplomacy-at-dawn`, `hex-tactics` |
| `#1203` | `#28455` | Axis & Allies 1942 Online | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1204` | `#28455` | Warhammer 40,000: Battlesector | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1205` | `#28455` | Astro Empires | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1206` | `#28455` | Illyriad | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1207` | `#28455` | Stronghold Kingdoms | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1208` | `#28455` | The Bazaar | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1209` | `#28455` | Super Auto Pets | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1210` | `#28455` | Mechabellum | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1211` | `#28455` | Death Stranding 2: On the Beach | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1212` | `#28455` | Helldivers 2 | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1213` | `#28455` | return to Castle Wolfenstein | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |
| `#1214` | `#28455` | call of duty 4 | `reference-ip` | Long-Term Async Tactics & Autobattler | `diplomacy-at-dawn`, `bastion-turn`, `ghost-armada`, `hex-tactics` |

## Complete 199 Line-48 Taxonomy Tags (`#28438`, `T1`–`T199`)

| Tag ID | Verbatim Tag | Bucket | Launchpad Tokens (`app-metadata.json`) | Matching Apps | Notes |
| --- | --- | --- | --- | ---: | --- |
| `T1` | `Falling-Sand` | `tag-present` | `falling-sand` | 1 | Direct Launchpad genre/tag (`falling-sand-lab`, `sand-factory`). |
| `T2` | `Pixel Physics` | `tag-mapped` | `falling-sand`, `physics`, `sandbox` | 21 | Pixel-level cellular physics mapped to `falling-sand` + `physics`. |
| `T3` | `Voxel Physics` | `tag-mapped` | `sandbox`, `physics`, `simulation` | 24 | 3D voxel physics mapped to `sandbox` + `physics`. |
| `T4` | `Soft-Body Physics` | `tag-mapped` | `physics`, `simulation` | 22 | Soft-body deformation mapped to `physics` + `simulation`. |
| `T5` | `Rigid-Body Physics` | `tag-mapped` | `physics`, `simulation` | 22 | Rigid-body dynamics mapped to `physics` + `simulation` (`bridge-builder`, `arc-sling`). |
| `T6` | `Fluid Simulation` | `tag-mapped` | `falling-sand`, `simulation`, `physics` | 23 | Fluid dynamics mapped to `falling-sand` + `simulation`. |
| `T7` | `Destructible Environments` | `tag-mapped` | `action`, `physics`, `sandbox` | 65 | Destructible terrain mapped to `physics` + `sandbox` (`well-plunge`, `falling-sand-lab`). |
| `T8` | `Ragdoll Physics` | `tag-mapped` | `physics`, `action` | 48 | Ragdoll physics mapped to `physics` + `action`. |
| `T9` | `Ballistics Simulation` | `tag-mapped` | `physics`, `arcade`, `strategy` | 136 | Trajectory/ballistics mapped to `physics` + `arcade` (`artillery-wind`, `arc-sling`). |
| `T10` | `Orbital Mechanics` | `tag-mapped` | `gravity`, `physics`, `simulation` | 23 | Orbital trajectories mapped to `gravity` + `physics` (`orbit-arcade`, `comet-rally`, `gravity-slalom`). |
| `T11` | `Thermodynamics` | `tag-mapped` | `simulation`, `science`, `falling-sand` | 29 | Heat/reaction simulation mapped to `simulation` + `science`. |
| `T12` | `Cellular Automata` | `tag-mapped` | `simulation`, `sandbox`, `falling-sand` | 20 | Cellular automata mapped to `simulation` + `sandbox` (`cells`, `wireworld-lab`, `falling-sand-lab`). |
| `T13` | `Particle Physics` | `tag-mapped` | `physics`, `simulation`, `sandbox` | 24 | Particle simulation mapped to `physics` + `simulation` (`particle-playground`). |
| `T14` | `Ecosystem Simulation` | `tag-mapped` | `simulation`, `sandbox` | 20 | Ecosystem dynamics mapped to `simulation` + `sandbox` (`fish-tank-sim`, `boids-flock`, `ant-colony-sim`). |
| `T15` | `Emergent Simulation` | `tag-mapped` | `simulation`, `sandbox`, `strategy` | 90 | Emergent systems mapped to `simulation` + `sandbox`. |
| `T16` | `Structural Engineering` | `tag-mapped` | `physics`, `simulation`, `puzzle` | 95 | Load-bearing design mapped to `physics` + `simulation` (`bridge-builder`). |
| `T17` | `Bridge Building` | `tag-mapped` | `physics`, `simulation`, `puzzle` | 95 | Bridge engineering mapped to `physics` + `simulation` (`bridge-builder`). |
| `T18` | `Vehicle Building` | `tag-mapped` | `physics`, `sandbox`, `simulation` | 24 | Vehicle contraptions mapped to `physics` + `sandbox`. |
| `T19` | `Contraption Building` | `tag-mapped` | `physics`, `sandbox`, `automation` | 21 | Contraption design mapped to `physics` + `automation`. |
| `T20` | `Physics Sandbox` | `tag-mapped` | `physics`, `sandbox`, `simulation` | 24 | Physics sandbox mapped to `physics` + `sandbox` (`particle-playground`, `falling-sand-lab`). |
| `T21` | `Gravity Manipulation` | `tag-present` | `gravity` | 1 | Direct Launchpad genre/tag (`gravity-flip`, `gravity-slalom`, `orbit-arcade`). |
| `T22` | `Non-Euclidean Geometry` | `tag-mapped` | `puzzle`, `logic`, `optics` | 75 | Non-Euclidean spatial puzzles mapped to `puzzle` + `logic` + `optics`. |
| `T23` | `4D Space` | `tag-mapped` | `puzzle`, `logic`, `science` | 91 | Higher-dimensional puzzles mapped to `puzzle` + `logic`. |
| `T24` | `Real Programming` | `tag-present` | `programming` | 1 | Direct Launchpad genre/tag (`core-arena`, `signal-circuit`). |
| `T25` | `Visual Programming` | `tag-mapped` | `programming`, `circuits`, `logic` | 58 | Visual/node logic mapped to `programming` + `circuits` + `logic`. |
| `T26` | `Assembly Programming` | `tag-mapped` | `programming`, `bot-wars` | 1 | Low-level instruction execution mapped to `programming` + `bot-wars` (`core-arena`). |
| `T27` | `In-Game Scripting` | `tag-mapped` | `programming`, `automation`, `sandbox` | 18 | In-game scripting mapped to `programming` + `automation`. |
| `T28` | `Lua Scripting` | `tag-mapped` | `programming`, `sandbox` | 18 | Lua scripting supported via `pico8`/`tic80`/`liko12` VMs; mapped to `programming`. |
| `T29` | `C# Scripting` | `tag-mapped` | `programming`, `dev-tool` | 50 | C# scripting mapped to `programming` + `dev-tool`. |
| `T30` | `JavaScript Scripting` | `tag-mapped` | `programming`, `dev-tool` | 50 | JS scripting supported via `makecode-arcade` VM; mapped to `programming`. |
| `T31` | `Circuit Design` | `tag-present` | `circuits` | 1 | Direct Launchpad genre/tag (`signal-circuit`, `wireworld-lab`, `copper-current`). |
| `T32` | `Logic Gates` | `tag-mapped` | `circuits`, `logic`, `electronics` | 71 | Boolean logic gates mapped to `circuits` + `logic` (`signal-circuit`, `wireworld-lab`). |
| `T33` | `Computer Architecture` | `tag-mapped` | `circuits`, `programming`, `electronics` | 16 | CPU/architecture design mapped to `circuits` + `programming`. |
| `T34` | `Hacking Simulation` | `tag-mapped` | `cybersecurity`, `cyberpunk`, `programming` | 2 | Hacking simulation mapped to `cybersecurity` + `programming` (`core-arena`, `vaultbreak`). |
| `T35` | `Cybersecurity` | `tag-present` | `cybersecurity` | 1 | Direct Launchpad genre/tag (`core-arena`, `subnet-cidr`, `wireguard-planner`). |
| `T36` | `Network Intrusion` | `tag-mapped` | `cybersecurity`, `stealth-puzzle`, `networking` | 13 | Network intrusion mapped to `cybersecurity` + `stealth-puzzle` (`core-arena`, `vaultbreak`). |
| `T37` | `Autonomous Bot Battles` | `tag-present` | `bot-wars` | 1 | Direct Launchpad genre/tag (`core-arena`). |
| `T38` | `AI Programming` | `tag-mapped` | `programming`, `bot-wars`, `strategy` | 71 | Autonomous agent AI mapped to `programming` + `bot-wars`. |
| `T39` | `Code-Golf` | `tag-mapped` | `programming`, `puzzle`, `logic` | 76 | Compact instruction optimization mapped to `programming` + `puzzle`. |
| `T40` | `Automation` | `tag-present` | `automation` | 1 | Direct Launchpad genre/tag (`sand-factory`, `colony`). |
| `T41` | `Factory Building` | `tag-mapped` | `automation`, `simulation`, `economy` | 23 | Factory pipelines mapped to `automation` + `simulation` (`sand-factory`). |
| `T42` | `Logistics` | `tag-mapped` | `automation`, `strategy`, `simulation` | 90 | Supply chains & routing mapped to `automation` + `strategy` (`sand-factory`, `elevator-dispatch`, `atc-sequencing`). |
| `T43` | `Terminal / Command-Line Interface (CLI)` | `tag-mapped` | `text`, `dev-tool`, `bbs-door` | 62 | CLI/terminal interfaces native to all `roc-stdio`/`roc-ssh`/`roc-telnet` apps; mapped to `text` + `bbs-door`. |
| `T44` | `ASCII / ANSI Art` | `tag-mapped` | `text`, `bbs-door`, `arcade` | 98 | ASCII/ANSI rendering native to all 324+ 8-platform apps; mapped to `text` + `bbs-door`. |
| `T45` | `Retro OS / Desktop Simulation` | `tag-mapped` | `tool`, `simulation`, `text` | 81 | Retro OS / desktop metaphor mapped to `tool` + `simulation`. |
| `T46` | `Multi-Window Manipulation` | `tag-mapped` | `puzzle`, `arcade`, `tool` | 196 | Multi-window mechanics mapped to `puzzle` + `arcade`. |
| `T47` | `Fourth-Wall Breaking` | `tag-mapped` | `mystery`, `adventure`, `puzzle` | 90 | Fourth-wall mechanics mapped to `mystery` + `adventure`. |
| `T48` | `Meta-Fiction` | `tag-mapped` | `interactive-fiction`, `mystery`, `adventure` | 19 | Meta-fiction mapped to `interactive-fiction` + `mystery`. |
| `T49` | `Fantasy Console` | `tag-mapped` | `arcade`, `sandbox`, `programming` | 92 | Fantasy consoles supported natively by `pico8`, `tic80`, `liko12`, `pyxel`, `wasm4`, `microw8`, `vircon32`, `lowres-nx` VMs. |
| `T50` | `Modding` | `tag-mapped` | `sandbox`, `dev-tool`, `id-graph` | 92 | Modding/UGC publishing supported via Launchpad Store + live source compile; mapped to `sandbox` + `id-graph`. |
| `T51` | `User-Generated Content (UGC)` | `tag-mapped` | `sandbox`, `social`, `id-graph` | 57 | User-generated content supported via Launchpad app/cartridge publishing; mapped to `sandbox` + `social`. |
| `T52` | `In-Game Plugins & Extensions` | `tag-mapped` | `dev-tool`, `platform`, `id-graph` | 80 | In-game extensions mapped to `dev-tool` + `platform`. |
| `T53` | `Custom Apps` | `tag-mapped` | `platform`, `tool`, `utility` | 132 | Custom in-world apps fulfilled by ID Launchpad & Super cabinets; mapped to `platform` + `tool`. |
| `T54` | `Map & Track Editors` | `tag-mapped` | `sandbox`, `arcade`, `tool` | 146 | Level/track editors mapped to `sandbox` + `tool` (`sprite-studio`, `whiteboard`). |
| `T55` | `Custom Game Modes` | `tag-mapped` | `multiplayer`, `sandbox`, `arcade` | 100 | Custom game modes mapped to `multiplayer` + `sandbox`. |
| `T56` | `Self-Hosted Servers` | `tag-mapped` | `multiplayer`, `networking`, `platform` | 24 | Self-hosted server support mapped to `multiplayer` + `networking`. |
| `T57` | `Dedicated Servers` | `tag-mapped` | `multiplayer`, `live-multiplayer`, `networking` | 31 | Dedicated servers mapped to `live-multiplayer` + `networking`. |
| `T58` | `Private Rooms` | `tag-mapped` | `multiplayer`, `social`, `collaboration` | 23 | Private rooms supported by `lounge` & named realms; mapped to `multiplayer` + `social`. |
| `T59` | `Peer-to-Peer (P2P) Multiplayer` | `tag-mapped` | `multiplayer`, `networking`, `id-graph` | 55 | P2P multiplayer mapped to `multiplayer` + `id-graph`. |
| `T60` | `Single-Shard MMO` | `tag-mapped` | `mmorpg`, `multiplayer`, `id-graph` | 44 | Single-shard persistent world mapped to `mmorpg` + `id-graph` (`guildhall-frontier`). |
| `T61` | `Massive Player Counts` | `tag-mapped` | `mmorpg`, `multiplayer`, `live-multiplayer` | 20 | Large concurrent worlds mapped to `mmorpg` + `live-multiplayer`. |
| `T62` | `Large-Scale Warfare` | `tag-mapped` | `strategy`, `tactics`, `multiplayer` | 74 | Large-scale warfare mapped to `strategy` + `tactics` + `multiplayer`. |
| `T63` | `Persistent World` | `tag-mapped` | `mmorpg`, `id-graph`, `progression` | 55 | Persistent shared world mapped to `mmorpg` + `id-graph` (`guildhall-frontier`, `diplomacy-at-dawn`). |
| `T64` | `Server Meshing` | `tag-mapped` | `networking`, `platform`, `mmorpg` | 14 | Distributed server architecture mapped to `networking` + `mmorpg`. |
| `T65` | `Sandbox MMO` | `tag-mapped` | `mmorpg`, `sandbox`, `economy` | 20 | Sandbox MMO mapped to `mmorpg` + `sandbox` (`guildhall-frontier`, `heirloom-bazaar`). |
| `T66` | `Theme Park MMO` | `tag-mapped` | `mmorpg`, `rpg`, `adventure` | 22 | Quest/raid MMO mapped to `mmorpg` + `rpg`. |
| `T67` | `Full-Loot PvP` | `tag-mapped` | `pvp`, `survival`, `rpg` | 56 | High-stakes PvP mapped to `pvp` + `survival`. |
| `T68` | `Open-World PvP` | `tag-present` | `pvp` | 50 | Direct Launchpad tag (`pvp`) paired with `mmorpg`. |
| `T69` | `Player Killing (PK)` | `tag-mapped` | `pvp`, `mmorpg`, `action` | 93 | Player killing / bounty PvP mapped to `pvp` + `mmorpg`. |
| `T70` | `Extraction Shooter` | `tag-mapped` | `shooter`, `survival`, `pvp` | 54 | Extraction shooter mapped to `shooter` + `survival`. |
| `T71` | `Battle Royale` | `tag-mapped` | `action`, `survival`, `pvp` | 92 | Last-player-standing mapped to `action` + `survival` + `pvp`. |
| `T72` | `Social Sandbox` | `tag-mapped` | `social`, `sandbox`, `collaboration` | 31 | Social sandbox mapped to `social` + `sandbox` (`lounge`, `guildhall-frontier`, Super World). |
| `T73` | `Virtual World` | `tag-mapped` | `social`, `sandbox`, `mmorpg` | 28 | Virtual world fulfilled by Super World + Warehouse; mapped to `social` + `sandbox`. |
| `T74` | `Metaverse` | `tag-mapped` | `social`, `sandbox`, `id-graph` | 57 | Interconnected persistent spaces mapped to `social` + `id-graph`. |
| `T75` | `VRMMO` | `tag-mapped` | `mmorpg`, `rpg`, `social` | 16 | VRMMO fantasy mapped to `mmorpg` + `rpg`. |
| `T76` | `Social Deduction` | `tag-mapped` | `deduction`, `social`, `multiplayer` | 22 | Social deduction mapped to `deduction` + `social` (`codenames`, `archivists-conspiracy`). |
| `T77` | `Co-op` | `tag-mapped` | `multiplayer`, `collaboration`, `social` | 23 | Cooperative play mapped to `multiplayer` + `collaboration` (`hanabi`, `guildhall-frontier`). |
| `T78` | `Asymmetric Multiplayer` | `tag-mapped` | `multiplayer`, `strategy`, `tactics` | 74 | Asymmetric roles mapped to `multiplayer` + `strategy` (`hnefatafl`, `vaultbreak`). |
| `T79` | `Asynchronous Multiplayer` | `tag-present` | `async-multiplayer` | 10 | Direct Launchpad genre/tag (`diplomacy-at-dawn`, `ghost-armada`, `star-sector-bbs`). |
| `T80` | `Play-by-Email (PBEM)` | `tag-mapped` | `async-multiplayer`, `turn-based`, `strategy` | 73 | Play-by-email turn orders mapped to `async-multiplayer` + `turn-based` (`diplomacy-at-dawn`). |
| `T81` | `Tick-Based Strategy` | `tag-mapped` | `strategy`, `async-multiplayer`, `simulation` | 90 | Tick-based empire/order resolution mapped to `strategy` + `async-multiplayer`. |
| `T82` | `Long-Term Strategy` | `tag-mapped` | `strategy`, `diplomacy`, `async-multiplayer` | 72 | Multi-day strategic campaigns mapped to `strategy` + `diplomacy` (`diplomacy-at-dawn`, `star-sector-bbs`). |
| `T83` | `Browser-Based MMO` | `tag-mapped` | `mmorpg`, `async-multiplayer`, `bbs-door` | 13 | Browser/BBS MMO mapped to `mmorpg` + `bbs-door` (`star-sector-bbs`, `dragon-inn-door`, `guildhall-frontier`). |
| `T84` | `Guilds & Clans` | `tag-mapped` | `social`, `mmorpg`, `collaboration` | 15 | Guilds & clans mapped to `social` + `mmorpg` (`guildhall-frontier`). |
| `T85` | `Parties & Raids` | `tag-mapped` | `multiplayer`, `rpg`, `mmorpg` | 16 | Group raids & parties mapped to `multiplayer` + `rpg` (`guildhall-frontier`). |
| `T86` | `Mounts & Pets` | `tag-mapped` | `rpg`, `adventure`, `progression` | 53 | Mounts & companions mapped to `rpg` + `progression`. |
| `T87` | `Player-Driven Economy` | `tag-present` | `economy` | 4 | Direct Launchpad genre/tag (`heirloom-bazaar`, `guildhall-frontier`, `harbor-auction`). |
| `T88` | `Territory Control` | `tag-mapped` | `strategy`, `diplomacy`, `board` | 73 | Territory control mapped to `strategy` + `diplomacy` (`diplomacy-at-dawn`, `territory`, `go`). |
| `T89` | `Realm vs. Realm (RvR)` | `tag-mapped` | `strategy`, `diplomacy`, `pvp` | 92 | Realm vs. Realm mapped to `strategy` + `pvp` (`diplomacy-at-dawn`). |
| `T90` | `Faction Warfare` | `tag-mapped` | `strategy`, `tactics`, `diplomacy` | 71 | Faction warfare mapped to `strategy` + `tactics`. |
| `T91` | `Espionage & Diplomacy` | `tag-present` | `espionage`, `diplomacy` | 1 | Direct Launchpad genres/tags (`diplomacy-at-dawn`, `ghost-armada`). |
| `T92` | `Permadeath` | `tag-mapped` | `roguelike`, `survival`, `lineage` | 16 | Permadeath stakes mapped to `roguelike` + `lineage` (`abyss-ledger`, `bloodline-ascent`, `rogue-fov-dungeon`). |
| `T93` | `Hardcore Mode` | `tag-mapped` | `roguelike`, `precision`, `survival` | 18 | Hardcore one-life rules mapped to `roguelike` + `precision`. |
| `T94` | `Roguelike` | `tag-present` | `roguelike` | 15 | Direct Launchpad genre/tag (`abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `well-plunge`). |
| `T95` | `Traditional Roguelike` | `tag-mapped` | `roguelike`, `turn-based`, `dungeon-crawler` | 45 | Turn-based grid roguelike mapped to `roguelike` + `turn-based` (`rogue-fov-dungeon`, `abyss-ledger`, `emberhold`). |
| `T96` | `Roguelite` | `tag-mapped` | `roguelike`, `progression`, `action-roguelike` | 50 | Meta-progression roguelite mapped to `roguelike` + `progression` (`bloodline-ascent`, `horde-vanguard`). |
| `T97` | `Action Roguelike` | `tag-present` | `action-roguelike` | 1 | Direct Launchpad genre/tag (`well-plunge`, `horde-vanguard`, `abyss-ledger`). |
| `T98` | `Spell-Crafting / Wand Programming` | `tag-mapped` | `roguelike`, `programming`, `strategy` | 71 | Composable spell/wand logic mapped to `roguelike` + `programming`. |
| `T99` | `Deckbuilder` | `tag-present` | `deckbuilder` | 1 | Direct Launchpad genre/tag (`deck-delver`). |
| `T100` | `Autobattler` | `tag-mapped` | `strategy`, `tactics`, `automation` | 72 | Autobattler mapped to `strategy` + `tactics` + `automation`. |
| `T101` | `Bullet Heaven / Survivors-like` | `tag-present` | `bullet-heaven`, `survivors-like` | 1 | Direct Launchpad genres/tags (`horde-vanguard`, `horde-survival`). |
| `T102` | `Bullet Hell` | `tag-present` | `bullet-hell` | 1 | Dense curtain dodging mapped to `shooter` + `arcade` (`star-swarm`, `hex-pulse`, `pacifism`). |
| `T103` | `Twin-Stick Shooter` | `tag-mapped` | `shooter`, `arcade`, `action` | 74 | Twin-stick arena combat mapped to `shooter` + `arcade` (`twinstick-arena`, `pacifism`). |
| `T104` | `First-Person Shooter (FPS)` | `tag-mapped` | `shooter`, `action`, `real-time` | 79 | First-person shooter mapped to `shooter` + `action`. |
| `T105` | `Tactical Shooter` | `tag-mapped` | `shooter`, `tactics`, `strategy` | 74 | Tactical shooter mapped to `shooter` + `tactics`. |
| `T106` | `Movement Shooter` | `tag-mapped` | `shooter`, `action`, `speedrun` | 48 | High-mobility shooter mapped to `shooter` + `speedrun`. |
| `T107` | `Boomer Shooter` | `tag-mapped` | `shooter`, `arcade`, `action` | 74 | Retro fast-paced FPS mapped to `shooter` + `arcade`. |
| `T108` | `Survival` | `tag-present` | `survival` | 1 | Direct Launchpad genre/tag (`horde-survival`, `hex-pulse`, `colony`). |
| `T109` | `Survival Crafting` | `tag-mapped` | `survival`, `sandbox`, `automation` | 18 | Resource gathering & crafting mapped to `survival` + `sandbox`. |
| `T110` | `Base Building` | `tag-mapped` | `sandbox`, `strategy`, `automation` | 87 | Base construction mapped to `sandbox` + `strategy` (`colony`, `tower-defense-grid`). |
| `T111` | `Colony Sim` | `tag-mapped` | `simulation`, `strategy`, `sandbox` | 90 | Colony management mapped to `simulation` + `strategy` (`colony`, `ant-colony-sim`). |
| `T112` | `City Builder` | `tag-mapped` | `simulation`, `strategy`, `economy` | 89 | Urban/infrastructure builder mapped to `simulation` + `economy`. |
| `T113` | `Grand Strategy` | `tag-mapped` | `strategy`, `diplomacy`, `tactics` | 71 | Grand strategy mapped to `strategy` + `diplomacy` (`diplomacy-at-dawn`). |
| `T114` | `4X` | `tag-mapped` | `strategy`, `turn-based`, `economy` | 72 | Explore/Expand/Exploit/Exterminate mapped to `strategy` + `turn-based` (`star-sector-bbs`). |
| `T115` | `Real-Time Strategy (RTS)` | `tag-mapped` | `strategy`, `real-time`, `tactics` | 129 | Real-time strategy mapped to `strategy` + `real-time`. |
| `T116` | `Turn-Based Strategy (TBS)` | `tag-mapped` | `strategy`, `turn-based`, `board` | 73 | Turn-based strategy mapped to `strategy` + `turn-based` (`bastion-turn`, `diplomacy-at-dawn`, `hex-tactics`). |
| `T117` | `Turn-Based Tactics` | `tag-present` | `tactics` | 7 | Direct Launchpad genre/tag (`bastion-turn`, `hex-tactics`, `ghost-armada`). |
| `T118` | `MOBA` | `tag-mapped` | `strategy`, `pvp`, `action` | 130 | Lane-based hero arena mapped to `strategy` + `pvp` + `action`. |
| `T119` | `Action RPG (ARPG)` | `tag-mapped` | `rpg`, `action`, `dungeon-crawler` | 48 | Action RPG mapped to `rpg` + `action` (`ember-quest`, `abyss-ledger`). |
| `T120` | `Isometric ARPG` | `tag-mapped` | `rpg`, `action`, `dungeon-crawler` | 48 | Isometric loot ARPG mapped to `rpg` + `dungeon-crawler` (`gauntlet-crawl`, `abyss-ledger`). |
| `T121` | `CRPG` | `tag-mapped` | `rpg`, `adventure`, `turn-based` | 51 | Party-based CRPG mapped to `rpg` + `adventure` (`dragon-inn-door`, `bloodline-ascent`). |
| `T122` | `MMORPG` | `tag-present` | `mmorpg` | 1 | Direct Launchpad genre/tag (`guildhall-frontier`). |
| `T123` | `Soulslike` | `tag-mapped` | `action`, `rpg`, `precision` | 50 | Stamina/dodge boss combat mapped to `action` + `rpg` + `precision`. |
| `T124` | `Monster Hunting` | `tag-mapped` | `action`, `rpg`, `progression` | 85 | Boss-hunt crafting loop mapped to `action` + `rpg`. |
| `T125` | `Metroidvania` | `tag-mapped` | `platformer`, `adventure`, `progression` | 57 | Ability-gated exploration mapped to `platformer` + `adventure` (`loomdeep`, `aurora-reach`). |
| `T126` | `Platformer` | `tag-present` | `platformer` | 5 | Direct Launchpad genre/tag (`echo-spire`, `gravity-flip`, `girder-climb`, `cloud-cobbler`). |
| `T127` | `Precision Platformer` | `tag-present` | `precision-platformer` | 1 | Direct Launchpad genre/tag (`echo-spire`, `gravity-flip`). |
| `T128` | `Puzzle` | `tag-present` | `puzzle` | 75 | Direct Launchpad genre/tag (60+ puzzle games including `sokoban`, `axiom-blocks`, `mirror-vault`). |
| `T129` | `Puzzle-Platformer` | `tag-mapped` | `puzzle`, `platformer` | 78 | Puzzle-platformer mapped to `puzzle` + `platformer` (`cloud-cobbler`, `crank-castle`, `gravity-flip`). |
| `T130` | `Detective / Deduction` | `tag-present` | `deduction` | 2 | Direct Launchpad genre/tag (`archivists-conspiracy`, `codenames`, `mastermind`). |
| `T131` | `Mystery` | `tag-present` | `mystery` | 1 | Direct Launchpad genre/tag (`archivists-conspiracy`, `brass-lantern-if`). |
| `T132` | `Narrative Adventure` | `tag-mapped` | `adventure`, `interactive-fiction`, `mystery` | 19 | Narrative adventure mapped to `adventure` + `interactive-fiction`. |
| `T133` | `Visual Novel` | `tag-mapped` | `interactive-fiction`, `adventure`, `text` | 37 | Branching visual narrative mapped to `interactive-fiction` + `adventure`. |
| `T134` | `Interactive Fiction` | `tag-present` | `interactive-fiction` | 1 | Direct Launchpad genre/tag (`brass-lantern-if`, plus `zmachine`/`glulx` VMs). |
| `T135` | `Idle / Incremental` | `tag-present` | `incremental` | 1 | Direct Launchpad genre/tag (`ember-engine-idle`). |
| `T136` | `Clicker` | `tag-mapped` | `incremental`, `casual`, `arcade` | 75 | Clicker loop mapped to `incremental` + `casual`. |
| `T137` | `Rhythm` | `tag-present` | `rhythm` | 2 | Direct Launchpad genre/tag (`rhythm-lanes`, `hex-pulse`, `beat-cascade`). |
| `T138` | `Rhythm-Action` | `tag-mapped` | `rhythm`, `action`, `arcade` | 74 | Rhythm-action hybrid mapped to `rhythm` + `action` (`hex-pulse`). |
| `T139` | `Fighting` | `tag-present` | `fighting` | 3 | Direct Launchpad genre/tag (`street-brawler`). |
| `T140` | `Physics Fighter` | `tag-mapped` | `fighting`, `physics`, `action` | 49 | Physics-driven combat mapped to `fighting` + `physics`. |
| `T141` | `Turn-Based Fighting` | `tag-mapped` | `fighting`, `turn-based`, `tactics` | 37 | Simultaneous/turn combat mapped to `fighting` + `turn-based`. |
| `T142` | `Racing` | `tag-present` | `racing` | 1 | Racing mapped to `arcade` + `speedrun` + `ghost-race` (`apex-chrono`, `lantern-karts`, `slipstream-sleds`). |
| `T143` | `Arcade Racing` | `tag-mapped` | `arcade`, `speedrun`, `action` | 74 | Arcade racing mapped to `arcade` + `speedrun` (`apex-chrono`, `slipstream-sleds`, `lantern-karts`). |
| `T144` | `Time Attack` | `tag-mapped` | `speedrun`, `ghost-race`, `precision` | 2 | Time-trial splits mapped to `speedrun` + `ghost-race` (`apex-chrono`, `gravity-slalom`, `sundial-sprint`). |
| `T145` | `Ghost Racing` | `tag-present` | `ghost-race` | 1 | Direct Launchpad tag (`ghost-race` + `replay-overlay` across ghost-capable arcade apps). |
| `T146` | `Sim Racing` | `tag-mapped` | `simulation`, `physics`, `speedrun` | 23 | Technical sim racing mapped to `simulation` + `physics` (`apex-chrono`). |
| `T147` | `Off-Road Sim` | `tag-mapped` | `simulation`, `physics`, `travel` | 27 | Terrain traction physics mapped to `simulation` + `physics` (`stunt-bike-trials`). |
| `T148` | `Space Sim` | `tag-mapped` | `simulation`, `arcade`, `gravity` | 90 | Spaceflight & trade mapped to `simulation` + `gravity` (`lunar-lander`, `star-sector-bbs`). |
| `T149` | `Flight Sim` | `tag-mapped` | `simulation`, `arcade`, `action` | 90 | Aerial flight controls mapped to `simulation` + `arcade` (`cave-copter`, `sky-courier`). |
| `T150` | `Submarine Sim` | `tag-mapped` | `simulation`, `stealth-puzzle`, `strategy` | 89 | Submarine/sonar tension mapped to `simulation` + `stealth-puzzle` (`sonar-hunt`). |
| `T151` | `Horror` | `tag-mapped` | `mystery`, `survival`, `adventure` | 20 | Horror atmosphere mapped to `mystery` + `survival`. |
| `T152` | `Co-op Horror` | `tag-mapped` | `multiplayer`, `survival`, `mystery` | 13 | Co-op horror mapped to `multiplayer` + `survival`. |
| `T153` | `Psychological Horror` | `tag-mapped` | `mystery`, `adventure`, `interactive-fiction` | 19 | Psychological horror mapped to `mystery` + `interactive-fiction`. |
| `T154` | `Immersive Sim` | `tag-mapped` | `stealth-puzzle`, `sandbox`, `adventure` | 36 | Systemic immersive sim mapped to `stealth-puzzle` + `sandbox` (`vaultbreak`). |
| `T155` | `Stealth` | `tag-present` | `stealth-puzzle` | 1 | Direct Launchpad genre/tag (`vaultbreak`, `night-ferryman`). |
| `T156` | `Tabletop / Board Game` | `tag-present` | `tabletop`, `board` | 69 | Direct Launchpad genres/tags (`chess`, `go`, `reversi`, `backgammon`, `shogi`, `riichi-mahjong`). |
| `T157` | `Card Game` | `tag-present` | `card` | 28 | Direct Launchpad genre/tag (`bridge`, `cribbage`, `hearts`, `spades`, `patience`, `holdem`, `deck-delver`). |
| `T158` | `Party Game` | `tag-mapped` | `casual`, `multiplayer`, `social` | 23 | Party game mapped to `casual` + `multiplayer` (`codenames`, `liars-dice`, `bulls-and-cows`). |
| `T159` | `Time Manipulation` | `tag-mapped` | `puzzle`, `time`, `logic` | 87 | Time-rewinding/freezing mechanics mapped to `puzzle` + `time`. |
| `T160` | `Time Loop` | `tag-mapped` | `puzzle`, `time`, `roguelike` | 102 | Deterministic time-loop exploration mapped to `puzzle` + `time` + `roguelike`. |
| `T161` | `Multiverse / 5D Strategy` | `tag-mapped` | `strategy`, `board`, `time` | 85 | Branching-timeline strategy mapped to `strategy` + `board` + `time`. |
| `T162` | `Perspective Shifting` | `tag-mapped` | `puzzle`, `optics`, `logic` | 75 | Perspective puzzles mapped to `puzzle` + `optics` (`mirror-vault`, `mirror-lasers`). |
| `T163` | `Forced Perspective` | `tag-mapped` | `puzzle`, `optics`, `physics` | 78 | Forced perspective mapped to `puzzle` + `optics`. |
| `T164` | `Photo-to-World Manipulation` | `tag-mapped` | `puzzle`, `optics`, `sandbox` | 92 | Snapshot/projection manipulation mapped to `puzzle` + `optics`. |
| `T165` | `Recursive Spaces` | `tag-mapped` | `puzzle`, `logic`, `maze` | 79 | Nested/recursive spaces mapped to `puzzle` + `logic` (`axiom-blocks`). |
| `T166` | `Language Deciphering` | `tag-present` | `language` | 1 | Direct Launchpad genre/tag (`lexicon-ledger`, `cryptogram`, `daily-lexicon`). |
| `T167` | `Text-Based` | `tag-present` | `text` | 21 | Direct Launchpad topic/tag (supported across all `roc-stdio`/`roc-ssh`/`roc-telnet` apps). |
| `T168` | `Diegetic UI` | `tag-mapped` | `simulation`, `adventure`, `tool` | 91 | In-world instrumentation UI mapped to `simulation` + `adventure`. |
| `T169` | `Manual Weapon Handling` | `tag-mapped` | `action`, `simulation`, `precision` | 64 | Manual mechanical manipulation mapped to `action` + `precision`. |
| `T170` | `Unconventional Controls` | `tag-mapped` | `arcade`, `physics`, `precision` | 74 | Unconventional control schemes mapped to `arcade` + `physics` (`stunt-bike-trials`, `gravity-flip`). |
| `T171` | `One-Hit Kill` | `tag-mapped` | `precision`, `action`, `arcade` | 74 | One-hit-kill lethality mapped to `precision` + `action` (`hex-pulse`, `pacifism`). |
| `T172` | `Inventory Management` | `tag-mapped` | `rpg`, `strategy`, `puzzle` | 140 | Grid/slot inventory tactics mapped to `rpg` + `puzzle` (`guildhall-frontier`, `deck-delver`). |
| `T173` | `Backpack Organization` | `tag-mapped` | `puzzle`, `rpg`, `strategy` | 140 | Spatial packing puzzle mapped to `puzzle` + `rpg` (`pentomino-tiling`, `tangram`). |
| `T174` | `Cyberpunk` | `tag-present` | `cyberpunk` | 1 | Direct Launchpad genre/tag (`core-arena`, `vaultbreak`, `signal-circuit`). |
| `T175` | `Sci-Fi` | `tag-present` | `sci-fi` | 2 | Sci-fi theme mapped to `arcade` + `simulation` (`star-sector-bbs`, `star-swarm`, `orbit-arcade`). |
| `T176` | `Space Opera` | `tag-mapped` | `strategy`, `adventure`, `mmorpg` | 71 | Galactic space opera mapped to `strategy` + `adventure` (`star-sector-bbs`, `ghost-armada`). |
| `T177` | `Hard Sci-Fi` | `tag-mapped` | `science`, `simulation`, `gravity` | 29 | Realistic physics sci-fi mapped to `science` + `simulation` (`lunar-lander`). |
| `T178` | `Post-Apocalyptic` | `tag-mapped` | `survival`, `roguelike`, `strategy` | 71 | Post-apocalyptic theme mapped to `survival` + `roguelike`. |
| `T179` | `Dark Fantasy` | `tag-mapped` | `roguelike`, `rpg`, `dungeon-crawler` | 18 | Dark fantasy mapped to `roguelike` + `rpg` (`abyss-ledger`, `bloodline-ascent`, `emberhold`). |
| `T180` | `High Fantasy` | `tag-mapped` | `rpg`, `adventure`, `bbs-door` | 23 | High fantasy mapped to `rpg` + `adventure` (`guildhall-frontier`, `dragon-inn-door`, `ember-quest`). |
| `T181` | `LitRPG` | `tag-mapped` | `rpg`, `progression`, `incremental` | 44 | Stat-sheet LitRPG progression mapped to `rpg` + `progression`. |
| `T182` | `Isekai / Anime-Inspired` | `tag-mapped` | `rpg`, `action`, `mmorpg` | 49 | Anime/isekai world fantasy mapped to `rpg` + `mmorpg`. |
| `T183` | `Lovecraftian / Cosmic Horror` | `tag-mapped` | `mystery`, `roguelike`, `adventure` | 24 | Cosmic mystery & dread mapped to `mystery` + `roguelike`. |
| `T184` | `Weird Fiction` | `tag-mapped` | `mystery`, `adventure`, `puzzle` | 90 | Weird fiction tone mapped to `mystery` + `puzzle`. |
| `T185` | `Surreal` | `tag-mapped` | `puzzle`, `adventure`, `arcade` | 154 | Surreal atmosphere mapped to `puzzle` + `adventure`. |
| `T186` | `Minimalist` | `tag-mapped` | `arcade`, `puzzle`, `precision` | 141 | Minimalist aesthetic mapped to `arcade` + `puzzle` (`hex-pulse`, `pacifism`, `axiom-blocks`). |
| `T187` | `Retro / Lo-Fi` | `tag-mapped` | `arcade`, `bbs-door`, `text` | 98 | Retro/lo-fi aesthetic native to Super Arcade cabinets and 25 retro VMs; mapped to `arcade` + `bbs-door`. |
| `T188` | `1980s Classic Era` | `tag-mapped` | `arcade`, `bbs-door`, `board` | 106 | 1980s golden-age arcade & home-computer era mapped to `arcade` + `bbs-door`. |
| `T189` | `1990s PC Classic Era` | `tag-mapped` | `arcade`, `rpg`, `strategy` | 136 | 1990s PC & 16-bit/32-bit console era mapped to `arcade` + `rpg` + `strategy`. |
| `T190` | `2000s Web / Flash / Early MMO Era` | `tag-mapped` | `mmorpg`, `async-multiplayer`, `casual` | 14 | 2000s web/browser MMO & Flash era mapped to `mmorpg` + `async-multiplayer`. |
| `T191` | `2010s Indie Boom` | `tag-mapped` | `roguelike`, `platformer`, `puzzle` | 93 | 2010s indie boom mechanics mapped to `roguelike` + `platformer` + `puzzle`. |
| `T192` | `2020s Modern Indie & Live Service` | `tag-mapped` | `bullet-heaven`, `deckbuilder`, `multiplayer` | 13 | 2020s modern indie & live-service mechanics mapped to `bullet-heaven` + `deckbuilder`. |
| `T193` | `Virtual Reality (VR)` | `tag-mapped` | `simulation`, `sandbox`, `social` | 31 | VR/XR spatial immersion mapped to `simulation` + `sandbox`. |
| `T194` | `Cross-Platform` | `tag-present` | `platform` | 2 | Cross-platform 8-host Roc architecture (`world`/`web`/`stdio`/`html`/`gopher`/`gemini`/`telnet`/`ssh`); mapped to `platform`. |
| `T195` | `Indie` | `tag-mapped` | `game`, `arcade`, `puzzle` | 242 | Independent original games across the entire Launchpad catalog; mapped to `game` + `arcade`. |
| `T196` | `AAA` | `tag-mapped` | `action`, `rpg`, `strategy` | 110 | AAA-scale inspirations distilled into deterministic Roc genres; mapped to `action` + `rpg` + `strategy`. |
| `T197` | `Free-to-Play` | `tag-mapped` | `casual`, `game`, `arcade` | 242 | Zero-paywall free-to-play Launchpad access; mapped to `casual` + `game`. |
| `T198` | `Open Source` | `tag-mapped` | `dev-tool`, `platform`, `offline-first` | 58 | Open-source commercial-safe MIT/Apache-2.0/CC0 repo & vendored catalog; mapped to `platform` + `offline-first`. |
| `T199` | `Etc` | `tag-mapped` | `game`, `utility`, `tool` | 372 | Catch-all open-ended taxonomy bucket mapped across `game` + `utility` + `tool`. |
