import { hasArcadeControls } from "../super/arcade-games.mjs";
import { Catalog } from "./catalog.mjs";
import { tools } from "./everyday.mjs";
import {
  bundled,
  REPO_SOURCE_COMMIT,
  REPO_DEFAULT_LICENSE,
  REPO_DEFAULT_AUTHOR,
  REPO_DEFAULT_COPYRIGHT,
  buildRepoLicenseUrl,
  buildRepoSourceUrl,
  defaultRepoLicenseFile,
} from "./bundled.mjs";
import packagedApps from "./packaged.json" with { type: "json" };
import runSupport from "./run-support.json" with { type: "json" };
import rocValidatorsManifest from "./roc-validators-manifest.json" with { type: "json" };
import { MAX_PACKAGE, collectRetired, getPackage, putPackage, reserve, scheduleSweep } from "./r2.mjs";
import { POOL_EXCLUDED_IDS, isPoolExcluded as isBasePoolExcluded } from "./pool-id.mjs";
import { publicReplayCounts } from "./runs.mjs";
import { GENRE_CATALOG } from "../store/publish.mjs";
import { checkSpdxPolicy, defaultRegistry } from "../platforms/system-registry.mjs";
import {
  buildPublishProvenanceGraph,
  compileSource,
  encodeBase64,
  normalizeLicenseInputs,
  normalizeRepoCommitInputs,
  normalizeSourceFiles,
  persistSourceCompileGraph,
} from "./source-compile.mjs";
import { buildProvenanceGraph } from "./provenance-graph.mjs";
import { isPoolExcludedScope, listBoardSpecs } from "./board-specs.mjs";

export { GENRE_CATALOG };
const GENRE_CATALOG_SET = new Set(GENRE_CATALOG);
const GENRE_SLUG_PATTERN = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const RESERVED_PROTO_IDS = new Set([
  "__proto__", "constructor", "prototype",
  "toString", "valueOf", "hasOwnProperty",
  "tostring", "valueof", "hasownproperty",
]);
const SEED_HOST_NOISE_TAGS = new Set([
  "cli", "wasm", "world", "html", "gopher", "gemini", "telnet", "ssh",
  "terminal-text", "semantic-ui", "canvas-screen",
  "roc-stdio", "roc-web-wasm", "roc-world",
  "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh",
]);

export function isValidGenreSlug(value) {
  return typeof value === "string" && value.length >= 1 && value.length <= 32 &&
    GENRE_SLUG_PATTERN.test(value) && !RESERVED_PROTO_IDS.has(value) &&
    !RESERVED_PROTO_IDS.has(value.toLowerCase());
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
  ["warehouse-sim", ["simulation", "sandbox"]],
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
  ["password-entropy", ["cybersecurity", "utility"]],
  ["paycheck-estimator", ["calculator", "everyday-tool"]],
  ["recipe-scaler", ["calculator", "everyday-tool"]],
  ["recommendations", ["social", "utility"]],
  ["screen-dpi-aspect", ["calculator", "utility"]],
  ["sticky-didit", ["productivity", "utility"]],
  ["stitch-row-counter", ["everyday-tool", "utility"]],
  ["workspace-pages", ["productivity", "collaboration"]],
  ["yarn-yardage-scaler", ["calculator", "everyday-tool"]],
]);

const DATA_GAME_CATEGORIES = new Set([
  "game", "simulation",
  "arcade-action", "puzzle-logic", "tabletop-cards", "simulations", "strategy-roguelikes",
]);
const DATA_TOOL_CATEGORIES = new Set([
  "utility", "tool", "tools", "finance", "home-everyday",
  "dev-electronics", "notes-productivity", "reference-tools", "viewers-media",
]);
const DATA_RACING_GAME_CATEGORIES = new Set([
  "game", "arcade-action", "puzzle-logic", "tabletop-cards", "strategy-roguelikes",
]);
const SEED_LEGACY_GAME_GENRES = new Set([
  "action", "adventure", "arcade", "arena", "bbs-door", "beat-em-up", "board",
  "bullet-heaven", "card", "casino", "casual", "cozy", "deckbuilder",
  "deduction", "dice", "dungeon-crawler", "economy", "falling-sand",
  "fighting", "idle", "incremental", "indie", "interactive-fiction",
  "maze", "mmorpg", "party", "pinball", "platformer", "precision-platformer",
  "programming", "puzzle", "racing", "rhythm", "roguelike", "rpg",
  "sailing", "sandbox", "shmup", "shooter", "simulation", "sports", "stealth",
  "stealth-puzzle", "strategy", "survival", "tabletop", "tactics",
  "tower-defense", "trivia", "word",
]);
const SEED_FIXTURE_APP_IDS = new Set(["burrow", "colony", "cells", "orbit"]);
const SEED_HOSTED_GAME_IDS = new Set(["driftline", "garden", "signal-loom"]);
const SEED_RACE_TITLES = new Set([
  "summit-circuit", "windward", "powder-gates", "powerboat", "skyline-roll", "driftline",
  "comet-rally", "dockyard-dash", "lantern-karts", "slipstream-sleds",
  "gravity-slalom", "aurora-reach", "river-crossing",
]);
const SEED_ARCADE_ACTION_GENRES = new Set([
  "arcade", "action", "action-roguelike", "arena", "beat-em-up", "bullet-heaven",
  "casual", "fighting", "maze", "pinball", "platformer",
  "precision-platformer", "racing", "rhythm", "sailing", "shmup", "shooter",
  "sports", "survivors-like",
]);
const SEED_PUZZLE_LOGIC_GENRES = new Set([
  "deduction", "interactive-fiction", "language", "logic", "match-3",
  "mystery", "puzzle", "stealth-puzzle", "trivia", "word",
]);
const SEED_TABLETOP_CARD_GENRES = new Set([
  "board", "card", "casino", "dice", "party", "push-your-luck", "tabletop",
]);
const SEED_SIMULATION_GENRES = new Set([
  "automation", "falling-sand", "sandbox", "simulation",
]);
const SEED_HOME_EVERYDAY_TOPICS = new Set(["home-diy", "cooking", "garden", "crafts", "health", "travel"]);
const SEED_DEV_TECH_TOPICS = new Set(["dev", "electronics", "networking", "security", "science"]);
const SEED_NOTES_WORK_TOPICS = new Set(["productivity", "time", "education", "text"]);
const SEED_MEDIA_REF_TOPICS = new Set(["media", "reference"]);

export function deriveDataDrivenCategory(x) {
  if (!x || typeof x !== "object" || x.namespace !== "id") return "community";
  if (x.kind === "platform") return "platforms";
  if (x.kind === "cartridge-machine") return "cartridge-machines";
  if (x.kind === "fixture-subset" || (typeof x.id === "string" && SEED_FIXTURE_APP_IDS.has(x.id))) {
    return "examples-fixtures";
  }

  const topics = Array.isArray(x.topics) ? x.topics : [];
  const primaryGenre = typeof x.primaryGenre === "string" && x.primaryGenre
    ? x.primaryGenre
    : (Array.isArray(x.genres) && typeof x.genres[0] === "string" ? x.genres[0] : "");
  const recommendable = !x.hidden &&
    x.playable !== false &&
    x.degraded !== true &&
    typeof x.launch === "string" &&
    x.launch.startsWith("/try/") &&
    !SEED_FIXTURE_APP_IDS.has(x.id);
  const isRacing = recommendable && (
    SEED_RACE_TITLES.has(x.id) ||
    (DATA_RACING_GAME_CATEGORIES.has(x.category) &&
      [
        primaryGenre,
        ...(Array.isArray(x.genres) ? x.genres : []),
        ...(Array.isArray(x.tags) ? x.tags : []),
      ].some(g => g === "racing" || g === "sailing"))
  );
  const isLegacyGameFallback =
    x.category == null &&
    x.qualityTier !== "utility" &&
    x.playStyle !== "tool" &&
    SEED_LEGACY_GAME_GENRES.has(primaryGenre);
  const isRawGame =
    isRacing ||
    (typeof x.id === "string" && SEED_HOSTED_GAME_IDS.has(x.id)) ||
    DATA_GAME_CATEGORIES.has(x.category) ||
    isLegacyGameFallback;

  if (isRawGame) {
    if (isRacing || SEED_ARCADE_ACTION_GENRES.has(primaryGenre)) return "arcade-action";
    if (SEED_PUZZLE_LOGIC_GENRES.has(primaryGenre)) return "puzzle-logic";
    if (SEED_TABLETOP_CARD_GENRES.has(primaryGenre)) return "tabletop-cards";
    if (
      x.category === "simulation" ||
      x.category === "simulations" ||
      SEED_SIMULATION_GENRES.has(primaryGenre) ||
      (Array.isArray(x.genres) && (x.genres.includes("simulation") || x.genres.includes("sandbox")) && x.id === "garden")
    ) {
      return "simulations";
    }
    return "strategy-roguelikes";
  }

  if (x.category === "social" || (primaryGenre === "social" && !DATA_TOOL_CATEGORIES.has(x.category))) {
    return "social";
  }
  if ((typeof x.id === "string" && x.id.endsWith("-viewer")) || topics[0] === "media") {
    return "viewers-media";
  }
  if (topics[0] === "finance") return "finance";
  if (SEED_HOME_EVERYDAY_TOPICS.has(topics[0])) return "home-everyday";
  if (SEED_DEV_TECH_TOPICS.has(topics[0]) || primaryGenre === "dev-tool") return "dev-electronics";
  if (SEED_NOTES_WORK_TOPICS.has(topics[0]) || primaryGenre === "productivity") return "notes-productivity";
  if (
    SEED_MEDIA_REF_TOPICS.has(topics[0]) ||
    topics.some(t => SEED_HOME_EVERYDAY_TOPICS.has(t) || SEED_DEV_TECH_TOPICS.has(t) || SEED_NOTES_WORK_TOPICS.has(t))
  ) {
    return "reference-tools";
  }
  return "tools";
}

function categoryFallbackGenre(item) {
  if (item.kind === "platform") return "platform";
  if (item.kind === "cartridge") return "arcade";
  if (item.kind === "cartridge-machine") return "programming";
  if (item.kind === "fixture-subset") return "simulation";
  if (
    item.category === "game" ||
    item.category === "arcade-action" ||
    item.category === "puzzle-logic" ||
    item.category === "tabletop-cards" ||
    item.category === "strategy-roguelikes"
  ) return "arcade";
  if (item.category === "simulation" || item.category === "simulations") return "simulation";
  if (item.category === "social") return "social";
  return "utility";
}

const WEB_SEED_TAXONOMY = new Map([
  ["flight", { category: "simulation", topics: ["simulations", "science"], hosts: ["canvas-screen"], tags: ["simulation", "sandbox", "flocking", "replay"] }],
  ["warehouse-sim", { category: "simulation", topics: ["simulations", "dev"], hosts: ["canvas-screen"], tags: ["simulation", "sandbox", "warehouse", "flocking"] }],
  ["crew-calls", { category: "social", topics: ["communication", "time"], hosts: ["html"], tags: ["social", "scheduling", "calendar", "time-zones"] }],
  ["signal-loom", { category: "game", topics: ["puzzles"], hosts: ["html"], tags: ["puzzle", "logic", "daily", "game"] }],
  ["table-workshop", { category: "tool", topics: ["productivity", "dev"], hosts: ["html"], tags: ["csv", "spreadsheet", "export", "offline-first"] }],
  ["peers", { category: "tool", topics: ["dev", "productivity"], hosts: ["html"], tags: ["diff", "sync", "backup", "dev-tool"] }],
  ["graph", { category: "tool", topics: ["productivity", "dev"], hosts: ["html"], tags: ["graph", "notes", "research", "id-graph"] }],
  ["web-wasm", { category: "tool", topics: ["dev"], hosts: ["wasm"], tags: ["platform", "dev-tool", "runtime"] }],
  // Platform, cartridge-machine, and fixture-subset showcase seeds from platforms/listings.mjs.
  ["roc-world", { category: "tool", topics: ["dev"], hosts: ["world", "wasm"], tags: ["platform", "dev-tool", "runtime", "plaza"] }],
  ["roc-world-pure", { category: "tool", topics: ["dev"], hosts: ["world", "wasm"], tags: ["platform", "dev-tool", "runtime", "pure"] }],
  ["rust-world", { category: "tool", topics: ["dev"], hosts: ["world", "wasm"], tags: ["dev-tool", "sdk", "rust", "example"] }],
  ["zig-sdk", { category: "tool", topics: ["dev"], hosts: ["world", "wasm"], tags: ["dev-tool", "sdk", "zig", "example"] }],
  ["roc-stdio", { category: "tool", topics: ["dev"], hosts: ["cli", "terminal-text"], tags: ["platform", "dev-tool", "runtime", "console"] }],
  ["roc-html", { category: "tool", topics: ["dev"], hosts: ["html", "semantic-ui"], tags: ["platform", "dev-tool", "presenter"] }],
  ["roc-gopher", { category: "tool", topics: ["dev", "networking"], hosts: ["gopher"], tags: ["platform", "dev-tool", "protocol", "presenter"] }],
  ["roc-gemini", { category: "tool", topics: ["dev", "networking"], hosts: ["gemini"], tags: ["platform", "dev-tool", "protocol", "presenter"] }],
  ["roc-telnet", { category: "tool", topics: ["dev", "networking"], hosts: ["telnet", "terminal-text"], tags: ["platform", "dev-tool", "protocol", "presenter"] }],
  ["roc-ssh", { category: "tool", topics: ["dev", "networking", "security"], hosts: ["ssh", "terminal-text"], tags: ["platform", "dev-tool", "protocol", "presenter"] }],
  ["roc-egui", { category: "tool", topics: ["dev"], hosts: ["wasm"], tags: ["programming", "desktop", "preview", "example"] }],
  ["roc-iced", { category: "tool", topics: ["dev"], hosts: ["wasm"], tags: ["programming", "desktop", "preview", "example"] }],
  ["chip-8", { category: "tool", topics: ["dev", "simulations"], hosts: ["wasm", "canvas-screen"], tags: ["programming", "simulation", "vm", "emulator"] }],
  ["wasm-4", { category: "tool", topics: ["dev", "arcade"], hosts: ["wasm", "canvas-screen"], tags: ["arcade", "programming", "fantasy-console", "cartridge"] }],
  ["flock-roc", { category: "simulation", topics: ["simulations", "science"], hosts: ["wasm", "canvas-screen"], tags: ["simulation", "flocking", "example"] }],
]);

function ensureSeedGenres(item) {
  const seedTax = WEB_SEED_TAXONOMY.get(item.id);
  const coarseCategory = typeof item.category === "string" && item.category
    ? item.category
    : (seedTax?.category || (["platform", "cartridge-machine", "fixture-subset"].includes(item.kind) ? "tool" : "utility"));
  const rawGenres = Array.isArray(item.genres) ? item.genres.filter(isValidGenreSlug) : [];
  const rawPrimary = isValidGenreSlug(item.primaryGenre) ? item.primaryGenre : "";
  const idFallback = FALLBACK_GENRES_BY_ID.get(item.id);
  const primaryGenre = rawPrimary || rawGenres[0] || idFallback?.[0] || categoryFallbackGenre({ ...item, category: coarseCategory });
  const sourceList = rawGenres.length ? rawGenres : (idFallback ?? [primaryGenre]);
  const genres = [primaryGenre, ...new Set(sourceList.filter(g => g !== primaryGenre))].slice(0, 8);
  const rawTopics = Array.isArray(item.topics) && item.topics.length ? item.topics : (seedTax?.topics ?? []);
  const topics = [...new Set(rawTopics.filter(isValidGenreSlug))];
  const rawHosts = Array.isArray(item.hosts) && item.hosts.length ? item.hosts : (seedTax?.hosts ?? []);
  const hosts = [...new Set(rawHosts.filter(isValidGenreSlug))];
  const rawTags = Array.isArray(item.tags) && item.tags.length ? item.tags : (seedTax?.tags ?? [...genres, ...topics]);
  const tags = [...new Set(rawTags.filter(t => isValidGenreSlug(t) && !SEED_HOST_NOISE_TAGS.has(t)))];
  const cabinetIcon = (typeof item.cabinetIcon === "string" && isSafeWebPath(item.cabinetIcon))
    ? item.cabinetIcon
    : genreFallbackIcon(primaryGenre);
  // The browser renderer may provide a touch board even for a text guest.
  const controls=hasArcadeControls(item) || ["super","garden","signal-loom","flight"].includes(item.id);
  const category = deriveDataDrivenCategory({
    ...item, category: coarseCategory, primaryGenre, genres, topics, hosts, tags,
  });
  return { ...item, category, primaryGenre, genres, topics, hosts, tags, cabinetIcon, ...(controls ? {gameControls:true} : {}) };
}

const PACKAGED_SEED_META = new Map(packagedApps.map(app => [app.id, app]));
const SEED_META_FIELDS = [
  "category", "primaryGenre", "genres", "topics", "hosts", "tags", "playStyle", "era", "players",
  "mechanics", "hasReplayOverlay", "hasProgression",
  "graphIntegrated", "qualityTier", "qualityScore",
  "cabinetIcon", "screenshot", "demoGif", "demoMp4", "demoFrames", "mediaTiers",
  "license", "licenseFile", "licenseUrl", "licenseSource", "author", "copyright", "sourcePath", "sourceCommit", "sourceUrl",
];

// Real repository directories on disk for the 12 web-native and platform seeds
// defined directly below (verified against developing-today/code layout).
const WEB_SEED_SOURCE_PATHS = new Map([
  ["flight", "pkgs/id/examples/flock-view"],
  ["summit-circuit", "pkgs/id-explorer/live/races"],
  ["powder-gates", "pkgs/id-explorer/live/races"],
  ["powerboat", "pkgs/id-explorer/live/races"],
  ["windward", "pkgs/id-explorer/live/races"],
  ["skyline-roll", "pkgs/id-explorer/live/races"],
  ["crew-calls", "pkgs/id-explorer/crew"],
  ["signal-loom", "pkgs/id-explorer/signal"],
  ["table-workshop", "pkgs/id-explorer/tables"],
  ["peers", "pkgs/id/peer-explorer"],
  ["graph", "pkgs/id-explorer/graph"],
  ["warehouse-sim", "pkgs/id-explorer/warehouse-sim"],
  ["web-wasm", "pkgs/id/examples/roc-web-wasm"],
]);

const courses = [
  ["summit-circuit","Summit Circuit","Race five drivers on mountain roads. Steer past traffic, collect energy and boost through the straights."],
  ["powder-gates","Powder Gates","Ski a timed downhill slalom. Carve between flags and tuck for speed across three courses."],
  ["powerboat","Wake Thunder","Powered boat run. Hit ramps for air, dodge rocks, manage limited Turbo, and avoid hull-to-hull bumps."],
  ["windward","Windward","Sailboat racing through a buoy course. Trim your sail in shifting winds and beat your best time."],
  ["skyline-roll","Skyline Roll","Roll a ball along a twisting sky road, jump gaps and land cleanly on three elevated tracks."],
];
// Runtime Store catalog seeds (zero duplicates, zero hidden by default):
//   packaged.json (376: 375 pkgs/id/apps/*/app.toml + notes-wall)
//     -> 14 everyday tools are added directly below; the other 362 enter via bundled.mjs
//   + 13 web-native app seeds (10 direct below + garden, driftline, super in bundled.mjs)
//   + 16 platform/runtime showcase seeds (web-wasm below + 15 from platforms/listings.mjs in bundled.mjs:
//     9 kind:"platform" ID/Roc platforms, 2 kind:"cartridge-machine" previews, 5 kind:"fixture-subset" SDK/desktop/fixture previews)
//   = 405 visible listings on /try/store/api.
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
  ["warehouse-sim", "Warehouse Placement Simulator", "Watch warehouse cabinets land one per tick with flock centers, dynamic edge curves, split groups, and shuffle cycles.", "/try/warehouse-sim/", "Warehouse curators and simulation fans", ["Canvas"], null],
  ["web-wasm", "Web Runtime", "Download the JavaScript host for WebWasmApp modules. See it in action with the Everyday apps.", "/try/", "App developers", ["WebAssembly"], "/try/runtime.mjs"],
].map(([id,title,description,launch,audience,required,asset], i) => {
  const pkgMeta = PACKAGED_SEED_META.get(id);
  const webTax = WEB_SEED_TAXONOMY.get(id);
  const meta = courses.some(([key])=>key===id) ? {
    category:"game",primaryGenre:"arcade",genres:["arcade","simulation"],
    topics:["arcade"],hosts:["canvas-screen"],playStyle:"real-time",
    tags:["arcade","game","racing","touch","keyboard",id==="windward"?"sailing":id==="powder-gates"?"skiing":"speed"],
    players:"1",mechanics:["steering","time-trial"],hasProgression:true,
  } : (webTax ? { ...webTax } : {});
  if (pkgMeta) {
    for (const field of SEED_META_FIELDS) {
      if (pkgMeta[field] !== undefined) meta[field] = pkgMeta[field];
    }
  }
  const webSourcePath = WEB_SEED_SOURCE_PATHS.get(id);
  if (!meta.sourcePath && webSourcePath) {
    meta.sourcePath = webSourcePath;
  }
  if (!meta.sourceCommit) {
    meta.sourceCommit = REPO_SOURCE_COMMIT;
  }
  if (!meta.sourceUrl && meta.sourcePath) {
    meta.sourceUrl = buildRepoSourceUrl(meta.sourcePath, meta.sourceCommit);
  }
  if (!meta.license) {
    meta.license = REPO_DEFAULT_LICENSE;
    meta.licenseSource = meta.licenseSource || "repo-default";
  }
  if (!meta.licenseFile) {
    meta.licenseFile = defaultRepoLicenseFile(meta.license);
  }
  if (!meta.licenseUrl) {
    meta.licenseUrl = buildRepoLicenseUrl(meta.licenseFile, meta.sourceCommit);
  }
  if (!meta.author) meta.author = REPO_DEFAULT_AUTHOR;
  if (!meta.copyright) meta.copyright = REPO_DEFAULT_COPYRIGHT;
  const hardcodedGenres = FALLBACK_GENRES_BY_ID.get(id);
  const entry = {
    ...meta,
    ...(hardcodedGenres && !meta.genres?.length ? { primaryGenre: hardcodedGenres[0], genres: [...hardcodedGenres] } : {}),
    cabinetIcon: meta.cabinetIcon ?? `/try/store/cabinet-icons/${id}.svg`,
    id, namespace:"id", name:id, title, description, launch, audience, required,
    kind: id === "web-wasm" ? "platform" : "app",
    ...(id === "web-wasm" ? {
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      upstreamName: "Web Runtime",
      compatibilityTier: "id-roc-catalog",
      compatibilityScope: "Browser WebWasmApp host running ordinary ID catalog apps compiled to Wasm32.",
    } : {}),
    platforms:["Web"],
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

export const ALLOWED_LISTING_KINDS = Object.freeze(["app", "platform", "cartridge"]);
export const ALLOWED_LICENSE_STATES = Object.freeze(["declared", "detected", "disagreement", "unknown"]);
const HEX_40_RE = /^[0-9a-f]{40}$/;
const HEX_64_RE = /^[0-9a-f]{64}$/;
const GITHUB_COMMIT_PIN_RE = /^\/[^/]+\/[^/]+\/(?:tree|blob|commit)\/([0-9a-f]{40})(?:\/.*)?$/;
const GITHUB_BLOB_COMMIT_PIN_RE = /^\/([A-Za-z0-9._-]+)\/([A-Za-z0-9._-]+)\/blob\/([0-9a-f]{40})\/(?:[^/]+\/)*[^/]+$/;
const GITHUB_REPO_PIN_RE = /^\/([A-Za-z0-9._-]+)\/([A-Za-z0-9._-]+)\/(?:tree|blob|commit)\/([0-9a-f]{40})(?:\/.*)?$/;
const RAW_GITHUB_COMMIT_PIN_RE = /^\/([A-Za-z0-9._-]+)\/([A-Za-z0-9._-]+)\/([0-9a-f]{40})\/(?:[^/]+\/)*[^/]+$/;
const GITHUB_OWNER_REPO_RE = /^([A-Za-z0-9._-]+)\/([A-Za-z0-9._-]+)$/;
const MUTABLE_LICENSE_REF_RE =
  /\/(?:tree|blob|raw|commits|src)\/(?:main|master|HEAD)(?:\/|$|[?#])|\/(?:refs\/(?:heads|tags)|src\/(?:branch|tag))\//i;
const GENERIC_SHA40_SEG_RE = /(?:^|\/)([0-9a-f]{40})\/(?:[^/]+\/)*[^/]+$/;

export function cartridgeSlug(name) {
  const raw = typeof name === "string" ? name.normalize("NFC").toLowerCase() : "";
  const slug = raw.replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 64);
  return slug || "cartridge";
}

export function cartridgeLaunchUrl(systemId, slug, appId = "") {
  const base = `/try/system/${encodeURIComponent(systemId)}/?cart=${encodeURIComponent(slug)}`;
  return appId ? `${base}&appId=${encodeURIComponent(appId)}` : base;
}

function extractGitHubCommitSha(href) {
  if (!href) return "";
  const parsed = new URL(href);
  if (parsed.hostname === "github.com" || parsed.hostname === "www.github.com") {
    const match = GITHUB_COMMIT_PIN_RE.exec(parsed.pathname);
    return match ? match[1] : "";
  }
  if (parsed.hostname === "raw.githubusercontent.com") {
    const match = RAW_GITHUB_COMMIT_PIN_RE.exec(parsed.pathname);
    return match ? match[3] : "";
  }
  return "";
}

const CONTROL_OR_FORMAT_CHAR_RE = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u;
const FORBIDDEN_RAW_URL_CHARS_RE = /[\s"'<>\\]/;
const FORBIDDEN_DECODED_URL_CHARS_RE = /["'<>]|[^\S ]/;
const FORBIDDEN_LICENSE_FILE_CHARS_RE = /[\s"'<>\\?#:]/;
const INVALID_PERCENT_ESCAPE_RE = /%(?![0-9a-fA-F]{2})/;
const RAW_HTTP_URL_RE = /^([a-zA-Z][a-zA-Z0-9+.-]*):\/\/([^/?#]*)([^?#]*)(\?[^#]*)?(#.*)?$/;
const MAX_URL_DECODE_ROUNDS = 4;

function isSafeUrlComponentIteratively(
  rawValue,
  { checkPathSeparators = true, forbiddenDecodedRe = FORBIDDEN_DECODED_URL_CHARS_RE } = {},
) {
  let cur = rawValue;
  for (let round = 0; round <= MAX_URL_DECODE_ROUNDS; round += 1) {
    if (CONTROL_OR_FORMAT_CHAR_RE.test(cur)) return false;
    if (forbiddenDecodedRe.test(cur)) return false;
    if (checkPathSeparators) {
      if (cur === "." || cur === ".." || cur.includes("/") || cur.includes("\\")) {
        return false;
      }
    }
    if (!cur.includes("%")) {
      return true;
    }
    if (INVALID_PERCENT_ESCAPE_RE.test(cur)) {
      return false;
    }
    let next;
    try {
      next = decodeURIComponent(cur);
    } catch {
      return false;
    }
    if (next === cur) {
      return true;
    }
    cur = next;
  }
  return false;
}

function parseStrictHttpsCommitUrl(rawValue) {
  if (typeof rawValue !== "string" || !rawValue || rawValue.length > 1024) return null;
  // Inspect RAW un-trimmed input BEFORE .trim() or new URL() can strip control whitespace
  // (\n, \r, \t) or collapse dot-segments ('.', '..').
  if (
    rawValue !== rawValue.trim() ||
    CONTROL_OR_FORMAT_CHAR_RE.test(rawValue) ||
    FORBIDDEN_RAW_URL_CHARS_RE.test(rawValue)
  ) {
    return null;
  }
  const rawMatch = RAW_HTTP_URL_RE.exec(rawValue);
  if (!rawMatch) return null;
  if ((rawMatch[1] || "").toLowerCase() !== "https") return null;
  const rawAuthority = rawMatch[2] || "";
  const rawPath = rawMatch[3] || "";
  const rawQuery = rawMatch[4] || "";
  const rawHash = rawMatch[5] || "";

  if (!rawAuthority || rawAuthority.includes("@") || rawAuthority.includes(":") || rawAuthority.includes("%")) {
    return null;
  }
  if (rawQuery || rawHash) {
    return null;
  }
  if (rawPath.includes("//") || rawPath.includes("\\")) {
    return null;
  }
  for (const rawSeg of rawPath.split("/")) {
    if (!isSafeUrlComponentIteratively(rawSeg, { checkPathSeparators: true })) {
      return null;
    }
  }

  let parsed;
  try { parsed = new URL(rawValue); } catch { return null; }
  if (
    parsed.protocol !== "https:" ||
    parsed.username ||
    parsed.password ||
    parsed.port ||
    parsed.search ||
    parsed.hash ||
    parsed.hostname.endsWith(".") ||
    parsed.href.length > 1024
  ) {
    return null;
  }
  if (hasUnsafeUrlPathSegments(rawValue, parsed.pathname)) {
    return null;
  }
  return { parsed, rawAuthority, rawPath };
}

function extractGitHubRepoCommit(rawUrl) {
  const safe = parseStrictHttpsCommitUrl(rawUrl);
  if (!safe) return null;
  const { parsed, rawAuthority } = safe;
  const host = parsed.hostname.toLowerCase();
  let match = null;
  if (host === "github.com" || host === "www.github.com") {
    if (rawAuthority.toLowerCase() !== host) return null;
    match = GITHUB_REPO_PIN_RE.exec(parsed.pathname);
  } else if (host === "raw.githubusercontent.com") {
    if (rawAuthority.toLowerCase() !== host) return null;
    match = RAW_GITHUB_COMMIT_PIN_RE.exec(parsed.pathname);
  }
  if (!match) return null;
  const [, owner, repo, sha] = match;
  if (owner === "." || owner === ".." || repo === "." || repo === "..") return null;
  return { owner, repo, sha };
}

const VENDORED_GITHUB_COMMIT_PIN_RE =
  /^https:\/\/github\.com\/developing-today-vendored\/[^/]+\/(?:tree|blob|commit)\/[0-9a-f]{40}(?:\/.*)?$/;

function hasUnsafeUrlPathSegments(rawUrl, pathname) {
  const pathsToCheck = [];
  if (typeof pathname === "string") {
    if (pathname.includes("//") || pathname.includes("\\") || CONTROL_OR_FORMAT_CHAR_RE.test(pathname)) {
      return true;
    }
    pathsToCheck.push(pathname);
  }
  if (typeof rawUrl === "string" && rawUrl.length > 0) {
    if (
      rawUrl !== rawUrl.trim() ||
      CONTROL_OR_FORMAT_CHAR_RE.test(rawUrl) ||
      FORBIDDEN_RAW_URL_CHARS_RE.test(rawUrl)
    ) {
      return true;
    }
    const rawMatch = RAW_HTTP_URL_RE.exec(rawUrl);
    if (!rawMatch) return true;
    const rawPath = rawMatch[3] || "";
    if (rawPath.includes("//") || rawPath.includes("\\")) return true;
    pathsToCheck.push(rawPath);
  }
  for (const p of pathsToCheck) {
    for (const seg of p.split("/")) {
      if (!isSafeUrlComponentIteratively(seg, { checkPathSeparators: true })) {
        return true;
      }
    }
  }
  return false;
}

function validateCommitPinnedUrl(value, label, required = false) {
  if (value == null || value === "") {
    check(!required, "Invalid " + label);
    return "";
  }
  check(typeof value === "string", "Invalid " + label);
  const safe = parseStrictHttpsCommitUrl(value);
  check(Boolean(safe), "Invalid " + label);
  const { parsed, rawAuthority } = safe;
  const host = parsed.hostname.toLowerCase();
  if (host === "github.com" || host === "www.github.com") {
    check(rawAuthority.toLowerCase() === host, "Invalid hostname for " + label);
    check(
      GITHUB_COMMIT_PIN_RE.test(parsed.pathname),
      "GitHub URL for " + label + " must be pinned to a 40-character commit SHA",
    );
  } else if (host === "raw.githubusercontent.com") {
    check(rawAuthority.toLowerCase() === host, "Invalid hostname for " + label);
    check(
      RAW_GITHUB_COMMIT_PIN_RE.test(parsed.pathname),
      "GitHub URL for " + label + " must be pinned to a 40-character commit SHA",
    );
  }
  return parsed.href;
}

function sanitizeCommitPinnedLicenseUrl(rawValue, expectedSha = "") {
  const safe = parseStrictHttpsCommitUrl(rawValue);
  if (!safe) return "";
  const { parsed, rawAuthority } = safe;
  const host = parsed.hostname.toLowerCase();
  if (host === "github.com" || host === "www.github.com") {
    if (rawAuthority.toLowerCase() !== host) return "";
    const match = GITHUB_BLOB_COMMIT_PIN_RE.exec(parsed.pathname);
    if (!match) return "";
    const [, owner, repo, sha] = match;
    if (owner === "." || owner === ".." || repo === "." || repo === "..") return "";
    if (expectedSha && (!HEX_40_RE.test(expectedSha) || sha !== expectedSha)) return "";
    return parsed.href;
  }
  if (host === "raw.githubusercontent.com") {
    if (rawAuthority.toLowerCase() !== host) return "";
    const match = RAW_GITHUB_COMMIT_PIN_RE.exec(parsed.pathname);
    if (!match) return "";
    const [, owner, repo, sha] = match;
    if (owner === "." || owner === ".." || repo === "." || repo === "..") return "";
    if (expectedSha && (!HEX_40_RE.test(expectedSha) || sha !== expectedSha)) return "";
    return parsed.href;
  }
  if (MUTABLE_LICENSE_REF_RE.test(parsed.pathname)) return "";
  const genericMatch = GENERIC_SHA40_SEG_RE.exec(parsed.pathname);
  if (!genericMatch) return "";
  if (expectedSha && (!HEX_40_RE.test(expectedSha) || genericMatch[1] !== expectedSha)) return "";
  return parsed.href;
}

function validateCommitPinnedLicenseUrl(value, label, required = false, expectedSha = "") {
  if (value == null || value === "") {
    check(!required, "Invalid " + label);
    return "";
  }
  check(typeof value === "string", "Invalid " + label);
  const safe = sanitizeCommitPinnedLicenseUrl(value, expectedSha);
  check(
    Boolean(safe),
    "URL for " + label + " must be an HTTPS commit-SHA-pinned license file URL",
  );
  return safe;
}

function extractSafeLicenseFilePath(raw) {
  if (typeof raw !== "string" || !raw) return "";
  if (
    raw !== raw.trim() ||
    CONTROL_OR_FORMAT_CHAR_RE.test(raw) ||
    FORBIDDEN_LICENSE_FILE_CHARS_RE.test(raw) ||
    raw.includes("//")
  ) {
    return "";
  }
  const clean = raw.replace(/^\/+|\/+$/g, "");
  if (!clean || clean.length > 256) return "";
  if (!isConfinedRelativePath(clean)) return "";
  for (const seg of clean.split("/")) {
    if (
      !seg ||
      !isSafeUrlComponentIteratively(seg, {
        checkPathSeparators: true,
        forbiddenDecodedRe: FORBIDDEN_LICENSE_FILE_CHARS_RE,
      })
    ) {
      return "";
    }
  }
  if (hasUnsafeUrlPathSegments("", "/" + clean)) return "";
  return clean;
}

function deriveCommitPinnedLicenseUrl(item) {
  if (!item || typeof item !== "object") return "";
  const expectedSha = [
    item.upstreamRevision,
    item.vendorRevision,
  ].find(s => typeof s === "string" && HEX_40_RE.test(s.trim()))?.trim() || "";
  const direct = sanitizeCommitPinnedLicenseUrl(item.licenseUrl, expectedSha);
  if (direct) return direct;

  if (Array.isArray(item.licenseFiles)) {
    for (const lf of item.licenseFiles) {
      if (lf && typeof lf === "object" && typeof lf.url === "string") {
        const safeFileUrl = sanitizeCommitPinnedLicenseUrl(lf.url, expectedSha);
        if (safeFileUrl) return safeFileUrl;
      }
    }
  }

  let licenseFilePath = extractSafeLicenseFilePath(item.licenseFile);
  if (!licenseFilePath && Array.isArray(item.licenseFiles)) {
    for (const lf of item.licenseFiles) {
      const candidate = typeof lf === "string" ? lf : lf?.path;
      const safePath = extractSafeLicenseFilePath(candidate);
      if (safePath) {
        licenseFilePath = safePath;
        break;
      }
    }
  }

  let repoCommit =
    extractGitHubRepoCommit(item.sourceUrl) ||
    extractGitHubRepoCommit(item.upstreamUrl) ||
    extractGitHubRepoCommit(item.vendorUrl);

  if (!repoCommit) {
    const rawFullName = typeof item.repo === "string"
      ? item.repo.trim()
      : (typeof item.repo?.fullName === "string" ? item.repo.fullName.trim() : "");
    const rawSha = [
      item.commit?.sha,
      item.sourceCommit,
      item.upstreamRevision,
      item.vendorRevision,
    ].find(s => typeof s === "string" && HEX_40_RE.test(s.trim()));
    const repoMatch = rawFullName ? GITHUB_OWNER_REPO_RE.exec(rawFullName) : null;
    if (repoMatch && rawSha) {
      const [, owner, repo] = repoMatch;
      if (owner !== "." && owner !== ".." && repo !== "." && repo !== "..") {
        repoCommit = { owner, repo, sha: rawSha.trim() };
      }
    }
  }

  if (!repoCommit) return "";

  const chosenFile = licenseFilePath || (
    repoCommit.owner === "developing-today" && repoCommit.repo === "code"
      ? defaultRepoLicenseFile(item.spdx || item.license)
      : "LICENSE"
  );
  const encodedPath = chosenFile.split("/").map(seg => encodeURIComponent(seg)).join("/");
  return sanitizeCommitPinnedLicenseUrl(
    `https://github.com/${repoCommit.owner}/${repoCommit.repo}/blob/${repoCommit.sha}/${encodedPath}`,
    repoCommit.sha,
  );
}

export function hydrateCartridgeListing(item) {
  if (!item || item.kind !== "cartridge" || !item.systemId) return item;
  const slug = item.cartridgeSlug || cartridgeSlug(item.name || item.id || "cartridge");
  const launch = (!item.launch || item.launch.startsWith("/try/system/"))
    ? cartridgeLaunchUrl(item.systemId, slug, item.id || "")
    : item.launch;
  const derivedLicenseUrl = deriveCommitPinnedLicenseUrl(item);
  const hydrated = { ...item, cartridgeSlug: slug, launch };
  if (derivedLicenseUrl) {
    hydrated.licenseUrl = derivedLicenseUrl;
  } else if ("licenseUrl" in hydrated) {
    delete hydrated.licenseUrl;
  }
  return hydrated;
}

export const HOST_TARGETS = ["web", "world", "stdio", "native", "android"];
export const EXCLUDED_LEADERBOARD_IDS = new Set(POOL_EXCLUDED_IDS);

const KNOWN_PLATFORMS = new Set([
  "roc-world", "roc-stdio", "roc-web-wasm", "roc-html",
  "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh",
]);
const APP_ID_PATTERN = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const PACKAGED_BY_ID = new Map(packagedApps.map(app => [app.id, app]));
const ROC_VALIDATOR_BY_ID = new Map(
  Object.entries(rocValidatorsManifest?.apps ?? {}).filter(([, entry]) => entry && typeof entry === "object"),
);
const WEB_APP_IDS = new Set([...courses.map(([id])=>id), "super", "garden", "flight", "warehouse-sim", "crew-calls", "signal-loom", "table-workshop", "peers", "graph"]);
const SERVICE_IDS = new Set(["atlas-notes", "meeting-planner"]);
const LINE_MODE_FALSE_IDS = new Set(runSupport.lineModeOff);

// Exact [interfaces.cli] commands from each app.toml, generated by catalog.py like the sets below.
const CLI_COMMAND_MAP = new Map(Object.entries(runSupport.cliCommands));

// Run support and purity, derived from checked-in Roc sources and app.toml files by catalog.py.
// Never edit by hand: `python3 catalog.py --write` keeps discovery equal to `roc-kit.py matrix`.
const RESULT_KIND_BY_ID = new Map(
  Object.entries(runSupport.resultKind).flatMap(([kind, ids]) => ids.map(id => [id, kind])),
);
const HAS_SEED_IDS = new Set(runSupport.hasSeed);
const HAS_SETTINGS_IDS = new Set(runSupport.hasSettings);
const HAS_PAUSE_NEXT_TICK_IDS = new Set(runSupport.hasPauseNextTick);
const IMPURE_IDS = new Set(runSupport.impure);
const UNSET_PURITY_IDS = new Set(runSupport.unsetPurity);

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
    license: REPO_DEFAULT_LICENSE,
    licenseFile: "LICENSE-MIT",
    licenseUrl: buildRepoLicenseUrl("LICENSE-MIT", REPO_SOURCE_COMMIT),
    licenseSource: "repo-default",
    author: REPO_DEFAULT_AUTHOR,
    copyright: REPO_DEFAULT_COPYRIGHT,
    sourceCommit: REPO_SOURCE_COMMIT,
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

function isPoolValueExcluded(value, opts = { failClosedPercent: true }) {
  return isBasePoolExcluded(value, opts) || isPoolExcludedScope(value, opts);
}

export function isLeaderboardExcluded(appId) {
  return isPoolValueExcluded(appId);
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
  if (kind === "cartridge" || entry.programKind === "cartridge") {
    return {
      id,
      kind,
      programKind: "cartridge",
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
  if (kind === "cartridge-machine" || entry.programKind === "cartridge-machine") {
    return {
      id,
      kind,
      programKind: "cartridge-machine",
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
  if (kind === "fixture-subset" || entry.programKind === "fixture-subset") {
    return {
      id,
      kind,
      programKind: "fixture-subset",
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
  const isFixture = kind === "fixture" || programKind === "fixture" || kind === "fixture-subset" || programKind === "fixture-subset";
  const isCartridgeMachine = kind === "cartridge-machine" || programKind === "cartridge-machine";
  const isCartridge = kind === "cartridge" || programKind === "cartridge";
  const isWebApp = programKind === "web-app" || programKind === "js";
  const isWorldOnly = Boolean(entry.worldOnly) || (
    programKind === "roc-world" && supportedSet.size === 1 && supportedSet.has("roc-world") &&
    (entry.wasmBundle === undefined || entry.wasmBundle === null) &&
    !resolved.hasWebInterface && !resolved.hasCliInterface
  );
  const hasWeb = resolved.hasWebInterface ?? (
    isWorldOnly ? false :
    (supportedSet.has("roc-web-wasm") || Boolean(entry.launch) || isLocalService || isWebApp || isCartridge)
  );
  const hasWebWasm = supportedSet.has("roc-web-wasm") || programKind === "roc-web-wasm";
  const hasWorld = !isLocalService && !isFixture && !isCartridgeMachine && !isCartridge && !isWebApp && kind !== "platform" &&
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

export function discoverApp(rawEntry) {
  const entry = hydrateCartridgeListing(rawEntry);
  const resolved = resolveKnownEntryDefaults(entry);
  const { id, kind, programKind } = resolved;
  const excluded =
    isLeaderboardExcluded(entry.id) ||
    isLeaderboardExcluded(entry.cartridgeSlug) ||
    isPoolValueExcluded(entry.name, { failClosedPercent: false });
  const isFixture = kind === "fixture" || programKind === "fixture" || kind === "fixture-subset" || programKind === "fixture-subset";
  const isCartridgeMachine = kind === "cartridge-machine" || programKind === "cartridge-machine";
  const isCartridge = kind === "cartridge" || programKind === "cartridge";
  const isPlatform = kind === "platform" || programKind === "platform";
  const isLocalService = programKind === "local-service" || Boolean(entry.service) || SERVICE_IDS.has(id);
  const isWebApp = programKind === "web-app" || programKind === "js";
  const hasKnownRocMeta = typeof id === "string" && (PACKAGED_BY_ID.has(id) || id === "eights" || id === "harbor-hex");
  const isDriftline = id === "driftline" && !entry.fromManifest;

  const rocValidatorEntry = typeof id === "string" ? ROC_VALIDATOR_BY_ID.get(id) : undefined;
  const isManifestScoringRoc = Boolean(
    !excluded &&
    !isFixture &&
    !isCartridgeMachine &&
    !isCartridge &&
    !isPlatform &&
    !isLocalService &&
    !isWebApp &&
    rocValidatorEntry?.scoring === true
  );
  const isManifestNonScoringRoc = Boolean(
    rocValidatorEntry && rocValidatorEntry.scoring === false
  );

  const hasAppResult = entry.hasAppResult ?? (
    excluded || isFixture || isCartridgeMachine || isCartridge || isPlatform || isLocalService || isWebApp
      ? false
      : isDriftline ? true
      : (isManifestScoringRoc || RESULT_KIND_BY_ID.has(id))
  );
  const resultKind = entry.resultKind !== undefined
    ? (excluded || !hasAppResult ? null : entry.resultKind)
    : (excluded || !hasAppResult ? null : isDriftline ? "score" : (RESULT_KIND_BY_ID.get(id) ?? rocValidatorEntry?.resultKind ?? null));
  const hasSeed = entry.hasSeed ?? (
    excluded || isFixture || isCartridgeMachine || isCartridge || isPlatform || isLocalService || isWebApp
      ? false
      : isDriftline ? true
      : HAS_SEED_IDS.has(id)
  );
  const hasSettings = entry.hasSettings ?? (
    excluded || isFixture || isCartridgeMachine || isCartridge || isPlatform || isLocalService || isWebApp
      ? false
      : isDriftline ? true
      : HAS_SETTINGS_IDS.has(id)
  );
  const hasPauseNextTick = entry.hasPauseNextTick ?? (
    excluded || isFixture || isCartridgeMachine || isCartridge || isPlatform || isLocalService || isWebApp
      ? false
      : isDriftline ? true
      : HAS_PAUSE_NEXT_TICK_IDS.has(id)
  );
  const sysDesc = isCartridge && typeof entry.systemId === "string" && entry.systemId
    ? defaultRegistry.get(entry.systemId)
    : null;
  const cartridgeLeaderboardEligible = Boolean(
    isCartridge &&
    !excluded &&
    (sysDesc || entry.hasRamWatch === true || entry.hasReplaySupport === true || entry.hasHostAbi === true)
  );
  const hasSnapshotRestore = entry.hasSnapshotRestore ?? (
    cartridgeLeaderboardEligible
      ? true
      : excluded || isFixture || isCartridgeMachine || isCartridge || isPlatform || isLocalService || isWebApp
        ? false
        : (isDriftline || hasKnownRocMeta || programKind.startsWith("roc-"))
  );

  const hosts = hostCompatibility({ ...entry, ...resolved });
  const leaderboardEligible = !excluded && (
    cartridgeLeaderboardEligible ||
    (!isFixture && !isCartridgeMachine && !isCartridge && !isPlatform && !isLocalService && !isWebApp &&
      (isManifestScoringRoc || (hasAppResult && !isManifestNonScoringRoc)))
  );
  const excludedReason = excluded ? "pool_has_no_score" :
    isCartridgeMachine ? "cartridge_machine" :
    isCartridge ? (cartridgeLeaderboardEligible ? null : "unsupported_cartridge_system") :
    isFixture ? (entry.excludedReason ?? (kind === "fixture-subset" ? "fixture_subset" : "fixture")) :
    isPlatform ? "platform" :
    isLocalService ? "local_service" :
    !leaderboardEligible ? "no_app_result" : null;
  const selfReportedLookup = !excluded;
  const verificationTiers = excluded
    ? []
    : isCartridge
      ? (cartridgeLeaderboardEligible
          ? ["verified_replay", "verified_ram_watch", "verified_host_abi", "self_reported"]
          : ["self_reported"])
      : (isManifestScoringRoc || (leaderboardEligible && !isManifestNonScoringRoc))
        ? ["verified_roc", "self_reported"]
        : ["self_reported"];
  const boards = excluded
    ? []
    : listBoardSpecs(id, { systemId: entry.systemId ?? null }).map((b) => b.boardId);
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
  const resolvedLicense = entry.license ?? pkgMeta?.license;
  const resolvedLicenseFile = entry.licenseFile ?? pkgMeta?.licenseFile;
  const resolvedLicenseUrl = entry.licenseUrl ?? pkgMeta?.licenseUrl;
  const resolvedLicenseSource = entry.licenseSource ?? pkgMeta?.licenseSource;
  const resolvedAuthor = entry.author ?? pkgMeta?.author;
  const resolvedCopyright = entry.copyright ?? pkgMeta?.copyright;
  const resolvedSourcePath = entry.sourcePath ?? pkgMeta?.sourcePath;
  const resolvedSourceCommit = entry.sourceCommit ?? pkgMeta?.sourceCommit;
  const resolvedSourceUrl = entry.sourceUrl ?? pkgMeta?.sourceUrl;

  return {
    id,
    namespace: entry.namespace ?? "id",
    name: entry.name ?? id,
    title: entry.title ?? id,
    description: entry.description ?? "",
    version: entry.version ?? "0.1.0",
    kind,
    programKind,
    ...(entry.runtimeKind !== undefined ? { runtimeKind: entry.runtimeKind } : {}),
    ...(entry.previewRole ? { previewRole: entry.previewRole } : {}),
    ...(typeof entry.rocAppPlatform === "boolean" ? { rocAppPlatform: entry.rocAppPlatform } : {}),
    ...(entry.upstreamName ? { upstreamName: entry.upstreamName } : {}),
    ...(entry.compatibilityTier ? { compatibilityTier: entry.compatibilityTier } : {}),
    ...(entry.compatibilityScope ? { compatibilityScope: entry.compatibilityScope } : {}),
    ...(entry.consoleRoute ? { consoleRoute: entry.consoleRoute } : {}),
    ...(entry.machineTarget ? { machineTarget: entry.machineTarget } : {}),
    ...(entry.systemId ? { systemId: entry.systemId } : {}),
    ...(entry.profileId ? { profileId: entry.profileId } : {}),
    ...(entry.spdx ? { spdx: entry.spdx } : {}),
    ...(entry.licenseState ? { licenseState: entry.licenseState } : {}),
    ...(resolvedLicense ? { license: resolvedLicense } : {}),
    ...(resolvedLicenseFile ? { licenseFile: resolvedLicenseFile } : {}),
    ...(resolvedLicenseUrl ? { licenseUrl: resolvedLicenseUrl } : {}),
    ...(resolvedLicenseSource ? { licenseSource: resolvedLicenseSource } : {}),
    ...(resolvedAuthor ? { author: resolvedAuthor } : {}),
    ...(resolvedCopyright ? { copyright: resolvedCopyright } : {}),
    ...(resolvedSourcePath ? { sourcePath: resolvedSourcePath } : {}),
    ...(resolvedSourceCommit ? { sourceCommit: resolvedSourceCommit } : {}),
    ...(resolvedSourceUrl ? { sourceUrl: resolvedSourceUrl } : {}),
    ...(entry.upstreamUrl ? { upstreamUrl: entry.upstreamUrl } : {}),
    ...(entry.upstreamRevision ? { upstreamRevision: entry.upstreamRevision } : {}),
    ...(entry.vendorUrl ? { vendorUrl: entry.vendorUrl } : {}),
    ...(entry.vendorRevision ? { vendorRevision: entry.vendorRevision } : {}),
    ...(entry.cartridgeSha256 ? { cartridgeSha256: entry.cartridgeSha256 } : {}),
    ...(entry.cartridgeSlug ? { cartridgeSlug: entry.cartridgeSlug } : {}),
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
      selfReportedLookup,
      defaultFilter: "verified_tier",
      provenance: ["audited", "verified", "self_reported", "offline"],
      verificationTiers,
      boards,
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
  if (app.topics !== undefined) {
    check(Array.isArray(app.topics) && app.topics.length >= 1 && app.topics.length <= 8, "Invalid app.topics");
    for (const t of app.topics) {
      check(typeof t === "string" && isValidGenreSlug(t), "Invalid app.topics entry");
    }
    check(new Set(app.topics).size === app.topics.length, "Duplicate topic in app.topics");
  }
  if (app.tags !== undefined) {
    check(Array.isArray(app.tags) && app.tags.length >= 1 && app.tags.length <= 16, "Invalid app.tags");
    for (const t of app.tags) {
      check(typeof t === "string" && isValidGenreSlug(t) && !SEED_HOST_NOISE_TAGS.has(t), "Invalid app.tags entry");
    }
    check(new Set(app.tags).size === app.tags.length, "Duplicate tag in app.tags");
  }
  if (app.mechanics !== undefined) {
    check(Array.isArray(app.mechanics) && app.mechanics.length >= 1 && app.mechanics.length <= 16, "Invalid app.mechanics");
    for (const m of app.mechanics) {
      check(typeof m === "string" && isValidGenreSlug(m) && !SEED_HOST_NOISE_TAGS.has(m), "Invalid app.mechanics entry");
    }
    check(new Set(app.mechanics).size === app.mechanics.length, "Duplicate mechanic in app.mechanics");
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
  check(m && ALLOWED_LISTING_KINDS.includes(m.kind), "Choose app, platform, or cartridge");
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
    (isLeaderboardExcluded(m.id) ||
      isLeaderboardExcluded(m.cartridgeSlug) ||
      isPoolValueExcluded(name, { failClosedPercent: false })) &&
    (m.leaderboardSupport?.eligible === true ||
      m.leaderboardSupport?.supported === true ||
      m.leaderboardSupport?.excluded === false ||
      m.leaderboardSupport?.selfReportedLookup === true)
  ) {
    check(false, "Pool tables have no ranked leaderboard.");
  }
  const { primaryGenre, genres } = normalizeRegistrationGenres(m.primaryGenre, m.genres);
  let cartridgeMeta = null;
  let launchUrl;
  if (m.kind === "cartridge") {
    const systemId = text(m.systemId, 64, "systemId", true).trim();
    const sysDesc = defaultRegistry.get(systemId);
    check(Boolean(sysDesc), "Unknown cartridge systemId");
    const rawProfileId = text(m.profileId ?? "", 64, "profileId").trim();
    const profileId = rawProfileId || sysDesc.profileId;
    check(profileId === sysDesc.profileId, "profileId does not match registered system profile");
    const spdx = text(m.spdx, 128, "spdx", true).trim();
    const spdxCheck = checkSpdxPolicy(spdx);
    check(spdxCheck.ok, spdxCheck.ok ? "" : spdxCheck.reason);
    const licenseState = text(m.licenseState, 32, "licenseState", true).trim();
    check(ALLOWED_LICENSE_STATES.includes(licenseState), "Invalid licenseState");
    const upstreamUrl = validateCommitPinnedUrl(m.upstreamUrl, "upstreamUrl", false);
    const rawUpstreamRev = text(m.upstreamRevision ?? "", 64, "upstreamRevision").trim();
    if (upstreamUrl || rawUpstreamRev) {
      check(Boolean(upstreamUrl), "upstreamUrl is required when upstreamRevision is provided");
      check(HEX_40_RE.test(rawUpstreamRev), "upstreamRevision must be a 40-character lowercase hex commit SHA");
      const upstreamSha = extractGitHubCommitSha(upstreamUrl);
      if (upstreamSha) {
        check(upstreamSha === rawUpstreamRev, "upstreamUrl commit SHA does not match upstreamRevision");
      }
    }
    const vendorUrl = validateCommitPinnedUrl(m.vendorUrl, "vendorUrl", false);
    const rawVendorRev = text(m.vendorRevision ?? "", 64, "vendorRevision").trim();
    if (vendorUrl || rawVendorRev) {
      check(Boolean(vendorUrl), "vendorUrl is required when vendorRevision is provided");
      check(
        VENDORED_GITHUB_COMMIT_PIN_RE.test(vendorUrl),
        "vendorUrl must be a commit-SHA-pinned https://github.com/developing-today-vendored/<repo>/(tree|blob|commit)/<40-hex> URL",
      );
      check(HEX_40_RE.test(rawVendorRev), "vendorRevision must be a 40-character lowercase hex commit SHA");
      const vendorSha = extractGitHubCommitSha(vendorUrl);
      if (vendorSha) {
        check(vendorSha === rawVendorRev, "vendorUrl commit SHA does not match vendorRevision");
      }
    }
    const sourceUrl = validateCommitPinnedUrl(m.sourceUrl, "sourceUrl", false);
    const rawLicenseFile = text(m.licenseFile ?? "", 256, "licenseFile");
    let licenseFile = "";
    if (rawLicenseFile) {
      licenseFile = extractSafeLicenseFilePath(rawLicenseFile);
      check(Boolean(licenseFile), "Invalid licenseFile");
    }
    const expectedLicenseSha = rawUpstreamRev || rawVendorRev || "";
    const licenseUrl = validateCommitPinnedLicenseUrl(m.licenseUrl, "licenseUrl", false, expectedLicenseSha);
    const cartridgeSha256 = text(m.cartridgeSha256, 64, "cartridgeSha256", true).trim();
    check(HEX_64_RE.test(cartridgeSha256), "cartridgeSha256 must be a 64-character lowercase hex SHA-256");
    const slug = cartridgeSlug(name);
    const rawLaunch = text(m.launch ?? "", 1024, "launch").trim();
    launchUrl = rawLaunch ? url(rawLaunch, "launch") : cartridgeLaunchUrl(systemId, slug);
    cartridgeMeta = {
      systemId,
      profileId,
      spdx,
      licenseState,
      ...(sourceUrl ? { sourceUrl } : {}),
      ...(licenseFile ? { licenseFile } : {}),
      ...(licenseUrl ? { licenseUrl } : {}),
      ...(upstreamUrl ? { upstreamUrl } : {}),
      ...(rawUpstreamRev ? { upstreamRevision: rawUpstreamRev } : {}),
      ...(vendorUrl ? { vendorUrl } : {}),
      ...(rawVendorRev ? { vendorRevision: rawVendorRev } : {}),
      cartridgeSha256,
      cartridgeSlug: slug,
    };
  } else {
    launchUrl = url(m.launch, "launch");
    const rawSpdx = text(m.spdx ?? "", 128, "spdx").trim();
    const sourceUrl = validateCommitPinnedUrl(m.sourceUrl, "sourceUrl", false);
    const rawLicenseFile = text(m.licenseFile ?? "", 256, "licenseFile");
    let licenseFile = "";
    if (rawLicenseFile) {
      licenseFile = extractSafeLicenseFilePath(rawLicenseFile);
      check(Boolean(licenseFile), "Invalid licenseFile");
    }
    const licenseUrl = validateCommitPinnedLicenseUrl(m.licenseUrl, "licenseUrl", false);
    const extraMeta = {};
    if (rawSpdx) {
      const spdxCheck = checkSpdxPolicy(rawSpdx);
      check(spdxCheck.ok, spdxCheck.ok ? "" : spdxCheck.reason);
      extraMeta.spdx = rawSpdx;
    }
    if (sourceUrl) extraMeta.sourceUrl = sourceUrl;
    if (licenseFile) extraMeta.licenseFile = licenseFile;
    if (licenseUrl) extraMeta.licenseUrl = licenseUrl;
    if (Object.keys(extraMeta).length > 0) {
      cartridgeMeta = extraMeta;
    }
  }
  return {
    namespace:text(m.namespace,66,"namespace",true), name,
    title:text(m.title,100,"title").trim() || Array.from(name).slice(0,100).join(""),
    description:text(m.description,2000,"description",true), version:text(m.version,40,"version",true),
    kind:m.kind, primaryGenre, genres,
    ...(cartridgeMeta ?? {}),
    platforms:list("platforms"), required:list("required"), optional:list("optional"),
    degraded:text(m.degraded,500,"fallback"), audience:text(m.audience,200,"audience"),
    topology:m.topology, shards, capacity:number("capacity",1e9), tickRate:number("tickRate"),
    serverFps:number("serverFps"), minFps, recommendedFps,
    image:url(m.image,"image"), video:url(m.video,"video"), launch:launchUrl,
    pages:pages.map(p=>({title:text(p?.title,60,"page title",true),markdown:text(p?.markdown,5000,"Markdown",true)}))
  };
}

function buildR2PackageProvenanceGraph({ releaseId = null, filename, sha256, size, listing, provenance }) {
  const normalizedSource = Array.isArray(provenance.sourceFiles) && provenance.sourceFiles.length > 0
    ? normalizeSourceFiles(provenance.sourceFiles)
    : null;
  const licenses = normalizeLicenseInputs({
    spdx: provenance.spdx,
    spdxIds: provenance.spdxIds,
    licenseFiles: provenance.licenseFiles,
    previousLicenseFiles: provenance.previousLicenseFiles,
  });
  const repoCommit = normalizeRepoCommitInputs({
    repo: provenance.repo,
    githubRepo: provenance.githubRepo,
    dtRepo: provenance.dtRepo,
    commit: provenance.commit,
    upstreamUrl: listing?.upstreamUrl ?? null,
    upstreamRevision: listing?.upstreamRevision ?? null,
  });
  const artifactRecord = {
    ...(releaseId ? { id: releaseId } : {}),
    filename,
    sha256,
    size,
  };
  try {
    const graph = buildProvenanceGraph({
      artifact: {
        schema: "id.r2-package-artifact/v1",
        record: artifactRecord,
      },
      sourceBundle: normalizedSource
        ? {
            targetKind: listing?.kind === "cartridge" ? "cartridge" : "roc",
            systemId: listing?.systemId ?? null,
            entry: provenance.sourceEntry ?? normalizedSource[0].path,
            files: normalizedSource.map((f) => ({ path: f.path, bytes: f.bytes })),
          }
        : null,
      spdxExpression: licenses.spdxExpression,
      spdxIds: licenses.spdxIds,
      licenseFiles: licenses.licenseFiles,
      previousLicenseFiles: licenses.previousLicenseFiles,
      repo: repoCommit.repo,
      githubRepo: repoCommit.githubRepo,
      dtRepo: repoCommit.dtRepo,
      commit: repoCommit.commit,
    });
    return {
      graphPack: graph.packBytes,
      graphIds: graph.ids,
      graphObjects: graph.objects,
      graphBlobs: graph.blobs,
    };
  } catch (err) {
    throw Object.assign(new Error(err instanceof Error ? err.message : String(err)), {
      status: err?.status || 400,
    });
  }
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
  check(!actor.guest || c.op === "download" || c.op === "open" || c.op === "guest_play", "Sign in to change the catalog.", 403);
  if (c.op !== "publish" && c.op !== "prepare") return c;
  const hasSourceFiles = Array.isArray(c.sourceFiles) && c.sourceFiles.length > 0;
  const hasProvenance = Boolean(
    hasSourceFiles ||
    (Array.isArray(c.licenseFiles) && c.licenseFiles.length > 0) ||
    (Array.isArray(c.previousLicenseFiles) && c.previousLicenseFiles.length > 0) ||
    (typeof c.spdx === "string" && c.spdx.trim()) ||
    (Array.isArray(c.spdxIds) && c.spdxIds.length > 0) ||
    c.repo || c.githubRepo || c.dtRepo || c.commit,
  );
  if (c.op === "prepare") {
    const filename = text(c.filename,180,"filename",true);
    check(!/[/\\\x00-\x1f\x7f]/.test(filename) && !/^\.+$/.test(filename), "Invalid filename");
    const listing = manifest(c.listing);
    if (listing.kind === "cartridge") {
      check(
        typeof c.sha256 === "string" && c.sha256 === listing.cartridgeSha256,
        "cartridgeSha256 does not match uploaded bytes",
      );
    }
    const prepared = { op: c.op, listing, filename, size: c.size, sha256: c.sha256 };
    if (hasProvenance) {
      const provenance = {
        sourceFiles: hasSourceFiles ? c.sourceFiles : null,
        sourceEntry: c.sourceEntry ?? c.entry ?? null,
        licenseFiles: c.licenseFiles ?? [],
        previousLicenseFiles: c.previousLicenseFiles ?? [],
        spdx: c.spdx ?? listing.spdx ?? null,
        spdxIds: c.spdxIds ?? [],
        repo: c.repo ?? null,
        githubRepo: c.githubRepo ?? null,
        dtRepo: c.dtRepo ?? null,
        commit: c.commit ?? null,
      };
      // Validate provenance inputs strictly before reserving an R2 upload slot.
      buildR2PackageProvenanceGraph({
        filename,
        sha256: typeof c.sha256 === "string" ? c.sha256 : "",
        size: Number.isSafeInteger(c.size) ? c.size : 0,
        listing,
        provenance,
      });
      if (!listing.licenseUrl) {
        const derivedLicenseUrl = deriveCommitPinnedLicenseUrl({
          ...listing,
          licenseFiles: provenance.licenseFiles,
          repo: provenance.repo,
          commit: provenance.commit,
        });
        if (derivedLicenseUrl) listing.licenseUrl = derivedLicenseUrl;
      }
      prepared.provenance = provenance;
    }
    return prepared;
  }
  if (typeof c.base64 !== "string" && hasSourceFiles) {
    // Defer source compilation until after checkTokenScope(actor, command.op) in storeResponse.
    return { op: c.op, needsSourceCompile: true, rawPublish: c };
  }
  const filename = text(c.filename,180,"filename",true);
  check(!/[/\\\x00-\x1f\x7f]/.test(filename) && !/^\.+$/.test(filename), "Invalid filename");
  let raw;
  try { if (typeof c.base64 === "string") raw = atob(c.base64); } catch {}
  check(raw?.length && raw.length <= 1048576,"Choose a file up to 1 MiB");
  const bytes = Uint8Array.from(raw,x=>x.charCodeAt(0)).buffer;
  const listing = manifest(c.listing);
  const sha256 = await digest(bytes);
  if (listing.kind === "cartridge") {
    check(sha256 === listing.cartridgeSha256, "cartridgeSha256 does not match uploaded bytes");
  }
  const parsed = { op: c.op, listing, filename, bytes, sha256 };
  if (hasProvenance) {
    parsed.provenance = {
      compiled: null,
      sourceFiles: hasSourceFiles ? c.sourceFiles : null,
      sourceEntry: c.sourceEntry ?? c.entry ?? null,
      licenseFiles: c.licenseFiles ?? [],
      previousLicenseFiles: c.previousLicenseFiles ?? [],
      spdx: c.spdx ?? listing.spdx ?? null,
      spdxIds: c.spdxIds ?? [],
      repo: c.repo ?? null,
      githubRepo: c.githubRepo ?? null,
      dtRepo: c.dtRepo ?? null,
      commit: c.commit ?? null,
    };
    if (!listing.licenseUrl) {
      const derivedLicenseUrl = deriveCommitPinnedLicenseUrl({
        ...listing,
        licenseFiles: parsed.provenance.licenseFiles,
        repo: parsed.provenance.repo,
        commit: parsed.provenance.commit,
      });
      if (derivedLicenseUrl) listing.licenseUrl = derivedLicenseUrl;
    }
  }
  return parsed;
}

function checkTokenScope(actor, op) {
  if (!actor?.apiToken) return;
  const scopes = actor.scopes ?? [];
  const required = op === "GET" || op === "releases" || op === "download"
    ? "read"
    : op === "PUT" || op === "prepare" || op === "publish" || op === "compile_source"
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
  const catalog = storeCatalog(storage);
  const tokenHash = await digest(new TextEncoder().encode(match[1]));
  const verified = catalog.verifyToken(tokenHash);
  if (!verified) throw Object.assign(new Error("Invalid or revoked publisher token."), { status: 401 });
  return verified;
}

// Schema setup and seed indexing belong to the Durable Object lifetime.
// The authenticated actor and request bindings remain request-local.
const catalogs = new WeakMap();
// Private policy is a property of the binding. Do not mutate a shared
// public Catalog handle even if a caller reuses a test storage object.
const privateCatalogs = new WeakMap();
const publicCatalogs = new WeakMap();
function pagedStoreCatalog(storage, privatePages) {
  const handles = privatePages ? privateCatalogs : publicCatalogs;
  let catalog = handles.get(storage);
  if (!catalog) {
    catalog = new Catalog(storage.sql, seeds);
    storage.transactionSync(() => catalog.enableStorePages(!privatePages));
    handles.set(storage, catalog);
  }
  return catalog;
}

// The connected host sees the same committed publication revisions as
// downloads and moderation. Never retain a request or actor in this cache.
export function storeCatalog(storage) {
  let catalog = catalogs.get(storage);
  if (!catalog) {
    catalog = new Catalog(storage.sql, seeds);
    catalogs.set(storage, catalog);
  }
  return catalog;
}

const replayRefreshes = new WeakSet();
const REPLAY_COUNTS_TTL = 5 * 60_000;

export async function storeResponse(request, storage, actor, assets, bucket, options = {}) {
  const headers = {"cache-control":"private, no-store","x-content-type-options":"nosniff",
    "content-security-policy":"default-src 'none'; sandbox"};
  try {
    check(actor?.id,"Sign in to open the store",403);
    const privatePages = options.privatePages === true;
    check(!privatePages || !actor.guest, "Private membership required.", 403);
    const catalog = pagedStoreCatalog(storage, privatePages);
    if (!actor.guest && !actor.apiToken) {
      headers[privatePages ? "x-private-publication-allowances" : "x-launchpad-publication-allowances"] = "1";
    }
    if (request.method === "PUT") {
      checkTokenScope(actor, "PUT");
      let committedCommand = null;
      const result = await putPackage(request, catalog, storage, actor, bucket, {
        onCommitted: (_res, cmd) => { committedCommand = cmd; },
      });
      let provenanceOut = null;
      if (committedCommand?.provenance && result?.id) {
        const graphResult = buildR2PackageProvenanceGraph({
          releaseId: result.id,
          filename: committedCommand.filename,
          sha256: committedCommand.sha256,
          size: committedCommand.size,
          listing: committedCommand.listing,
          provenance: committedCommand.provenance,
        });
        const persisted = await persistSourceCompileGraph(
          options?.graph ?? null,
          options?.graphBlobs ?? null,
          graphResult,
          { actor: actor.id, createPackRoot: true },
        );
        provenanceOut = {
          graphIds: graphResult.graphIds,
          graphPersisted: Boolean(persisted?.persisted),
          ...(persisted?.root ? { graphPackRoot: persisted.root } : {}),
        };
      }
      if (committedCommand?.listing?.kind === "cartridge" && result?.id) {
        const hydrated = hydrateCartridgeListing({ ...committedCommand.listing, id: result.id });
        const extra = hydrated.licenseUrl ? { launch: hydrated.launch, licenseUrl: hydrated.licenseUrl } : { launch: hydrated.launch };
        return Response.json(
          provenanceOut
            ? { ...result, ...extra, provenance: provenanceOut }
            : { ...result, ...extra },
          { headers },
        );
      }
      return Response.json(
        provenanceOut ? { ...result, provenance: provenanceOut } : result,
        { headers },
      );
    }
    if (request.method === "GET") {
      checkTokenScope(actor, "GET");
      const nowFn = typeof options?.now === "function" ? options.now : Date.now;
      const replayTtlMs = Number.isFinite(options?.replayTtlMs) ? options.replayTtlMs : REPLAY_COUNTS_TTL;
      if (options?.graph && catalog.replayCountsStale(nowFn(), replayTtlMs) && !replayRefreshes.has(storage)) {
        replayRefreshes.add(storage);
        const refreshTask = Promise.resolve()
          .then(() => publicReplayCounts(options.graph))
          .then((counts) => {
            storage.transactionSync(() => catalog.setReplayCounts(counts, nowFn()));
          })
          .catch(() => {})
          .finally(() => {
            replayRefreshes.delete(storage);
          });
        if (typeof options?.waitUntil === "function") options.waitUntil(refreshTask);
      }
      const reqUrl = new URL(request.url);
      if (reqUrl.searchParams.has("page")) {
        const params = reqUrl.searchParams;
        const keys = new Set(["page", "q", "category", "genre", "kind", "systemId", "cursor", "limit"]);
        check(params.get("page") === "1" && [...params.keys()].every(key =>
          keys.has(key) && params.getAll(key).length === 1), "Invalid catalog page.");
        const query = Object.fromEntries(params);
        if (params.has("limit")) {
          check(/^[1-9][0-9]?$/.test(query.limit), "Invalid catalog page limit.");
          query.limit = Number(query.limit);
        }
        const page = storage.transactionSync(() => catalog.page(actor, query, nowFn()));
        const hydratedPage = Array.isArray(page?.listings)
          ? { ...page, listings: page.listings.map(hydrateCartridgeListing) }
          : page;
        return Response.json({ ...hydratedPage, maxPackageBytes: bucket ? MAX_PACKAGE : 1048576 }, {headers});
      }
      const params = reqUrl.searchParams;
      const keys = ["q", "category", "genre", "kind", "systemId", "cursor", "mode", "publisher", "id", "alias", "name", "namespace"];
      if (privatePages || params.get("discovery") === "1" || keys.some(key => params.has(key))) {
        check(keys.every(key => params.getAll(key).length <= 1) &&
          (params.get("cursor")?.length ?? 0) <= 8192, "Invalid catalog window.");
        const query = Object.fromEntries(keys.filter(key => params.has(key)).map(key => [key, params.get(key)]));
        const snapshot = storage.transactionSync(() => catalog.storeWindow(actor, query, nowFn()));
        if (params.get("discovery") === "1") {
          check(snapshot.window.mode === "catalog", "Discovery requires the visible catalog.");
          const host = params.get("host") ?? undefined;
          const landing = !query.cursor && !query.genre && !query.category && !query.q && !query.kind && !query.systemId;
          const discovery = discoverCatalog({
            listings: snapshot.listings, host, includeFixtures: landing, includeWorldOnly: landing,
          });
          return Response.json({
            ...discovery, window: snapshot.window, appCountScope: "Discovery records returned on this page",
          }, { headers });
        }
        return Response.json({
          ...snapshot, listings: snapshot.listings.map(hydrateCartridgeListing),
          maxPackageBytes: bucket ? MAX_PACKAGE : 1048576,
        }, { headers });
      }
      if (reqUrl.searchParams.get("placements") === "1") {
        const includeOverlay = reqUrl.searchParams.get("overlay") === "1";
        return Response.json(catalog.listPlacements({ includeOverlay }), { headers });
      }
      if (reqUrl.searchParams.has("cabinet_history") || reqUrl.searchParams.has("cabinetHistory")) {
        const id = reqUrl.searchParams.get("cabinet_history") ?? reqUrl.searchParams.get("cabinetHistory") ?? "";
        check(id.length > 0 && id.length <= 256, "Invalid listing ID.");
        const limitRaw = reqUrl.searchParams.get("limit");
        let limit = 200;
        if (limitRaw !== null) {
          check(/^[1-9][0-9]{0,2}$/.test(limitRaw), "Invalid history limit.");
          limit = Number(limitRaw);
        }
        return Response.json(catalog.cabinetHistory(id, { limit }), { headers });
      }
      if (reqUrl.searchParams.get("arcade_layout") === "1") {
        return Response.json(catalog.getArcadeLayout(), { headers });
      }
      const maxPackageBytes = bucket ? MAX_PACKAGE : 1048576;
      // Only the unfiltered public landing can reuse its visible projection.
      let body = catalog.responseBody(actor, maxPackageBytes, nowFn());
      if (body.includes('"kind":"cartridge"')) {
        const parsed = JSON.parse(body);
        parsed.listings = parsed.listings.map(hydrateCartridgeListing);
        body = JSON.stringify(parsed);
      }
      return new Response(body, {
        headers:{...headers, "content-type":"application/json"},
      });
    }
    let command = await parse(request, actor);
    checkTokenScope(actor, command.op);
    if (command.op === "publisher_grants") {
      return Response.json(catalog.publisherGrants(actor, command.cursor), { headers });
    }
    if (command.op === "publish" && command.needsSourceCompile) {
      const c = command.rawPublish;
      const targetKind = c.listing?.kind === "cartridge" ? "cartridge" : (c.targetKind || "roc");
      const compiledResult = await compileSource({
        targetKind,
        systemId: c.listing?.systemId ?? c.systemId,
        profile: c.profile,
        files: c.sourceFiles,
        entry: c.sourceEntry ?? c.entry,
        spdx: c.spdx ?? c.listing?.spdx,
        spdxIds: c.spdxIds,
        licenseFiles: c.licenseFiles,
        previousLicenseFiles: c.previousLicenseFiles,
        repo: c.repo,
        githubRepo: c.githubRepo,
        dtRepo: c.dtRepo,
        commit: c.commit,
        buildProof: c.buildProof,
        service: options?.compileService ?? null,
        options: c.compileOptions,
      });
      check(
        compiledResult.ok && compiledResult.artifactBytes instanceof Uint8Array &&
        compiledResult.artifactBytes.byteLength > 0 && compiledResult.artifactBytes.byteLength <= 1048576,
        compiledResult.status === "isolated-build-required"
          ? "Source compilation requires a signed isolated build proof"
          : "Source compilation did not produce a valid release up to 1 MiB",
      );
      const rawName = (typeof c.filename === "string" && c.filename.trim())
        ? c.filename
        : (compiledResult.artifactFilename || "release.bin");
      const filename = text(rawName, 180, "filename", true);
      check(!/[/\\\x00-\x1f\x7f]/.test(filename) && !/^\.+$/.test(filename), "Invalid filename");
      const u8 = compiledResult.artifactBytes;
      const bytes = u8.buffer.slice(u8.byteOffset, u8.byteOffset + u8.byteLength);
      const sha256 = compiledResult.artifactSha256;
      const rawListing = c.listing && typeof c.listing === "object" ? { ...c.listing } : c.listing;
      if (rawListing && rawListing.kind === "cartridge" && !rawListing.cartridgeSha256) {
        rawListing.cartridgeSha256 = sha256;
      }
      const listing = manifest(rawListing);
      if (listing.kind === "cartridge") {
        check(sha256 === listing.cartridgeSha256, "cartridgeSha256 does not match uploaded bytes");
      }
      if (!listing.licenseUrl) {
        const derivedLicenseUrl = deriveCommitPinnedLicenseUrl({
          ...listing,
          licenseFiles: c.licenseFiles ?? [],
          repo: c.repo ?? null,
          commit: c.commit ?? null,
        });
        if (derivedLicenseUrl) listing.licenseUrl = derivedLicenseUrl;
      }
      command = {
        op: c.op,
        listing,
        filename,
        bytes,
        sha256,
        provenance: {
          compiled: compiledResult,
          sourceFiles: c.sourceFiles,
          sourceEntry: c.sourceEntry ?? c.entry ?? null,
          licenseFiles: c.licenseFiles ?? [],
          previousLicenseFiles: c.previousLicenseFiles ?? [],
          spdx: c.spdx ?? listing.spdx ?? null,
          spdxIds: c.spdxIds ?? [],
          repo: c.repo ?? null,
          githubRepo: c.githubRepo ?? null,
          dtRepo: c.dtRepo ?? null,
          commit: c.commit ?? null,
        },
      };
    }
    if (command.op === "allowance" || command.op === "set_allowance") {
      const result = storage.transactionSync(() => catalog.publicationAllowance(actor, command));
      return Response.json(result, { headers });
    }
    if (command.op === "open") {
      if (typeof options?.admitOpen === "function") {
        const bucketKey = request.headers.get("x-catalog-bucket") || actor.id;
        check(options.admitOpen(bucketKey), "Take a short break and try again in a minute.", 429);
      }
      const openOpts = command.guestPlayMs != null || command.guest_play_ms != null
        ? { guestPlayMs: command.guestPlayMs ?? command.guest_play_ms }
        : undefined;
      const result = storage.transactionSync(() => catalog.open(command.id, openOpts));
      return Response.json(result, { headers });
    }
    if (command.op === "guest_play") {
      if (typeof options?.admitOpen === "function") {
        const bucketKey = request.headers.get("x-catalog-bucket") || actor.id;
        check(options.admitOpen(bucketKey), "Take a short break and try again in a minute.", 429);
      }
      const result = storage.transactionSync(() =>
        catalog.recordGuestPlay(command.id, command.guestPlayMs ?? command.guest_play_ms),
      );
      return Response.json(result, { headers });
    }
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
      let item;
      try {
        item = storage.transactionSync(()=>catalog.download(command.id, ref?.token, ref?.revision));
      } catch (error) {
        // A withdrawal or superseding publication may have committed during R2 I/O.
        if (stream) await stream.cancel().catch(() => {});
        throw error;
      }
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
    if (command.op === "compile_source") {
      const compiled = await compileSource({
        targetKind: command.targetKind,
        systemId: command.systemId,
        profile: command.profile,
        files: command.files,
        entry: command.entry,
        spdx: command.spdx,
        spdxIds: command.spdxIds,
        licenseFiles: command.licenseFiles,
        previousLicenseFiles: command.previousLicenseFiles,
        repo: command.repo,
        githubRepo: command.githubRepo,
        dtRepo: command.dtRepo,
        commit: command.commit,
        buildProof: command.buildProof,
        service: options?.compileService ?? null,
        appId: command.appId,
        options: command.options,
      });
      const persisted = await persistSourceCompileGraph(
        options?.graph ?? null,
        options?.graphBlobs ?? null,
        compiled,
        { actor: actor.id, createPackRoot: true },
      );
      return Response.json({
        ok: compiled.ok,
        status: compiled.status,
        compilerMode: compiled.compilerMode,
        targetKind: compiled.targetKind,
        ...(compiled.systemId ? { systemId: compiled.systemId } : {}),
        ...(compiled.profile ? { profile: compiled.profile } : {}),
        ...(compiled.artifactSha256 ? {
          artifactSha256: compiled.artifactSha256,
          artifactBase64: compiled.artifactBase64,
          artifactFilename: compiled.artifactFilename,
          artifactSize: compiled.artifactSize,
        } : {}),
        ...(compiled.buildPlan ? { buildPlan: compiled.buildPlan } : {}),
        ...(compiled.graphPack instanceof Uint8Array ? { graphPack: encodeBase64(compiled.graphPack) } : {}),
        graphIds: compiled.graphIds,
        graphPersisted: Boolean(persisted?.persisted),
        ...(persisted?.persisted ? {
          graphStats: {
            root: persisted.root ?? null,
            objectCount: persisted.objectCount ?? compiled.graphObjects.size,
            uniqueBlobs: persisted.uniqueBlobs ?? compiled.graphBlobs.size,
            dedupedBlobs: persisted.dedupedBlobs ?? 0,
          },
        } : {}),
      }, { headers });
    }
    let publishGraphResult = null;
    if (command.op === "publish" && command.provenance) {
      const prov = command.provenance;
      publishGraphResult = prov.compiled ?? buildPublishProvenanceGraph({
        artifactBytes: new Uint8Array(command.bytes),
        artifactLabel: command.filename || "id.artifact/v1",
        sourceFiles: prov.sourceFiles,
        sourceEntry: prov.sourceEntry,
        targetKind: command.listing?.kind === "cartridge" ? "cartridge" : "roc",
        systemId: command.listing?.systemId ?? null,
        spdx: prov.spdx,
        spdxIds: prov.spdxIds,
        licenseFiles: prov.licenseFiles,
        previousLicenseFiles: prov.previousLicenseFiles,
        repo: prov.repo,
        githubRepo: prov.githubRepo,
        dtRepo: prov.dtRepo,
        commit: prov.commit,
        upstreamUrl: command.listing?.upstreamUrl ?? null,
        upstreamRevision: command.listing?.upstreamRevision ?? null,
      });
    }
    if (command.op === "publish" && bucket) await scheduleSweep(storage);
    const result = storage.transactionSync(()=>catalog.write(actor,command));
    if (command.op === "publish") await collectRetired(catalog, bucket);
    let provenanceOut = null;
    if (command.op === "publish" && publishGraphResult) {
      const persisted = await persistSourceCompileGraph(
        options?.graph ?? null,
        options?.graphBlobs ?? null,
        publishGraphResult,
        { actor: actor.id, createPackRoot: true },
      );
      provenanceOut = {
        graphIds: publishGraphResult.graphIds,
        graphPersisted: Boolean(persisted?.persisted),
        ...(persisted?.root ? { graphPackRoot: persisted.root } : {}),
      };
    }
    if (command.op === "publish" && command.listing?.kind === "cartridge" && result?.id) {
      const hydrated = hydrateCartridgeListing({ ...command.listing, id: result.id });
      const extra = hydrated.licenseUrl ? { launch: hydrated.launch, licenseUrl: hydrated.licenseUrl } : { launch: hydrated.launch };
      return Response.json(
        provenanceOut
          ? { ...result, ...extra, provenance: provenanceOut }
          : { ...result, ...extra },
        { headers },
      );
    }
    return Response.json(
      provenanceOut ? { ...result, provenance: provenanceOut } : result,
      { headers },
    );
  } catch(error) {
    const status = error.status || 500;
    if (status >= 500) console.error("Launchpad request failed",error.message);
    return Response.json({error:status >= 500 ? "Store unavailable" : error.message},{headers,status});
  }
}

// ============================================================================
// M3 Unified Search Endpoints: /try/store/api/semantic & /try/store/api/atlas
// ============================================================================

export const SEMANTIC_EMBED_MODEL = "@cf/baai/bge-small-en-v1.5";
const SEMANTIC_BATCH_SIZE = 50;
const SEMANTIC_DEFAULT_LIMIT = 20;
const SEMANTIC_MAX_LIMIT = 50;
const ATLAS_USER_RE = /^[A-Za-z0-9._:-]{1,128}$/;
const GUEST_ACTOR_ID = "u-" + "0".repeat(64);
const ATLAS_MAX_RESPONSE_BYTES = 512 * 1024;
const ATLAS_MAX_REQ_BYTES = 8192;
const ATLAS_DEFAULT_TIMEOUT_MS = 12000;

const semanticVectorCache = new Map();

export function resetSemanticVectorCache() {
  semanticVectorCache.clear();
}

export function semanticDocText(listing) {
  if (!listing || typeof listing !== "object") return "";
  const list = (v) => (Array.isArray(v) ? v.map((x) => String(x ?? "").trim()).filter(Boolean) : []);
  const parts = [
    String(listing.title ?? "").trim(),
    String(listing.description ?? "").trim(),
    String(listing.category ?? "").trim(),
    String(listing.primaryGenre ?? listing.primary_genre ?? "").trim(),
    ...list(listing.genres),
    ...list(listing.tags),
    ...list(listing.topics),
    ...list(listing.mechanics),
    String(listing.playStyle ?? listing.play_style ?? "").trim(),
    String(listing.audience ?? "").trim(),
  ].filter(Boolean);
  return parts.join(" · ");
}

function normalizeUnitVector(raw) {
  if (!Array.isArray(raw) && !(raw instanceof Float32Array) && !(raw instanceof Float64Array)) return null;
  if (raw.length === 0) return null;
  const vec = new Float32Array(raw.length);
  let sumSq = 0;
  for (let i = 0; i < raw.length; i++) {
    const v = Number(raw[i]);
    if (!Number.isFinite(v)) return null;
    vec[i] = v;
    sumSq += v * v;
  }
  if (!(sumSq > 0)) return null;
  const invNorm = 1 / Math.sqrt(sumSq);
  for (let i = 0; i < vec.length; i++) vec[i] *= invNorm;
  return vec;
}

export function cosineSimilarity(a, b) {
  if (!a || !b || a.length === 0 || a.length !== b.length) return 0;
  let dot = 0;
  for (let i = 0; i < a.length; i++) dot += a[i] * b[i];
  if (!Number.isFinite(dot)) return 0;
  return Math.max(-1, Math.min(1, dot));
}

function clampInt(raw, fallback, min, max) {
  if (typeof raw !== "number" && typeof raw !== "string") return fallback;
  if (typeof raw === "string" && raw.trim() === "") return fallback;
  const n = Number(raw);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(min, Math.min(max, Math.floor(n)));
}

function filterPublicListings(items) {
  const seen = new Set();
  const out = [];
  for (const item of Array.isArray(items) ? items : []) {
    if (
      !item ||
      typeof item !== "object" ||
      typeof item.id !== "string" ||
      item.id.length === 0 ||
      seen.has(item.id) ||
      item.hidden ||
      item.private ||
      (typeof item.visibility === "string" && item.visibility.trim().toLowerCase() === "private")
    ) {
      continue;
    }
    seen.add(item.id);
    out.push(item);
  }
  return out;
}

function isValidHttpsDoorUrl(raw) {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (!trimmed || /[\u0000-\u001f\u007f]/.test(trimmed)) return null;
  let parsed;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:" || parsed.username || parsed.password || parsed.search || parsed.hash) {
    return null;
  }
  return parsed.origin + parsed.pathname.replace(/\/+$/, "");
}

function isValidSecretToken(raw) {
  return typeof raw === "string" && raw.trim().length > 0 && !/[\u0000-\u001f\u007f]/.test(raw);
}

function sanitizeAtlasUrl(raw) {
  if (typeof raw !== "string") return "";
  const trimmed = raw.trim();
  if (!trimmed || /[\u0000-\u001f\u007f]/.test(trimmed)) return "";
  if (trimmed.startsWith("/")) {
    if (trimmed.startsWith("//") || trimmed.includes("\\")) return "";
    try {
      const resolved = new URL(trimmed, "https://same-origin.invalid");
      if (resolved.origin !== "https://same-origin.invalid") return "";
      return trimmed;
    } catch {
      return "";
    }
  }
  try {
    const parsed = new URL(trimmed);
    if ((parsed.protocol === "https:" || parsed.protocol === "http:") && !parsed.username && !parsed.password) {
      return parsed.href;
    }
  } catch {}
  return "";
}

const atlasUtf8Encoder = new TextEncoder();

async function readUtf8Limited(source, maxBytes) {
  const reader = source?.body?.getReader?.();
  if (reader) {
    let size = 0;
    let text = "";
    const decoder = new TextDecoder();
    try {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        const chunk = value instanceof Uint8Array ? value : new Uint8Array(value);
        size += chunk.byteLength;
        if (size > maxBytes) {
          try { await reader.cancel(); } catch {}
          return { tooLarge: true, text: "" };
        }
        text += decoder.decode(chunk, { stream: true });
      }
      text += decoder.decode();
      return { tooLarge: false, text };
    } finally {
      try { reader.releaseLock?.(); } catch {}
    }
  }
  const text = typeof source?.text === "function" ? await source.text() : "";
  if (atlasUtf8Encoder.encode(text).byteLength > maxBytes) {
    return { tooLarge: true, text: "" };
  }
  return { tooLarge: false, text };
}

/**
 * GET /try/store/api/semantic?q=...&limit=N
 * Computes cosine similarity over cached Workers AI embeddings for public catalog listings only.
 * Fails closed with 503 { results: [], unavailable: true } when env.AI is unconfigured or errors.
 */
export async function semanticSearchResponse(request, env, options = {}) {
  const noStoreHeaders = {
    "cache-control": "no-store",
    "x-content-type-options": "nosniff",
  };
  const publicHeaders = {
    "cache-control": "public, max-age=300, stale-while-revalidate=86400",
    "x-content-type-options": "nosniff",
  };

  if (request.method !== "GET" && request.method !== "HEAD") {
    return Response.json({ error: "Method not allowed" }, { status: 405, headers: noStoreHeaders });
  }

  const reqUrl = new URL(request.url);
  const query = String(reqUrl.searchParams.get("q") ?? "").trim().slice(0, 512);
  const rawLimit = reqUrl.searchParams.get("limit") || reqUrl.searchParams.get("k");
  const limit = clampInt(rawLimit, SEMANTIC_DEFAULT_LIMIT, 1, SEMANTIC_MAX_LIMIT);

  if (!query) {
    if (request.method === "HEAD") {
      return new Response(null, { status: 200, headers: { ...publicHeaders, "content-type": "application/json" } });
    }
    return Response.json({ results: [] }, { status: 200, headers: publicHeaders });
  }

  if (!env?.AI || typeof env.AI.run !== "function") {
    return Response.json({ results: [], unavailable: true }, { status: 503, headers: noStoreHeaders });
  }

  const model = options.model || SEMANTIC_EMBED_MODEL;
  const cache = options.vectorCache instanceof Map ? options.vectorCache : semanticVectorCache;

  try {
    const publicListings = filterPublicListings(options.listings ?? seeds);
    if (publicListings.length === 0) {
      if (request.method === "HEAD") {
        return new Response(null, { status: 200, headers: { ...publicHeaders, "content-type": "application/json" } });
      }
      return Response.json({ results: [], model }, { status: 200, headers: publicHeaders });
    }
    const encoder = new TextEncoder();
    const docSpecs = await Promise.all(
      publicListings.map(async (listing) => {
        const text = semanticDocText(listing) || listing.id;
        const contentHash = await digest(encoder.encode(`${model}\n${text}`));
        return {
          id: listing.id,
          text,
          cacheKey: `${model}:${listing.id}:${contentHash}`,
        };
      }),
    );

    // Optional R2 persistence layer for warm cross-isolate vector hydration (best-effort, never fails request).
    const r2 = options.r2Cache ?? env?.GRAPH_BLOBS ?? null;
    const missingInitial = docSpecs.filter((d) => !cache.has(d.cacheKey));
    let corpusKey = "";
    if (missingInitial.length > 0 && r2 && typeof r2.get === "function") {
      try {
        const corpusDigest = await digest(encoder.encode(docSpecs.map((d) => d.cacheKey).join("\n")));
        corpusKey = `semantic-vectors/v1/${corpusDigest}.json`;
        const obj = await r2.get(corpusKey);
        if (obj && typeof obj.json === "function") {
          const saved = await obj.json();
          if (saved && typeof saved === "object") {
            for (const spec of missingInitial) {
              const vec = normalizeUnitVector(saved[spec.cacheKey]);
              if (vec) cache.set(spec.cacheKey, vec);
            }
          }
        }
      } catch {
        // Ignore R2 read failures and compute via Workers AI below.
      }
    }

    const toEmbed = docSpecs.filter((d) => !cache.has(d.cacheKey));
    let newlyEmbedded = false;
    for (let i = 0; i < toEmbed.length; i += SEMANTIC_BATCH_SIZE) {
      const batch = toEmbed.slice(i, i + SEMANTIC_BATCH_SIZE);
      const aiOut = await env.AI.run(model, { text: batch.map((b) => b.text) });
      const vectors = aiOut?.data;
      if (!Array.isArray(vectors) || vectors.length !== batch.length) {
        return Response.json({ results: [], unavailable: true }, { status: 503, headers: noStoreHeaders });
      }
      for (let j = 0; j < batch.length; j++) {
        const unit = normalizeUnitVector(vectors[j]);
        if (!unit) {
          return Response.json({ results: [], unavailable: true }, { status: 503, headers: noStoreHeaders });
        }
        cache.set(batch[j].cacheKey, unit);
        newlyEmbedded = true;
      }
    }

    if (newlyEmbedded && corpusKey && r2 && typeof r2.put === "function") {
      const persist = async () => {
        try {
          const payload = {};
          for (const spec of docSpecs) {
            const vec = cache.get(spec.cacheKey);
            if (vec) payload[spec.cacheKey] = Array.from(vec);
          }
          await r2.put(corpusKey, JSON.stringify(payload), {
            httpMetadata: { contentType: "application/json" },
          });
        } catch {
          // Best-effort cache write only.
        }
      };
      if (options.ctx && typeof options.ctx.waitUntil === "function") {
        options.ctx.waitUntil(persist());
      } else {
        await persist();
      }
    }

    const queryOut = await env.AI.run(model, { text: [query] });
    const queryVec = normalizeUnitVector(queryOut?.data?.[0]);
    if (!queryVec) {
      return Response.json({ results: [], unavailable: true }, { status: 503, headers: noStoreHeaders });
    }

    const scored = [];
    for (const spec of docSpecs) {
      const docVec = cache.get(spec.cacheKey);
      if (!docVec || docVec.length !== queryVec.length) continue;
      const score = cosineSimilarity(queryVec, docVec);
      if (Number.isFinite(score)) {
        scored.push({
          id: spec.id,
          score: Math.round(score * 1e6) / 1e6,
        });
      }
    }

    scored.sort((a, b) => b.score - a.score || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
    const results = scored.slice(0, limit);
    if (request.method === "HEAD") {
      return new Response(null, { status: 200, headers: { ...publicHeaders, "content-type": "application/json" } });
    }
    return Response.json({ results, model }, { status: 200, headers: publicHeaders });
  } catch {
    return Response.json({ results: [], unavailable: true }, { status: 503, headers: noStoreHeaders });
  }
}

// Select one trusted server transport before sending anything. Never retry
// a bound request (including its credential and query) over the network.
function atlasDoorTransport(env, options) {
  const service = env?.PM_SEARCH_DOOR_SVC;
  if (service !== undefined) {
    if (typeof service?.fetch !== "function") return null;
    return (init) => service.fetch("https://pm-search-door.internal/search", init);
  }
  const base = isValidHttpsDoorUrl(env?.ATLAS_DOOR_URL);
  if (!base) return null;
  const fetchFn = typeof options.fetch === "function" ? options.fetch : globalThis.fetch;
  return (init) => fetchFn(`${base}/search`, init);
}

/**
 * GET / POST /try/store/api/atlas
 * Same-origin proxy to pm-search door (/search) using Launchpad scope (#30921).
 * NEVER trusts client-supplied launchpad_user; derives identity strictly from server-side actor.
 */
export async function atlasSearchResponse(request, env, actor, options = {}) {
  const privateHeaders = {
    "cache-control": "private, no-store",
    "x-content-type-options": "nosniff",
    "content-security-policy": "default-src 'none'; sandbox",
  };

  if (request.method !== "GET" && request.method !== "POST") {
    return Response.json({ results: [], error: "Method not allowed" }, { status: 405, headers: privateHeaders });
  }

  const native = request.method === "POST" && request.headers.get("accept") === "application/vnd.launchpad.atlas+json";
  const reqUrl = new URL(request.url);
  if (request.method === "POST") {
    const originHeader = request.headers.get("origin");
    const contentType = request.headers.get("content-type")?.split(";")[0].trim().toLowerCase();
    if (originHeader !== reqUrl.origin || contentType !== "application/json") {
      return Response.json(
        { results: [], error: "Expected same-origin JSON" },
        { status: 403, headers: privateHeaders },
      );
    }
  }

  // Strictly derive launchpad_user from server-side authenticated session actor; never accept client input or publisher API tokens.
  const launchpadUser =
    actor &&
    actor.guest !== true &&
    actor.apiToken !== true &&
    typeof actor.id === "string" &&
    actor.id !== GUEST_ACTOR_ID &&
    ATLAS_USER_RE.test(actor.id)
      ? actor.id
      : null;

  if (!launchpadUser) {
    return Response.json({ results: [], authenticated: false }, { status: 401, headers: privateHeaders });
  }

  const requestDoor = atlasDoorTransport(env, options);
  const doorToken = isValidSecretToken(env?.ATLAS_DOOR_TOKEN) ? env.ATLAS_DOOR_TOKEN.trim() : null;
  if (!requestDoor || !doorToken) {
    return Response.json({ results: [], unavailable: true }, { status: 503, headers: privateHeaders });
  }

  let query = "";
  let perSource = 5;
  if (request.method === "GET") {
    query = String(reqUrl.searchParams.get("q") || reqUrl.searchParams.get("query") || "").trim().slice(0, 256);
    perSource = clampInt(reqUrl.searchParams.get("limit") || reqUrl.searchParams.get("perSource"), 5, 1, 10);
  } else {
    let rawBody = "";
    try {
      const read = await readUtf8Limited(request, ATLAS_MAX_REQ_BYTES);
      if (read.tooLarge) {
        return Response.json({ results: [], error: "Request too large" }, { status: 413, headers: privateHeaders });
      }
      rawBody = read.text;
    } catch {
      return Response.json({ results: [], error: "Invalid request body" }, { status: 400, headers: privateHeaders });
    }
    let parsedBody;
    try {
      parsedBody = rawBody ? JSON.parse(rawBody) : {};
    } catch {
      return Response.json({ results: [], error: "Invalid JSON" }, { status: 400, headers: privateHeaders });
    }
    if (!isPlainObject(parsedBody)) {
      return Response.json({ results: [], error: "Expected JSON object" }, { status: 400, headers: privateHeaders });
    }
    // The native viewer expects this actor. Never forward a stale query on
    // behalf of a new account. The session alone sets the upstream scope.
    if (native && parsedBody.launchpad_user !== launchpadUser) {
      return Response.json({ results: [], error: "account_changed" }, { status: 409, headers: privateHeaders });
    }
    if (parsedBody.q !== undefined && parsedBody.q !== null && typeof parsedBody.q !== "string") {
      return Response.json({ results: [], error: "Expected string query" }, { status: 400, headers: privateHeaders });
    }
    if (parsedBody.query !== undefined && parsedBody.query !== null && typeof parsedBody.query !== "string") {
      return Response.json({ results: [], error: "Expected string query" }, { status: 400, headers: privateHeaders });
    }
    query = (parsedBody.q || parsedBody.query || "").trim().slice(0, 256);
    perSource = clampInt(parsedBody.limit ?? parsedBody.perSource, 5, 1, 10);
  }

  if (!query) {
    if (native) {
      return Response.json({ results: [], error: "Expected non-empty query" }, { status: 400, headers: privateHeaders });
    }
    return Response.json({ results: [], source: "atlas-live" }, { status: 200, headers: privateHeaders });
  }

  const timeoutMs = clampInt(options.timeoutMs, ATLAS_DEFAULT_TIMEOUT_MS, 50, 30000);
  const controller = typeof AbortController === "function" ? new AbortController() : null;
  const timeoutId = controller ? setTimeout(() => { try { controller.abort(); } catch {} }, timeoutMs) : null;

  try {
    const upstream = await requestDoor({
      method: "POST",
      // The deployed Worker compatibility date rejects the "error" mode.
      // Return redirects to the non-OK refusal below, never to another host.
      redirect: "manual",
      signal: controller?.signal,
      headers: {
        authorization: `Bearer ${doorToken}`,
        "content-type": "application/json",
        accept: "application/json",
      },
      body: JSON.stringify({
        query,
        launchpad_user: launchpadUser,
        perSource,
      }),
    });

    if (!upstream || !upstream.ok) {
      return Response.json({ results: [], unavailable: true }, { status: 503, headers: privateHeaders });
    }

    const upstreamRead = await readUtf8Limited(upstream, ATLAS_MAX_RESPONSE_BYTES);
    if (upstreamRead.tooLarge || !upstreamRead.text) {
      return Response.json({ results: [], unavailable: true }, { status: 502, headers: privateHeaders });
    }
    const rawText = upstreamRead.text;

    let body;
    try {
      body = JSON.parse(rawText);
    } catch {
      return Response.json({ results: [], unavailable: true }, { status: 502, headers: privateHeaders });
    }

    // Fail closed if upstream dropped or altered the per-user Launchpad scope echo.
    if (!body || body.launchpadUser !== launchpadUser) {
      return Response.json({ results: [], error: "scope_mismatch" }, { status: 502, headers: privateHeaders });
    }

    const groups = Array.isArray(body.groups) ? body.groups : null;
    const atlasGroup = groups?.find((g) => g && g.source === "atlas-live");
    if (!atlasGroup || atlasGroup.status !== "ok") {
      return Response.json({ results: [], unavailable: true }, { status: 502, headers: privateHeaders });
    }

    if (native && !Array.isArray(atlasGroup.results)) {
      return Response.json({ results: [], unavailable: true }, { status: 502, headers: privateHeaders });
    }
    const rawRows = Array.isArray(atlasGroup.results) ? atlasGroup.results : [];
    // Internal namespace ranking needs exact discovery hints. The PM door
    // maps session_id to title. Its display truncation and fallback text
    // cannot identify a session. No client field selects this projection.
    if (native && options.sessionHints === true) {
      if (body.query !== query || groups.filter(g => g?.source === "atlas-live").length !== 1 ||
          rawRows.length > perSource) {
        return Response.json({ unavailable: true }, { status: 502, headers: privateHeaders });
      }
      const sessions = rawRows.flatMap(row =>
        typeof row?.title === "string" && /^[a-zA-Z0-9._:/-]{1,200}$/.test(row.title) ? [row.title] : []);
      return Response.json({ sessions: [...new Set(sessions)] }, { headers: privateHeaders });
    }
    const results = [];
    for (const row of rawRows) {
      if (!isPlainObject(row)) continue;
      const title = typeof row.title === "string" ? row.title.trim().slice(0, 200) : "";
      const rawSnippet =
        typeof row.snippet === "string" ? row.snippet : typeof row.text === "string" ? row.text : "";
      const snippet = rawSnippet.trim().slice(0, 400);
      const rawUrl =
        typeof row.url === "string" ? row.url : typeof row.storeUrl === "string" ? row.storeUrl : "";
      const url = sanitizeAtlasUrl(rawUrl);
      if (!title && !snippet && !url) continue;
      const rawScore =
        typeof row.score === "number"
          ? row.score
          : typeof row.score === "string" && row.score.trim() !== ""
            ? Number(row.score)
            : 0;
      results.push({
        title,
        snippet,
        url,
        source: "atlas-live",
        score: Number.isFinite(rawScore) ? rawScore : 0,
      });
      if (results.length >= perSource) break;
    }

    if (native) {
      // Preserve the verified upstream echo and only the sanitized Atlas
      // results. Other clients continue to receive the flat Store response.
      return Response.json({
        launchpadUser: body.launchpadUser,
        groups: [{ source: atlasGroup.source, status: atlasGroup.status, results }],
      }, { headers: privateHeaders });
    }
    return Response.json({ results, source: "atlas-live" }, { status: 200, headers: privateHeaders });
  } catch {
    return Response.json({ results: [], unavailable: true }, { status: 503, headers: privateHeaders });
  } finally {
    if (timeoutId !== null) clearTimeout(timeoutId);
  }
}

