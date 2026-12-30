// Private tooling only. A catalog entry selects a publisher-authored
// sequence. It can never supply its own commands, clock or authorization.
import { checkDemoSlot } from "./builtin-demo-slot.mjs";
import { gameDemo, gameDemoIds } from "./builtin-game-demos.mjs";
import { formDemo } from "./builtin-form-demos.mjs";
import { tools } from "../player/touch/tools.mjs";
import { captureDemo } from "../player/isolation/release-demo.mjs";

// These are guest inputs, not shell commands. A number is one authorized
// timer interval in milliseconds. The sandbox checks the subscription
// against the guest before each tick. A string is always a whole input.
const listings = new Map([
  ["abyss-ledger", ["shop", "map", "d"]],
  ["akari-lightup", ["hint", "bulb a6"]],
  ["anagram-arena", ["shuffle", "hint"]],
  ["ant-colony-sim", ["scent ne", 200, "step 50"]],
  ["arc-sling", ["heavy", "^", "fire"]],
  ["archivists-conspiracy", ["clues", "hint"]],
  ["atc-sequencing", ["b", 1000, 1000, "a"]],
  ["aurora-reach", ["rescue 0", "a", "A"]],
  ["awg-wire-drop", ["wire 2.5mm2 aluminium", "current 16", "volts 230", "run 50ft"]],
  ["axiom-blocks", ["right", "right", "down"]],
  ["bastion-turn", ["hint", "end"]],
  ["bloodline-ascent", ["n"]],
  ["boids-flock", ["sep+", "cohere+", "step 5"]],
  ["brass-lantern-if", ["take lantern", "examine stair"]],
  ["bubble-keep", ["d", 240, "space", 240, 240]],
  ["bulls-and-cows", ["1234", "5678"]],
  ["cage-sudoku", ["hint", "hint", "check"]],
  ["cal-shared", ["add ev1 2026-12-01 09:00 60 Standup", "grant bob edit", "as bob", "sync alice bob", "move ev1 2026-12-01 10:00 60"]],
  ["canasta", ["draw", "discard 4C"]],
  ["canopy-courier", ["d", 410, "d", 410]],
  ["chain-blobs", ["rot", "drop", "drop"]],
  ["checklist", ["list groceries", "add m1 Milk", "add e1 Eggs", "check m1"]],
  ["chomper-maze", ["d", "d", "s"]],
  ["copper-current", ["switch", "step", "step"]],
  ["core-arena", ["step 5", "step 10"]],
  ["core-graph", ["object n1 hello", "collect c1 n1"]],
  ["cribbage", ["discard 8C 9S"]],
  ["cryptogram", ["hint", "hint"]],
  ["cube-drills", ["1", "2", "1"]],
  ["daily-lexicon", ["crane", "swift"]],
  ["deck-delver", ["play 1", "end"]],
  ["default-view", ["2", "3", "4"]],
  ["diplomacy-at-dawn", ["orders", "resolve"]],
  ["dragon-inn-door", ["inn", "forest"]],
  ["echo-bats", ["d", 440, "x", 440]],
  ["echo-spire", ["right", "right"]],
  ["eight-queens", ["x", "d", "s", "s", "x"]],
  ["eights", ["play 4S", "cpu"]],
  ["ember-engine-idle", ["gather", "stoke", "advance 4"]],
  ["ember-quest", ["d", 300, "slash", 300]],
  ["falling-sand-lab", ["pick water", "rect 28 8 31 8", 100, 100]],
  ["fifteen-puzzle", ["hint", "hint"]],
  ["fillomino", ["hint"]],
  ["freecell", ["hint"]],
  ["futoshiki", ["hint", "hint"]],
  ["galley-rush", ["solo", "soup", "stew", "tart"]],
  ["gauntlet-crawl", ["d", 200, "f", 200, "d", 200]],
  ["ghost-armada", ["step", "step", "step", "engage"]],
  ["gin-rummy", ["take", "hint"]],
  ["girder-climb", ["d", 260, "space", 260, 260, 260]],
  ["graph-explorer", ["focus obj-reply-1", "zoom 3"]],
  ["gravity-slalom", ["aim 2", "power 6", "launch", 50, 50, 50, 50]],
  ["guildhall-frontier", ["register hero warrior", "talk herald", "travel market-exchange"]],
  ["hanabi", ["suggest", "auto", "auto"]],
  ["harbor-hex", ["1 q"]],
  ["hashi-bridges", ["hint", "hint", "hint"]],
  ["heirloom-bazaar", ["deed r1 felled-hydra", "deed r1 crossed-abyss", "provenance r1"]],
  ["hex-minesweeper", ["reveal 4 4", "hint"]],
  ["hitori", ["shade 1 1", "circle 1 2", "hint"]],
  ["hnefatafl", ["f10 e10", "hint"]],
  ["holdem", ["as p4", "call", "as p1", "call", "as p2", "call", "as p3", "check"]],
  ["horde-survival", ["d", 250, 250, "w", 250, 250]],
  ["horde-vanguard", ["d", "d", "dash d", "step 10"]],
  ["image-viewer", ["zoom +", "pan right", "ladder halfblock"]],
  ["instagram", ["play", "answer 2", "next"]],
  ["irc", ["/join #general", "/hist 4"]],
  ["joust-flap", ["f", 150, "d", 150, "f", 150]],
  ["kakuro", ["hint", "hint", "check"]],
  ["kenken", ["note b3 125", "hint", "hint"]],
  ["killer-sudoku", ["hint", "hint"]],
  ["knight-tour", ["12", "24", "05", "17", "36", "57", "65"]],
  ["koi-koi", ["cpu", "cpu", "cpu"]],
  ["kuromasu", ["b3"]],
  ["launchpad", ["challenge", "answer id/photo-vault", "next"]],
  ["layout", ["preset:quarters", "assign top_left chess"]],
  ["lending", ["checkout DRILL-01 BORROWER-ALICE", "glance"]],
  ["letter-lattice", ["c2", "d3", "d2", "enter", "eel"]],
  ["lexicon-ledger", ["guess 0 water", "guess 1 seed", "guess 2 grow", "guess 3 sun", "wave"]],
  ["liars-dice", ["roll salt-one-11", "as p2", "roll salt-two-22", "as p1", "bid 1 1", "as p2", "liar"]],
  ["lights-out", ["press 2 3", "press 3 3", "hint"]],
  ["loom-loop", ["tap:0", "tap:1", "flip", "tap:2"]],
  ["lounge", ["challenge", "answer 12", "answer 6"]],
  ["mahjong-solitaire", ["match 21 13", "match 87 105", "match 1 99", "match 75 67"]],
  ["mastermind", ["guess RRRR", "guess GGBB", "auto"]],
  ["masyu", ["link 1 1 right", "link 1 2 down", "link 2 2 right"]],
  ["media-viewer", ["play", "seek 2500"]],
  ["mexican-train", ["solo", "hint", "auto", "auto"]],
  ["mini-crossword", ["across 1 crab", "across 5 white", "check"]],
  ["mirror-lasers", ["hint", "rotate:2"]],
  ["missile-command", ["w", 200, "f", 200, 200, "a", 200]],
  ["nonogram-picross", ["hint", "hint"]],
  ["notebook", ["add_code c1 total = sum([10, 20, 30])", "add_code c2 res = round(total * 1.5, 2)", "run"]],
  ["notion", ["page Architecture Spec", "block p1 todo Review draft"]],
  ["nurikabe", ["hint", "hint", "hint"]],
  ["obsidian", ["note Atlas A guide", "note Daily Read [[Atlas]]", "backlinks Atlas"]],
  ["oh-hell", ["cpu", "cpu", "cpu", "hint"]],
  ["orb-merge", ["left", "drop", "drop", "right", "drop"]],
  ["pair-paths", ["draw a 1,1 2,1 3,1 4,1 5,1 5,2", "draw b 4,2 4,3 4,4 3,4 2,4 2,3 3,3 3,2", "draw c 2,2 1,2 1,3 1,4 1,5 2,5 3,5 4,5", "draw d 5,5 5,4 5,3"]],
  ["peg-solitaire", ["jump 4,2 4,4", "jump 2,3 4,3", "jump 3,5 3,3", "jump 1,5 3,5"]],
  ["pentomino-tiling", ["hint", "hint", "hint"]],
  ["phpbb", ["challenge", "answer 4", "answer 4"]],
  ["pinball-table", ["launch 9", 50, 50, "left", 50, "right", 50]],
  ["pinochle", ["as p2", "bid 20", "as p3", "pass", "as p4", "bid 21", "as p1", "pass"]],
  ["prism-match", ["swap 3 0 3 1", "swap 2 4 2 5"]],
  ["quiet-march", ["cpu", "3 4 3", "3 4 3", "3 4 0", "3 4 2"]],
  ["recommendations", ["challenge", "answer obj-systems-guide", "answer roc-patterns"]],
  ["rhythm-lanes", ["step 31", 50, "d", "step 23", 50, "d", "step 7", 50, "d"]],
  ["riichi-mahjong", ["draw", "discard 1"]],
  ["rummy-500", ["cpu", "draw", "hint"]],
  ["sand-factory", ["line sand 6 2 16 2", "step 5"]],
  ["set-daily", ["set B D E", "set B F I"]],
  ["sheets", ["SET A1 10", "SET A2 20", "SET A3 30", "SET B1 =AVG(A1:A3)"]],
  ["shogi", ["7g7f", "3c3d", "8h2b+"]],
  ["skat", ["as p3", "bid 18", "as p2", "hold"]],
  ["sky-courier", ["buy 0", "buy 0", "fly 1", "sell 0"]],
  ["skyscrapers-puzzle", ["a1 5", "note c2 125", "select b2"]],
  ["slitherlink", ["line h 2 3", "cross v 1 1"]],
  ["sokoban", ["l", "l", "l"]],
  ["spider-solitaire", ["deal", "hint"]],
  ["sprite-studio", ["dot 0 0 17", "dupe", "flip"]],
  ["ssh-viewer", ["challenge", "answer 2", "answer 3"]],
  ["star-sector-bbs", ["warp 2", "buy ore 5", "warp 3", "sell ore 5"]],
  ["star-swarm", ["left", "fire", 120, 120]],
  ["stix-slice", ["l 2", "r 5", "d", "d"]],
  ["street-brawler", ["d", "j", "j", "k"]],
  ["study", ["challenge", "answer Paris", "next", "answer au"]],
  ["stunt-bike-trials", ["gas", "step 30"]],
  ["sudoku", ["hint", "hint"]],
  ["sundial-sprint", ["d", 420, 420, 420]],
  ["tangram", ["L1 w 3", "L1 turn", "P flip"]],
  ["telnet-viewer", ["challenge", "answer 2", "answer 3"]],
  ["tetromino-well", ["left", "drop", "drop"]],
  ["traffic-flow-sim", ["plan 0 3 13 0", 100, 100]],
  ["traffic-jam", ["Bl1", "Cu2", "Xr4"]],
  ["tunnel-digger", ["s", 400, "a", 400, "pump"]],
  ["twinstick-arena", ["move ne", "fire sw", 50, 50, 50]],
  ["twitter", ["challenge", "answer 4", "answer 2"]],
  ["vaultbreak", ["d", "move e", "s", "pulse"]],
  ["vector-tank", ["a", "w", "x", 200, 200]],
  ["wireworld-lab", ["load clock", "step 10"]],
  ["word-search", ["select 0 5", "hint"]],
]);

// The reserved local preset skips network subscriptions in these apps.
const local = new Set([
  "guildhall-frontier", "instagram", "irc", "lounge", "notion", "obsidian", "phpbb", "twitter",
]);
const games = new Set(gameDemoIds);
function kind(id) {
  if (typeof id !== "string") throw Error("builtin-preview");
  const candidates = [games.has(id) && "portable", Object.hasOwn(tools, id) && "form",
    listings.has(id) && "listing"].filter(Boolean);
  if (candidates.length > 1) throw Error("builtin-preview-duplicate");
  return candidates[0] ?? "missing";
}

// Coverage is an editing aid, not a build or custody receipt.
export function previewCoverage(entries) {
  const seen = new Set();
  const groups = { portable: [], form: [], listing: [], missing: [], services: [] };
  for (const { id, service } of entries) {
    if (typeof id !== "string" || !/^[a-z0-9][a-z0-9_-]{0,127}$/.test(id) ||
        typeof service !== "boolean" || seen.has(id)) throw Error("builtin-preview-entry");
    seen.add(id);
    groups[service ? "services" : kind(id)].push(id);
  }
  return groups;
}

export const listingIds = Object.freeze([...listings.keys()]);
export function catalogDemo(id) {
  const group = kind(id);
  if (group === "portable") return gameDemo(id);
  if (group === "form") return formDemo(id);
  if (group !== "listing") throw Error("builtin-preview");
  let now = 0;
  const actions = listings.get(id).map(step => {
    if (Number.isSafeInteger(step) && step > 0) {
      now += step;
      return { op: "tick", interval: step, now };
    }
    if (typeof step !== "string" || !step.length || step.startsWith('{"cap":')) throw Error("builtin-preview-step");
    return { op: "input", participant: 1, text: step };
  });
  const seed = local.has(id) ? "18446744073709551615" : id === "kuromasu" ? "1" : "0";
  return { seed, actions, ...(now ? { clock: "recorded" } : {}) };
}

export async function captureCatalogDemo(entry, release, host) {
  checkDemoSlot(entry, release);
  const { record, signature, bytes } = release;
  return captureDemo({ record, signature, bytes }, host, catalogDemo(entry.id));
}
