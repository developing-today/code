import { hasArcadeControls } from "../super/arcade-games.mjs";
import { Catalog } from "./catalog.mjs";
import { tools } from "./everyday.mjs";
import { bundled } from "./bundled.mjs";
import packagedApps from "./packaged.json" with { type: "json" };
import { MAX_PACKAGE, collectRetired, getPackage, putPackage, reserve, scheduleSweep } from "./r2.mjs";
import { POOL_EXCLUDED_IDS, isPoolExcluded } from "./pool-id.mjs";

export const GENRE_CATALOG = Object.freeze([
  "action", "action-roguelike", "adventure", "arcade", "automation",
  "bbs-door", "beat-em-up", "board", "bot-wars", "bullet-heaven",
  "calculator", "card", "collaboration", "cybersecurity", "deckbuilder",
  "dev-tool", "dice", "dungeon-crawler", "economy", "everyday-tool",
  "falling-sand", "fighting", "indie", "logic", "maze",
  "mmorpg", "music", "platform", "precision-platformer", "productivity",
  "programming", "push-your-luck", "puzzle", "replay-overlay", "roguelike",
  "rpg", "sandbox", "simulation", "social", "strategy",
  "survivors-like", "tabletop", "tactics", "utility",
]);
const GENRE_CATALOG_SET = new Set(GENRE_CATALOG);
const GENRE_SLUG_PATTERN = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const RESERVED_PROTO_IDS = new Set(["__proto__", "constructor", "prototype", "toString", "valueOf", "hasOwnProperty"]);

export function isValidGenreSlug(value) {
  return typeof value === "string" && value.length >= 1 && value.length <= 32 &&
    GENRE_SLUG_PATTERN.test(value) && !RESERVED_PROTO_IDS.has(value);
}

export function genreFallbackIcon(primaryGenre) {
  const slug = typeof primaryGenre === "string" ? primaryGenre.trim() : "";
  if (isValidGenreSlug(slug) && GENRE_CATALOG_SET.has(slug)) {
    return `/try/store/cabinet-icons/genres/${slug}.svg`;
  }
  return "/try/store/cabinet-icons/genres/default.svg";
}

export function normalizeRegistrationGenres(primaryGenre, genres) {
  const primary = typeof primaryGenre === "string" ? primaryGenre.trim() : "";
  check(isValidGenreSlug(primary), "Choose a primary genre");
  let extras = [];
  if (genres !== undefined && genres !== null) {
    check(Array.isArray(genres) && genres.length <= 8, "Invalid genres");
    const seen = new Set([primary]);
    for (const raw of genres) {
      check(typeof raw === "string", "Invalid genres");
      const slug = raw.trim();
      check(isValidGenreSlug(slug), "Invalid genres");
      if (!seen.has(slug)) {
        seen.add(slug);
        extras.push(slug);
      }
    }
  }
  const normalized = [primary, ...extras];
  check(normalized.length <= 8, "Use up to 8 genres");
  return { primaryGenre: primary, genres: normalized };
}

const FALLBACK_GENRES_BY_ID = new Map([
  ["flight", ["simulation", "sandbox"]],
  ["crew-calls", ["social", "productivity"]],
  ["signal-loom", ["puzzle", "logic"]],
  ["table-workshop", ["productivity", "utility"]],
  ["peers", ["utility", "dev-tool"]],
  ["graph", ["productivity", "utility"]],
  ["web-wasm", ["platform", "dev-tool"]],
  ["aurora-reach", ["action", "adventure"]],
  ["chord-scale-finder", ["music", "utility"]],
  ["color-contrast-palette", ["dev-tool", "utility"]],
  ["data-schema-format", ["dev-tool", "programming"]],
  ["date-business-days", ["calculator", "everyday-tool"]],
  ["drive-time", ["calculator", "everyday-tool"]],
  ["env-config-audit", ["dev-tool", "cybersecurity"]],
  ["http-request-craft", ["dev-tool", "programming"]],
  ["koi-koi", ["card", "tabletop"]],
  ["layout", ["utility", "productivity"]],
  ["lending", ["social", "productivity"]],
  ["log-trace-slicer", ["dev-tool", "utility"]],
  ["lora-link-budget", ["calculator", "utility"]],
  ["mexican-train", ["board", "tabletop"]],
  ["moving-load-estimator", ["calculator", "everyday-tool"]],
  ["notes-wall", ["productivity", "collaboration"]],
  ["notion", ["productivity", "collaboration"]],
  ["password-entropy", ["cybersecurity", "utility"]],
  ["paycheck-estimator", ["calculator", "everyday-tool"]],
  ["recipe-scaler", ["calculator", "everyday-tool"]],
  ["recommendations", ["social", "utility"]],
  ["screen-dpi-aspect", ["calculator", "utility"]],
  ["sticky-didit", ["productivity", "utility"]],
  ["stitch-row-counter", ["everyday-tool", "utility"]],
  ["yarn-yardage-scaler", ["calculator", "everyday-tool"]],
]);

function categoryFallbackGenre(item) {
  if (item.kind === "platform") return "platform";
  if (item.category === "game") return "arcade";
  if (item.category === "simulation") return "simulation";
  if (item.category === "social") return "social";
  return "utility";
}

function ensureSeedGenres(item) {
  const rawGenres = Array.isArray(item.genres) ? item.genres.filter(isValidGenreSlug) : [];
  const rawPrimary = isValidGenreSlug(item.primaryGenre) ? item.primaryGenre : "";
  const idFallback = FALLBACK_GENRES_BY_ID.get(item.id);
  const primaryGenre = rawPrimary || rawGenres[0] || idFallback?.[0] || categoryFallbackGenre(item);
  const sourceList = rawGenres.length ? rawGenres : (idFallback ?? [primaryGenre]);
  const genres = [primaryGenre, ...new Set(sourceList.filter(g => g !== primaryGenre))].slice(0, 8);
  const cabinetIcon = (typeof item.cabinetIcon === "string" && isSafeWebPath(item.cabinetIcon))
    ? item.cabinetIcon
    : genreFallbackIcon(primaryGenre);
  // The browser renderer may provide a touch board even for a text guest.
  const controls=hasArcadeControls(item) || ["super","garden","signal-loom","flight"].includes(item.id);
  return { ...item, primaryGenre, genres, cabinetIcon, ...(controls ? {gameControls:true} : {}) };
}

const PACKAGED_SEED_META = new Map(packagedApps.map(app => [app.id, app]));
const SEED_META_FIELDS = [
  "category", "primaryGenre", "genres", "tags", "playStyle", "era", "players",
  "mechanics", "hasReplayOverlay", "hasProgression",
  "graphIntegrated", "qualityTier", "qualityScore",
  "cabinetIcon", "screenshot",
];

const courses = [
  ["summit-circuit","Summit Circuit","Race five drivers on mountain roads. Steer past traffic, collect energy and boost through the straights."],
  ["powder-gates","Powder Gates","Ski a timed downhill slalom. Carve between flags and tuck for speed across three courses."],
  ["windward","Windward","Sailboat racing through a buoy course. Trim your sail in shifting winds and beat your best time."],
  ["skyline-roll","Skyline Roll","Roll a ball along a twisting sky road, jump gaps and land cleanly on three elevated tracks."],
];
// Runtime Store catalog seeds (zero duplicates, zero hidden by default):
//   packaged.json (376: 375 pkgs/id/apps/*/app.toml + notes-wall)
//     -> 14 everyday tools are added directly below; the other 362 enter via bundled.mjs
//   + 13 web-native app seeds (10 direct below + garden, driftline, super in bundled.mjs)
//   + 16 platform seeds (web-wasm below + 15 from platforms/listings.mjs in bundled.mjs)
//   = 405 visible listings on /try/store/api (389 kind:"app" + 16 kind:"platform").
// Store UI (#all-apps) displays entries().length (all visible listings, not packaged.json alone).
// discoverCatalog() also appends POOL_FIXTURES (super-backroom-pool) when includeFixtures=true (the default: 406; 405 with includeFixtures=false).
const seeds = [
  ["flight", "Flight Simulator", "Steer live flocks of birds. Drag their starting points, route or orbit centers, and save your flight. Open Flight Recorder for playback.", "/try/flight/", "Simulation enthusiasts", ["Canvas"], "/try/flight.download"],
  ...courses.map(([id,title,description])=>[id,title,description,"/try/live/races/?game="+id,"Arcade racers",["Canvas"],null]),
  ...tools.map(t=>[t.id,t.title,t.description,"/try/#"+t.id,t.audience,["WebAssembly"],"/try/everyday.download"]),
  ["crew-calls", "Crew Calls", "Pick game night times across time zones, invite friends, collect their replies and export a calendar event.", "/try/crew/", "Teams and friends", [], null],
  ["signal-loom", "Signal Loom", "Turn the relay tiles to light a star grid. Challenge friends on the same puzzle or play the daily board.", "/try/signal/", "Puzzle lovers", [], null],
  ["table-workshop", "Table Workshop", "Open a CSV or TSV, find rows, choose columns and remove duplicates. Export a clean CSV or JSON on this device.", "/try/tables/", "People working with spreadsheets", [], "/try/tables.download"],
  ["peers", "Compare Copies", "Compare two ID exports, send just the missing changes or save a combined copy.", "/try/peers/", "ID workspace owners", [], null],
  ["graph", "Connections", "Link files, annotate relationships and share a graph pack with or without source data.", "/try/graph/", "People organizing research and notes", [], null],
  ["web-wasm", "Roc Web Platform", "Download the JavaScript host for WebWasmApp modules. See it in action with the Everyday apps.", "/try/", "Roc developers", ["WebAssembly"], "/try/runtime.mjs"],
].map(([id,title,description,launch,audience,required,asset], i) => {
  const pkgMeta = PACKAGED_SEED_META.get(id);
  const meta = courses.some(([key])=>key===id) ? {
    category:"game",primaryGenre:"arcade",genres:["arcade","simulation"],playStyle:"real-time",
    tags:["racing","touch","keyboard",id==="windward"?"sailing":id==="powder-gates"?"skiing":"speed"],
    players:"1",mechanics:["steering","time-trial"],hasProgression:true,
  } : {};
  if (pkgMeta) {
    for (const field of SEED_META_FIELDS) {
      if (pkgMeta[field] !== undefined) meta[field] = pkgMeta[field];
    }
  }
  const hardcodedGenres = FALLBACK_GENRES_BY_ID.get(id);
  const entry = {
    ...meta,
    ...(hardcodedGenres && !meta.genres?.length ? { primaryGenre: hardcodedGenres[0], genres: [...hardcodedGenres] } : {}),
    cabinetIcon: meta.cabinetIcon ?? `/try/store/cabinet-icons/${id}.svg`,
    id, namespace:"id", name:id, title, description, launch, audience, required,
    kind: id === "web-wasm" ? "platform" : "app", platforms:["Web"],
    optional: asset === "/try/everyday.download" ? ["Local storage"] : [],
    degraded: asset === "/try/everyday.download" ? "Without storage, use JSON files to save your work." : "",
    topology:"local", shards:1, capacity:1, version:"Bundled", featured:i === 0,
    image:"", video:"", pages:[], asset, filename: {
      "/try/flight.download":"ID-Flight.html", "/try/tables.download":"ID-Tables.html", "/try/everyday.download":"ID-Everyday.html", "/try/runtime.mjs":"runtime.mjs",
    }[asset] ?? null
  };
  return entry;
}).concat(bundled).map(ensureSeedGenres);

function check(ok, message, status = 400) {
  if (!ok) throw Object.assign(new Error(message), {status});
}
const digest = async bytes => Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
  b => b.toString(16).padStart(2,"0")).join("");

export async function storeActor(subject, email, owner, members = "") {
  if (!subject || !email) return null;
  const key = email.toLowerCase();
  const admin = key === owner;
  if (!admin && !members.toLowerCase().split(",").map(x=>x.trim()).includes(key)) return null;
  return {id:"u-" + await digest(new TextEncoder().encode("id-explorer/store/v1\n" + subject)), admin};
}

function text(value, size, label, required = false) {
  const s = value ?? "";
  check(typeof s === "string" && s.length <= size && (!required || s.trim()) &&
    !s.includes("\0") && !/[\ud800-\udfff]/u.test(s), "Invalid " + label);
  return s;
}
function url(value, label) {
  const raw = text(value,1024,label).trim();
  if (!raw) return "";
  let u;
  try { u = new URL(raw); } catch {}
  check(u?.protocol === "https:" && !u.username && !u.password && u.href.length <= 1024, "Use an HTTPS URL for " + label);
  return u.href;
}
export const HOST_TARGETS = ["web", "world", "stdio", "native", "android"];
export const EXCLUDED_LEADERBOARD_IDS = new Set(POOL_EXCLUDED_IDS);

const KNOWN_PLATFORMS = new Set([
  "roc-world", "roc-stdio", "roc-web-wasm", "roc-html",
  "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh",
]);
const APP_ID_PATTERN = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const PACKAGED_BY_ID = new Map(packagedApps.map(app => [app.id, app]));
const WEB_APP_IDS = new Set([...courses.map(([id])=>id), "super", "garden", "flight", "crew-calls", "signal-loom", "table-workshop", "peers", "graph"]);
const SERVICE_IDS = new Set(["atlas-notes", "meeting-planner"]);
const LINE_MODE_FALSE_IDS = new Set([
  "ant-colony-sim", "atlas-notes", "bricks", "defender-scroll", "light-trails",
  "meeting-planner", "pacifism", "paddle-ball", "rhythm-lanes", "space-invaders", "trio-drop",
  "twinstick-arena",
]);

// Exact CLI commands extracted from checked-in pkgs/id/apps/*/app.toml [interfaces.cli].
const CLI_COMMAND_MAP = new Map([
  ["atlas-notes", ["reader", "publish", "grant", "revoke", "search", "inspect", "open", "date", "save-date", "cancel-date", "export", "graph", "cite", "resolve", "card", "review", "confirm", "cancel", "cards", "reveal", "deck", "copy-answer", "forget", "remember", "miss", "day", "progress"]],
  ["codenames", ["as", "clue", "guess", "end", "reveal"]],
  ["meeting-planner", ["plan", "calendar", "draft", "portable", "review", "prune-expired", "serve"]],
]);

// Exact per-app result_kind extracted from checked-in Roc sources (app_result definitions).
const RESULT_KIND_BY_ID = new Map([
  ...([
    "abyss-ledger", "ant-colony-sim", "arc-sling", "archivists-conspiracy", "artillery-wind",
    "atc-sequencing", "axiom-blocks", "basalt-borough", "bastion-turn", "bellhop-peak",
    "berzerk-rooms", "binairo", "bloodline-ascent", "bomber-arena", "brass-lantern-if",
    "bridge-builder", "burrow", "burrow-bell", "cage-sudoku", "cave-copter", "cells",
    "centipede-trail", "chip8", "chomper-maze", "cistern-keep", "cloud-cobbler", "colony",
    "comet-rally", "core-arena", "crank-castle", "cryptogram", "cube-drills", "daily-lexicon",
    "deck-delver", "delta-works", "diplomacy-at-dawn", "domino-topple", "dragon-inn-door",
    "drift-salvage", "echo-spire", "eight-queens", "elevator-dispatch", "ember-engine-idle",
    "emberhold", "epidemic-grid", "faultline", "fillomino", "fish-tank-sim", "fleet-five",
    "gauntlet-crawl", "gilded-draw", "glimmer-otter", "hex-minesweeper", "hitori", "honey-run",
    "horde-survival", "horde-vanguard", "joust-flap", "killer-sudoku", "knight-tour",
    "lantern-logic", "lemming-rescue", "lexicon-ledger", "lights-out", "mahjong-solitaire",
    "marble-roll", "maze-race", "minesweeper", "mini-crossword", "mirror-market", "missile-command", "moon-wheel", "night-ferryman",
    "nonogram-picross", "orbit-arcade", "orbit-sweep", "pair-paths", "paper-comet",
    "particle-playground", "peg-solitaire", "pinwheel-pier", "pipe-puzzle", "prism-quay",
    "pyramid-sun", "quiet-march", "rain-diver", "reef-rush", "ribbon-rush", "riichi-mahjong", "river-crossing",
    "rune-caverns", "sand-factory", "shikaku", "shutter-nine", "sky-courier", "slitherlink",
    "sokoban", "stix-slice", "street-brawler", "sudoku", "summit-dice", "switchback",
    "tents-and-trees", "tidal-abbey", "tower-defense-grid", "traffic-jam", "twin-banco",
    "vaultbreak", "velvet-twenty-one", "volt-vault", "wildfire-spread", "window-tax",
    "word-search",
  ].map(id => [id, "completion"])),
  ...([
    "backgammon", "battleship", "brass-darts", "bulls-and-cows", "cairn", "checkers", "chess",
    "citadel-race", "compass-flip", "connect-four", "coral-casino", "crest-tricks", "cribbage",
    "crown-crossing", "dockyard-dash", "domino-docks", "eights", "euchre-table", "farkle",
    "galley-rush", "gin-rummy", "glass-orchard", "go", "guildhall-frontier", "harbor-auction",
    "hearts", "hex-tactics", "holdem", "ice-crown", "koi-koi", "lantern-boxes", "lantern-karts", "lantern-lanes",
    "liars-dice", "light-trails", "loomdeep", "mancala", "mexican-train", "morris-mill", "oh-hell",
    "orchard-eights", "paddle-ball", "pairs-parlor", "pebble-sow", "pig-picnic", "pinochle",
    "poker-dice", "quarry-four", "reversi", "rummy-500", "shogi", "skat", "slipstream-sleds",
    "spades", "summit-bluff", "territory", "tic-tac-toe", "tide-lines", "tide-merge",
    "twelve-bridges", "vault-dice",
  ].map(id => [id, "match"])),
  ...([
    "anagram-arena", "asteroids", "bricks", "canasta", "cart-runner", "chain-blobs", "craps", "defender-scroll",
    "fifteen-puzzle", "freecell", "futoshiki", "ghost-armada", "gravity-slalom", "hanabi",
    "heirloom-bazaar", "letter-lattice", "lunar-lander", "mastermind", "orb-merge", "orbit",
    "pacifism", "pinball-table", "prism-match", "rhythm-lanes", "rogue-fov-dungeon", "set-daily",
    "snake-arena", "sonar-hunt", "space-invaders", "spider-solitaire", "star-sector-bbs",
    "tempest-tunnel", "tetromino-well", "traffic-flow-sim", "trio-drop", "tunnel-digger",
    "twinstick-arena", "vector-tank", "yacht",
  ].map(id => [id, "score"])),
  ["akari-lightup", "puzzle"],
  ["copper-current", "puzzle"],
  ["hashi-bridges", "puzzle"],
  ["kakuro", "puzzle"],
  ["kenken", "puzzle"],
  ["kuromasu", "puzzle"],
  ["loom-loop", "puzzle"],
  ["masyu", "puzzle"],
  ["mirror-lasers", "puzzle"],
  ["nurikabe", "puzzle"],
  ["pentomino-tiling", "puzzle"],
  ["skyscrapers-puzzle", "puzzle"],
  ["tangram", "puzzle"],
  ["boids-flock", "sandbox"],
  ["falling-sand-lab", "sandbox"],
  ["wireworld-lab", "sandbox"],
  ["patience", "solo"],
  ["stunt-bike-trials", "time_trial"],
]);

// Exact seed support extracted from checked-in Roc sources (matches roc_kit_catalog._inspect_roc_support).
const HAS_SEED_IDS = new Set([
  "abyss-ledger", "akari-lightup", "anagram-arena", "ant-colony-sim", "arc-sling",
  "archivists-conspiracy", "artillery-wind", "asteroids", "atc-sequencing", "aurora-reach",
  "axiom-blocks", "backgammon", "basalt-borough", "bastion-turn", "berzerk-rooms", "binairo",
  "bloodline-ascent", "boids-flock", "bomber-arena", "brass-darts", "brass-lantern-if", "bricks",
  "bridge", "bridge-builder", "bulls-and-cows", "burrow", "burrow-bell", "cage-sudoku", "canasta", "cart-runner",
  "cave-copter", "cells", "centipede-trail", "chain-blobs", "checkers", "chess", "chip8",
  "chomper-maze", "cistern-keep", "citadel-race", "codenames", "colony", "comet-rally",
  "compass-flip", "connect-four", "coral-casino", "core-arena", "craps", "crest-tricks",
  "cribbage", "cryptogram", "cube-drills", "daily-lexicon", "deck-delver", "default-view",
  "defender-scroll", "delta-works", "dice-notation-lab", "diplomacy-at-dawn", "domino-docks", "domino-topple",
  "dragon-inn-door", "drift-salvage", "drive-time", "echo-spire", "eights", "elevator-dispatch",
  "ember-engine-idle", "emberhold", "epidemic-grid", "euchre-table", "ev-charging-planner", "falling-sand-lab",
  "farkle", "faultline", "fifteen-puzzle", "fillomino", "fish-tank-sim", "fleet-five",
  "freecell", "futoshiki", "galley-rush", "gauntlet-crawl", "gear-pulley-ratio", "ghost-armada", "gilded-draw",
  "gin-rummy", "glimmer-otter", "gravity-slalom", "guildhall-frontier", "hanabi",
  "harbor-auction", "hashi-bridges", "hearts", "heirloom-bazaar", "hex-minesweeper", "hex-tactics", "hitori",
  "hnefatafl", "holdem", "honey-run", "horde-survival", "horde-vanguard", "ice-crown",
  "joust-flap", "kakuro", "kenken", "killer-sudoku", "knight-tour", "koi-koi", "kuromasu",
  "lantern-lanes", "lantern-logic", "lemming-rescue", "letter-lattice", "lexicon-ledger",
  "liars-dice", "light-trails", "lights-out", "loom-loop", "loomdeep", "lunar-lander", "mahjong-solitaire",
  "marble-roll", "mastermind", "masyu", "maze-race", "mexican-train", "minesweeper",
  "mini-crossword", "mirror-lasers", "mirror-market", "missile-command", "moon-wheel", "night-ferryman", "nonogram-picross",
  "nurikabe", "oh-hell", "ohms-led-divider", "orb-merge", "orbit-arcade", "orbit-sweep", "orchard-eights",
  "pacifism", "paddle-ball", "pair-paths", "pairs-parlor", "paper-comet", "particle-playground",
  "password-entropy", "patience", "peg-solitaire", "pentomino-tiling", "pig-picnic",
  "pinball-table", "pinochle", "pinwheel-pier", "pipe-puzzle", "poker-dice", "pool-chemistry", "prism-match",
  "pyramid-sun", "qotd", "quarry-four", "quiet-march", "race-pace-splits", "rain-diver", "recipe-scaler", "reef-rush", "rhythm-lanes", "ribbon-rush",
  "riichi-mahjong", "river-crossing", "rogue-fov-dungeon", "rummy-500", "rune-caverns",
  "sand-factory", "set-daily", "shikaku", "shogi", "shutter-nine", "skat", "skyscrapers-puzzle",
  "slitherlink", "snake-arena", "sokoban", "sonar-hunt", "space-invaders", "spades",
  "spider-solitaire", "stix-slice", "street-brawler", "stunt-bike-trials", "sudoku",
  "summit-bluff", "summit-dice", "switchback", "tangram", "tempest-tunnel", "tents-and-trees",
  "territory", "tetromino-well", "tide-merge", "tower-defense-grid", "traffic-flow-sim",
  "traffic-jam", "trio-drop", "tunnel-digger", "twelve-bridges", "twin-banco", "twinstick-arena",
  "vault-dice", "vaultbreak", "vector-tank", "velvet-twenty-one", "volt-vault",
  "wildfire-spread", "window-tax", "wireworld-lab", "word-search", "yacht",
]);
const HAS_SETTINGS_IDS = new Set([
  "pacifism",
]);
const HAS_PAUSE_NEXT_TICK_IDS = new Set([
  "asteroids", "bloodline-ascent", "cart-runner", "defender-scroll", "echo-spire", "rogue-fov-dungeon", "sonar-hunt", "tempest-tunnel", "chain-blobs", "pacifism",
]);

// Exact purity declarations extracted from checked-in pkgs/id/**/app.toml [platforms].purity.
const IMPURE_IDS = new Set([
  "ant-colony-sim", "asteroids", "atc-sequencing", "bellhop-peak", "berzerk-rooms", "boids-flock", "bomber-arena", "bricks",
  "bridge-builder", "burrow-bell", "cal-personal", "cave-copter", "centipede-trail", "checkers",
  "chess", "comet-rally", "core-graph", "crank-castle", "defender-scroll", "dockyard-dash",
  "domino-topple", "drift-salvage", "falling-sand-lab", "file-explorer", "fish-tank-sim",
  "gauntlet-crawl", "gemini-viewer", "glass-orchard", "gopher-viewer", "gravity-slalom",
  "guildhall-frontier", "honey-run", "horde-survival", "html-viewer", "instagram", "irc", "jira",
  "joust-flap", "lantern-karts", "lemming-rescue", "light-trails", "loomdeep", "lounge", "lunar-lander",
  "marble-roll", "maze-race", "missile-command", "night-ferryman", "notebook", "notion", "obsidian", "orbit-arcade",
  "orbit-sweep", "pacifism", "paddle-ball", "paper-comet", "particle-playground", "phpbb",
  "pinball-table", "pinwheel-pier", "pipe-puzzle", "rain-diver", "rhythm-lanes", "ribbon-rush",
  "river-crossing", "sheets", "snake-arena", "sonar-hunt", "space-invaders", "sprite-studio", "ssh-viewer",
  "sticky-didit", "stunt-bike-trials", "switchback", "telnet-viewer", "territory", "tide-lines", "timers",
  "tower-defense-grid", "traffic-flow-sim", "trio-drop", "tunnel-digger", "twinstick-arena",
  "twitter", "vector-tank", "volt-vault",
]);
const UNSET_PURITY_IDS = new Set(["atlas-notes", "meeting-planner"]);

export const WORLD_ONLY_APPS = [
  {
    id: "hnefatafl",
    namespace: "id",
    name: "hnefatafl",
    title: "Hnefatafl",
    description: "A deterministic Hnefatafl rules core for id-worlds.",
    version: "0.1.0",
    kind: "app",
    programKind: "roc-world",
    primaryGenre: "board",
    genres: ["board", "strategy", "tabletop"],
    cabinetIcon: "/try/store/cabinet-icons/hnefatafl.svg",
    worldOnly: true,
    platforms: ["World"],
    supportedPlatforms: ["roc-world"],
    surface: "screen",
    lineMode: true,
    purity: "pure",
    permissions: [],
    required: [],
    optional: [],
    degraded: "Open through a native or remote ID world host; no standalone browser Wasm bundle is shipped.",
    topology: "local",
    shards: 1,
    capacity: 2,
    launch: "",
    asset: null,
    filename: null,
    hasWebInterface: false,
    hasCliInterface: false,
    cliCommands: [],
    hasAppResult: false,
    resultKind: null,
    hasSeed: true,
    hasSettings: false,
    hasPauseNextTick: false,
    hasSnapshotRestore: true,
  },
  {
    id: "quiet-march",
    namespace: "id",
    name: "quiet-march",
    title: "Quiet March",
    description: "Pure simultaneous caravan plans with contested bridge bids.",
    version: "0.1.0",
    kind: "app",
    programKind: "roc-world",
    primaryGenre: "strategy",
    genres: ["strategy", "tactics"],
    cabinetIcon: "/try/store/cabinet-icons/quiet-march.svg",
    worldOnly: true,
    platforms: ["World"],
    supportedPlatforms: ["roc-world"],
    surface: "screen",
    lineMode: false,
    purity: "pure",
    permissions: [],
    required: [],
    optional: [],
    degraded: "Open through a native or remote ID world host; no standalone browser Wasm bundle is shipped.",
    topology: "local",
    shards: 1,
    capacity: 2,
    launch: "",
    asset: null,
    filename: null,
    hasWebInterface: false,
    hasCliInterface: false,
    cliCommands: [],
    hasAppResult: false,
    resultKind: null,
    hasSeed: false,
    hasSettings: false,
    hasPauseNextTick: false,
    hasSnapshotRestore: true,
  },
];

export const POOL_FIXTURES = [
  {
    id: "super-backroom-pool",
    namespace: "id",
    name: "super-backroom-pool",
    title: "Backroom Pool Table",
    description: "Shared physics table prop inside Super Backroom; scoreless multiplayer fixture without ranked leaderboards.",
    version: "1",
    kind: "fixture",
    programKind: "fixture",
    primaryGenre: "arcade",
    genres: ["arcade", "simulation"],
    cabinetIcon: "/try/store/cabinet-icons/super-backroom-pool.svg",
    worldOnly: false,
    platforms: ["Web"],
    supportedPlatforms: [],
    hasWebInterface: true,
    hasCliInterface: false,
    surface: "canvas",
    lineMode: false,
    purity: "pure",
    permissions: [],
    required: ["Canvas"],
    optional: ["Network"],
    degraded: "Shared room fixture inside Super Backroom; no ranked score.",
    topology: "global",
    shards: 1,
    capacity: 16,
    launch: "/try/super/",
    asset: null,
    filename: null,
    hasAppResult: false,
    resultKind: null,
    hasSeed: false,
    hasSettings: false,
    hasPauseNextTick: false,
    hasSnapshotRestore: false,
    excludedReason: "pool_has_no_score",
  },
];

const isPlainObject = (value) => Boolean(value) && typeof value === "object" && !Array.isArray(value) &&
  (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null);

function isConfinedRelativePath(raw) {
  if (typeof raw !== "string" || !raw || raw.trim() !== raw || raw.includes("\0")) return false;
  if (raw.startsWith("/") || raw.includes("\\")) return false;
  return raw.split("/").every(seg => seg.length > 0 && seg !== "." && seg !== "..");
}

function isSafeWebPath(raw) {
  if (typeof raw !== "string" || !raw.startsWith("/") || /[\s?#\0\\]/.test(raw)) return false;
  return raw.split("/").slice(1).every(seg => seg.length > 0 && seg !== "." && seg !== "..");
}

export function isLeaderboardExcluded(appId) {
  return isPoolExcluded(appId);
}

export function isWorldOnlyManifest(raw) {
  if (!isPlainObject(raw)) return false;
  const supported = raw.platforms?.supported;
  const wasmBundle = raw.platforms?.wasm_bundle;
  const web = raw.interfaces?.web;
  const cli = raw.interfaces?.cli;
  return raw.program?.kind === "roc-world" &&
    Array.isArray(supported) && supported.length === 1 && supported[0] === "roc-world" &&
    wasmBundle === undefined &&
    web === undefined &&
    cli === undefined;
}

function resolveKnownEntryDefaults(entry) {
  const id = entry.id ?? entry.name;
  const kind = entry.kind ?? "app";
  if (entry.fromManifest) {
    const programKind = entry.programKind ?? "roc-world";
    return {
      id,
      kind,
      programKind,
      supportedPlatforms: entry.supportedPlatforms ?? [],
      hasWebInterface: entry.hasWebInterface,
      hasCliInterface: entry.hasCliInterface,
      cliCommands: entry.cliCommands ?? [],
      lineMode: entry.lineMode,
      surface: entry.surface ?? (programKind === "local-service" ? "html" : "text"),
      purity: entry.purity ?? null,
      permissions: entry.permissions ?? [],
    };
  }
  const pkg = typeof id === "string" ? PACKAGED_BY_ID.get(id) : undefined;
  if (pkg) {
    const pkgSupported = pkg.platforms.filter(p => p !== "Web");
    const hasCli = CLI_COMMAND_MAP.has(id);
    const programKind = entry.programKind ?? (
      pkg.service ? "local-service" : (pkgSupported.includes("roc-world") ? "roc-world" : "roc-web-wasm")
    );
    const purity = entry.purity !== undefined
      ? entry.purity
      : UNSET_PURITY_IDS.has(id)
        ? null
        : IMPURE_IDS.has(id)
          ? "impure"
          : "pure";
    return {
      id,
      kind,
      programKind,
      supportedPlatforms: entry.supportedPlatforms ?? pkgSupported,
      hasWebInterface: entry.hasWebInterface ?? true,
      hasCliInterface: entry.hasCliInterface ?? hasCli,
      cliCommands: entry.cliCommands ?? CLI_COMMAND_MAP.get(id) ?? [],
      lineMode: entry.lineMode ?? !LINE_MODE_FALSE_IDS.has(id),
      surface: entry.surface ?? pkg.surface ?? (pkg.service ? "html" : "text"),
      purity,
      permissions: entry.permissions ?? pkg.permissions ?? [],
    };
  }
  if (id === "driftline" && kind === "app") {
    return {
      id,
      kind,
      programKind: entry.programKind ?? "roc-world",
      supportedPlatforms: entry.supportedPlatforms ?? ["roc-world", "roc-web-wasm", "roc-stdio"],
      hasWebInterface: entry.hasWebInterface ?? true,
      hasCliInterface: entry.hasCliInterface ?? false,
      cliCommands: entry.cliCommands ?? [],
      lineMode: entry.lineMode ?? true,
      surface: entry.surface ?? "screen",
      purity: entry.purity ?? "impure",
      permissions: entry.permissions ?? ["time.tick", "players"],
    };
  }
  if (kind === "platform") {
    return {
      id,
      kind,
      programKind: entry.programKind ?? "platform",
      supportedPlatforms: entry.supportedPlatforms ?? [],
      hasWebInterface: entry.hasWebInterface ?? true,
      hasCliInterface: entry.hasCliInterface ?? false,
      cliCommands: entry.cliCommands ?? [],
      lineMode: entry.lineMode ?? false,
      surface: entry.surface ?? "library",
      purity: entry.purity ?? null,
      permissions: entry.permissions ?? [],
    };
  }
  if (kind === "fixture" || entry.programKind === "fixture") {
    return {
      id,
      kind,
      programKind: "fixture",
      supportedPlatforms: entry.supportedPlatforms ?? [],
      hasWebInterface: entry.hasWebInterface ?? true,
      hasCliInterface: entry.hasCliInterface ?? false,
      cliCommands: entry.cliCommands ?? [],
      lineMode: entry.lineMode ?? false,
      surface: entry.surface ?? "canvas",
      purity: entry.purity ?? null,
      permissions: entry.permissions ?? [],
    };
  }
  if (typeof id === "string" && WEB_APP_IDS.has(id)) {
    const hasCanvas = Array.isArray(entry.required) && entry.required.includes("Canvas");
    return {
      id,
      kind,
      programKind: entry.programKind ?? "web-app",
      supportedPlatforms: entry.supportedPlatforms ?? [],
      hasWebInterface: entry.hasWebInterface ?? true,
      hasCliInterface: entry.hasCliInterface ?? false,
      cliCommands: entry.cliCommands ?? [],
      lineMode: entry.lineMode ?? false,
      surface: entry.surface ?? (hasCanvas ? "canvas" : "html"),
      purity: entry.purity ?? null,
      permissions: entry.permissions ?? [],
    };
  }
  const programKind = entry.programKind ?? (SERVICE_IDS.has(id) ? "local-service" : "web-app");
  return {
    id,
    kind,
    programKind,
    supportedPlatforms: entry.supportedPlatforms ?? [],
    hasWebInterface: entry.hasWebInterface ?? (Boolean(entry.launch) || (Array.isArray(entry.platforms) && entry.platforms.includes("Web"))),
    hasCliInterface: entry.hasCliInterface ?? false,
    cliCommands: entry.cliCommands ?? [],
    lineMode: entry.lineMode ?? false,
    surface: entry.surface ?? entry.defaultSurface ?? (programKind === "local-service" ? "html" : "html"),
    purity: entry.purity ?? null,
    permissions: entry.permissions ?? [],
  };
}

export function hostCompatibility(entry) {
  const resolved = resolveKnownEntryDefaults(entry);
  const { id, kind, programKind, supportedPlatforms, cliCommands } = resolved;
  const supportedSet = new Set(supportedPlatforms);
  const isLocalService = programKind === "local-service" || Boolean(entry.service);
  const isFixture = kind === "fixture" || programKind === "fixture";
  const isWebApp = programKind === "web-app" || programKind === "js";
  const isWorldOnly = Boolean(entry.worldOnly) || (
    programKind === "roc-world" && supportedSet.size === 1 && supportedSet.has("roc-world") &&
    (entry.wasmBundle === undefined || entry.wasmBundle === null) &&
    !resolved.hasWebInterface && !resolved.hasCliInterface
  );
  const hasWeb = resolved.hasWebInterface ?? (
    isWorldOnly ? false :
    (supportedSet.has("roc-web-wasm") || Boolean(entry.launch) || isLocalService || isWebApp)
  );
  const hasWebWasm = supportedSet.has("roc-web-wasm") || programKind === "roc-web-wasm";
  const hasWorld = !isLocalService && !isFixture && !isWebApp && kind !== "platform" &&
    (isWorldOnly || supportedSet.has("roc-world") || programKind === "roc-world");
  const hasStdio = entry.hasStdio ?? (
    Boolean(resolved.hasCliInterface) || cliCommands.length > 0 ||
    supportedSet.has("roc-stdio") || programKind === "roc-stdio"
  );
  const webRefused = ["pinch", "multi_touch"];
  if (entry.webContextMenu !== "app") webRefused.push("secondary_press");

  const web = {
    host: "web",
    declared: Boolean(hasWeb),
    supported: Boolean(hasWeb),
    status: hasWeb ? "supported" : "unsupported",
    declarationSource: hasWebWasm ? "platforms.supported:roc-web-wasm" : hasWeb ? "interfaces.web" : "omits:roc-web-wasm",
    route: entry.route || (hasWeb && entry.launch ? entry.launch : null),
    offlineHtml: Boolean(entry.asset),
    inputCapabilities: { declared: entry.inputCapabilities?.web ?? [], refused: webRefused },
    evidenceBasis: "manifest-declaration",
  };
  const world = {
    host: "world",
    declared: Boolean(hasWorld),
    supported: Boolean(hasWorld),
    status: hasWorld ? "supported" : "unsupported",
    declarationSource: hasWorld ? "platforms.supported:roc-world" : `program.kind:${programKind}`,
    permissions: resolved.permissions,
    purity: resolved.purity ?? null,
    inputCapabilities: { declared: entry.inputCapabilities?.native ?? [], refused: ["pinch", "multi_touch"] },
    evidenceBasis: "manifest-declaration",
  };
  const stdio = {
    host: "stdio",
    declared: Boolean(hasStdio),
    supported: Boolean(hasStdio),
    status: hasStdio ? "supported" : "unsupported",
    declarationSource: hasStdio
      ? (supportedSet.has("roc-stdio") ? "platforms.supported:roc-stdio" : "interfaces.cli")
      : "omits:roc-stdio",
    lineMode: Boolean(resolved.lineMode),
    cliCommands,
    inputCapabilities: { declared: entry.inputCapabilities?.tui ?? [], refused: ["long_press", "pinch", "multi_touch"] },
    evidenceBasis: "manifest-declaration",
  };
  const native = {
    host: "native",
    declared: Boolean(hasWorld),
    supported: Boolean(hasWorld),
    status: hasWorld ? "supported" : "unsupported",
    declarationSource: hasWorld ? "shell:id-native-shell(/id-world/1)" : "requires:roc-world",
    transport: hasWorld ? "/id-world/1" : null,
    inputCapabilities: { declared: entry.inputCapabilities?.native ?? [], refused: ["pinch", "multi_touch"] },
    evidenceBasis: "manifest-declaration",
  };
  const offlineApk = Boolean(hasWebWasm && hasWeb);
  const remoteWorld = Boolean(hasWorld);
  const androidStatus = (offlineApk && (remoteWorld || programKind === "roc-web-wasm"))
    ? "supported" : remoteWorld ? "degraded" : "unsupported";
  const android = {
    host: "android",
    declared: offlineApk || remoteWorld,
    supported: androidStatus !== "unsupported",
    status: androidStatus,
    declarationSource: androidStatus === "supported"
      ? ("apk:offline-wasm" + (remoteWorld ? "+remote:/id-world/1" : ""))
      : androidStatus === "degraded"
        ? "shell:id-android-remote(/id-world/1);no-offline-apk"
        : "requires:roc-web-wasm|roc-world",
    offlineApk,
    remoteWorld,
    inputCapabilities: {
      declared: entry.inputCapabilities?.android ?? [],
      refused: ["hover_enter", "hover_leave", "hover_move", "secondary_press", "pinch", "multi_touch"],
    },
    evidenceBasis: "manifest-declaration",
  };
  return { web, world, stdio, native, android };
}

export function discoverApp(entry) {
  const resolved = resolveKnownEntryDefaults(entry);
  const { id, kind, programKind } = resolved;
  const excluded = isLeaderboardExcluded(entry.id) || isPoolExcluded(entry.name, { failClosedPercent: false });
  const isFixture = kind === "fixture" || programKind === "fixture";
  const isPlatform = kind === "platform" || programKind === "platform";
  const isLocalService = programKind === "local-service" || Boolean(entry.service) || SERVICE_IDS.has(id);
  const isWebApp = programKind === "web-app" || programKind === "js";
  const hasKnownRocMeta = typeof id === "string" && (PACKAGED_BY_ID.has(id) || id === "eights" || id === "harbor-hex");
  const isDriftline = id === "driftline" && !entry.fromManifest;

  const hasAppResult = entry.hasAppResult ?? (
    excluded || isFixture || isPlatform || isLocalService || isWebApp
      ? false
      : isDriftline ? true
      : RESULT_KIND_BY_ID.has(id)
  );
  const resultKind = entry.resultKind !== undefined
    ? (excluded || !hasAppResult ? null : entry.resultKind)
    : (excluded || !hasAppResult ? null : isDriftline ? "score" : (RESULT_KIND_BY_ID.get(id) ?? null));
  const hasSeed = entry.hasSeed ?? (
    excluded || isFixture || isPlatform || isLocalService || isWebApp
      ? false
      : isDriftline ? true
      : HAS_SEED_IDS.has(id)
  );
  const hasSettings = entry.hasSettings ?? (
    excluded || isFixture || isPlatform || isLocalService || isWebApp
      ? false
      : isDriftline ? true
      : HAS_SETTINGS_IDS.has(id)
  );
  const hasPauseNextTick = entry.hasPauseNextTick ?? (
    excluded || isFixture || isPlatform || isLocalService || isWebApp
      ? false
      : isDriftline ? true
      : HAS_PAUSE_NEXT_TICK_IDS.has(id)
  );
  const hasSnapshotRestore = entry.hasSnapshotRestore ?? (
    excluded || isFixture || isPlatform || isLocalService || isWebApp
      ? false
      : (isDriftline || hasKnownRocMeta || programKind.startsWith("roc-"))
  );

  const hosts = hostCompatibility({ ...entry, ...resolved });
  const excludedReason = excluded ? "pool_has_no_score" :
    isFixture ? (entry.excludedReason ?? "fixture") :
    isPlatform ? "platform" :
    isLocalService ? "local_service" :
    !hasAppResult ? "no_app_result" : null;
  const leaderboardEligible = !excluded && !isFixture && !isPlatform && !isLocalService && !isWebApp && hasAppResult;
  const pkgMeta = typeof id === "string" ? PACKAGED_BY_ID.get(id) : undefined;
  const idFallback = typeof id === "string" ? FALLBACK_GENRES_BY_ID.get(id) : undefined;
  const rawEntryGenres = Array.isArray(entry.genres) ? entry.genres.filter(isValidGenreSlug) : [];
  const rawPkgGenres = Array.isArray(pkgMeta?.genres) ? pkgMeta.genres.filter(isValidGenreSlug) : [];
  const rawPrimary = isValidGenreSlug(entry.primaryGenre)
    ? entry.primaryGenre
    : isValidGenreSlug(pkgMeta?.primaryGenre)
      ? pkgMeta.primaryGenre
      : "";
  const primaryGenre = rawPrimary
    || rawEntryGenres[0]
    || rawPkgGenres[0]
    || idFallback?.[0]
    || categoryFallbackGenre({ kind, category: entry.category ?? pkgMeta?.category });
  const sourceGenres = rawEntryGenres.length ? rawEntryGenres : rawPkgGenres.length ? rawPkgGenres : (idFallback ?? [primaryGenre]);
  const genres = [primaryGenre, ...new Set(sourceGenres.filter(g => g !== primaryGenre))].slice(0, 8);
  const fallbackIcon = genreFallbackIcon(primaryGenre);
  const cabinetIcon = (typeof entry.cabinetIcon === "string" && isSafeWebPath(entry.cabinetIcon))
    ? entry.cabinetIcon
    : (typeof pkgMeta?.cabinetIcon === "string" && isSafeWebPath(pkgMeta.cabinetIcon))
      ? pkgMeta.cabinetIcon
      : fallbackIcon;

  return {
    id,
    namespace: entry.namespace ?? "id",
    name: entry.name ?? id,
    title: entry.title ?? id,
    description: entry.description ?? "",
    version: entry.version ?? "0.1.0",
    kind,
    programKind,
    primaryGenre,
    genres,
    cabinetIcon,
    genreFallbackIcon: fallbackIcon,
    worldOnly: Boolean(entry.worldOnly) || (!hosts.web.supported && hosts.world.supported && !hosts.stdio.supported),
    launch: entry.launch ?? "",
    asset: entry.asset ?? null,
    filename: entry.filename ?? null,
    surface: resolved.surface,
    purity: resolved.purity ?? null,
    permissions: resolved.permissions,
    capabilities: {
      required: entry.required ?? [],
      optional: entry.optional ?? [],
      permissions: resolved.permissions,
    },
    runSchema: "id.run/v1",
    runSupport: {
      hasAppResult,
      resultKind,
      hasSeed,
      hasSettings,
      hasPauseNextTick,
      hasSnapshotRestore,
    },
    leaderboardSupport: {
      excluded,
      eligible: leaderboardEligible,
      reason: excludedReason,
      provenance: ["audited", "verified", "self_reported", "offline"],
    },
    evidenceBasis: "manifest-declaration",
    hosts,
  };
}

export function discoverManifest(rawManifest, hints = {}) {
  check(isPlainObject(rawManifest), "Invalid manifest");
  check(isPlainObject(rawManifest.app), "Invalid app");
  const app = rawManifest.app;
  const rawId = text(app.id, 128, "app.id", true);
  check(APP_ID_PATTERN.test(rawId) && !RESERVED_PROTO_IDS.has(rawId), "Invalid app.id");
  const id = rawId;
  const title = text(app.name, 100, "app.name", true).trim();
  const version = text(app.version ?? "0.1.0", 40, "app.version", true).trim();
  const description = text(app.description ?? title, 2000, "app.description", true);
  if (rawManifest.program !== undefined) check(isPlainObject(rawManifest.program), "Invalid program");
  const program = rawManifest.program ?? {};
  const programKind = text(program.kind ?? "", 64, "program.kind", true).trim();
  if (rawManifest.platforms !== undefined) check(isPlainObject(rawManifest.platforms), "Invalid platforms");
  const platforms = rawManifest.platforms ?? {};
  let supportedPlatforms = [];
  if (platforms.supported !== undefined) {
    check(Array.isArray(platforms.supported) && platforms.supported.length <= 32, "Invalid platforms.supported");
    for (const plat of platforms.supported) {
      check(typeof plat === "string" && KNOWN_PLATFORMS.has(plat), "Unknown platform in platforms.supported");
    }
    check(new Set(platforms.supported).size === platforms.supported.length, "Duplicate platforms in platforms.supported");
    supportedPlatforms = [...platforms.supported];
  }
  if (app.purity !== undefined) {
    check(app.purity === "pure" || app.purity === "impure", "Invalid app.purity");
  }
  let primaryGenre;
  if (app.primary_genre !== undefined) {
    check(typeof app.primary_genre === "string" && isValidGenreSlug(app.primary_genre), "Invalid app.primary_genre");
    primaryGenre = app.primary_genre;
  }
  let genres;
  if (app.genres !== undefined) {
    check(Array.isArray(app.genres) && app.genres.length >= 1 && app.genres.length <= 8, "Invalid app.genres");
    for (const g of app.genres) {
      check(typeof g === "string" && isValidGenreSlug(g), "Invalid app.genres entry");
    }
    check(new Set(app.genres).size === app.genres.length, "Duplicate genre in app.genres");
    genres = [...app.genres];
  }
  if (primaryGenre !== undefined && genres !== undefined) {
    genres = [primaryGenre, ...genres.filter(g => g !== primaryGenre)].slice(0, 8);
  } else if (primaryGenre !== undefined) {
    genres = [primaryGenre];
  } else if (genres !== undefined) {
    primaryGenre = genres[0];
  }
  let wasmBundle = null;
  if (platforms.wasm_bundle !== undefined) {
    check(isConfinedRelativePath(platforms.wasm_bundle), "Invalid platforms.wasm_bundle");
    wasmBundle = platforms.wasm_bundle;
  }
  if (platforms.default_surface !== undefined) {
    check(["screen", "semantic", "text"].includes(platforms.default_surface), "Invalid platforms.default_surface");
  }
  if (platforms.purity !== undefined) {
    check(platforms.purity === "pure" || platforms.purity === "impure", "Invalid platforms.purity");
  }
  if (platforms.line_mode !== undefined) {
    check(typeof platforms.line_mode === "boolean", "Invalid platforms.line_mode");
  }
  const lineMode = platforms.line_mode ?? false;
  let permissions = [];
  if (platforms.permissions !== undefined) {
    check(Array.isArray(platforms.permissions) && platforms.permissions.length <= 64, "Invalid platforms.permissions");
    for (const perm of platforms.permissions) {
      check(
        typeof perm === "string" && perm.length > 0 && perm.trim() === perm &&
        !perm.includes("\0") && !perm.includes("\n") && !perm.includes("\r"),
        "Invalid permission in platforms.permissions",
      );
    }
    check(new Set(platforms.permissions).size === platforms.permissions.length, "Duplicate permission in platforms.permissions");
    permissions = [...platforms.permissions];
  }

  if (rawManifest.interfaces !== undefined) check(isPlainObject(rawManifest.interfaces), "Invalid interfaces");
  const interfaces = rawManifest.interfaces ?? {};
  const hasWeb = interfaces.web !== undefined;
  const hasCli = interfaces.cli !== undefined;
  if (hasWeb) {
    check(isPlainObject(interfaces.web), "Invalid interfaces.web");
    check(["adapter", "direct"].includes(interfaces.web.mode), "Invalid interfaces.web.mode");
    check(isSafeWebPath(interfaces.web.route), "Invalid interfaces.web.route");
  }
  let cliCommands = [];
  if (hasCli) {
    check(isPlainObject(interfaces.cli), "Invalid interfaces.cli");
    const cmds = interfaces.cli.commands;
    check(Array.isArray(cmds) && cmds.length > 0 && cmds.length <= 128, "Invalid interfaces.cli.commands");
    for (const cmd of cmds) {
      check(
        typeof cmd === "string" && cmd.trim() === cmd && cmd.length > 0 &&
        !cmd.includes("\0") && !cmd.includes("\n") && !cmd.includes("\r"),
        "Invalid command in interfaces.cli.commands",
      );
    }
    check(new Set(cmds).size === cmds.length, "Duplicate command in interfaces.cli.commands");
    cliCommands = [...cmds];
  }
  const inputCapabilities = Object.create(null);
  if (interfaces.input !== undefined) {
    check(isPlainObject(interfaces.input), "Invalid interfaces.input");
    for (const [key, value] of Object.entries(interfaces.input)) {
      check(!RESERVED_PROTO_IDS.has(key), "Invalid key in interfaces.input");
      check(Array.isArray(value) && value.length <= 64, "Invalid interfaces.input entry");
      for (const item of value) {
        check(
          typeof item === "string" && !item.includes("\0") && !item.includes("\n") && !item.includes("\r"),
          "Invalid interfaces.input value",
        );
      }
      inputCapabilities[key] = [...value];
    }
  }

  const worldOnly = isWorldOnlyManifest(rawManifest);
  check(worldOnly || hasCli || hasWeb,
    "at least one [interfaces.cli] or [interfaces.web] section is required");
  return discoverApp({
    id,
    namespace: hints.namespace ?? "id",
    name: id,
    title,
    description,
    version,
    kind: hints.kind ?? "app",
    programKind,
    primaryGenre,
    genres,
    fromManifest: true,
    worldOnly,
    supportedPlatforms,
    wasmBundle,
    hasWebInterface: hasWeb,
    hasCliInterface: hasCli,
    webContextMenu: interfaces.web?.context_menu ?? null,
    route: interfaces.web?.route ?? null,
    launch: interfaces.web?.route ?? "",
    cliCommands,
    lineMode,
    surface: platforms.default_surface ?? (programKind === "local-service" ? "html" : "text"),
    purity: platforms.purity ?? app.purity ?? null,
    permissions,
    inputCapabilities,
    hasAppResult: hints.hasAppResult,
    resultKind: hints.resultKind,
    hasSeed: hints.hasSeed,
    hasSettings: hints.hasSettings,
    hasPauseNextTick: hints.hasPauseNextTick,
    hasSnapshotRestore: hints.hasSnapshotRestore,
  });
}

export function discoverCatalog(options = {}) {
  const {
    listings = seeds,
    manifests = [],
    host,
    includeWorldOnly = true,
    includeFixtures = true,
  } = options;
  if (host !== undefined && host !== null) {
    check(HOST_TARGETS.includes(host), "Unknown host filter");
  }
  const byId = new Map();
  for (const item of listings) {
    const entry = discoverApp(item);
    byId.set(entry.id, entry);
  }
  if (includeWorldOnly) {
    for (const item of WORLD_ONLY_APPS) {
      if (!byId.has(item.id)) byId.set(item.id, discoverApp(item));
    }
  }
  if (includeFixtures) {
    for (const item of POOL_FIXTURES) {
      if (!byId.has(item.id)) byId.set(item.id, discoverApp(item));
    }
  }
  for (const raw of manifests) {
    const entry = discoverManifest(raw);
    byId.set(entry.id, entry);
  }
  let apps = [...byId.values()].sort((a, b) => a.id.localeCompare(b.id));
  if (host) {
    apps = apps.filter(app => app.hosts[host]?.supported);
  }
  return {
    schema: "id.store-discovery/v1",
    hosts: [...HOST_TARGETS],
    excludedLeaderboards: [...EXCLUDED_LEADERBOARD_IDS].sort(),
    appCount: apps.length,
    apps,
  };
}

export function manifest(m) {
  check(m && ["app","platform"].includes(m.kind), "Choose app or platform");
  check(["local","global","sharded"].includes(m.topology), "Invalid topology");
  const list = key => {
    const a = m[key] ?? [];
    check(Array.isArray(a) && a.length <= 16 && (key !== "platforms" || a.length), "Invalid " + key);
    return [...new Set(a.map(x=>text(x,40,key,true).trim()))];
  };
  const number = (key,max=1000) => {
    const n = m[key];
    check(n == null || (Number.isSafeInteger(n) && n > 0 && n <= max), "Invalid " + key);
    return n ?? null;
  };
  const shards = number("shards",4096) ?? 1;
  check(m.topology === "sharded" ? shards >= 2 : shards === 1, "Shard count and topology disagree");
  const minFps = number("minFps"), recommendedFps = number("recommendedFps");
  check(!recommendedFps || !minFps || recommendedFps >= minFps, "Recommended FPS must meet the minimum");
  const pages = m.pages ?? [];
  check(Array.isArray(pages) && pages.length <= 5,"Up to five pages");
  const name = text(m.name,128,"name",true).normalize("NFC");
  if (
    (isLeaderboardExcluded(m.id) || isPoolExcluded(name, { failClosedPercent: false })) &&
    (m.leaderboardSupport?.eligible === true ||
      m.leaderboardSupport?.supported === true ||
      m.leaderboardSupport?.excluded === false)
  ) {
    check(false, "Pool tables have no ranked leaderboard.");
  }
  const { primaryGenre, genres } = normalizeRegistrationGenres(m.primaryGenre, m.genres);
  return {
    namespace:text(m.namespace,66,"namespace",true), name,
    title:text(m.title,100,"title").trim() || Array.from(name).slice(0,100).join(""),
    description:text(m.description,2000,"description",true), version:text(m.version,40,"version",true),
    kind:m.kind, primaryGenre, genres,
    platforms:list("platforms"), required:list("required"), optional:list("optional"),
    degraded:text(m.degraded,500,"fallback"), audience:text(m.audience,200,"audience"),
    topology:m.topology, shards, capacity:number("capacity",1e9), tickRate:number("tickRate"),
    serverFps:number("serverFps"), minFps, recommendedFps,
    image:url(m.image,"image"), video:url(m.video,"video"), launch:url(m.launch,"launch"),
    pages:pages.map(p=>({title:text(p?.title,60,"page title",true),markdown:text(p?.markdown,5000,"Markdown",true)}))
  };
}

async function parse(request, actor) {
  check(request.method === "POST", "Use GET, POST or PUT",405);
  check((actor.apiToken === true || request.headers.get("origin") === new URL(request.url).origin) &&
    request.headers.get("content-type")?.split(";")[0].trim() === "application/json", "Expected same-origin JSON",403);
  const reader = request.body?.getReader();
  check(reader,"Missing command");
  let size = 0, body = "";
  const decoder = new TextDecoder();
  for (;;) {
    const {value,done} = await reader.read();
    if (done) break;
    size += value.byteLength;
    check(size <= 1500000,"Request too large",413);
    body += decoder.decode(value,{stream:true});
  }
  let c;
  try { c = JSON.parse(body + decoder.decode()); } catch {}
  check(typeof c?.op === "string","Invalid command");
  check(!actor.guest || c.op === "download", "Sign in to change the catalog.", 403);
  if (c.op !== "publish" && c.op !== "prepare") return c;
  const filename = text(c.filename,180,"filename",true);
  check(!/[/\\\x00-\x1f\x7f]/.test(filename) && !/^\.+$/.test(filename), "Invalid filename");
  if (c.op === "prepare") {
    return { op:c.op, listing:manifest(c.listing), filename, size:c.size, sha256:c.sha256 };
  }
  let raw;
  try { if (typeof c.base64 === "string") raw = atob(c.base64); } catch {}
  check(raw?.length && raw.length <= 1048576,"Choose a file up to 1 MiB");
  const bytes = Uint8Array.from(raw,x=>x.charCodeAt(0)).buffer;
  return {op:c.op, listing:manifest(c.listing),filename,bytes,sha256:await digest(bytes)};
}

function checkTokenScope(actor, op) {
  if (!actor?.apiToken) return;
  const scopes = actor.scopes ?? [];
  const required = op === "GET" || op === "releases" || op === "download"
    ? "read"
    : op === "PUT" || op === "prepare" || op === "publish"
      ? "publish"
      : op === "rollback"
        ? "rollback"
        : null;
  check(required && scopes.includes(required), "API token lacks permission for this action.", 403);
}

const hex = (bytes) => Array.from(new Uint8Array(bytes), (b) => b.toString(16).padStart(2, "0")).join("");

export async function authenticateStoreToken(storage, authorizationHeader) {
  if (!authorizationHeader) return null;
  const match = authorizationHeader.match(/^Bearer (idp_[a-f0-9]{64})$/);
  if (!match) throw Object.assign(new Error("Invalid publisher token."), { status: 401 });
  let catalog = catalogs.get(storage);
  if (!catalog) {
    catalog = new Catalog(storage.sql, seeds);
    catalogs.set(storage, catalog);
  }
  const tokenHash = await digest(new TextEncoder().encode(match[1]));
  const verified = catalog.verifyToken(tokenHash);
  if (!verified) throw Object.assign(new Error("Invalid or revoked publisher token."), { status: 401 });
  return verified;
}

// Schema setup and seed indexing belong to the Durable Object lifetime.
// The authenticated actor and request bindings remain request-local.
const catalogs = new WeakMap();

export async function storeResponse(request, storage, actor, assets, bucket) {
  const headers = {"cache-control":"private, no-store","x-content-type-options":"nosniff",
    "content-security-policy":"default-src 'none'; sandbox"};
  try {
    check(actor?.id,"Sign in to open the store",403);
    let catalog = catalogs.get(storage);
    if (!catalog) {
      catalog = new Catalog(storage.sql, seeds);
      catalogs.set(storage, catalog);
    }
    if (request.method === "PUT") {
      checkTokenScope(actor, "PUT");
      return Response.json(await putPackage(request,catalog,storage,actor,bucket), {headers});
    }
    if (request.method === "GET") {
      checkTokenScope(actor, "GET");
      const reqUrl = new URL(request.url);
      if (reqUrl.searchParams.get("discovery") === "1") {
        const host = reqUrl.searchParams.get("host");
        const snapshot = catalog.read(actor);
        return Response.json(discoverCatalog({
          listings: snapshot.listings,
          host: host ?? undefined,
        }), { headers });
      }
      const maxPackageBytes = bucket ? MAX_PACKAGE : 1048576;
      return new Response(catalog.responseBody(actor, maxPackageBytes), {
        headers:{...headers, "content-type":"application/json"},
      });
    }
    const command = await parse(request, actor);
    checkTokenScope(actor, command.op);
    if (command.op === "prepare") {
      check(bucket, "Large uploads unavailable.", 503);
      await scheduleSweep(storage);
      const result = storage.transactionSync(()=>reserve(catalog,actor,command));
      return Response.json(result,{headers});
    }
    if (command.op === "download") {
      const seed = seeds.find(item => item.id === command.id);
      let asset;
      if (seed?.asset) {
        asset = await assets.fetch(new Request(new URL(seed.asset,request.url)));
        check(asset.ok,"Release unavailable",503);
      }
      const ref = catalog.remote(command.id);
      const stream = ref ? await getPackage(bucket, ref) : null;
      const item = storage.transactionSync(()=>catalog.download(command.id,ref?.token));
      const body = stream ?? asset?.body ?? item.bytes;
      return new Response(body,{headers:{...headers,"content-type":"application/octet-stream",
        "content-disposition":"attachment; filename*=UTF-8''"+encodeURIComponent(item.filename).replace(/['()*]/g,x=>"%"+x.charCodeAt(0).toString(16))}});
    }
    if (command.op === "releases") {
      return Response.json(catalog.releases(actor, command.id), {headers});
    }
    if (command.op === "rollback") {
      const result = storage.transactionSync(()=>catalog.rollback(actor, command));
      await collectRetired(catalog, bucket);
      return Response.json(result, {headers});
    }
    if (command.op === "token_create") {
      const rawToken = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
      const tokenHash = await digest(new TextEncoder().encode(rawToken));
      const prefix = rawToken.slice(0, 12);
      const created = storage.transactionSync(()=>catalog.createToken(actor, {
        tokenHash, prefix, label: command.label, scopes: command.scopes,
      }));
      return Response.json({ token: rawToken, ...created }, {headers});
    }
    if (command.op === "token_list") {
      return Response.json(catalog.listTokens(actor), {headers});
    }
    if (command.op === "token_revoke") {
      return Response.json(storage.transactionSync(()=>catalog.revokeToken(actor, command.prefix)), {headers});
    }
    if (command.op === "publish" && bucket) await scheduleSweep(storage);
    const result = storage.transactionSync(()=>catalog.write(actor,command));
    if (command.op === "publish") await collectRetired(catalog, bucket);
    return Response.json(result,{headers});
  } catch(error) {
    const status = error.status || 500;
    if (status >= 500) console.error("Launchpad request failed",error.message);
    return Response.json({error:status >= 500 ? "Store unavailable" : error.message},{headers,status});
  }
}
