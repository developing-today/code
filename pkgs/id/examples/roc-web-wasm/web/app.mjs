// Browser catalog and host shell for standalone roc-web-wasm apps.
//
// ABI contract (`../ABI.md`, `web_*` ABI v1; `../../roc-world/ABI.md`):
// delegates wasm32 guest calls and view/wants parsing to `./runtime.mjs`
// (`encodeKeyEvent`, `parseTickIntervals`, `parseView`, `wantsPlayers`),
// session lifecycle to `./embed.mjs` (`WasmSessionPool`, `registerRocWasmApp`),
// and UTF-8 text/Screen JSON rendering to `./renderer.mjs`.

import { midway, gameKey } from "./midway.mjs";
import {
  encodeKeyEvent,
  parseView,
  wantsPlayers,
} from "./runtime.mjs";
import { renderPlainText, renderScreen, renderSurface } from "./renderer.mjs";
import { WasmSessionPool, hostTickIntervals, registerRocWasmApp } from "./embed.mjs";
import { createHostingPersistenceClient } from "./hosting-persistence-client.mjs";

registerRocWasmApp();

const CATEGORIES = [
  { id: "all", label: "All Apps" },
  { id: "games", label: "Games" },
  { id: "social", label: "Social" },
  { id: "knowledge", label: "Knowledge" },
  { id: "viewers", label: "Viewers & Tools" },
  { id: "protocols", label: "Protocol Viewers" },
  { id: "meta", label: "Meta / Layout & Default View" },
];

const APP_CATALOG = [
  // Games
  {
    id: "chess",
    name: "Chess",
    category: "games",
    wasm: "./apps/chess-web.wasm",
    subtitle: "Full chess rules against a weak 1-ply AI (or 2-player hot-seat).",
    controls: "Arrow keys / WASD move cursor. Enter or Space selects/confirms. R restarts.",
    seats: ["White (P1)", "Black (P2)"],
    caps: ["layout.self", "players"],
  },
  {
    id: "checkers",
    name: "Checkers",
    category: "games",
    wasm: "./apps/checkers-web.wasm",
    subtitle: "English draughts with forced captures and multi-jumps vs AI or 2P.",
    controls: "Arrow keys / WASD move cursor. Enter or Space confirms. R restarts.",
    seats: ["Red (P1)", "Black (P2)"],
    caps: ["layout.self", "players"],
  },
  {
    id: "space-invaders",
    name: "Space Invaders",
    category: "games",
    wasm: "./apps/space-invaders-web.wasm",
    subtitle: "4×8 alien formation on a 40×20 field driven by host time.tick events.",
    controls: "Left/Right or A/D move ship. Space or Up fires. Enter/R retries.",
    caps: ["layout.self", "time.tick"],
  },
  {
    id: "tic-tac-toe",
    name: "Tic-Tac-Toe",
    category: "games",
    wasm: "./apps/tic-tac-toe-web.wasm",
    subtitle: "Two-player 3×3 board; ply parity alternates X and O.",
    controls: "Click any square or press digits 0–8.",
    caps: ["layout.self"],
  },
  ...Array.from(midway, ([id,g]) => ({
    id, name:g.name, category:"games", wasm:"./apps/"+id+"-web.wasm",
    subtitle:g.hint, controls:g.keys.map(([k,v])=>k.toUpperCase()+" "+v).join(" · "),
    seats:g.seats, caps:["layout.self",...g.caps],
  })),
  { id: "copper-current", name: "Copper Current", category: "games", wasm: "./apps/copper-current-web.wasm", subtitle: "Manually stepped magnetic rail puzzle; switch polarity before the fork to reach the bonus route.", controls: "Tap Switch polarity and Step ahead, or use P/Space. U undoes; R resets.", caps: ["layout.self"] },
  { id: "asteroids", name: "Asteroids", category: "games", wasm: "./apps/asteroids-web.wasm", subtitle: "Vector space shooter with wrap-around physics.", controls: "Left/Right rotate, Up thrust, Space fire.", caps: ["layout.self", "time.tick"] },
  { id: "aurora-reach", exampleLine: "rescue 0", name: "Aurora Reach", category: "games", wasm: "./apps/aurora-reach-web.wasm", subtitle: "Rescue a crew or sail a shared ocean.", controls: "rescue 0 starts a mission. Lowercase wasd steers, uppercase jumps. Enter ocean for Free Sail.", caps: [] },
  { id: "burrow", name: "Burrow", category: "games", wasm: "./apps/burrow-web.wasm", subtitle: "Grid digging puzzle with falling boulders.", controls: "Arrow keys / WASD move and dig.", caps: ["layout.self"] },
  { id: "cloud-cobbler", exampleLine: "stitch", name: "Cloud Cobbler", category: "games", wasm: "./apps/cloud-cobbler-web.wasm", subtitle: "Stitch a temporary bridge across a disappearing gap.", controls: "Enter stitch, east, wait, or reset in the command field; the line control also works on touch screens.", caps: ["layout.self"] },
  { id: "cells", name: "Cells", category: "games", wasm: "./apps/cells-web.wasm", subtitle: "Cellular automata playground.", controls: "Space steps generation; arrows move cursor.", caps: ["layout.self", "time.tick"] },
  { id: "chip8", name: "CHIP-8", category: "games", wasm: "./apps/chip8-web.wasm", subtitle: "Pure Roc CHIP-8 virtual machine.", controls: "Hex keypad 0-9 / A-F; Space steps.", caps: ["layout.self", "time.tick"] },
  { id: "colony", name: "Colony", category: "games", wasm: "./apps/colony-web.wasm", subtitle: "Resource and settlement simulation.", controls: "Use semantic actions or command keys.", caps: ["layout.self", "time.tick"] },
  { id: "orbit", name: "Orbit", category: "games", wasm: "./apps/orbit-web.wasm", subtitle: "Orbital gravity arcade simulator.", controls: "Arrow keys adjust thrust; Space steps.", caps: ["layout.self", "time.tick"] },
  { id: "pacifism", name: "Pacifism", category: "games", wasm: "./apps/pacifism-web.wasm", subtitle: "Arena gate-trigger survival game.", controls: "Arrow keys / WASD steer through gates.", caps: ["layout.self", "time.tick"] },
  { id: "territory", name: "Territory", category: "games", wasm: "./apps/territory-web.wasm", subtitle: "Turn-based territory capture board game.", controls: "Arrows select cell; Enter claims.", caps: ["layout.self", "players"] },
  { id: "battleship", name: "Battleship", category: "games", wasm: "./apps/battleship-web.wasm", subtitle: "Two-player Battleship with per-viewer views and placements committed before play.", controls: "Switch viewer, place or auto-place ships, ready, fire, reveal.", caps: ["layout.self"] },
  { id: "hearts", name: "Hearts", category: "games", wasm: "./apps/hearts-web.wasm", subtitle: "Four-seat Hearts where each seat sees only its own hand, with a committed shuffle revealed after every hand.", controls: "Pick a seat, pass three cards, play a card on your turn.", caps: ["layout.self"] },
  { id: "spades", name: "Spades", category: "games", wasm: "./apps/spades-web.wasm", subtitle: "Partnership Spades where each seat sees only its own hand, with bids, nil, bags and a committed shuffle.", controls: "Pick a seat, bid 1 to 13 or nil, play a card on your turn.", caps: ["layout.self"] },
  { id: "loom-loop", name: "Loom Loop", category: "games", wasm: "./apps/loom-loop-web.wasm", subtitle: "Accessible over-under weaving puzzle across three distinct strand pairs.", controls: "Tap a crossing or select it with Left/Right; Enter/Space weaves. U undoes and R resets.", caps: ["layout.self"] },
  { id: "cribbage", exampleLine: "as p1", name: "Cribbage", category: "games", wasm: "./apps/cribbage-web.wasm", subtitle: "Two-seat Cribbage to 121 with a hidden crib, pegging to 31 and the show.", controls: "Switch viewer, discard two to the crib, play a card to peg.", caps: ["layout.self"] },
  { id: "liars-dice", exampleLine: "as p1", name: "Liar's Dice", category: "games", wasm: "./apps/liars-dice-web.wasm", subtitle: "Liar's Dice for 2 to 6 seats with hidden dice committed before bidding.", controls: "Switch viewer, roll with a salt, bid, call liar.", caps: ["layout.self"] },
  { id: "hanabi", exampleLine: "as p1", name: "Hanabi", category: "games", wasm: "./apps/hanabi-web.wasm", subtitle: "Cooperative Hanabi for 2 to 5 seats where each seat sees every hand but its own.", controls: "Switch viewer, hint a seat, play or discard a slot.", caps: ["layout.self"] },
  { id: "oh-hell", exampleLine: "as p2", name: "Oh Hell", category: "games", wasm: "./apps/oh-hell-web.wasm", subtitle: "Oh Hell for 3 to 5 seats: exact bids over a 19-hand ladder, trump from the up-card.", controls: "Switch viewer, bid your exact tricks, play a card.", caps: ["layout.self"] },
  { id: "koi-koi", exampleLine: "as p1", name: "Koi-Koi", category: "games", wasm: "./apps/koi-koi-web.wasm", subtitle: "Two-seat hanafuda: match cards by month, build yaku, stop or call koi-koi.", controls: "Switch viewer, play a card, then koikoi or stop.", caps: ["layout.self"] },
  { id: "skat", exampleLine: "as p3", name: "Skat", category: "games", wasm: "./apps/skat-web.wasm", subtitle: "Three-seat Skat: bid game values, take the skat, play suit, grand or null.", controls: "Switch viewer, bid, hold or pass, pick up and declare, play a card.", caps: ["layout.self"] },
  { id: "pinochle", exampleLine: "as p2", name: "Pinochle", category: "games", wasm: "./apps/pinochle-web.wasm", subtitle: "Four-seat partnership Pinochle with the pinochle deck: bid, name trump, meld and take counters to 150.", controls: "Pick a player, then bid <points> or pass, trump <suit>, play <card>.", caps: ["layout.self"] },
  { id: "mexican-train", exampleLine: "as p1", name: "Mexican Train", category: "games", wasm: "./apps/mexican-train-web.wasm", subtitle: "Mexican Train dominoes for 2 to 4 seats with a double-twelve set: personal trains, the open Mexican train, markers and doubles to cover.", controls: "Pick a player, then play <tile> [mine|mex|p1..p4], draw or pass.", caps: ["layout.self"] },
  { id: "masyu", exampleLine: "hint", name: "Masyu", category: "games", wasm: "./apps/masyu-web.wasm", subtitle: "Draw one loop through every pearl: straight through white, turning on black.", controls: "link <row> <col> <up|down|left|right>, reset, check or hint.", caps: ["layout.self"] },
  { id: "kakuro", exampleLine: "hint", name: "Kakuro", category: "games", wasm: "./apps/kakuro-web.wasm", subtitle: "Kakuro cross sums: digits 1 to 9 in every run, adding up to the clue with no repeats.", controls: "set <row> <col> <digit>, clear, mark pencil digits, check or hint.", caps: ["layout.self"] },
  { id: "pentomino-tiling", exampleLine: "show F", name: "Pentomino Tiling", category: "games", wasm: "./apps/pentomino-tiling-web.wasm", subtitle: "Tile a sixty-cell rectangle with all twelve pentominoes, turned and flipped as you like.", controls: "show <piece>, place <piece> <orientation> <row> <col>, remove, undo or hint.", caps: ["layout.self"] },
  { id: "nonogram-picross", name: "Nonogram Picross", category: "games", wasm: "./apps/nonogram-picross-web.wasm", subtitle: "Fill the grid from row and column run clues to reveal a hidden picture; every deal has one solution.", controls: "Tap to fill, secondary click to mark empty, or type fill, mark and row commands.", caps: ["layout.self"] },
  { id: "sudoku", name: "Sudoku", category: "games", wasm: "./apps/sudoku-web.wasm", subtitle: "Fill the 9x9 grid so no row, column or box repeats a digit; every deal has one solution.", controls: "Tap a cell to select it, type 1-9 to place, 0 to clear, n and a digit for a pencil mark.", caps: ["layout.self"] },
  { id: "hitori", name: "Hitori", category: "games", wasm: "./apps/hitori-web.wasm", subtitle: "Shade cells so no digit repeats in a line, shaded cells never touch and the rest stay connected.", controls: "Tap to shade or unshade, secondary click to circle a kept cell, or type shade, circle and clear commands.", caps: ["layout.self"] },
  { id: "lights-out", name: "Lights Out", category: "games", wasm: "./apps/lights-out-web.wasm", subtitle: "Press lights to toggle them and their neighbours until the whole 5x5 board is dark; every deal is solvable.", controls: "Tap a light to press it, or type press and par commands.", caps: ["layout.self"] },
  { id: "mahjong-solitaire", name: "Mahjong Solitaire", category: "games", wasm: "./apps/mahjong-solitaire-web.wasm", subtitle: "Clear the 144-tile Turtle by removing free matching pairs; every deal can be cleared, with shuffle and undo.", controls: "Tap two free matching tiles, or type match, select, undo and shuffle commands.", caps: ["layout.self"] },
  { id: "killer-sudoku", name: "Killer Sudoku", category: "games", wasm: "./apps/killer-sudoku-web.wasm", subtitle: "Sudoku with dashed cages whose digits must add up to their totals without repeating; seeded deals with one solution.", controls: "Tap a cell to select it, then type a digit, 0 to clear or n and a digit for a pencil mark.", caps: ["layout.self"] },
  { id: "hex-minesweeper", name: "Hex Minesweeper", category: "games", wasm: "./apps/hex-minesweeper-web.wasm", subtitle: "Clear a hexagonal minefield where every cell counts its six neighbours; the first reveal is always safe.", controls: "Tap to reveal or chord, secondary click to flag, or type reveal, flag and chord commands.", caps: ["layout.self"] },
  { id: "slitherlink", name: "Slitherlink", category: "games", wasm: "./apps/slitherlink-web.wasm", subtitle: "Draw one closed loop so each number counts its loop sides; every deal has one solution.", controls: "Click an edge to draw, cross or clear it; right-click to cross. Or type line|cross|clear h <row> <col> / v <row> <col>, new <seed> [5|7|10].", caps: ["layout.self"] },
  { id: "sokoban", name: "Sokoban Episodes", category: "games", wasm: "./apps/sokoban-web.wasm", subtitle: "Push every crate onto a goal across seven warehouse episodes, with undo and best scores.", controls: "Click a cell next to the player to step, or type u, d, l, r, a run like uurd, undo, restart and episode <1-7>.", caps: ["layout.self"] },
  { id: "traffic-jam", name: "Traffic Jam", category: "games", wasm: "./apps/traffic-jam-web.wasm", subtitle: "Slide cars and trucks along their lanes to get the red car out of eight gridlocked lots graded by par.", controls: "Click a vehicle to select it, then click an empty cell in line to slide it, or type moves like Bl2, undo, restart and episode <1-8>.", caps: ["layout.self"] },
  { id: "joust-flap", name: "Joust Flap", category: "games", wasm: "./apps/joust-flap-web.wasm", subtitle: "Flap a mount around a lava arena and unseat enemy riders from above across three waves.", controls: "Type f to flap, a and d to steer; grab eggs before they hatch.", caps: ["layout.self", "time.tick"] },
  { id: "horde-survival", name: "Horde Survival", category: "games", wasm: "./apps/horde-survival-web.wasm", subtitle: "Last 480 beats as monsters pour in; weapons fire on their own and every level up offers three upgrades.", controls: "Type w, a, s or d to walk and x to stop; 1-3 pick an upgrade.", caps: ["layout.self", "time.tick"] },
  { id: "gauntlet-crawl", name: "Gauntlet Crawl", category: "games", wasm: "./apps/gauntlet-crawl-web.wasm", subtitle: "Real-time co-op dungeon: shoot the generators, grab keys and food before your health drains, and find the exit on three floors.", controls: "W A S D walk, F fires, G drinks a potion, 1-4 picks a hero; player 2 joins with I J K L, U and O.", caps: ["layout.self", "time.tick"] },
  { id: "missile-command", name: "Missile Command", category: "games", wasm: "./apps/missile-command-web.wasm", subtitle: "Real-time arcade defence: launch interceptors from three silos to stop warheads and splitting MIRVs before they reach six cities.", controls: "W A S D aim, J K L fire the left, middle or right silo, F fires the nearest.", caps: ["layout.self", "time.tick"] },
  { id: "fillomino", name: "Fillomino", category: "games", wasm: "./apps/fillomino-web.wasm", subtitle: "Fill the grid so every region of equal numbers has exactly that many cells; every deal has one solution.", controls: "Click to count a cell up, right-click to count down, or type set <row> <col> <1-9>, clear and row commands.", caps: ["layout.self"] },
  { id: "peg-solitaire", name: "Peg Solitaire", category: "games", wasm: "./apps/peg-solitaire-web.wasm", subtitle: "Jump pegs on the 33-hole English board until one is left, ideally in the centre.", controls: "Click a peg, then a highlighted hole; right-click undoes. Or type jump <row,col> <row,col>, undo, reset and new.", caps: ["layout.self"] },
  { id: "pair-paths", name: "Pair Paths", category: "games", wasm: "./apps/pair-paths-web.wasm", subtitle: "Join each pair of matching letters with non-crossing paths that fill the whole grid.", controls: "Tap an endpoint, then tap cells to extend its path; right-click clears. Or type draw <letter> <row,col> ..., clear, reset and new.", caps: ["layout.self"] },
  { id: "cube-drills", name: "Doubling Cube Drills", category: "games", wasm: "./apps/cube-drills-web.wasm", subtitle: "Ten short bear-off positions: no double, double/take or double/pass, scored against exact cube equities.", controls: "Type nd, dt or dp, or click the answer bar: x 0 no double, 1 double/take, 2 double/pass.", caps: ["layout.self"] },
  { id: "shogi", name: "Shogi", category: "games", wasm: "./apps/shogi-web.wasm", subtitle: "Japanese chess for two at one screen: drops, promotion, nifu and uchifuzume, check, checkmate and fourfold repetition.", controls: "Type USI moves like 7g7f, P*5e or 8h2b+, or click a piece then a square; click a hand row (y 9 sente, 10 gote) to drop. Right-click declines an optional promotion.", caps: ["layout.self"] },
  { id: "hnefatafl", exampleLine: "f10 e10", name: "Hnefatafl", category: "games", wasm: "./apps/hnefatafl-web.wasm", subtitle: "Viking tafl siege for two at one screen: custodial captures, a king who escapes to a corner or is closed in on four sides.", controls: "Type a move as two squares, files a-k and ranks 1-11 from the bottom, like f10 e10. Enter reset to start again.", caps: [] },
  { id: "quiet-march", exampleLine: "2 3 4", name: "Quiet March", category: "games", wasm: "./apps/quiet-march-web.wasm", subtitle: "Two caravans race for one bridge with sealed plans and bids from a shrinking purse.", controls: "Each caravan types two cells from 0 to 6 and a bid, like 2 3 4; caravan A seals first. Enter reset to start again.", caps: [] },
  { id: "holdem", exampleLine: "as p1", name: "Texas Hold'em", category: "games", wasm: "./apps/holdem-web.wasm", subtitle: "Texas Hold'em for 2 to 6 seats where each seat sees only its own hole cards, with side pots and a committed shuffle.", controls: "Pick a seat, then fold, check, call, bet, raise or go all in on your turn.", caps: ["layout.self"] },
  { id: "gin-rummy", exampleLine: "take", name: "Gin Rummy", category: "games", wasm: "./apps/gin-rummy-web.wasm", subtitle: "Two-player Gin Rummy where each player sees only their own hand, with knocks, gin, layoffs and undercuts.", controls: "Pick a player, take or pass the upcard, draw, then discard, knock or go gin.", caps: ["layout.self"] },
  { id: "falling-sand-lab", name: "Falling Sand Lab", category: "games", wasm: "./apps/falling-sand-lab-web.wasm", subtitle: "An element sandbox: sand, water, oil, fire, wood, acid and wall on a 40 by 20 grid.", controls: "Click to paint, or type pick <element>, paint <col> <row>, tick <n> and clear.", caps: ["layout.self", "time.tick"] },
  { id: "traffic-flow-sim", name: "Traffic Flow", category: "games", wasm: "./apps/traffic-flow-sim-web.wasm", subtitle: "Retime four city signals to move seeded traffic through a grid.", controls: "Click a signal to cycle its plan, or type plan <signal> <ns> <ew> <offset>, run and tick <n>.", caps: ["layout.self", "time.tick"] },
  { id: "gravity-slalom", name: "Gravity Slalom", category: "games", wasm: "./apps/gravity-slalom-web.wasm", subtitle: "Slingshot a probe through gates using planetary gravity and three thrust pulses.", controls: "Type aim <0-15>, power <1-9>, launch and pulse <0-7>, or click the aim and launch controls.", caps: ["layout.self", "time.tick"] },
  { id: "tunnel-digger", name: "Tunnel Digger", category: "games", wasm: "./apps/tunnel-digger-web.wasm", subtitle: "Dig tunnels, pump up burrowers and drop apples on them across three seeded levels.", controls: "Arrows or type up, down, left, right to dig; space or pump to pump; wait to let the clock run.", caps: ["layout.self", "time.tick"] },
  { id: "vector-tank", name: "Vector Tank", category: "games", wasm: "./apps/vector-tank-web.wasm", subtitle: "A first-person wireframe tank duel against three enemy tanks with a top-down radar.", controls: "Up and down drive, left and right turn, space fires; or type forward, back, left, right, fire, wait.", caps: ["layout.self", "time.tick"] },
  { id: "pinball-table", name: "Pinball Table", category: "games", wasm: "./apps/pinball-table-web.wasm", subtitle: "A fixed-point pinball table with flippers, bumpers, a ramp, lanes and two-ball multiball.", controls: "Z and slash flip left and right, hold to keep them up; type launch <1-9> to serve.", caps: ["layout.self", "time.tick"] },
  { id: "rummy-500", exampleLine: "draw", name: "Rummy 500", category: "games", wasm: "./apps/rummy-500-web.wasm", subtitle: "Two-player Rummy 500 where each player sees only their own hand: dig into the discard pile, meld, lay off and race to 500.", controls: "Pick a player, then draw or take <card>, meld <cards>, lay <card> and discard <card>.", caps: ["layout.self"] },
  { id: "freecell", exampleLine: "auto", name: "FreeCell", category: "games", wasm: "./apps/freecell-web.wasm", subtitle: "FreeCell solitaire with classic numbered deals, four free cells and supermoves.", controls: "Move cards with move 3 a, move 1 h or move 2 5, and send safe cards home with auto.", caps: ["layout.self"] },
  { id: "spider-solitaire", exampleLine: "deal", name: "Spider Solitaire", category: "games", wasm: "./apps/spider-solitaire-web.wasm", subtitle: "Two-deck Spider solitaire in one, two or four suits, clearing eight king-to-ace runs.", controls: "Move runs with move 3 7 or move 2 5 4, and deal a card onto every pile with deal.", caps: ["layout.self"] },
  { id: "futoshiki", exampleLine: "set 1 1 3", name: "Futoshiki", category: "games", wasm: "./apps/futoshiki-web.wasm", subtitle: "Fill a 5x5 grid so rows, columns and the greater-than signs all hold, with one solution per puzzle.", controls: "Place digits with set 2 3 4, mark with pencil 2 3 4, and use check or hint.", caps: ["layout.self"] },
  { id: "mastermind", exampleLine: "guess RGBY", name: "Mastermind", category: "games", wasm: "./apps/mastermind-web.wasm", subtitle: "Break a secret four-peg code of six colours in ten guesses, scored with black and white pegs.", controls: "Guess with guess RGBY or g 1 4 5 3, using colours R O Y G B P.", caps: ["layout.self"] },
  { id: "fifteen-puzzle", exampleLine: "up", name: "Fifteen Puzzle", category: "games", wasm: "./apps/fifteen-puzzle-web.wasm", subtitle: "Slide fifteen numbered tiles in a 4x4 frame back into order.", controls: "Slide with move 9, or with up, down, left and right.", caps: ["layout.self"] },
  { id: "set-daily", exampleLine: "set A C F", name: "Set Daily", category: "games", wasm: "./apps/set-daily-web.wasm", subtitle: "Find the six sets among twelve cards, each feature all the same or all different.", controls: "Claim a set with set A C F, or ask for a hint.", caps: ["layout.self"] },

  // Social (6)
  { id: "irc", name: "Chat", category: "social", wasm: "./apps/irc-web.wasm", subtitle: "Channel chat with /join, /say, /reply, /quote, /hist.", controls: "Type a slash command or choose an action.", caps: ["layout.self", "chat.say", "chat.history"] },
  { id: "phpbb", name: "Forums", category: "social", wasm: "./apps/phpbb-web.wasm", subtitle: "Threaded boards, replies, quotes, and moderation audit log.", controls: "Navigate boards and topics via semantic links.", caps: ["layout.self"] },
  { id: "twitter", name: "Microblog / ATProto", category: "social", wasm: "./apps/twitter-web.wasm", subtitle: "Deterministic timeline, petnames, hashtags, and CAR verification.", controls: "Compose posts or filter hashtags.", caps: ["layout.self"] },
  { id: "instagram", name: "Photo & Media Feed", category: "social", wasm: "./apps/instagram-web.wasm", subtitle: "Content-addressed albums and captions.", controls: "Browse albums or add captions.", caps: ["layout.self"] },
  { id: "sticky-didit", name: "Sticky Notes & Did-It", category: "social", wasm: "./apps/sticky-didit-web.wasm", subtitle: "Revision heads and WriterSet trust evaluation.", controls: "Create notes, supersede heads, evaluate expectations.", caps: ["layout.self"] },
  { id: "lounge", name: "Lounge Presence", category: "social", wasm: "./apps/lounge-web.wasm", subtitle: "Multi-participant room presence with web + plaza parity.", controls: "Join seats and tick interval clock.", caps: ["layout.self", "players", "time.tick", "chat.say", "time.now"] },

  // Knowledge (6)
  { id: "notion", name: "Notion Workspace", category: "knowledge", wasm: "./apps/notion-web.wasm", subtitle: "Pages, databases, filters, rollups, and read-authority rules.", controls: "Browse pages and query tables.", caps: ["layout.self"] },
  { id: "obsidian", name: "Vault", category: "knowledge", wasm: "./apps/obsidian-web.wasm", subtitle: "Wikilinks, verbatim YAML frontmatter, and ACL-safe backlinks.", controls: "Edit notes and inspect wikilink backlinks.", caps: ["layout.self"] },
  { id: "jira", name: "Jira Tracker", category: "knowledge", wasm: "./apps/jira-web.wasm", subtitle: "Kanban workflow transitions and hard-blocks DAG.", controls: "Create issues, transition statuses, and add links.", caps: ["layout.self"] },
  { id: "core-graph", name: "Core Graph", category: "knowledge", wasm: "./apps/core-graph-web.wasm", subtitle: "id:// URIs with live vs snapshot transclusion.", controls: "Inspect transcluded objects and delegated grants.", caps: ["layout.self"] },
  { id: "mind-map", name: "Mind Map", category: "knowledge", wasm: "./apps/mind-map-web.wasm", subtitle: "Stable-ID tree nodes with cross-links and reparenting.", controls: "Add cross-links, reparent, or rename nodes.", caps: ["layout.self"] },
  { id: "sketch", name: "Sketch", category: "knowledge", wasm: "./apps/sketch-web.wasm", subtitle: "Vector strokes with preview-only drafts and undo/copy provenance.", controls: "Begin draft, confirm stroke, undo, or copy.", caps: ["layout.self"] },

  // Viewers & Tools (15)
  { id: "docs-viewer", name: "Docs & PDF Viewer", category: "viewers", wasm: "./apps/docs-viewer-web.wasm", subtitle: "Markdown, EPUB TOC, and deterministic PDF 1.4 export.", controls: "Browse chapters and export PDF.", caps: ["layout.self"] },
  { id: "decks", name: "Decks Slides", category: "viewers", wasm: "./apps/decks-web.wasm", subtitle: "Slide decks with speaker notes and overview grid.", controls: "Left/Right navigate slides.", caps: ["layout.self"] },
  { id: "image-viewer", name: "Image Viewer", category: "viewers", wasm: "./apps/image-viewer-web.wasm", subtitle: "Pan/zoom, EXIF/BLAKE3 bar, and terminal display ladder.", controls: "Pan/zoom commands or click controls.", caps: ["layout.self"] },
  { id: "media-viewer", name: "Media & WebVTT", category: "viewers", wasm: "./apps/media-viewer-web.wasm", subtitle: "Bounded media streaming and timed WebVTT captions.", controls: "Step playback cues or inspect stream buffer.", caps: ["layout.self"] },
  { id: "sheets", name: "Sheets (Python DAG)", category: "viewers", wasm: "./apps/sheets-web.wasm", subtitle: "Reactive spreadsheet DAG with cycle and sandbox isolation.", controls: "Inspect cells and evaluate formulas.", caps: ["layout.self"] },
  { id: "notebook", name: "Notebooks (Roclet)", category: "viewers", wasm: "./apps/notebook-web.wasm", subtitle: "Jupyter v4 and reactive DAG-ordered cells.", controls: "Run cells or export .ipynb/.html/.roc.", caps: ["layout.self"] },
  { id: "file-explorer", name: "File Explorer", category: "viewers", wasm: "./apps/file-explorer-web.wasm", subtitle: "ID store browser with BLAKE3 digests and open-with dispatch.", controls: "Browse store items and metadata.", caps: ["layout.self"] },
  { id: "graph-explorer", name: "Graph Explorer (D5)", category: "viewers", wasm: "./apps/graph-explorer-web.wasm", subtitle: "Deterministic D5 polar radial graph and list/tree floor.", controls: "Focus, open, or inspect nodes and edges.", caps: ["layout.self"] },
  { id: "qr", name: "QR & D1 URI", category: "viewers", wasm: "./apps/qr-web.wasm", subtitle: "Canonical D1 uppercase alphanumeric QR encode/decode.", controls: "Encode or verify D1 URIs.", caps: ["layout.self"] },
  { id: "cal-personal", name: "Personal Calendar", category: "viewers", wasm: "./apps/cal-personal-web.wasm", subtitle: "Month and agenda views with RFC 5545 .ics import, export, and recurrence.", controls: "Add events, repeat them, page months, import or export .ics.", caps: ["layout.self"] },
  { id: "cal-shared", name: "Shared Calendar", category: "viewers", wasm: "./apps/cal-shared-web.wasm", subtitle: "Multi-writer calendar that keeps concurrent edits visible and shares free/busy per viewer.", controls: "Switch writers, add or move events, grant levels, sync, show free/busy.", caps: ["layout.self"] },
  { id: "sale-price", exampleLine: "sale 80 25 5.5", name: "Sale Price", category: "viewers", wasm: "./apps/sale-price-web.wasm", subtitle: "Estimate the total at checkout.", controls: "Enter price, discount percent and tax percent.", caps: [] },
  { id: "floor-pack", exampleLine: "floor 15 12 20 36.50 10", name: "Floor Pack", category: "viewers", wasm: "./apps/floor-pack-web.wasm", subtitle: "Price whole boxes for a room.", controls: "Enter length, width, box coverage, price and waste percentage.", caps: [] },
  { id: "drive-time", exampleLine: "drive 22:15 180 60 30", name: "Drive Time", category: "viewers", wasm: "./apps/drive-time-web.wasm", subtitle: "Include stops in an arrival estimate.", controls: "Enter departure, miles, average speed and minutes stopped.", caps: [] },
  { id: "power-cost", exampleLine: "power 1500 4 30 16.5", name: "Power Cost", category: "viewers", wasm: "./apps/power-cost-web.wasm", subtitle: "Estimate appliance energy and cost.", controls: "Enter watts, hours per day, days and cents per kWh.", caps: [] },
  { id: "focus-blocks", exampleLine: "focus 09:00 25 5 4", name: "Focus Blocks", category: "viewers", wasm: "./apps/focus-blocks-web.wasm", subtitle: "Schedule focused work and breaks.", controls: "Enter start time, work minutes, break minutes and number of blocks.", caps: [] },
  { id: "reading-pace", exampleLine: "read 320 72 14 30", name: "Reading Pace", category: "viewers", wasm: "./apps/reading-pace-web.wasm", subtitle: "Spread remaining pages over your reading days.", controls: "Enter total pages, pages finished, days left and pages per hour.", caps: [] },
  { id: "print-fit", exampleLine: "print 3600 2400 10 8", name: "Print Fit", category: "viewers", wasm: "./apps/print-fit-web.wasm", subtitle: "Compare fitting a full photo with filling the paper.", controls: "Enter pixel width and height, then paper width and height in inches.", caps: [] },
  { id: "trip-cost", exampleLine: "trip 300 30 3.5 2", name: "Trip Cost", category: "viewers", wasm: "./apps/trip-cost-web.wasm", subtitle: "Share fuel costs for a drive.", controls: "Enter miles, miles per gallon, price per gallon and travelers.", caps: [] },
  { id: "paint-plan", exampleLine: "paint 420 2 350 10", name: "Paint Plan", category: "viewers", wasm: "./apps/paint-plan-web.wasm", subtitle: "Estimate the cans for a project.", controls: "Enter area, coats, coverage per can and extra percent.", caps: [] },
  { id: "wallpaper-rolls", exampleLine: "roll 14 2.4 0.53 10.05 0.53 1.5", name: "Wallpaper Rolls", category: "viewers", wasm: "./apps/wallpaper-rolls-web.wasm", subtitle: "Estimate rolls from wall size, pattern repeat and openings.", controls: "Enter wall length and height, roll width and length, pattern repeat and opening area in metres.", caps: [] },
  { id: "moving-load-estimator", exampleLine: "add bedroom medium 6", name: "Moving Load Estimator", category: "viewers", wasm: "./apps/moving-load-estimator-web.wasm", subtitle: "Volume per room, the van size that carries it and a packing checklist.", controls: "Add boxes, furniture or sizes in cm by room; switch m³ or ft³.", caps: [] },
  { id: "pwm-frequency", exampleLine: "pwm 1kHz 25 5", name: "PWM Calculator", category: "viewers", wasm: "./apps/pwm-frequency-web.wasm", subtitle: "Turn frequency and duty into pulse times, and solve timer prescalers.", controls: "Enter pwm <frequency> <duty %> [volts], period <period> <high time>, or timer <clock> <frequency> [bits] [duty %].", caps: [] },
  { id: "serial-baud-timing", exampleLine: "uart 9600 8 n 1 16000000", name: "Serial Baud Timing", category: "viewers", wasm: "./apps/serial-baud-timing-web.wasm", subtitle: "Frame time, throughput and baud error for a UART setting.", controls: "Enter baud rate, data bits, parity n/e/o, stop bits and optionally a clock in hertz.", caps: [] },
  { id: "ohms-led-divider", exampleLine: "led supply=5 vf=2 i=20mA", name: "Ohm, LED and Divider", category: "viewers", wasm: "./apps/ohms-led-divider-web.wasm", subtitle: "Work out Ohm's law, LED series resistors and voltage dividers with exact decimals.", controls: "Try ohm v=5 r=150, led supply=5 vf=2 i=20mA or divider vin=9 r1=10k r2=10k.", caps: ["layout.self"] },
  { id: "dipole-antenna", exampleLine: "dipole f=146MHz", name: "Dipole and Antenna Lengths", category: "viewers", wasm: "./apps/dipole-antenna-web.wasm", subtitle: "Cut half-wave dipoles, quarter-wave verticals and folded dipoles to length for any frequency.", controls: "Try dipole f=146MHz, vertical f=446MHz vf=0.97, folded f=14.2MHz or wave f=7.1MHz.", caps: ["layout.self"] },
  { id: "shift-hours", exampleLine: "shift 22:30 06:15 30 4", name: "Shift Hours", category: "viewers", wasm: "./apps/shift-hours-web.wasm", subtitle: "Add up hours worked.", controls: "Enter start and end times, unpaid minutes and shift count.", caps: [] },
  { id: "unit-price", exampleLine: "compare 3.75 12 6.50 24", name: "Unit Price", category: "viewers", wasm: "./apps/unit-price-web.wasm", subtitle: "Compare two package prices.", controls: "Enter price and quantity for each package in the same unit.", caps: [] },
  { id: "metronome-tap-tempo", exampleLine: "taps 0 500 1000 1500", name: "Metronome & Tap Tempo", category: "viewers", wasm: "./apps/metronome-tap-tempo-web.wasm", subtitle: "Tap or type a tempo and list exact beat times.", controls: "Enter tap <ms>, bpm <n>, sig 3/4, accent 1 3 and beats <n>.", caps: [] },
  { id: "btu-sizing", exampleLine: "room 5 4 2.6", name: "Room BTU & Heater Sizing", category: "viewers", wasm: "./apps/btu-sizing-web.wasm", subtitle: "Estimate a room's heating load and unit size.", controls: "Enter room <l> <w> <h>, insulation good|standard|poor, delta <C> and windows <m2>.", caps: [] },
  { id: "savings-goal", exampleLine: "plan 500 125 8", name: "Savings Goal", category: "viewers", wasm: "./apps/savings-goal-web.wasm", subtitle: "Plan deposits to hit a target.", controls: "Enter a savings goal, existing savings and weeks left.", caps: [] },
  { id: "bill-split", exampleLine: "split 42.50 3 18", name: "Bill Split", category: "viewers", wasm: "./apps/bill-split-web.wasm", subtitle: "Share a restaurant bill down to the last cent.", controls: "Try split 42.50 3 18 for three people with an 18% tip.", caps: [] },
  { id: "recipe-scaler", exampleLine: "scale 4 6 1.5 cups flour", name: "Recipe Scaler", category: "viewers", wasm: "./apps/recipe-scaler-web.wasm", subtitle: "Resize your ingredients for a different number of servings.", controls: "Try scale 4 6 1.5 cups flour, then servings 4 8.", caps: [] },
  { id: "checklist", name: "Checklist", category: "viewers", wasm: "./apps/checklist-web.wasm", subtitle: "Offline shared checklists that merge in any order and flag concurrent edits.", controls: "Switch writers, add, tick, reorder or clear items, sync.", caps: ["layout.self"] },
  { id: "timers", name: "Timers", category: "viewers", wasm: "./apps/timers-web.wasm", subtitle: "Countdown timers and a Pomodoro cycle that ring even while the app is closed.", controls: "Start, pause, resume or cancel named timers; run or skip Pomodoro phases.", caps: ["layout.self"] },
  { id: "poll", name: "Poll", category: "viewers", wasm: "./apps/poll-web.wasm", subtitle: "Plurality, approval, or ranked-choice voting with one ballot each.", controls: "Ask, add options, vote by number, close.", caps: ["layout.self"] },
  { id: "whiteboard", exampleLine: "note 0 0 yellow hello", name: "Whiteboard", category: "viewers", wasm: "./apps/whiteboard-web.wasm", subtitle: "A shared board of notes, frames and links with locks, dot voting and cursors, merged in any order.", controls: "Switch participants, place notes and frames, link, move, lock, vote, sync.", caps: ["layout.self"] },
  { id: "bookmarks", name: "Bookmarks", category: "viewers", wasm: "./apps/bookmarks-web.wasm", subtitle: "Save links, clip page text so it outlives the page, search it all.", controls: "Add a URL, tag, clip, find, import or export a bookmark file.", caps: ["layout.self"] },
  { id: "diff-patch-view", exampleLine: "paste", name: "Diff & Patch Hunk Viewer", category: "viewers", wasm: "./apps/diff-patch-view-web.wasm", subtitle: "Paste a unified diff and read it per file and per hunk, side by side.", controls: "Enter paste, the diff lines, then end. Then stats, hunk <n>, side <n>, next or prev.", caps: [] },
  { id: "qotd", name: "QOTD", category: "viewers", wasm: "./apps/qotd-web.wasm", subtitle: "Deterministic daily quote with curated fallback.", controls: "Inspect daily quote and submit additions.", caps: ["layout.self"] },
  { id: "recommendations", name: "Recommendations", category: "viewers", wasm: "./apps/recommendations-web.wasm", subtitle: "Versioned provenance envelopes with read-authority filtering.", controls: "Browse merged Recent, Recommendations, and Activity.", caps: ["layout.self"] },

  // Protocol Viewers (5)
  { id: "html-viewer", name: "HTML Viewer", category: "protocols", wasm: "./apps/html-viewer-web.wasm", subtitle: "Sanitized semantic HTML viewer with numbered links.", controls: "Open documents and follow numbered links.", caps: ["layout.self"] },
  { id: "gopher-viewer", name: "Gopher Viewer", category: "protocols", wasm: "./apps/gopher-viewer-web.wasm", subtitle: "RFC 1436 menu parser, search, and dot-unstuffing.", controls: "Navigate Gopher selectors.", caps: ["layout.self"] },
  { id: "gemini-viewer", name: "Gemini Viewer", category: "protocols", wasm: "./apps/gemini-viewer-web.wasm", subtitle: "Gemtext viewer with TLS TOFU verification and status 10/11 prompts.", controls: "Browse Gemini capsules.", caps: ["layout.self"] },
  { id: "telnet-viewer", name: "Telnet Viewer", category: "protocols", wasm: "./apps/telnet-viewer-web.wasm", subtitle: "RFC 854/1073/1091 IAC NAWS/TTYPE client with plaintext gate.", controls: "Send NVT lines or resize viewport.", caps: ["layout.self"] },
  { id: "ssh-viewer", name: "SSH Viewer", category: "protocols", wasm: "./apps/ssh-viewer-web.wasm", subtitle: "Host-key verified OSC 133 command blocks (raw PTY separated).", controls: "Execute structured commands.", caps: ["layout.self"] },

  // Meta / Layout & Default View (2)
  {
    id: "layout",
    name: "Layout Meta-App",
    category: "meta",
    wasm: "./apps/layout-web.wasm",
    subtitle: "Pure recursive embed-only workspace compositor with 12 presets.",
    controls: "Switch presets, nest slots, and test XL/LG/MD/SM breakpoints.",
    caps: ["layout.self", "embed.slot"],
  },
  {
    id: "default-view",
    name: "Default View",
    category: "meta",
    wasm: "./apps/default-view-web.wasm",
    subtitle: "5-region Default id Layout View (QOTD, Stream, Explore+Graph, Discover, Apps/BG).",
    controls: "Press 1–5 to switch regions with zero restarts; click + Launch App.",
    caps: ["layout.self"],
  },
];

const categoryTabsEl = document.getElementById("category-tabs");
const tabsEl = document.getElementById("game-tabs");
const sessionPillsEl = document.getElementById("session-pills");
const poolBgCountEl = document.getElementById("pool-bg-count");
const layoutSelectEl = document.getElementById("layout-preset-select");
const workspaceSlotsEl = document.getElementById("workspace-slots");
const secondarySlotsEl = document.getElementById("secondary-slots");

const titleEl = document.getElementById("game-title");
const subtitleEl = document.getElementById("game-subtitle");
const controlsEl = document.getElementById("game-controls");
const screenHost = document.getElementById("screen-host");
const recordsEl = document.getElementById("records-view");
const wantsEl = document.getElementById("wants-view");
const metaEl = document.getElementById("module-meta");
const statusEl = document.getElementById("status-line");

const seatControlsEl = document.getElementById("seat-controls");
const btnSeat1 = document.getElementById("btn-seat-1");
const btnSeat2 = document.getElementById("btn-seat-2");
const btnLeaveSeat = document.getElementById("btn-leave-seat");

const tickControlsEl = document.getElementById("tick-controls");
const btnTickToggle = document.getElementById("btn-tick-toggle");
const btnTickSpeed = document.getElementById("btn-tick-speed");
const btnTickStep = document.getElementById("btn-tick-step");

const btnBackground = document.getElementById("btn-background");
const btnRestart = document.getElementById("btn-restart");
const btnSave = document.getElementById("btn-save");
const btnLoad = document.getElementById("btn-load");
const keypadEl = document.getElementById("keypad");

const sessionPool = new WasmSessionPool();
window.__rocWebSessionPool = sessionPool;

let activeCategory = "all";
let activeLayoutPreset = "single";
let activeAppMeta = APP_CATALOG[0];
let activeSessionId = null;
let activeParticipant = 1;
const joinedSeatsBySession = new Map();
let clockSignature = "";
let tickTimers = [];
let ticksPaused = false;
let tickSpeed = 1;
let tickIntervalMs = 1000;

function clearTimers() {
  clockSignature = "";
  for (const id of tickTimers) clearInterval(id);
  tickTimers = [];
}

function setStatus(message) {
  statusEl.textContent = message;
}

function sessionIdFor(appMeta) {
  return `sess-${appMeta.id}`;
}

function getJoinedSet(sid) {
  let set = joinedSeatsBySession.get(sid);
  if (!set) {
    set = new Set();
    joinedSeatsBySession.set(sid, set);
  }
  return set;
}

function renderSessionPoolBar() {
  const list = sessionPool.listSessions();
  const bgCount = list.filter((s) => s.status === "background").length;
  poolBgCountEl.textContent = `Background (${bgCount})`;
  poolBgCountEl.dataset.bgCount = String(bgCount);

  sessionPillsEl.replaceChildren();
  if (list.length === 0) {
    const empty = document.createElement("li");
    empty.className = "session-pill muted";
    empty.textContent = "No active sessions yet";
    sessionPillsEl.append(empty);
    return;
  }

  for (const info of list) {
    const li = document.createElement("li");
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `session-pill${info.sessionId === activeSessionId ? " active" : ""}`;
    btn.textContent = `${info.appId} [${info.status}]`;
    btn.addEventListener("click", () => {
      const meta = APP_CATALOG.find((a) => a.id === info.appId);
      if (meta) selectApp(meta);
    });
    li.append(btn);
    sessionPillsEl.append(li);
  }
}

function renderSecondarySlots() {
  if (!secondarySlotsEl || !workspaceSlotsEl) return;
  workspaceSlotsEl.className = `workspace-slots layout-${activeLayoutPreset}`;
  const others = sessionPool
    .listSessions()
    .filter((s) => s.sessionId !== activeSessionId);

  if (activeLayoutPreset === "single" || others.length === 0) {
    secondarySlotsEl.hidden = true;
    secondarySlotsEl.replaceChildren();
    return;
  }

  const maxExtra = activeLayoutPreset === "quarters" ? 3 : activeLayoutPreset === "id_default_home" ? 4 : 1;
  secondarySlotsEl.hidden = false;
  secondarySlotsEl.replaceChildren();

  for (const info of others.slice(0, maxExtra)) {
    const pane = document.createElement("div");
    pane.className = "slot-pane slot-secondary";
    pane.dataset.sessionId = info.sessionId;

    const header = document.createElement("div");
    header.className = "slot-pane-header";
    const title = document.createElement("strong");
    title.textContent = `${info.appId} (${info.sessionId})`;
    const focusBtn = document.createElement("button");
    focusBtn.type = "button";
    focusBtn.className = "btn btn-sm";
    focusBtn.textContent = "Focus";
    focusBtn.addEventListener("click", () => {
      const meta = APP_CATALOG.find((a) => a.id === info.appId);
      if (meta) selectApp(meta);
    });
    header.append(title, focusBtn);

    const body = document.createElement("div");
    body.className = "slot-pane-body";
    try {
      const rawView = sessionPool.getView(info.sessionId);
      renderSurface(body, rawView, {
        onInput: (input) => {
          sessionPool.sendInput(info.sessionId, 1, input);
          renderSecondarySlots();
        },
        onAction: (action) => {
          sessionPool.sendInput(info.sessionId, 1, action);
          renderSecondarySlots();
        },
      });
    } catch {
      body.textContent = "(background session alive)";
    }

    pane.append(header, body);
    secondarySlotsEl.append(pane);
  }
}

function syncTickTimers(requested) {
  clearTimers();
  const sid = activeSessionId;
  if (!sid || !sessionPool.has(sid)) return;
  const subscriptions = requested ?? hostTickIntervals(sessionPool.getWants(sid));
  clockSignature = subscriptions.join(",");
  const bridge = sessionPool.getCapBridge(sid);
  const intervals = subscriptions.filter(ms => bridge.canSubscribe(`time.tick:${ms}`).ok);
  if (intervals.length === 0) {
    tickControlsEl.hidden = true;
    return;
  }
  tickControlsEl.hidden = false;
  tickIntervalMs = intervals[0];
  btnTickToggle.textContent = ticksPaused ? "Resume" : "Pause";
  btnTickSpeed.textContent = `Speed: ${tickSpeed}×`;
  if (ticksPaused) return;

  const timers = tickTimers;
  for (const baseMs of intervals) {
    const period = Math.max(50, Math.round(baseMs / tickSpeed));
    const id = setInterval(() => {
      if (timers !== tickTimers || sid !== activeSessionId || !sessionPool.has(sid)) return;
      sessionPool.sendHostEvent(sid, {
        cap: "time.tick",
        interval: baseMs,
        now: Date.now(),
      });
      sessionPool.tickBackground(Date.now(), { onlyBackground: true, respectInterval: true });
      render();
    }, period);
    tickTimers.push(id);
  }
}

function ensureSeatJoined(pid) {
  if (!activeSessionId || !sessionPool.has(activeSessionId)) return;
  if (!wantsPlayers(sessionPool.getWants(activeSessionId))) return;
  const set = getJoinedSet(activeSessionId);
  if (set.has(pid)) return;
  set.add(pid);
  const name = pid === 1 ? "p1" : "p2";
  sessionPool.sendHostEvent(activeSessionId, {
    cap: "players",
    event: "joined",
    participant: { id: pid, name },
  });
}

function render() {
  if (!activeSessionId || !sessionPool.has(activeSessionId)) return;
  const rawView = sessionPool.getView(activeSessionId);
  const parsed = parseView(rawView);
  if (parsed.kind === "screen") {
    renderScreen(screenHost, parsed);
  } else if (parsed.kind === "text" && parsed.version === undefined) {
    renderPlainText(screenHost, parsed.text, {
      onInput: (input) => dispatchInput(input),
    });
  } else {
    renderSurface(screenHost, rawView, {
      onInput: (input) => dispatchInput(input),
      onAction: (action) => dispatchInput(action),
      onFormResult: (res) => dispatchInput(JSON.stringify(res)),
    });
  }

  const recsRaw = sessionPool.getRecordsRaw(activeSessionId);
  try {
    recordsEl.textContent = JSON.stringify(JSON.parse(recsRaw), null, 2);
  } catch {
    recordsEl.textContent = recsRaw;
  }

  const wants = sessionPool.getWants(activeSessionId);
  wantsEl.textContent = JSON.stringify(wants, null, 2);
  // Some games subscribe only once the player presses start. Never
  // restart the clock on every steering input.
  const subscriptions = hostTickIntervals(wants);
  if (subscriptions.join(",") !== clockSignature) syncTickTimers(subscriptions);
  renderSessionPoolBar();
  renderSecondarySlots();
}

function dispatchInput(text) {
  if (!activeSessionId || !sessionPool.has(activeSessionId)) return;
  ensureSeatJoined(activeParticipant);
  sessionPool.sendInput(activeSessionId, activeParticipant, text);
  render();
}

function renderAppTabs() {
  tabsEl.replaceChildren();
  const visible =
    activeCategory === "all"
      ? APP_CATALOG
      : APP_CATALOG.filter((a) => a.category === activeCategory);

  for (const app of visible) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `tab-btn${app.id === activeAppMeta.id ? " active" : ""}`;
    btn.dataset.gameId = app.id;
    btn.textContent = app.name;
    btn.addEventListener("click", () => {
      window.location.hash = app.id;
      selectApp(app);
    });
    tabsEl.append(btn);
  }
}

function renderCategoryTabs() {
  categoryTabsEl.replaceChildren();
  for (const cat of CATEGORIES) {
    const count =
      cat.id === "all"
        ? APP_CATALOG.length
        : APP_CATALOG.filter((a) => a.category === cat.id).length;
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `cat-btn${cat.id === activeCategory ? " active" : ""}`;
    btn.dataset.categoryId = cat.id;
    btn.textContent = `${cat.label} (${count})`;
    btn.addEventListener("click", () => {
      activeCategory = cat.id;
      renderCategoryTabs();
      renderAppTabs();
    });
    categoryTabsEl.append(btn);
  }
}

// Line-oriented guests consume a complete command, never a keystroke.
const lineControls = document.getElementById("line-controls");
const appLine = document.getElementById("app-line");
lineControls.addEventListener("submit", (event) => {
  event.preventDefault();
  if (!lineControls.hidden && activeSessionId === sessionIdFor(activeAppMeta)) {
    dispatchInput(appLine.value);
    appLine.select();
  }
});

const originalKeys = Array.from(keypadEl.childNodes);
async function selectApp(appMeta) {
  const game = midway.get(appMeta.id);
  // The development host is single-step. The public player schedules CPU turns.
  const pad = game?.playhouse && game.mode!=="Solo" ? [...game.keys,["c","CPU move"]] : game?.keys;
  keypadEl.replaceChildren(...(game ? pad.map(([key,label])=>{
    const btn = document.createElement("button");
    btn.className = "btn btn-sm";
    btn.type = "button";
    btn.dataset.key = key;
    btn.textContent = label;
    return btn;
  }) : originalKeys));
  lineControls.hidden = true;
  keypadEl.hidden = Boolean(appMeta.exampleLine);
  clearTimers();
  const prevSid = activeSessionId;
  if (prevSid && prevSid !== sessionIdFor(appMeta) && sessionPool.has(prevSid)) {
    sessionPool.background(prevSid);
  }

  activeAppMeta = appMeta;
  activeParticipant = 1;
  ticksPaused = false;
  tickSpeed = 1;

  renderAppTabs();
  titleEl.textContent = appMeta.name;
  subtitleEl.textContent = appMeta.subtitle;
  controlsEl.textContent = appMeta.controls;
  setStatus(`Mounting ${appMeta.wasm} via WasmSessionPool…`);

  const sid = sessionIdFor(appMeta);
  try {
    const seed = BigInt(Date.now() & 0xfffffff);
    const mounted = await sessionPool.mount({
      sessionId: sid,
      appId: appMeta.id,
      slotId: "primary",
      pageId: activeLayoutPreset,
      src: appMeta.wasm,
      seed,
      mode: "embed",
      allowedCaps: appMeta.caps ?? ["layout.self"],
    });
    activeSessionId = sid;
    if (appMeta.exampleLine && appMeta === activeAppMeta) {
      lineControls.hidden = false;
      appLine.value = appMeta.exampleLine;
    }

    const wants = sessionPool.getWants(sid);
    const hasPlayers = wantsPlayers(wants);
    seatControlsEl.hidden = !hasPlayers;
    if (hasPlayers && appMeta.seats) {
      btnSeat1.textContent = appMeta.seats[0];
      btnSeat2.textContent = appMeta.seats[1];
      btnSeat1.classList.add("active");
      btnSeat2.classList.remove("active");
      ensureSeatJoined(1);
    }

    const sessionInfo = sessionPool.listSessions().find((s) => s.sessionId === sid);
    metaEl.replaceChildren();
    const metaEntries = [
      ["Platform", "roc-web-wasm + WasmSessionPool"],
      ["Session", `${sid} (${mounted.reused ? "reused live" : "new"})`],
      ["Category", appMeta.category],
      ["Module", appMeta.wasm],
      ["Status", sessionInfo?.status ?? "foreground"],
      ["Imports", "0 (import-free wasm32)"],
    ];
    for (const [k, v] of metaEntries) {
      const dt = document.createElement("dt");
      dt.textContent = k;
      const dd = document.createElement("dd");
      dd.textContent = v;
      metaEl.append(dt, dd);
    }

    syncTickTimers();
    render();
    screenHost.focus();
    setStatus(
      mounted.reused
        ? `Reattached live session ${sid} (${appMeta.name}) with 0 restarts.`
        : `Ready — mounted ${appMeta.name} (${sid}).`,
    );
  } catch (err) {
    activeSessionId = null;
    screenHost.textContent = `Could not load ${appMeta.wasm}.\nRun: bash pkgs/id/examples/roc-web-wasm/build-apps.sh ${appMeta.id}\n\n${err.message}`;
    setStatus(`Module not yet built or failed to load: ${err.message}`);
    renderSessionPoolBar();
  }
}

layoutSelectEl.addEventListener("change", () => {
  activeLayoutPreset = layoutSelectEl.value;
  renderSecondarySlots();
  setStatus(`Switched layout preset to "${activeLayoutPreset}" (live sessions preserved).`);
});

btnBackground.addEventListener("click", () => {
  if (!activeSessionId || !sessionPool.has(activeSessionId)) return;
  sessionPool.background(activeSessionId);
  renderSessionPoolBar();
  renderSecondarySlots();
  setStatus(`Backgrounded ${activeSessionId}; live state preserved.`);
});

screenHost.addEventListener("keydown", (event) => {
  if (activeAppMeta.exampleLine) return;
  const encoded = midway.has(activeAppMeta.id) ? gameKey(event.key) : encodeKeyEvent(event);
  if (encoded === null) return;
  event.preventDefault();
  dispatchInput(encoded);
});

keypadEl.addEventListener("click", (event) => {
  const btn = event.target.closest("button[data-key]");
  if (!btn) return;
  const encoded = encodeKeyEvent({ key: btn.dataset.key });
  if (encoded !== null) dispatchInput(encoded);
  screenHost.focus();
});

btnSeat1.addEventListener("click", () => {
  activeParticipant = 1;
  btnSeat1.classList.add("active");
  btnSeat2.classList.remove("active");
  ensureSeatJoined(1);
  screenHost.focus();
  setStatus(`Switched active input to ${btnSeat1.textContent}.`);
});

btnSeat2.addEventListener("click", () => {
  activeParticipant = 2;
  btnSeat2.classList.add("active");
  btnSeat1.classList.remove("active");
  ensureSeatJoined(2);
  screenHost.focus();
  setStatus(`Switched active input to ${btnSeat2.textContent} (2P hot-seat).`);
});

btnLeaveSeat.addEventListener("click", () => {
  if (!activeSessionId || !sessionPool.has(activeSessionId)) return;
  if (!wantsPlayers(sessionPool.getWants(activeSessionId))) return;
  getJoinedSet(activeSessionId).delete(activeParticipant);
  const name = activeParticipant === 1 ? "p1" : "p2";
  sessionPool.sendHostEvent(activeSessionId, {
    cap: "players",
    event: "left",
    participant: { id: activeParticipant, name },
  });
  render();
  screenHost.focus();
  setStatus(`Participant ${activeParticipant} left seat (AI takes over).`);
});

btnTickToggle.addEventListener("click", () => {
  ticksPaused = !ticksPaused;
  syncTickTimers();
  screenHost.focus();
});

btnTickSpeed.addEventListener("click", () => {
  tickSpeed = tickSpeed === 1 ? 2 : tickSpeed === 2 ? 4 : 1;
  syncTickTimers();
  screenHost.focus();
});

btnTickStep.addEventListener("click", () => {
  if (tickControlsEl.hidden || !activeSessionId || !sessionPool.has(activeSessionId)) return;
  sessionPool.sendHostEvent(activeSessionId, {
    cap: "time.tick",
    interval: tickIntervalMs,
    now: Date.now(),
  });
  render();
  screenHost.focus();
});

btnRestart.addEventListener("click", async () => {
  if (!activeSessionId || !sessionPool.has(activeSessionId)) return;
  joinedSeatsBySession.delete(activeSessionId);
  sessionPool.destroy(activeSessionId);
  activeSessionId = null;
  await selectApp(activeAppMeta);
  setStatus(`Restarted ${activeAppMeta.name}.`);
});

btnSave.addEventListener("click", () => {
  if (!activeSessionId || !sessionPool.has(activeSessionId)) return;
  const snap = sessionPool.getSnapshot(activeSessionId);
  localStorage.setItem(`roc-web-wasm:snapshot:${activeAppMeta.id}`, snap);
  setStatus(`Saved ${activeAppMeta.name} snapshot (${snap.length} bytes).`);
});

btnLoad.addEventListener("click", () => {
  if (!activeSessionId || !sessionPool.has(activeSessionId)) return;
  const snap = localStorage.getItem(`roc-web-wasm:snapshot:${activeAppMeta.id}`);
  if (!snap) {
    setStatus(`No saved snapshot for ${activeAppMeta.name}.`);
    return;
  }
  sessionPool.restoreSnapshot(activeSessionId, snap);
  render();
  screenHost.focus();
  setStatus(`Restored ${activeAppMeta.name} snapshot (${snap.length} bytes).`);
});

const nodePersistenceClient = createHostingPersistenceClient();
if (btnSave?.parentElement && typeof document.createElement === "function") {
  const btnSaveNode = document.createElement("button");
  btnSaveNode.type = "button";
  btnSaveNode.id = "btn-save-node";
  btnSaveNode.className = "btn";
  btnSaveNode.textContent = "Save to Node";
  const btnLoadNode = document.createElement("button");
  btnLoadNode.type = "button";
  btnLoadNode.id = "btn-load-node";
  btnLoadNode.className = "btn";
  btnLoadNode.textContent = "Load from Node";
  btnSave.parentElement.append(btnSaveNode, btnLoadNode);

  btnSaveNode.addEventListener("click", async () => {
    if (!activeSessionId || !sessionPool.has(activeSessionId)) return;
    const snap = sessionPool.getSnapshot(activeSessionId);
    const instanceId = `wasm-${activeAppMeta.id}`;
    try {
      let epoch = 1;
      try {
        const existing = await nodePersistenceClient.getInstance(instanceId);
        epoch = existing.instance?.write_lease_epoch ?? 1;
      } catch (err) {
        if (err?.status === 404) {
          await nodePersistenceClient.createInstance({
            instanceId,
            appId: activeAppMeta.id,
            policy: "autosaved",
            writeLeaseEpoch: 1,
          });
        } else {
          throw err;
        }
      }
      const saved = await nodePersistenceClient.putAutoSave(instanceId, {
        tick: Date.now(),
        writeLeaseEpoch: epoch,
        state: snap,
        milestone: true,
      });
      setStatus(`Saved ${activeAppMeta.name} to node (${instanceId} seq=${saved.seq}).`);
    } catch (err) {
      localStorage.setItem(`roc-web-wasm:snapshot:${activeAppMeta.id}`, snap);
      setStatus(`Node save unavailable (${err.message}); saved locally instead.`);
    }
  });

  btnLoadNode.addEventListener("click", async () => {
    if (!activeSessionId || !sessionPool.has(activeSessionId)) return;
    const instanceId = `wasm-${activeAppMeta.id}`;
    try {
      const latest = await nodePersistenceClient.getLatestAutoSave(instanceId);
      const snap = latest.state_utf8;
      if (!snap) {
        setStatus(`Node snapshot for ${activeAppMeta.name} is empty.`);
        return;
      }
      sessionPool.restoreSnapshot(activeSessionId, snap);
      render();
      screenHost.focus();
      setStatus(`Loaded ${activeAppMeta.name} from node (seq=${latest.checkpoint?.seq}).`);
    } catch (err) {
      const fallback = localStorage.getItem(`roc-web-wasm:snapshot:${activeAppMeta.id}`);
      if (fallback) {
        sessionPool.restoreSnapshot(activeSessionId, fallback);
        render();
        screenHost.focus();
        setStatus(`Node load unavailable (${err.message}); restored local snapshot.`);
      } else {
        setStatus(`No node or local snapshot for ${activeAppMeta.name}.`);
      }
    }
  });
}

renderCategoryTabs();
const initialHash = window.location.hash.replace(/^#/, "");
const initialApp = APP_CATALOG.find((a) => a.id === initialHash) ?? APP_CATALOG[0];
selectApp(initialApp);
