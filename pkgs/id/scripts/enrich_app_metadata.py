#!/usr/bin/env python3
"""Enrich every ID app with genres, tags, playStyle, era, mechanics, and media paths.

Argument contract (#3352):
  Every argument is declared and parsed strictly before any file write.
  Unknown flags or stray positionals exit with code 2.

Usage:
  enrich_app_metadata.py --write
  enrich_app_metadata.py --check
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[3]
APPS_DIR = REPO_ROOT / "pkgs" / "id" / "apps"
CENSUS_JSON = REPO_ROOT / "doc" / "roc-arcade-program" / "CENSUS.json"
OUT_JSON = REPO_ROOT / "pkgs" / "id-explorer" / "src" / "app-metadata.json"

FEATURED_IDS = {
    "echo-spire", "abyss-ledger", "guildhall-frontier", "core-arena",
    "street-brawler", "horde-vanguard", "deck-delver", "sand-factory",
    "chomper-maze", "tetromino-well", "axiom-blocks", "star-sector-bbs",
    "dragon-inn-door", "bastion-turn",
    "ember-engine-idle", "brass-lantern-if", "archivists-conspiracy", "lexicon-ledger",
    "orb-merge", "prism-match", "daily-lexicon", "arc-sling",
    "cage-sudoku", "riichi-mahjong", "chain-blobs", "stix-slice",
    "rune-caverns", "falling-sand-lab", "asteroids", "space-invaders",
    "pacifism", "twinstick-arena", "vector-tank", "chess", "shogi",
    "go", "sokoban", "basalt-borough", "loomdeep", "obsidian", "checklist",
    "notebook", "bookmarks",
}

REPLAY_OVERLAY_IDS = {
    "echo-spire", "abyss-ledger", "core-arena", "paper-comet",
    "sokoban", "cave-copter", "comet-rally", "sand-factory",
    "chomper-maze", "tetromino-well", "axiom-blocks",
    "orb-merge", "daily-lexicon", "arc-sling", "chain-blobs", "stix-slice",
}

PROGRESSION_IDS = {
    "abyss-ledger", "guildhall-frontier", "rune-caverns", "echo-spire",
    "core-arena", "horde-vanguard", "deck-delver", "street-brawler",
    "chomper-maze", "tetromino-well", "axiom-blocks", "star-sector-bbs",
    "dragon-inn-door", "bastion-turn",
    "ember-engine-idle", "brass-lantern-if", "archivists-conspiracy", "lexicon-ledger",
    "orb-merge", "prism-match", "daily-lexicon", "arc-sling",
    "cage-sudoku", "riichi-mahjong", "chain-blobs", "stix-slice",
    "pig-picnic", "summit-dice", "paper-comet", "glimmer-otter",
    "faultline", "bulls-and-cows", "basalt-borough", "loomdeep",
    "emberhold", "cistern-keep", "crank-castle", "delta-works",
}

ARCADE_KW = ("invaders", "asteroids", "pacifism", "bricks", "paddle", "pinball", "copter", "comet", "rally", "runner", "dash", "rush", "brawler", "tank", "twinstick", "rhythm", "sleds", "karts", "slalom", "dive", "honey", "reef", "ribbon", "echo-spire", "horde")
BOARD_KW = ("chess", "checkers", "shogi", "go", "reversi", "mancala", "backgammon", "morris", "connect-four", "tic-tac-toe", "battleship", "harbor-hex", "quarry", "crown", "pebble", "cairn", "domino", "twelve-bridges", "citadel", "territory", "lantern-boxes", "tide-lines")
CARD_KW = ("card", "solitaire", "freecell", "spider", "hearts", "spades", "bridge", "cribbage", "euchre", "gin-rummy", "rummy", "oh-hell", "pinochle", "skat", "holdem", "eights", "patience", "hanabi", "gilded", "velvet", "deck", "crest-tricks", "codenames", "pairs", "summit-bluff", "twin-banco")
DICE_KW = ("dice", "craps", "farkle", "yacht", "pig", "casino", "vault-dice", "summit-dice", "brass-darts", "liars-dice")
PUZZLE_KW = ("puzzle", "sudoku", "kakuro", "nonogram", "picross", "slitherlink", "fillomino", "futoshiki", "binairo", "masyu", "shikaku", "tents", "sokoban", "mine", "mastermind", "bulls", "word-search", "crossword", "knight-tour", "queens", "pentomino", "peg", "pipe", "river", "fifteen", "maze", "lantern-logic", "pair-paths", "set-daily", "faultline", "traffic-jam", "prism", "compass", "shutter", "pyramid", "moon-wheel", "cube", "switchback")
SIM_KW = ("sim", "sand", "colony", "tank-sim", "particle", "epidemic", "wildfire", "traffic-flow", "chip8", "atc", "elevator", "factory", "bridge-builder", "core-arena")
ROGUELIKE_KW = ("roguelike", "caverns", "abyss", "loomdeep", "emberhold", "deck-delver", "horde-vanguard", "basalt-borough", "drift-salvage", "bellhop", "burrow")
SOCIAL_KW = ("irc", "phpbb", "twitter", "instagram", "lounge", "jira", "guildhall", "contacts", "poll", "qotd", "file-drop")
VIEWER_KW = ("viewer", "explorer", "pastebin", "qr", "regex", "jwt", "hash", "base-encoding", "epoch", "chmod", "cron", "http-status", "semver", "serial", "uuid", "markdown", "sprite-studio", "whiteboard", "sketch", "obsidian", "notebook", "bookmarks", "checklist", "sheets", "mind-map", "decks", "cal-", "timers", "study", "launchpad", "default-view", "core-graph", "graph-explorer", "atlas-notes", "meeting-planner")
CALC_KW = ("calc", "convert", "ratio", "split", "plan", "cost", "price", "goal", "pace", "hours", "size", "pitch", "drop", "code", "divider", "frequency", "compare", "hydration", "grout", "rolls", "stringer", "mitre", "amortizer", "refinance", "affordability", "growth", "metronome", "laundry", "symbols", "ups-runtime", "battery", "window-tax", "floor-pack", "print-fit", "text-counter", "focus-blocks", "compost", "dipole", "feed", "germination", "btu", "lumber", "concrete", "fence", "paint", "solar", "rain-harvest", "ev-charging")


GENRE_SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")

EXPLICIT_CLASSIFICATIONS: dict[str, tuple[str, list[str], str, str, str, list[str]]] = {
    "aurora-reach": ("game", ["arcade", "adventure"], "live-multiplayer", "modern-indie", "1+", ["high-score", "rescue", "shared-ocean"]),
    "koi-koi": ("game", ["card", "tabletop"], "pvp", "classic-tabletop", "1-2", ["seeded-deal", "set-collection", "deck-management"]),
    "mexican-train": ("game", ["board", "tabletop"], "pvp", "classic-tabletop", "2-4", ["turn-based", "seeded-deal", "dominoes"]),
    "notion": ("tool", ["productivity", "collaboration"], "tool", "utility", "1", ["offline-first", "export"]),
    "notes-wall": ("tool", ["productivity", "collaboration"], "tool", "utility", "1", ["offline-first", "export"]),
    "recommendations": ("tool", ["productivity", "collaboration"], "tool", "utility", "1", ["offline-first", "export"]),
    "sticky-didit": ("tool", ["productivity", "utility"], "tool", "utility", "1", ["offline-first", "export"]),
    "layout": ("tool", ["productivity", "utility"], "tool", "utility", "1", ["offline-first", "export"]),
    "lending": ("utility", ["utility", "everyday-tool"], "tool", "utility", "1", ["offline-first", "export"]),
    "chord-scale-finder": ("tool", ["music", "utility"], "tool", "utility", "1", ["offline-first", "presets"]),
    "color-contrast-palette": ("tool", ["dev-tool", "productivity"], "tool", "utility", "1", ["offline-first", "export"]),
    "data-schema-format": ("tool", ["dev-tool", "productivity"], "tool", "utility", "1", ["offline-first", "export"]),
    "env-config-audit": ("tool", ["dev-tool", "productivity"], "tool", "utility", "1", ["offline-first", "export"]),
    "http-request-craft": ("tool", ["dev-tool", "productivity"], "tool", "utility", "1", ["offline-first", "export"]),
    "log-trace-slicer": ("tool", ["dev-tool", "productivity"], "tool", "utility", "1", ["offline-first", "export"]),
    "password-entropy": ("tool", ["dev-tool", "productivity"], "tool", "utility", "1", ["offline-first", "export"]),
    "screen-dpi-aspect": ("tool", ["dev-tool", "productivity"], "tool", "utility", "1", ["offline-first", "export"]),
    "date-business-days": ("utility", ["calculator", "everyday-tool"], "tool", "utility", "1", ["exact-math", "presets", "export"]),
    "drive-time": ("utility", ["calculator", "everyday-tool"], "tool", "utility", "1", ["exact-math", "presets", "export"]),
    "lora-link-budget": ("utility", ["calculator", "everyday-tool"], "tool", "utility", "1", ["exact-math", "presets", "export"]),
    "moving-load-estimator": ("utility", ["calculator", "everyday-tool"], "tool", "utility", "1", ["exact-math", "presets", "export"]),
    "paycheck-estimator": ("utility", ["calculator", "everyday-tool"], "tool", "utility", "1", ["exact-math", "presets", "export"]),
    "recipe-scaler": ("utility", ["calculator", "everyday-tool"], "tool", "utility", "1", ["exact-math", "presets", "export"]),
    "stitch-row-counter": ("utility", ["calculator", "everyday-tool"], "tool", "utility", "1", ["exact-math", "presets", "export"]),
    "yarn-yardage-scaler": ("utility", ["calculator", "everyday-tool"], "tool", "utility", "1", ["exact-math", "presets", "export"]),
}


def validate_genre_slug(slug: Any, app_id: str, field: str) -> str:
    if not isinstance(slug, str) or not GENRE_SLUG_RE.fullmatch(slug):
        raise ValueError(f"{app_id}: invalid {field} slug {slug!r}; expected ^[a-z0-9]+(?:-[a-z0-9]+)*$")
    return slug


def normalize_manifest_genres(app_id: str, app_meta: dict[str, Any]) -> list[str] | None:
    raw_primary = app_meta.get("primary_genre")
    raw_genres = app_meta.get("genres")
    if raw_primary is None and raw_genres is None:
        return None
    out: list[str] = []
    if raw_primary is not None:
        slug = validate_genre_slug(raw_primary, app_id, "app.primary_genre")
        out.append(slug)
    if raw_genres is not None:
        if not isinstance(raw_genres, list):
            raise ValueError(f"{app_id}: app.genres must be a list of slugs")
        for item in raw_genres:
            slug = validate_genre_slug(item, app_id, "app.genres")
            if slug not in out:
                out.append(slug)
    if not out:
        raise ValueError(f"{app_id}: app.genres must not be empty when declared")
    return out


def validate_entry_genres(app_id: str, entry: dict[str, Any]) -> None:
    genres = entry.get("genres")
    if not isinstance(genres, list) or not genres:
        raise ValueError(f"{app_id}: genres must be a non-empty list")
    seen: set[str] = set()
    for slug in genres:
        validate_genre_slug(slug, app_id, "genres")
        if slug in seen:
            raise ValueError(f"{app_id}: duplicate genre slug {slug!r}")
        seen.add(slug)
    primary = entry.get("primaryGenre")
    if primary != genres[0]:
        raise ValueError(f"{app_id}: primaryGenre {primary!r} does not match genres[0] {genres[0]!r}")


def classify_app(app_id: str, manifest: dict[str, Any], census_row: dict[str, Any] | None) -> dict[str, Any]:
    app_meta = manifest.get("app", {})
    plat = manifest.get("platforms", {})
    desc = str(app_meta.get("description", ""))
    title = str(app_meta.get("name", app_id))
    surface = str(plat.get("default_surface", "text"))
    perms = list(plat.get("permissions", []))
    supported = list(plat.get("supported", []))
    is_game_dir = (APPS_DIR / app_id / "game").is_dir()
    low = f"{app_id} {title} {desc}".lower()

    genres: list[str] = []
    mechanics: list[str] = []
    tags: list[str] = []
    category = "utility"
    play_style = "tool"
    era = "utility"
    players = "1"

    if app_id in ("guildhall-frontier",):
        category, genres, play_style, era, players = "game", ["mmorpg", "sandbox", "economy"], "live-multiplayer", "modern-indie", "MMO"
        mechanics = ["inventory", "equipment", "atomic-trade", "auction-house", "quests", "npcs", "boss-raids", "duels", "team-battles", "guilds", "chat", "direct-messages"]
    elif app_id == "echo-spire":
        category, genres, play_style, era, players = "game", ["precision-platformer", "arcade", "replay-overlay"], "async-multiplayer", "modern-indie", "1"
        mechanics = ["multi-replay-overlay", "dash", "hazards", "death-markers", "par-times"]
    elif app_id == "abyss-ledger":
        category, genres, play_style, era, players = "game", ["roguelike", "rpg", "dungeon-crawler"], "async-multiplayer", "modern-indie", "1"
        mechanics = ["permadeath", "meta-progression", "attempt-history", "death-ghosts", "procedural-floors", "inventory", "quests", "boss-fights"]
    elif app_id == "core-arena":
        category, genres, play_style, era, players = "game", ["programming", "bot-wars", "cybersecurity"], "async-multiplayer", "1980s-computer", "1-2"
        mechanics = ["instruction-vm", "autonomous-bots", "node-hacking", "multi-replay-overlay", "script-sharing"]
    elif app_id == "street-brawler":
        category, genres, play_style, era, players = "game", ["beat-em-up", "arcade", "fighting"], "solo", "1990s-console", "1-2"
        mechanics = ["combos", "grapples", "special-meter", "wave-clear", "boss-fights"]
    elif app_id == "horde-vanguard":
        category, genres, play_style, era, players = "game", ["bullet-heaven", "survivors-like", "action-roguelike"], "solo", "modern-indie", "1"
        mechanics = ["auto-weapons", "xp-gems", "synergy-evolutions", "wave-bosses", "meta-progression"]
    elif app_id == "deck-delver":
        category, genres, play_style, era, players = "game", ["deckbuilder", "roguelike", "strategy"], "solo", "modern-indie", "1"
        mechanics = ["energy-cards", "draw-discard-exhaust", "enemy-intents", "relics", "branching-map"]
    elif app_id == "sand-factory":
        category, genres, play_style, era, players = "game", ["falling-sand", "automation", "sandbox"], "sandbox", "modern-indie", "1"
        mechanics = ["cellular-automata", "fluid-physics", "logistics", "blueprints", "production-goals"]
    elif app_id == "chomper-maze":
        category, genres, play_style, era, players = "game", ["arcade", "maze", "replay-overlay"], "solo", "1980s-arcade", "1"
        mechanics = ["pellets", "power-pellets", "ghost-ai", "multi-replay-overlay", "high-score"]
    elif app_id == "tetromino-well":
        category, genres, play_style, era, players = "game", ["arcade", "puzzle", "replay-overlay"], "solo", "1980s-arcade", "1"
        mechanics = ["7-bag", "line-clear", "hard-drop", "replay-audit", "multi-replay-overlay"]
    elif app_id == "axiom-blocks":
        category, genres, play_style, era, players = "game", ["puzzle", "logic", "replay-overlay"], "solo", "modern-indie", "1"
        mechanics = ["rule-mutation", "word-blocks", "push-chains", "undo", "multi-replay-overlay"]
    elif app_id == "star-sector-bbs":
        category, genres, play_style, era, players = "game", ["bbs-door", "economy", "strategy"], "async-multiplayer", "1990s-bbs", "1+"
        mechanics = ["warp-graph", "commodity-arbitrage", "daily-turns", "ship-upgrades", "banking"]
    elif app_id == "dragon-inn-door":
        category, genres, play_style, era, players = "game", ["bbs-door", "rpg", "adventure"], "async-multiplayer", "1990s-bbs", "1+"
        mechanics = ["daily-turns", "forest-encounters", "npcs", "quests", "equipment", "boss-fights"]
    elif app_id == "bastion-turn":
        category, genres, play_style, era, players = "game", ["tactics", "roguelike", "strategy"], "solo", "modern-indie", "1"
        mechanics = ["enemy-intents", "displacement-push", "grid-defense", "death-ghosts", "meta-progression"]
    elif app_id == "ember-engine-idle":
        category, genres, play_style, era, players = "game", ["incremental", "bbs-door", "strategy"], "solo", "modern-indie", "1"
        mechanics = ["unfolding-phases", "resource-conservation", "expeditions", "beacon-victory", "meta-progression"]
    elif app_id == "brass-lantern-if":
        category, genres, play_style, era, players = "game", ["interactive-fiction", "bbs-door", "adventure"], "solo", "1980s-text", "1"
        mechanics = ["text-parser", "multi-episode", "checkpoints", "inventory", "undo"]
    elif app_id == "archivists-conspiracy":
        category, genres, play_style, era, players = "game", ["deduction", "mystery", "puzzle"], "solo", "modern-indie", "1"
        mechanics = ["forensic-notebook", "multi-case", "evidence-graph", "hints", "undo"]
    elif app_id == "lexicon-ledger":
        category, genres, play_style, era, players = "game", ["puzzle", "adventure", "language"], "solo", "modern-indie", "1"
        mechanics = ["conlang-glyphs", "hypothesis-journal", "confirmation-waves", "hints", "undo"]
    elif app_id == "orb-merge":
        category, genres, play_style, era, players = "game", ["casual", "physics", "merge", "replay-overlay"], "solo", "modern-mobile", "1"
        mechanics = ["drop-physics", "tier-merge", "combos", "multi-replay-overlay", "high-score"]
    elif app_id == "prism-match":
        category, genres, play_style, era, players = "game", ["puzzle", "match-3", "casual"], "solo", "modern-mobile", "1"
        mechanics = ["cascade-combos", "auto-shuffle", "hints", "stage-targets", "high-score"]
    elif app_id == "daily-lexicon":
        category, genres, play_style, era, players = "game", ["word", "daily", "replay-overlay"], "solo", "modern-mobile", "1"
        mechanics = ["daily-seed", "duplicate-aware-feedback", "streaks", "clues", "multi-replay-overlay"]
    elif app_id == "arc-sling":
        category, genres, play_style, era, players = "game", ["arcade", "physics", "puzzle", "replay-overlay"], "solo", "modern-mobile", "1"
        mechanics = ["slingshot-ballistics", "wind", "destructible-blocks", "multi-replay-overlay"]
    elif app_id == "cage-sudoku":
        category, genres, play_style, era, players = "game", ["puzzle", "logic"], "solo", "classic-tabletop", "1"
        mechanics = ["arithmetic-cages", "pencil-notes", "hints", "undo", "multiple-sizes"]
    elif app_id == "riichi-mahjong":
        category, genres, play_style, era, players = "game", ["board", "tabletop", "multiplayer"], "pvp", "classic-tabletop", "1-4"
        mechanics = ["sha256-wall-commit", "yaku-scoring", "shanghai-solitaire", "points-conservation"]
    elif app_id == "chain-blobs":
        category, genres, play_style, era, players = "game", ["arcade", "puzzle", "replay-overlay"], "solo", "1990s-arcade", "1"
        mechanics = ["gravity-chains", "flood-fill-pops", "nuisance-clearing", "multi-replay-overlay"]
    elif app_id == "stix-slice":
        category, genres, play_style, era, players = "game", ["arcade", "action", "replay-overlay"], "solo", "1980s-arcade", "1"
        mechanics = ["area-capture", "fast-slow-draw", "qix-hazards", "multi-replay-overlay"]
    elif app_id in EXPLICIT_CLASSIFICATIONS:
        category, raw_genres, play_style, era, players, raw_mechanics = EXPLICIT_CLASSIFICATIONS[app_id]
        genres = list(raw_genres)
        mechanics = list(raw_mechanics)
    elif any(k in app_id for k in SOCIAL_KW):
        category, genres, play_style, era, players = "social", ["social", "collaboration"], "live-multiplayer", "2000s-web", "1+"
        mechanics = ["messaging", "identity", "sharing"]
    elif not is_game_dir and (any(k in app_id for k in CALC_KW) or "calculator" in low or "converter" in low):
        category, genres, play_style, era, players = "utility", ["calculator", "everyday-tool"], "tool", "utility", "1"
        mechanics = ["exact-math", "presets", "export"]
    elif not is_game_dir and any(k in app_id for k in VIEWER_KW):
        category, genres, play_style, era, players = "tool", ["productivity", "dev-tool"], "tool", "utility", "1"
        mechanics = ["offline-first", "export"]
    elif any(k in app_id for k in ROGUELIKE_KW) or "roguelike" in low or "dungeon" in low:
        category, genres, play_style, era, players = "game", ["roguelike", "adventure"], "solo", "modern-indie", "1"
        mechanics = ["procedural-generation", "resource-management", "permadeath"]
    elif any(k in app_id for k in SIM_KW):
        category, genres, play_style, era, players = "simulation", ["simulation", "sandbox"], "sandbox", "1990s-pc", "1"
        mechanics = ["emergent-simulation", "tick-clock"]
    elif any(k in app_id for k in ARCADE_KW):
        category, genres, play_style, era, players = "game", ["arcade", "action"], "solo", "1980s-arcade", "1"
        mechanics = ["high-score", "reflexes", "waves"]
    elif any(k in app_id for k in BOARD_KW):
        category, genres, play_style, era, players = "game", ["board", "strategy"], "pvp", "classic-tabletop", "1-2"
        mechanics = ["turn-based", "ai-opponent", "deterministic"]
    elif any(k in app_id for k in CARD_KW):
        category, genres, play_style, era, players = "game", ["card", "tabletop"], "pvp" if "two" in low or "four" in low else "solo", "classic-tabletop", "1-4" if "four" in low else ("1-2" if "two" in low else "1")
        mechanics = ["seeded-deal", "trick-taking" if "trick" in low or "hearts" in low or "spades" in low or "bridge" in low else "deck-management"]
    elif any(k in app_id for k in DICE_KW):
        category, genres, play_style, era, players = "game", ["dice", "push-your-luck"], "pvp" if "two" in low else "solo", "classic-tabletop", "1-2" if "two" in low else "1"
        mechanics = ["risk-reward", "seeded-dice", "scoring"]
    elif any(k in app_id for k in PUZZLE_KW):
        category, genres, play_style, era, players = "game", ["puzzle", "logic"], "solo", "1990s-handheld", "1"
        mechanics = ["deduction", "level-progression", "par-score"]
    elif is_game_dir:
        category, genres, play_style, era, players = "game", ["indie", "strategy"], "solo", "modern-indie", "1"
        mechanics = ["deterministic", "replayable"]

    manifest_genres = normalize_manifest_genres(app_id, app_meta)
    if manifest_genres is not None:
        genres = manifest_genres

    # Guarantee no app ever ships with empty genres.
    if not genres:
        if is_game_dir or category == "game":
            category = "game"
            genres = ["indie"]
            if play_style == "tool":
                play_style = "solo"
            if era == "utility":
                era = "modern-indie"
        else:
            genres = ["utility"]

    deduped_genres: list[str] = []
    for slug in genres:
        validate_genre_slug(slug, app_id, "genres")
        if slug not in deduped_genres:
            deduped_genres.append(slug)
    genres = deduped_genres
    primary_genre = genres[0]

    if "players" in perms:
        if play_style in ("solo", "tool"):
            play_style = "live-multiplayer"
        if players == "1":
            players = "1-4"
        tags.append("multiplayer")
    if "time.tick" in perms or "time.tick:5000" in perms:
        tags.append("real-time")
    if any("graph" in p for p in perms):
        tags.append("id-graph")
    if surface == "screen":
        tags.append("canvas-screen")
    elif surface == "semantic":
        tags.append("semantic-ui")
    else:
        tags.append("terminal-text")
    if "roc-stdio" in supported:
        tags.append("cli")
    if "roc-web-wasm" in supported:
        tags.append("wasm")
    if "roc-world" in supported:
        tags.append("world")

    has_replay = app_id in REPLAY_OVERLAY_IDS
    has_prog = app_id in PROGRESSION_IDS
    graph_integrated = any("graph" in p for p in perms)
    if has_replay:
        tags.append("replay-overlay")
    if has_prog:
        tags.append("progression")
    if census_row and census_row.get("has_seed"):
        tags.append("seeded")

    if app_id in FEATURED_IDS:
        tier = "featured"
    elif category in ("utility", "tool"):
        tier = "utility"
    elif surface == "screen" or has_prog or has_replay or (census_row and census_row.get("quality_score", 0) >= 85):
        tier = "arcade"
    else:
        tier = "warehouse"

    tags = sorted(set(tags + genres + [category, play_style]))
    entry = {
        "id": app_id,
        "title": title,
        "category": category,
        "primaryGenre": primary_genre,
        "genres": genres,
        "tags": tags,
        "playStyle": play_style,
        "era": era,
        "players": players,
        "mechanics": mechanics,
        "hasReplayOverlay": has_replay,
        "hasProgression": has_prog,
        "graphIntegrated": graph_integrated,
        "qualityTier": tier,
        "qualityScore": census_row.get("quality_score", 70) if census_row else 70,
        "cabinetIcon": f"/try/store/cabinet-icons/{app_id}.svg",
        "screenshot": f"/try/store/screenshots/{app_id}.png",
    }
    validate_entry_genres(app_id, entry)
    return entry


UTILITY_KIT_IDS = {
    "bill-split", "coffee-brew-ratio", "savings-goal", "unit-price",
    "recipe-scaler", "laundry-symbols", "sourdough-hydration",
    "race-pace-splits", "rent-affordability", "power-cost", "sale-price",
    "trip-cost", "focus-blocks", "drive-time", "reading-pace", "shift-hours",
    "paint-plan", "floor-pack", "print-fit", "text-counter",
}

def build_metadata() -> dict[str, dict[str, Any]]:
    census_by_id: dict[str, dict[str, Any]] = {}
    if CENSUS_JSON.is_file():
        data = json.loads(CENSUS_JSON.read_text(encoding="utf-8"))
        for row in data.get("apps", []):
            census_by_id[row["id"]] = row
    manifests = list(sorted(APPS_DIR.glob("*/app.toml")))
    notes_wall = REPO_ROOT / "pkgs" / "id" / "examples" / "tutorials" / "notes-wall" / "app.toml"
    if notes_wall.is_file():
        manifests.append(notes_wall)
    out: dict[str, dict[str, Any]] = {}
    for toml_path in sorted(manifests, key=lambda p: p.parent.name):
        app_id = toml_path.parent.name
        if not re.fullmatch(r"[a-z0-9-]+", app_id):
            continue
        manifest = tomllib.loads(toml_path.read_text(encoding="utf-8"))
        entry = classify_app(app_id, manifest, census_by_id.get(app_id))
        if app_id in UTILITY_KIT_IDS:
            entry["mechanics"] = sorted(set(entry["mechanics"] + ["presets", "history", "ab-compare", "undo-redo", "export"]))
            entry["tags"] = sorted(set(entry["tags"] + ["utility-kit", "presets", "export"]))
        validate_entry_genres(app_id, entry)
        out[app_id] = entry
    return out


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(allow_abbrev=False, description="Generate rich metadata JSON for all ID apps.")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true")
    mode.add_argument("--check", action="store_true")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    meta = build_metadata()
    for app_id, row in meta.items():
        validate_entry_genres(app_id, row)
    rendered = json.dumps(meta, indent=2, sort_keys=True) + "\n"
    if args.check:
        if not OUT_JSON.is_file():
            print(f"enrich_app_metadata: missing {OUT_JSON}", file=sys.stderr)
            return 1
        raw_text = OUT_JSON.read_text(encoding="utf-8")
        if raw_text != rendered:
            print("enrich_app_metadata: stale app-metadata.json; run --write", file=sys.stderr)
            return 1
        parsed = json.loads(raw_text)
        for app_id, row in parsed.items():
            validate_entry_genres(app_id, row)
        print(f"app-metadata ok: {len(meta)} apps")
        return 0
    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    OUT_JSON.write_text(rendered, encoding="utf-8")
    by_cat: dict[str, int] = {}
    by_tier: dict[str, int] = {}
    for row in meta.values():
        by_cat[row["category"]] = by_cat.get(row["category"], 0) + 1
        by_tier[row["qualityTier"]] = by_tier.get(row["qualityTier"], 0) + 1
    print(f"wrote {OUT_JSON}: {len(meta)} apps | categories={by_cat} | tiers={by_tier}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
