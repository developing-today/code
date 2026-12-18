import { Catalog } from "./catalog.mjs";
import { tools } from "./everyday.mjs";
import { bundled } from "./bundled.mjs";
import { MAX_PACKAGE, collectRetired, getPackage, putPackage, reserve, scheduleSweep } from "./r2.mjs";

const seeds = [
  ["flight", "Flight Simulator", "Steer live flocks of birds. Drag their starting points, route or orbit centers, and save your flight. Open Flight Recorder for playback.", "/try/flight/", "Simulation enthusiasts", ["Canvas"], "/try/flight.download"],
  ...tools.map(t=>[t.id,t.title,t.description,"/try/#"+t.id,t.audience,["WebAssembly"],"/try/everyday.download"]),
  ["crew-calls", "Crew Calls", "Pick game night times across time zones, invite friends, collect their replies and export a calendar event.", "/try/crew/", "Teams and friends", [], null],
  ["signal-loom", "Signal Loom", "Turn the relay tiles to light a star grid. Challenge friends on the same puzzle or play the daily board.", "/try/signal/", "Puzzle lovers", [], null],
  ["table-workshop", "Table Workshop", "Open a CSV or TSV, find rows, choose columns and remove duplicates. Export a clean CSV or JSON on this device.", "/try/tables/", "People working with spreadsheets", [], "/try/tables.download"],
  ["peers", "Compare Copies", "Compare two ID exports, send just the missing changes or save a combined copy.", "/try/peers/", "ID workspace owners", [], null],
  ["graph", "Connections", "Link files, annotate relationships and share a graph pack with or without source data.", "/try/graph/", "People organizing research and notes", [], null],
  ["web-wasm", "Roc Web Platform", "Download the JavaScript host for WebWasmApp modules. See it in action with the Everyday apps.", "/try/", "Roc developers", ["WebAssembly"], "/try/runtime.mjs"],
].map(([id,title,description,launch,audience,required,asset], i) => ({
  id, namespace:"id", name:id, title, description, launch, audience, required,
  kind: id === "web-wasm" ? "platform" : "app", platforms:["Web"],
  optional: asset === "/try/everyday.download" ? ["Local storage"] : [],
  degraded: asset === "/try/everyday.download" ? "Without storage, use JSON files to save your work." : "",
  topology:"local", shards:1, capacity:1, version:"Bundled", featured:i === 0,
  image:"", video:"", pages:[], asset, filename: {
    "/try/flight.download":"ID-Flight.html", "/try/tables.download":"ID-Tables.html", "/try/everyday.download":"ID-Everyday.html", "/try/runtime.mjs":"runtime.mjs",
  }[asset] ?? null
})).concat(bundled);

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
export const EXCLUDED_LEADERBOARD_IDS = new Set(["pool", "super-backroom-pool"]);

const NON_STDIO_IDS = new Set([
  "asteroids", "atlas-notes", "backgammon", "basalt-borough", "bricks",
  "craps", "eights", "harbor-hex", "light-trails", "meeting-planner",
  "pacifism", "paddle-ball", "reversi", "trio-drop", "yacht",
]);
const WEB_ONLY_IDS = new Set(["basalt-borough"]);
const SERVICE_IDS = new Set(["atlas-notes", "meeting-planner"]);
const CLI_COMMAND_MAP = new Map([
  ["codenames", ["as", "clue", "guess", "end", "reveal"]],
  ["atlas-notes", ["reader", "publish", "grant", "revoke", "search", "inspect", "open", "date", "save-date", "cancel-date", "export", "cite", "resolve", "card", "review", "confirm", "cancel", "cards", "reveal", "deck", "copy-answer", "forget"]],
  ["meeting-planner", ["create", "vote", "resolve", "export"]],
]);
const SCORE_RESULT_IDS = new Set([
  "ant-colony-sim", "asteroids", "bricks", "burrow", "cells", "chip8", "colony",
  "craps", "driftline", "fifteen-puzzle", "freecell", "futoshiki", "gravity-slalom",
  "hanabi", "mastermind", "orbit", "pacifism", "pinball-table", "rhythm-lanes",
  "set-daily", "space-invaders", "spider-solitaire", "territory",
  "traffic-flow-sim", "trio-drop", "tunnel-digger", "twinstick-arena",
  "vector-tank", "yacht",
]);
const APP_RESULT_IDS = new Set([
  "ant-colony-sim", "artillery-wind", "asteroids", "atc-sequencing", "backgammon",
  "battleship", "bellhop-peak", "binairo", "brass-darts", "bricks", "bridge-builder",
  "bulls-and-cows", "burrow", "burrow-bell", "cairn", "cave-copter", "cells",
  "checkers", "chess", "chip8", "cistern-keep", "citadel-race", "cloud-cobbler",
  "colony", "comet-rally", "compass-flip", "connect-four", "coral-casino",
  "crank-castle", "craps", "crest-tricks", "cribbage", "crown-crossing",
  "cube-drills", "default-view", "delta-works", "dockyard-dash", "domino-docks",
  "domino-topple", "drift-salvage", "driftline", "eight-queens", "eights",
  "elevator-dispatch", "emberhold", "epidemic-grid", "euchre-table",
  "falling-sand-lab", "farkle", "faultline", "fifteen-puzzle", "fillomino",
  "fish-tank-sim", "fleet-five", "freecell", "futoshiki", "galley-rush",
  "gilded-draw", "gin-rummy", "glass-orchard", "glimmer-otter", "go",
  "gravity-slalom", "hanabi", "harbor-auction", "hearts", "holdem", "honey-run",
  "ice-crown", "kakuro", "knight-tour", "lantern-boxes", "lantern-karts",
  "lantern-lanes", "lantern-logic", "liars-dice", "light-trails", "loomdeep",
  "mancala", "marble-roll", "mastermind", "masyu", "maze-race", "mexican-train",
  "minesweeper", "moon-wheel", "morris-mill", "night-ferryman",
  "nonogram-picross", "oh-hell", "orbit", "orbit-arcade", "orbit-sweep",
  "orchard-eights", "pacifism", "paddle-ball", "pair-paths", "pairs-parlor",
  "paper-comet", "particle-playground", "patience", "pebble-sow",
  "peg-solitaire", "pentomino-tiling", "phpbb", "pig-picnic", "pinball-table",
  "pinochle", "pinwheel-pier", "pipe-puzzle", "poker-dice", "prism-quay",
  "pyramid-sun", "quarry-four", "rain-diver", "reef-rush", "reversi",
  "rhythm-lanes", "ribbon-rush", "river-crossing", "rummy-500", "rune-caverns",
  "set-daily", "shikaku", "shogi", "shutter-nine", "skat", "sky-courier",
  "slipstream-sleds", "slitherlink", "sokoban", "space-invaders", "spades",
  "spider-solitaire", "summit-bluff", "summit-dice", "switchback",
  "tents-and-trees", "territory", "tic-tac-toe", "tidal-abbey", "tide-lines",
  "tide-merge", "tower-defense-grid", "traffic-flow-sim", "traffic-jam",
  "trio-drop", "tunnel-digger", "twelve-bridges", "twin-banco",
  "twinstick-arena", "vault-dice", "vector-tank", "velvet-twenty-one",
  "volt-vault", "wildfire-spread", "window-tax", "word-search", "yacht",
]);

export const WORLD_ONLY_APPS = [
  {
    id: "eights",
    namespace: "id",
    name: "eights",
    title: "Crazy Eights",
    description: "A two-to-four seat Roc world Crazy Eights shedding game with per-viewer hands, a committed shuffle and a reveal journal.",
    version: "0.1.0",
    kind: "app",
    programKind: "roc-world",
    worldOnly: true,
    platforms: ["World"],
    supportedPlatforms: ["roc-world"],
    surface: "text",
    lineMode: true,
    purity: "pure",
    permissions: [],
    required: [],
    optional: ["Network"],
    degraded: "Open through a native or remote ID world host; no standalone browser Wasm bundle is shipped.",
    topology: "local",
    shards: 1,
    capacity: 4,
    launch: "",
    asset: null,
    filename: null,
    hasAppResult: true,
    resultKind: "match",
  },
  {
    id: "harbor-hex",
    namespace: "id",
    name: "harbor-hex",
    title: "Harbor Hex",
    description: "A pure route model for an original two-seat hex-channel connection game.",
    version: "0.1.0",
    kind: "app",
    programKind: "roc-world",
    worldOnly: true,
    platforms: ["World"],
    supportedPlatforms: ["roc-world"],
    surface: "text",
    lineMode: false,
    purity: "pure",
    permissions: [],
    required: [],
    optional: ["Network"],
    degraded: "Open through a native or remote ID world host; no standalone browser Wasm bundle is shipped.",
    topology: "local",
    shards: 1,
    capacity: 2,
    launch: "",
    asset: null,
    filename: null,
    hasAppResult: false,
    resultKind: null,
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
    worldOnly: false,
    platforms: ["Web"],
    supportedPlatforms: ["web", "world"],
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
    excludedReason: "pool_has_no_score",
  },
];

export function isLeaderboardExcluded(appId) {
  if (typeof appId !== "string") return false;
  return EXCLUDED_LEADERBOARD_IDS.has(appId.trim().toLowerCase());
}

export function isWorldOnlyManifest(raw) {
  if (!raw || typeof raw !== "object") return false;
  const supported = raw?.platforms?.supported;
  return raw?.program?.kind === "roc-world" &&
    Array.isArray(supported) && supported.length === 1 && supported[0] === "roc-world" &&
    !raw?.platforms?.wasm_bundle && !raw?.interfaces?.web && !raw?.interfaces?.cli;
}

export function hostCompatibility(entry) {
  const id = entry.id ?? entry.name;
  const kind = entry.kind ?? "app";
  const programKind = entry.programKind ?? (
    WEB_ONLY_IDS.has(id) ? "roc-web-wasm" :
    SERVICE_IDS.has(id) ? "local-service" :
    kind === "platform" ? "platform" : "roc-world"
  );
  const supportedSet = new Set(entry.supportedPlatforms ?? []);
  const hasExplicitSupported = supportedSet.size > 0;
  const isLocalService = programKind === "local-service" || Boolean(entry.service);
  const isFixture = kind === "fixture" || programKind === "fixture";
  const isWorldOnly = Boolean(entry.worldOnly) || (
    programKind === "roc-world" && supportedSet.size === 1 && supportedSet.has("roc-world") &&
    !entry.wasmBundle && !entry.hasWebInterface && !entry.hasCliInterface
  );
  const hasWeb = entry.hasWebInterface ?? (
    isWorldOnly ? false :
    hasExplicitSupported ? (supportedSet.has("roc-web-wasm") || Boolean(entry.launch) || isLocalService) :
    (Array.isArray(entry.platforms) ? entry.platforms.includes("Web") : Boolean(entry.launch))
  );
  const hasWebWasm = hasExplicitSupported
    ? supportedSet.has("roc-web-wasm") || programKind === "roc-web-wasm"
    : (hasWeb && !isLocalService && !isFixture && entry.id !== "garden" && entry.id !== "super" && kind !== "platform");
  const hasWorld = hasExplicitSupported
    ? supportedSet.has("roc-world") || programKind === "roc-world"
    : (isWorldOnly || (!WEB_ONLY_IDS.has(id) && !isLocalService && !isFixture && kind !== "platform"));
  const cliCommands = entry.cliCommands ?? CLI_COMMAND_MAP.get(id) ?? [];
  const hasStdio = entry.hasStdio ?? (
    Boolean(entry.hasCliInterface) || cliCommands.length > 0 || (
      hasExplicitSupported
        ? supportedSet.has("roc-stdio") || programKind === "roc-stdio"
        : (!NON_STDIO_IDS.has(id) && !isFixture && kind !== "platform" && !["garden", "super", "crew-calls", "signal-loom", "peers", "graph", "table-workshop", "flight"].includes(id))
    )
  );
  const webRefused = ["pinch", "multi_touch"];
  if (!entry.webContextMenu) webRefused.push("secondary_press");

  const web = {
    host: "web",
    declared: Boolean(hasWeb),
    supported: Boolean(hasWeb),
    status: hasWeb ? "supported" : "unsupported",
    declarationSource: isWorldOnly ? "program.kind:roc-world-only" : hasWebWasm ? "platforms.supported:roc-web-wasm" : hasWeb ? "interfaces.web" : "omits:roc-web-wasm",
    route: entry.route ?? (hasWeb && entry.launch ? entry.launch : null),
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
    permissions: entry.permissions ?? [],
    purity: entry.purity ?? "pure",
    inputCapabilities: { declared: entry.inputCapabilities?.native ?? [], refused: ["pinch", "multi_touch"] },
    evidenceBasis: "manifest-declaration",
  };
  const stdio = {
    host: "stdio",
    declared: Boolean(hasStdio),
    supported: Boolean(hasStdio),
    status: hasStdio ? "supported" : "unsupported",
    declarationSource: hasStdio ? (cliCommands.length ? "interfaces.cli" : "platforms.supported:roc-stdio") : "omits:roc-stdio",
    lineMode: entry.lineMode ?? hasStdio,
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
  const id = entry.id ?? entry.name;
  const excluded = isLeaderboardExcluded(id);
  const isFixture = entry.kind === "fixture" || entry.programKind === "fixture";
  const hasAppResult = entry.hasAppResult ?? (!excluded && !isFixture && APP_RESULT_IDS.has(id));
  const resultKind = entry.resultKind ?? (
    excluded || !hasAppResult ? null : SCORE_RESULT_IDS.has(id) ? "score" : "match"
  );
  const hosts = hostCompatibility(entry);
  const excludedReason = excluded ? "pool_has_no_score" :
    isFixture ? (entry.excludedReason ?? "fixture") :
    entry.kind === "platform" ? "platform" :
    SERVICE_IDS.has(id) ? "local_service" :
    !hasAppResult ? "no_app_result" : null;
  const leaderboardEligible = !excluded && !isFixture && entry.kind !== "platform" && !SERVICE_IDS.has(id) && hasAppResult;

  return {
    id,
    namespace: entry.namespace ?? "id",
    name: entry.name ?? id,
    title: entry.title ?? id,
    description: entry.description ?? "",
    version: entry.version ?? "0.1.0",
    kind: entry.kind ?? "app",
    programKind: entry.programKind ?? (
      WEB_ONLY_IDS.has(id) ? "roc-web-wasm" :
      SERVICE_IDS.has(id) ? "local-service" :
      entry.kind === "platform" ? "platform" : "roc-world"
    ),
    worldOnly: Boolean(entry.worldOnly) || (!hosts.web.supported && hosts.world.supported && !hosts.stdio.supported),
    launch: entry.launch ?? "",
    asset: entry.asset ?? null,
    filename: entry.filename ?? null,
    surface: entry.surface ?? entry.defaultSurface ?? (entry.kind === "platform" ? "library" : "text"),
    purity: entry.purity ?? "pure",
    permissions: entry.permissions ?? [],
    capabilities: {
      required: entry.required ?? [],
      optional: entry.optional ?? [],
      permissions: entry.permissions ?? [],
    },
    runSchema: "id.run/v1",
    runSupport: {
      hasAppResult,
      resultKind,
      hasSeed: entry.hasSeed ?? true,
      hasSettings: entry.hasSettings ?? (id === "driftline" || id === "pacifism"),
      hasPauseNextTick: entry.hasPauseNextTick ?? (id === "driftline"),
      hasSnapshotRestore: entry.hasSnapshotRestore ?? (entry.kind !== "platform" && !isFixture),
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
  check(rawManifest && typeof rawManifest === "object", "Invalid manifest");
  const app = rawManifest.app ?? {};
  const id = text(app.id, 128, "app.id", true).trim();
  const title = text(app.name, 100, "app.name", true).trim();
  const version = text(app.version ?? "0.1.0", 40, "app.version", true).trim();
  const description = text(app.description ?? title, 2000, "app.description", true);
  const program = rawManifest.program ?? {};
  const programKind = text(program.kind ?? "", 64, "program.kind", true).trim();
  const platforms = rawManifest.platforms ?? {};
  const supportedPlatforms = Array.isArray(platforms.supported) ? [...new Set(platforms.supported)] : [];
  const interfaces = rawManifest.interfaces ?? {};
  const worldOnly = isWorldOnlyManifest(rawManifest);
  check(worldOnly || Boolean(interfaces.cli) || Boolean(interfaces.web),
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
    worldOnly,
    supportedPlatforms,
    wasmBundle: platforms.wasm_bundle ?? null,
    hasWebInterface: Boolean(interfaces.web),
    hasCliInterface: Boolean(interfaces.cli),
    webContextMenu: interfaces.web?.context_menu ?? null,
    route: interfaces.web?.route ?? "",
    launch: interfaces.web?.route ?? "",
    cliCommands: interfaces.cli?.commands ?? [],
    lineMode: Boolean(platforms.line_mode),
    surface: platforms.default_surface ?? "text",
    purity: platforms.purity ?? app.purity ?? "pure",
    permissions: Array.isArray(platforms.permissions) ? platforms.permissions : [],
    inputCapabilities: interfaces.input ?? {},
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
  if (isLeaderboardExcluded(name) && (m.leaderboardSupport?.eligible === true || m.leaderboardSupport?.excluded === false)) {
    check(false, "Pool tables have no ranked leaderboard.");
  }
  return {
    namespace:text(m.namespace,66,"namespace",true), name,
    title:text(m.title,100,"title").trim() || Array.from(name).slice(0,100).join(""),
    description:text(m.description,2000,"description",true), version:text(m.version,40,"version",true),
    kind:m.kind, platforms:list("platforms"), required:list("required"), optional:list("optional"),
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
  const match = authorizationHeader.match(/^Bearer\s+(idp_[a-f0-9]{64})$/);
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
