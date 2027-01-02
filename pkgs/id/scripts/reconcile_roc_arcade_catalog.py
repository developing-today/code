#!/usr/bin/env python3
"""Zero-loss catalog reconciler for #28437 (1,413 entries) and #28451 (148 hardware targets).

Argument contract (#3352):
  Every argument is declared and parsed strictly before any file read/write or subprocess.
  Supported flags: --write | --check (mutually exclusive, one required), --json, --help.
  Unknown flags, stray positionals, or valueless/unexpected flag arguments exit with code 2.

Usage:
  reconcile_roc_arcade_catalog.py --write [--json]
  reconcile_roc_arcade_catalog.py --check [--json]
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from collections import Counter
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[3]
APPS_DIR = REPO_ROOT / "pkgs" / "id" / "apps"
SYSTEM_REGISTRY_PATH = REPO_ROOT / "pkgs" / "id-explorer" / "platforms" / "system-registry.mjs"
VENDORED_CARTRIDGES_PATH = REPO_ROOT / "pkgs" / "id-explorer" / "src" / "vendored-cartridges.json"
APP_METADATA_PATH = REPO_ROOT / "pkgs" / "id-explorer" / "src" / "app-metadata.json"

OUT_DIR = REPO_ROOT / "doc" / "roc-arcade-program"
OUT_CROSSWALK_JSON = OUT_DIR / "catalog-crosswalk.json"
OUT_CROSSWALK_MD = OUT_DIR / "catalog-crosswalk.md"
OUT_HARDWARE_TARGETS_MD = OUT_DIR / "platforms" / "HARDWARE_TARGETS.md"

EXPECTED_NUMBERED_COUNT = 1214
EXPECTED_TAG_COUNT = 199
EXPECTED_TOTAL_COUNT = 1413
EXPECTED_HARDWARE_TARGET_COUNT = 148
HARDWARE_START_ID = 646
HARDWARE_END_ID = 793

SET_ISSUES: dict[int, dict[str, Any]] = {28445: {'set_number': 1, 'title': '[ROC Arcade Catalog Set 1/10] Core Seeds, Falling-Sand, Cellular Automata, Roguelikes & Bullet-Heaven (125 entries)', 'start_id': 1, 'end_id': 125, 'count': 125}, 28446: {'set_number': 2, 'title': '[ROC Arcade Catalog Set 2/10] Physics Sandboxes, Contraptions, Automation, Factory, Colony Sims & Survival Craft (96 entries)', 'start_id': 126, 'end_id': 221, 'count': 96}, 28448: {'set_number': 3, 'title': '[ROC Arcade Catalog Set 3/10] MMOs, Virtual Worlds, Massive Warfare, Tactical Shooters, Battle Royale & Survival MP (176 entries)', 'start_id': 222, 'end_id': 397, 'count': 176}, 28449: {'set_number': 4, 'title': '[ROC Arcade Catalog Set 4/10] Async/Browser Grand Strategy & Golden-Age Classic Arcade Cabinets (145 entries)', 'start_id': 398, 'end_id': 542, 'count': 145}, 28450: {'set_number': 5, 'title': '[ROC Arcade Catalog Set 5/10] Modern Arcade Revival, Racing, Shmups, Rhythm, Fighting & Action Ports (103 entries)', 'start_id': 543, 'end_id': 645, 'count': 103}, 28451: {'set_number': 6, 'title': '[ROC Arcade Catalog Set 6/10] Handhelds, Retro Consoles, FPGA, Classic Home Systems & Micro-Consoles (148 entries)', 'start_id': 646, 'end_id': 793, 'count': 148}, 28452: {'set_number': 7, 'title': '[ROC Arcade Catalog Set 7/10] Programming Games, Bot Wars, Circuit/Logic Sims, Fantasy Consoles & Hacking Sims (83 entries)', 'start_id': 794, 'end_id': 876, 'count': 83}, 28453: {'set_number': 8, 'title': '[ROC Arcade Catalog Set 8/10] Traditional Roguelikes, ASCII/CLI, Idle/Text, Investigation & Multi-Window/Meta-Desktop (74 entries)', 'start_id': 877, 'end_id': 950, 'count': 74}, 28454: {'set_number': 9, 'title': '[ROC Arcade Catalog Set 9/10] Non-Euclidean, 4D/Recursive Puzzle, Deduction, Physics Co-op, Horror & Narrative Indies (125 entries)', 'start_id': 951, 'end_id': 1075, 'count': 125}, 28455: {'set_number': 10, 'title': '[ROC Arcade Catalog Set 10/10] UGC/Mod Platforms, VRMMO/Anime-Inspired Worlds, Competitive Arena & Long-Term Tactics (139 entries)', 'start_id': 1076, 'end_id': 1214, 'count': 139}}

SPEC_ISSUES: dict[int, dict[str, Any]] = {
    28437: {"role": "master-epic", "title": "[ROC Arcade Catalog] Master Epic: All 1,413 Unique Game/Platform/Tag Entries"},
    28438: {"role": "spec-1-of-3", "title": "[ROC Arcade Spec 1/3] Quality Bar, Replay Overlay, Launcher Benchmarks, Shared Libs & 199 Tags", "tag_count": 199},
    28443: {"role": "spec-2-of-3", "title": "[ROC Arcade Spec 2/3] Super World, Warehouse, Tube Transport, Mini-Games, Physics, Audio & Social UX"},
    28444: {"role": "spec-3-of-3", "title": "[ROC Arcade Spec 3/3] ID Graph, Iroh/DHT P2P, Scale/Latency, Signed Validators, Namespaces & Fleet Deploy"},
}

# Complete verbatim inventory extracted offline from #28445-#28455 (1,214 numbered entries).
# Format: (entry_id, issue_number, set_number, verbatim_name)
CANONICAL_ENTRIES: tuple[tuple[int, int, int, str], ...] = (
    (1, 28445, 1, 'roblox'),
    (2, 28445, 1, 'core wars'),
    (3, 28445, 1, 'Star citizen'),
    (4, 28445, 1, 'r2wars'),
    (5, 28445, 1, 'Eve online'),
    (6, 28445, 1, 'travian'),
    (7, 28445, 1, 'space ship fighting games'),
    (8, 28445, 1, 'screeps'),
    (9, 28445, 1, 'greyhack'),
    (10, 28445, 1, 'artifactsmmo'),
    (11, 28445, 1, 'noita'),
    (12, 28445, 1, 'watchdogs'),
    (13, 28445, 1, 'Minecraft'),
    (14, 28445, 1, 'hacknet'),
    (15, 28445, 1, 'heart.break'),
    (16, 28445, 1, 'hackmud'),
    (17, 28445, 1, 'quadrilateral cowboy'),
    (18, 28445, 1, 'gunpoint'),
    (19, 28445, 1, 'Signs of Danger'),
    (20, 28445, 1, 'SCRAPSODY'),
    (21, 28445, 1, 'Dive The Depths'),
    (22, 28445, 1, 'Spelunky 2'),
    (23, 28445, 1, 'The Powder Toy'),
    (24, 28445, 1, 'sand:box'),
    (25, 28445, 1, 'Sandspiel'),
    (26, 28445, 1, 'Risk of Rain'),
    (27, 28445, 1, 'Baba Is You'),
    (28, 28445, 1, 'Space Evolution'),
    (29, 28445, 1, 'Bot Wars'),
    (30, 28445, 1, 'Bot War'),
    (31, 28445, 1, 'Diablo'),
    (32, 28445, 1, 'osu!'),
    (33, 28445, 1, 'Evony'),
    (34, 28445, 1, 'Travian Legends'),
    (35, 28445, 1, 'Second Life'),
    (36, 28445, 1, 'IMVU'),
    (37, 28445, 1, 'There.com'),
    (38, 28445, 1, 'Pokémon'),
    (39, 28445, 1, 'BattleBit'),
    (40, 28445, 1, 'Starfield'),
    (41, 28445, 1, 'Sokoban'),
    (42, 28445, 1, 'Mega Man'),
    (43, 28445, 1, 'Dreams'),
    (44, 28445, 1, 'Sandy Jam: Sand Puzzle'),
    (45, 28445, 1, 'KenKen'),
    (46, 28445, 1, 'Poker Dice'),
    (47, 28445, 1, 'Go'),
    (48, 28445, 1, 'Reversi'),
    (49, 28445, 1, 'Mastermind'),
    (50, 28445, 1, 'Solitaire'),
    (51, 28445, 1, "No Man's Sky"),
    (52, 28445, 1, 'Geometry Wars'),
    (53, 28445, 1, 'Jotunnslayer: Hordes of Hel'),
    (54, 28445, 1, 'Fall Guys'),
    (55, 28445, 1, 'Diablo 2'),
    (56, 28445, 1, 'Risk of Rain 2'),
    (57, 28445, 1, 'Risk of Rain Returns'),
    (58, 28445, 1, 'Powder Game'),
    (59, 28445, 1, 'Cortex Command'),
    (60, 28445, 1, 'Rain World'),
    (61, 28445, 1, 'Magicraft'),
    (62, 28445, 1, 'Spell Disk'),
    (63, 28445, 1, 'Scholar of the Arcane Arts'),
    (64, 28445, 1, 'Cleanfall'),
    (65, 28445, 1, 'Casualties: Unknown'),
    (66, 28445, 1, 'Caves of Qud'),
    (67, 28445, 1, 'Dwarf Fortress'),
    (68, 28445, 1, 'Terraria'),
    (69, 28445, 1, 'Barony'),
    (70, 28445, 1, 'Nuclear Throne'),
    (71, 28445, 1, 'Enter the Gungeon'),
    (72, 28445, 1, 'Dead Cells'),
    (73, 28445, 1, 'Hades'),
    (74, 28445, 1, 'Hades II'),
    (75, 28445, 1, 'Slay the Spire'),
    (76, 28445, 1, 'Outer Wilds'),
    (77, 28445, 1, 'Tunic'),
    (78, 28445, 1, 'GREED'),
    (79, 28445, 1, 'Ratsukade'),
    (80, 28445, 1, 'Dungreed'),
    (81, 28445, 1, 'Magicite'),
    (82, 28445, 1, 'Rasterfall'),
    (83, 28445, 1, 'Sandboxels'),
    (84, 28445, 1, 'Sandpire'),
    (85, 28445, 1, 'Sandustry'),
    (86, 28445, 1, 'Falling Sand Idle'),
    (87, 28445, 1, 'The Swapper'),
    (88, 28445, 1, 'Crayon Physics Deluxe'),
    (89, 28445, 1, 'GUNDIG'),
    (90, 28445, 1, 'Vampire Survivors'),
    (91, 28445, 1, 'Nova Drift'),
    (92, 28445, 1, "Unexplored 2: The Wayfarer's Legacy"),
    (93, 28445, 1, 'Returnal'),
    (94, 28445, 1, 'Endless Dungeon'),
    (95, 28445, 1, 'Balatro'),
    (96, 28445, 1, 'Darkest Dungeon'),
    (97, 28445, 1, 'Darkest Dungeon 2'),
    (98, 28445, 1, 'FTL: Faster Than Light'),
    (99, 28445, 1, 'The Binding of Isaac'),
    (100, 28445, 1, 'Streets of Rogue'),
    (101, 28445, 1, 'Wildermyth'),
    (102, 28445, 1, 'Against the Storm'),
    (103, 28445, 1, 'Mewgenics'),
    (104, 28445, 1, 'Ball X Pit'),
    (105, 28445, 1, 'Wall World'),
    (106, 28445, 1, 'Slice & Dice'),
    (107, 28445, 1, 'Into the Breach'),
    (108, 28445, 1, 'Blitz'),
    (109, 28445, 1, 'Ogre Chambers 2222'),
    (110, 28445, 1, "Lovecraft's Untold Stories"),
    (111, 28445, 1, 'Perseus: Titan Slayer'),
    (112, 28445, 1, 'Dungeon Souls'),
    (113, 28445, 1, "It's Hard Being A Dog"),
    (114, 28445, 1, 'SULFUR'),
    (115, 28445, 1, 'Pathogenic'),
    (116, 28445, 1, 'Realm of the Mad God Exalt'),
    (117, 28445, 1, 'Hero Siege'),
    (118, 28445, 1, 'Aethermancer'),
    (119, 28445, 1, 'Sephiria'),
    (120, 28445, 1, 'SWORN'),
    (121, 28445, 1, 'Astral Ascent'),
    (122, 28445, 1, 'Elin'),
    (123, 28445, 1, 'Everything is Crab'),
    (124, 28445, 1, 'Mothergunship'),
    (125, 28445, 1, 'Crab Champions'),
    (126, 28446, 2, "Garry's Mod"),
    (127, 28446, 2, 'Portal'),
    (128, 28446, 2, 'Portal 2'),
    (129, 28446, 2, 'BeamNG.drive'),
    (130, 28446, 2, 'People Playground'),
    (131, 28446, 2, 'Half-Life 2'),
    (132, 28446, 2, 'Half-Life: Alyx'),
    (133, 28446, 2, 'R.E.P.O.'),
    (134, 28446, 2, 'Totally Accurate Battle Simulator'),
    (135, 28446, 2, 'PEAK'),
    (136, 28446, 2, 'Human Fall Flat'),
    (137, 28446, 2, 'Kerbal Space Program'),
    (138, 28446, 2, 'Teardown'),
    (139, 28446, 2, 'How to Fish'),
    (140, 28446, 2, 'Ravenfield'),
    (141, 28446, 2, 'Meltdown Crew'),
    (142, 28446, 2, 'Dirt Town'),
    (143, 28446, 2, 'Standard Procedures'),
    (144, 28446, 2, 'Cairn'),
    (145, 28446, 2, 'Dumpster Gang'),
    (146, 28446, 2, 'SCRAPSCRAP'),
    (147, 28446, 2, 'Put Out The Sun'),
    (148, 28446, 2, 'Groundwork Simulator'),
    (149, 28446, 2, 'Space Simulator'),
    (150, 28446, 2, 'Besiege'),
    (151, 28446, 2, 'Poly Bridge'),
    (152, 28446, 2, 'Poly Bridge 2'),
    (153, 28446, 2, 'Poly Bridge 3'),
    (154, 28446, 2, 'World of Goo'),
    (155, 28446, 2, 'World of Goo 2'),
    (156, 28446, 2, 'Oxygen Not Included'),
    (157, 28446, 2, 'RimWorld'),
    (158, 28446, 2, 'Factorio'),
    (159, 28446, 2, 'Satisfactory'),
    (160, 28446, 2, 'Dyson Sphere Program'),
    (161, 28446, 2, 'Space Engineers'),
    (162, 28446, 2, 'Stormworks: Build and Rescue'),
    (163, 28446, 2, 'From the Depths'),
    (164, 28446, 2, 'Trailmakers'),
    (165, 28446, 2, 'Scrap Mechanic'),
    (166, 28446, 2, 'Hardspace: Shipbreaker'),
    (167, 28446, 2, 'Red Faction: Guerrilla'),
    (168, 28446, 2, 'Control'),
    (169, 28446, 2, 'Boneworks'),
    (170, 28446, 2, 'Bonelab'),
    (171, 28446, 2, 'Blade & Sorcery'),
    (172, 28446, 2, 'Exanima'),
    (173, 28446, 2, 'Toribash'),
    (174, 28446, 2, 'Gang Beasts'),
    (175, 28446, 2, 'Stick Fight: The Game'),
    (176, 28446, 2, 'Rounds'),
    (177, 28446, 2, 'SpiderHeck'),
    (178, 28446, 2, 'Heave Ho'),
    (179, 28446, 2, 'Getting Over It with Bennett Foddy'),
    (180, 28446, 2, 'QWOP'),
    (181, 28446, 2, 'SnowRunner'),
    (182, 28446, 2, 'MudRunner'),
    (183, 28446, 2, 'Expeditions: A MudRunner Game'),
    (184, 28446, 2, 'Wreckfest'),
    (185, 28446, 2, 'Just Cause 3'),
    (186, 28446, 2, 'Just Cause 4'),
    (187, 28446, 2, 'Universe Sandbox'),
    (188, 28446, 2, 'WorldBox'),
    (189, 28446, 2, 'Algodoo'),
    (190, 28446, 2, 'OE-Cake'),
    (191, 28446, 2, 'Timberborn'),
    (192, 28446, 2, 'Captain of Industry'),
    (193, 28446, 2, 'Stationeers'),
    (194, 28446, 2, 'Barotrauma'),
    (195, 28446, 2, 'Space Station 13'),
    (196, 28446, 2, 'Space Station 14'),
    (197, 28446, 2, 'Cataclysm: Dark Days Ahead'),
    (198, 28446, 2, 'Project Zomboid'),
    (199, 28446, 2, 'NEO Scavenger'),
    (200, 28446, 2, 'Kenshi'),
    (201, 28446, 2, 'Mount & Blade II: Bannerlord'),
    (202, 28446, 2, 'Starsector'),
    (203, 28446, 2, 'Aurora 4X'),
    (204, 28446, 2, 'Children of a Dead Earth'),
    (205, 28446, 2, 'TerraTech'),
    (206, 28446, 2, 'Main Assembly'),
    (207, 28446, 2, 'Instruments of Destruction'),
    (208, 28446, 2, 'Abriss'),
    (209, 28446, 2, 'Brick Rigs'),
    (210, 28446, 2, 'SimplePlanes'),
    (211, 28446, 2, 'Juno: New Origins'),
    (212, 28446, 2, 'Astroneer'),
    (213, 28446, 2, 'Deep Rock Galactic'),
    (214, 28446, 2, 'Enshrouded'),
    (215, 28446, 2, 'Valheim'),
    (216, 28446, 2, 'Vintage Story'),
    (217, 28446, 2, 'Starbound'),
    (218, 28446, 2, 'Core Keeper'),
    (219, 28446, 2, 'Necesse'),
    (220, 28446, 2, 'Subnautica'),
    (221, 28446, 2, 'The Legend of Zelda: Tears of the Kingdom'),
    (222, 28448, 3, 'BattleBit Remastered'),
    (223, 28448, 3, 'PlanetSide 2'),
    (224, 28448, 3, 'Infinity: Battlescape'),
    (225, 28448, 3, 'Holdfast: Nations At War'),
    (226, 28448, 3, 'Tales of War'),
    (227, 28448, 3, 'MAG'),
    (228, 28448, 3, 'Battlefield 6'),
    (229, 28448, 3, 'Battlefield 2042'),
    (230, 28448, 3, 'PUBG: BATTLEGROUNDS'),
    (231, 28448, 3, 'Foxhole'),
    (232, 28448, 3, 'Anvil Empires'),
    (233, 28448, 3, 'Squad'),
    (234, 28448, 3, 'Hell Let Loose'),
    (235, 28448, 3, 'War of Rights'),
    (236, 28448, 3, 'Rising Storm 2: Vietnam'),
    (237, 28448, 3, 'Arma 3'),
    (238, 28448, 3, 'Arma Reforger'),
    (239, 28448, 3, 'Rust'),
    (240, 28448, 3, 'DayZ'),
    (241, 28448, 3, 'Albion Online'),
    (242, 28448, 3, 'Old School RuneScape'),
    (243, 28448, 3, 'RuneScape'),
    (244, 28448, 3, 'Guild Wars 2'),
    (245, 28448, 3, 'World of Warcraft'),
    (246, 28448, 3, 'Final Fantasy XIV'),
    (247, 28448, 3, 'Black Desert Online'),
    (248, 28448, 3, 'The Elder Scrolls Online'),
    (249, 28448, 3, 'Mortal Online 2'),
    (250, 28448, 3, 'Pax Dei'),
    (251, 28448, 3, 'Ashes of Creation'),
    (252, 28448, 3, 'Dune: Awakening'),
    (253, 28448, 3, 'Dual Universe'),
    (254, 28448, 3, 'Starbase'),
    (255, 28448, 3, 'VRChat'),
    (256, 28448, 3, 'Wurm Online'),
    (257, 28448, 3, 'Haven & Hearth'),
    (258, 28448, 3, 'Tibia'),
    (259, 28448, 3, 'Ultima Online'),
    (260, 28448, 3, 'Dark Age of Camelot'),
    (261, 28448, 3, 'Lineage II'),
    (262, 28448, 3, 'New World: Aeternum'),
    (263, 28448, 3, 'Throne and Liberty'),
    (264, 28448, 3, "Conqueror's Blade"),
    (265, 28448, 3, 'Chivalry 2'),
    (266, 28448, 3, 'Mordhau'),
    (267, 28448, 3, 'War Thunder'),
    (268, 28448, 3, 'Enlisted'),
    (269, 28448, 3, 'Entropia Universe'),
    (270, 28448, 3, 'Elite Dangerous'),
    (271, 28448, 3, 'SCUM'),
    (272, 28448, 3, 'ARK: Survival Ascended'),
    (273, 28448, 3, 'Conan Exiles'),
    (274, 28448, 3, 'Once Human'),
    (275, 28448, 3, 'World War II Online'),
    (276, 28448, 3, 'Joint Operations: Typhoon Rising'),
    (277, 28448, 3, 'Light No Fire'),
    (278, 28448, 3, 'Chrono Odyssey'),
    (279, 28448, 3, 'BitCraft'),
    (280, 28448, 3, 'Stars Reach'),
    (281, 28448, 3, 'Salem'),
    (282, 28448, 3, 'Vendetta Online'),
    (283, 28448, 3, 'World of Warcraft Classic'),
    (284, 28448, 3, 'Final Fantasy XI'),
    (285, 28448, 3, 'Lost Ark'),
    (286, 28448, 3, 'Star Wars: The Old Republic'),
    (287, 28448, 3, 'Star Wars Galaxies'),
    (288, 28448, 3, 'EverQuest'),
    (289, 28448, 3, 'EverQuest II'),
    (290, 28448, 3, 'Lineage'),
    (291, 28448, 3, 'Aion'),
    (292, 28448, 3, 'Aion 2'),
    (293, 28448, 3, 'ArcheAge'),
    (294, 28448, 3, 'MapleStory'),
    (295, 28448, 3, 'Ragnarok Online'),
    (296, 28448, 3, 'Dofus'),
    (297, 28448, 3, 'Wakfu'),
    (298, 28448, 3, 'Neverwinter'),
    (299, 28448, 3, 'Dungeons & Dragons Online'),
    (300, 28448, 3, 'The Lord of the Rings Online'),
    (301, 28448, 3, 'DC Universe Online'),
    (302, 28448, 3, 'Star Trek Online'),
    (303, 28448, 3, 'Champions Online'),
    (304, 28448, 3, 'City of Heroes'),
    (305, 28448, 3, 'Phantasy Star Online 2: New Genesis'),
    (306, 28448, 3, 'Tower of Fantasy'),
    (307, 28448, 3, 'Blade & Soul'),
    (308, 28448, 3, 'Aura Kingdom'),
    (309, 28448, 3, 'Eden Eternal'),
    (310, 28448, 3, 'Elsword'),
    (311, 28448, 3, 'Echo of Soul'),
    (312, 28448, 3, 'Fallen Earth'),
    (313, 28448, 3, 'Anarchy Online'),
    (314, 28448, 3, 'Project: Gorgon'),
    (315, 28448, 3, 'Embers Adrift'),
    (316, 28448, 3, 'Pantheon: Rise of the Fallen'),
    (317, 28448, 3, 'Monsters & Memories'),
    (318, 28448, 3, 'Villagers & Heroes'),
    (319, 28448, 3, 'Toram Online'),
    (320, 28448, 3, 'AdventureQuest Worlds'),
    (321, 28448, 3, 'Habbo'),
    (322, 28448, 3, 'Animal Jam'),
    (323, 28448, 3, 'Palia'),
    (324, 28448, 3, 'Sky: Children of the Light'),
    (325, 28448, 3, 'Battlefield V'),
    (326, 28448, 3, 'Battlefield 1'),
    (327, 28448, 3, 'Battlefield 4'),
    (328, 28448, 3, 'Battlefield 3'),
    (329, 28448, 3, 'Battlefield 2'),
    (330, 28448, 3, 'Squad 44'),
    (331, 28448, 3, 'Arma 2'),
    (332, 28448, 3, 'Battle Cry of Freedom'),
    (333, 28448, 3, 'Mount & Blade: Warband'),
    (334, 28448, 3, 'Red Orchestra 2: Heroes of Stalingrad'),
    (335, 28448, 3, 'World of Tanks'),
    (336, 28448, 3, 'World of Warships'),
    (337, 28448, 3, 'World of Warplanes'),
    (338, 28448, 3, 'Delta Force'),
    (339, 28448, 3, 'Tribes 3: Rivals'),
    (340, 28448, 3, 'Tribes: Ascend'),
    (341, 28448, 3, 'Insurgency: Sandstorm'),
    (342, 28448, 3, 'Verdun'),
    (343, 28448, 3, 'Tannenberg'),
    (344, 28448, 3, 'Isonzo'),
    (345, 28448, 3, 'Beyond the Wire'),
    (346, 28448, 3, 'Gray Zone Warfare'),
    (347, 28448, 3, 'Escape from Tarkov'),
    (348, 28448, 3, 'Arena Breakout: Infinite'),
    (349, 28448, 3, 'Call of Duty: Warzone'),
    (350, 28448, 3, 'Fortnite'),
    (351, 28448, 3, 'Apex Legends'),
    (352, 28448, 3, 'Naraka: Bladepoint'),
    (353, 28448, 3, 'Z1 Battle Royale'),
    (354, 28448, 3, 'Totally Accurate Battlegrounds'),
    (355, 28448, 3, 'Crab Game'),
    (356, 28448, 3, 'Tetris 99'),
    (357, 28448, 3, 'F-Zero 99'),
    (358, 28448, 3, 'Pac-Man 99'),
    (359, 28448, 3, 'ARK: Survival Evolved'),
    (360, 28448, 3, 'Atlas'),
    (361, 28448, 3, 'Last Oasis'),
    (362, 28448, 3, 'Myth of Empires'),
    (363, 28448, 3, 'V Rising'),
    (364, 28448, 3, '7 Days to Die'),
    (365, 28448, 3, 'Eco'),
    (366, 28448, 3, 'Empyrion: Galactic Survival'),
    (367, 28448, 3, 'Unturned'),
    (368, 28448, 3, 'Hurtworld'),
    (369, 28448, 3, 'Deadside'),
    (370, 28448, 3, 'Miscreated'),
    (371, 28448, 3, 'Reign of Kings'),
    (372, 28448, 3, 'Life is Feudal: MMO'),
    (373, 28448, 3, 'Renown'),
    (374, 28448, 3, 'Palworld'),
    (375, 28448, 3, 'Fallout 76'),
    (376, 28448, 3, 'Grand Theft Auto Online'),
    (377, 28448, 3, 'FiveM'),
    (378, 28448, 3, 'RedM'),
    (379, 28448, 3, 'San Andreas Multiplayer'),
    (380, 28448, 3, 'Multi Theft Auto'),
    (381, 28448, 3, 'OpenTTD'),
    (382, 28448, 3, 'Trackmania'),
    (383, 28448, 3, 'Riders Republic'),
    (384, 28448, 3, 'Forza Horizon 5'),
    (385, 28448, 3, 'The Crew Motorfest'),
    (386, 28448, 3, 'The Crew 2'),
    (387, 28448, 3, 'iRacing'),
    (388, 28448, 3, 'Assetto Corsa'),
    (389, 28448, 3, 'Zwift'),
    (390, 28448, 3, 'Steep'),
    (391, 28448, 3, 'Sea of Thieves'),
    (392, 28448, 3, 'Skull and Bones'),
    (393, 28448, 3, 'Destiny 2'),
    (394, 28448, 3, 'Warframe'),
    (395, 28448, 3, 'The Division 2'),
    (396, 28448, 3, 'Dragon Ball Xenoverse 2'),
    (397, 28448, 3, 'Dark and Darker'),
    (398, 28449, 4, 'Travian: Legends'),
    (399, 28449, 4, 'OGame'),
    (400, 28449, 4, 'Tribal Wars'),
    (401, 28449, 4, 'Grepolis'),
    (402, 28449, 4, 'Ikariam'),
    (403, 28449, 4, 'Supremacy 1914'),
    (404, 28449, 4, 'Call of War'),
    (405, 28449, 4, 'Conflict of Nations: World War 3'),
    (406, 28449, 4, "Neptune's Pride"),
    (407, 28449, 4, 'Solaris'),
    (408, 28449, 4, 'Subterfuge'),
    (409, 28449, 4, 'Torn'),
    (410, 28449, 4, 'Utopia'),
    (411, 28449, 4, 'NationStates'),
    (412, 28449, 4, 'Politics & War'),
    (413, 28449, 4, 'eRepublik'),
    (414, 28449, 4, 'Prosperous Universe'),
    (415, 28449, 4, 'Starborne'),
    (416, 28449, 4, "Hades' Star"),
    (417, 28449, 4, 'Infinite Lagrange'),
    (418, 28449, 4, 'Rise of Kingdoms'),
    (419, 28449, 4, 'Lords Mobile'),
    (420, 28449, 4, 'Clash of Clans'),
    (421, 28449, 4, 'Forge of Empires'),
    (422, 28449, 4, 'Rail Nation'),
    (423, 28449, 4, 'Sim Companies'),
    (424, 28449, 4, 'AirlineSim'),
    (425, 28449, 4, 'Pac-Man'),
    (426, 28449, 4, 'Ms. Pac-Man'),
    (427, 28449, 4, 'Galaga'),
    (428, 28449, 4, 'Galaxian'),
    (429, 28449, 4, 'Space Invaders'),
    (430, 28449, 4, 'Asteroids'),
    (431, 28449, 4, 'Asteroids Deluxe'),
    (432, 28449, 4, 'Defender'),
    (433, 28449, 4, 'Stargate'),
    (434, 28449, 4, 'Robotron: 2084'),
    (435, 28449, 4, 'Centipede'),
    (436, 28449, 4, 'Millipede'),
    (437, 28449, 4, 'Tempest'),
    (438, 28449, 4, 'Missile Command'),
    (439, 28449, 4, 'Donkey Kong'),
    (440, 28449, 4, 'Donkey Kong Jr.'),
    (441, 28449, 4, 'Mario Bros.'),
    (442, 28449, 4, 'Frogger'),
    (443, 28449, 4, 'Dig Dug'),
    (444, 28449, 4, 'Joust'),
    (445, 28449, 4, 'Q*bert'),
    (446, 28449, 4, 'BurgerTime'),
    (447, 28449, 4, 'Tron'),
    (448, 28449, 4, 'Discs of Tron'),
    (449, 28449, 4, 'Sinistar'),
    (450, 28449, 4, 'Berzerk'),
    (451, 28449, 4, 'Frenzy'),
    (452, 28449, 4, 'Battlezone'),
    (453, 28449, 4, 'Moon Patrol'),
    (454, 28449, 4, 'Pole Position'),
    (455, 28449, 4, 'Out Run'),
    (456, 28449, 4, 'Hang-On'),
    (457, 28449, 4, 'Space Harrier'),
    (458, 28449, 4, 'After Burner'),
    (459, 28449, 4, 'Daytona USA'),
    (460, 28449, 4, 'Sega Rally Championship'),
    (461, 28449, 4, 'Crazy Taxi'),
    (462, 28449, 4, "Cruis'n USA"),
    (463, 28449, 4, 'Spy Hunter'),
    (464, 28449, 4, 'Tapper'),
    (465, 28449, 4, 'Paperboy'),
    (466, 28449, 4, 'Marble Madness'),
    (467, 28449, 4, 'Gauntlet'),
    (468, 28449, 4, 'Gauntlet Legends'),
    (469, 28449, 4, "Ghosts 'n Goblins"),
    (470, 28449, 4, "Ghouls 'n Ghosts"),
    (471, 28449, 4, '1942'),
    (472, 28449, 4, '1943: The Battle of Midway'),
    (473, 28449, 4, 'Xevious'),
    (474, 28449, 4, 'Zaxxon'),
    (475, 28449, 4, 'Time Pilot'),
    (476, 28449, 4, 'Gyruss'),
    (477, 28449, 4, 'Gradius'),
    (478, 28449, 4, 'R-Type'),
    (479, 28449, 4, 'Raiden'),
    (480, 28449, 4, 'DoDonPachi'),
    (481, 28449, 4, 'Ikaruga'),
    (482, 28449, 4, 'Metal Slug'),
    (483, 28449, 4, 'Metal Slug X'),
    (484, 28449, 4, 'Metal Slug 3'),
    (485, 28449, 4, 'Contra'),
    (486, 28449, 4, 'Super C'),
    (487, 28449, 4, 'Smash TV'),
    (488, 28449, 4, 'Total Carnage'),
    (489, 28449, 4, 'Bubble Bobble'),
    (490, 28449, 4, 'Arkanoid'),
    (491, 28449, 4, 'Qix'),
    (492, 28449, 4, 'Pengo'),
    (493, 28449, 4, 'Mappy'),
    (494, 28449, 4, 'Mr. Do!'),
    (495, 28449, 4, 'Crystal Castles'),
    (496, 28449, 4, 'Elevator Action'),
    (497, 28449, 4, 'Rolling Thunder'),
    (498, 28449, 4, 'Rampage'),
    (499, 28449, 4, 'Double Dragon'),
    (500, 28449, 4, 'Final Fight'),
    (501, 28449, 4, 'Streets of Rage'),
    (502, 28449, 4, 'Golden Axe'),
    (503, 28449, 4, 'Teenage Mutant Ninja Turtles'),
    (504, 28449, 4, 'Teenage Mutant Ninja Turtles: Turtles in Time'),
    (505, 28449, 4, 'The Simpsons Arcade Game'),
    (506, 28449, 4, 'X-Men'),
    (507, 28449, 4, 'Captain Commando'),
    (508, 28449, 4, 'Cadillacs and Dinosaurs'),
    (509, 28449, 4, 'Alien vs. Predator'),
    (510, 28449, 4, 'Dungeons & Dragons: Shadow over Mystara'),
    (511, 28449, 4, 'Street Fighter II'),
    (512, 28449, 4, 'Street Fighter III: 3rd Strike'),
    (513, 28449, 4, 'Street Fighter Alpha 3'),
    (514, 28449, 4, 'Mortal Kombat'),
    (515, 28449, 4, 'Mortal Kombat II'),
    (516, 28449, 4, 'Ultimate Mortal Kombat 3'),
    (517, 28449, 4, 'Killer Instinct'),
    (518, 28449, 4, 'Marvel vs. Capcom 2'),
    (519, 28449, 4, 'Tekken 3'),
    (520, 28449, 4, 'Soulcalibur'),
    (521, 28449, 4, "King of Fighters '98"),
    (522, 28449, 4, 'Samurai Shodown II'),
    (523, 28449, 4, 'Fatal Fury'),
    (524, 28449, 4, 'Garou: Mark of the Wolves'),
    (525, 28449, 4, 'Darkstalkers'),
    (526, 28449, 4, 'Virtua Fighter 2'),
    (527, 28449, 4, 'Punch-Out!!'),
    (528, 28449, 4, 'NBA Jam'),
    (529, 28449, 4, 'NFL Blitz'),
    (530, 28449, 4, 'Windjammers'),
    (531, 28449, 4, 'Pang / Buster Bros.'),
    (532, 28449, 4, 'Snow Bros.'),
    (533, 28449, 4, 'Track & Field'),
    (534, 28449, 4, 'Star Wars'),
    (535, 28449, 4, 'Star Wars Trilogy Arcade'),
    (536, 28449, 4, 'Time Crisis'),
    (537, 28449, 4, 'House of the Dead'),
    (538, 28449, 4, 'Virtua Cop'),
    (539, 28449, 4, 'Dance Dance Revolution'),
    (540, 28449, 4, 'Beatmania IIDX'),
    (541, 28449, 4, 'Taiko no Tatsujin'),
    (542, 28449, 4, 'Geometry Dash'),
    (543, 28450, 5, 'Downwell'),
    (544, 28450, 5, 'Donut Dodo'),
    (545, 28450, 5, 'Annalynn'),
    (546, 28450, 5, 'Goliath Depot'),
    (547, 28450, 5, 'Larcin Lazer'),
    (548, 28450, 5, 'Serious Scramblers'),
    (549, 28450, 5, 'Singled Out'),
    (550, 28450, 5, 'Pix the Cat'),
    (551, 28450, 5, 'Neon Drive'),
    (552, 28450, 5, 'Jamestown+'),
    (553, 28450, 5, 'Horizon Chase Turbo'),
    (554, 28450, 5, 'Horizon Chase 2'),
    (555, 28450, 5, 'OutRun 2006: Coast 2 Coast'),
    (556, 28450, 5, 'Slipstream'),
    (557, 28450, 5, 'Hotshot Racing'),
    (558, 28450, 5, 'Art of Rally'),
    (559, 28450, 5, 'Sonic Racing: CrossWorlds'),
    (560, 28450, 5, 'Forza Horizon 6'),
    (561, 28450, 5, 'JDM: Japanese Drift Master'),
    (562, 28450, 5, 'Quickdrive'),
    (563, 28450, 5, 'Ace Combat 7: Skies Unknown'),
    (564, 28450, 5, 'Ace Combat 8: Wings of theve'),
    (565, 28450, 5, 'Project Wingman'),
    (566, 28450, 5, 'Hotline Miami'),
    (567, 28450, 5, 'Hotline Miami 2: Wrong Number'),
    (568, 28450, 5, 'Katana ZERO'),
    (569, 28450, 5, 'Ghostrunner'),
    (570, 28450, 5, 'Ghostrunner 2'),
    (571, 28450, 5, 'Neon White'),
    (572, 28450, 5, 'ULTRAKILL'),
    (573, 28450, 5, 'DOOM Eternal'),
    (574, 28450, 5, 'Mullet MadJack'),
    (575, 28450, 5, 'Post Void'),
    (576, 28450, 5, 'Superhot'),
    (577, 28450, 5, 'Severed Steel'),
    (578, 28450, 5, 'Anger Foot'),
    (579, 28450, 5, 'Broforce'),
    (580, 28450, 5, 'Cuphead'),
    (581, 28450, 5, 'Blazing Chrome'),
    (582, 28450, 5, 'Huntdown'),
    (583, 28450, 5, 'Streets of Rage 4'),
    (584, 28450, 5, "Teenage Mutant Ninja Turtles: Shredder's Revenge"),
    (585, 28450, 5, "Mighty Morphin Power Rangers: Rita's Rewind"),
    (586, 28450, 5, "Fight'N Rage"),
    (587, 28450, 5, 'River City Girls'),
    (588, 28450, 5, 'Castle Crashers'),
    (589, 28450, 5, 'Scott Pilgrim vs. The World: The Game'),
    (590, 28450, 5, 'Nex Machina'),
    (591, 28450, 5, 'Resogun'),
    (592, 28450, 5, 'Geometry Wars: Retro Evolved'),
    (593, 28450, 5, 'Geometry Wars 3'),
    (594, 28450, 5, 'Super Stardust HD'),
    (595, 28450, 5, 'Assault Android Cactus'),
    (596, 28450, 5, 'Brotato'),
    (597, 28450, 5, 'Halls of Torment'),
    (598, 28450, 5, 'HoloCure - Save the Fans!'),
    (599, 28450, 5, 'Megabonk'),
    (600, 28450, 5, 'ZeroRanger'),
    (601, 28450, 5, 'Crimzon Clover: World EXplosion'),
    (602, 28450, 5, 'Blue Revolver'),
    (603, 28450, 5, 'Mushihimesama'),
    (604, 28450, 5, 'Devil Blade Reboot'),
    (605, 28450, 5, 'Super Hexagon'),
    (606, 28450, 5, 'Thumper'),
    (607, 28450, 5, 'Sayonara Wild Hearts'),
    (608, 28450, 5, 'Hi-Fi RUSH'),
    (609, 28450, 5, 'Crypt of the NecroDancer'),
    (610, 28450, 5, 'Rift of the NecroDancer'),
    (611, 28450, 5, 'Dead as Disco'),
    (612, 28450, 5, 'A Dance of Fire and Ice'),
    (613, 28450, 5, 'Rhythm Doctor'),
    (614, 28450, 5, 'Muse Dash'),
    (615, 28450, 5, 'Spin Rhythm XD'),
    (616, 28450, 5, 'Street Fighter 6'),
    (617, 28450, 5, 'Tekken 8'),
    (618, 28450, 5, 'Guilty Gear -Strive-'),
    (619, 28450, 5, 'Dragon Ball FighterZ'),
    (620, 28450, 5, 'Mortal Kombat 1'),
    (621, 28450, 5, 'Rivals of Aether'),
    (622, 28450, 5, 'Rivals of Aether II'),
    (623, 28450, 5, 'MARVEL Tōkon: Fighting Souls'),
    (624, 28450, 5, 'Windjammers 2'),
    (625, 28450, 5, 'Lethal League Blaze'),
    (626, 28450, 5, 'TowerFall Ascension'),
    (627, 28450, 5, 'Duck Game'),
    (628, 28450, 5, 'Nidhogg'),
    (629, 28450, 5, 'Pac-Man Championship Edition DX+'),
    (630, 28450, 5, 'Tetris Effect: Connected'),
    (631, 28450, 5, 'Puyo Puyo Tetris 2'),
    (632, 28450, 5, 'Luftrausers'),
    (633, 28450, 5, 'Super Crate Box'),
    (634, 28450, 5, 'VVVVVV'),
    (635, 28450, 5, 'Celeste'),
    (636, 28450, 5, 'Super Meat Boy'),
    (637, 28450, 5, 'OlliOlli World'),
    (638, 28450, 5, "Tony Hawk's Pro Skater 1 + 2"),
    (639, 28450, 5, 'Bomb Rush Cyberfunk'),
    (640, 28450, 5, 'Crazy Taxi (modern ports)'),
    (641, 28450, 5, 'Jet Set Radio'),
    (642, 28450, 5, 'Arcade Sundown'),
    (643, 28450, 5, 'Windblown'),
    (644, 28450, 5, 'Rayman Legends Retold'),
    (645, 28450, 5, 'Skull Horde'),
    (646, 28451, 6, 'Nintendo Game & Watch'),
    (647, 28451, 6, 'Nintendo Game Boy'),
    (648, 28451, 6, 'Game Boy Pocket'),
    (649, 28451, 6, 'Game Boy Light'),
    (650, 28451, 6, 'Game Boy Color'),
    (651, 28451, 6, 'Game Boy Advance'),
    (652, 28451, 6, 'Game Boy Advance SP'),
    (653, 28451, 6, 'Game Boy Micro'),
    (654, 28451, 6, 'Nintendo DS'),
    (655, 28451, 6, 'Nintendo DS Lite'),
    (656, 28451, 6, 'Nintendo DSi'),
    (657, 28451, 6, 'Nintendo 3DS'),
    (658, 28451, 6, 'New Nintendo 3DS XL'),
    (659, 28451, 6, 'Nintendo 2DS'),
    (660, 28451, 6, 'New Nintendo 2DS XL'),
    (661, 28451, 6, 'Nintendo Switch'),
    (662, 28451, 6, 'Nintendo Switch Lite'),
    (663, 28451, 6, 'Nintendo Switch OLED'),
    (664, 28451, 6, 'Sega Game Gear'),
    (665, 28451, 6, 'Sega Nomad'),
    (666, 28451, 6, 'Atari Lynx'),
    (667, 28451, 6, 'NEC TurboExpress'),
    (668, 28451, 6, 'SNK Neo Geo Pocket'),
    (669, 28451, 6, 'Neo Geo Pocket Color'),
    (670, 28451, 6, 'Bandai WonderSwan'),
    (671, 28451, 6, 'WonderSwan Color'),
    (672, 28451, 6, 'SwanCrystal'),
    (673, 28451, 6, 'Sony PlayStation Portable (PSP)'),
    (674, 28451, 6, 'PSP Go'),
    (675, 28451, 6, 'PlayStation Vita'),
    (676, 28451, 6, 'Nokia N-Gage'),
    (677, 28451, 6, 'Tiger Game.com'),
    (678, 28451, 6, 'Gizmondo'),
    (679, 28451, 6, 'Tapwave Zodiac'),
    (680, 28451, 6, 'GP32'),
    (681, 28451, 6, 'GP2X'),
    (682, 28451, 6, 'OpenPandora'),
    (683, 28451, 6, 'Playdate'),
    (684, 28451, 6, 'Steam Deck'),
    (685, 28451, 6, 'Steam Deck OLED'),
    (686, 28451, 6, 'ASUS ROG Ally'),
    (687, 28451, 6, 'ASUS ROG Ally X'),
    (688, 28451, 6, 'ASUS ROG Xbox Ally'),
    (689, 28451, 6, 'ASUS ROG Xbox Ally X'),
    (690, 28451, 6, 'Lenovo Legion Go'),
    (691, 28451, 6, 'Lenovo Legion Go S'),
    (692, 28451, 6, 'MSI Claw'),
    (693, 28451, 6, 'Acer Predator Atlas 8'),
    (694, 28451, 6, 'GPD Win'),
    (695, 28451, 6, 'GPD Win 2'),
    (696, 28451, 6, 'GPD Win 3'),
    (697, 28451, 6, 'GPD Win 4'),
    (698, 28451, 6, 'GPD Win Mini'),
    (699, 28451, 6, 'GPD Win Max 2'),
    (700, 28451, 6, 'GPD XD'),
    (701, 28451, 6, 'AYANEO Pocket Micro'),
    (702, 28451, 6, 'AYANEO Pocket Air Mini'),
    (703, 28451, 6, 'AYANEO Pocket DS'),
    (704, 28451, 6, 'AYANEO Flip DS'),
    (705, 28451, 6, 'AYN Odin 2'),
    (706, 28451, 6, 'AYN Odin 2 Mini'),
    (707, 28451, 6, 'AYN Odin 2 Portal'),
    (708, 28451, 6, 'AYN Odin 3 Portal'),
    (709, 28451, 6, 'AYN Thor'),
    (710, 28451, 6, 'Retroid Pocket 4 Pro'),
    (711, 28451, 6, 'Retroid Pocket 5'),
    (712, 28451, 6, 'Retroid Pocket 6'),
    (713, 28451, 6, 'Retroid Pocket Classic'),
    (714, 28451, 6, 'Retroid Pocket Mini V2'),
    (715, 28451, 6, 'Retroid Pocket Flip 2'),
    (716, 28451, 6, 'Retroid Pocket Nova'),
    (717, 28451, 6, 'Retroid Pocket Duo'),
    (718, 28451, 6, 'Anbernic RG35XX'),
    (719, 28451, 6, 'Anbernic RG35XX Plus'),
    (720, 28451, 6, 'Anbernic RG35XX Pro'),
    (721, 28451, 6, 'Anbernic RG35XXSP'),
    (722, 28451, 6, 'Anbernic RG34XXSP'),
    (723, 28451, 6, 'Anbernic RG28XX'),
    (724, 28451, 6, 'Anbernic RG Cube'),
    (725, 28451, 6, 'Anbernic RG CubeXX'),
    (726, 28451, 6, 'Anbernic RG476H'),
    (727, 28451, 6, 'Anbernic RG477M'),
    (728, 28451, 6, 'Anbernic RG Slide'),
    (729, 28451, 6, 'Anbernic RG Rotate'),
    (730, 28451, 6, 'Anbernic RG DS Plus'),
    (731, 28451, 6, 'Anbernic RG DDS'),
    (732, 28451, 6, 'Miyoo Mini'),
    (733, 28451, 6, 'Miyoo Mini Plus'),
    (734, 28451, 6, 'Miyoo A30'),
    (735, 28451, 6, 'Miyoo Flip V2'),
    (736, 28451, 6, 'TrimUI Smart Pro'),
    (737, 28451, 6, 'TrimUI Brick'),
    (738, 28451, 6, 'TrimUI Brick Pro'),
    (739, 28451, 6, 'TrimUI Brick Hammer'),
    (740, 28451, 6, 'Analogue Pocket'),
    (741, 28451, 6, 'ModRetro Chromatic'),
    (742, 28451, 6, 'Evercade EXP-R'),
    (743, 28451, 6, 'Super Pocket'),
    (744, 28451, 6, 'MagicX Zero 40'),
    (745, 28451, 6, 'MagicX One35'),
    (746, 28451, 6, 'Mangmi Air X'),
    (747, 28451, 6, 'BatleXP G350'),
    (748, 28451, 6, 'PocketSprite'),
    (749, 28451, 6, 'FunKey S'),
    (750, 28451, 6, 'Powkiddy RGB30'),
    (751, 28451, 6, 'Magnavox Odyssey'),
    (752, 28451, 6, 'Pong'),
    (753, 28451, 6, 'Atari 2600'),
    (754, 28451, 6, 'Atari 5200'),
    (755, 28451, 6, 'Atari 7800'),
    (756, 28451, 6, 'Atari Jaguar'),
    (757, 28451, 6, 'Intellivision'),
    (758, 28451, 6, 'ColecoVision'),
    (759, 28451, 6, 'Vectrex'),
    (760, 28451, 6, 'FairChild Channel F'),
    (761, 28451, 6, 'Nintendo Entertainment System (NES / Famicom)'),
    (762, 28451, 6, 'Super Nintendo Entertainment System (SNES / Super Famicom)'),
    (763, 28451, 6, 'Nintendo 64'),
    (764, 28451, 6, 'Nintendo GameCube'),
    (765, 28451, 6, 'Wii'),
    (766, 28451, 6, 'Wii U'),
    (767, 28451, 6, 'Sega SG-1000'),
    (768, 28451, 6, 'Sega Master System'),
    (769, 28451, 6, 'Sega Genesis / Mega Drive'),
    (770, 28451, 6, 'Sega CD'),
    (771, 28451, 6, 'Sega 32X'),
    (772, 28451, 6, 'Sega Saturn'),
    (773, 28451, 6, 'Sega Dreamcast'),
    (774, 28451, 6, 'NEC TurboGrafx-16 / PC Engine'),
    (775, 28451, 6, 'TurboDuo'),
    (776, 28451, 6, 'SNK Neo Geo AES'),
    (777, 28451, 6, 'Neo Geo CD'),
    (778, 28451, 6, '3DO Interactive Multiplayer'),
    (779, 28451, 6, 'Philips CD-i'),
    (780, 28451, 6, 'Commodore CDTV'),
    (781, 28451, 6, 'Amiga CD32'),
    (782, 28451, 6, 'Sony PlayStation (PS1)'),
    (783, 28451, 6, 'PlayStation 2 (PS2)'),
    (784, 28451, 6, 'PlayStation 3 (PS3)'),
    (785, 28451, 6, 'Microsoft Xbox'),
    (786, 28451, 6, 'Xbox 360'),
    (787, 28451, 6, 'Ouya'),
    (788, 28451, 6, 'Analogue Nt'),
    (789, 28451, 6, 'Analogue Super Nt'),
    (790, 28451, 6, 'Analogue Mega Sg'),
    (791, 28451, 6, 'Analogue Duo'),
    (792, 28451, 6, 'Analogue 3D'),
    (793, 28451, 6, 'MiSTer FPGA'),
    (794, 28452, 7, 'Screeps: World'),
    (795, 28452, 7, 'Screeps: Arena'),
    (796, 28452, 7, 'Core War'),
    (797, 28452, 7, 'Robocode'),
    (798, 28452, 7, 'Gladiabots'),
    (799, 28452, 7, 'Battlecode'),
    (800, 28452, 7, 'Halite'),
    (801, 28452, 7, 'CodinGame'),
    (802, 28452, 7, 'Leek Wars'),
    (803, 28452, 7, 'CodeCombat'),
    (804, 28452, 7, 'Bitburner'),
    (805, 28452, 7, 'Grey Hack'),
    (806, 28452, 7, 'HackOS'),
    (807, 28452, 7, 'Idle Hacking: An Inaction RPG'),
    (808, 28452, 7, 'TIS-100'),
    (809, 28452, 7, 'SHENZHEN I/O'),
    (810, 28452, 7, 'EXAPUNKS'),
    (811, 28452, 7, 'SpaceChem'),
    (812, 28452, 7, 'Infinifactory'),
    (813, 28452, 7, 'Opus Magnum'),
    (814, 28452, 7, 'Molek-Syntez'),
    (815, 28452, 7, 'Last Call BBS'),
    (816, 28452, 7, 'Human Resource Machine'),
    (817, 28452, 7, '7 Billion Humans'),
    (818, 28452, 7, 'The Farmer Was Replaced'),
    (819, 28452, 7, 'The Miner Was Replaced'),
    (820, 28452, 7, 'JOY OF PROGRAMMING'),
    (821, 28452, 7, 'Turing Complete'),
    (822, 28452, 7, 'CRUMB Circuit Simulator'),
    (823, 28452, 7, 'MHRD'),
    (824, 28452, 7, 'Silicon Zeroes'),
    (825, 28452, 7, 'Prime Mover'),
    (826, 28452, 7, 'Logic World'),
    (827, 28452, 7, 'NandGame'),
    (828, 28452, 7, 'Autonauts'),
    (829, 28452, 7, 'Autonauts vs Piratebots'),
    (830, 28452, 7, 'Colobot'),
    (831, 28452, 7, 'Craftomation 101'),
    (832, 28452, 7, 'while True: learn()'),
    (833, 28452, 7, 'Bots Are Stupid'),
    (834, 28452, 7, 'Comet 64'),
    (835, 28452, 7, 'Copy Editor: A RegEx Puzzle'),
    (836, 28452, 7, 'Move Code Lines'),
    (837, 28452, 7, 'Database Detective'),
    (838, 28452, 7, 'SQL Murder Mystery'),
    (839, 28452, 7, 'Code Rivals: Robot Programming Battle'),
    (840, 28452, 7, 'Bot Battles'),
    (841, 28452, 7, 'Battle Bot Tactics'),
    (842, 28452, 7, 'Clank-Robotics'),
    (843, 28452, 7, 'Battle RC'),
    (844, 28452, 7, 'Plasma'),
    (845, 28452, 7, 'Terranny'),
    (846, 28452, 7, 'Carnage Heart'),
    (847, 28452, 7, 'Carnage Heart EXA'),
    (848, 28452, 7, 'Mindrover'),
    (849, 28452, 7, 'RobotWar'),
    (850, 28452, 7, 'CROBOTS'),
    (851, 28452, 7, 'Omega'),
    (852, 28452, 7, 'Else Heart.Break()'),
    (853, 28452, 7, "Hack 'n' Slash"),
    (854, 28452, 7, 'Desynced'),
    (855, 28452, 7, 'Shapez'),
    (856, 28452, 7, 'Shapez 2'),
    (857, 28452, 7, 'Robo Instructus'),
    (858, 28452, 7, 'Signal State'),
    (859, 28452, 7, 'Abi-Dos'),
    (860, 28452, 7, 'Virtual Circuit Board'),
    (861, 28452, 7, 'Retro Gadgets'),
    (862, 28452, 7, 'PICO-8'),
    (863, 28452, 7, 'TIC-80'),
    (864, 28452, 7, 'Uplink'),
    (865, 28452, 7, 'NITE Team 4'),
    (866, 28452, 7, 'Hacker Evolution'),
    (867, 28452, 7, 'Hacker Evolution: Untold'),
    (868, 28452, 7, 'Hacker Evolution Duality'),
    (869, 28452, 7, 'Street Hacker'),
    (870, 28452, 7, 'Slavehack'),
    (871, 28452, 7, 'Hacker Experience'),
    (872, 28452, 7, 's0urce.io'),
    (873, 28452, 7, 'Terminal Hacker: Override'),
    (874, 28452, 7, 'Network & Cyber Security Simulator'),
    (875, 28452, 7, 'Project DeepWeb'),
    (876, 28452, 7, 'Duskers'),
    (877, 28453, 8, 'Cogmind'),
    (878, 28453, 8, 'NetHack'),
    (879, 28453, 8, 'Rogue'),
    (880, 28453, 8, 'Angband'),
    (881, 28453, 8, 'Brogue'),
    (882, 28453, 8, 'ADOM'),
    (883, 28453, 8, 'Dungeon Crawl Stone Soup'),
    (884, 28453, 8, "Tales of Maj'Eyal"),
    (885, 28453, 8, 'SanctuaryRPG: Black Edition'),
    (886, 28453, 8, 'Stone Story RPG'),
    (887, 28453, 8, 'Warsim: The Realm of Aslona'),
    (888, 28453, 8, 'A Dark Room'),
    (889, 28453, 8, 'Candy Box'),
    (890, 28453, 8, 'Candy Box 2'),
    (891, 28453, 8, 'Universal Paperclips'),
    (892, 28453, 8, 'Kittens Game'),
    (893, 28453, 8, 'Evolve Idle'),
    (894, 28453, 8, 'Observation'),
    (895, 28453, 8, 'Stories Untold'),
    (896, 28453, 8, 'Mu Complex'),
    (897, 28453, 8, 'Digital: A Love Story'),
    (898, 28453, 8, 'Analogue: A Hate Story'),
    (899, 28453, 8, 'Emily is Away'),
    (900, 28453, 8, 'Orwell'),
    (901, 28453, 8, 'Orwell: Ignorance is Strength'),
    (902, 28453, 8, 'Hypnospace Outlaw'),
    (903, 28453, 8, 'Her Story'),
    (904, 28453, 8, 'Telling Lies'),
    (905, 28453, 8, 'Immortality'),
    (906, 28453, 8, 'Mainlining'),
    (907, 28453, 8, 'Song of Farca'),
    (908, 28453, 8, 'Cyber Manhunt'),
    (909, 28453, 8, 'Cyber Manhunt 2'),
    (910, 28453, 8, 'Do Not Feed the Monkeys'),
    (911, 28453, 8, 'Papers Please'),
    (912, 28453, 8, 'Midnight Protocol'),
    (913, 28453, 8, 'Invisible Inc.'),
    (914, 28453, 8, 'Heat Signature'),
    (915, 28453, 8, 'Watch Dogs'),
    (916, 28453, 8, 'Watch Dogs 2'),
    (917, 28453, 8, 'Ostranauts'),
    (918, 28453, 8, 'HighFleet'),
    (919, 28453, 8, 'Objects in Space'),
    (920, 28453, 8, 'Tin Can'),
    (921, 28453, 8, 'Nauticrawl'),
    (922, 28453, 8, 'Iron Lung'),
    (923, 28453, 8, 'Voices of the Void'),
    (924, 28453, 8, 'Signal Simulator'),
    (925, 28453, 8, 'Windowkill'),
    (926, 28453, 8, 'Drag and Shoot'),
    (927, 28453, 8, 'WindowFrame'),
    (928, 28453, 8, 'HopSlide'),
    (929, 28453, 8, 'Flappy Windows'),
    (930, 28453, 8, 'Outcore: Desktop Adventure'),
    (931, 28453, 8, 'Folder Dungeon'),
    (932, 28453, 8, 'Cursorblade'),
    (933, 28453, 8, 'There Is No Game: Wrong Dimension'),
    (934, 28453, 8, 'OneShot'),
    (935, 28453, 8, 'Doki Doki Literature Club'),
    (936, 28453, 8, 'IMSCARED'),
    (937, 28453, 8, 'KinitoPET'),
    (938, 28453, 8, 'Buddy Simulator 1984'),
    (939, 28453, 8, 'Inscryption'),
    (940, 28453, 8, 'Pony Island'),
    (941, 28453, 8, 'The Hex'),
    (942, 28453, 8, 'Calendula'),
    (943, 28453, 8, 'No Players Online'),
    (944, 28453, 8, 'Kingsway'),
    (945, 28453, 8, 'Progressbar95'),
    (946, 28453, 8, 'Broken Reality'),
    (947, 28453, 8, 'Needy Streamer Overload'),
    (948, 28453, 8, 'Desktop Dungeons'),
    (949, 28453, 8, "Rusty's Retirement"),
    (950, 28453, 8, 'Screenbound'),
    (951, 28454, 9, 'Superliminal'),
    (952, 28454, 9, 'Viewfinder'),
    (953, 28454, 9, 'Antichamber'),
    (954, 28454, 9, 'Manifold Garden'),
    (955, 28454, 9, "Patrick's Parabox"),
    (956, 28454, 9, 'Maquette'),
    (957, 28454, 9, 'Monument Valley'),
    (958, 28454, 9, 'Monument Valley 2'),
    (959, 28454, 9, 'Hyperbolica'),
    (960, 28454, 9, '4D Golf'),
    (961, 28454, 9, '4D Toys'),
    (962, 28454, 9, 'Miegakure'),
    (963, 28454, 9, '5D Chess with Multiverse Time Travel'),
    (964, 28454, 9, 'Fez'),
    (965, 28454, 9, 'Braid'),
    (966, 28454, 9, 'Return of the Obra Dinn'),
    (967, 28454, 9, 'The Case of the Golden Idol'),
    (968, 28454, 9, 'The Rise of the Golden Idol'),
    (969, 28454, 9, 'The Roottrees Are Dead'),
    (970, 28454, 9, 'Funeral For The Sun'),
    (971, 28454, 9, 'Chants of Sennaar'),
    (972, 28454, 9, "Heaven's Vault"),
    (973, 28454, 9, 'Animal Well'),
    (974, 28454, 9, 'Blue Prince'),
    (975, 28454, 9, 'Lorelei and the Laser Eyes'),
    (976, 28454, 9, 'Leap Year'),
    (977, 28454, 9, 'Void Stranger'),
    (978, 28454, 9, "Stephen's Sausage Roll"),
    (979, 28454, 9, "A Monster's Expedition"),
    (980, 28454, 9, 'Can of Wormholes'),
    (981, 28454, 9, 'Bonfire Peaks'),
    (982, 28454, 9, 'Recursed'),
    (983, 28454, 9, 'Gorogoa'),
    (984, 28454, 9, 'Framed'),
    (985, 28454, 9, 'Framed 2'),
    (986, 28454, 9, 'Storyteller'),
    (987, 28454, 9, 'Superhot: Mind Control Delete'),
    (988, 28454, 9, 'Metal: Hellsinger'),
    (989, 28454, 9, 'BPM: Bullets Per Minute'),
    (990, 28454, 9, 'Trombone Champ'),
    (991, 28454, 9, 'Katamari Damacy'),
    (992, 28454, 9, 'Donut County'),
    (993, 28454, 9, 'Untitled Goose Game'),
    (994, 28454, 9, 'I Am Bread'),
    (995, 28454, 9, 'Surgeon Simulator'),
    (996, 28454, 9, 'Octodad: Dadliest Catch'),
    (997, 28454, 9, 'Manual Samuel'),
    (998, 28454, 9, 'A Difficult Game About Climbing'),
    (999, 28454, 9, 'Chained Together'),
    (1000, 28454, 9, 'Keep Talking and Nobody Explodes'),
    (1001, 28454, 9, 'Spaceteam'),
    (1002, 28454, 9, 'Screencheat'),
    (1003, 28454, 9, 'SpyParty'),
    (1004, 28454, 9, 'Quantum League'),
    (1005, 28454, 9, 'Lemnis Gate'),
    (1006, 28454, 9, 'Achron'),
    (1007, 28454, 9, 'Shotgun King: The Final Checkmate'),
    (1008, 28454, 9, 'Pawnbarian'),
    (1009, 28454, 9, 'Luck Be a Landlord'),
    (1010, 28454, 9, 'Peglin'),
    (1011, 28454, 9, 'Ballionaire'),
    (1012, 28454, 9, 'Buckshot Roulette'),
    (1013, 28454, 9, "Liar's Bar"),
    (1014, 28454, 9, 'Lethal Company'),
    (1015, 28454, 9, 'Content Warning'),
    (1016, 28454, 9, 'Phasmophobia'),
    (1017, 28454, 9, 'Pacific Drive'),
    (1018, 28454, 9, 'Dredge'),
    (1019, 28454, 9, 'Strange Horticulture'),
    (1020, 28454, 9, 'Potion Craft: Alchemist Simulator'),
    (1021, 28454, 9, 'Unpacking'),
    (1022, 28454, 9, 'A Little to the Left'),
    (1023, 28454, 9, "Wilmot's Warehouse"),
    (1024, 28454, 9, 'Backpack Hero'),
    (1025, 28454, 9, 'Backpack Battles'),
    (1026, 28454, 9, 'Dome Keeper'),
    (1027, 28454, 9, 'Dave the Diver'),
    (1028, 28454, 9, 'Cult of the Lamb'),
    (1029, 28454, 9, 'Echo'),
    (1030, 28454, 9, 'Receiver'),
    (1031, 28454, 9, 'Receiver 2'),
    (1032, 28454, 9, 'Hellish Quart'),
    (1033, 28454, 9, 'Your Only Move Is HUSTLE'),
    (1034, 28454, 9, 'Divekick'),
    (1035, 28454, 9, 'Nidhogg 2'),
    (1036, 28454, 9, 'Samurai Gunn'),
    (1037, 28454, 9, 'Ultimate Chicken Horse'),
    (1038, 28454, 9, 'Move or Die'),
    (1039, 28454, 9, 'Pico Park'),
    (1040, 28454, 9, 'It Takes Two'),
    (1041, 28454, 9, 'Split Fiction'),
    (1042, 28454, 9, 'Brothers: A Tale of Two Sons'),
    (1043, 28454, 9, 'Death Stranding'),
    (1044, 28454, 9, 'Shadow of the Colossus'),
    (1045, 28454, 9, 'The Unfinished Swan'),
    (1046, 28454, 9, 'What Remains of Edith Finch'),
    (1047, 28454, 9, 'Echo Point Nova'),
    (1048, 28454, 9, 'Cruelty Squad'),
    (1049, 28454, 9, 'Sanabi'),
    (1050, 28454, 9, 'Carrion'),
    (1051, 28454, 9, 'Gravity Rush'),
    (1052, 28454, 9, 'Gravity Rush 2'),
    (1053, 28454, 9, 'Portal Reloaded'),
    (1054, 28454, 9, 'The Talos Principle'),
    (1055, 28454, 9, 'The Talos Principle 2'),
    (1056, 28454, 9, 'The Witness'),
    (1057, 28454, 9, 'Cocoon'),
    (1058, 28454, 9, 'Inside'),
    (1059, 28454, 9, 'Limbo'),
    (1060, 28454, 9, 'Slay the Princess'),
    (1061, 28454, 9, 'Disco Elysium'),
    (1062, 28454, 9, 'Citizen Sleeper'),
    (1063, 28454, 9, 'Pentiment'),
    (1064, 28454, 9, 'Norco'),
    (1065, 28454, 9, 'Kentucky Route Zero'),
    (1066, 28454, 9, '1000xResist'),
    (1067, 28454, 9, 'Signalis'),
    (1068, 28454, 9, 'Mouthwashing'),
    (1069, 28454, 9, 'Arctic Eggs'),
    (1070, 28454, 9, 'Shroom and Gloom'),
    (1071, 28454, 9, 'Order of the Sinking Star'),
    (1072, 28454, 9, 'Hungry Horrors'),
    (1073, 28454, 9, 'Heck Deck'),
    (1074, 28454, 9, 'Red Handed'),
    (1075, 28454, 9, 'Autoball'),
    (1076, 28455, 10, 'Guild Wars 1/2/3'),
    (1077, 28455, 10, 'baldurs gate'),
    (1078, 28455, 10, 'Neverwinter nights'),
    (1079, 28455, 10, 'Skyrim'),
    (1080, 28455, 10, 'games with popular or interesting  multiplayer mechanics'),
    (1081, 28455, 10, 'systems to allow multiplayer hosted by users or custom games and rooms'),
    (1082, 28455, 10, 'extensions'),
    (1083, 28455, 10, 'plugins'),
    (1084, 28455, 10, 'custom apps in the game'),
    (1085, 28455, 10, 'games that operate tactics over long time periods'),
    (1086, 28455, 10, 'guilds parties'),
    (1087, 28455, 10, 'mounts'),
    (1088, 28455, 10, 'pvp'),
    (1089, 28455, 10, 'player killers'),
    (1090, 28455, 10, 'hack//sign ghost in the shell'),
    (1091, 28455, 10, 'infinite dendogram'),
    (1092, 28455, 10, 'overgeared'),
    (1093, 28455, 10, "Darwin's game"),
    (1094, 28455, 10, 'overlord'),
    (1095, 28455, 10, 'a wild last boss appeared'),
    (1096, 28455, 10, 'bofuri'),
    (1097, 28455, 10, 'Shangri la frontier'),
    (1098, 28455, 10, 'starcraft'),
    (1099, 28455, 10, 'warcraft 3'),
    (1100, 28455, 10, 'leader of legends'),
    (1101, 28455, 10, 'trackmania especially'),
    (1102, 28455, 10, 'dota dota2'),
    (1103, 28455, 10, 'heroes of the Storm'),
    (1104, 28455, 10, 'Hytale'),
    (1105, 28455, 10, 'Trackmania Nations Forever'),
    (1106, 28455, 10, 'Trackmania 2'),
    (1107, 28455, 10, 'Warcraft III: Reforged'),
    (1108, 28455, 10, 'StarCraft II'),
    (1109, 28455, 10, 'DotA'),
    (1110, 28455, 10, 'Dota 2'),
    (1111, 28455, 10, 'League of Legends'),
    (1112, 28455, 10, 'Diablo II'),
    (1113, 28455, 10, 'Diablo II: Resurrected'),
    (1114, 28455, 10, 's&box'),
    (1115, 28455, 10, 'Resonite'),
    (1116, 28455, 10, 'NeosVR'),
    (1117, 28455, 10, 'ChilloutVR'),
    (1118, 28455, 10, 'Rec Room'),
    (1119, 28455, 10, 'Core'),
    (1120, 28455, 10, 'Overwatch 2'),
    (1121, 28455, 10, 'Halo Infinite'),
    (1122, 28455, 10, 'Halo: The Master Chief Collection'),
    (1123, 28455, 10, 'Counter-Strike 2'),
    (1124, 28455, 10, 'Counter-Strike: Source'),
    (1125, 28455, 10, 'Counter-Strike 1.6'),
    (1126, 28455, 10, 'Team Fortress 2'),
    (1127, 28455, 10, 'Quake Live'),
    (1128, 28455, 10, 'Quake III Arena'),
    (1129, 28455, 10, 'Unreal Tournament'),
    (1130, 28455, 10, 'Neverwinter Nights: Enhanced Edition'),
    (1131, 28455, 10, "Don't Starve Together"),
    (1132, 28455, 10, 'OpenSimulator'),
    (1133, 28455, 10, 'Tower Unite'),
    (1134, 28455, 10, 'Soldat'),
    (1135, 28455, 10, 'Soldat 2'),
    (1136, 28455, 10, 'Teeworlds'),
    (1137, 28455, 10, 'DDNet'),
    (1138, 28455, 10, 'Luanti'),
    (1139, 28455, 10, 'Wurm Unlimited'),
    (1140, 28455, 10, 'Farming Simulator 25'),
    (1141, 28455, 10, 'Tabletop Simulator'),
    (1142, 28455, 10, 'Super Mario Maker 2'),
    (1143, 28455, 10, 'LittleBigPlanet'),
    (1144, 28455, 10, '.hack//Infection'),
    (1145, 28455, 10, '.hack//G.U. Last Recode'),
    (1146, 28455, 10, 'Ghost in the Shell: Stand Alone Complex - First Assault Online'),
    (1147, 28455, 10, 'Sword Art Online: Hollow Realization'),
    (1148, 28455, 10, 'Sword Art Online: Fatal Bullet'),
    (1149, 28455, 10, 'Sword Art Online: Integral Factor'),
    (1150, 28455, 10, 'Sword Art Online: Alicization Lycoris'),
    (1151, 28455, 10, 'Sword Art Online: Fractured Daydream'),
    (1152, 28455, 10, 'Blue Protocol: Star Resonance'),
    (1153, 28455, 10, 'SoulWorker'),
    (1154, 28455, 10, 'Zenith: The Last City'),
    (1155, 28455, 10, 'OrbusVR: Reborn'),
    (1156, 28455, 10, 'A Township Tale'),
    (1157, 28455, 10, 'Granblue Fantasy: Relink'),
    (1158, 28455, 10, 'Monster Hunter: World'),
    (1159, 28455, 10, 'Monster Hunter Rise'),
    (1160, 28455, 10, 'Monster Hunter Wilds'),
    (1161, 28455, 10, 'God Eater 3'),
    (1162, 28455, 10, 'Mabinogi'),
    (1163, 28455, 10, 'Guild Wars'),
    (1164, 28455, 10, "Asheron's Call"),
    (1165, 28455, 10, 'Shadowbane'),
    (1166, 28455, 10, 'Warhammer Online: Return of Reckoning'),
    (1167, 28455, 10, 'TERA'),
    (1168, 28455, 10, 'Darkfall: Rise of Agon'),
    (1169, 28455, 10, 'Rift'),
    (1170, 28455, 10, 'Path of Exile'),
    (1171, 28455, 10, 'Path of Exile 2'),
    (1172, 28455, 10, 'Diablo IV'),
    (1173, 28455, 10, 'Last Epoch'),
    (1174, 28455, 10, 'Grim Dawn'),
    (1175, 28455, 10, 'Torchlight II'),
    (1176, 28455, 10, 'Elden Ring'),
    (1177, 28455, 10, 'Dark Souls III'),
    (1178, 28455, 10, 'Hunt: Showdown 1896'),
    (1179, 28455, 10, 'Eternal Return'),
    (1180, 28455, 10, 'Supervive'),
    (1181, 28455, 10, 'SMITE'),
    (1182, 28455, 10, 'SMITE 2'),
    (1183, 28455, 10, 'Predecessor'),
    (1184, 28455, 10, 'Deadlock'),
    (1185, 28455, 10, 'Cyberpunk 2077'),
    (1186, 28455, 10, 'Deus Ex'),
    (1187, 28455, 10, 'Shadowrun Returns'),
    (1188, 28455, 10, 'E.Y.E: Divine Cybermancy'),
    (1189, 28455, 10, 'Supremacy: World War 3'),
    (1190, 28455, 10, 'Iron Order 1919'),
    (1191, 28455, 10, 'Diplomacy'),
    (1192, 28455, 10, 'Dominions 6'),
    (1193, 28455, 10, 'Dominions 5'),
    (1194, 28455, 10, 'Solium Infernum'),
    (1195, 28455, 10, 'Frozen Synapse'),
    (1196, 28455, 10, 'Frozen Synapse 2'),
    (1197, 28455, 10, 'Old World'),
    (1198, 28455, 10, 'Field of Glory II'),
    (1199, 28455, 10, 'Hex of Steel'),
    (1200, 28455, 10, 'Wargroove'),
    (1201, 28455, 10, 'Wargroove 2'),
    (1202, 28455, 10, 'Advance Wars By Web'),
    (1203, 28455, 10, 'Axis & Allies 1942 Online'),
    (1204, 28455, 10, 'Warhammer 40,000: Battlesector'),
    (1205, 28455, 10, 'Astro Empires'),
    (1206, 28455, 10, 'Illyriad'),
    (1207, 28455, 10, 'Stronghold Kingdoms'),
    (1208, 28455, 10, 'The Bazaar'),
    (1209, 28455, 10, 'Super Auto Pets'),
    (1210, 28455, 10, 'Mechabellum'),
    (1211, 28455, 10, 'Death Stranding 2: On the Beach'),
    (1212, 28455, 10, 'Helldivers 2'),
    (1213, 28455, 10, 'return to Castle Wolfenstein'),
    (1214, 28455, 10, 'call of duty 4'),
)

# Complete verbatim Line-48 taxonomy extracted offline from #28438 Section 6 (199 tags).
# Format: (tag_id, verbatim_tag)
CANONICAL_TAGS: tuple[tuple[int, str], ...] = (
    (1, 'Falling-Sand'),
    (2, 'Pixel Physics'),
    (3, 'Voxel Physics'),
    (4, 'Soft-Body Physics'),
    (5, 'Rigid-Body Physics'),
    (6, 'Fluid Simulation'),
    (7, 'Destructible Environments'),
    (8, 'Ragdoll Physics'),
    (9, 'Ballistics Simulation'),
    (10, 'Orbital Mechanics'),
    (11, 'Thermodynamics'),
    (12, 'Cellular Automata'),
    (13, 'Particle Physics'),
    (14, 'Ecosystem Simulation'),
    (15, 'Emergent Simulation'),
    (16, 'Structural Engineering'),
    (17, 'Bridge Building'),
    (18, 'Vehicle Building'),
    (19, 'Contraption Building'),
    (20, 'Physics Sandbox'),
    (21, 'Gravity Manipulation'),
    (22, 'Non-Euclidean Geometry'),
    (23, '4D Space'),
    (24, 'Real Programming'),
    (25, 'Visual Programming'),
    (26, 'Assembly Programming'),
    (27, 'In-Game Scripting'),
    (28, 'Lua Scripting'),
    (29, 'C# Scripting'),
    (30, 'JavaScript Scripting'),
    (31, 'Circuit Design'),
    (32, 'Logic Gates'),
    (33, 'Computer Architecture'),
    (34, 'Hacking Simulation'),
    (35, 'Cybersecurity'),
    (36, 'Network Intrusion'),
    (37, 'Autonomous Bot Battles'),
    (38, 'AI Programming'),
    (39, 'Code-Golf'),
    (40, 'Automation'),
    (41, 'Factory Building'),
    (42, 'Logistics'),
    (43, 'Terminal / Command-Line Interface (CLI)'),
    (44, 'ASCII / ANSI Art'),
    (45, 'Retro OS / Desktop Simulation'),
    (46, 'Multi-Window Manipulation'),
    (47, 'Fourth-Wall Breaking'),
    (48, 'Meta-Fiction'),
    (49, 'Fantasy Console'),
    (50, 'Modding'),
    (51, 'User-Generated Content (UGC)'),
    (52, 'In-Game Plugins & Extensions'),
    (53, 'Custom Apps'),
    (54, 'Map & Track Editors'),
    (55, 'Custom Game Modes'),
    (56, 'Self-Hosted Servers'),
    (57, 'Dedicated Servers'),
    (58, 'Private Rooms'),
    (59, 'Peer-to-Peer (P2P) Multiplayer'),
    (60, 'Single-Shard MMO'),
    (61, 'Massive Player Counts'),
    (62, 'Large-Scale Warfare'),
    (63, 'Persistent World'),
    (64, 'Server Meshing'),
    (65, 'Sandbox MMO'),
    (66, 'Theme Park MMO'),
    (67, 'Full-Loot PvP'),
    (68, 'Open-World PvP'),
    (69, 'Player Killing (PK)'),
    (70, 'Extraction Shooter'),
    (71, 'Battle Royale'),
    (72, 'Social Sandbox'),
    (73, 'Virtual World'),
    (74, 'Metaverse'),
    (75, 'VRMMO'),
    (76, 'Social Deduction'),
    (77, 'Co-op'),
    (78, 'Asymmetric Multiplayer'),
    (79, 'Asynchronous Multiplayer'),
    (80, 'Play-by-Email (PBEM)'),
    (81, 'Tick-Based Strategy'),
    (82, 'Long-Term Strategy'),
    (83, 'Browser-Based MMO'),
    (84, 'Guilds & Clans'),
    (85, 'Parties & Raids'),
    (86, 'Mounts & Pets'),
    (87, 'Player-Driven Economy'),
    (88, 'Territory Control'),
    (89, 'Realm vs. Realm (RvR)'),
    (90, 'Faction Warfare'),
    (91, 'Espionage & Diplomacy'),
    (92, 'Permadeath'),
    (93, 'Hardcore Mode'),
    (94, 'Roguelike'),
    (95, 'Traditional Roguelike'),
    (96, 'Roguelite'),
    (97, 'Action Roguelike'),
    (98, 'Spell-Crafting / Wand Programming'),
    (99, 'Deckbuilder'),
    (100, 'Autobattler'),
    (101, 'Bullet Heaven / Survivors-like'),
    (102, 'Bullet Hell'),
    (103, 'Twin-Stick Shooter'),
    (104, 'First-Person Shooter (FPS)'),
    (105, 'Tactical Shooter'),
    (106, 'Movement Shooter'),
    (107, 'Boomer Shooter'),
    (108, 'Survival'),
    (109, 'Survival Crafting'),
    (110, 'Base Building'),
    (111, 'Colony Sim'),
    (112, 'City Builder'),
    (113, 'Grand Strategy'),
    (114, '4X'),
    (115, 'Real-Time Strategy (RTS)'),
    (116, 'Turn-Based Strategy (TBS)'),
    (117, 'Turn-Based Tactics'),
    (118, 'MOBA'),
    (119, 'Action RPG (ARPG)'),
    (120, 'Isometric ARPG'),
    (121, 'CRPG'),
    (122, 'MMORPG'),
    (123, 'Soulslike'),
    (124, 'Monster Hunting'),
    (125, 'Metroidvania'),
    (126, 'Platformer'),
    (127, 'Precision Platformer'),
    (128, 'Puzzle'),
    (129, 'Puzzle-Platformer'),
    (130, 'Detective / Deduction'),
    (131, 'Mystery'),
    (132, 'Narrative Adventure'),
    (133, 'Visual Novel'),
    (134, 'Interactive Fiction'),
    (135, 'Idle / Incremental'),
    (136, 'Clicker'),
    (137, 'Rhythm'),
    (138, 'Rhythm-Action'),
    (139, 'Fighting'),
    (140, 'Physics Fighter'),
    (141, 'Turn-Based Fighting'),
    (142, 'Racing'),
    (143, 'Arcade Racing'),
    (144, 'Time Attack'),
    (145, 'Ghost Racing'),
    (146, 'Sim Racing'),
    (147, 'Off-Road Sim'),
    (148, 'Space Sim'),
    (149, 'Flight Sim'),
    (150, 'Submarine Sim'),
    (151, 'Horror'),
    (152, 'Co-op Horror'),
    (153, 'Psychological Horror'),
    (154, 'Immersive Sim'),
    (155, 'Stealth'),
    (156, 'Tabletop / Board Game'),
    (157, 'Card Game'),
    (158, 'Party Game'),
    (159, 'Time Manipulation'),
    (160, 'Time Loop'),
    (161, 'Multiverse / 5D Strategy'),
    (162, 'Perspective Shifting'),
    (163, 'Forced Perspective'),
    (164, 'Photo-to-World Manipulation'),
    (165, 'Recursive Spaces'),
    (166, 'Language Deciphering'),
    (167, 'Text-Based'),
    (168, 'Diegetic UI'),
    (169, 'Manual Weapon Handling'),
    (170, 'Unconventional Controls'),
    (171, 'One-Hit Kill'),
    (172, 'Inventory Management'),
    (173, 'Backpack Organization'),
    (174, 'Cyberpunk'),
    (175, 'Sci-Fi'),
    (176, 'Space Opera'),
    (177, 'Hard Sci-Fi'),
    (178, 'Post-Apocalyptic'),
    (179, 'Dark Fantasy'),
    (180, 'High Fantasy'),
    (181, 'LitRPG'),
    (182, 'Isekai / Anime-Inspired'),
    (183, 'Lovecraftian / Cosmic Horror'),
    (184, 'Weird Fiction'),
    (185, 'Surreal'),
    (186, 'Minimalist'),
    (187, 'Retro / Lo-Fi'),
    (188, '1980s Classic Era'),
    (189, '1990s PC Classic Era'),
    (190, '2000s Web / Flash / Early MMO Era'),
    (191, '2010s Indie Boom'),
    (192, '2020s Modern Indie & Live Service'),
    (193, 'Virtual Reality (VR)'),
    (194, 'Cross-Platform'),
    (195, 'Indie'),
    (196, 'AAA'),
    (197, 'Free-to-Play'),
    (198, 'Open Source'),
    (199, 'Etc'),
)

# 148 Hardware/Platform Target Specifications for #28451 (Set 6/10, entries #646-#793).
# Format: entry_id -> (hardware_class, era, display, inputs, vm_adapters, roc_hosts, compat_issues, target_note)
HARDWARE_TARGET_SPECS: dict[int, tuple[str, str, str, str, tuple[str, ...], tuple[str, ...], tuple[str, ...], str]] = {
    646: ('handheld', '1980-1991 (LCD dedicated)', 'Segmented monochrome LCD (~4:3 / dual-screen)', 'D-pad or 2-4 directional/action buttons (2-6 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Fixed-segment LCD design constraint target: crisp 1-bit readability, 2-button arcade loop, instant restart.'),
    647: ('handheld', '1989 (4th-gen 8-bit)', '160x144 (10:9) 4-shade reflective DMG LCD', 'D-pad + A/B/Start/Select (8 inputs)', ('gb',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813', '#21467'), 'Native clean-room Zig WASM VM (`gb`) with APU audio + Launchpad virtual DMG controller.'),
    648: ('handheld', '1996 (4th-gen revision)', '160x144 (10:9) high-contrast monochrome LCD', 'D-pad + A/B/Start/Select (8 inputs)', ('gb',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Hardware revision of Game Boy; 100% software-compatible with `gb` VM profile.'),
    649: ('handheld', '1998 (4th-gen backlit)', '160x144 (10:9) EL-backlit monochrome LCD', 'D-pad + A/B/Start/Select (8 inputs)', ('gb',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Japan-only backlit DMG revision; 100% software-compatible with `gb` VM profile.'),
    650: ('handheld', '1998 (5th-gen 8-bit color)', '160x144 (10:9) 15-bit RGB reflective TFT', 'D-pad + A/B/Start/Select (8 inputs)', ('gbc', 'gb'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813', '#21467'), 'Native clean-room Zig WASM VM (`gbc`) with double-speed CPU, VRAM banks, color palettes, and DMG fallback.'),
    651: ('handheld', '2001 (6th-gen 32-bit ARM7)', '240x160 (3:2) 15-bit RGB TFT', 'D-pad + A/B/L/R/Start/Select (10 inputs)', ('gba', 'gb', 'gbc'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813', '#21467'), 'Native clean-room Zig WASM VM (`gba`) + backward-compatible `gb`/`gbc` cartridges.'),
    652: ('handheld', '2003 (6th-gen clamshell)', '240x160 (3:2) frontlit/backlit TFT clamshell', 'D-pad + A/B/L/R/Start/Select (10 inputs)', ('gba', 'gb', 'gbc'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Clamshell GBA revision; shares exact `gba` VM display/input profile.'),
    653: ('handheld', '2005 (6th-gen micro)', '240x160 (3:2) 2.0-inch backlit TFT', 'D-pad + A/B/L/R/Start/Select (10 inputs)', ('gba',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'GBA-only ultra-compact hardware (no DMG/GBC slot); maps directly to `gba` VM profile.'),
    654: ('handheld', '2004 (7th-gen dual-screen)', 'Dual 256x192 (4:3) TFT + bottom resistive touch + mic', 'D-pad + ABXY/L/R/Start/Select + stylus (12 inputs + touch)', ('gba',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Dual-screen touch ergonomics target; Slot-2 GBA compatibility maps to `gba` VM; DS native core future backlog.'),
    655: ('handheld', '2006 (7th-gen revision)', 'Dual 256x192 (4:3) brighter TFT + touch', 'D-pad + ABXY/L/R/Start/Select + stylus (12 inputs + touch)', ('gba',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Slimmer Nintendo DS revision retaining GBA Slot-2 (`gba` VM) and dual-screen 4:3 layout.'),
    656: ('handheld', '2008 (7th-gen revision)', 'Dual 256x192 (4:3) TFT + touch + cameras (no GBA slot)', 'D-pad + ABXY/L/R/Start/Select + stylus (12 inputs + touch)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'DSi-enhanced ARM9/RAM target; maps to dual-pane touch layout in `roc-web-wasm`.'),
    657: ('handheld', '2011 (8th-gen stereoscopic)', '400x240 (5:3) autostereoscopic top + 320x240 (4:3) touch bottom', 'Circle Pad + D-pad + ABXY/L/R/Start/Select/Home (13+ inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Dual-aspect 5:3 + 4:3 handheld target; informs compact HUD + touch-subscreen ergonomics.'),
    658: ('handheld', '2014 (8th-gen XL revision)', '400x240 (5:3) 4.88-inch top + 320x240 (4:3) touch bottom', 'Circle Pad + C-Stick + D-pad + ABXY/L/R/ZL/ZR/Start/Select (16+ inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Expanded shoulder (ZL/ZR) and C-Stick target; maps cleanly to standard Web Gamepad bindings.'),
    659: ('handheld', '2013 (8th-gen 2D slab)', '400x240 (5:3) 2D top + 320x240 (4:3) touch bottom', 'Circle Pad + D-pad + ABXY/L/R/Start/Select (13+ inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Flat non-clamshell 2D 3DS profile; shares 3DS display/input constraints.'),
    660: ('handheld', '2017 (8th-gen 2D clamshell)', '400x240 (5:3) 2D XL top + 320x240 (4:3) touch bottom', 'Circle Pad + C-Stick + D-pad + ABXY/L/R/ZL/ZR (16+ inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Clamshell New 3DS control set without 3D slider; maps to dual-pane touch + standard gamepad.'),
    661: ('hybrid-console', '2017 (8th/9th-gen hybrid)', '1280x720 (16:9) 6.2-inch touch / 1080p docked', 'Dual analog + D-pad/buttons + ABXY/L/R/ZL/ZR/SL/SR/+/- (18+ inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Primary modern 16:9 hybrid target: seamless handheld/docked scaling, split Joy-Con 2P & full gamepad profiles.'),
    662: ('handheld', '2019 (8th/9th-gen handheld-only)', '1280x720 (16:9) 5.5-inch touch LCD', 'Dual analog + true D-pad + ABXY/L/R/ZL/ZR/+/- (16+ inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Dedicated handheld 720p target with true D-pad; validates readable UI at 5.5-inch 16:9.'),
    663: ('hybrid-console', '2021 (8th/9th-gen OLED)', '1280x720 (16:9) 7.0-inch OLED touch / 1080p docked', 'Dual analog + ABXY/L/R/ZL/ZR/+/- (18+ inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'High-contrast OLED hybrid target; validates dark-theme Super/Launchpad readability without burn-in clutter.'),
    664: ('handheld', '1990 (4th-gen 8-bit)', '160x144 (10:9) backlit 12-bit color LCD', 'D-pad + 1/2/Start (7 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Z80 + SMS VDP portable profile; same 160x144 viewport constraints as Game Boy.'),
    665: ('handheld', '1995 (4th-gen 16-bit portable)', '320x224 (~4:3) backlit TFT Genesis portable', 'D-pad + A/B/C/X/Y/Z/Mode/Start (12 inputs)', ('genesis',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Portable Sega Genesis hardware; maps directly to our clean-room Zig WASM `genesis` VM.'),
    666: ('handheld', '1989 (4th-gen 16-bit)', '160x102 (~16:10) backlit color LCD (reversible)', 'D-pad + A/B/Opt1/Opt2/Pause (9 inputs, ambidextrous flip)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Hardware-scaling widescreen retro handheld; inspires horizontal/TATE flip ergonomics.'),
    667: ('handheld', '1990 (4th-gen 16-bit portable)', '256x239 (~4:3) backlit active-matrix LCD', 'D-pad + I/II/Select/Run + turbo switches (8 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Portable TurboGrafx-16 / PC Engine HuCard hardware; 2-button + turbo arcade shmup target.'),
    668: ('handheld', '1998 (5th-gen 16-bit mono)', '160x152 (~1:1) monochrome LCD', '8-way microswitch clicky thumbstick + A/B/Option (7 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Microswitch-stick square-ish viewport target; ideal for crisp 2-button fighting and puzzle games.'),
    669: ('handheld', '1999 (5th-gen 16-bit color)', '160x152 (~1:1) 146-color reflective TFT', '8-way microswitch thumbstick + A/B/Option (7 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Color revision of Neo Geo Pocket; validates tight 2-button fighting/arcade UI at ~1:1 aspect.'),
    670: ('handheld', '1999 (5th-gen 16-bit mono)', '224x144 (~14:9) monochrome LCD (portrait & landscape)', 'X1-X4 + Y1-Y4 + A/B/Start (11 inputs, dual orientation)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Dual-orientation horizontal/vertical handheld; informs TATE/portrait Roc arcade modes.'),
    671: ('handheld', '2000 (5th-gen 16-bit color)', '224x144 (~14:9) 241-color STN LCD', 'X1-X4 + Y1-Y4 + A/B/Start (11 inputs, dual orientation)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Color WonderSwan target with native vertical/horizontal rotation ergonomics.'),
    672: ('handheld', '2002 (5th-gen TFT revision)', '224x144 (~14:9) high-contrast TFT LCD', 'X1-X4 + Y1-Y4 + A/B/Start (11 inputs, dual orientation)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Final TFT WonderSwan hardware; shares WonderSwan Color display and dual-orientation inputs.'),
    673: ('handheld', '2004 (7th-gen 32-bit MIPS)', '480x272 (16:9) 4.3-inch backlit TFT', 'Analog nub + D-pad + 4 face/L/R/Start/Select/Home (14 inputs)', ('psx',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Classic 16:9 portable profile; built-in PS1 Classics compatibility aligns with our `psx` VM.'),
    674: ('handheld', '2009 (7th-gen digital slider)', '480x272 (16:9) 3.8-inch slider TFT', 'Analog nub + D-pad + 4 face/L/R/Start/Select (14 inputs)', ('psx',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Compact all-digital PSP slider; aligns with `psx` VM + compact 16:9 portable layout.'),
    675: ('handheld', '2011 (8th-gen ARM quad-core)', '960x544 (16:9) 5.0-inch OLED/LCD + front/rear touch', 'Dual analog + D-pad + 4 face/L/R/Start/Select (16+ inputs)', ('psx',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'High-DPI 16:9 dual-analog + touch handheld; PS1 Classics align with `psx` VM.'),
    676: ('handheld', '2003 (Symbian S60 phone/handheld)', '176x208 (~5:6 portrait) 12-bit color TFT', '5-way D-pad + 12-key numeric keypad (17 inputs)', (), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Narrow portrait keypad profile; informs mobile-portrait + numeric-hotkey `roc-stdio`/`roc-html` parity.'),
    677: ('handheld', '1997 (5th-gen touch mono)', '200x160 (5:4) 4-shade monochrome + resistive touch', 'D-pad + A/B/C/D/Pause + stylus (10 inputs + touch)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Early touch+D-pad monochrome handheld profile; minimal 4-shade contrast test target.'),
    678: ('handheld', '2005 (WinCE ARM9 handheld)', '320x240 (4:3) 2.8-inch TFT', 'D-pad + 4 face + L/R + 5 utility buttons (15 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), '4:3 320x240 ARM handheld profile with GPS/multimedia form factor.'),
    679: ('handheld', '2003 (Palm OS 5 handheld)', '480x320 (3:2) 3.8-inch HVGA + touch', 'Analog stick + 4 face + L/R + Function (11 inputs + touch)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), '3:2 HVGA touch+analog handheld profile; mirrors modern 3:2 pocket ergonomics.'),
    680: ('linux-handheld', '2001 (Open homebrew ARM9)', '320x240 (4:3) 3.5-inch TFT', '8-way stick + A/B/L/R/Start/Select (10 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Pioneering open-homebrew handheld; historical precursor to open-source Roc/WASM portable runtimes.'),
    681: ('linux-handheld', '2005 (Open Linux ARM9)', '320x240 (4:3) 3.5-inch backlit TFT', 'Stick/D-pad + ABXY/L/R/Start/Select (12 inputs)', (), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Open Linux homebrew handheld; native ARM Linux `roc-stdio`/`roc-world` terminal & framebuffer lineage.'),
    682: ('linux-handheld', '2010 (Open Linux UMPC handheld)', '800x480 (5:3) touch + full QWERTY keyboard', 'Dual analog nubs + D-pad + ABXY/L/R + QWERTY (60+ inputs)', (), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Full Linux handheld with physical keyboard: runs all 8 Roc hosts (`program`, `stdio`, `web`, `ssh`, `telnet`) natively.'),
    683: ('handheld', '2022 (Boutique 1-bit handheld)', '400x240 (5:3) 1-bit reflective sharp memory LCD', 'D-pad + A/B + analog crank + Menu/Lock (8 inputs + rotary crank)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), '1-bit monochrome + rotary crank profile; validates monochrome readability and single-axis analog input mapping.'),
    684: ('pc-handheld', '2022 (SteamOS Linux x86_64)', '1280x800 (16:10) 7.0-inch 60Hz IPS touch', 'Dual analog + dual trackpads + D-pad + ABXY/L1-L5/R1-R5 + gyro (24+ inputs)', ('wasm4', 'microw8', 'chip8', 'superchip', 'xochip', 'tic80', 'pico8', 'liko12', 'pyxel', 'lowres-nx', 'uxn', 'vircon32', 'zzt', 'makecode-arcade', 'zmachine', 'glulx', 'nes', 'gb', 'gbc', 'gba', 'dos', 'snes', 'genesis', 'psx', 'n64'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437', '#21467'), 'Tier-1 primary Linux x86_64 target: runs native Roc `program`/`stdio`/`web` AND all 25 Launchpad VMs at 60fps.'),
    685: ('pc-handheld', '2023 (SteamOS Linux x86_64 OLED)', '1280x800 (16:10) 7.4-inch 90Hz HDR OLED touch', 'Dual analog + dual trackpads + D-pad + ABXY/L1-L5/R1-R5 + gyro (24+ inputs)', ('wasm4', 'microw8', 'chip8', 'superchip', 'xochip', 'tic80', 'pico8', 'liko12', 'pyxel', 'lowres-nx', 'uxn', 'vircon32', 'zzt', 'makecode-arcade', 'zmachine', 'glulx', 'nes', 'gb', 'gbc', 'gba', 'dos', 'snes', 'genesis', 'psx', 'n64'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437', '#21467'), 'Tier-1 OLED Linux handheld target: native 8-platform Roc hosts + all 25 VMs with 90Hz smooth frame pacing.'),
    686: ('pc-handheld', '2023 (Windows/Linux x86_64)', '1920x1080 (16:9) 7.0-inch 120Hz VRR IPS touch', 'Dual analog + D-pad + ABXY/LB/RB/LT/RT/M1/M2 (18 inputs)', ('dos', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), '1080p 120Hz x86 PC handheld: runs Launchpad `roc-web-wasm` PWA, native Roc hosts, and all 25 VMs.'),
    687: ('pc-handheld', '2024 (Windows/Linux x86_64)', '1920x1080 (16:9) 7.0-inch 120Hz VRR IPS touch (24GB RAM)', 'Dual analog + D-pad + ABXY/LB/RB/LT/RT/M1/M2 (18 inputs)', ('dos', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Upgraded battery/RAM x86 handheld; full 8-platform Roc + 25-VM Web Gamepad support.'),
    688: ('pc-handheld', '2025 (Windows/Xbox x86_64)', '1920x1080 (16:9) 7.0-inch 120Hz VRR touch', 'Xbox-ergonomic grips + dual analog + D-pad + ABXY/LB/RB/LT/RT/back paddles (18 inputs)', ('dos', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Xbox-styled Windows handheld; full browser PWA + native x86_64 Roc + 25-VM Gamepad API compatibility.'),
    689: ('pc-handheld', '2025 (Windows/Xbox x86_64 Z2E)', '1920x1080 (16:9) 7.0-inch 120Hz VRR touch', 'Xbox-ergonomic grips + impulse triggers + dual analog + D-pad + ABXY/back paddles (18 inputs)', ('dos', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Flagship Xbox Ally variant; full x86_64 Roc + 25-VM Web/native runtime target.'),
    690: ('pc-handheld', '2023 (Windows/Linux x86_64)', '2560x1600 (16:10) 8.8-inch 144Hz IPS touch', 'Detachable controllers + FPS mouse mode + trackpad + dual analog + 6 back buttons (24+ inputs)', ('dos', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'High-DPI 1600p tablet/handheld with FPS mouse mode; ideal for pointer-heavy DOS/strategy Roc apps.'),
    691: ('pc-handheld', '2025 (SteamOS/Windows x86_64)', '1920x1200 (16:10) 8.0-inch 120Hz VRR touch', 'Integrated dual analog + D-pad + ABXY/LB/RB/LT/RT + mini trackpad (18 inputs)', ('dos', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Official SteamOS-powered 16:10 handheld; full native Linux Roc + all 25 VMs.'),
    692: ('pc-handheld', '2024 (Windows/Linux x86_64 Intel)', '1920x1080 (16:9) 7.0-inch 120Hz VRR IPS touch', 'Hall-effect dual analog + D-pad + ABXY/LB/RB/LT/RT/M1/M2 (18 inputs)', ('dos', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Intel Core Ultra x86 handheld; full Launchpad PWA, native Roc, and 25-VM Web Gamepad support.'),
    693: ('pc-handheld', '2025 (Windows/Linux x86_64)', '1920x1200 (16:10) 8.0-inch+ IPS touch', 'Dual analog + D-pad + ABXY/LB/RB/LT/RT + paddles (18 inputs)', ('dos', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Large-screen x86 PC gaming handheld; full Launchpad PWA, native Roc, and 25-VM support.'),
    694: ('pc-handheld', '2016 (Windows/Linux UMPC)', '1280x720 (16:9) 5.5-inch touch clamshell', 'Dual analog + D-pad + ABXY/L1-L3/R1-R3 + physical QWERTY (70+ inputs)', ('dos', 'zmachine', 'glulx', 'zzt', 'pico8', 'tic80', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Pocket x86 UMPC with physical keyboard: ideal for text-adventure (`zmachine`/`glulx`), `zzt`, `dos`, and `roc-stdio`.'),
    695: ('pc-handheld', '2018 (Windows/Linux UMPC)', '1280x720 (16:9) 6.0-inch touch clamshell', 'Dual analog + D-pad + ABXY/L1-L3/R1-R3 + physical QWERTY (70+ inputs)', ('dos', 'zmachine', 'glulx', 'zzt', 'pico8', 'tic80', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Clamshell x86 keyboard handheld; native 8-platform Roc + keyboard-first VM showcase.'),
    696: ('pc-handheld', '2021 (Windows/Linux slider UMPC)', '1280x720 (16:9) 5.5-inch slider touch', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 + slide-out touch QWERTY', ('dos', 'zmachine', 'glulx', 'zzt', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Slider x86 PC handheld; full native Roc + 25-VM support.'),
    697: ('pc-handheld', '2023 (Windows/Linux slider UMPC)', '1920x1080 (16:9) 6.0-inch slider touch', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 + optical mouse + physical QWERTY', ('dos', 'zmachine', 'glulx', 'zzt', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'PSP-inspired 1080p x86 slider with physical keyboard + optical nub; full Roc + 25-VM target.'),
    698: ('pc-handheld', '2023 (Windows/Linux clamshell UMPC)', '1920x1080 (16:9) 7.0-inch 120Hz VRR clamshell', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 + trackpad + physical QWERTY', ('dos', 'zmachine', 'glulx', 'zzt', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Pocketable 7-inch clamshell x86 handheld; full 8-platform Roc + keyboard/gamepad 25-VM target.'),
    699: ('pc-handheld', '2022 (Windows/Linux 10-inch UMPC)', '2560x1600 (16:10) 10.1-inch touch clamshell', 'Full laptop QWERTY + trackpad + covered dual analog/D-pad/ABXY/triggers', ('dos', 'zmachine', 'glulx', 'zzt', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Mini-laptop/handheld hybrid; ideal for Roc app development, Warehouse admin, and all 25 VMs.'),
    700: ('android-handheld', '2015 (Android clamshell)', '1280x720 (16:9) 5.0-inch IPS touch clamshell', 'Dual analog + D-pad + ABXY/L1-L3/R1-R3 (16 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Classic Android retro clamshell; runs Launchpad `roc-web-wasm` PWA and browser VMs.'),
    701: ('android-handheld', '2024 (Android 3:2 micro)', '960x640 (3:2) 3.5-inch IPS (4x integer GBA)', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('gba', 'gb', 'gbc', 'nes', 'snes', 'genesis', 'psx'), ('roc-web-wasm', 'roc-html'), ('#28451', '#31813'), 'Exact 4x integer GBA aspect ratio (3:2) Android handheld; ideal for `gba` VM + compact `roc-web-wasm`.'),
    702: ('android-handheld', '2025 (Android 4:3 compact)', '1280x960 (4:3) compact IPS touch', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'snes', 'genesis', 'psx', 'n64', 'gb', 'gbc', 'gba'), ('roc-web-wasm', 'roc-html'), ('#28451', '#31813'), 'Compact 4:3 Android handheld; integer-friendly viewport for classic console VMs and Launchpad PWA.'),
    703: ('android-handheld', '2025 (Android dual-screen)', 'Dual-screen clamshell (16:9 main OLED + 4:3 secondary touch)', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 + dual touch (16+ inputs)', ('nes', 'snes', 'genesis', 'gb', 'gbc', 'gba', 'psx', 'n64', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Dual-screen Android clamshell; supports simultaneous gameplay + debugger/leaderboard pane in Launchpad PWA.'),
    704: ('pc-handheld', '2024 (Windows x86_64 dual-screen)', '7.0-inch 1080p 120Hz main + 3.5-inch 960x640 touch bottom', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 + dual touch (18 inputs)', ('dos', 'nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Dual-screen x86 Windows clamshell; native 8-platform Roc + 25 VMs with dedicated second-screen debugger/HUD.'),
    705: ('android-handheld', '2023 (Android Snapdragon 8 Gen 2)', '1920x1080 (16:9) 6.0-inch IPS touch', 'Hall dual analog + D-pad + ABXY/L1-L2/R1-R2/M1/M2 (18 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'dos', 'pico8', 'tic80', 'wasm4'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'High-performance Android handheld; runs all 25 browser WASM VMs and Launchpad PWA smoothly.'),
    706: ('android-handheld', '2024 (Android Mini-LED)', '1920x1080 (16:9) 5.0-inch Mini-LED touch', 'Hall dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Vita-sized high-brightness Mini-LED Android handheld; full browser PWA + Web Gamepad support.'),
    707: ('android-handheld', '2024 (Android 7-inch OLED)', '1920x1080 (16:9) 7.0-inch 120Hz OLED touch', 'Hall dual analog + D-pad + ABXY/L1-L2/R1-R2/M1/M2 (18 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'dos', 'pico8', 'tic80', 'wasm4'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Large 120Hz OLED Android handheld; premier Android target for Launchpad, Super Warehouse, and 25 VMs.'),
    708: ('android-handheld', '2025 (Android flagship OLED)', '1920x1080+ (16:9) 7.0-inch 120Hz+ OLED touch', 'Hall dual analog + D-pad + ABXY/L1-L2/R1-R2/M1/M2 (18 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'dos', 'pico8', 'tic80', 'wasm4'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Next-gen AYN Portal Android handheld; full browser PWA + Web Gamepad + 25-VM support.'),
    709: ('android-handheld', '2025 (Android dual-screen/flagship)', '16:9 high-refresh OLED touch handheld', 'Hall dual analog + D-pad + ABXY/L1-L2/R1-R2 (16+ inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'AYN Thor Android handheld; runs Launchpad `roc-web-wasm` PWA and all browser WASM VMs.'),
    710: ('android-handheld', '2024 (Android Dimensity 1100)', '1334x750 (16:9) 4.7-inch IPS touch', 'Hall dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Mid-tier 16:9 Android retro handheld; full Launchpad PWA + Web Gamepad support.'),
    711: ('android-handheld', '2024 (Android/Linux dual-boot)', '1920x1080 (16:9) 5.5-inch AMOLED touch', 'Hall dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'dos', 'pico8', 'tic80', 'wasm4'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Dual-boot Android + ARM64 Linux AMOLED handheld; supports Launchpad PWA and native ARM Linux Roc hosts.'),
    712: ('android-handheld', '2025 (Android/Linux next-gen)', '1920x1080 (16:9) 5.5-inch+ AMOLED touch', 'Hall dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'dos', 'pico8', 'tic80', 'wasm4'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Next-gen Retroid Pocket Android/Linux handheld; full PWA + Web Gamepad + 25-VM support.'),
    713: ('android-handheld', '2025 (Android vertical OLED)', '1240x1080 (~8:7 / 1:1) 3.92-inch vertical AMOLED touch', 'D-pad + ABXY (or 6-button) + L1-L2/R1-R2 (12-14 inputs, no analog)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'pico8', 'tic80', 'chip8'), ('roc-web-wasm', 'roc-html'), ('#28451', '#31813'), 'Vertical Game Boy-inspired AMOLED Android handheld; validates D-pad-only and 8:7/1:1 integer scaling.'),
    714: ('android-handheld', '2025 (Android/Linux 4:3 OLED)', '1240x1080 (~8:7/4:3) 3.92-inch AMOLED touch', 'Hall dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('gb', 'gbc', 'nes', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'Pocket 4:3/8:7 OLED Android/Linux handheld; great integer scaling for 8-bit/16-bit VMs and Launchpad PWA.'),
    715: ('android-handheld', '2025 (Android/Linux clamshell)', '1920x1080 (16:9) 5.5-inch AMOLED clamshell touch', 'Hall dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#28437'), 'Clamshell AMOLED Android/Linux handheld; full Launchpad PWA + Web Gamepad + 25-VM support.'),
    716: ('android-handheld', '2025 (Android handheld)', '16:9 high-DPI touch display', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Retroid Pocket Nova handheld target; runs Launchpad `roc-web-wasm` PWA and browser WASM VMs.'),
    717: ('android-handheld', '2025 (Android dual-screen handheld)', 'Dual-screen touch display (main + companion screen)', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Retroid Pocket Duo dual-screen handheld; supports main playfield + companion debugger/leaderboard view.'),
    718: ('linux-handheld', '2022 (Linux ARM budget vertical)', '640x480 (4:3) 3.5-inch IPS (no touch)', 'D-pad + ABXY/L1-L2/R1-R2/Start/Select/Menu (13 inputs, no analog)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'chip8', 'pico8'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Baseline 4:3 640x480 Linux retro handheld: zero-touch, D-pad-only navigation constraint check.'),
    719: ('linux-handheld', '2023 (Linux ARM H700 Wi-Fi)', '640x480 (4:3) 3.5-inch IPS (no touch)', 'D-pad + ABXY/L1-L2/R1-R2/Start/Select/Menu (13 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'Wi-Fi-equipped 4:3 Linux H700 handheld; supports PortMaster/Linux Roc binaries and retro VMs.'),
    720: ('linux-handheld', '2025 (Linux ARM H700 dual-stick)', '640x480 (4:3) 3.5-inch IPS (no touch)', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2/Start/Select/Menu (17 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'Dual-stick vertical 4:3 Linux H700 handheld; adds analog sticks for `n64`/`psx` and twin-stick Roc games.'),
    721: ('linux-handheld', '2024 (Linux ARM H700 clamshell)', '640x480 (4:3) 3.5-inch IPS clamshell', 'D-pad + ABXY/L1-L2/R1-R2/Start/Select/Menu (13 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'GBA SP-style 4:3 Linux clamshell; D-pad-first layout for `gb`/`gbc`/`gba`/`snes` and Roc arcade games.'),
    722: ('linux-handheld', '2025 (Linux ARM H700 3:2 clamshell)', '720x480 (3:2) 3.4-inch IPS clamshell (3x integer GBA)', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2/Start/Select/Menu (17 inputs)', ('gba', 'gb', 'gbc', 'nes', 'snes', 'genesis', 'psx', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'Exact 3x integer GBA clamshell (`720x480`); ideal portable showcase for `gba` VM.'),
    723: ('linux-handheld', '2024 (Linux ARM H700 micro)', '640x480 (4:3) 2.8-inch IPS micro', 'D-pad + ABXY/L1-L2/R1-R2/Start/Select/Menu (13 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'chip8', 'pico8'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Ultra-pocketable 2.8-inch 4:3 Linux handheld; enforces compact readable typography at small physical size.'),
    724: ('android-handheld', '2024 (Android 1:1 square)', '720x720 (1:1) 3.95-inch IPS touch', 'Hall dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('gb', 'gbc', 'nes', 'snes', 'pico8', 'tic80', 'wasm4', 'chip8'), ('roc-web-wasm', 'roc-html'), ('#28451', '#31813'), '1:1 square 720x720 Android handheld; ideal for `pico8` (128x128), `wasm4` (160x160), `gb`/`gbc`, and TATE shmups.'),
    725: ('linux-handheld', '2024 (Linux ARM H700 1:1 square)', '720x720 (1:1) 3.95-inch IPS (no touch)', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2/Start/Select (17 inputs)', ('gb', 'gbc', 'nes', 'snes', 'pico8', 'tic80', 'wasm4', 'chip8'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), '1:1 Linux square handheld; native fantasy-console (`pico8`/`wasm4`) and vertical-arcade layout target.'),
    726: ('android-handheld', '2025 (Android 4:3 horizontal)', '1280x960 (4:3) 4.7-inch 120Hz IPS touch', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'snes', 'genesis', 'psx', 'n64', 'gb', 'gbc', 'gba', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html'), ('#28451', '#31813'), '120Hz 4:3 horizontal Android handheld; crisp 4:3 scaling for retro VMs and Launchpad PWA.'),
    727: ('android-handheld', '2025 (Android 4:3 metal)', '1280x960 (4:3) 4.7-inch 120Hz metal-shell IPS touch', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'snes', 'genesis', 'psx', 'n64', 'gb', 'gbc', 'gba', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html'), ('#28451', '#31813'), 'CNC-metal 120Hz 4:3 Android handheld; shares RG476H display/input/PWA profile.'),
    728: ('android-handheld', '2025 (Android slider)', '1280x960 (4:3) 4.7-inch 120Hz slide-out touch', 'Slide-out dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'snes', 'genesis', 'psx', 'n64', 'gb', 'gbc', 'gba', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html'), ('#28451', '#31813'), 'PSP Go-inspired 4:3 Android slider; supports touch-only closed mode + full gamepad slide-out in Launchpad PWA.'),
    729: ('android-handheld', '2025 (Android rotating-screen)', 'Rotatable 4:3 / TATE portrait-landscape touch display', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'snes', 'genesis', 'psx', 'gb', 'gbc', 'gba', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html'), ('#28451', '#31813'), 'Rotating-screen handheld validating live portrait/landscape orientation reflow in Launchpad and Roc apps.'),
    730: ('android-handheld', '2025 (Android dual-screen)', 'Dual 4:3 touch displays (clamshell)', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 + dual touch (16 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'n64'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Dual-screen Android retro clamshell; matches DS/dual-pane Launchpad layout.'),
    731: ('android-handheld', '2025 (Android dual-screen)', 'Dual-display clamshell with touch support', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 + touch (16 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'n64'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Dual-display Anbernic handheld; shares dual-pane touch + gamepad PWA profile.'),
    732: ('linux-handheld', '2022 (Linux ARM ultra-compact)', '640x480 (4:3) 2.8-inch IPS (no Wi-Fi, no analog)', 'D-pad + ABXY/L1-L2/R1-R2/Start/Select/Menu (13 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'pico8', 'chip8'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Iconic offline 2.8-inch 4:3 Linux handheld: validates offline-first gameplay & D-pad-only controls.'),
    733: ('linux-handheld', '2023 (Linux ARM Wi-Fi vertical)', '640x480 (4:3) 3.5-inch IPS (Wi-Fi, no analog)', 'D-pad + ABXY/L1-L2/R1-R2/Start/Select/Menu (13 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'pico8', 'chip8'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'Wi-Fi-enabled 3.5-inch 4:3 Linux handheld (OnionOS); supports retro VMs and terminal/SSH Roc hosts.'),
    734: ('linux-handheld', '2024 (Linux ARM micro horizontal)', '640x480 (4:3) 2.8-inch IPS horizontal (Wi-Fi)', 'Single analog + D-pad + ABXY/L1-L2/R1-R2 (15 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'pico8', 'chip8'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'Micro horizontal 4:3 Linux handheld with single analog stick; compact control test target.'),
    735: ('linux-handheld', '2025 (Linux ARM clamshell)', '640x480 (4:3) 3.5-inch IPS clamshell (Wi-Fi)', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2/Start/Select/Menu (17 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'Dual-stick Linux clamshell handheld; supports PortMaster Linux binaries and retro VMs.'),
    736: ('linux-handheld', '2023 (Linux ARM 16:9)', '1280x720 (16:9) 4.96-inch IPS (Wi-Fi)', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2/Start/Select/Menu (17 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80', 'wasm4'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), '720p 16:9 Linux ARM64 handheld (PortMaster); ideal lightweight Linux target for Roc `stdio`/`program` & VMs.'),
    737: ('linux-handheld', '2024 (Linux ARM hi-DPI vertical)', '1024x768 (4:3) 3.2-inch high-DPI IPS (Wi-Fi)', 'D-pad + ABXY/L1-L2/R1-R2/F1/F2/Start/Select/Menu (15 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'pico8', 'tic80', 'chip8'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'Ultra-sharp 1024x768 4:3 pocket Linux handheld; crisp pixel-art integer scaling target.'),
    738: ('linux-handheld', '2025 (Linux ARM vertical pro)', '1024x768+ (4:3) hi-DPI vertical IPS (Wi-Fi)', 'D-pad + ABXY/L1-L2/R1-R2/F1/F2 (15+ inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'pico8', 'tic80', 'chip8'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'Upgraded TrimUI Brick Linux handheld; shares hi-DPI 4:3 vertical profile.'),
    739: ('linux-handheld', '2025 (Linux ARM CNC metal)', '1024x768 (4:3) 3.2-inch metal-chassis IPS (Wi-Fi)', 'D-pad + ABXY/L1-L2/R1-R2/F1/F2/Start/Select/Menu (15 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'pico8', 'tic80', 'chip8'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'CNC-aluminum TrimUI Brick Hammer revision; identical 1024x768 4:3 Linux software profile.'),
    740: ('fpga-handheld', '2021 (Dual-FPGA openFPGA)', '1600x1440 (10:9) 3.5-inch LTPS LCD (10x GB integer)', 'D-pad + ABXY/L/R/Start/Select/Home (11 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Hardware-accurate FPGA handheld (openFPGA): directly mirrors our `gb`/`gbc`/`gba`/`nes`/`snes`/`genesis` VMs.'),
    741: ('fpga-handheld', '2024 (Dedicated GBC FPGA)', '160x144 (10:9) pixel-exact custom backlit IPS', 'D-pad + A/B/Start/Select/Menu (9 inputs)', ('gb', 'gbc'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), '1:1 pixel-accurate Game Boy / GBC FPGA handheld; direct hardware counterpart to our `gb` and `gbc` VMs.'),
    742: ('linux-handheld', '2024 (Cartridge retro handheld)', '800x480 (16:9) 4.3-inch IPS + TATE vertical buttons', 'D-pad + ABXY/L1-L2/R1-R2 + TATE A/B (14 inputs)', ('nes', 'snes', 'genesis', 'gb', 'gbc', 'gba', 'psx'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Physical-cartridge retro handheld with dedicated TATE vertical shmup mode; inspires cartridge UX.'),
    743: ('linux-handheld', '2023 (Vertical cartridge handheld)', '320x240 (4:3) 2.8-inch IPS vertical', 'D-pad + ABXY/L1-L2/R1-R2/Start/Select/Menu (13 inputs)', ('nes', 'snes', 'genesis', 'gb', 'gbc'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Pocket Evercade-compatible 320x240 vertical handheld; validates low-res 4:3 arcade clarity.'),
    744: ('android-handheld', '2025 (Android vertical/DS)', '480x800 (3:5 portrait) 4.0-inch IPS touch', 'Single stick + D-pad + ABXY/L1-L2/R1-R2 + touch (15 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Tall portrait Android handheld built for dual-screen DS and vertical TATE arcade cabinets.'),
    745: ('android-handheld', '2025 (Android 3:2 dual-orientation)', '960x640 (3:2) 3.5-inch IPS touch (landscape/portrait)', 'Dual controls + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('gba', 'gb', 'gbc', 'nes', 'snes', 'genesis', 'psx', 'pico8'), ('roc-web-wasm', 'roc-html'), ('#28451', '#31813'), 'Dual-orientation 3:2 Android pocket handheld; matches `gba` integer scaling + TATE web mode.'),
    746: ('android-handheld', '2025 (Android 16:9 budget)', '1920x1080 (16:9) 5.5-inch IPS touch', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 (16 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64', 'pico8', 'tic80'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Budget 1080p 16:9 Android handheld; runs Launchpad `roc-web-wasm` PWA and browser VMs.'),
    747: ('linux-handheld', '2025 (Linux ARM budget vertical)', '640x480 (4:3) 3.5-inch IPS (RK3326)', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2 (17 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'pico8', 'chip8'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Entry-level RK3326 4:3 Linux vertical handheld; validates lightweight CPU/RAM budgets.'),
    748: ('micro-handheld', '2018 (ESP32 keychain micro)', '96x64 (3:2) 1.0-inch OLED', 'D-pad + A/B/Start/Select (8 inputs)', ('gb', 'gbc', 'chip8'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Extreme low-res 96x64 keychain OLED target; matches `chip8` (64x32) and downscaled `gb`.'),
    749: ('micro-handheld', '2020 (Linux ARM ultra-micro clamshell)', '240x240 (1:1) 1.54-inch IPS clamshell', 'D-pad + ABXY/L/R/Start/Select (12 inputs)', ('gb', 'gbc', 'gba', 'nes', 'snes', 'genesis', 'psx', 'pico8', 'chip8'), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Keychain 240x240 Linux clamshell with instant-resume; aligns with our snapshot/save-envelope UX.'),
    750: ('linux-handheld', '2023 (Linux ARM 1:1 PICO-8 favorite)', '720x720 (1:1) 4.0-inch IPS (RK3566, Wi-Fi)', 'Dual analog + D-pad + ABXY/L1-L2/R1-R2/Start/Select (17 inputs)', ('pico8', 'tic80', 'wasm4', 'gb', 'gbc', 'nes', 'snes', 'genesis', 'psx', 'chip8'), ('roc-web-wasm', 'roc-html', 'roc-stdio', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813'), 'Canonical 1:1 720x720 Linux handheld for `pico8` (5x integer), `wasm4`, `gb`/`gbc`, and vertical shmups.'),
    751: ('home-console', '1972 (1st-gen discrete analog)', 'Analog 4:3 CRT (3 monochrome spots + vertical line + screen overlays)', '2 player controllers: H/V/English dials + Reset (4 analog controls)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'First home console; minimal 2-axis paddle/spot ruleset baseline.'),
    752: ('home-console', '1975 (1st-gen dedicated home Pong)', '4:3 monochrome/color CRT (ball + 2 paddles + 7-seg score)', 'Dual rotary paddle potentiometers (2 analog axes)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Dedicated home Pong console; gameplay archetype fulfilled natively by `pkgs/id/apps/paddle-ball`.'),
    753: ('home-console', '1977 (2nd-gen 6507/TIA)', '160x192 (~4:3 NTSC) 128-color CRT', '8-way 1-button joystick / rotary paddle / keypad (5 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Iconic 1-button joystick constraint target; validates zero-clutter single-action arcade controls.'),
    754: ('home-console', '1982 (2nd-gen 6502C)', '320x192 (~4:3) 256-color ANTIC/GTIA CRT', 'Non-centering analog joystick + 2 side fire + 12-key pad + Start/Pause/Reset', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Analog-stick + keypad 2nd-gen home console profile.'),
    755: ('home-console', '1986 (3rd-gen 6502C/MARIA)', '160x240 / 320x240 (4:3) 256-color CRT', '2-button ProLine joystick / 2-button gamepad (6 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Sprite-heavy 3rd-gen 2-button arcade home console profile.'),
    756: ('home-console', '1993 (5th-gen 64-bit multi-chip)', '320x240+ (4:3) 16/24-bit color CRT', 'D-pad + A/B/C + Option/Pause + 12-key numeric pad (21 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Early 3D/2D hybrid home console (Tempest 2000 lineage; see `tempest-tunnel`).'),
    757: ('home-console', '1979 (2nd-gen 16-bit CP1610)', '159x96 (~4:3) 16-color CRT', '16-direction disc + 4 side action + 12-key overlay keypad (20+ inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), '16-direction disc + overlay keypad profile; early sports/strategy home console baseline.'),
    758: ('home-console', '1982 (2nd-gen Z80/TMS9928A)', '256x192 (4:3) 16-color CRT', 'Short-throw joystick + 2 side fire + 12-key keypad (18 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Arcade-faithful 2nd-gen TMS9918A/Z80 console profile.'),
    759: ('home-console', '1982 (2nd-gen vector CRT)', 'Monochrome vector CRT (3:4 vertical, physical color overlays)', 'Self-centering analog stick + 4 action buttons (6 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Integrated monochrome vector display profile; inspires `asteroids`, `vector-tank`, and `tempest-tunnel`.'),
    760: ('home-console', '1976 (2nd-gen Fairchild F8)', '128x64 (4:3) 8-color CRT (first ROM cartridge console)', '8-way hand controller with twist/push/pull plunger (8 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'First programmable ROM cartridge console in history; spiritual ancestor of our cartridge ecosystem.'),
    761: ('home-console', '1983/1985 (3rd-gen 8-bit 6502)', '256x240 (4:3) 54-color PPU CRT', 'D-pad + A/B/Start/Select (8 inputs)', ('nes',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813', '#21467'), 'Native clean-room Zig WASM VM (`nes`) with PPU, APU audio, and 44+ vendored commercial-safe ROMs.'),
    762: ('home-console', '1990/1991 (4th-gen 16-bit 65816)', '256x224 / 512x448 (4:3) 15-bit RGB PPU CRT', 'D-pad + A/B/X/Y/L/R/Start/Select (12 inputs)', ('snes',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813', '#21467'), 'Native clean-room Zig WASM VM (`snes`) with 151+ vendored commercial-safe homebrew cartridges.'),
    763: ('home-console', '1996 (5th-gen 64-bit MIPS)', '320x240 / 640x480 (4:3) 3D RDP CRT', 'Analog stick + D-pad + A/B + 4 C-buttons + L/R/Z/Start (16 inputs)', ('n64',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813', '#21467'), 'Native clean-room Zig WASM VM (`n64`) with 62+ vendored commercial-safe libdragon/homebrew ROMs.'),
    764: ('home-console', '2001 (6th-gen PowerPC)', '640x480 (4:3/16:9) 480p progressive CRT/LCD', 'Dual analog (L-stick + C-stick) + D-pad + ABXY/analog L/R/Z/Start (16 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Classic 4-player local couch controller ergonomics; informs Web Gamepad standard mapping.'),
    765: ('home-console', '2006 (7th-gen motion PowerPC)', '640x480 (4:3/16:9) 480p', 'IR pointer + accelerometer Wii Remote + Nunchuk / Classic Controller', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Pointer/motion + accessible 2-button side-hold profile; informs mouse/touch pointer parity.'),
    766: ('home-console', '2012 (8th-gen asymmetric dual-screen)', '1080p (16:9) TV + 854x480 (16:9) GamePad touch screen', 'Dual analog + D-pad + ABXY/L/R/ZL/ZR/+/- + gyro + touch (18+ inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Asymmetric shared-TV + private-handheld pattern; informs multi-device ID Graph couch party games.'),
    767: ('home-console', '1983 (3rd-gen Z80/TMS9918A)', '256x192 (4:3) 16-color CRT', 'Joystick + 2 action buttons (6 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), "Sega's 1st console (TMS9918A/Z80); 2-button 8-bit arcade baseline."),
    768: ('home-console', '1985 (3rd-gen 8-bit Z80)', '256x192 / 256x224 (4:3) 64-color VDP CRT', 'D-pad + 1/2 (Pause on console) (6 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), '8-bit Sega Master System profile; backward-compatible ancestor of Genesis/Game Gear.'),
    769: ('home-console', '1988/1989 (4th-gen 16-bit 68000)', '320x224 (4:3) 512-color VDP CRT', 'D-pad + A/B/C (or 6-button A/B/C/X/Y/Z/Mode) + Start (8-12 inputs)', ('genesis',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813', '#21467'), 'Native clean-room Zig WASM VM (`genesis`) with YM2612/PSG audio and 70+ vendored cartridges.'),
    770: ('home-console', '1991 (4th-gen CD-ROM add-on)', '320x224 (4:3) Genesis VDP + ASIC scaling/rotation', 'D-pad + 3/6-button Genesis pad + Start (8-12 inputs)', ('genesis',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Genesis CD-ROM add-on family; shares `genesis` base 68000/VDP architecture and controller profile.'),
    771: ('home-console', '1994 (4th-gen 32-bit add-on)', '320x224 (4:3) 15-bit framebuffer + Genesis VDP', 'D-pad + 6-button Genesis pad + Start (12 inputs)', ('genesis',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Dual-SH2 Genesis add-on family; shares `genesis` host ergonomics and 6-button controller layout.'),
    772: ('home-console', '1994 (5th-gen 32-bit dual-SH2)', '320x224 to 704x480 (4:3) quad-polygon/2D VDP', 'D-pad + A/B/C/X/Y/Z/L/R/Start (13 inputs, canonical 6-face fighter pad)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Gold-standard 6-face-button D-pad layout for 2D fighters and shmups.'),
    773: ('home-console', '1998 (6th-gen SH-4/PowerVR2)', '640x480 (4:3) crisp 480p VGA', 'Single analog + D-pad + ABXY + analog L/R triggers + Start + VMU (13 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Arcade-at-home 480p VGA + VMU second-screen profile; online modem pioneer.'),
    774: ('home-console', '1987/1989 (4th-gen HuC6280)', '256-512x239 (4:3) 512-color CRT', 'D-pad + I/II/Select/Run + turbo switches (8 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Compact HuCard shmup console profile; 2-button + rapid-fire ergonomics.'),
    775: ('home-console', '1991/1992 (4th-gen CD+HuCard)', '256-512x239 (4:3) Super CD-ROM2 CRT', 'D-pad + I/II/Select/Run (or 6-button Avenue Pad) (8-12 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Integrated TurboGrafx-16 + Super CD-ROM2 hardware profile.'),
    776: ('home-console', '1990 (4th-gen arcade-exact 68000)', '320x224 (4:3) 4,096-color arcade CRT', 'Microswitch arcade stick + A/B/C/D/Start/Select (10 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), '1:1 home arcade MVS hardware; canonical 4-button arcade stick layout for Super cabinets.'),
    777: ('home-console', '1994 (4th-gen CD Neo Geo)', '320x224 (4:3) 4,096-color CRT', 'Microswitch thumb-pad + A/B/C/D/Start/Select (10 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'CD-ROM revision of Neo Geo with iconic microswitch control pad.'),
    778: ('home-console', '1993 (5th-gen 32-bit ARM60)', '320x240 / 640x480 (4:3) 16/24-bit CRT', 'Daisy-chainable D-pad + A/B/C/L/R/Play/Stop (11 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Early 32-bit ARM CD multimedia console profile.'),
    779: ('home-console', '1991 (4th-gen 68070 CD multimedia)', '384x280 (4:3) interactive video CRT', 'Pointer remote / thumbstick + 2 action buttons (6 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Interactive FMV/pointer CD home system profile.'),
    780: ('home-console', '1991 (4th-gen Amiga 500 CD)', '320x256 to 640x512 (4:3) OCS Amiga CRT', 'IR gamepad/remote + optional Amiga keyboard & mouse', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Living-room Amiga 500 CD home computer/console hybrid profile.'),
    781: ('home-console', '1993 (5th-gen 32-bit AGA Amiga)', '320x256 to 640x512 (4:3) AGA 24-bit palette CRT', 'D-pad + 4 color face + L/R/Play (11 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), '32-bit Amiga CD32 console; color-coded 4-face-button ergonomics.'),
    782: ('home-console', '1994/1995 (5th-gen 32-bit MIPS)', '320x240 / 640x480 (4:3) 3D GPU CRT', 'D-pad + DualShock + 4 face/L1-L2/R1-R2/Start/Select (14-18 inputs)', ('psx',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813', '#21467'), 'Native clean-room Zig WASM VM (`psx`) with SPU audio and 48+ vendored homebrew cartridges.'),
    783: ('home-console', '2000 (6th-gen 128-bit Emotion Engine)', '640x448 / 480p (4:3/16:9)', 'DualShock 2 dual analog + pressure-sensitive face/D-pad/L1-L3/R1-R3 (18 inputs)', ('psx',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Canonical modern DualShock layout; backward-compatible PS1 library aligns with `psx` VM.'),
    784: ('home-console', '2006 (7th-gen Cell HD)', '1280x720 / 1920x1080 (16:9) HDMI', 'DualShock 3 / Sixaxis dual analog + L1-L3/R1-R3 + motion (18 inputs)', ('psx',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'First HD PlayStation era; PS1 software compatibility aligns with `psx` VM.'),
    785: ('home-console', '2001 (6th-gen x86 DirectX)', '480p / 720p (4:3/16:9)', 'Dual analog + D-pad + ABXY/Black/White/analog LT/RT/Start/Back (16 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'First x86/Ethernet/HDD home console; pioneered console LAN/online multiplayer lobbies.'),
    786: ('home-console', '2005 (7th-gen PowerPC HD)', '1280x720 / 1920x1080 (16:9) HDMI', 'Canonical W3C Standard Gamepad layout: dual analog + D-pad + ABXY/LB/RB/LT/RT/Start/Back/Guide (17 inputs)', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'Reference layout for the W3C Web Gamepad Standard used across Launchpad, Super, and all 25 VMs.'),
    787: ('home-console', '2013 (Android Tegra 3 micro-console)', '1920x1080 (16:9) HDMI Android TV', 'Dual analog + D-pad + O/U/Y/A + L1-L2/R1-R2 + touchpad (16 inputs)', ('nes', 'gb', 'gbc', 'gba', 'snes', 'genesis', 'psx', 'n64'), ('roc-web-wasm', 'roc-html'), ('#28451', '#28437'), 'Open Android TV indie micro-console; pioneer of couch-friendly open storefront UX.'),
    788: ('fpga-console', '2014/2017 (NES FPGA console)', '1080p HDMI / RGB 240p (4:3 integer)', 'Original NES/Famicom 8-input controller ports', ('nes',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Cycle-accurate NES FPGA hardware; direct hardware counterpart to our `nes` VM.'),
    789: ('fpga-console', '2018 (SNES FPGA console)', '1080p HDMI (4:3 / 8:7 integer)', 'Original SNES 12-input controller ports', ('snes',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Cycle-accurate SNES FPGA hardware; direct hardware counterpart to our `snes` VM.'),
    790: ('fpga-console', '2019 (Genesis/MD/SMS FPGA console)', '1080p HDMI (4:3 integer)', 'Original 3/6-button Genesis/SMS DB9 controller ports', ('genesis',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Cycle-accurate Mega Drive/Genesis FPGA hardware; direct hardware counterpart to our `genesis` VM.'),
    791: ('fpga-console', '2023 (TG16/PCE/CD FPGA console)', '1080p HDMI (4:3 integer)', 'Mini-DIN / Bluetooth 2-to-6-button PCE controllers', (), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#28437'), 'All-in-one HuCard + CD-ROM2 FPGA console profile.'),
    792: ('fpga-console', '2025 (N64 4K FPGA console)', '4K HDMI with CRT filter modes (4:3)', '4x original N64 controller ports + Bluetooth (16 inputs)', ('n64',), ('roc-web-wasm', 'roc-world', 'roc-stdio'), ('#28451', '#31813'), 'Cycle-accurate N64 FPGA hardware; direct hardware counterpart to our `n64` VM.'),
    793: ('multi-fpga', '2018-present (DE10-Nano open FPGA)', '240p analog RGB / 1080p HDMI (integer multi-aspect)', 'USB HID / zero-latency SNAC original console controllers + keyboard/mouse', ('nes', 'snes', 'genesis', 'gb', 'gbc', 'gba', 'psx', 'n64', 'dos', 'chip8'), ('roc-world', 'roc-web-wasm', 'roc-stdio', 'roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh'), ('#28451', '#31813', '#21467'), 'Open-source multi-system FPGA + ARM Linux host: directly mirrors 10 of our retro/computer VMs and runs Linux ARM Roc hosts.'),
}

# 199 Line-48 Tag Coverage Rules for #28438.
# Format: tag_id -> (direct_aliases, mapped_tokens, note)
TAG_COVERAGE_SPECS: dict[int, tuple[tuple[str, ...], tuple[str, ...], str]] = {
    1: (('falling-sand',), ('falling-sand', 'simulation', 'sandbox'), 'Direct Launchpad genre/tag (`falling-sand-lab`, `sand-factory`).'),
    2: ((), ('falling-sand', 'physics', 'sandbox'), 'Pixel-level cellular physics mapped to `falling-sand` + `physics`.'),
    3: ((), ('sandbox', 'physics', 'simulation'), '3D voxel physics mapped to `sandbox` + `physics`.'),
    4: ((), ('physics', 'simulation'), 'Soft-body deformation mapped to `physics` + `simulation`.'),
    5: ((), ('physics', 'simulation'), 'Rigid-body dynamics mapped to `physics` + `simulation` (`bridge-builder`, `arc-sling`).'),
    6: ((), ('falling-sand', 'simulation', 'physics'), 'Fluid dynamics mapped to `falling-sand` + `simulation`.'),
    7: ((), ('action', 'physics', 'sandbox'), 'Destructible terrain mapped to `physics` + `sandbox` (`well-plunge`, `falling-sand-lab`).'),
    8: ((), ('physics', 'action'), 'Ragdoll physics mapped to `physics` + `action`.'),
    9: ((), ('physics', 'arcade', 'strategy'), 'Trajectory/ballistics mapped to `physics` + `arcade` (`artillery-wind`, `arc-sling`).'),
    10: ((), ('gravity', 'physics', 'simulation'), 'Orbital trajectories mapped to `gravity` + `physics` (`orbit-arcade`, `comet-rally`, `gravity-slalom`).'),
    11: ((), ('simulation', 'science', 'falling-sand'), 'Heat/reaction simulation mapped to `simulation` + `science`.'),
    12: ((), ('simulation', 'sandbox', 'falling-sand'), 'Cellular automata mapped to `simulation` + `sandbox` (`cells`, `wireworld-lab`, `falling-sand-lab`).'),
    13: ((), ('physics', 'simulation', 'sandbox'), 'Particle simulation mapped to `physics` + `simulation` (`particle-playground`).'),
    14: ((), ('simulation', 'sandbox'), 'Ecosystem dynamics mapped to `simulation` + `sandbox` (`fish-tank-sim`, `boids-flock`, `ant-colony-sim`).'),
    15: ((), ('simulation', 'sandbox', 'strategy'), 'Emergent systems mapped to `simulation` + `sandbox`.'),
    16: ((), ('physics', 'simulation', 'puzzle'), 'Load-bearing design mapped to `physics` + `simulation` (`bridge-builder`).'),
    17: ((), ('physics', 'simulation', 'puzzle'), 'Bridge engineering mapped to `physics` + `simulation` (`bridge-builder`).'),
    18: ((), ('physics', 'sandbox', 'simulation'), 'Vehicle contraptions mapped to `physics` + `sandbox`.'),
    19: ((), ('physics', 'sandbox', 'automation'), 'Contraption design mapped to `physics` + `automation`.'),
    20: ((), ('physics', 'sandbox', 'simulation'), 'Physics sandbox mapped to `physics` + `sandbox` (`particle-playground`, `falling-sand-lab`).'),
    21: (('gravity',), ('gravity', 'physics', 'platformer'), 'Direct Launchpad genre/tag (`gravity-flip`, `gravity-slalom`, `orbit-arcade`).'),
    22: ((), ('puzzle', 'logic', 'optics'), 'Non-Euclidean spatial puzzles mapped to `puzzle` + `logic` + `optics`.'),
    23: ((), ('puzzle', 'logic', 'science'), 'Higher-dimensional puzzles mapped to `puzzle` + `logic`.'),
    24: (('programming',), ('programming', 'bot-wars', 'dev-tool'), 'Direct Launchpad genre/tag (`core-arena`, `signal-circuit`).'),
    25: ((), ('programming', 'circuits', 'logic'), 'Visual/node logic mapped to `programming` + `circuits` + `logic`.'),
    26: ((), ('programming', 'bot-wars'), 'Low-level instruction execution mapped to `programming` + `bot-wars` (`core-arena`).'),
    27: ((), ('programming', 'automation', 'sandbox'), 'In-game scripting mapped to `programming` + `automation`.'),
    28: ((), ('programming', 'sandbox'), 'Lua scripting supported via `pico8`/`tic80`/`liko12` VMs; mapped to `programming`.'),
    29: ((), ('programming', 'dev-tool'), 'C# scripting mapped to `programming` + `dev-tool`.'),
    30: ((), ('programming', 'dev-tool'), 'JS scripting supported via `makecode-arcade` VM; mapped to `programming`.'),
    31: (('circuits',), ('circuits', 'electronics', 'logic'), 'Direct Launchpad genre/tag (`signal-circuit`, `wireworld-lab`, `copper-current`).'),
    32: ((), ('circuits', 'logic', 'electronics'), 'Boolean logic gates mapped to `circuits` + `logic` (`signal-circuit`, `wireworld-lab`).'),
    33: ((), ('circuits', 'programming', 'electronics'), 'CPU/architecture design mapped to `circuits` + `programming`.'),
    34: ((), ('cybersecurity', 'cyberpunk', 'programming'), 'Hacking simulation mapped to `cybersecurity` + `programming` (`core-arena`, `vaultbreak`).'),
    35: (('cybersecurity',), ('cybersecurity', 'security', 'networking'), 'Direct Launchpad genre/tag (`core-arena`, `subnet-cidr`, `wireguard-planner`).'),
    36: ((), ('cybersecurity', 'stealth-puzzle', 'networking'), 'Network intrusion mapped to `cybersecurity` + `stealth-puzzle` (`core-arena`, `vaultbreak`).'),
    37: (('bot-wars',), ('bot-wars', 'programming', 'pvp'), 'Direct Launchpad genre/tag (`core-arena`).'),
    38: ((), ('programming', 'bot-wars', 'strategy'), 'Autonomous agent AI mapped to `programming` + `bot-wars`.'),
    39: ((), ('programming', 'puzzle', 'logic'), 'Compact instruction optimization mapped to `programming` + `puzzle`.'),
    40: (('automation',), ('automation', 'simulation', 'strategy'), 'Direct Launchpad genre/tag (`sand-factory`, `colony`).'),
    41: ((), ('automation', 'simulation', 'economy'), 'Factory pipelines mapped to `automation` + `simulation` (`sand-factory`).'),
    42: ((), ('automation', 'strategy', 'simulation'), 'Supply chains & routing mapped to `automation` + `strategy` (`sand-factory`, `elevator-dispatch`, `atc-sequencing`).'),
    43: ((), ('text', 'dev-tool', 'bbs-door'), 'CLI/terminal interfaces native to all `roc-stdio`/`roc-ssh`/`roc-telnet` apps; mapped to `text` + `bbs-door`.'),
    44: ((), ('text', 'bbs-door', 'arcade'), 'ASCII/ANSI rendering native to all 324+ 8-platform apps; mapped to `text` + `bbs-door`.'),
    45: ((), ('tool', 'simulation', 'text'), 'Retro OS / desktop metaphor mapped to `tool` + `simulation`.'),
    46: ((), ('puzzle', 'arcade', 'tool'), 'Multi-window mechanics mapped to `puzzle` + `arcade`.'),
    47: ((), ('mystery', 'adventure', 'puzzle'), 'Fourth-wall mechanics mapped to `mystery` + `adventure`.'),
    48: ((), ('interactive-fiction', 'mystery', 'adventure'), 'Meta-fiction mapped to `interactive-fiction` + `mystery`.'),
    49: ((), ('arcade', 'sandbox', 'programming'), 'Fantasy consoles supported natively by `pico8`, `tic80`, `liko12`, `pyxel`, `wasm4`, `microw8`, `vircon32`, `lowres-nx` VMs.'),
    50: ((), ('sandbox', 'dev-tool', 'id-graph'), 'Modding/UGC publishing supported via Launchpad Store + live source compile; mapped to `sandbox` + `id-graph`.'),
    51: ((), ('sandbox', 'social', 'id-graph'), 'User-generated content supported via Launchpad app/cartridge publishing; mapped to `sandbox` + `social`.'),
    52: ((), ('dev-tool', 'platform', 'id-graph'), 'In-game extensions mapped to `dev-tool` + `platform`.'),
    53: ((), ('platform', 'tool', 'utility'), 'Custom in-world apps fulfilled by ID Launchpad & Super cabinets; mapped to `platform` + `tool`.'),
    54: ((), ('sandbox', 'arcade', 'tool'), 'Level/track editors mapped to `sandbox` + `tool` (`sprite-studio`, `whiteboard`).'),
    55: ((), ('multiplayer', 'sandbox', 'arcade'), 'Custom game modes mapped to `multiplayer` + `sandbox`.'),
    56: ((), ('multiplayer', 'networking', 'platform'), 'Self-hosted server support mapped to `multiplayer` + `networking`.'),
    57: ((), ('multiplayer', 'live-multiplayer', 'networking'), 'Dedicated servers mapped to `live-multiplayer` + `networking`.'),
    58: ((), ('multiplayer', 'social', 'collaboration'), 'Private rooms supported by `lounge` & named realms; mapped to `multiplayer` + `social`.'),
    59: ((), ('multiplayer', 'networking', 'id-graph'), 'P2P multiplayer mapped to `multiplayer` + `id-graph`.'),
    60: ((), ('mmorpg', 'multiplayer', 'id-graph'), 'Single-shard persistent world mapped to `mmorpg` + `id-graph` (`guildhall-frontier`).'),
    61: ((), ('mmorpg', 'multiplayer', 'live-multiplayer'), 'Large concurrent worlds mapped to `mmorpg` + `live-multiplayer`.'),
    62: ((), ('strategy', 'tactics', 'multiplayer'), 'Large-scale warfare mapped to `strategy` + `tactics` + `multiplayer`.'),
    63: ((), ('mmorpg', 'id-graph', 'progression'), 'Persistent shared world mapped to `mmorpg` + `id-graph` (`guildhall-frontier`, `diplomacy-at-dawn`).'),
    64: ((), ('networking', 'platform', 'mmorpg'), 'Distributed server architecture mapped to `networking` + `mmorpg`.'),
    65: ((), ('mmorpg', 'sandbox', 'economy'), 'Sandbox MMO mapped to `mmorpg` + `sandbox` (`guildhall-frontier`, `heirloom-bazaar`).'),
    66: ((), ('mmorpg', 'rpg', 'adventure'), 'Quest/raid MMO mapped to `mmorpg` + `rpg`.'),
    67: ((), ('pvp', 'survival', 'rpg'), 'High-stakes PvP mapped to `pvp` + `survival`.'),
    68: (('pvp',), ('pvp', 'mmorpg', 'multiplayer'), 'Direct Launchpad tag (`pvp`) paired with `mmorpg`.'),
    69: ((), ('pvp', 'mmorpg', 'action'), 'Player killing / bounty PvP mapped to `pvp` + `mmorpg`.'),
    70: ((), ('shooter', 'survival', 'pvp'), 'Extraction shooter mapped to `shooter` + `survival`.'),
    71: ((), ('action', 'survival', 'pvp'), 'Last-player-standing mapped to `action` + `survival` + `pvp`.'),
    72: ((), ('social', 'sandbox', 'collaboration'), 'Social sandbox mapped to `social` + `sandbox` (`lounge`, `guildhall-frontier`, Super World).'),
    73: ((), ('social', 'sandbox', 'mmorpg'), 'Virtual world fulfilled by Super World + Warehouse; mapped to `social` + `sandbox`.'),
    74: ((), ('social', 'sandbox', 'id-graph'), 'Interconnected persistent spaces mapped to `social` + `id-graph`.'),
    75: ((), ('mmorpg', 'rpg', 'social'), 'VRMMO fantasy mapped to `mmorpg` + `rpg`.'),
    76: ((), ('deduction', 'social', 'multiplayer'), 'Social deduction mapped to `deduction` + `social` (`codenames`, `archivists-conspiracy`).'),
    77: ((), ('multiplayer', 'collaboration', 'social'), 'Cooperative play mapped to `multiplayer` + `collaboration` (`hanabi`, `guildhall-frontier`).'),
    78: ((), ('multiplayer', 'strategy', 'tactics'), 'Asymmetric roles mapped to `multiplayer` + `strategy` (`hnefatafl`, `vaultbreak`).'),
    79: (('async-multiplayer',), ('async-multiplayer', 'turn-based', 'id-graph'), 'Direct Launchpad genre/tag (`diplomacy-at-dawn`, `ghost-armada`, `star-sector-bbs`).'),
    80: ((), ('async-multiplayer', 'turn-based', 'strategy'), 'Play-by-email turn orders mapped to `async-multiplayer` + `turn-based` (`diplomacy-at-dawn`).'),
    81: ((), ('strategy', 'async-multiplayer', 'simulation'), 'Tick-based empire/order resolution mapped to `strategy` + `async-multiplayer`.'),
    82: ((), ('strategy', 'diplomacy', 'async-multiplayer'), 'Multi-day strategic campaigns mapped to `strategy` + `diplomacy` (`diplomacy-at-dawn`, `star-sector-bbs`).'),
    83: ((), ('mmorpg', 'async-multiplayer', 'bbs-door'), 'Browser/BBS MMO mapped to `mmorpg` + `bbs-door` (`star-sector-bbs`, `dragon-inn-door`, `guildhall-frontier`).'),
    84: ((), ('social', 'mmorpg', 'collaboration'), 'Guilds & clans mapped to `social` + `mmorpg` (`guildhall-frontier`).'),
    85: ((), ('multiplayer', 'rpg', 'mmorpg'), 'Group raids & parties mapped to `multiplayer` + `rpg` (`guildhall-frontier`).'),
    86: ((), ('rpg', 'adventure', 'progression'), 'Mounts & companions mapped to `rpg` + `progression`.'),
    87: (('economy',), ('economy', 'auction', 'mmorpg'), 'Direct Launchpad genre/tag (`heirloom-bazaar`, `guildhall-frontier`, `harbor-auction`).'),
    88: ((), ('strategy', 'diplomacy', 'board'), 'Territory control mapped to `strategy` + `diplomacy` (`diplomacy-at-dawn`, `territory`, `go`).'),
    89: ((), ('strategy', 'diplomacy', 'pvp'), 'Realm vs. Realm mapped to `strategy` + `pvp` (`diplomacy-at-dawn`).'),
    90: ((), ('strategy', 'tactics', 'diplomacy'), 'Faction warfare mapped to `strategy` + `tactics`.'),
    91: (('espionage', 'diplomacy'), ('espionage', 'diplomacy', 'strategy'), 'Direct Launchpad genres/tags (`diplomacy-at-dawn`, `ghost-armada`).'),
    92: ((), ('roguelike', 'survival', 'lineage'), 'Permadeath stakes mapped to `roguelike` + `lineage` (`abyss-ledger`, `bloodline-ascent`, `rogue-fov-dungeon`).'),
    93: ((), ('roguelike', 'precision', 'survival'), 'Hardcore one-life rules mapped to `roguelike` + `precision`.'),
    94: (('roguelike',), ('roguelike', 'dungeon-crawler', 'seeded'), 'Direct Launchpad genre/tag (`abyss-ledger`, `rogue-fov-dungeon`, `deck-delver`, `well-plunge`).'),
    95: ((), ('roguelike', 'turn-based', 'dungeon-crawler'), 'Turn-based grid roguelike mapped to `roguelike` + `turn-based` (`rogue-fov-dungeon`, `abyss-ledger`, `emberhold`).'),
    96: ((), ('roguelike', 'progression', 'action-roguelike'), 'Meta-progression roguelite mapped to `roguelike` + `progression` (`bloodline-ascent`, `horde-vanguard`).'),
    97: (('action-roguelike',), ('action-roguelike', 'roguelike', 'action'), 'Direct Launchpad genre/tag (`well-plunge`, `horde-vanguard`, `abyss-ledger`).'),
    98: ((), ('roguelike', 'programming', 'strategy'), 'Composable spell/wand logic mapped to `roguelike` + `programming`.'),
    99: (('deckbuilder',), ('deckbuilder', 'card', 'roguelike'), 'Direct Launchpad genre/tag (`deck-delver`).'),
    100: ((), ('strategy', 'tactics', 'automation'), 'Autobattler mapped to `strategy` + `tactics` + `automation`.'),
    101: (('bullet-heaven', 'survivors-like'), ('bullet-heaven', 'survivors-like', 'action'), 'Direct Launchpad genres/tags (`horde-vanguard`, `horde-survival`).'),
    102: ((), ('shooter', 'arcade', 'precision'), 'Dense curtain dodging mapped to `shooter` + `arcade` (`star-swarm`, `hex-pulse`, `pacifism`).'),
    103: ((), ('shooter', 'arcade', 'action'), 'Twin-stick arena combat mapped to `shooter` + `arcade` (`twinstick-arena`, `pacifism`).'),
    104: ((), ('shooter', 'action', 'real-time'), 'First-person shooter mapped to `shooter` + `action`.'),
    105: ((), ('shooter', 'tactics', 'strategy'), 'Tactical shooter mapped to `shooter` + `tactics`.'),
    106: ((), ('shooter', 'action', 'speedrun'), 'High-mobility shooter mapped to `shooter` + `speedrun`.'),
    107: ((), ('shooter', 'arcade', 'action'), 'Retro fast-paced FPS mapped to `shooter` + `arcade`.'),
    108: (('survival',), ('survival', 'roguelike', 'sandbox'), 'Direct Launchpad genre/tag (`horde-survival`, `hex-pulse`, `colony`).'),
    109: ((), ('survival', 'sandbox', 'automation'), 'Resource gathering & crafting mapped to `survival` + `sandbox`.'),
    110: ((), ('sandbox', 'strategy', 'automation'), 'Base construction mapped to `sandbox` + `strategy` (`colony`, `tower-defense-grid`).'),
    111: ((), ('simulation', 'strategy', 'sandbox'), 'Colony management mapped to `simulation` + `strategy` (`colony`, `ant-colony-sim`).'),
    112: ((), ('simulation', 'strategy', 'economy'), 'Urban/infrastructure builder mapped to `simulation` + `economy`.'),
    113: ((), ('strategy', 'diplomacy', 'tactics'), 'Grand strategy mapped to `strategy` + `diplomacy` (`diplomacy-at-dawn`).'),
    114: ((), ('strategy', 'turn-based', 'economy'), 'Explore/Expand/Exploit/Exterminate mapped to `strategy` + `turn-based` (`star-sector-bbs`).'),
    115: ((), ('strategy', 'real-time', 'tactics'), 'Real-time strategy mapped to `strategy` + `real-time`.'),
    116: ((), ('strategy', 'turn-based', 'board'), 'Turn-based strategy mapped to `strategy` + `turn-based` (`bastion-turn`, `diplomacy-at-dawn`, `hex-tactics`).'),
    117: (('tactics',), ('tactics', 'turn-based', 'strategy'), 'Direct Launchpad genre/tag (`bastion-turn`, `hex-tactics`, `ghost-armada`).'),
    118: ((), ('strategy', 'pvp', 'action'), 'Lane-based hero arena mapped to `strategy` + `pvp` + `action`.'),
    119: ((), ('rpg', 'action', 'dungeon-crawler'), 'Action RPG mapped to `rpg` + `action` (`ember-quest`, `abyss-ledger`).'),
    120: ((), ('rpg', 'action', 'dungeon-crawler'), 'Isometric loot ARPG mapped to `rpg` + `dungeon-crawler` (`gauntlet-crawl`, `abyss-ledger`).'),
    121: ((), ('rpg', 'adventure', 'turn-based'), 'Party-based CRPG mapped to `rpg` + `adventure` (`dragon-inn-door`, `bloodline-ascent`).'),
    122: (('mmorpg',), ('mmorpg', 'rpg', 'multiplayer'), 'Direct Launchpad genre/tag (`guildhall-frontier`).'),
    123: ((), ('action', 'rpg', 'precision'), 'Stamina/dodge boss combat mapped to `action` + `rpg` + `precision`.'),
    124: ((), ('action', 'rpg', 'progression'), 'Boss-hunt crafting loop mapped to `action` + `rpg`.'),
    125: ((), ('platformer', 'adventure', 'progression'), 'Ability-gated exploration mapped to `platformer` + `adventure` (`loomdeep`, `aurora-reach`).'),
    126: (('platformer',), ('platformer', 'arcade', 'action'), 'Direct Launchpad genre/tag (`echo-spire`, `gravity-flip`, `girder-climb`, `cloud-cobbler`).'),
    127: (('precision-platformer',), ('precision-platformer', 'platformer', 'precision'), 'Direct Launchpad genre/tag (`echo-spire`, `gravity-flip`).'),
    128: (('puzzle',), ('puzzle', 'puzzles', 'logic'), 'Direct Launchpad genre/tag (60+ puzzle games including `sokoban`, `axiom-blocks`, `mirror-vault`).'),
    129: ((), ('puzzle', 'platformer'), 'Puzzle-platformer mapped to `puzzle` + `platformer` (`cloud-cobbler`, `crank-castle`, `gravity-flip`).'),
    130: (('deduction',), ('deduction', 'mystery', 'logic'), 'Direct Launchpad genre/tag (`archivists-conspiracy`, `codenames`, `mastermind`).'),
    131: (('mystery',), ('mystery', 'deduction', 'adventure'), 'Direct Launchpad genre/tag (`archivists-conspiracy`, `brass-lantern-if`).'),
    132: ((), ('adventure', 'interactive-fiction', 'mystery'), 'Narrative adventure mapped to `adventure` + `interactive-fiction`.'),
    133: ((), ('interactive-fiction', 'adventure', 'text'), 'Branching visual narrative mapped to `interactive-fiction` + `adventure`.'),
    134: (('interactive-fiction',), ('interactive-fiction', 'text', 'adventure'), 'Direct Launchpad genre/tag (`brass-lantern-if`, plus `zmachine`/`glulx` VMs).'),
    135: (('incremental',), ('incremental', 'progression', 'strategy'), 'Direct Launchpad genre/tag (`ember-engine-idle`).'),
    136: ((), ('incremental', 'casual', 'arcade'), 'Clicker loop mapped to `incremental` + `casual`.'),
    137: (('rhythm',), ('rhythm', 'music', 'arcade'), 'Direct Launchpad genre/tag (`rhythm-lanes`, `hex-pulse`, `beat-cascade`).'),
    138: ((), ('rhythm', 'action', 'arcade'), 'Rhythm-action hybrid mapped to `rhythm` + `action` (`hex-pulse`).'),
    139: (('fighting',), ('fighting', 'beat-em-up', 'action'), 'Direct Launchpad genre/tag (`street-brawler`).'),
    140: ((), ('fighting', 'physics', 'action'), 'Physics-driven combat mapped to `fighting` + `physics`.'),
    141: ((), ('fighting', 'turn-based', 'tactics'), 'Simultaneous/turn combat mapped to `fighting` + `turn-based`.'),
    142: ((), ('arcade', 'speedrun', 'ghost-race'), 'Racing mapped to `arcade` + `speedrun` + `ghost-race` (`apex-chrono`, `lantern-karts`, `slipstream-sleds`).'),
    143: ((), ('arcade', 'speedrun', 'action'), 'Arcade racing mapped to `arcade` + `speedrun` (`apex-chrono`, `slipstream-sleds`, `lantern-karts`).'),
    144: ((), ('speedrun', 'ghost-race', 'precision'), 'Time-trial splits mapped to `speedrun` + `ghost-race` (`apex-chrono`, `gravity-slalom`, `sundial-sprint`).'),
    145: (('ghost-race',), ('ghost-race', 'replay-overlay', 'speedrun'), 'Direct Launchpad tag (`ghost-race` + `replay-overlay` across ghost-capable arcade apps).'),
    146: ((), ('simulation', 'physics', 'speedrun'), 'Technical sim racing mapped to `simulation` + `physics` (`apex-chrono`).'),
    147: ((), ('simulation', 'physics', 'travel'), 'Terrain traction physics mapped to `simulation` + `physics` (`stunt-bike-trials`).'),
    148: ((), ('simulation', 'arcade', 'gravity'), 'Spaceflight & trade mapped to `simulation` + `gravity` (`lunar-lander`, `star-sector-bbs`).'),
    149: ((), ('simulation', 'arcade', 'action'), 'Aerial flight controls mapped to `simulation` + `arcade` (`cave-copter`, `sky-courier`).'),
    150: ((), ('simulation', 'stealth-puzzle', 'strategy'), 'Submarine/sonar tension mapped to `simulation` + `stealth-puzzle` (`sonar-hunt`).'),
    151: ((), ('mystery', 'survival', 'adventure'), 'Horror atmosphere mapped to `mystery` + `survival`.'),
    152: ((), ('multiplayer', 'survival', 'mystery'), 'Co-op horror mapped to `multiplayer` + `survival`.'),
    153: ((), ('mystery', 'adventure', 'interactive-fiction'), 'Psychological horror mapped to `mystery` + `interactive-fiction`.'),
    154: ((), ('stealth-puzzle', 'sandbox', 'adventure'), 'Systemic immersive sim mapped to `stealth-puzzle` + `sandbox` (`vaultbreak`).'),
    155: (('stealth-puzzle',), ('stealth-puzzle', 'tactics', 'puzzle'), 'Direct Launchpad genre/tag (`vaultbreak`, `night-ferryman`).'),
    156: (('tabletop', 'board'), ('tabletop', 'board', 'strategy'), 'Direct Launchpad genres/tags (`chess`, `go`, `reversi`, `backgammon`, `shogi`, `riichi-mahjong`).'),
    157: (('card',), ('card', 'tabletop', 'deckbuilder'), 'Direct Launchpad genre/tag (`bridge`, `cribbage`, `hearts`, `spades`, `patience`, `holdem`, `deck-delver`).'),
    158: ((), ('casual', 'multiplayer', 'social'), 'Party game mapped to `casual` + `multiplayer` (`codenames`, `liars-dice`, `bulls-and-cows`).'),
    159: ((), ('puzzle', 'time', 'logic'), 'Time-rewinding/freezing mechanics mapped to `puzzle` + `time`.'),
    160: ((), ('puzzle', 'time', 'roguelike'), 'Deterministic time-loop exploration mapped to `puzzle` + `time` + `roguelike`.'),
    161: ((), ('strategy', 'board', 'time'), 'Branching-timeline strategy mapped to `strategy` + `board` + `time`.'),
    162: ((), ('puzzle', 'optics', 'logic'), 'Perspective puzzles mapped to `puzzle` + `optics` (`mirror-vault`, `mirror-lasers`).'),
    163: ((), ('puzzle', 'optics', 'physics'), 'Forced perspective mapped to `puzzle` + `optics`.'),
    164: ((), ('puzzle', 'optics', 'sandbox'), 'Snapshot/projection manipulation mapped to `puzzle` + `optics`.'),
    165: ((), ('puzzle', 'logic', 'maze'), 'Nested/recursive spaces mapped to `puzzle` + `logic` (`axiom-blocks`).'),
    166: (('language',), ('language', 'word', 'deduction'), 'Direct Launchpad genre/tag (`lexicon-ledger`, `cryptogram`, `daily-lexicon`).'),
    167: (('text',), ('text', 'interactive-fiction', 'bbs-door'), 'Direct Launchpad topic/tag (supported across all `roc-stdio`/`roc-ssh`/`roc-telnet` apps).'),
    168: ((), ('simulation', 'adventure', 'tool'), 'In-world instrumentation UI mapped to `simulation` + `adventure`.'),
    169: ((), ('action', 'simulation', 'precision'), 'Manual mechanical manipulation mapped to `action` + `precision`.'),
    170: ((), ('arcade', 'physics', 'precision'), 'Unconventional control schemes mapped to `arcade` + `physics` (`stunt-bike-trials`, `gravity-flip`).'),
    171: ((), ('precision', 'action', 'arcade'), 'One-hit-kill lethality mapped to `precision` + `action` (`hex-pulse`, `pacifism`).'),
    172: ((), ('rpg', 'strategy', 'puzzle'), 'Grid/slot inventory tactics mapped to `rpg` + `puzzle` (`guildhall-frontier`, `deck-delver`).'),
    173: ((), ('puzzle', 'rpg', 'strategy'), 'Spatial packing puzzle mapped to `puzzle` + `rpg` (`pentomino-tiling`, `tangram`).'),
    174: (('cyberpunk',), ('cyberpunk', 'cybersecurity', 'arcade'), 'Direct Launchpad genre/tag (`core-arena`, `vaultbreak`, `signal-circuit`).'),
    175: ((), ('arcade', 'simulation', 'strategy'), 'Sci-fi theme mapped to `arcade` + `simulation` (`star-sector-bbs`, `star-swarm`, `orbit-arcade`).'),
    176: ((), ('strategy', 'adventure', 'mmorpg'), 'Galactic space opera mapped to `strategy` + `adventure` (`star-sector-bbs`, `ghost-armada`).'),
    177: ((), ('science', 'simulation', 'gravity'), 'Realistic physics sci-fi mapped to `science` + `simulation` (`lunar-lander`).'),
    178: ((), ('survival', 'roguelike', 'strategy'), 'Post-apocalyptic theme mapped to `survival` + `roguelike`.'),
    179: ((), ('roguelike', 'rpg', 'dungeon-crawler'), 'Dark fantasy mapped to `roguelike` + `rpg` (`abyss-ledger`, `bloodline-ascent`, `emberhold`).'),
    180: ((), ('rpg', 'adventure', 'bbs-door'), 'High fantasy mapped to `rpg` + `adventure` (`guildhall-frontier`, `dragon-inn-door`, `ember-quest`).'),
    181: ((), ('rpg', 'progression', 'incremental'), 'Stat-sheet LitRPG progression mapped to `rpg` + `progression`.'),
    182: ((), ('rpg', 'action', 'mmorpg'), 'Anime/isekai world fantasy mapped to `rpg` + `mmorpg`.'),
    183: ((), ('mystery', 'roguelike', 'adventure'), 'Cosmic mystery & dread mapped to `mystery` + `roguelike`.'),
    184: ((), ('mystery', 'adventure', 'puzzle'), 'Weird fiction tone mapped to `mystery` + `puzzle`.'),
    185: ((), ('puzzle', 'adventure', 'arcade'), 'Surreal atmosphere mapped to `puzzle` + `adventure`.'),
    186: ((), ('arcade', 'puzzle', 'precision'), 'Minimalist aesthetic mapped to `arcade` + `puzzle` (`hex-pulse`, `pacifism`, `axiom-blocks`).'),
    187: ((), ('arcade', 'bbs-door', 'text'), 'Retro/lo-fi aesthetic native to Super Arcade cabinets and 25 retro VMs; mapped to `arcade` + `bbs-door`.'),
    188: ((), ('arcade', 'bbs-door', 'board'), '1980s golden-age arcade & home-computer era mapped to `arcade` + `bbs-door`.'),
    189: ((), ('arcade', 'rpg', 'strategy'), '1990s PC & 16-bit/32-bit console era mapped to `arcade` + `rpg` + `strategy`.'),
    190: ((), ('mmorpg', 'async-multiplayer', 'casual'), '2000s web/browser MMO & Flash era mapped to `mmorpg` + `async-multiplayer`.'),
    191: ((), ('roguelike', 'platformer', 'puzzle'), '2010s indie boom mechanics mapped to `roguelike` + `platformer` + `puzzle`.'),
    192: ((), ('bullet-heaven', 'deckbuilder', 'multiplayer'), '2020s modern indie & live-service mechanics mapped to `bullet-heaven` + `deckbuilder`.'),
    193: ((), ('simulation', 'sandbox', 'social'), 'VR/XR spatial immersion mapped to `simulation` + `sandbox`.'),
    194: (('platform',), ('platform', 'offline-first', 'text'), 'Cross-platform 8-host Roc architecture (`world`/`web`/`stdio`/`html`/`gopher`/`gemini`/`telnet`/`ssh`); mapped to `platform`.'),
    195: ((), ('game', 'arcade', 'puzzle'), 'Independent original games across the entire Launchpad catalog; mapped to `game` + `arcade`.'),
    196: ((), ('action', 'rpg', 'strategy'), 'AAA-scale inspirations distilled into deterministic Roc genres; mapped to `action` + `rpg` + `strategy`.'),
    197: ((), ('casual', 'game', 'arcade'), 'Zero-paywall free-to-play Launchpad access; mapped to `casual` + `game`.'),
    198: ((), ('dev-tool', 'platform', 'offline-first'), 'Open-source commercial-safe MIT/Apache-2.0/CC0 repo & vendored catalog; mapped to `platform` + `offline-first`.'),
    199: ((), ('game', 'utility', 'tool'), 'Catch-all open-ended taxonomy bucket mapped across `game` + `utility` + `tool`.'),
}

# Direct VM mappings outside Set 6 hardware targets (verified dynamically against system-registry.mjs).
DIRECT_VM_MAPPINGS: dict[int, tuple[str, str]] = {
    862: ("pico8", "PICO-8 fantasy console VM natively registered in system-registry.mjs (clean-room Zig WASM core + vendored .p8 cartridges)."),
    863: ("tic80", "TIC-80 fantasy computer VM natively registered in system-registry.mjs (clean-room Zig WASM core + vendored .tic/.lua cartridges)."),
}

# Verified true duplicate / speech-to-text alias entries (no alias chains, no cycles).
# Format: entry_id -> (canonical_target_entry_id, reason)
ALIAS_MAPPINGS: dict[int, tuple[int, str]] = {
    2: (796, "Plural/lowercase seed duplicate of #796 (Core War)."),
    6: (398, "Lowercase seed duplicate of #398 (Travian: Legends)."),
    8: (794, "Lowercase seed duplicate of #794 (Screeps: World)."),
    9: (805, "Concatenated lowercase duplicate of #805 (Grey Hack)."),
    12: (915, "Concatenated lowercase duplicate of #915 (Watch Dogs)."),
    15: (852, "Voice-note shorthand duplicate of #852 (Else Heart.Break()), per REQUIREMENTS.md STT register."),
    30: (29, "Singular duplicate of #29 (Bot Wars)."),
    34: (398, "Punctuation variant duplicate of #398 (Travian: Legends)."),
    39: (222, "Shorthand duplicate of #222 (BattleBit Remastered)."),
    55: (1112, "Arabic-numeral spelling duplicate of #1112 (Diablo II)."),
    640: (461, "Modern-ports variant duplicate of #461 (Crazy Taxi)."),
    1076: (244, "Voice-note franchise umbrella duplicating #244 (Guild Wars 2) and #1163 (Guild Wars)."),
    1100: (1111, "Voice-transcription typo ('leader of legends') for #1111 (League of Legends), per REQUIREMENTS.md STT register."),
    1101: (382, "Voice-note emphasis duplicate ('trackmania especially') of #382 (Trackmania)."),
    1102: (1110, "Combined voice-note duplicate ('dota dota2') of #1110 (Dota 2) and #1109 (DotA)."),
}

# Unrelated slug-collision exclusions (e.g. #144 'Cairn' is a climbing game, not our stone-stacking board game `cairn`).
SLUG_COLLISION_EXCLUSIONS: set[int] = {144}

# Direct implementations of non-trademarked classics, public-domain games, or generic genre/system prompts.
# Dynamically verified against pkgs/id/apps/<slug>/app.toml; if a slug is absent it degrades to planned-original:<slug>.
DIRECT_IMPLEMENTED_MAPPINGS: dict[int, tuple[str, str]] = {
    7: ("star-swarm", "Original 8-platform Roc spaceship combat arcade game (`pkgs/id/apps/star-swarm`)."),
    29: ("core-arena", "Original 8-platform programmable Bot-Wars VM arena (`pkgs/id/apps/core-arena`)."),
    41: ("sokoban", "Exact 8-platform pure-Roc Sokoban puzzle episodes (`pkgs/id/apps/sokoban`)."),
    45: ("kenken", "Exact 8-platform pure-Roc KenKen arithmetic grid puzzle (`pkgs/id/apps/kenken`)."),
    46: ("poker-dice", "Exact 8-platform pure-Roc Poker Dice (`pkgs/id/apps/poker-dice`)."),
    47: ("go", "Exact 8-platform pure-Roc Go board game (`pkgs/id/apps/go`)."),
    48: ("reversi", "Exact 8-platform pure-Roc Reversi board game (`pkgs/id/apps/reversi`)."),
    49: ("mastermind", "Exact 8-platform pure-Roc Mastermind deduction game (`pkgs/id/apps/mastermind`)."),
    50: ("patience", "Exact 8-platform pure-Roc Klondike Solitaire (`pkgs/id/apps/patience`)."),
    86: ("sand-factory", "Original 8-platform falling-sand factory/idle simulator (`pkgs/id/apps/sand-factory`)."),
    429: ("space-invaders", "Playable pure-Roc Space Invaders formation shooter (`pkgs/id/apps/space-invaders`)."),
    430: ("asteroids", "Playable pure-Roc Asteroids vector shooter (`pkgs/id/apps/asteroids`)."),
    438: ("missile-command", "Playable pure-Roc Missile Command interceptor arcade (`pkgs/id/apps/missile-command`)."),
    796: ("core-arena", "Core War programmable deterministic-tick bot arena (`pkgs/id/apps/core-arena`)."),
    840: ("core-arena", "Programmable Bot Battles fulfilled by `pkgs/id/apps/core-arena`."),
    879: ("rogue-fov-dungeon", "Classic public-concept Rogue turn-based FOV dungeon crawler (`pkgs/id/apps/rogue-fov-dungeon`)."),
    1081: ("lounge", "User-hosted presence/room lobby fulfilled by `pkgs/id/apps/lounge` + Super/Launchpad rooms."),
    1084: ("launchpad", "Custom apps inside the world fulfilled by `pkgs/id/apps/launchpad` + Super cabinets."),
    1085: ("diplomacy-at-dawn", "Long-horizon async grand-strategy tactics fulfilled by `pkgs/id/apps/diplomacy-at-dawn`."),
    1086: ("guildhall-frontier", "Guilds, parties, trades, and quests fulfilled by `pkgs/id/apps/guildhall-frontier`."),
    1088: ("guildhall-frontier", "Direct PvP duels and competitive combat fulfilled by `pkgs/id/apps/guildhall-frontier` (plus `citadel-duel`/`street-brawler`)."),
    1191: ("diplomacy-at-dawn", "Simultaneous-order grand-strategy diplomacy fulfilled by `pkgs/id/apps/diplomacy-at-dawn`."),
}

# Genuine non-trademarked original concepts still on the roadmap.
# Automatically upgrades to `implemented:<slug>` whenever `pkgs/id/apps/<slug>/app.toml` exists!
PLANNED_ORIGINAL_MAPPINGS: dict[int, tuple[str, str, str]] = {
    28: ("space-evolution", "Sci-Fi Evolution Sim", "Original non-trademarked space fleet & tech evolution simulator concept."),
    139: ("harbor-angling", "Fishing Simulation", "Original relaxing physics-based angling and tide-table simulation concept."),
    148: ("groundwork-excavation", "Earthmoving Physics Sim", "Original terrain excavation and heavy-equipment physics sandbox concept."),
    149: ("orbital-space-sim", "Orbital Mechanics Sim", "Original deterministic orbital transfer & spacecraft staging simulator concept."),
    841: ("battle-bot-tactics", "Tactical Bot Arena", "Original tactical grid robot-programming skirmish concept (complementing `core-arena`)."),
    874: ("network-cyber-sim", "Network Security Sim", "Original packet-routing and blue-team/red-team cybersecurity defense simulator."),
    1080: ("multiplayer-mechanics-lab", "Multiplayer Mechanics Showcase", "Original sandbox showcasing async, asymmetric, and real-time multiplayer primitives."),
    1082: ("in-game-extensions-kit", "In-Game Extensions", "Original composable in-world scripting/extension runtime showcase."),
    1083: ("sandbox-plugin-host", "Plugin Architecture", "Original sandboxed plugin-host capability demo integrated with ID Graph."),
    1087: ("frontier-mounts", "Mounts & Overland Travel", "Original mount-taming, stables, and overland travel RPG module."),
    1089: ("bounty-frontier", "Open-World PvP / Bounties", "Original risk-reward frontier bounty & outlaw PvP mode."),
}

# Curated commercial/named IP genre & original-Roc-counterpart annotations for flagship entries.
# All slugs in closest_roc_apps are dynamically filtered against live pkgs/id/apps/ so none can ever be stale.
CURATED_REFERENCE_ANNOTATIONS: dict[int, tuple[str, tuple[str, ...], str]] = {
    1: ("UGC Sandbox Platform", ("launchpad", "sandbox", "guildhall-frontier"), "Commercial UGC platform reference; original Roc equivalent is ID Launchpad + Super World."),
    3: ("Space Sim MMO", ("star-sector-bbs", "star-swarm", "orbit-arcade"), "Commercial space sim reference; original genre represented by `star-sector-bbs` and `orbit-arcade`."),
    4: ("Assembly Bot Wars (OSS)", ("core-arena",), "Open-source radare2 assembly bot battle reference; represented by `core-arena`."),
    5: ("Single-Shard Sci-Fi MMO", ("star-sector-bbs", "heirloom-bazaar", "guildhall-frontier"), "Commercial space-economy MMO reference; player-driven economy represented by `heirloom-bazaar` & `star-sector-bbs`."),
    11: ("Falling-Sand Action Roguelike", ("falling-sand-lab", "sand-factory", "abyss-ledger"), "Commercial falling-sand roguelike IP reference; represented by original Roc `falling-sand-lab`, `sand-factory`, and `abyss-ledger`."),
    13: ("Voxel Sandbox / Survival Craft", ("sand-factory", "colony", "falling-sand-lab"), "Commercial voxel sandbox IP reference; never cloned, represented via original sandbox/simulation Roc games."),
    14: ("Terminal Hacking Simulation", ("core-arena", "vaultbreak", "signal-circuit"), "Commercial hacking sim IP reference; represented by original Roc `core-arena` and `vaultbreak`."),
    16: ("Text-MUD Hacking MMO", ("core-arena", "star-sector-bbs", "dragon-inn-door"), "Commercial CLI hacking MMO reference; represented by original 8-platform CLI/BBS Roc apps."),
    17: ("Cyberpunk Heist Programming", ("vaultbreak", "core-arena", "signal-circuit"), "Commercial heist-scripting reference; represented by `vaultbreak` and `signal-circuit`."),
    18: ("Stealth Circuit-Rewiring Puzzle", ("vaultbreak", "signal-circuit"), "Commercial stealth-rewiring reference; represented by `vaultbreak` and `signal-circuit`."),
    22: ("Cave-Descent Action Roguelike", ("well-plunge", "abyss-ledger", "echo-spire"), "Commercial cave roguelike reference; represented by original Roc `well-plunge` and `abyss-ledger`."),
    23: ("Falling-Sand Cellular Physics (OSS)", ("falling-sand-lab", "sand-factory", "particle-playground"), "Open-source falling-sand reference; represented by `falling-sand-lab` and `sand-factory`."),
    24: ("Falling-Sand Element Sandbox", ("falling-sand-lab", "sand-factory"), "Commercial falling-sand sandbox reference; represented by `falling-sand-lab`."),
    25: ("Browser Falling-Sand Sandbox", ("falling-sand-lab", "sand-factory"), "Web cellular-automata sandbox reference; represented by `falling-sand-lab`."),
    26: ("Action Roguelike", ("horde-vanguard", "abyss-ledger", "well-plunge"), "Commercial action-roguelike reference; represented by `horde-vanguard` and `abyss-ledger`."),
    27: ("Rule-Manipulation Sokoban Puzzle", ("axiom-blocks", "sokoban"), "Commercial rule-pushing puzzle IP reference; represented by clean-room original `axiom-blocks`."),
    31: ("Isometric Action RPG", ("abyss-ledger", "gauntlet-crawl", "bloodline-ascent"), "Commercial ARPG IP reference; represented by `abyss-ledger` and `gauntlet-crawl`."),
    32: ("Rhythm Target-Tapping", ("rhythm-lanes", "beat-cascade", "hex-pulse"), "Commercial rhythm IP reference; represented by original Roc `rhythm-lanes`, `beat-cascade`, and `hex-pulse`."),
    52: ("Twin-Stick Vector Arena Shooter", ("twinstick-arena", "pacifism", "asteroids"), "Commercial twin-stick shooter IP reference; represented by `twinstick-arena` and `pacifism`."),
    66: ("Traditional Sci-Fi Roguelike", ("rogue-fov-dungeon", "abyss-ledger", "emberhold"), "Commercial traditional roguelike reference; represented by `rogue-fov-dungeon` and `abyss-ledger`."),
    67: ("Deep Colony & Roguelike Sim", ("colony", "ant-colony-sim", "rogue-fov-dungeon"), "Commercial colony/roguelike reference; represented by `colony` and `rogue-fov-dungeon`."),
    73: ("Action Roguelike", ("abyss-ledger", "horde-vanguard", "bloodline-ascent"), "Commercial action-roguelike IP reference; represented by `abyss-ledger` and `bloodline-ascent`."),
    74: ("Action Roguelike", ("abyss-ledger", "horde-vanguard", "bloodline-ascent"), "Commercial action-roguelike IP reference; represented by `abyss-ledger` and `bloodline-ascent`."),
    75: ("Roguelike Deckbuilder", ("deck-delver",), "Commercial deckbuilder IP reference; represented by original Roc `deck-delver`."),
    83: ("Falling-Sand Web Sandbox", ("falling-sand-lab", "sand-factory"), "Named falling-sand reference; represented by `falling-sand-lab` and `sand-factory`."),
    85: ("Falling-Sand Factory Automation", ("sand-factory", "falling-sand-lab"), "Commercial sand-factory reference; represented by original Roc `sand-factory`."),
    90: ("Bullet Heaven / Survivors-like", ("horde-vanguard", "horde-survival"), "Commercial bullet-heaven IP reference; represented by original Roc `horde-vanguard` and `horde-survival`."),
    95: ("Poker-Hand Roguelike Deckbuilder", ("deck-delver", "holdem", "poker-dice"), "Commercial poker-deckbuilder IP reference; represented by `deck-delver` and `poker-dice`."),
    107: ("Turn-Based Mecha Tactics Roguelike", ("bastion-turn", "hex-tactics"), "Commercial tactical roguelike IP reference; represented by original Roc `bastion-turn`."),
    127: ("Spatial Portal Puzzle", ("mirror-vault", "mirror-lasers", "gravity-flip"), "Commercial spatial-puzzle IP reference; represented by `mirror-vault` and `gravity-flip`."),
    128: ("Spatial Portal Puzzle", ("mirror-vault", "mirror-lasers", "gravity-flip"), "Commercial spatial-puzzle IP reference; represented by `mirror-vault` and `gravity-flip`."),
    151: ("Bridge Structural Physics Puzzle", ("bridge-builder",), "Commercial bridge-physics IP reference; represented by original Roc `bridge-builder`."),
    152: ("Bridge Structural Physics Puzzle", ("bridge-builder",), "Commercial bridge-physics IP reference; represented by original Roc `bridge-builder`."),
    153: ("Bridge Structural Physics Puzzle", ("bridge-builder",), "Commercial bridge-physics IP reference; represented by original Roc `bridge-builder`."),
    157: ("Colony Management Sim", ("colony", "ant-colony-sim"), "Commercial colony-sim IP reference; represented by `colony`."),
    158: ("Factory Automation Sim", ("sand-factory", "colony"), "Commercial factory-automation IP reference; represented by `sand-factory`."),
    159: ("3D Factory Automation Sim", ("sand-factory", "colony"), "Commercial factory-automation IP reference; represented by `sand-factory`."),
    160: ("Interstellar Factory Automation", ("sand-factory", "star-sector-bbs"), "Commercial factory-automation IP reference; represented by `sand-factory`."),
    356: ("Battle-Royale Falling-Block Puzzle", ("tetromino-well", "chain-blobs"), "Commercial falling-block IP reference; represented by `tetromino-well`."),
    358: ("Battle-Royale Maze Arcade", ("chomper-maze",), "Commercial maze-arcade IP reference; represented by `chomper-maze`."),
    382: ("Precision Time-Attack Ghost Racing", ("apex-chrono", "slipstream-sleds", "gravity-slalom"), "Commercial ghost-racing IP reference; represented by original Roc `apex-chrono` and `slipstream-sleds`."),
    425: ("Classic Maze-Chase Arcade", ("chomper-maze",), "Commercial arcade IP reference; represented by clean-room original `chomper-maze`."),
    426: ("Classic Maze-Chase Arcade", ("chomper-maze",), "Commercial arcade IP reference; represented by clean-room original `chomper-maze`."),
    427: ("Formation Space Shooter Arcade", ("star-swarm", "space-invaders"), "Commercial arcade IP reference; represented by clean-room original `star-swarm`."),
    428: ("Formation Space Shooter Arcade", ("star-swarm", "space-invaders"), "Commercial arcade IP reference; represented by clean-room original `star-swarm`."),
    432: ("Horizontal Scrolling Rescue Shooter", ("defender-scroll",), "Commercial arcade IP reference; represented by clean-room original `defender-scroll`."),
    433: ("Horizontal Scrolling Rescue Shooter", ("defender-scroll",), "Commercial arcade IP reference; represented by clean-room original `defender-scroll`."),
    434: ("Twin-Stick Arena Arcade", ("twinstick-arena", "pacifism"), "Commercial arcade IP reference; represented by `twinstick-arena`."),
    435: ("Segmented Grid Arcade Shooter", ("centipede-trail",), "Commercial arcade IP reference; represented by clean-room original `centipede-trail`."),
    436: ("Segmented Grid Arcade Shooter", ("centipede-trail",), "Commercial arcade IP reference; represented by clean-room original `centipede-trail`."),
    437: ("Vector Tube Shooter Arcade", ("tempest-tunnel",), "Commercial arcade IP reference; represented by clean-room original `tempest-tunnel`."),
    439: ("Single-Screen Ladder Platformer", ("girder-climb",), "Commercial arcade IP reference; represented by clean-room original `girder-climb`."),
    440: ("Single-Screen Ladder Platformer", ("girder-climb",), "Commercial arcade IP reference; represented by clean-room original `girder-climb`."),
    443: ("Subterranean Tunnel Arcade", ("tunnel-digger",), "Commercial arcade IP reference; represented by clean-room original `tunnel-digger`."),
    444: ("Flapping Aerial Duel Arcade", ("joust-flap",), "Commercial arcade IP reference; represented by clean-room original `joust-flap`."),
    447: ("Light-Cycle Trail Arcade", ("light-trails", "snake-arena"), "Commercial arcade IP reference; represented by `light-trails`."),
    450: ("Room-Clearing Robot Maze Shooter", ("berzerk-rooms",), "Commercial arcade IP reference; represented by clean-room original `berzerk-rooms`."),
    451: ("Room-Clearing Robot Maze Shooter", ("berzerk-rooms",), "Commercial arcade IP reference; represented by clean-room original `berzerk-rooms`."),
    452: ("First-Person Vector Tank Arcade", ("vector-tank",), "Commercial arcade IP reference; represented by clean-room original `vector-tank`."),
    466: ("Isometric Marble Rolling Arcade", ("marble-roll",), "Commercial arcade IP reference; represented by clean-room original `marble-roll`."),
    467: ("Top-Down Arcade Dungeon Crawler", ("gauntlet-crawl",), "Commercial arcade IP reference; represented by clean-room original `gauntlet-crawl`."),
    489: ("Single-Screen Bubble Platformer", ("bubble-keep",), "Commercial arcade IP reference; represented by clean-room original `bubble-keep`."),
    490: ("Brick-Breaker Paddle Arcade", ("bricks", "paddle-ball"), "Commercial arcade IP reference; represented by `bricks` and `paddle-ball`."),
    491: ("Area-Slicing Territory Arcade", ("stix-slice",), "Commercial arcade IP reference; represented by clean-room original `stix-slice`."),
    501: ("Side-Scrolling Beat-'em-up", ("street-brawler",), "Commercial beat-'em-up IP reference; represented by original Roc `street-brawler`."),
    543: ("Vertical-Descent Action Roguelike", ("well-plunge",), "Commercial vertical-roguelike IP reference; represented by clean-room original `well-plunge`."),
    553: ("Arcade Outrun-Style Racing", ("apex-chrono", "slipstream-sleds", "lantern-karts"), "Commercial arcade-racing IP reference; represented by `apex-chrono` and `slipstream-sleds`."),
    583: ("Modern Side-Scrolling Beat-'em-up", ("street-brawler",), "Commercial beat-'em-up IP reference; represented by original Roc `street-brawler`."),
    605: ("Radial Rhythm-Dodge Survival", ("hex-pulse",), "Commercial radial-dodge IP reference; represented by clean-room original `hex-pulse`."),
    630: ("Falling-Block Rhythm Puzzle", ("tetromino-well", "rhythm-lanes"), "Commercial falling-block IP reference; represented by `tetromino-well`."),
    631: ("Color-Chain & Falling-Block Puzzle", ("chain-blobs", "tetromino-well"), "Commercial chain-puzzle IP reference; represented by `chain-blobs` and `tetromino-well`."),
    634: ("Gravity-Flipping Precision Platformer", ("gravity-flip",), "Commercial gravity-platformer IP reference; represented by clean-room original `gravity-flip`."),
    635: ("Precision Platformer with Death Replay", ("echo-spire", "gravity-flip"), "Commercial precision-platformer IP reference; represented by original Roc `echo-spire`."),
    636: ("Precision Platformer with Multi-Replay", ("echo-spire",), "Commercial precision-platformer IP reference; represented by `echo-spire` with simultaneous multi-replay overlay."),
    794: ("Programmable MMO Strategy", ("core-arena", "diplomacy-at-dawn"), "Commercial programming-MMO reference; represented by `core-arena`."),
    808: ("Assembly Logic-Node Puzzle", ("signal-circuit", "core-arena"), "Commercial assembly-puzzle IP reference; represented by `signal-circuit` and `core-arena`."),
    809: ("Circuit & Microcontroller Puzzle", ("signal-circuit", "wireworld-lab"), "Commercial circuit-puzzle IP reference; represented by `signal-circuit`."),
    821: ("Boolean Logic-Gate Computer Builder", ("signal-circuit", "wireworld-lab"), "Commercial logic-gate IP reference; represented by `signal-circuit` and `wireworld-lab`."),
    827: ("Interactive Logic-Gate Tutorial", ("signal-circuit", "wireworld-lab"), "Named educational logic-gate reference; represented by `signal-circuit`."),
    858: ("Modular Signal-Routing Puzzle", ("signal-circuit",), "Commercial signal-puzzle IP reference; represented by `signal-circuit`."),
    878: ("Traditional ASCII Roguelike (OSS)", ("rogue-fov-dungeon", "abyss-ledger", "emberhold"), "Open-source traditional roguelike reference; represented by `rogue-fov-dungeon`."),
    888: ("Minimalist Text Idle/Incremental", ("ember-engine-idle", "brass-lantern-if"), "Named text-idle reference; represented by original Roc `ember-engine-idle`."),
    891: ("Exponential Idle/Incremental", ("ember-engine-idle",), "Named incremental-sim reference; represented by `ember-engine-idle`."),
    966: ("Deductive Mystery Investigation", ("archivists-conspiracy",), "Commercial deduction IP reference; represented by original Roc `archivists-conspiracy`."),
    967: ("Deductive Mystery Investigation", ("archivists-conspiracy",), "Commercial deduction IP reference; represented by original Roc `archivists-conspiracy`."),
    971: ("Language-Deciphering Puzzle", ("lexicon-ledger", "cryptogram"), "Commercial language-puzzle IP reference; represented by `lexicon-ledger`."),
    1105: ("Precision Time-Attack Ghost Racing", ("apex-chrono", "slipstream-sleds"), "Commercial ghost-racing IP reference; represented by `apex-chrono`."),
    1106: ("Precision Time-Attack Ghost Racing", ("apex-chrono", "slipstream-sleds"), "Commercial ghost-racing IP reference; represented by `apex-chrono`."),
    1138: ("Open-Source Voxel Sandbox Engine (OSS)", ("sand-factory", "colony"), "Open-source voxel engine (formerly Minetest) reference; represented by Roc sandbox apps."),
    1192: ("Async Long-Term Grand Strategy", ("diplomacy-at-dawn", "bastion-turn", "ghost-armada"), "Commercial async grand-strategy IP reference; represented by `diplomacy-at-dawn` and `ghost-armada`."),
    1200: ("Turn-Based Grid Tactics", ("bastion-turn", "hex-tactics"), "Commercial tactics IP reference; represented by `bastion-turn` and `hex-tactics`."),
    1202: ("Async Turn-Based Web Tactics", ("bastion-turn", "diplomacy-at-dawn", "hex-tactics"), "Community async tactics reference; represented by `bastion-turn` and `diplomacy-at-dawn`."),
}

# Range-based genre & original Roc counterpart classification for all remaining reference-ip entries.
# Ensures every single reference-ip entry has an accurate domain genre and verified closest_roc_apps.
REFERENCE_RANGE_DEFAULTS: tuple[tuple[int, int, str, tuple[str, ...]], ...] = (
    # Set 1 (#28445)
    (1, 25, "Sandbox / Falling-Sand / Hacking", ("falling-sand-lab", "sand-factory", "core-arena")),
    (26, 65, "Action Roguelike / Sandbox / Classic", ("abyss-ledger", "horde-vanguard", "falling-sand-lab")),
    (66, 95, "Roguelike / Falling-Sand / Deckbuilder", ("abyss-ledger", "rogue-fov-dungeon", "deck-delver", "sand-factory")),
    (96, 125, "Roguelike / Bullet-Heaven / Tactics", ("abyss-ledger", "horde-vanguard", "bastion-turn", "deck-delver")),
    # Set 2 (#28446)
    (126, 155, "Physics Sandbox / Contraption Puzzle", ("bridge-builder", "particle-playground", "arc-sling")),
    (156, 166, "Colony Sim / Factory Automation", ("sand-factory", "colony", "ant-colony-sim")),
    (167, 186, "Physics Combat / Destruction / Off-Road", ("stunt-bike-trials", "street-brawler", "bridge-builder")),
    (187, 221, "Sandbox / Colony / Survival Craft", ("colony", "falling-sand-lab", "sand-factory", "star-sector-bbs")),
    # Set 3 (#28448)
    (222, 240, "Large-Scale Warfare / Survival MP", ("diplomacy-at-dawn", "ghost-armada", "citadel-duel")),
    (241, 324, "MMORPG / Virtual World", ("guildhall-frontier", "heirloom-bazaar", "dragon-inn-door")),
    (325, 358, "Tactical Shooter / Extraction / Battle Royale", ("twinstick-arena", "citadel-duel", "tetromino-well")),
    (359, 397, "Survival MP / Open-World Racing / Co-op", ("apex-chrono", "guildhall-frontier", "slipstream-sleds")),
    # Set 4 (#28449)
    (398, 424, "Async / Browser Grand Strategy & Tycoon", ("diplomacy-at-dawn", "star-sector-bbs", "heirloom-bazaar")),
    (425, 453, "Golden-Age Classic Arcade Cabinet", ("chomper-maze", "star-swarm", "defender-scroll", "berzerk-rooms")),
    (454, 466, "Classic Arcade Racing & Action", ("apex-chrono", "slipstream-sleds", "lantern-karts", "marble-roll")),
    (467, 498, "Classic Shmup / Run-n-Gun / Arcade Puzzle", ("star-swarm", "gauntlet-crawl", "bricks", "stix-slice")),
    (499, 527, "Classic Beat-'em-up & Fighting Arcade", ("street-brawler", "citadel-duel")),
    (528, 542, "Arcade Sports / Light-Gun / Rhythm", ("rhythm-lanes", "beat-cascade", "hex-pulse", "paddle-ball")),
    # Set 5 (#28450)
    (543, 552, "Modern Arcade Revival", ("well-plunge", "echo-spire", "chomper-maze")),
    (553, 565, "Modern Arcade Racing & Flight Combat", ("apex-chrono", "slipstream-sleds", "lantern-karts", "cave-copter")),
    (566, 589, "Fast Action / Boomer Shooter / Beat-'em-up", ("street-brawler", "twinstick-arena", "well-plunge")),
    (590, 604, "Twin-Stick / Bullet-Heaven / Modern Shmup", ("horde-vanguard", "twinstick-arena", "pacifism", "star-swarm")),
    (605, 615, "Rhythm & Rhythm-Action", ("hex-pulse", "rhythm-lanes", "beat-cascade")),
    (616, 628, "Modern Fighting & Local Arena", ("street-brawler", "citadel-duel")),
    (629, 645, "Modern Arcade Puzzle & Precision Platformer", ("echo-spire", "gravity-flip", "tetromino-well", "chain-blobs")),
    # Set 7 (#28452)
    (794, 807, "Programming Battle / Hacking Sim", ("core-arena", "vaultbreak")),
    (808, 827, "Assembly / Circuit / Logic-Gate Puzzle", ("signal-circuit", "wireworld-lab", "core-arena")),
    (828, 861, "Automation / Programming / Bot-Battle Sim", ("core-arena", "signal-circuit", "sand-factory")),
    (864, 876, "Cybersecurity & Terminal Hacking Sim", ("core-arena", "vaultbreak", "signal-circuit")),
    # Set 8 (#28453)
    (877, 887, "Traditional ASCII / CLI Roguelike", ("rogue-fov-dungeon", "abyss-ledger", "emberhold")),
    (888, 893, "Text-Based Idle / Incremental", ("ember-engine-idle", "brass-lantern-if")),
    (894, 916, "Investigation / OS-Desktop / Stealth Hacking", ("archivists-conspiracy", "vaultbreak", "brass-lantern-if")),
    (917, 924, "Diegetic Cockpit / Submarine / Radar Sim", ("sonar-hunt", "drift-salvage", "lunar-lander")),
    (925, 950, "Multi-Window / Meta-Desktop / Fourth-Wall", ("archivists-conspiracy", "ember-engine-idle", "deck-delver")),
    # Set 9 (#28454)
    (951, 965, "Non-Euclidean / 4D / Perspective Puzzle", ("mirror-vault", "mirror-lasers", "axiom-blocks")),
    (966, 986, "Deduction / Language / Sokoban Puzzle", ("archivists-conspiracy", "lexicon-ledger", "sokoban", "axiom-blocks")),
    (987, 1006, "Rhythm-Action / Physics Comedy / Asymmetric Co-op", ("hex-pulse", "vaultbreak", "rhythm-lanes")),
    (1007, 1028, "Tactical / Inventory Roguelike & Co-op Horror", ("deck-delver", "abyss-ledger", "pentomino-tiling")),
    (1029, 1042, "Precision / Turn-Based Duel & Party Co-op", ("citadel-duel", "street-brawler", "bastion-turn")),
    (1043, 1075, "Narrative Indie / Spatial Puzzle / Horror", ("brass-lantern-if", "archivists-conspiracy", "mirror-vault")),
    # Set 10 (#28455)
    (1076, 1097, "CRPG / VRMMO / Anime-Inspired World", ("guildhall-frontier", "dragon-inn-door", "bloodline-ascent")),
    (1098, 1113, "RTS / MOBA / Ghost Racing / ARPG", ("apex-chrono", "bastion-turn", "citadel-duel", "abyss-ledger")),
    (1114, 1143, "UGC Sandbox / VR Social / Arena Shooter", ("launchpad", "lounge", "twinstick-arena", "citadel-duel")),
    (1144, 1188, "VRMMO / Action RPG / Soulslike / MOBA", ("guildhall-frontier", "abyss-ledger", "bloodline-ascent", "citadel-duel")),
    (1189, 1214, "Long-Term Async Tactics & Autobattler", ("diplomacy-at-dawn", "bastion-turn", "ghost-armada", "hex-tactics")),
)


def slugify(value: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", value.lower()).strip("-")


def scan_repo_state(
    apps_dir: Path = APPS_DIR,
    system_registry_path: Path = SYSTEM_REGISTRY_PATH,
    vendored_cartridges_path: Path = VENDORED_CARTRIDGES_PATH,
    app_metadata_path: Path = APP_METADATA_PATH,
) -> dict[str, Any]:
    """Dynamically scan live repo manifests, VMs, vendored cartridges, and app metadata."""
    apps: dict[str, dict[str, Any]] = {}
    for toml_path in sorted(apps_dir.glob("*/app.toml")):
        slug = toml_path.parent.name
        parsed = tomllib.loads(toml_path.read_text(encoding="utf-8"))
        app_section = parsed.get("app", {})
        prog_section = parsed.get("program", {})
        plat_section = parsed.get("platforms", {})
        apps[slug] = {
            "slug": slug,
            "name": app_section.get("name", slug),
            "summary": app_section.get("summary", app_section.get("description", "")),
            "kind": prog_section.get("kind", ""),
            "supported_platforms": list(plat_section.get("supported", [])),
        }

    sr_text = system_registry_path.read_text(encoding="utf-8")
    system_ids = re.findall(r'systemId:\s*"([^"]+)"', sr_text)
    # Extract displayName paired with systemId where available.
    system_display: dict[str, str] = {}
    for match in re.finditer(r'systemId:\s*"([^"]+)"[\s\S]{0,300}?displayName:\s*"([^"]+)"', sr_text):
        system_display[match.group(1)] = match.group(2)

    vendored_raw = json.loads(vendored_cartridges_path.read_text(encoding="utf-8"))
    counts_by_system = dict(vendored_raw.get("countsBySystem", {}))
    total_cartridges = int(vendored_raw.get("totalCartridges", len(vendored_raw.get("cartridges", []))))

    meta_raw = json.loads(app_metadata_path.read_text(encoding="utf-8"))
    vocab_apps: dict[str, set[str]] = {}
    vocab_fields: dict[str, set[str]] = {}
    for app_slug, entry in meta_raw.items():
        if not isinstance(entry, dict):
            continue
        for field in ("tags", "genres", "topics"):
            for item in entry.get(field, []):
                tok = str(item).strip().lower()
                if tok:
                    vocab_apps.setdefault(tok, set()).add(app_slug)
                    vocab_fields.setdefault(tok, set()).add(field)
        cat = entry.get("category")
        if isinstance(cat, str) and cat.strip():
            tok = cat.strip().lower()
            vocab_apps.setdefault(tok, set()).add(app_slug)
            vocab_fields.setdefault(tok, set()).add("category")

    return {
        "apps": apps,
        "system_ids": system_ids,
        "system_id_set": set(system_ids),
        "system_display": system_display,
        "vendored_counts_by_system": counts_by_system,
        "vendored_total_cartridges": total_cartridges,
        "metadata_app_count": len(meta_raw),
        "metadata_vocab_apps": {k: sorted(v) for k, v in vocab_apps.items()},
        "metadata_vocab_fields": {k: sorted(v) for k, v in vocab_fields.items()},
    }


def _reference_genre_for_id(entry_id: int) -> tuple[str, tuple[str, ...]]:
    for lo, hi, genre, candidates in REFERENCE_RANGE_DEFAULTS:
        if lo <= entry_id <= hi:
            return genre, candidates
    return ("General Reference", ("launchpad",))


def build_reconciliation(repo_state: dict[str, Any]) -> dict[str, Any]:
    """Classify all 1,413 entries (1,214 numbered + 199 tags) deterministically against live repo state."""
    apps = repo_state["apps"]
    system_id_set = repo_state["system_id_set"]
    system_display = repo_state["system_display"]
    vendored_counts = repo_state["vendored_counts_by_system"]
    vocab_apps = repo_state["metadata_vocab_apps"]
    vocab_fields = repo_state["metadata_vocab_fields"]

    # Build normalized lookup for dynamic VM auto-matching (outside hardware targets).
    vm_norm_lookup: dict[str, str] = {}
    for sid in repo_state["system_ids"]:
        vm_norm_lookup[slugify(sid)] = sid
        if sid in system_display:
            vm_norm_lookup[slugify(system_display[sid])] = sid

    entry_by_id = {eid: name for eid, _, _, name in CANONICAL_ENTRIES}

    numbered_records: list[dict[str, Any]] = []
    hardware_records: list[dict[str, Any]] = []
    bucket_counts: Counter[str] = Counter()
    issue_breakdowns: dict[int, Counter[str]] = {}

    for eid, issue_num, set_num, name in CANONICAL_ENTRIES:
        issue_breakdowns.setdefault(issue_num, Counter())
        name_slug = slugify(name)

        # 1. Hardware / platform target (Set 6/10, #646-#793)
        if HARDWARE_START_ID <= eid <= HARDWARE_END_ID:
            hw_class, era, display, inputs, vm_adapters, roc_hosts, compat_issues, target_note = HARDWARE_TARGET_SPECS[eid]
            verified_vms = [vm for vm in vm_adapters if vm in system_id_set]
            vm_cart_total = sum(int(vendored_counts.get(vm, 0)) for vm in verified_vms)
            rec = {
                "entry_id": f"#{eid}",
                "numeric_id": eid,
                "kind": "numbered",
                "issue": issue_num,
                "set_number": set_num,
                "verbatim": name,
                "classification": "platform-target",
                "bucket": "platform-target",
                "hardware_class": hw_class,
                "era": era,
                "display": display,
                "inputs": inputs,
                "vm_adapters": verified_vms,
                "vm_vendored_cartridges": vm_cart_total,
                "roc_hosts": list(roc_hosts),
                "compat_issues": list(compat_issues),
                "doc_ref": "doc/roc-arcade-program/platforms/HARDWARE_TARGETS.md",
                "notes": target_note,
            }
            numbered_records.append(rec)
            hardware_records.append(rec)
            bucket_counts["platform-target"] += 1
            issue_breakdowns[issue_num]["platform-target"] += 1
            continue

        # 2. Verified duplicate / alias
        if eid in ALIAS_MAPPINGS:
            target_id, reason = ALIAS_MAPPINGS[eid]
            rec = {
                "entry_id": f"#{eid}",
                "numeric_id": eid,
                "kind": "numbered",
                "issue": issue_num,
                "set_number": set_num,
                "verbatim": name,
                "classification": f"alias-of:#{target_id}",
                "bucket": "alias-of",
                "target_entry_id": f"#{target_id}",
                "target_verbatim": entry_by_id[target_id],
                "notes": reason,
            }
            numbered_records.append(rec)
            bucket_counts["alias-of"] += 1
            issue_breakdowns[issue_num]["alias-of"] += 1
            continue

        # 3. Direct VM support (curated OR dynamic exact match in system-registry.mjs)
        if eid in DIRECT_VM_MAPPINGS:
            sid, vm_note = DIRECT_VM_MAPPINGS[eid]
            if sid in system_id_set:
                rec = {
                    "entry_id": f"#{eid}",
                    "numeric_id": eid,
                    "kind": "numbered",
                    "issue": issue_num,
                    "set_number": set_num,
                    "verbatim": name,
                    "classification": f"vm-supported:{sid}",
                    "bucket": "vm-supported",
                    "system_id": sid,
                    "vendored_cartridges": int(vendored_counts.get(sid, 0)),
                    "notes": vm_note,
                }
                numbered_records.append(rec)
                bucket_counts["vm-supported"] += 1
                issue_breakdowns[issue_num]["vm-supported"] += 1
                continue
        elif name_slug in vm_norm_lookup:
            sid = vm_norm_lookup[name_slug]
            rec = {
                "entry_id": f"#{eid}",
                "numeric_id": eid,
                "kind": "numbered",
                "issue": issue_num,
                "set_number": set_num,
                "verbatim": name,
                "classification": f"vm-supported:{sid}",
                "bucket": "vm-supported",
                "system_id": sid,
                "vendored_cartridges": int(vendored_counts.get(sid, 0)),
                "notes": f"Dynamically matched registered VM `{sid}` in system-registry.mjs.",
            }
            numbered_records.append(rec)
            bucket_counts["vm-supported"] += 1
            issue_breakdowns[issue_num]["vm-supported"] += 1
            continue

        # 4. Direct implemented app (curated OR dynamic slug match in pkgs/id/apps/)
        if eid in DIRECT_IMPLEMENTED_MAPPINGS:
            slug, impl_note = DIRECT_IMPLEMENTED_MAPPINGS[eid]
            if slug in apps:
                rec = {
                    "entry_id": f"#{eid}",
                    "numeric_id": eid,
                    "kind": "numbered",
                    "issue": issue_num,
                    "set_number": set_num,
                    "verbatim": name,
                    "classification": f"implemented:{slug}",
                    "bucket": "implemented",
                    "app_slug": slug,
                    "app_name": apps[slug]["name"],
                    "notes": impl_note,
                }
                numbered_records.append(rec)
                bucket_counts["implemented"] += 1
                issue_breakdowns[issue_num]["implemented"] += 1
                continue
            # Graceful degrade if app were ever removed
            rec = {
                "entry_id": f"#{eid}",
                "numeric_id": eid,
                "kind": "numbered",
                "issue": issue_num,
                "set_number": set_num,
                "verbatim": name,
                "classification": f"planned-original:{slug}",
                "bucket": "planned-original",
                "planned_slug": slug,
                "notes": f"Expected app `{slug}` not currently present in pkgs/id/apps/; queued as planned original.",
            }
            numbered_records.append(rec)
            bucket_counts["planned-original"] += 1
            issue_breakdowns[issue_num]["planned-original"] += 1
            continue

        # 5. Planned original concept (auto-upgrades to implemented:<slug> if pkgs/id/apps/<slug>/app.toml lands!)
        if eid in PLANNED_ORIGINAL_MAPPINGS:
            pslug, pgenre, pnote = PLANNED_ORIGINAL_MAPPINGS[eid]
            if pslug in apps:
                rec = {
                    "entry_id": f"#{eid}",
                    "numeric_id": eid,
                    "kind": "numbered",
                    "issue": issue_num,
                    "set_number": set_num,
                    "verbatim": name,
                    "classification": f"implemented:{pslug}",
                    "bucket": "implemented",
                    "app_slug": pslug,
                    "app_name": apps[pslug]["name"],
                    "original_genre": pgenre,
                    "notes": f"Auto-upgraded from planned-original to implemented via `pkgs/id/apps/{pslug}/app.toml`.",
                }
                numbered_records.append(rec)
                bucket_counts["implemented"] += 1
                issue_breakdowns[issue_num]["implemented"] += 1
                continue
            rec = {
                "entry_id": f"#{eid}",
                "numeric_id": eid,
                "kind": "numbered",
                "issue": issue_num,
                "set_number": set_num,
                "verbatim": name,
                "classification": f"planned-original:{pslug}",
                "bucket": "planned-original",
                "planned_slug": pslug,
                "original_genre": pgenre,
                "notes": pnote,
            }
            numbered_records.append(rec)
            bucket_counts["planned-original"] += 1
            issue_breakdowns[issue_num]["planned-original"] += 1
            continue

        # 6. Dynamic exact slug auto-upgrade for newly added apps (excluding known false collisions)
        if eid not in SLUG_COLLISION_EXCLUSIONS and name_slug in apps:
            rec = {
                "entry_id": f"#{eid}",
                "numeric_id": eid,
                "kind": "numbered",
                "issue": issue_num,
                "set_number": set_num,
                "verbatim": name,
                "classification": f"implemented:{name_slug}",
                "bucket": "implemented",
                "app_slug": name_slug,
                "app_name": apps[name_slug]["name"],
                "notes": f"Dynamically matched existing Roc app `pkgs/id/apps/{name_slug}/app.toml`.",
            }
            numbered_records.append(rec)
            bucket_counts["implemented"] += 1
            issue_breakdowns[issue_num]["implemented"] += 1
            continue

        # 7. Commercial / Named Reference IP (annotated with original genre + verified closest_roc_apps)
        if eid in CURATED_REFERENCE_ANNOTATIONS:
            orig_genre, candidates, ref_note = CURATED_REFERENCE_ANNOTATIONS[eid]
        else:
            orig_genre, candidates = _reference_genre_for_id(eid)
            ref_note = f"Named commercial/external IP reference ({orig_genre}); never cloned — tracked for clean-room original genre inspiration."
        closest = [s for s in candidates if s in apps]
        rec = {
            "entry_id": f"#{eid}",
            "numeric_id": eid,
            "kind": "numbered",
            "issue": issue_num,
            "set_number": set_num,
            "verbatim": name,
            "classification": "reference-ip",
            "bucket": "reference-ip",
            "original_genre": orig_genre,
            "closest_roc_apps": closest,
            "notes": ref_note,
        }
        numbered_records.append(rec)
        bucket_counts["reference-ip"] += 1
        issue_breakdowns[issue_num]["reference-ip"] += 1

    # Classify all 199 Line-48 taxonomy tags from #28438
    tag_records: list[dict[str, Any]] = []
    issue_breakdowns[28438] = Counter()
    for tid, tname in CANONICAL_TAGS:
        direct_aliases, mapped_tokens, note = TAG_COVERAGE_SPECS[tid]
        tslug = slugify(tname)
        direct_hits = []
        if tslug in vocab_apps:
            direct_hits.append(tslug)
        for alias in direct_aliases:
            if alias in vocab_apps and alias not in direct_hits:
                direct_hits.append(alias)

        if direct_hits:
            matched_apps: set[str] = set()
            matched_sources: set[str] = set()
            for tok in direct_hits:
                matched_apps.update(vocab_apps.get(tok, []))
                matched_sources.update(vocab_fields.get(tok, []))
            trec = {
                "entry_id": f"T{tid}",
                "numeric_id": tid,
                "kind": "tag",
                "issue": 28438,
                "verbatim": tname,
                "classification": "tag-present",
                "bucket": "tag-present",
                "matched_tokens": direct_hits,
                "metadata_fields": sorted(matched_sources),
                "app_count": len(matched_apps),
                "notes": note,
            }
            bucket_counts["tag-present"] += 1
            issue_breakdowns[28438]["tag-present"] += 1
        else:
            valid_mapped = [tok for tok in mapped_tokens if tok in vocab_apps]
            matched_apps = set()
            matched_sources = set()
            for tok in valid_mapped:
                matched_apps.update(vocab_apps.get(tok, []))
                matched_sources.update(vocab_fields.get(tok, []))
            trec = {
                "entry_id": f"T{tid}",
                "numeric_id": tid,
                "kind": "tag",
                "issue": 28438,
                "verbatim": tname,
                "classification": "tag-mapped",
                "bucket": "tag-mapped",
                "mapped_tokens": valid_mapped,
                "metadata_fields": sorted(matched_sources),
                "app_count": len(matched_apps),
                "notes": note,
            }
            bucket_counts["tag-mapped"] += 1
            issue_breakdowns[28438]["tag-mapped"] += 1
        tag_records.append(trec)

    per_issue_summary: dict[str, dict[str, Any]] = {}
    per_issue_summary["#28438"] = {
        "issue": 28438,
        "title": SPEC_ISSUES[28438]["title"],
        "total": len(tag_records),
        "buckets": dict(sorted(issue_breakdowns[28438].items())),
    }
    for issue_num in sorted(SET_ISSUES.keys()):
        meta = SET_ISSUES[issue_num]
        per_issue_summary[f"#{issue_num}"] = {
            "issue": issue_num,
            "set_number": meta["set_number"],
            "title": meta["title"],
            "range": f"#{meta['start_id']}-#{meta['end_id']}",
            "total": meta["count"],
            "buckets": dict(sorted(issue_breakdowns[issue_num].items())),
        }

    return {
        "schema": "id.roc-arcade-catalog-crosswalk/v1",
        "master_epic": "#28437",
        "hardware_targets_issue": "#28451",
        "taxonomy_issue": "#28438",
        "repo_snapshot": {
            "pkgs_id_apps_count": len(apps),
            "system_registry_vm_count": len(repo_state["system_ids"]),
            "system_registry_vms": list(repo_state["system_ids"]),
            "vendored_cartridges_total": repo_state["vendored_total_cartridges"],
            "app_metadata_entries": repo_state["metadata_app_count"],
            "app_metadata_vocabulary_size": len(vocab_apps),
        },
        "summary": {
            "total_entries": len(numbered_records) + len(tag_records),
            "numbered_entries": len(numbered_records),
            "tag_entries": len(tag_records),
            "hardware_targets_count": len(hardware_records),
            "buckets": {
                "implemented": bucket_counts["implemented"],
                "vm-supported": bucket_counts["vm-supported"],
                "platform-target": bucket_counts["platform-target"],
                "alias-of": bucket_counts["alias-of"],
                "reference-ip": bucket_counts["reference-ip"],
                "planned-original": bucket_counts["planned-original"],
                "tag-present": bucket_counts["tag-present"],
                "tag-mapped": bucket_counts["tag-mapped"],
            },
        },
        "per_issue": per_issue_summary,
        "entries": numbered_records,
        "tags": tag_records,
    }


def render_hardware_targets_md(crosswalk: dict[str, Any]) -> str:
    """Render doc/roc-arcade-program/platforms/HARDWARE_TARGETS.md covering 100% (148/148) of #28451."""
    hw_entries = [e for e in crosswalk["entries"] if e["bucket"] == "platform-target"]
    class_counts = Counter(e["hardware_class"] for e in hw_entries)
    vm_linked = sum(1 for e in hw_entries if e["vm_adapters"])
    snap = crosswalk["repo_snapshot"]

    lines: list[str] = [
        "# ROC Arcade Hardware & Platform Targets Ledger (`#28451` — 148/148 Systems)",
        "",
        "> Machine-generated and verified by `pkgs/id/scripts/reconcile_roc_arcade_catalog.py` (offline deterministic).",
        "> Completes **100% (148/148)** of GitHub issue `#28451` (`[ROC Arcade Catalog Set 6/10]`, entries `#646`–`#793`) under Master Epic `#28437`.",
        "",
        "## Overview & Acceptance Criteria Satisfaction",
        "",
        f"- **Covered Hardware Targets:** **{len(hw_entries)} / 148** (`#646`–`#793`, zero dropped entries).",
        f"- **Registered Cartridge-Machine VMs in `system-registry.mjs`:** **{snap['system_registry_vm_count']}** (`{', '.join(snap['system_registry_vms'])}`).",
        f"- **Hardware Targets Directly Mapped to Active VMs:** **{vm_linked} / {len(hw_entries)}** (linking live clean-room Zig/Roc/WASM cores + **{snap['vendored_cartridges_total']}** vendored commercial-safe cartridges).",
        f"- **Packaged Roc Apps Supporting 8-Platform Hosts:** **{snap['pkgs_id_apps_count']}** manifests in `pkgs/id/apps/` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).",
        "- **Acceptance Criteria (`#28451`):**",
        "  1. Every entry `#646`–`#793` is classified by hardware class, era, display resolution/aspect ratio, button/input profile, active VM adapters, and 8-platform Roc runtime target profile, linked to `#28451`, `#31813`, `#21467`, and `#28437`.",
        "  2. Every target system carries a dedicated platform-target specification note below (serving as the canonical platform-target dossier referenced by `catalog-crosswalk.json`).",
        "",
        "## Classification Breakdown (148 Targets)",
        "",
        "| Hardware Class | Count | Typical Display & Input Profile | Primary ID / Roc Integration Path |",
        "| --- | ---: | --- | --- |",
    ]
    class_descriptions = {
        "handheld": ("Classic dedicated portables (160x144 to 1280x720, D-pad/touch)", "Clean-room Zig WASM VMs (`gb`/`gbc`/`gba`/`genesis`/`psx`) + Launchpad virtual controller"),
        "hybrid-console": ("720p handheld / 1080p docked 16:9 + dual analog", "16:9 responsive `roc-web-wasm` & Web Gamepad standard profile"),
        "pc-handheld": ("x86_64 Linux/Windows (720p–1600p, full gamepad/trackpad/QWERTY)", "Tier-1 native 8-platform Roc hosts (`program`/`stdio`/`web`) + all 25 VMs"),
        "android-handheld": ("ARM Android (3:2, 4:3, 1:1, 16:9, dual-screen touch + gamepad)", "Launchpad `roc-web-wasm` PWA + Web Gamepad API + all 25 browser WASM VMs"),
        "linux-handheld": ("ARM Linux retro portables (4:3, 3:2, 1:1, 16:9; D-pad/dual-stick)", "ARM Linux `roc-stdio`/`roc-world` binaries + retro VMs + zero-touch ergonomics"),
        "fpga-handheld": ("Cycle-accurate FPGA portables (10:9 GB/GBC/GBA/console cores)", "Direct hardware counterparts to `gb`, `gbc`, `gba`, `nes`, `snes`, `genesis` VMs"),
        "micro-handheld": ("Ultra-compact keychain displays (96x64 to 240x240)", "Extreme low-res readability & instant save-state parity (`chip8`, `gb`, `gbc`)"),
        "home-console": ("1st–7th gen living-room consoles (4:3 CRT to 1080p HDMI)", "Clean-room Zig WASM VMs (`nes`/`snes`/`n64`/`genesis`/`psx`) + W3C Gamepad baselines"),
        "fpga-console": ("Dedicated hardware-accurate FPGA home consoles (1080p–4K)", "Cycle-accurate counterparts to `nes`, `snes`, `genesis`, `n64` VMs"),
        "multi-fpga": ("Open multi-system FPGA + ARM Linux (`MiSTer FPGA`)", "Mirrors 10 active retro/computer VMs + native ARM Linux Roc hosts"),
    }
    for hw_class, count in sorted(class_counts.items()):
        disp_desc, integ_desc = class_descriptions.get(hw_class, ("-", "-"))
        lines.append(f"| `{hw_class}` | {count} | {disp_desc} | {integ_desc} |")

    lines.extend([
        "",
        "## Complete 148-System Platform Target Matrix (`#646`–`#793`)",
        "",
        "| Entry | System Name (Verbatim) | Class | Era | Display / Aspect | Inputs / Buttons | Active VMs | Roc Hosts | Issues | Target Profile & Compatibility Note |",
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    ])
    for e in hw_entries:
        vms_str = ", ".join(f"`{v}`" for v in e["vm_adapters"]) if e["vm_adapters"] else "_none (host/ergonomics profile)_"
        hosts_str = "all 8" if len(e["roc_hosts"]) == 8 else ", ".join(f"`{h}`" for h in e["roc_hosts"])
        issues_str = ", ".join(e["compat_issues"])
        name_esc = e["verbatim"].replace("|", "\\|")
        note_esc = e["notes"].replace("|", "\\|")
        disp_esc = e["display"].replace("|", "\\|")
        inp_esc = e["inputs"].replace("|", "\\|")
        lines.append(
            f"| `{e['entry_id']}` | {name_esc} | `{e['hardware_class']}` | {e['era']} | {disp_esc} | {inp_esc} | {vms_str} | {hosts_str} | {issues_str} | {note_esc} |"
        )

    lines.append("")
    return "\n".join(lines)


def render_crosswalk_md(crosswalk: dict[str, Any]) -> str:
    """Render doc/roc-arcade-program/catalog-crosswalk.md covering 100% (1,413/1,413) of #28437."""
    s = crosswalk["summary"]
    b = s["buckets"]
    snap = crosswalk["repo_snapshot"]

    lines: list[str] = [
        "# ROC Arcade Catalog Crosswalk (`#28437` — All 1,413 Verbatim Entries)",
        "",
        "> Machine-generated and verified by `pkgs/id/scripts/reconcile_roc_arcade_catalog.py` (100% offline deterministic).",
        "> Reconciles every single entry across Master Epic `#28437`, Spec 1/3 `#28438` (199 Line-48 tags), and Sets 1–10 (`#28445`–`#28446`, `#28448`–`#28455`; 1,214 numbered entries `#1`–`#1214`, including all 148 hardware targets `#646`–`#793` in `#28451`).",
        "",
        "## Live Repository Snapshot",
        "",
        "| Metric | Value |",
        "| --- | ---: |",
        f"| Total Reconciled `#28437` Entries | **{s['total_entries']}** (`{s['numbered_entries']}` numbered + `{s['tag_entries']}` tags) |",
        f"| Existing `pkgs/id/apps/*/app.toml` Manifests | **{snap['pkgs_id_apps_count']}** |",
        f"| Registered VMs (`system-registry.mjs`) | **{snap['system_registry_vm_count']}** |",
        f"| Vendored Commercial-Safe Cartridges (`vendored-cartridges.json`) | **{snap['vendored_cartridges_total']}** |",
        f"| Enriched Launchpad Metadata Entries (`app-metadata.json`) | **{snap['app_metadata_entries']}** ({snap['app_metadata_vocabulary_size']} distinct vocab tokens) |",
        f"| Hardware Platform Targets (`#28451` -> `platforms/HARDWARE_TARGETS.md`) | **{s['hardware_targets_count']} / 148** |",
        "",
        "## Zero-Loss Classification Summary (1,413 / 1,413)",
        "",
        "| Bucket | Count | Scope | Semantics |",
        "| --- | ---: | --- | --- |",
        f"| `implemented:<slug>` | **{b['implemented']}** | Numbered (`#1`–`#1214`) | Verified existing app in `pkgs/id/apps/<slug>/app.toml` directly fulfilling classic/public-concept/generic entry |",
        f"| `vm-supported:<systemId>` | **{b['vm-supported']}** | Numbered (`#1`–`#1214`) | Verified registered VM in `pkgs/id-explorer/platforms/system-registry.mjs` (outside Set 6 hardware list) |",
        f"| `platform-target` | **{b['platform-target']}** | Numbered (`#646`–`#793`) | Complete `#28451` hardware/platform targets documented in [`platforms/HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md) |",
        f"| `alias-of:#<id>` | **{b['alias-of']}** | Numbered (`#1`–`#1214`) | Verified exact duplicate or speech-to-text alias pointing to canonical non-alias entry |",
        f"| `reference-ip` | **{b['reference-ip']}** | Numbered (`#1`–`#1214`) | Named commercial or external IP reference (never cloned); annotated with original genre & verified closest Roc counterparts |",
        f"| `planned-original:<slug>` | **{b['planned-original']}** | Numbered (`#1`–`#1214`) | Non-trademarked original concept on the roadmap (auto-upgrades to `implemented:<slug>` when manifest lands) |",
        f"| `tag-present` | **{b['tag-present']}** | Tags (`T1`–`T199`) | Direct exact/canonical tag or genre present verbatim in `pkgs/id-explorer/src/app-metadata.json` |",
        f"| `tag-mapped` | **{b['tag-mapped']}** | Tags (`T1`–`T199`) | Mapped to 1+ verified existing tokens in `app-metadata.json` with taxonomy bridge note |",
        f"| **TOTAL** | **{s['total_entries']}** | **100% Zero Loss** | `1,214` numbered entries + `199` Line-48 tags = **`1,413`** |",
        "",
        "## Per-Issue Breakdown (`#28438`, `#28445`–`#28455`)",
        "",
        "| Issue | Slice | Total | Breakdown |",
        "| --- | --- | ---: | --- |",
    ]
    for key, info in crosswalk["per_issue"].items():
        sl = info.get("range", "T1-T199 (Line-48 tags)")
        bstr = ", ".join(f"`{k}`: {v}" for k, v in info["buckets"].items())
        lines.append(f"| `{key}` | {sl} | {info['total']} | {bstr} |")

    lines.extend([
        "",
        "## Direct Implementations (`implemented:<slug>`)",
        "",
        "| Entry | Issue | Verbatim Entry | App Slug | App Name | Notes |",
        "| --- | --- | --- | --- | --- | --- |",
    ])
    for e in crosswalk["entries"]:
        if e["bucket"] == "implemented":
            lines.append(
                f"| `{e['entry_id']}` | `#{e['issue']}` | {e['verbatim'].replace('|', '\\|')} | `{e['app_slug']}` | {e['app_name']} | {e['notes'].replace('|', '\\|')} |"
            )

    lines.extend([
        "",
        "## Direct VM Support (`vm-supported:<systemId>`)",
        "",
        "| Entry | Issue | Verbatim Entry | VM `systemId` | Vendored Cartridges | Notes |",
        "| --- | --- | --- | --- | ---: | --- |",
    ])
    for e in crosswalk["entries"]:
        if e["bucket"] == "vm-supported":
            lines.append(
                f"| `{e['entry_id']}` | `#{e['issue']}` | {e['verbatim'].replace('|', '\\|')} | `{e['system_id']}` | {e['vendored_cartridges']} | {e['notes'].replace('|', '\\|')} |"
            )

    lines.extend([
        "",
        "## Planned Original Concepts (`planned-original:<slug>`)",
        "",
        "| Entry | Issue | Verbatim Entry | Planned Slug | Original Genre | Notes |",
        "| --- | --- | --- | --- | --- | --- |",
    ])
    for e in crosswalk["entries"]:
        if e["bucket"] == "planned-original":
            lines.append(
                f"| `{e['entry_id']}` | `#{e['issue']}` | {e['verbatim'].replace('|', '\\|')} | `{e['planned_slug']}` | {e.get('original_genre', '')} | {e['notes'].replace('|', '\\|')} |"
            )

    lines.extend([
        "",
        "## Verified Duplicate & STT Aliases (`alias-of:#<id>`)",
        "",
        "| Entry | Issue | Verbatim Entry | Canonical Target | Target Title | Reason |",
        "| --- | --- | --- | --- | --- | --- |",
    ])
    for e in crosswalk["entries"]:
        if e["bucket"] == "alias-of":
            lines.append(
                f"| `{e['entry_id']}` | `#{e['issue']}` | {e['verbatim'].replace('|', '\\|')} | `{e['target_entry_id']}` | {e['target_verbatim'].replace('|', '\\|')} | {e['notes'].replace('|', '\\|')} |"
            )

    lines.extend([
        "",
        "## Complete 1,214-Entry Crosswalk Table (`#1`–`#1214`)",
        "",
        "| ID | Issue | Verbatim Entry | Classification | Genre / Target Detail | Closest Roc Apps / VM |",
        "| --- | --- | --- | --- | --- | --- |",
    ])
    for e in crosswalk["entries"]:
        cls = e["classification"]
        if e["bucket"] == "implemented":
            detail = e["app_name"]
            counterpart = f"`{e['app_slug']}`"
        elif e["bucket"] == "vm-supported":
            detail = f"VM ({e['vendored_cartridges']} carts)"
            counterpart = f"`vm:{e['system_id']}`"
        elif e["bucket"] == "platform-target":
            detail = f"{e['hardware_class']} ({e['display']})"
            counterpart = ", ".join(f"`vm:{v}`" for v in e["vm_adapters"]) if e["vm_adapters"] else "[`HARDWARE_TARGETS.md`](platforms/HARDWARE_TARGETS.md)"
        elif e["bucket"] == "alias-of":
            detail = f"Alias of {e['target_verbatim']}"
            counterpart = f"`{e['target_entry_id']}`"
        elif e["bucket"] == "planned-original":
            detail = e.get("original_genre", "Planned Original")
            counterpart = f"`{e['planned_slug']}` (roadmap)"
        else:
            detail = e.get("original_genre", "Reference IP")
            counterpart = ", ".join(f"`{s}`" for s in e.get("closest_roc_apps", [])) or "-"
        lines.append(
            f"| `{e['entry_id']}` | `#{e['issue']}` | {e['verbatim'].replace('|', '\\|')} | `{cls}` | {detail.replace('|', '\\|')} | {counterpart} |"
        )

    lines.extend([
        "",
        "## Complete 199 Line-48 Taxonomy Tags (`#28438`, `T1`–`T199`)",
        "",
        "| Tag ID | Verbatim Tag | Bucket | Launchpad Tokens (`app-metadata.json`) | Matching Apps | Notes |",
        "| --- | --- | --- | --- | ---: | --- |",
    ])
    for t in crosswalk["tags"]:
        toks = t.get("matched_tokens") if t["bucket"] == "tag-present" else t.get("mapped_tokens", [])
        tok_str = ", ".join(f"`{tok}`" for tok in toks)
        lines.append(
            f"| `{t['entry_id']}` | `{t['verbatim']}` | `{t['bucket']}` | {tok_str} | {t['app_count']} | {t['notes'].replace('|', '\\|')} |"
        )

    lines.append("")
    return "\n".join(lines)


def validate_invariants(
    crosswalk: dict[str, Any],
    repo_state: dict[str, Any],
    hardware_md: str,
) -> list[str]:
    """Validate all strict crosswalk & hardware-target invariants. Returns list of error strings."""
    errors: list[str] = []
    entries = crosswalk["entries"]
    tags = crosswalk["tags"]
    apps = repo_state["apps"]
    system_id_set = repo_state["system_id_set"]
    vocab_apps = repo_state["metadata_vocab_apps"]

    # 1. Exact counts (zero-loss)
    if len(entries) != EXPECTED_NUMBERED_COUNT:
        errors.append(f"Expected {EXPECTED_NUMBERED_COUNT} numbered entries, found {len(entries)}")
    if len(tags) != EXPECTED_TAG_COUNT:
        errors.append(f"Expected {EXPECTED_TAG_COUNT} tag entries, found {len(tags)}")
    if len(entries) + len(tags) != EXPECTED_TOTAL_COUNT:
        errors.append(f"Expected {EXPECTED_TOTAL_COUNT} total entries, found {len(entries) + len(tags)}")

    # 2. Exact contiguous IDs
    num_ids = [e["numeric_id"] for e in entries]
    if num_ids != list(range(1, EXPECTED_NUMBERED_COUNT + 1)):
        errors.append("Numbered entry IDs are not strictly contiguous 1..1214")
    tag_ids = [t["numeric_id"] for t in tags]
    if tag_ids != list(range(1, EXPECTED_TAG_COUNT + 1)):
        errors.append("Tag IDs are not strictly contiguous 1..199")

    # 3. Bucket-specific invariants
    entry_map = {e["numeric_id"]: e for e in entries}
    hw_targets = []
    for e in entries:
        cls = e["classification"]
        bucket = e["bucket"]
        if not cls or not bucket:
            errors.append(f"Empty classification for {e['entry_id']}")
        if cls.startswith("implemented:"):
            slug = cls.split(":", 1)[1]
            if slug not in apps:
                errors.append(f"{e['entry_id']} claims implemented:{slug}, but pkgs/id/apps/{slug}/app.toml does not exist")
        elif cls.startswith("vm-supported:"):
            sid = cls.split(":", 1)[1]
            if sid not in system_id_set:
                errors.append(f"{e['entry_id']} claims vm-supported:{sid}, but {sid} is not in system-registry.mjs")
        elif cls == "platform-target":
            hw_targets.append(e)
            if not (HARDWARE_START_ID <= e["numeric_id"] <= HARDWARE_END_ID):
                errors.append(f"Unexpected platform-target outside #646..#793: {e['entry_id']}")
            for vm in e.get("vm_adapters", []):
                if vm not in system_id_set:
                    errors.append(f"{e['entry_id']} links unknown VM adapter {vm}")
            if f"`{e['entry_id']}`" not in hardware_md or e["verbatim"].replace("|", "\\|") not in hardware_md:
                errors.append(f"{e['entry_id']} ({e['verbatim']}) missing from HARDWARE_TARGETS.md")
        elif cls.startswith("alias-of:#"):
            tid = int(cls.split(":#", 1)[1])
            if tid not in entry_map:
                errors.append(f"{e['entry_id']} aliases missing target #{tid}")
            elif tid == e["numeric_id"]:
                errors.append(f"{e['entry_id']} self-aliases")
            elif entry_map[tid]["bucket"] == "alias-of":
                errors.append(f"{e['entry_id']} forms an alias chain to #{tid}")
        elif cls == "reference-ip":
            for slug in e.get("closest_roc_apps", []):
                if slug not in apps:
                    errors.append(f"{e['entry_id']} references non-existent closest_roc_app {slug}")
        elif cls.startswith("planned-original:"):
            pslug = cls.split(":", 1)[1]
            if not pslug:
                errors.append(f"{e['entry_id']} has empty planned-original slug")
        else:
            errors.append(f"Unknown classification format on {e['entry_id']}: {cls}")

    if len(hw_targets) != EXPECTED_HARDWARE_TARGET_COUNT:
        errors.append(f"Expected {EXPECTED_HARDWARE_TARGET_COUNT} platform-target entries (#646..#793), found {len(hw_targets)}")

    # 4. Tag invariants
    for t in tags:
        if t["bucket"] == "tag-present":
            toks = t.get("matched_tokens", [])
            if not toks:
                errors.append(f"{t['entry_id']} is tag-present without matched_tokens")
            for tok in toks:
                if tok not in vocab_apps:
                    errors.append(f"{t['entry_id']} matched_token {tok!r} missing from app-metadata.json")
        elif t["bucket"] == "tag-mapped":
            toks = t.get("mapped_tokens", [])
            if not toks:
                errors.append(f"{t['entry_id']} is tag-mapped without mapped_tokens")
            for tok in toks:
                if tok not in vocab_apps:
                    errors.append(f"{t['entry_id']} mapped_token {tok!r} missing from app-metadata.json")
        else:
            errors.append(f"Invalid tag bucket on {t['entry_id']}: {t['bucket']}")

    return errors


def parse_args(argv: list[str]) -> argparse.Namespace:
    """Strict operator argument parser (#3352): rejects any unknown flag, stray positional, or unexpected value with exit 2."""
    raw = list(argv)
    parser = argparse.ArgumentParser(
        prog="reconcile_roc_arcade_catalog.py",
        allow_abbrev=False,
        add_help=False,
        description="Zero-loss #28437 (1,413-entry) catalog crosswalk and #28451 (148-system) hardware targets reconciler.",
    )
    parser.add_argument(
        "-h",
        "--help",
        action="store_true",
        help="show this help message and exit",
    )
    mode = parser.add_mutually_exclusive_group(required=False)
    mode.add_argument("--write", action="store_true", help="Regenerate catalog-crosswalk.{json,md} and platforms/HARDWARE_TARGETS.md.")
    mode.add_argument("--check", action="store_true", help="Validate invariants and verify on-disk files match generated bytes.")
    parser.add_argument("--json", action="store_true", help="Print machine-readable JSON summary to stdout.")
    for tok in raw:
        if tok == "--":
            break
        if (tok.startswith("--") or tok.startswith("-h=")) and "=" in tok:
            parser.error(f"unexpected option value syntax: {tok}")
    args, unknown = parser.parse_known_args(raw)
    if unknown:
        parser.error(f"unrecognized arguments: {' '.join(unknown)}")
    if "--" in raw:
        parser.error("unrecognized arguments: --")
    if args.help:
        parser.print_help()
        raise SystemExit(0)
    if not (args.write or args.check):
        parser.error("one of the arguments --write --check is required")
    return args


def main(argv: list[str] | None = None) -> int:
    # Strict argument parsing BEFORE any filesystem inspection, writes, or subprocesses (#3352).
    args = parse_args(sys.argv[1:] if argv is None else argv)

    repo_state = scan_repo_state()
    crosswalk = build_reconciliation(repo_state)
    crosswalk_json_text = json.dumps(crosswalk, indent=2, ensure_ascii=False) + "\n"
    crosswalk_md_text = render_crosswalk_md(crosswalk)
    hardware_md_text = render_hardware_targets_md(crosswalk)

    errors = validate_invariants(crosswalk, repo_state, hardware_md_text)

    if args.write:
        if errors:
            for err in errors:
                print(f"reconcile_roc_arcade_catalog: INVARIANT ERROR: {err}", file=sys.stderr)
            return 1
        OUT_CROSSWALK_JSON.parent.mkdir(parents=True, exist_ok=True)
        OUT_HARDWARE_TARGETS_MD.parent.mkdir(parents=True, exist_ok=True)
        OUT_CROSSWALK_JSON.write_text(crosswalk_json_text, encoding="utf-8")
        OUT_CROSSWALK_MD.write_text(crosswalk_md_text, encoding="utf-8")
        OUT_HARDWARE_TARGETS_MD.write_text(hardware_md_text, encoding="utf-8")

    if args.check:
        expected_files = [
            (OUT_CROSSWALK_JSON, crosswalk_json_text),
            (OUT_CROSSWALK_MD, crosswalk_md_text),
            (OUT_HARDWARE_TARGETS_MD, hardware_md_text),
        ]
        for path, expected_text in expected_files:
            if not path.is_file():
                errors.append(f"Missing generated file: {path.relative_to(REPO_ROOT)}")
            else:
                on_disk = path.read_text(encoding="utf-8")
                if on_disk != expected_text:
                    errors.append(f"Out-of-date generated file (run --write): {path.relative_to(REPO_ROOT)}")

    summary_payload = {
        "ok": len(errors) == 0,
        "mode": "write" if args.write else "check",
        "repo_snapshot": crosswalk["repo_snapshot"],
        "summary": crosswalk["summary"],
        "per_issue": crosswalk["per_issue"],
        "errors": errors,
    }

    if args.json:
        print(json.dumps(summary_payload, indent=2, ensure_ascii=False))
    else:
        s = crosswalk["summary"]
        b = s["buckets"]
        status = "OK" if not errors else "FAIL"
        print(
            f"reconcile_roc_arcade_catalog [{status}]: "
            f"total={s['total_entries']} (numbered={s['numbered_entries']}, tags={s['tag_entries']}), "
            f"implemented={b['implemented']}, vm-supported={b['vm-supported']}, "
            f"platform-target={b['platform-target']}, alias-of={b['alias-of']}, "
            f"reference-ip={b['reference-ip']}, planned-original={b['planned-original']}, "
            f"tag-present={b['tag-present']}, tag-mapped={b['tag-mapped']}"
        )
        for err in errors:
            print(f"  ERROR: {err}", file=sys.stderr)

    return 0 if not errors else 1


if __name__ == "__main__":
    raise SystemExit(main())
