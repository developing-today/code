import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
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

test("oracle: every checked-in app.toml agrees 100% with roc-kit.py matrix across 5 hosts, runSupport, and metadata", () => {
  const manifests = loadAllOnDiskManifests();
  assert.ok(manifests.length >= 286, `expected >=286 manifests, got ${manifests.length}`);

  const matrix = JSON.parse(execFileSync("python3", ["-I", join(idRoot, "scripts/roc-kit.py"), "matrix", "--json"], {
    encoding: "utf8",
    maxBuffer: 16 * 1024 * 1024,
  }));
  assert.deepEqual(matrix.errors, []);
  assert.equal(matrix.app_count, manifests.length);
  const pyById = new Map(matrix.apps.map(a => [a.id, a]));

  const discovered = manifests.map(({ parsed }) => discoverManifest(parsed));
  const byId = new Map(discovered.map(item => [item.id, item]));

  for (const [id, py] of pyById) {
    const js = byId.get(id);
    assert.ok(js, `missing ${id}`);
    assert.equal(js.worldOnly, py.world_only, `${id}.worldOnly`);
    assert.equal(js.programKind, py.program_kind, `${id}.programKind`);
    assert.equal(js.surface, py.default_surface ?? "html", `${id}.surface`);
    assert.equal(js.purity, py.hosts.world.purity, `${id}.purity`);
    assert.equal(js.hosts.world.purity, py.hosts.world.purity, `${id}.hosts.world.purity`);
    assert.equal(js.hosts.web.route, py.hosts.web.route, `${id}.hosts.web.route`);
    for (const host of HOST_TARGETS) {
      assert.equal(js.hosts[host].status, py.hosts[host].status, `${id}.hosts.${host}.status`);
      assert.equal(js.hosts[host].declarationSource, py.hosts[host].declaration_source, `${id}.hosts.${host}.declarationSource`);
    }
    assert.deepEqual(js.hosts.stdio.cliCommands, py.hosts.stdio.cli_commands, `${id}.cliCommands`);
    assert.equal(js.hosts.stdio.lineMode, py.hosts.stdio.line_mode, `${id}.lineMode`);
    assert.equal(js.runSupport.hasAppResult, py.run_replay_support.has_app_result, `${id}.hasAppResult`);
    assert.equal(js.runSupport.resultKind, py.run_replay_support.result_kind, `${id}.resultKind`);
    assert.equal(js.runSupport.hasSeed, py.run_replay_support.has_seed, `${id}.hasSeed`);
    assert.equal(js.runSupport.hasSettings, py.run_replay_support.has_settings, `${id}.hasSettings`);
    assert.equal(js.runSupport.hasPauseNextTick, py.run_replay_support.has_pause_next_tick, `${id}.hasPauseNextTick`);
    assert.equal(js.runSupport.hasSnapshotRestore, py.run_replay_support.has_snapshot_restore, `${id}.hasSnapshotRestore`);
    assert.equal(js.leaderboardSupport.eligible, py.leaderboard_eligible, `${id}.leaderboardSupport.eligible`);
    assert.equal(js.leaderboardSupport.reason, py.leaderboard_exclusion_reason, `${id}.leaderboardSupport.reason`);
  }

  for (const impureId of ["ant-colony-sim", "asteroids", "irc", "forums", "ssh-viewer"]) {
    assert.equal(byId.get(impureId).purity, "impure", `${impureId}.purity`);
    assert.equal(byId.get(impureId).hosts.world.purity, "impure", `${impureId}.hosts.world.purity`);
  }
  for (const unsetId of ["atlas-notes", "meeting-planner"]) {
    assert.equal(byId.get(unsetId).purity, null, `${unsetId}.purity`);
    assert.equal(byId.get(unsetId).hosts.world.purity, null, `${unsetId}.hosts.world.purity`);
  }
  for (const adaptedId of ["eights", "harbor-hex"]) {
    assert.equal(byId.get(adaptedId).hosts.web.status, "supported", `${adaptedId}.hosts.web.status`);
    assert.equal(byId.get(adaptedId).hosts.stdio.status, "supported", `${adaptedId}.hosts.stdio.status`);
  }
  for (const completionId of ["ant-colony-sim", "burrow", "cells", "chip8", "colony", "cloud-cobbler"]) {
    assert.equal(byId.get(completionId).runSupport.resultKind, "completion", completionId);
  }
  assert.equal(byId.get("territory").runSupport.resultKind, "match");
  assert.equal(byId.get("default-view").runSupport.hasAppResult, false);
  assert.equal(byId.get("forums").runSupport.hasAppResult, false);
  assert.deepEqual(byId.get("meeting-planner").hosts.stdio.cliCommands, ["plan", "calendar", "draft", "portable", "review", "prune-expired", "serve", "arcade"]);
  assert.equal(byId.get("atlas-notes").runSupport.hasSnapshotRestore, false);
  assert.equal(byId.get("meeting-planner").runSupport.hasSnapshotRestore, false);
  assert.equal(byId.get("bill-split").surface, "semantic");
});

test("oracle: discoverCatalog preserves 286 manifests and classifies non-packaged JS web apps, driftline, and platforms accurately", () => {
  const expectedPoolIds = [
    "pool",
    "super-backroom-pool",
    "backroom-pool",
    "super-pool",
    "pool-table",
    "backroom-pool-table",
    "super-pool-table",
    "super-backroom-pool-table",
  ];
  assert.deepEqual([...EXCLUDED_LEADERBOARD_IDS].sort(), [...expectedPoolIds].sort());
  assert.equal(isLeaderboardExcluded("pool"), true);
  assert.equal(isLeaderboardExcluded("POOL"), true);
  assert.equal(isLeaderboardExcluded("super-backroom-pool"), true);
  assert.equal(isLeaderboardExcluded("pool-chemistry"), false);
  assert.equal(isLeaderboardExcluded("pool-table-sim"), false);

  const full = discoverCatalog();
  assert.equal(full.schema, "id.store-discovery/v1");
  assert.deepEqual(full.hosts, HOST_TARGETS);
  assert.deepEqual(full.excludedLeaderboards, [...expectedPoolIds].sort());

  const byId = new Map(full.apps.map(a => [a.id, a]));
  const onDisk = new Map(loadAllOnDiskManifests().map(({ parsed }) => [parsed.app.id, discoverManifest(parsed)]));
  for (const [id, diskEntry] of onDisk) {
    const storeEntry = byId.get(id);
    assert.ok(storeEntry, `discoverCatalog missing ${id}`);
    assert.equal(storeEntry.programKind, diskEntry.programKind, `${id}.programKind`);
    assert.equal(storeEntry.surface, diskEntry.surface, `${id}.surface`);
    assert.equal(storeEntry.purity, diskEntry.purity, `${id}.purity`);
    assert.equal(storeEntry.hosts.world.purity, diskEntry.hosts.world.purity, `${id}.hosts.world.purity`);
    assert.equal(storeEntry.hosts.web.route, storeEntry.launch || null, `${id}.hosts.web.route`);
    assert.deepEqual(storeEntry.runSupport, diskEntry.runSupport, `${id}.runSupport`);
    assert.deepEqual(storeEntry.leaderboardSupport, diskEntry.leaderboardSupport, `${id}.leaderboardSupport`);
    for (const host of HOST_TARGETS) {
      assert.equal(storeEntry.hosts[host].status, diskEntry.hosts[host].status, `${id}.${host} status`);
      assert.equal(storeEntry.hosts[host].declarationSource, diskEntry.hosts[host].declarationSource, `${id}.${host} declarationSource`);
    }
    assert.deepEqual(storeEntry.hosts.stdio.cliCommands, diskEntry.hosts.stdio.cliCommands, `${id}.cliCommands`);
    assert.equal(storeEntry.hosts.stdio.lineMode, diskEntry.hosts.stdio.lineMode, `${id}.lineMode`);
  }

  for (const jsWebId of ["super", "garden", "flight", "crew-calls", "signal-loom", "table-workshop", "peers", "graph"]) {
    const entry = byId.get(jsWebId);
    assert.ok(entry, `missing ${jsWebId}`);
    assert.equal(entry.programKind, "web-app", jsWebId);
    assert.equal(entry.hosts.web.status, "supported", jsWebId);
    assert.equal(entry.hosts.world.status, "unsupported", jsWebId);
    assert.equal(entry.hosts.stdio.status, "unsupported", jsWebId);
    assert.equal(entry.hosts.native.status, "unsupported", jsWebId);
    assert.equal(entry.hosts.android.status, "unsupported", jsWebId);
    assert.deepEqual(entry.runSupport, {
      hasAppResult: false, resultKind: null, hasSeed: false,
      hasSettings: false, hasPauseNextTick: false, hasSnapshotRestore: false,
    }, jsWebId);
  }

  const driftline = byId.get("driftline");
  assert.equal(driftline.programKind, "roc-world");
  assert.equal(driftline.surface, "screen");
  assert.equal(driftline.purity, "impure");
  assert.equal(driftline.hosts.world.purity, "impure");
  assert.deepEqual(driftline.runSupport, {
    hasAppResult: true, resultKind: "score", hasSeed: true,
    hasSettings: true, hasPauseNextTick: true, hasSnapshotRestore: true,
  });

  const webWasm = byId.get("web-wasm");
  assert.equal(webWasm.kind, "platform");
  assert.equal(webWasm.runtimeKind, "id-roc-platform");
  assert.equal(webWasm.rocAppPlatform, true);
  assert.equal(webWasm.runSupport.hasSeed, false);
  assert.equal(webWasm.runSupport.hasSnapshotRestore, false);

  const expectedRocPlatforms = [
    "web-wasm",
    "roc-world",
    "roc-world-pure",
    "roc-stdio",
    "roc-html",
    "roc-gopher",
    "roc-gemini",
    "roc-telnet",
    "roc-ssh",
  ];
  const actualRocPlatforms = full.apps
    .filter((entry) => entry.kind === "platform" || entry.rocAppPlatform === true)
    .map((entry) => entry.id)
    .sort();
  assert.deepEqual(actualRocPlatforms, [...expectedRocPlatforms].sort());

  for (const realPlatformId of expectedRocPlatforms) {
    const plat = byId.get(realPlatformId);
    assert.ok(plat, `missing ${realPlatformId}`);
    assert.equal(plat.kind, "platform", realPlatformId);
    assert.equal(plat.runtimeKind, "id-roc-platform", realPlatformId);
    assert.equal(plat.rocAppPlatform, true, realPlatformId);
  }
  for (const machineId of ["chip-8", "wasm-4"]) {
    const machine = byId.get(machineId);
    assert.ok(machine, `missing ${machineId}`);
    assert.equal(machine.kind, "cartridge-machine", machineId);
    assert.equal(machine.programKind, "cartridge-machine", machineId);
    assert.equal(machine.runtimeKind, "cartridge-machine", machineId);
    assert.equal(machine.rocAppPlatform, false, machineId);
    assert.equal(machine.hosts.world.status, "unsupported", machineId);
    assert.equal(machine.leaderboardSupport.eligible, false, machineId);
    assert.equal(machine.leaderboardSupport.reason, "cartridge_machine", machineId);
    assert.notEqual(machine.primaryGenre, "platform", machineId);
  }
  for (const [fixtureId, expectedRole] of [
    ["flock-roc", undefined],
    ["rust-world", "guest-sdk"],
    ["zig-sdk", "guest-sdk"],
    ["roc-egui", "desktop-preview"],
    ["roc-iced", "desktop-preview"],
  ]) {
    const fixture = byId.get(fixtureId);
    assert.ok(fixture, `missing ${fixtureId}`);
    assert.equal(fixture.kind, "fixture-subset", fixtureId);
    assert.equal(fixture.programKind, "fixture-subset", fixtureId);
    assert.equal(fixture.runtimeKind, "fixture-subset", fixtureId);
    assert.equal(fixture.previewRole, expectedRole, fixtureId);
    assert.equal(fixture.rocAppPlatform, false, fixtureId);
    assert.equal(fixture.leaderboardSupport.reason, "fixture_subset", fixtureId);
    assert.notEqual(fixture.primaryGenre, "platform", fixtureId);
  }

  const poolFixture = byId.get("super-backroom-pool");
  assert.equal(poolFixture.hosts.world.status, "unsupported");
  assert.equal(poolFixture.runSupport.hasSeed, false);
  assert.equal(poolFixture.leaderboardSupport.excluded, true);
  assert.equal(poolFixture.leaderboardSupport.eligible, false);
  assert.equal(poolFixture.leaderboardSupport.reason, "pool_has_no_score");
});

test("oracle (MBT): 1,000-step ?discovery=1 state-machine driver preserves model invariants and blocks UUID pool bypass", async t => {
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/subject", "artist@example.org", "owner@example.org", "artist@example.org");
  const admin = await storeActor("issuer/subject", "owner@example.org", "owner@example.org", "artist@example.org");

  const initLegacy = await (await storeResponse(new Request("https://id.test/try/store/api"), db, actor)).json();
  assert.equal(initLegacy.listings.some(x => x.id === "super-backroom-pool"), false);
  assert.equal(initLegacy.listings.some(x => x.id === "eights"), true);
  const baselineIds = new Set(initLegacy.listings.map(x => x.id));

  // Give the discovery model enough upload starts for the entire trace.
  // This uses the same admin operation as the community curation UI.
  const allowance = await storeResponse(new Request("https://id.test/try/store/api", {
    method: "POST",
    headers: { origin: "https://id.test", "content-type": "application/json" },
    body: JSON.stringify({ op: "set_allowance", namespace: actor.id,
      limits: { apps: 64, storageBytes: 128 * 1048576, uploadsPerMinute: 1000 } }),
  }), db, admin);
  assert.equal(allowance.status, 200);

  // Reference model tracking published releases, hidden state, and custom aliases.
  const modelReleases = new Map(); // id -> { name, hidden, poolExcluded }
  const modelAliases = new Map();
  let state = 0x243f6a88;
  const rand = n => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return (state >>> 8) % n;
  };
  const candidateNames = ["pool", "super-backroom-pool", "pool-chemistry", "custom-world-app", "beacon-board", "river-test"];

  for (let step = 0; step < 1000; step++) {
    const op = step < 6 ? 0 : rand(10);
    if (op <= 2) {
      const name = step === 0 ? "pool" : step === 1 ? "super-backroom-pool" : candidateNames[rand(candidateNames.length)];
      const res = await storeResponse(new Request("https://id.test/try/store/api", {
        method: "POST",
        headers: { origin: "https://id.test", "content-type": "application/json" },
        body: JSON.stringify({
          op: "publish",
          listing: {
            namespace: actor.id, name, title: `Title ${name}`,
            description: "MBT release", platforms: ["Web"], version: `1.0.${step}`,
            kind: "app", topology: "local", primaryGenre: "arcade",
          },
          filename: "release.html",
          base64: "YWJj",
        }),
      }), db, actor);
      assert.equal(res.status, 200);
      const { id } = await res.json();
      assert.ok(id && !baselineIds.has(id));
      const existing = [...modelReleases.entries()].find(([, v]) => v.name === name);
      if (existing) assert.equal(existing[0], id);
      const prior = modelReleases.get(id);
      modelReleases.set(id, {
        name,
        hidden: prior?.hidden ?? false,
        poolExcluded: name === "pool" || name === "super-backroom-pool",
      });
    } else if (op <= 4 && modelReleases.size > 0) {
      const ids = [...modelReleases.keys()];
      const targetId = ids[rand(ids.length)];
      const hidden = rand(2) === 1;
      const res = await storeResponse(new Request("https://id.test/try/store/api", {
        method: "POST",
        headers: { origin: "https://id.test", "content-type": "application/json" },
        body: JSON.stringify({ op: "hide", id: targetId, hidden }),
      }), db, admin);
      assert.equal(res.status, 200);
      modelReleases.get(targetId).hidden = hidden;
    } else if (op === 5 && modelReleases.size > 0) {
      const ids = [...modelReleases.keys()];
      const targetId = ids[rand(ids.length)];
      const alias = `alias-${rand(4)}`;
      const clear = rand(3) === 0;
      const res = await storeResponse(new Request("https://id.test/try/store/api", {
        method: "POST",
        headers: { origin: "https://id.test", "content-type": "application/json" },
        body: JSON.stringify({ op: "alias", alias, id: clear ? "" : targetId }),
      }), db, admin);
      assert.equal(res.status, 200);
      if (clear) modelAliases.delete(alias);
      else modelAliases.set(alias, targetId);
    } else if (op <= 7) {
      const host = rand(2) === 0 ? null : HOST_TARGETS[rand(HOST_TARGETS.length)];
      const qs = host ? `?discovery=1&host=${host}` : "?discovery=1";
      const res = await storeResponse(new Request(`https://id.test/try/store/api${qs}`), db, actor);
      assert.equal(res.status, 200);
      const body = await res.json();
      assert.equal(body.schema, "id.store-discovery/v1");
      const byId = new Map(body.apps.map(a => [a.id, a]));
      if (host) {
        assert.ok(body.apps.every(a => a.hosts[host].supported));
        for (const [id, info] of modelReleases) {
          assert.equal(byId.has(id), !info.hidden && host === "web", `host=${host} id=${id}`);
        }
      } else {
        for (const [id, info] of modelReleases) {
          if (info.hidden) {
            assert.equal(byId.has(id), false, `hidden release ${id} leaked in discovery`);
          } else {
            const entry = byId.get(id);
            assert.ok(entry, `visible release ${id} missing from discovery`);
            assert.equal(entry.leaderboardSupport.excluded, info.poolExcluded, `${info.name} excluded`);
            assert.equal(entry.leaderboardSupport.eligible, false, `${info.name} uploaded HTML eligible`);
            if (info.poolExcluded) {
              assert.equal(entry.leaderboardSupport.reason, "pool_has_no_score");
            }
          }
        }
      }
    } else {
      const res = await storeResponse(new Request("https://id.test/try/store/api"), db, actor);
      assert.equal(res.status, 200);
      const legacy = await res.json();
      assert.equal(legacy.listings.some(x => x.id === "super-backroom-pool"), false);
      assert.equal(
        legacy.listings.some(
          x => Object.hasOwn(x, "runSupport") || (Object.hasOwn(x, "hosts") && !Array.isArray(x.hosts)),
        ),
        false,
      );
      for (const [id, info] of modelReleases) {
        const found = legacy.listings.find(x => x.id === id);
        assert.equal(Boolean(found), !info.hidden);
        if (found) assert.equal(Object.hasOwn(found, "hosts"), false, `published release ${id} must not forge hosts`);
      }
      for (const [alias, targetId] of modelAliases) {
        const info = modelReleases.get(targetId);
        if (info && !info.hidden) {
          assert.equal(legacy.aliases[alias], targetId, `alias ${alias}`);
        } else {
          assert.equal(Object.hasOwn(legacy.aliases, alias), false, `hidden alias ${alias}`);
        }
      }
    }
  }
});

test("oracle (PBT): manifest() and discoverManifest() reject invalid/poisoned shapes and preserve invariants across 1,000+ trials", () => {
  // Refuses untrusted pool leaderboard claims via name OR id, plus untrusted discovery smuggling.
  for (const badPool of [
    { name: "pool", leaderboardSupport: { excluded: false, eligible: true } },
    { name: "super-backroom-pool", leaderboardSupport: { excluded: false, eligible: true } },
    { name: "pool", leaderboardSupport: { supported: true } },
    { id: "pool", name: "benign-name", leaderboardSupport: { eligible: true } },
    { id: "super-backroom-pool", name: "benign-name", leaderboardSupport: { excluded: false } },
    { name: "  POOL  ", leaderboardSupport: { eligible: true } },
  ]) {
    assert.throws(() => manifest({
      namespace: "g-test", description: "Pool", kind: "app",
      platforms: ["Web"], version: "1", topology: "local", primaryGenre: "arcade",
      ...badPool,
    }), { status: 400 });
  }

  const stripped = manifest({
    namespace: "g-test", name: "pool-chemistry", description: "Pool Chem", kind: "app",
    platforms: ["Web"], version: "1", topology: "local", primaryGenre: "simulation",
    leaderboardSupport: { excluded: true }, hosts: { forged: true },
  });
  assert.equal(stripped.leaderboardSupport, undefined);
  assert.equal(stripped.hosts, undefined);

  // Poisoned / malformed discoverManifest inputs must all fail closed with HTTP 400.
  const baseManifest = {
    app: { id: "valid-app", name: "Valid App", version: "0.1.0", description: "Valid" },
    program: { kind: "roc-world", source: "program/" },
    platforms: { supported: ["roc-world"] },
  };
  for (const badId of ["../../etc/passwd", "POOL", "my app", "__proto__", "constructor", "prototype", "", "a\0b", "-lead", "trail-", "doub--le"]) {
    assert.throws(() => discoverManifest({ ...baseManifest, app: { ...baseManifest.app, id: badId } }), { status: 400 }, `id=${badId}`);
  }
  for (const badManifest of [
    [],
    null,
    { ...baseManifest, platforms: { supported: ["roc-bogus"] }, interfaces: { cli: { commands: ["run"] } } },
    { ...baseManifest, platforms: { supported: ["roc-world", "roc-world"] }, interfaces: { cli: { commands: ["run"] } } },
    { ...baseManifest, platforms: { supported: Array(33).fill("roc-world") }, interfaces: { cli: { commands: ["run"] } } },
    { ...baseManifest, platforms: { supported: ["roc-world"], wasm_bundle: "" } },
    { ...baseManifest, interfaces: { web: {} } },
    { ...baseManifest, interfaces: { cli: {} } },
    { ...baseManifest, interfaces: { cli: { commands: "evil" } } },
    { ...baseManifest, interfaces: { cli: { commands: [] } } },
    { ...baseManifest, interfaces: { cli: { commands: [" run ", "run"] } } },
    { ...baseManifest, platforms: { supported: ["roc-world"], purity: "bogus" } },
    { ...baseManifest, app: { ...baseManifest.app, purity: "bogus" } },
    { ...baseManifest, platforms: { supported: ["roc-world"], line_mode: "false" } },
    { ...baseManifest, platforms: { supported: ["roc-world"], permissions: 123 } },
    { ...baseManifest, platforms: { supported: ["roc-world"], permissions: "evil" } },
    { ...baseManifest, platforms: { supported: ["roc-world"], permissions: ["a\nb"] } },
    { ...baseManifest, platforms: { supported: ["roc-world"], permissions: ["dup", "dup"] } },
    { ...baseManifest, platforms: { supported: ["roc-world"], default_surface: null } },
    { ...baseManifest, platforms: { supported: ["roc-world"], wasm_bundle: null } },
    { ...baseManifest, interfaces: { web: null } },
    { ...baseManifest, interfaces: { cli: null } },
    { ...baseManifest, interfaces: { input: "evil" } },
    { ...baseManifest, interfaces: { input: false } },
    { ...baseManifest, interfaces: { input: { web: "evil" } } },
    { ...baseManifest, interfaces: { cli: { commands: ["a\nb"] } } },
  ]) {
    assert.throws(() => discoverManifest(badManifest), { status: 400 });
  }
  assert.equal(isWorldOnlyManifest({ ...baseManifest, platforms: { supported: ["roc-world"], wasm_bundle: "" } }), false);
  assert.equal(isWorldOnlyManifest({ ...baseManifest, platforms: { supported: ["roc-world"], wasm_bundle: null } }), false);
  assert.equal(isWorldOnlyManifest({ ...baseManifest, interfaces: { web: {} } }), false);
  assert.equal(isWorldOnlyManifest({ ...baseManifest, interfaces: { web: null } }), false);
  assert.equal(isWorldOnlyManifest({ ...baseManifest, interfaces: { cli: {} } }), false);
  assert.equal(isWorldOnlyManifest({ ...baseManifest, interfaces: { cli: null } }), false);

  let state = 0x51a7f319;
  const nextRand = n => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return (state >>> 8) % n;
  };
  const kinds = ["roc-world", "roc-web-wasm", "roc-stdio", "local-service"];
  const plats = ["roc-world", "roc-web-wasm", "roc-stdio"];
  const ids = ["alpha-app", "pool", "super-backroom-pool", "pool-chemistry", "zeta-game"];

  for (let i = 0; i < 1000; i++) {
    const id = ids[nextRand(ids.length)];
    const kind = kinds[nextRand(kinds.length)];
    const supported = plats.filter(() => nextRand(2) === 1);
    const hasWeb = nextRand(2) === 1;
    const hasCli = nextRand(2) === 1;
    const hasBundle = nextRand(2) === 1;
    const injectBadPlatform = nextRand(10) === 0;
    const injectBadCli = nextRand(10) === 1;
    const raw = {
      app: { id, name: `Title ${i}`, version: "0.1.0", description: "Generated" },
      program: { kind, source: "program/" },
      platforms: {
        supported: injectBadPlatform ? [...supported, "roc-bogus"] : supported,
        ...(hasBundle ? { wasm_bundle: `web/${id}-web.wasm` } : {}),
      },
      interfaces: {
        ...(hasWeb ? { web: { mode: "adapter", route: `/${id}` } } : {}),
        ...(hasCli ? { cli: { commands: injectBadCli ? "evil" : ["run"] } } : {}),
      },
    };
    const worldOnly = isWorldOnlyManifest(raw);
    if (injectBadPlatform || (hasCli && injectBadCli) || (!worldOnly && !hasWeb && !hasCli)) {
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
      fromManifest: true,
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

const storeUiSource = readFileSync(resolve(here, "../store/store.mjs"), "utf8");
const helperStart = storeUiSource.indexOf("// BEGIN_DISCOVERY_HELPERS");
const helperEnd = storeUiSource.indexOf("// END_DISCOVERY_HELPERS", helperStart);
assert.ok(helperStart >= 0 && helperEnd > helperStart, "missing discovery helper markers in store/store.mjs");
const helperCode = storeUiSource.slice(helperStart, helperEnd) +
  "\nexport { MOOD_CHIPS, becauseYouPlayed, dailyFeaturedChallenge, isReplayCapable, isSuperHosted, isVerifiedListing, matchesMood, pickRandomApp, replayOverlayURL, superDeepLink, utcDateKey };";
const discovery = await import("data:text/javascript;base64," + Buffer.from(helperCode).toString("base64"));
const collections = await import("../store/collections.mjs");

test("oracle: dailyFeaturedChallenge is deterministic per UTC date and invariant to input order", () => {
  const catalog = [
    { id: "asteroids", title: "Asteroids", namespace: "id", kind: "app", category: "game", genres: ["arcade"], hasReplayOverlay: true },
    { id: "sokoban", title: "Sokoban", namespace: "id", kind: "app", category: "game", genres: ["puzzle"], featured: true },
    { id: "driftline", title: "Driftline", namespace: "id", kind: "app", category: "game", genres: ["racing"], hasReplayOverlay: true },
    { id: "garden", title: "Garden", namespace: "id", kind: "app", category: "simulation", genres: ["cozy"] },
    { id: "bricks", title: "Bricks", namespace: "id", kind: "app", category: "game", genres: ["arcade"] },
    { id: "hidden-game", title: "Hidden", namespace: "id", kind: "app", hidden: true, category: "game", genres: ["arcade"] },
    { id: "web-wasm", title: "Platform", namespace: "id", kind: "platform" },
    { id: "super", title: "Super", namespace: "id", kind: "app" },
  ];
  assert.equal(discovery.dailyFeaturedChallenge([], "2026-12-22"), null);
  assert.equal(discovery.dailyFeaturedChallenge(null, "2026-12-22"), null);

  const d1 = discovery.dailyFeaturedChallenge(catalog, "2026-12-22");
  const d1Reversed = discovery.dailyFeaturedChallenge([...catalog].reverse(), "2026-12-22");
  assert.ok(d1);
  assert.deepEqual(d1.id, d1Reversed.id);
  assert.equal(d1.seed, d1Reversed.seed);
  assert.equal(d1.date, "2026-12-22");
  assert.equal(d1.label, "Daily challenge · 2026-12-22");
  assert.ok(d1.seed >= 1);
  assert.ok(!["hidden-game", "web-wasm", "super"].includes(d1.id));

  // Across a year of dates, determinism holds and multiple titles rotate.
  const seen = new Set();
  for (let month = 1; month <= 12; month++) {
    for (const day of [1, 10, 20]) {
      const dateStr = `2026-${String(month).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
      const a = discovery.dailyFeaturedChallenge(catalog, dateStr);
      const b = discovery.dailyFeaturedChallenge(catalog, dateStr);
      assert.equal(a.id, b.id);
      assert.equal(a.seed, b.seed);
      seen.add(a.id);
    }
  }
  assert.ok(seen.size >= 3, `expected daily rotation across >=3 titles, got ${seen.size}`);
});

test("oracle: becauseYouPlayed excludes played, empty, non-matching, hidden, and platform items and ranks by overlap", () => {
  const catalog = [
    { id: "sokoban", title: "Sokoban", namespace: "id", kind: "app", category: "game", genres: ["puzzle"], mechanics: ["grid", "push"], playStyle: "turn-based" },
    { id: "nonogram", title: "Nonogram", namespace: "id", kind: "app", category: "game", genres: ["puzzle"], mechanics: ["grid", "deduction"], playStyle: "turn-based" },
    { id: "sudoku", title: "Sudoku", namespace: "id", kind: "app", category: "game", genres: ["puzzle"], mechanics: ["logic"] },
    { id: "asteroids", title: "Asteroids", namespace: "id", kind: "app", category: "game", genres: ["arcade"], mechanics: ["shooter"], playStyle: "realtime" },
    { id: "bill-split", title: "Bill Split", namespace: "id", kind: "app", category: "tool", playStyle: "tool" },
    { id: "hidden-puzzle", title: "Hidden Puzzle", namespace: "id", kind: "app", hidden: true, category: "game", genres: ["puzzle"], mechanics: ["grid", "push"] },
    { id: "web-wasm", title: "Platform", namespace: "id", kind: "platform", category: "game", genres: ["puzzle"] },
  ];
  assert.deepEqual(discovery.becauseYouPlayed(catalog, [], 6), []);
  assert.deepEqual(discovery.becauseYouPlayed(catalog, ["does-not-exist"], 6), []);
  assert.deepEqual(discovery.becauseYouPlayed(catalog, ["bill-split"], 6), []);

  const recs = discovery.becauseYouPlayed(catalog, ["sokoban"], 5);
  assert.deepEqual(recs.map(r => r.id), ["nonogram", "sudoku", "asteroids"]);
  assert.equal(recs.some(r => r.id === "sokoban"), false);
  assert.equal(recs.some(r => r.id === "bill-split"), false);
  assert.equal(recs.some(r => r.id === "hidden-puzzle"), false);
  assert.equal(recs.some(r => r.id === "web-wasm"), false);
  assert.equal(discovery.becauseYouPlayed(catalog, ["sokoban"], 1).length, 1);
});

test("oracle: mood filter chips, Store-to-Super deep links, replay links, and random picker behave accurately", () => {
  assert.deepEqual(
    discovery.MOOD_CHIPS.map(c => c.label),
    ["Quick (<5m)", "Puzzle", "Arcade", "Cozy"],
  );
  const quickGame = { id: "bricks", title: "Bricks", description: "Fast arcade break-out", category: "game", genres: ["arcade"] };
  const puzzleGame = { id: "nonogram-picross", title: "Nonogram", description: "Grid logic deduction", category: "game", genres: ["puzzle"] };
  const cozyGame = { id: "garden", title: "Garden", description: "Relaxing shared flowers", category: "simulation", genres: ["cozy"] };
  const calcTool = { id: "bill-split", title: "Bill Split", description: "Split restaurant receipts", category: "tool", playStyle: "tool" };

  assert.equal(discovery.matchesMood(quickGame, "quick"), true);
  assert.equal(discovery.matchesMood(calcTool, "quick"), false);
  assert.equal(discovery.matchesMood(puzzleGame, "puzzle"), true);
  assert.equal(discovery.matchesMood(quickGame, "puzzle"), false);
  assert.equal(discovery.matchesMood(quickGame, "arcade"), true);
  assert.equal(discovery.matchesMood(cozyGame, "arcade"), false);
  assert.equal(discovery.matchesMood(cozyGame, "cozy"), true);
  assert.equal(discovery.matchesMood(quickGame, "cozy"), false);
  assert.equal(discovery.matchesMood(calcTool, ""), true);

  assert.equal(
    discovery.superDeepLink({ id: "sky-courier", namespace: "id", kind: "app", launch: "/try/haven/" }),
    "/try/super/?goto=sky-courier",
  );
  assert.equal(discovery.superDeepLink({ ...calcTool, namespace: "id", launch: "/try/player/?app=bill-split" }), "");
  assert.equal(discovery.superDeepLink({ id: "super", namespace: "id", kind: "app", launch: "/try/super/" }), "");
  assert.equal(discovery.superDeepLink({ id: "ext-app", namespace: "u-abc", kind: "app", launch: "https://example.com" }), "/try/super/?goto=ext-app");
  assert.equal(discovery.superDeepLink({ id: "web-wasm", namespace: "id", kind: "platform", launch: "/try/" }), "");

  assert.equal(
    discovery.replayOverlayURL({ id: "driftline", hasReplayOverlay: true }),
    "/try/player/replays/?app=driftline&overlay=1",
  );
  assert.equal(
    discovery.replayOverlayURL({ id: "rally" }),
    "/try/player/replays/?app=rally&overlay=1",
  );
  assert.equal(discovery.replayOverlayURL({ id: "pool", hasReplayOverlay: true }), "");
  assert.equal(discovery.replayOverlayURL({ id: "super-backroom-pool", verified: true }), "");
  assert.equal(discovery.replayOverlayURL({ id: "bill-split" }), "");

  assert.equal(discovery.pickRandomApp([], ""), null);
  assert.equal(discovery.pickRandomApp([quickGame], "bricks").id, "bricks");
  for (let i = 0; i < 20; i++) {
    assert.notEqual(discovery.pickRandomApp([quickGame, puzzleGame], "bricks").id, "bricks");
  }
});

test("oracle: collections CRUD, share fragment round-trip, strict validation, __proto__ poisoning rejection, and portable saves", () => {
  assert.equal(collections.MAX_COLLECTION_ITEMS, 64);

  const created = collections.createCollection({
    id: "weekend-picks",
    title: "Weekend Picks",
    description: "Short arcade & puzzle favorites",
    items: ["sokoban", "driftline", "SOKOBAN"],
    owner: "local",
    createdAt: 1700000000000,
    updatedAt: 1700000000000,
  });
  assert.equal(created.schema, "id.store.collection/v1");
  assert.deepEqual(created.items, ["sokoban", "driftline"]);

  // Immutable add/remove with dedupe
  const added = collections.addToCollection(created, "asteroids");
  assert.deepEqual(created.items, ["sokoban", "driftline"]);
  assert.deepEqual(added.items, ["sokoban", "driftline", "asteroids"]);
  assert.equal(collections.addToCollection(added, "asteroids").items.length, 3);
  const removed = collections.removeFromCollection(added, "driftline");
  assert.deepEqual(removed.items, ["sokoban", "asteroids"]);

  // Cap at MAX_COLLECTION_ITEMS = 64
  let full = collections.createCollection({ id: "cap-test", title: "Cap Test" });
  for (let i = 0; i < 64; i++) full = collections.addToCollection(full, `app-${i}`);
  assert.equal(full.items.length, 64);
  assert.throws(() => collections.addToCollection(full, "app-64"), /64/);

  // Encode/decode object and URL-safe base64 share fragment round-trip
  const encodedObj = collections.encodeCollectionObject(removed);
  assert.equal(encodedObj.schema, "id.store.collection/v1");
  assert.deepEqual(collections.decodeCollectionObject(encodedObj), removed);

  const frag = collections.encodeCollectionShareFragment(removed);
  assert.ok(frag.startsWith("#collection="));
  assert.ok(/^[A-Za-z0-9_-]+$/.test(frag.slice("#collection=".length)));
  assert.deepEqual(collections.decodeCollectionShareFragment(frag), removed);
  assert.deepEqual(collections.decodeCollectionShareFragment("https://id.test/try/store/" + frag), removed);

  // Reject __proto__, constructor, prototype poisoning (object & JSON fragment)
  const protoObj = JSON.parse('{"schema":"id.store.collection/v1","id":"bad","title":"Bad","items":[],"__proto__":{"polluted":true}}');
  assert.throws(() => collections.decodeCollectionObject(protoObj), /__proto__/);
  assert.throws(() => collections.decodeCollectionObject({ ...encodedObj, constructor: {} }), /constructor/);
  assert.throws(() => collections.decodeCollectionObject({ ...encodedObj, prototype: {} }), /prototype/);
  assert.throws(() => collections.createCollection({ id: "__proto__", title: "Bad" }), /Forbidden/);
  assert.throws(() => collections.createCollection({ id: "constructor", title: "Bad" }), /Forbidden/);
  assert.throws(() => collections.addToCollection(created, "prototype"), /Forbidden/);
  const poisonedFrag = "#collection=" + Buffer.from(
    '{"schema":"id.store.collection/v1","id":"bad","title":"Bad","items":[],"__proto__":{"admin":true}}',
    "utf8",
  ).toString("base64url");
  assert.throws(() => collections.decodeCollectionShareFragment(poisonedFrag), /__proto__/);
  assert.equal(({}).admin, undefined);

  // Reject pool-excluded and malformed IDs, bad schemas, extra keys, and unbounded text
  for (const poolId of ["pool", "super-backroom-pool", "POOL", "backroom-pool-table"]) {
    assert.throws(() => collections.addToCollection(created, poolId), /pool/i);
  }
  for (const badId of ["../../etc/passwd", "bad space", "-lead", "trail-", "a--b", "a..b", "a\0b", ""]) {
    assert.throws(() => collections.addToCollection(created, badId));
  }
  assert.throws(() => collections.createCollection({ title: "x".repeat(81) }), /80/);
  assert.throws(() => collections.createCollection({ title: "ok", description: "y".repeat(281) }), /280/);
  assert.throws(() => collections.createCollection({ title: "bad\ntitle" }), /control/);
  assert.throws(() => collections.decodeCollectionObject({ ...encodedObj, schema: "evil/v9" }), /schema/);
  assert.throws(() => collections.decodeCollectionObject({ ...encodedObj, extra: 1 }), /Unexpected key/);
  assert.throws(() => collections.decodeCollectionShareFragment("#collection=%%%bad%%%"), /base64url/);

  // Portable saves export/import round-trip & validation
  const bundle = collections.exportPortableSaves({
    collections: [removed],
    recentIds: ["sokoban", "asteroids", "sokoban"],
  });
  assert.equal(bundle.schema, "id.store.portable-saves/v1");
  assert.deepEqual(bundle.recentIds, ["sokoban", "asteroids"]);
  const imported = collections.importPortableSaves(JSON.stringify(bundle));
  assert.equal(imported.schema, "id.store.portable-saves/v1");
  assert.deepEqual(imported.collections, [removed]);
  assert.deepEqual(imported.recentIds, ["sokoban", "asteroids"]);
  assert.throws(() => collections.importPortableSaves('{"schema":"wrong/v1","collections":[],"recentIds":[]}'), /schema/);
  assert.throws(() => collections.importPortableSaves(JSON.stringify({ ...bundle, recentIds: ["pool"] })), /pool/i);
  assert.throws(() => collections.importPortableSaves('{"schema":"id.store.portable-saves/v1","collections":[],"recentIds":[],"__proto__":{"x":1}}'), /__proto__/);
});

test("oracle: Verified badge helper strictly honors census/verified metadata and store.css includes visual polish classes", () => {
  assert.equal(discovery.isVerifiedListing({ id: "driftline", verified: true }), true);
  assert.equal(discovery.isVerifiedListing({ id: "driftline", censusStatus: "verified" }), true);
  assert.equal(discovery.isVerifiedListing({ id: "driftline", censusStatus: "audited" }), true);
  assert.equal(discovery.isVerifiedListing({ id: "driftline", census: { status: "pass" } }), true);
  assert.equal(discovery.isVerifiedListing({ id: "driftline", census: { verified: true } }), true);
  assert.equal(discovery.isVerifiedListing({ id: "driftline", featured: true }), false);
  assert.equal(discovery.isVerifiedListing({ id: "driftline", verified: true, censusStatus: "failed" }), false);
  assert.equal(discovery.isVerifiedListing({ id: "driftline", verified: false, censusStatus: "verified" }), false);
  assert.equal(discovery.isVerifiedListing({ id: "driftline", verified: true, hidden: true }), false);
  assert.equal(discovery.isVerifiedListing({ id: "pool", verified: true }), false);

  const css = readFileSync(resolve(here, "../store/store.css"), "utf8");
  assert.ok(css.includes(".verified-badge"));
  assert.ok(css.includes(".featured-card .preview-strip"));
  assert.ok(css.includes("prefers-reduced-motion: reduce"));
  assert.ok(css.includes(".collections-panel"));
});

test("oracle: zero inline <style> tags or runtime <style> injection across store/ and super/", () => {
  const checked = [
    "../store/index.html",
    "../store/store.mjs",
    "../store/collections.mjs",
    "../super/index.html",
    "../super/main.mjs",
    "../super/cabinet.mjs",
    "../super/shop-server.mjs",
  ];
  for (const rel of checked) {
    const content = readFileSync(resolve(here, rel), "utf8");
    assert.equal(/<style[\s>]/i.test(content), false, `inline <style> found in ${rel}`);
    assert.equal(/createElement\s*\(\s*['"`]style['"`]\s*\)/i.test(content), false, `runtime <style> injection found in ${rel}`);
  }
});

test("oracle (M2 F7/F8): kind=cartridge backed by registered VM is leaderboard-eligible, all non-Pool apps expose selfReportedLookup, and Pool cartridges stay hard-excluded", async () => {
  const zmCart = discoverApp({
    id: "zork-mini-cart",
    name: "Zork Mini",
    title: "Zork Mini",
    kind: "cartridge",
    programKind: "cartridge",
    systemId: "zmachine",
    profileId: "zmachine-v3",
    spdx: "MIT",
  });
  assert.equal(zmCart.leaderboardSupport.excluded, false);
  assert.equal(zmCart.leaderboardSupport.eligible, true);
  assert.equal(zmCart.leaderboardSupport.reason, null);
  assert.equal(zmCart.leaderboardSupport.selfReportedLookup, true);
  assert.equal(zmCart.leaderboardSupport.defaultFilter, "verified_tier");
  assert.deepEqual(zmCart.leaderboardSupport.verificationTiers, [
    "verified_replay",
    "verified_ram_watch",
    "verified_host_abi",
    "self_reported",
  ]);
  assert.ok(zmCart.leaderboardSupport.boards.includes("main"));
  assert.ok(zmCart.leaderboardSupport.boards.includes("min-moves"));
  assert.equal(zmCart.runSupport.hasSnapshotRestore, true);
  assert.equal(discovery.isReplayCapable(zmCart), true);

  const nesCart = discoverApp({
    id: "falling-nes-cart",
    name: "Falling NES",
    title: "Falling NES",
    kind: "cartridge",
    systemId: "nes",
  });
  assert.equal(nesCart.leaderboardSupport.eligible, true);
  assert.equal(nesCart.leaderboardSupport.reason, null);
  assert.equal(nesCart.leaderboardSupport.selfReportedLookup, true);

  // Unknown cartridge system without watch/replay/ABI stays ineligible for verified boards but still allows opt-in self-reported lookup.
  const unknownCart = discoverApp({
    id: "mystery-cart",
    name: "Mystery Cart",
    title: "Mystery Cart",
    kind: "cartridge",
    systemId: "nonexistent-vm-99",
  });
  assert.equal(unknownCart.leaderboardSupport.excluded, false);
  assert.equal(unknownCart.leaderboardSupport.eligible, false);
  assert.equal(unknownCart.leaderboardSupport.reason, "unsupported_cartridge_system");
  assert.equal(unknownCart.leaderboardSupport.selfReportedLookup, true);
  assert.deepEqual(unknownCart.leaderboardSupport.verificationTiers, ["self_reported"]);

  // Non-scored web-app / utility stays ineligible for verified boards but still exposes selfReportedLookup: true.
  const utilityApp = discoverApp({
    id: "scratchpad-tool",
    name: "Scratchpad",
    title: "Scratchpad",
    kind: "app",
    programKind: "web-app",
  });
  assert.equal(utilityApp.leaderboardSupport.excluded, false);
  assert.equal(utilityApp.leaderboardSupport.eligible, false);
  assert.equal(utilityApp.leaderboardSupport.selfReportedLookup, true);
  assert.deepEqual(utilityApp.leaderboardSupport.verificationTiers, ["self_reported"]);

  // Pool cartridge is hard-excluded everywhere.
  const poolCart = discoverApp({
    id: "pool",
    name: "Pool Cart",
    title: "Pool Cart",
    kind: "cartridge",
    systemId: "nes",
    hasRamWatch: true,
    hasReplaySupport: true,
  });
  assert.equal(poolCart.leaderboardSupport.excluded, true);
  assert.equal(poolCart.leaderboardSupport.eligible, false);
  assert.equal(poolCart.leaderboardSupport.reason, "pool_has_no_score");
  assert.equal(poolCart.leaderboardSupport.selfReportedLookup, false);
  assert.deepEqual(poolCart.leaderboardSupport.verificationTiers, []);
  assert.deepEqual(poolCart.leaderboardSupport.boards, []);

  // Store manifest() rejects Pool smuggling selfReportedLookup: true.
  assert.throws(
    () =>
      manifest({
        namespace: "g-test",
        id: "super-backroom-pool",
        name: "Super Backroom Pool",
        description: "Ambient fixture",
        kind: "app",
        platforms: ["Web"],
        version: "1",
        topology: "local",
        primaryGenre: "arcade",
        leaderboardSupport: { selfReportedLookup: true },
      }),
    (err) => err?.status === 400 && /Pool tables have no ranked leaderboard/i.test(String(err?.message ?? "")),
  );

  // H4: slash-scoped Pool cartridge IDs are hard-excluded, while genesis/basics-pools remains allowed.
  assert.equal(isLeaderboardExcluded("nes/pool"), true);
  assert.equal(isLeaderboardExcluded("zmachine/super-backroom-pool"), true);
  assert.equal(isLeaderboardExcluded("genesis/basics-pools"), false);

  for (const [id, name, systemId] of [
    ["nes/pool", "NES Pool", "nes"],
    ["zmachine/super-backroom-pool", "Zork Pool", "zmachine"],
  ]) {
    const res = discoverApp({ id, name, title: name, kind: "cartridge", systemId, hasRamWatch: true, hasReplaySupport: true });
    assert.equal(res.leaderboardSupport.excluded, true, `${id}.excluded`);
    assert.equal(res.leaderboardSupport.reason, "pool_has_no_score", `${id}.reason`);
    assert.equal(res.leaderboardSupport.eligible, false, `${id}.eligible`);
    assert.equal(res.leaderboardSupport.selfReportedLookup, false, `${id}.selfReportedLookup`);
    assert.deepEqual(res.leaderboardSupport.boards, [], `${id}.boards`);
  }

  const basicsPools = discoverApp({
    id: "genesis/basics-pools",
    name: "Basics Pools",
    title: "Basics Pools",
    kind: "cartridge",
    systemId: "genesis",
  });
  assert.equal(basicsPools.leaderboardSupport.excluded, false);
  assert.equal(basicsPools.leaderboardSupport.eligible, true);
  assert.equal(basicsPools.leaderboardSupport.selfReportedLookup, true);

  assert.throws(
    () =>
      manifest({
        namespace: "g-test",
        id: "nes/pool",
        name: "NES Pool",
        description: "Pool cartridge",
        kind: "cartridge",
        systemId: "nes",
        spdx: "MIT",
        platforms: ["Web"],
        version: "1",
        topology: "local",
        primaryGenre: "arcade",
        leaderboardSupport: { eligible: true },
      }),
    (err) => err?.status === 400 && /Pool tables have no ranked leaderboard/i.test(String(err?.message ?? "")),
  );
});
