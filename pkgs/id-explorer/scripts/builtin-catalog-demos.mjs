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
  ["axiom-blocks", ["right", "right", "down"]],
  ["bastion-turn", ["hint", "end"]],
  ["bloodline-ascent", ["n"]],
  ["boids-flock", ["sep+", "cohere+", "step 5"]],
  ["brass-lantern-if", ["take lantern", "examine stair"]],
  ["bubble-keep", ["d", 240, "space", 240, 240]],
  ["bulls-and-cows", ["1234", "5678"]],
  ["cage-sudoku", ["hint", "hint", "check"]],
  ["canasta", ["draw", "discard 4C"]],
  ["canopy-courier", ["d", 410, "d", 410]],
  ["chain-blobs", ["rot", "drop", "drop"]],
  ["chomper-maze", ["d", "d", "s"]],
  ["copper-current", ["switch", "step", "step"]],
  ["core-arena", ["step 5", "step 10"]],
  ["cryptogram", ["hint", "hint"]],
  ["cube-drills", ["1", "2", "1"]],
  ["daily-lexicon", ["crane", "swift"]],
  ["deck-delver", ["play 1", "end"]],
  ["diplomacy-at-dawn", ["orders", "resolve"]],
  ["dragon-inn-door", ["inn", "forest"]],
  ["echo-bats", ["d", 440, "x", 440]],
  ["echo-spire", ["right", "right"]],
  ["eight-queens", ["x", "d", "s", "s", "x"]],
  ["eights", ["play 4S", "cpu"]],
  ["ember-engine-idle", ["gather", "stoke", "advance 4"]],
  ["ember-quest", ["d", 300, "slash", 300]],
  ["falling-sand-lab", ["pick water", "rect 28 8 31 8", 100, 100]],
  ["fillomino", ["hint"]],
  ["galley-rush", ["solo", "soup", "stew", "tart"]],
  ["gauntlet-crawl", ["d", 200, "f", 200, "d", 200]],
  ["ghost-armada", ["step", "step", "step", "engage"]],
  ["girder-climb", ["d", 260, "space", 260, 260, 260]],
  ["gravity-slalom", ["aim 2", "power 6", "launch", 50, 50, 50, 50]],
  ["guildhall-frontier", ["register hero warrior", "talk herald", "travel market-exchange"]],
  ["harbor-hex", ["1 q"]],
  ["hashi-bridges", ["hint", "hint", "hint"]],
  ["heirloom-bazaar", ["deed r1 felled-hydra", "deed r1 crossed-abyss", "provenance r1"]],
  ["hex-minesweeper", ["reveal 4 4", "hint"]],
  ["hitori", ["shade 1 1", "circle 1 2", "hint"]],
  ["hnefatafl", ["f10 e10", "hint"]],
  ["horde-survival", ["d", 250, 250, "w", 250, 250]],
  ["horde-vanguard", ["d", "d", "dash d", "step 10"]],
  ["joust-flap", ["f", 150, "d", 150, "f", 150]],
  ["kenken", ["note b3 125", "hint", "hint"]],
  ["killer-sudoku", ["hint", "hint"]],
  ["knight-tour", ["12", "24", "05", "17", "36", "57", "65"]],
  ["kuromasu", ["b3"]],
  ["letter-lattice", ["c2", "d3", "d2", "enter", "eel"]],
  ["lexicon-ledger", ["guess 0 water", "guess 1 seed", "guess 2 grow", "guess 3 sun", "wave"]],
  ["lights-out", ["press 2 3", "press 3 3", "hint"]],
  ["loom-loop", ["tap:0", "tap:1", "flip", "tap:2"]],
  ["mahjong-solitaire", ["match 21 13", "match 87 105", "match 1 99", "match 75 67"]],
  ["mini-crossword", ["across 1 crab", "across 5 white", "check"]],
  ["mirror-lasers", ["hint", "rotate:2"]],
  ["missile-command", ["w", 200, "f", 200, 200, "a", 200]],
  ["nonogram-picross", ["hint", "hint"]],
  ["nurikabe", ["hint", "hint", "hint"]],
  ["orb-merge", ["left", "drop", "drop", "right", "drop"]],
  ["pair-paths", ["draw a 1,1 2,1 3,1 4,1 5,1 5,2", "draw b 4,2 4,3 4,4 3,4 2,4 2,3 3,3 3,2", "draw c 2,2 1,2 1,3 1,4 1,5 2,5 3,5 4,5", "draw d 5,5 5,4 5,3"]],
  ["peg-solitaire", ["jump 4,2 4,4", "jump 2,3 4,3", "jump 3,5 3,3", "jump 1,5 3,5"]],
  ["pinball-table", ["launch 9", 50, 50, "left", 50, "right", 50]],
  ["prism-match", ["swap 3 0 3 1", "swap 2 4 2 5"]],
  ["quiet-march", ["cpu", "3 4 3", "3 4 3", "3 4 0", "3 4 2"]],
  ["rhythm-lanes", ["step 31", 50, "d", "step 23", 50, "d", "step 7", 50, "d"]],
  ["riichi-mahjong", ["draw", "discard 1"]],
  ["sand-factory", ["line sand 6 2 16 2", "step 5"]],
  ["shogi", ["7g7f", "3c3d", "8h2b+"]],
  ["sky-courier", ["buy 0", "buy 0", "fly 1", "sell 0"]],
  ["skyscrapers-puzzle", ["a1 5", "note c2 125", "select b2"]],
  ["slitherlink", ["line h 2 3", "cross v 1 1"]],
  ["sokoban", ["l", "l", "l"]],
  ["star-sector-bbs", ["warp 2", "buy ore 5", "warp 3", "sell ore 5"]],
  ["star-swarm", ["left", "fire", 120, 120]],
  ["stix-slice", ["l 2", "r 5", "d", "d"]],
  ["street-brawler", ["d", "j", "j", "k"]],
  ["stunt-bike-trials", ["gas", "step 30"]],
  ["sudoku", ["hint", "hint"]],
  ["sundial-sprint", ["d", 420, 420, 420]],
  ["tangram", ["L1 w 3", "L1 turn", "P flip"]],
  ["tetromino-well", ["left", "drop", "drop"]],
  ["traffic-flow-sim", ["plan 0 3 13 0", 100, 100]],
  ["traffic-jam", ["Bl1", "Cu2", "Xr4"]],
  ["tunnel-digger", ["s", 400, "a", 400, "pump"]],
  ["twinstick-arena", ["move ne", "fire sw", 50, 50, 50]],
  ["vaultbreak", ["d", "move e", "s", "pulse"]],
  ["vector-tank", ["a", "w", "x", 200, 200]],
  ["wireworld-lab", ["load clock", "step 10"]],
  ["word-search", ["select 0 5", "hint"]],
]);

// The reserved local preset skips network subscriptions in these apps.
const local = new Set([
  "guildhall-frontier", "photo-feed", "irc", "lounge", "workspace-pages", "vault", "forums", "microblog",
]);
const games = new Set(gameDemoIds);
function kind(id) {
  if (typeof id !== "string") throw Error("builtin-preview");
  const candidates = [games.has(id) && "portable", !games.has(id) && Object.hasOwn(tools, id) && "form",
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
