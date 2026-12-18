import assert from "node:assert/strict";
import { readdirSync, readFileSync, existsSync } from "node:fs";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  EXCLUDED_LEADERBOARD_IDS,
  HOST_TARGETS,
  discoverApp,
  discoverCatalog,
  discoverManifest,
  hostCompatibility,
  isLeaderboardExcluded,
  isWorldOnlyManifest,
  manifest,
  storeActor,
  storeResponse,
} from "../src/store.mjs";
import { catalogDb } from "./catalog-db.mjs";

const here = fileURLToPath(new URL(".", import.meta.url));
const idRoot = resolve(here, "../../id");

// Minimal deterministic TOML parser covering app.toml tables, arrays, strings, numbers, booleans.
function parseToml(source) {
  const root = {};
  let section = root;
  const lines = source.split(/\r?\n/);
  for (let i = 0; i < lines.length; i++) {
    let line = lines[i].trim();
    if (!line || line.startsWith("#")) continue;
    if (line.startsWith("[")) {
      const end = line.indexOf("]");
      const path = line.slice(1, end).split(".");
      let cursor = root;
      for (const part of path) {
        cursor[part] ??= {};
        cursor = cursor[part];
      }
      section = cursor;
      continue;
    }
    const eq = line.indexOf("=");
    if (eq === -1) continue;
    const key = line.slice(0, eq).trim();
    let raw = line.slice(eq + 1).trim();
    while (raw.startsWith("[") && !raw.endsWith("]") && i + 1 < lines.length) {
      i++;
      raw += " " + lines[i].trim();
    }
    section[key] = parseTomlValue(stripInlineComment(raw));
  }
  return root;
}

function stripInlineComment(raw) {
  let inStr = false;
  let escape = false;
  for (let i = 0; i < raw.length; i++) {
    const ch = raw[i];
    if (escape) { escape = false; continue; }
    if (ch === "\\" && inStr) { escape = true; continue; }
    if (ch === '"') inStr = !inStr;
    else if (ch === "#" && !inStr) return raw.slice(0, i).trim();
  }
  return raw.trim();
}

function parseTomlValue(raw) {
  if (raw === "true") return true;
  if (raw === "false") return false;
  if (/^-?\d+$/.test(raw)) return Number(raw);
  if (raw.startsWith('"')) return JSON.parse(raw);
  if (raw.startsWith("[")) {
    const inner = raw.slice(1, -1).trim();
    if (!inner) return [];
    const items = [];
    let cur = "", inStr = false, esc = false;
    for (let i = 0; i < inner.length; i++) {
      const ch = inner[i];
      if (esc) { cur += ch; esc = false; continue; }
      if (ch === "\\" && inStr) { cur += ch; esc = true; continue; }
      if (ch === '"') { inStr = !inStr; cur += ch; continue; }
      if (ch === "," && !inStr) {
        if (cur.trim()) items.push(parseTomlValue(cur.trim()));
        cur = "";
        continue;
      }
      cur += ch;
    }
    if (cur.trim()) items.push(parseTomlValue(cur.trim()));
    return items;
  }
  return raw;
}

function loadAllOnDiskManifests() {
  const appsDir = join(idRoot, "apps");
  const paths = readdirSync(appsDir, { withFileTypes: true })
    .filter(d => d.isDirectory())
    .map(d => join(appsDir, d.name, "app.toml"))
    .filter(p => existsSync(p))
    .sort();
  const tutorial = join(idRoot, "examples/tutorials/notes-wall/app.toml");
  if (existsSync(tutorial)) paths.push(tutorial);
  return paths.map(p => ({ path: p, parsed: parseToml(readFileSync(p, "utf8")) }));
}

test("oracle: every checked-in app.toml (including roc-world-only eights & harbor-hex) projects across 5 hosts", () => {
  const manifests = loadAllOnDiskManifests();
  assert.ok(manifests.length >= 286, `expected >=286 manifests, got ${manifests.length}`);

  const discovered = manifests.map(({ parsed }) => discoverManifest(parsed));
  const byId = new Map(discovered.map(item => [item.id, item]));

  for (const worldOnlyId of ["eights", "harbor-hex"]) {
    const entry = byId.get(worldOnlyId);
    assert.ok(entry, `missing ${worldOnlyId}`);
    assert.equal(entry.worldOnly, true);
    assert.equal(entry.hosts.web.status, "unsupported");
    assert.equal(entry.hosts.world.status, "supported");
    assert.equal(entry.hosts.stdio.status, "unsupported");
    assert.equal(entry.hosts.native.status, "supported");
    assert.equal(entry.hosts.android.status, "degraded");
  }

  const basalt = byId.get("basalt-borough");
  assert.equal(basalt.hosts.web.status, "supported");
  assert.equal(basalt.hosts.world.status, "unsupported");
  assert.equal(basalt.hosts.stdio.status, "unsupported");
  assert.equal(basalt.hosts.native.status, "unsupported");
  assert.equal(basalt.hosts.android.status, "supported");

  const atlas = byId.get("atlas-notes");
  assert.equal(atlas.hosts.web.status, "supported");
  assert.equal(atlas.hosts.stdio.status, "supported");
  assert.equal(atlas.hosts.world.status, "unsupported");
  assert.equal(atlas.hosts.native.status, "unsupported");
  assert.equal(atlas.hosts.android.status, "unsupported");

  const codenames = byId.get("codenames");
  for (const host of HOST_TARGETS) {
    assert.equal(codenames.hosts[host].status, "supported", `codenames ${host}`);
  }
  assert.deepEqual(codenames.hosts.stdio.cliCommands, ["as", "clue", "guess", "end", "reveal"]);

  const poolChem = byId.get("pool-chemistry");
  assert.equal(poolChem.leaderboardSupport.excluded, false);
  assert.notEqual(poolChem.leaderboardSupport.reason, "pool_has_no_score");
});

test("oracle: discoverCatalog includes world-only apps & excludes only pool / super-backroom-pool", () => {
  assert.deepEqual([...EXCLUDED_LEADERBOARD_IDS].sort(), ["pool", "super-backroom-pool"]);
  assert.equal(isLeaderboardExcluded("pool"), true);
  assert.equal(isLeaderboardExcluded("POOL"), true);
  assert.equal(isLeaderboardExcluded("super-backroom-pool"), true);
  assert.equal(isLeaderboardExcluded("pool-chemistry"), false);
  assert.equal(isLeaderboardExcluded("pool-table-sim"), false);

  const full = discoverCatalog();
  assert.equal(full.schema, "id.store-discovery/v1");
  assert.deepEqual(full.hosts, HOST_TARGETS);
  assert.deepEqual(full.excludedLeaderboards, ["pool", "super-backroom-pool"]);

  const byId = new Map(full.apps.map(a => [a.id, a]));
  for (const id of ["eights", "harbor-hex", "basalt-borough", "pool-chemistry", "super-backroom-pool", "driftline"]) {
    assert.ok(byId.has(id), `missing ${id}`);
  }
  assert.equal(byId.get("eights").worldOnly, true);
  assert.equal(byId.get("eights").runSupport.hasAppResult, true);
  assert.equal(byId.get("harbor-hex").worldOnly, true);
  assert.equal(byId.get("super-backroom-pool").leaderboardSupport.excluded, true);
  assert.equal(byId.get("super-backroom-pool").leaderboardSupport.eligible, false);
  assert.equal(byId.get("super-backroom-pool").leaderboardSupport.reason, "pool_has_no_score");
  assert.equal(byId.get("pool-chemistry").leaderboardSupport.excluded, false);

  // Also ensure every listing in packaged/seeds agrees between store.mjs and on-disk manifests.
  const onDisk = new Map(loadAllOnDiskManifests().map(({ parsed }) => [parsed.app.id, discoverManifest(parsed)]));
  for (const [id, diskEntry] of onDisk) {
    const storeEntry = byId.get(id);
    if (!storeEntry) continue;
    for (const host of HOST_TARGETS) {
      assert.equal(storeEntry.hosts[host].status, diskEntry.hosts[host].status, `${id}.${host} status`);
    }
    assert.equal(storeEntry.runSupport.hasAppResult, diskEntry.runSupport.hasAppResult, `${id} hasAppResult`);
  }
});

test("oracle (MBT): ?discovery=1 serves unified discovery while GET /try/store/api listings stay unchanged", async t => {
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/subject", "artist@example.org", "owner@example.org", "artist@example.org");
  const admin = await storeActor("issuer/subject", "owner@example.org", "owner@example.org", "artist@example.org");

  const legacyRes = await storeResponse(new Request("https://id.test/try/store/api"), db, actor);
  assert.equal(legacyRes.status, 200);
  const legacy = await legacyRes.json();
  assert.equal(legacy.listings.some(x => x.id === "eights" || x.id === "super-backroom-pool"), false);

  const discRes = await storeResponse(new Request("https://id.test/try/store/api?discovery=1"), db, actor);
  assert.equal(discRes.status, 200);
  const disc = await discRes.json();
  assert.equal(disc.schema, "id.store-discovery/v1");
  assert.ok(disc.apps.some(x => x.id === "eights" && x.hosts.world.supported && !x.hosts.web.supported));
  assert.ok(disc.apps.some(x => x.id === "harbor-hex" && x.worldOnly));
  assert.ok(disc.apps.some(x => x.id === "super-backroom-pool" && x.leaderboardSupport.excluded));

  const worldOnlyRes = await storeResponse(new Request("https://id.test/try/store/api?discovery=1&host=world"), db, actor);
  const worldOnly = await worldOnlyRes.json();
  assert.ok(worldOnly.apps.every(x => x.hosts.world.supported));
  assert.equal(worldOnly.apps.some(x => x.id === "basalt-borough"), false);
  assert.ok(worldOnly.apps.some(x => x.id === "eights"));

  const badHost = await storeResponse(new Request("https://id.test/try/store/api?discovery=1&host=bogus"), db, actor);
  assert.equal(badHost.status, 400);

  // Publish + hide state transitions reflect in ?discovery=1 without leaking hidden releases to non-admins.
  const pubRes = await storeResponse(new Request("https://id.test/try/store/api", {
    method: "POST",
    headers: { origin: "https://id.test", "content-type": "application/json" },
    body: JSON.stringify({
      op: "publish",
      listing: {
        namespace: actor.id, name: "custom-world-app", title: "Custom World App",
        description: "Test custom upload", platforms: ["Web"], version: "1.0.0",
        kind: "app", topology: "local",
      },
      filename: "custom.html",
      base64: "YWJj",
    }),
  }), db, actor);
  const { id } = await pubRes.json();
  assert.ok((await (await storeResponse(new Request("https://id.test/try/store/api?discovery=1"), db, actor)).json())
    .apps.some(a => a.id === id));

  await storeResponse(new Request("https://id.test/try/store/api", {
    method: "POST",
    headers: { origin: "https://id.test", "content-type": "application/json" },
    body: JSON.stringify({ op: "hide", id, hidden: true }),
  }), db, admin);
  assert.equal((await (await storeResponse(new Request("https://id.test/try/store/api?discovery=1"), db, actor)).json())
    .apps.some(a => a.id === id), false);
});

test("oracle (PBT): manifest validator and hostCompatibility preserve invariants across 120 randomized shapes", () => {
  // Refuses untrusted pool leaderboard claims and untrusted discovery smuggling.
  assert.throws(() => manifest({
    namespace: "g-test", name: "pool", description: "Pool", kind: "app",
    platforms: ["Web"], version: "1", topology: "local",
    leaderboardSupport: { excluded: false, eligible: true },
  }), { status: 400 });
  assert.throws(() => manifest({
    namespace: "g-test", name: "super-backroom-pool", description: "Pool", kind: "app",
    platforms: ["Web"], version: "1", topology: "local",
    leaderboardSupport: { excluded: false, eligible: true },
  }), { status: 400 });

  const stripped = manifest({
    namespace: "g-test", name: "pool-chemistry", description: "Pool Chem", kind: "app",
    platforms: ["Web"], version: "1", topology: "local",
    leaderboardSupport: { excluded: true }, hosts: { forged: true },
  });
  assert.equal(stripped.leaderboardSupport, undefined);
  assert.equal(stripped.hosts, undefined);

  let state = 0x51a7f319;
  const nextRand = n => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return (state >>> 8) % n;
  };
  const kinds = ["roc-world", "roc-web-wasm", "roc-stdio", "local-service"];
  const plats = ["roc-world", "roc-web-wasm", "roc-stdio"];
  const ids = ["alpha-app", "pool", "super-backroom-pool", "pool-chemistry", "zeta-game"];

  for (let i = 0; i < 120; i++) {
    const id = ids[nextRand(ids.length)];
    const kind = kinds[nextRand(kinds.length)];
    const supported = plats.filter(() => nextRand(2) === 1);
    const hasWeb = nextRand(2) === 1;
    const hasCli = nextRand(2) === 1;
    const hasBundle = nextRand(2) === 1;
    const raw = {
      app: { id, name: `Title ${i}`, version: "0.1.0", description: "Generated" },
      program: { kind, source: "program/" },
      platforms: {
        supported,
        ...(hasBundle ? { wasm_bundle: `web/${id}-web.wasm` } : {}),
      },
      interfaces: {
        ...(hasWeb ? { web: { mode: "adapter", route: `/${id}` } } : {}),
        ...(hasCli ? { cli: { commands: ["run"] } } : {}),
      },
    };
    const worldOnly = isWorldOnlyManifest(raw);
    if (!worldOnly && !hasWeb && !hasCli) {
      assert.throws(() => discoverManifest(raw), { status: 400 });
      continue;
    }
    const entry = discoverManifest(raw, { hasAppResult: true });
    assert.equal(Object.keys(entry.hosts).length, 5);
    for (const h of HOST_TARGETS) {
      assert.equal(entry.hosts[h].evidenceBasis, "manifest-declaration");
      assert.ok(["supported", "degraded", "unsupported"].includes(entry.hosts[h].status));
    }
    if (id === "pool" || id === "super-backroom-pool") {
      assert.equal(entry.leaderboardSupport.excluded, true);
      assert.equal(entry.leaderboardSupport.eligible, false);
      assert.equal(entry.leaderboardSupport.reason, "pool_has_no_score");
    } else {
      assert.equal(entry.leaderboardSupport.excluded, false);
    }
    assert.deepEqual(entry.hosts, hostCompatibility({
      id,
      programKind: kind,
      worldOnly,
      supportedPlatforms: supported,
      wasmBundle: raw.platforms.wasm_bundle ?? null,
      hasWebInterface: hasWeb,
      hasCliInterface: hasCli,
      route: hasWeb ? `/${id}` : "",
      launch: hasWeb ? `/${id}` : "",
      lineMode: false,
      cliCommands: hasCli ? ["run"] : [],
    }));
  }
});
