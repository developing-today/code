import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";

import { unpack } from "../graph/pack.mjs";
import {
  buildCartridgeProofStatement,
  compileCartridgeSource,
  prepareCartridgeIsolatedBuild,
  validateCartridgeArtifact,
} from "../platforms/cartridge-compiler.mjs";
import {
  createLiveCompileService,
  isHex64,
} from "../src/compile-service.mjs";
import { PROVENANCE_RELATIONS } from "../src/provenance-graph.mjs";
import {
  buildRocSourcePlanProofStatement,
  compileSource,
  persistSourceCompileGraph,
} from "../src/source-compile.mjs";
import { storeActor, storeResponse } from "../src/store.mjs";
import { catalogDb } from "./catalog-db.mjs";

const EXPLORER_DIR = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");
const REPO_ROOT = path.resolve(EXPLORER_DIR, "../..");
const REPO_LICENSE_MIT = readFileSync(path.join(REPO_ROOT, "LICENSE-MIT"), "utf8");
const REPO_LICENSE_APACHE = readFileSync(path.join(REPO_ROOT, "LICENSE-APACHE-2.0"), "utf8");

const COMMIT_SHA = "477b981ec2ac9cbb60900154ed92640456e7dca6";
const DT_REPO_URL = "https://git.security.cab/developing-today/code.git";

const hex = (buf) => Buffer.from(buf).toString("hex");
const encode = (text) => new TextEncoder().encode(text);

function makeD1Adapter(sqlite) {
  return {
    prepare(sql) {
      let args = [];
      return {
        sql,
        bind(...values) {
          args = values.map((v) => (v instanceof ArrayBuffer ? new Uint8Array(v) : v));
          return this;
        },
        first() {
          return sqlite.prepare(sql).get(...args) ?? null;
        },
        all() {
          return { results: sqlite.prepare(sql).all(...args) };
        },
        run() {
          const info = sqlite.prepare(sql).run(...args);
          return { meta: { changes: info.changes, last_row_id: info.lastInsertRowid }, results: [] };
        },
      };
    },
    batch(stmts) {
      sqlite.exec("BEGIN");
      try {
        const res = stmts.map((s) =>
          s.run ? s.run() : { results: sqlite.prepare(s.sql).all(), meta: { changes: 0 } },
        );
        sqlite.exec("COMMIT");
        return res;
      } catch (e) {
        sqlite.exec("ROLLBACK");
        throw e;
      }
    },
  };
}

function makeR2Mock() {
  const store = new Map();
  let putCount = 0;
  return {
    store,
    get putCount() {
      return putCount;
    },
    async head(k) {
      const entry = store.get(k);
      if (!entry) return null;
      return { key: k, size: entry.size };
    },
    async put(k, data, opts = {}) {
      let bytes;
      if (data instanceof Uint8Array) bytes = new Uint8Array(data);
      else if (data instanceof ArrayBuffer) bytes = new Uint8Array(data);
      else bytes = new Uint8Array(await new Response(data).arrayBuffer());
      if (opts?.onlyIf?.etagDoesNotMatch === "*" && store.has(k)) {
        return null;
      }
      store.set(k, { bytes, size: bytes.byteLength });
      putCount += 1;
      return { key: k, size: bytes.byteLength };
    },
    async get(k) {
      const entry = store.get(k);
      if (!entry) return null;
      return {
        key: k,
        size: entry.size,
        async arrayBuffer() {
          return entry.bytes.buffer.slice(entry.bytes.byteOffset, entry.bytes.byteOffset + entry.bytes.byteLength);
        },
      };
    },
  };
}

function postJson(body, extraHeaders = {}) {
  return new Request("https://example.org/try/store/api", {
    method: "POST",
    headers: {
      origin: "https://example.org",
      "content-type": "application/json",
      ...extraHeaders,
    },
    body: JSON.stringify(body),
  });
}

function findLinks(objects, { from = null, relation = null, to = null } = {}) {
  const out = [];
  for (const obj of objects.values()) {
    if (obj.kind !== "link") continue;
    if (from && obj.from !== from) continue;
    if (relation && obj.relation !== relation) continue;
    if (to && obj.to !== to) continue;
    out.push(obj);
  }
  return out;
}

const SAMPLE_CARTRIDGE_SOURCES = {
  pico8: [{ path: "main.lua", content: "function _init()\n  x = 64\nend\nfunction _draw()\n  cls(1)\n  pset(x, 64, 7)\nend\n" }],
  tic80: [{ path: "main.lua", content: "-- title: Demo\nfunction TIC()\n  cls(0)\n  print('HELLO TIC80', 10, 10, 12)\nend\n" }],
  pyxel: [{ path: "main.py", content: "import pyxel\npyxel.init(160, 120)\ndef update():\n    pass\ndef draw():\n    pyxel.cls(0)\npyxel.run(update, draw)\n" }],
  chip8: [{ path: "main.8o", content: "start:\n  CLS\n  LD V0, 0x10\n  LD V1, 0x08\n  JP start\n" }],
  nes: [{ path: "main.asm", content: "reset:\n  SEI\n  CLD\nloop:\n  JMP loop\n" }],
  uxn: [{ path: "main.tal", content: "|0100 @reset\n  #01 #02 ADD\n  BRK\n" }],
};

test("oracle: compileSource compiles in-runtime cartridge systems and emits full id.graph-pack/v2 provenance links", async () => {
  for (const [systemId, files] of Object.entries(SAMPLE_CARTRIDGE_SOURCES)) {
    const res = await compileSource({
      targetKind: "cartridge",
      systemId,
      files,
      spdx: "MIT OR Apache-2.0",
      licenseFiles: [
        { filename: "LICENSE-MIT", content: REPO_LICENSE_MIT, spdxId: "MIT" },
        { filename: "LICENSE-APACHE-2.0", content: REPO_LICENSE_APACHE, spdxId: "Apache-2.0" },
      ],
      repo: "developing-today/code",
      dtRepo: DT_REPO_URL,
      commit: COMMIT_SHA,
    });

    assert.equal(res.ok, true, `${systemId} should compile ok`);
    assert.equal(res.status, "compiled");
    assert.equal(res.targetKind, "cartridge");
    assert.equal(res.systemId, systemId);
    assert.ok(res.artifactBytes instanceof Uint8Array && res.artifactBytes.byteLength > 0);
    assert.match(res.artifactSha256, /^[0-9a-f]{64}$/);
    assert.ok(res.graphPack instanceof Uint8Array && res.graphPack.byteLength > 0);

    // Unpack id.graph-pack/v2 and verify all required provenance links
    const unpacked = unpack(res.graphPack);
    const {
      artifactId,
      sourceId,
      buildId,
      licenseFileIds,
      spdxIds,
      repoId,
      githubRepoId,
      dtRepoId,
      commitId,
    } = res.graphIds;

    assert.ok(artifactId && sourceId && buildId, `${systemId} must emit artifact, source, and build IDs`);
    assert.equal(licenseFileIds.length, 2);
    assert.ok(spdxIds.MIT && spdxIds["Apache-2.0"]);
    assert.ok(repoId && githubRepoId && dtRepoId && commitId);

    assert.equal(findLinks(unpacked.objects, { from: artifactId, relation: PROVENANCE_RELATIONS.COMPILED_FROM, to: sourceId }).length, 1);
    assert.equal(findLinks(unpacked.objects, { from: artifactId, relation: PROVENANCE_RELATIONS.BUILT_BY, to: buildId }).length, 1);
    assert.equal(findLinks(unpacked.objects, { from: artifactId, relation: PROVENANCE_RELATIONS.SPDX_LICENSE, to: spdxIds.MIT }).length, 1);
    assert.equal(findLinks(unpacked.objects, { from: artifactId, relation: PROVENANCE_RELATIONS.SPDX_LICENSE, to: spdxIds["Apache-2.0"] }).length, 1);
    assert.equal(findLinks(unpacked.objects, { from: artifactId, relation: PROVENANCE_RELATIONS.LICENSE_FILE, to: licenseFileIds[0].id }).length, 1);
    assert.equal(findLinks(unpacked.objects, { from: licenseFileIds[0].id, relation: PROVENANCE_RELATIONS.SPDX_LICENSE, to: spdxIds.MIT }).length, 1);
    assert.equal(findLinks(unpacked.objects, { from: repoId, relation: PROVENANCE_RELATIONS.GITHUB_REPO, to: githubRepoId }).length, 1);
    assert.equal(findLinks(unpacked.objects, { from: repoId, relation: PROVENANCE_RELATIONS.DT_REPO, to: dtRepoId }).length, 1);
    assert.equal(findLinks(unpacked.objects, { from: commitId, relation: PROVENANCE_RELATIONS.IN_REPO, to: githubRepoId }).length, 1);
    assert.equal(findLinks(unpacked.objects, { from: commitId, relation: PROVENANCE_RELATIONS.COMMIT_OF, to: repoId }).length, 1);
    assert.equal(findLinks(unpacked.objects, { from: commitId, relation: PROVENANCE_RELATIONS.IN_DT_REPO, to: dtRepoId }).length, 1);
    assert.equal(findLinks(unpacked.objects, { from: artifactId, relation: PROVENANCE_RELATIONS.SOURCE_COMMIT, to: commitId }).length, 1);
  }
});

test("oracle: compileSource handles isolated-builder cartridge systems (wasm4, gba) and admits signed Ed25519 proof", async () => {
  // 1. Without proof -> isolated-build-required + deterministic buildPlan + provenance graph
  const wasm4PlanRes = await compileSource({
    targetKind: "cartridge",
    systemId: "wasm4",
    files: [{ path: "src/main.zig", content: "export fn update() void {}\n" }],
    spdx: "MIT",
    licenseFiles: [{ filename: "LICENSE-MIT", content: REPO_LICENSE_MIT, spdxId: "MIT" }],
  });
  assert.equal(wasm4PlanRes.ok, false);
  assert.equal(wasm4PlanRes.status, "isolated-build-required");
  assert.equal(wasm4PlanRes.systemId, "wasm4");
  assert.equal(wasm4PlanRes.buildPlan?.schema, "id.source.build/v1");
  assert.ok(wasm4PlanRes.graphIds.sourceId);
  assert.equal(wasm4PlanRes.graphIds.artifactId, null);

  const gbaPlanRes = await compileSource({
    targetKind: "cartridge",
    systemId: "gba",
    files: [{ path: "src/main.c", content: "int main(void) { return 0; }\n" }],
    spdx: "MIT",
  });
  assert.equal(gbaPlanRes.ok, false);
  assert.equal(gbaPlanRes.status, "isolated-build-required");
  assert.equal(gbaPlanRes.systemId, "gba");
  assert.equal(gbaPlanRes.buildPlan?.schema, "id.source.build/v1");

  // 2. With valid Ed25519 signed proof + service -> status: "compiled"
  const kp = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const builderPubHex = hex(await crypto.subtle.exportKey("raw", kp.publicKey));
  const service = { builder: builderPubHex };
  const wasm4Files = [{ path: "src/main.zig", content: "export fn update() void {}\n" }];
  const prep = prepareCartridgeIsolatedBuild({ systemId: "wasm4", files: wasm4Files, service });
  assert.equal(prep.ok, true);

  // Minimal valid WASM4 binary: magic + version + empty module
  const minimalWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const record = buildCartridgeProofStatement(prep.buildPlan, minimalWasm, Date.now());
  const sig = hex(await crypto.subtle.sign("Ed25519", kp.privateKey, encode(record)));

  const admitted = await compileSource({
    targetKind: "cartridge",
    systemId: "wasm4",
    files: wasm4Files,
    spdx: "MIT",
    service,
    buildProof: { record, signature: sig, bytes: minimalWasm },
  });
  assert.equal(admitted.ok, true);
  assert.equal(admitted.status, "compiled");
  assert.equal(admitted.compilerMode, "isolated-proof");
  assert.deepEqual(admitted.artifactBytes, minimalWasm);
  assert.ok(admitted.graphIds.artifactId);
  assert.ok(admitted.graphIds.buildId);
});

test("oracle: compileSource handles Roc apps (roc-web-wasm and roc-world-wasm) without spawning roc in-process", async () => {
  const webRes = await compileSource({
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: [
      {
        path: "apps/demo/web/main.roc",
        content: 'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }\nprogram = 1\n',
      },
    ],
    spdx: "MIT OR Apache-2.0",
    licenseFiles: [{ filename: "LICENSE-MIT", content: REPO_LICENSE_MIT, spdxId: "MIT" }],
    repo: "developing-today/code",
    commit: COMMIT_SHA,
  });
  assert.equal(webRes.ok, false);
  assert.equal(webRes.status, "isolated-build-required");
  assert.equal(webRes.targetKind, "roc");
  assert.equal(webRes.profile, "roc-web-wasm");
  assert.equal(webRes.buildPlan?.schema, "id.roc.source-plan/v1");
  assert.equal(webRes.buildPlan?.abi, "id.roc-web-wasm/v1");
  assert.ok(webRes.graphIds.sourceId);
  assert.ok(webRes.graphIds.commitId);

  const worldRes = await compileSource({
    targetKind: "roc",
    profile: "roc-world-wasm",
    files: [
      {
        path: "src/game.roc",
        content: 'app [init, step] { pf: platform "../examples/roc-world/platform.roc" }\ninit = 0\nstep = \\s -> s\n',
      },
    ],
    spdx: "MIT",
  });
  assert.equal(worldRes.ok, false);
  assert.equal(worldRes.status, "isolated-build-required");
  assert.equal(worldRes.profile, "roc-world-wasm");
  assert.equal(worldRes.buildPlan?.abi, "id.roc-world-wasm/v1");
});

test("oracle: identical LicenseFile deduplicates across apps and license-file update preserves SpdxLicense link for both old & new hashes", async () => {
  const app1 = await compileSource({
    targetKind: "cartridge",
    systemId: "chip8",
    files: SAMPLE_CARTRIDGE_SOURCES.chip8,
    spdx: "MIT",
    licenseFiles: [{ filename: "LICENSE-MIT", content: REPO_LICENSE_MIT, spdxId: "MIT" }],
  });
  const app2 = await compileSource({
    targetKind: "cartridge",
    systemId: "pico8",
    files: SAMPLE_CARTRIDGE_SOURCES.pico8,
    spdx: "MIT",
    licenseFiles: [{ filename: "NOTICE", content: REPO_LICENSE_MIT, spdxId: "MIT" }],
  });

  // Exact same LicenseFile object ID and SpdxLicense ID despite different apps and filenames!
  assert.equal(app1.graphIds.licenseFileIds[0].id, app2.graphIds.licenseFileIds[0].id);
  assert.equal(app1.graphIds.licenseFileIds[0].hash, app2.graphIds.licenseFileIds[0].hash);
  assert.equal(app1.graphIds.spdxIds.MIT, app2.graphIds.spdxIds.MIT);

  // License file updated in a future release: new LicenseFile hash created,
  // SpdxLicense("MIT") stays identical, and BOTH old and new LicenseFile hashes point to MIT.
  const updatedMitText = `${REPO_LICENSE_MIT}\nCopyright (c) 2027 Updated Maintainers\n`;
  const app1v2 = await compileSource({
    targetKind: "cartridge",
    systemId: "chip8",
    files: SAMPLE_CARTRIDGE_SOURCES.chip8,
    spdx: "MIT",
    licenseFiles: [{ filename: "LICENSE-MIT", content: updatedMitText, spdxId: "MIT" }],
    previousLicenseFiles: [{ filename: "LICENSE-MIT", content: REPO_LICENSE_MIT, spdxId: "MIT" }],
  });

  const oldLicId = app1.graphIds.licenseFileIds[0].id;
  const newLicId = app1v2.graphIds.licenseFileIds[0].id;
  const mitSpdxId = app1.graphIds.spdxIds.MIT;

  assert.notEqual(newLicId, oldLicId);
  assert.equal(app1v2.graphIds.spdxIds.MIT, mitSpdxId);
  assert.equal(app1v2.graphIds.previousLicenseFileIds[0].id, oldLicId);

  const unpacked = unpack(app1v2.graphPack);
  assert.equal(findLinks(unpacked.objects, { from: newLicId, relation: PROVENANCE_RELATIONS.SPDX_LICENSE, to: mitSpdxId }).length, 1);
  assert.equal(findLinks(unpacked.objects, { from: oldLicId, relation: PROVENANCE_RELATIONS.SPDX_LICENSE, to: mitSpdxId }).length, 1);
  assert.equal(findLinks(unpacked.objects, { from: app1v2.graphIds.artifactId, relation: PROVENANCE_RELATIONS.LICENSE_FILE, to: newLicId }).length, 1);
  assert.equal(findLinks(unpacked.objects, { from: app1v2.graphIds.artifactId, relation: PROVENANCE_RELATIONS.LICENSE_FILE, to: oldLicId }).length, 0);
});

test("oracle: storeResponse op: compile_source and op: publish persist provenance graph to D1 SQLite + R2 mock", async (t) => {
  const db = catalogDb();
  const graphSqlite = new DatabaseSync(":memory:");
  t.after(() => {
    db.close();
    graphSqlite.close();
  });
  const d1 = makeD1Adapter(graphSqlite);
  const r2 = makeR2Mock();
  const actor = await storeActor("issuer/alice", "alice@example.org", "owner@example.org", "alice@example.org");

  // Graceful fallback when bindings are absent
  const noGraph = await persistSourceCompileGraph(null, null, { graphPack: new Uint8Array(0) });
  assert.deepEqual(noGraph, { persisted: false, reason: "graph-unavailable" });

  // 1. POST op: "compile_source" with D1 + R2 bindings
  const compileRes = await storeResponse(
    postJson({
      op: "compile_source",
      targetKind: "cartridge",
      systemId: "chip8",
      files: SAMPLE_CARTRIDGE_SOURCES.chip8,
      spdx: "MIT OR Apache-2.0",
      licenseFiles: [
        { filename: "LICENSE-MIT", content: REPO_LICENSE_MIT, spdxId: "MIT" },
        { filename: "LICENSE-APACHE-2.0", content: REPO_LICENSE_APACHE, spdxId: "Apache-2.0" },
      ],
      repo: "developing-today/code",
      dtRepo: DT_REPO_URL,
      commit: COMMIT_SHA,
    }),
    db,
    actor,
    null,
    null,
    { graph: d1, graphBlobs: r2 },
  );
  assert.equal(compileRes.status, 200);
  const compileBody = await compileRes.json();
  assert.equal(compileBody.ok, true);
  assert.equal(compileBody.status, "compiled");
  assert.equal(compileBody.graphPersisted, true);
  assert.match(compileBody.artifactSha256, /^[0-9a-f]{64}$/);
  assert.ok(compileBody.artifactBase64);
  assert.ok(compileBody.graphIds.artifactId);
  assert.ok(compileBody.graphIds.commitId);
  assert.ok(compileBody.graphStats.objectCount > 0);
  // LICENSE-APACHE-2.0 is > 4096 bytes so it must be stored in R2
  assert.ok(r2.putCount >= 1);

  const storedObj = graphSqlite
    .prepare("SELECT id FROM objects WHERE id = ?")
    .get(compileBody.graphIds.artifactId);
  assert.equal(storedObj?.id, compileBody.graphIds.artifactId);

  // 2. POST op: "publish" with sourceFiles + licenseFiles + repo + commit (no base64 needed!)
  const pubRes = await storeResponse(
    postJson({
      op: "publish",
      sourceFiles: SAMPLE_CARTRIDGE_SOURCES.pico8,
      licenseFiles: [{ filename: "LICENSE-MIT", content: REPO_LICENSE_MIT, spdxId: "MIT" }],
      repo: "developing-today/code",
      dtRepo: DT_REPO_URL,
      commit: COMMIT_SHA,
      listing: {
        namespace: actor.id,
        kind: "cartridge",
        name: "Source Compiled Pico",
        title: "Source Compiled Pico",
        version: "1.0.0",
        description: "Compiled directly from PICO-8 Lua source in the live runtime.",
        primaryGenre: "arcade",
        genres: ["arcade"],
        platforms: ["Web"],
        required: [],
        optional: [],
        degraded: "",
        audience: "Everyone",
        topology: "local",
        shards: 1,
        image: "",
        video: "",
        launch: "",
        pages: [],
        systemId: "pico8",
        spdx: "MIT",
        licenseState: "declared",
      },
    }),
    db,
    actor,
    null,
    null,
    { graph: d1, graphBlobs: r2 },
  );
  assert.equal(pubRes.status, 200);
  const pubBody = await pubRes.json();
  assert.ok(pubBody.id);
  assert.ok(pubBody.launch.startsWith("/try/system/pico8/"));
  assert.equal(pubBody.provenance?.graphPersisted, true);
  assert.ok(pubBody.provenance?.graphIds?.artifactId);
  assert.ok(pubBody.provenance?.graphIds?.sourceId);
  assert.equal(
    pubBody.provenance.graphIds.licenseFileIds[0].id,
    compileBody.graphIds.licenseFileIds[0].id,
  );
});

test("oracle: negative security checks reject forbidden SPDX, path traversal, invalid commit SHA, and unauthorized actors", async (t) => {
  // Forbidden SPDX
  await assert.rejects(
    () => compileSource({
      targetKind: "cartridge",
      systemId: "chip8",
      files: SAMPLE_CARTRIDGE_SOURCES.chip8,
      spdx: "GPL-3.0-only",
    }),
    (err) => err && err.status === 400 && /SPDX/i.test(err.message),
  );

  // Path traversal, absolute path, NUL byte, duplicate path
  for (const badFiles of [
    [{ path: "../escape.8o", content: "CLS\n" }],
    [{ path: "/etc/passwd", content: "CLS\n" }],
    [{ path: "main\0.8o", content: "CLS\n" }],
    [{ path: "main.8o", content: "CLS\n" }, { path: "main.8o", content: "CLS\n" }],
  ]) {
    await assert.rejects(
      () => compileSource({ targetKind: "cartridge", systemId: "chip8", files: badFiles }),
      (err) => err && err.status === 400,
    );
  }

  // Invalid commit SHA
  for (const badSha of ["main", "A".repeat(40), "1234"]) {
    await assert.rejects(
      () => compileSource({
        targetKind: "cartridge",
        systemId: "chip8",
        files: SAMPLE_CARTRIDGE_SOURCES.chip8,
        repo: "developing-today/code",
        commit: badSha,
      }),
      (err) => err && err.status === 400 && /commit SHA/i.test(err.message),
    );
  }

  // Guest user and read-only API token rejected from op: "compile_source"
  const db = catalogDb();
  t.after(() => db.close());
  const guest = { id: "guest-1", guest: true };
  const guestRes = await storeResponse(
    postJson({
      op: "compile_source",
      targetKind: "cartridge",
      systemId: "chip8",
      files: SAMPLE_CARTRIDGE_SOURCES.chip8,
    }),
    db,
    guest,
  );
  assert.equal(guestRes.status, 403);

  const readOnlyTokenActor = { id: "u-token", apiToken: true, scopes: ["read"] };
  const scopeRes = await storeResponse(
    postJson({
      op: "compile_source",
      targetKind: "cartridge",
      systemId: "chip8",
      files: SAMPLE_CARTRIDGE_SOURCES.chip8,
    }),
    db,
    readOnlyTokenActor,
  );
  assert.equal(scopeRes.status, 403);
});

test("oracle: op: publish enforces checkTokenScope (403) before source compilation and forwards options.compileService for isolated-builder wasm4 proof", async (t) => {
  const db = catalogDb();
  const graphSqlite = new DatabaseSync(":memory:");
  t.after(() => {
    db.close();
    graphSqlite.close();
  });
  const d1 = makeD1Adapter(graphSqlite);
  const r2 = makeR2Mock();

  // (a) Read-only API token calling op: "publish" with invalid/uncompilable sourceFiles
  // MUST receive HTTP 403 from checkTokenScope, NOT HTTP 400 from early compilation.
  const readOnlyTokenActor = { id: "u-readonly", apiToken: true, scopes: ["read"] };
  const forbiddenPublish = await storeResponse(
    postJson({
      op: "publish",
      sourceFiles: [{ path: "../bad-path.8o", content: "INVALID" }],
      spdx: "GPL-3.0-only",
      listing: {
        namespace: "u-readonly",
        kind: "cartridge",
        systemId: "chip8",
        name: "Should Not Compile",
        title: "Should Not Compile",
      },
    }),
    db,
    readOnlyTokenActor,
  );
  assert.equal(forbiddenPublish.status, 403);

  // (b) Authenticated publisher calling op: "publish" with sourceFiles + valid Ed25519 buildProof
  // for wasm4 (isolated-builder system) with options.compileService MUST succeed and persist provenance.
  const actor = await storeActor("issuer/wasm4-pub", "wasm4@example.org", "owner@example.org", "wasm4@example.org");
  const kp = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const builderHex = hex(await crypto.subtle.exportKey("raw", kp.publicKey));
  const compileService = { builder: builderHex };
  const validWasm4 = new Uint8Array(readFileSync(path.join(EXPLORER_DIR, "platforms/fixtures/wasm4/beacon.wasm")));
  const wasm4Src = [{ path: "src/main.zig", content: "export fn update() void {}\n" }];

  // Step 1: obtain buildPlan via compile_source
  const planRes = await storeResponse(
    postJson({
      op: "compile_source",
      targetKind: "cartridge",
      systemId: "wasm4",
      files: wasm4Src,
      spdx: "MIT",
    }),
    db,
    actor,
    null,
    null,
    { graph: d1, graphBlobs: r2, compileService },
  );
  assert.equal(planRes.status, 200);
  const { buildPlan } = await planRes.json();
  assert.ok(buildPlan && buildPlan.buildKey);

  // Step 2: sign proof statement over canonical buildPlan + artifact bytes
  const record = buildCartridgeProofStatement(buildPlan, validWasm4, Date.now());
  const signature = hex(await crypto.subtle.sign("Ed25519", kp.privateKey, encode(record)));
  const proofJson = {
    record,
    signature,
    base64: Buffer.from(validWasm4).toString("base64"),
  };

  // Step 3: publish via op: "publish" with sourceFiles + buildProof + options.compileService
  const pubRes = await storeResponse(
    postJson({
      op: "publish",
      sourceFiles: wasm4Src,
      spdx: "MIT",
      licenseFiles: [{ filename: "LICENSE-MIT", content: REPO_LICENSE_MIT, spdxId: "MIT" }],
      repo: "developing-today/code",
      dtRepo: DT_REPO_URL,
      commit: COMMIT_SHA,
      buildProof: proofJson,
      listing: {
        namespace: actor.id,
        kind: "cartridge",
        systemId: "wasm4",
        name: "wasm4-proof-publish",
        title: "WASM-4 Proof Publish",
        version: "1.0.0",
        description: "Published via isolated-builder Ed25519 proof in storeResponse.",
        primaryGenre: "arcade",
        genres: ["arcade"],
        platforms: ["Web"],
        required: [],
        optional: [],
        degraded: "",
        audience: "Everyone",
        topology: "local",
        shards: 1,
        image: "",
        video: "",
        launch: "",
        pages: [],
        spdx: "MIT",
        licenseState: "declared",
      },
    }),
    db,
    actor,
    null,
    null,
    { graph: d1, graphBlobs: r2, compileService },
  );
  assert.equal(pubRes.status, 200);
  const pubBody = await pubRes.json();
  assert.ok(pubBody.id);
  assert.ok(pubBody.launch.startsWith("/try/system/wasm4/"));
  assert.equal(pubBody.provenance?.graphPersisted, true);
  assert.ok(pubBody.provenance?.graphIds?.artifactId);
  assert.ok(pubBody.provenance?.graphIds?.sourceId);
  assert.ok(pubBody.provenance?.graphIds?.commitId);
});

test("oracle: op: publish with pre-built base64 validates provenance before catalog.write (HTTP 400, 0 leaked listings, 0 graph objects; 403 for read-only token)", async (t) => {
  const db = catalogDb();
  const graphSqlite = new DatabaseSync(":memory:");
  t.after(() => {
    db.close();
    graphSqlite.close();
  });
  const d1 = makeD1Adapter(graphSqlite);
  const r2 = makeR2Mock();
  const actor = await storeActor("issuer/atomic-pub", "atomic@example.org", "owner@example.org", "atomic@example.org");

  const compiled = await compileSource({
    targetKind: "cartridge",
    systemId: "chip8",
    files: SAMPLE_CARTRIDGE_SOURCES.chip8,
    spdx: "MIT",
  });
  assert.equal(compiled.ok, true);

  const makePayload = (name, overrides) => ({
    op: "publish",
    filename: `${name}.ch8`,
    base64: compiled.artifactBase64,
    listing: {
      namespace: actor.id,
      kind: "cartridge",
      name,
      title: name,
      version: "1.0.0",
      description: "Pre-built cartridge provenance validation probe",
      primaryGenre: "arcade",
      genres: ["arcade"],
      platforms: ["Web"],
      required: [],
      optional: [],
      degraded: "",
      audience: "Testers",
      topology: "local",
      shards: 1,
      capacity: null,
      tickRate: null,
      serverFps: null,
      minFps: null,
      recommendedFps: null,
      image: "",
      video: "",
      launch: "",
      pages: [],
      systemId: "chip8",
      spdx: "MIT",
      licenseState: "declared",
      cartridgeSha256: compiled.artifactSha256,
    },
    repo: "developing-today/code",
    ...overrides,
  });

  // Read-only API token must still get HTTP 403 (checkTokenScope runs before buildPublishProvenanceGraph)
  const readOnlyTokenActor = { id: actor.id, apiToken: true, scopes: ["read"] };
  const scopeRes = await storeResponse(
    postJson(makePayload("scope-leak-probe", { dtRepo: "https://git.security.cab\\..\\evil" })),
    db,
    readOnlyTokenActor,
    null,
    null,
    { graph: d1, graphBlobs: r2 },
  );
  assert.equal(scopeRes.status, 403);

  const badCases = [
    { name: "leak-backslash-dtrepo", overrides: { dtRepo: "https://git.security.cab\\..\\evil" } },
    { name: "leak-pct2f-dtrepo", overrides: { dtRepo: "https://git.security.cab/org/..%2f.." } },
    { name: "leak-gpl3-spdx", overrides: { spdx: "GPL-3.0-only" } },
  ];

  for (const tc of badCases) {
    const res = await storeResponse(
      postJson(makePayload(tc.name, tc.overrides)),
      db,
      actor,
      null,
      null,
      { graph: d1, graphBlobs: r2 },
    );
    assert.equal(res.status, 400, `${tc.name} must return HTTP 400`);
  }

  // Verify 0 leaked listings in GET /try/store/api
  const listRes = await storeResponse(
    new Request("https://example.org/try/store/api"),
    db,
    actor,
    null,
    null,
    { graph: d1, graphBlobs: r2 },
  );
  assert.equal(listRes.status, 200);
  const { listings } = await listRes.json();
  const leakedNames = new Set(["scope-leak-probe", ...badCases.map((tc) => tc.name)]);
  const leaked = listings.filter((item) => leakedNames.has(item.name));
  assert.equal(leaked.length, 0, `expected 0 leaked listings, found: ${JSON.stringify(leaked)}`);

  // Verify 0 graph objects persisted (objects table was never even initialized/written)
  const tables = graphSqlite
    .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'objects'")
    .all();
  if (tables.length > 0) {
    const countRow = graphSqlite.prepare("SELECT COUNT(*) AS n FROM objects").get();
    assert.equal(countRow.n, 0, "expected 0 persisted graph objects");
  }
  assert.equal(r2.putCount, 0, "expected 0 R2 blob puts");
});

test("oracle: createLiveCompileService validates builder/isolate keys, Service Fetcher, HTTPS URL, Bearer token, and fails closed on bad remote responses", async () => {
  const validPub = "a1b2c3d4".repeat(8);
  const validIso = "f0e1d2c3".repeat(8);
  const minimalWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const dummySig = "ab".repeat(64);

  assert.equal(isHex64(validPub), true);
  assert.equal(isHex64(validPub.toUpperCase()), false);
  assert.equal(isHex64("not-hex"), false);

  // Empty / malformed env -> null
  assert.equal(createLiveCompileService(null), null);
  assert.equal(createLiveCompileService(undefined), null);
  assert.equal(createLiveCompileService({}), null);
  assert.equal(createLiveCompileService({ COMPILE_BUILDER_PUBLIC_KEY: "deadbeef" }), null);
  assert.equal(createLiveCompileService({ COMPILE_BUILDER_PUBLIC_KEY: "g".repeat(64) }), null);
  assert.equal(createLiveCompileService({ COMPILE_SERVICE_URL: "http://insecure.example.org" }), null);
  assert.equal(createLiveCompileService({ COMPILE_SERVICE_URL: "javascript:alert(1)" }), null);

  // Valid pubkey (trimmed & lowercased) + isolate
  const pubOnly = createLiveCompileService({
    COMPILE_BUILDER_PUBLIC_KEY: `  ${validPub.toUpperCase()} \n`,
    COMPILE_BUILDER_ISOLATE: ` ${validIso.toUpperCase()} `,
  });
  assert.ok(pubOnly);
  assert.equal(pubOnly.builder, validPub);
  assert.equal(pubOnly.isolate, validIso);
  assert.equal(pubOnly.remoteCompile, undefined);

  // Malformed COMPILE_BUILDER_ISOLATE / COMPILE_SERVICE_URL / COMPILE_SERVICE_TOKEN MUST fail closed (null)
  assert.equal(
    createLiveCompileService({
      COMPILE_BUILDER_PUBLIC_KEY: validPub,
      COMPILE_BUILDER_ISOLATE: "short",
    }),
    null,
  );
  assert.equal(
    createLiveCompileService({
      COMPILE_BUILDER_PUBLIC_KEY: "a".repeat(64),
      COMPILE_BUILDER_ISOLATE: "bad-isolate-not-64-hex",
    }),
    null,
  );
  assert.equal(
    createLiveCompileService({
      COMPILE_BUILDER_PUBLIC_KEY: validPub,
      COMPILE_SERVICE_URL: "http://insecure.example.org",
    }),
    null,
  );
  assert.equal(
    createLiveCompileService({
      COMPILE_BUILDER_PUBLIC_KEY: validPub,
      COMPILE_SERVICE_TOKEN: "bad\r\nheader",
    }),
    null,
  );
  // Truly unset optional isolate ("") is treated as unpinned
  const unsetIso = createLiveCompileService({
    COMPILE_BUILDER_PUBLIC_KEY: validPub,
    COMPILE_BUILDER_ISOLATE: "",
    COMPILE_SERVICE_SVC: "",
    COMPILE_SERVICE_URL: "",
    COMPILE_SERVICE_TOKEN: "",
  });
  assert.equal(unsetIso?.builder, validPub);
  assert.equal(unsetIso?.isolate, undefined);
  assert.equal(unsetIso?.remoteCompile, undefined);

  // Whitespace-only / control-only env vars MUST fail closed (null), never silently dropping auth or isolate pinning
  for (const blank of ["   ", "\t", "\r\n", "\n"]) {
    assert.equal(
      createLiveCompileService({
        COMPILE_BUILDER_PUBLIC_KEY: validPub,
        COMPILE_SERVICE_URL: "https://builder.example.com",
        COMPILE_SERVICE_TOKEN: blank,
      }),
      null,
      `COMPILE_SERVICE_TOKEN=${JSON.stringify(blank)} must fail closed`,
    );
    assert.equal(
      createLiveCompileService({
        COMPILE_BUILDER_PUBLIC_KEY: validPub,
        COMPILE_BUILDER_ISOLATE: blank,
      }),
      null,
      `COMPILE_BUILDER_ISOLATE=${JSON.stringify(blank)} must fail closed`,
    );
    assert.equal(
      createLiveCompileService({
        COMPILE_BUILDER_PUBLIC_KEY: blank,
        COMPILE_SERVICE_URL: "https://builder.example.com",
      }),
      null,
      `COMPILE_BUILDER_PUBLIC_KEY=${JSON.stringify(blank)} must fail closed`,
    );
    assert.equal(
      createLiveCompileService({
        COMPILE_BUILDER_PUBLIC_KEY: validPub,
        COMPILE_SERVICE_URL: blank,
      }),
      null,
      `COMPILE_SERVICE_URL=${JSON.stringify(blank)} must fail closed`,
    );
  }

  // Malformed COMPILE_SERVICE_SVC (non-object or missing .fetch function) MUST fail closed (null)
  for (const badSvc of [{ notFetch: true }, {}, "bad", "   ", 123, true, () => {}]) {
    assert.equal(
      createLiveCompileService({
        COMPILE_BUILDER_PUBLIC_KEY: validPub,
        COMPILE_SERVICE_SVC: badSvc,
      }),
      null,
      `COMPILE_SERVICE_SVC=${typeof badSvc === "function" ? "fn" : JSON.stringify(badSvc)} must fail closed`,
    );
  }

  // COMPILE_SERVICE_SVC transport + Bearer token
  let capturedUrl = null;
  let capturedAuth = null;
  let capturedBody = null;
  const svcMock = {
    async fetch(url, init) {
      capturedUrl = url;
      capturedAuth = init.headers.authorization;
      capturedBody = JSON.parse(init.body);
      return Response.json({
        base64: Buffer.from(minimalWasm).toString("base64"),
        signature: dummySig,
        at: 1_700_000_000_000,
        builder: validPub.toUpperCase(),
        isolate: validIso,
      });
    },
  };
  const withSvc = createLiveCompileService({
    COMPILE_BUILDER_PUBLIC_KEY: validPub,
    COMPILE_BUILDER_ISOLATE: validIso,
    COMPILE_SERVICE_SVC: svcMock,
    COMPILE_SERVICE_TOKEN: "secret-builder-token",
  });
  assert.equal(typeof withSvc.remoteCompile, "function");
  const svcProof = await withSvc.remoteCompile({
    targetKind: "roc",
    systemId: null,
    entry: "apps/demo/web/main.roc",
    files: [{ path: "apps/demo/web/main.roc", bytes: encode("app [program] {}") }],
    plan: { schema: "id.roc.source-plan/v1" },
  });
  assert.equal(capturedUrl, "https://compile-service.internal/compile");
  assert.equal(capturedAuth, "Bearer secret-builder-token");
  assert.equal(capturedBody.targetKind, "roc");
  assert.equal(capturedBody.files[0].path, "apps/demo/web/main.roc");
  assert.deepEqual(svcProof.artifactBytes, minimalWasm);
  assert.equal(svcProof.signature, dummySig);
  assert.equal(svcProof.builder, validPub);
  assert.equal(svcProof.isolate, validIso);

  // COMPILE_SERVICE_URL (https://) + Bearer token via global fetch
  const origFetch = globalThis.fetch;
  let fetchedUrl = null;
  let fetchedAuth = null;
  globalThis.fetch = async (url, init) => {
    fetchedUrl = url;
    fetchedAuth = init.headers.authorization;
    return Response.json({
      base64: Buffer.from(minimalWasm).toString("base64"),
      signature: dummySig,
      at: 1_700_000_000_000,
    });
  };
  try {
    const withUrl = createLiveCompileService({
      COMPILE_BUILDER_PUBLIC_KEY: validPub,
      COMPILE_SERVICE_URL: "https://builder.example.org/v1/",
      COMPILE_SERVICE_TOKEN: "url-token",
    });
    const urlProof = await withUrl.remoteCompile({ targetKind: "cartridge", systemId: "wasm4", files: [], plan: {} });
    assert.equal(fetchedUrl, "https://builder.example.org/v1/compile");
    assert.equal(fetchedAuth, "Bearer url-token");
    assert.deepEqual(urlProof.bytes, minimalWasm);
  } finally {
    globalThis.fetch = origFetch;
  }

  // Fail-closed remoteCompile cases: non-2xx, bad JSON, missing bytes, bad signature, oversized response
  const badResponses = [
    () => new Response("internal error", { status: 500 }),
    () => new Response("{not-json", { status: 200 }),
    () => Response.json({ signature: dummySig }),
    () => Response.json({ base64: Buffer.from(minimalWasm).toString("base64"), signature: "bad" }),
    () => new Response(JSON.stringify({ base64: "AAAA", signature: dummySig }), {
      status: 200,
      headers: { "content-length": String(20 * 1024 * 1024) },
    }),
  ];
  for (const makeResp of badResponses) {
    const badSvc = createLiveCompileService({
      COMPILE_BUILDER_PUBLIC_KEY: validPub,
      COMPILE_SERVICE_SVC: { fetch: async () => makeResp() },
    });
    await assert.rejects(
      () => badSvc.remoteCompile({ targetKind: "roc", files: [], plan: {} }),
      (err) => err && err.status === 502,
    );
  }
});

test("oracle: live HTTP Roc id.roc.source-plan/v1 Ed25519 proof admission verifies genuine proofs and rejects all tampering fail-closed", async () => {
  const kp = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const wrongKp = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const builderPub = hex(await crypto.subtle.exportKey("raw", kp.publicKey));
  const isolateDigest = "c0ffee01".repeat(8);
  const service = createLiveCompileService({
    COMPILE_BUILDER_PUBLIC_KEY: builderPub,
    COMPILE_BUILDER_ISOLATE: isolateDigest,
  });

  const rocFiles = [
    {
      path: "apps/demo/web/main.roc",
      content: 'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }\nprogram = 42\n',
    },
  ];
  const now = 1_750_000_000_000;
  // Valid minimal WebAssembly 1.0 module
  const validWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

  // Step 1: obtain deterministic id.roc.source-plan/v1 without proof
  const planRes = await compileSource({
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: rocFiles,
    spdx: "MIT",
    service,
  });
  assert.equal(planRes.ok, false);
  assert.equal(planRes.status, "isolated-build-required");
  assert.equal(planRes.buildPlan?.schema, "id.roc.source-plan/v1");

  // Step 2: sign canonical buildRocSourcePlanProofStatement bound to isolateDigest
  const stmt = buildRocSourcePlanProofStatement(planRes.buildPlan, validWasm, now, isolateDigest);
  const sig = hex(await crypto.subtle.sign("Ed25519", kp.privateKey, encode(stmt)));

  const admitted = await compileSource({
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: rocFiles,
    spdx: "MIT",
    licenseFiles: [{ filename: "LICENSE-MIT", content: REPO_LICENSE_MIT, spdxId: "MIT" }],
    repo: "developing-today/code",
    commit: COMMIT_SHA,
    service,
    options: { now, maxSkewMs: 60_000 },
    buildProof: {
      base64: Buffer.from(validWasm).toString("base64"),
      signature: sig,
      at: now,
      record: stmt,
      builder: builderPub,
      isolate: isolateDigest,
    },
  });
  assert.equal(admitted.ok, true);
  assert.equal(admitted.compiled, true);
  assert.equal(admitted.proofVerified, true);
  assert.equal(admitted.status, "compiled");
  assert.equal(admitted.compilerMode, "isolated-proof");
  assert.deepEqual(admitted.artifactBytes, validWasm);
  assert.equal(admitted.filename, "app.wasm");
  assert.equal(admitted.size, validWasm.byteLength);
  assert.match(admitted.sha256, /^[0-9a-f]{64}$/);
  assert.equal(admitted.plan.planKey, planRes.buildPlan.planKey);
  assert.ok(admitted.graphIds.artifactId);
  assert.ok(admitted.graphIds.buildId);
  assert.ok(admitted.graphIds.commitId);

  // Fail-closed negative checks:
  // 1. Tampered artifact bytes
  const tamperedWasm = new Uint8Array([...validWasm, 0x00]);
  await assert.rejects(
    () => compileSource({
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: rocFiles,
      service,
      options: { now },
      buildProof: { bytes: tamperedWasm, signature: sig, at: now, record: stmt, isolate: isolateDigest },
    }),
    (err) => err && err.status === 400 && err.code === "proof_mismatch",
  );

  // 2. Tampered plan (modified source file vs signed plan)
  const modifiedRocFiles = [
    {
      path: "apps/demo/web/main.roc",
      content: 'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }\nprogram = 999\n',
    },
  ];
  await assert.rejects(
    () => compileSource({
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: modifiedRocFiles,
      service,
      options: { now },
      buildProof: { bytes: validWasm, signature: sig, at: now, record: stmt, isolate: isolateDigest },
    }),
    (err) => err && err.status === 400 && err.code === "proof_mismatch",
  );

  // 3. Forged signature (signed by untrusted keypair)
  const forgedSig = hex(await crypto.subtle.sign("Ed25519", wrongKp.privateKey, encode(stmt)));
  await assert.rejects(
    () => compileSource({
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: rocFiles,
      service,
      options: { now },
      buildProof: { bytes: validWasm, signature: forgedSig, at: now, record: stmt, isolate: isolateDigest },
    }),
    (err) => err && err.status === 400 && err.code === "invalid_proof_signature",
  );

  // 4. Non-WASM header (even if validly signed by trusted builder!)
  const nonWasm = encode("NOT_A_WASM_BINARY_123456");
  const nonWasmStmt = buildRocSourcePlanProofStatement(planRes.buildPlan, nonWasm, now, isolateDigest);
  const nonWasmSig = hex(await crypto.subtle.sign("Ed25519", kp.privateKey, encode(nonWasmStmt)));
  await assert.rejects(
    () => compileSource({
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: rocFiles,
      service,
      options: { now },
      buildProof: { bytes: nonWasm, signature: nonWasmSig, at: now, record: nonWasmStmt, isolate: isolateDigest },
    }),
    (err) => err && err.status === 400 && err.code === "invalid_wasm_magic",
  );

  // 5. Expired timestamp (> 60s skew in past or future)
  const staleAt = now - 61_000;
  const staleStmt = buildRocSourcePlanProofStatement(planRes.buildPlan, validWasm, staleAt, isolateDigest);
  const staleSig = hex(await crypto.subtle.sign("Ed25519", kp.privateKey, encode(staleStmt)));
  await assert.rejects(
    () => compileSource({
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: rocFiles,
      service,
      options: { now, maxSkewMs: 60_000 },
      buildProof: { bytes: validWasm, signature: staleSig, at: staleAt, record: staleStmt, isolate: isolateDigest },
    }),
    (err) => err && err.status === 400 && err.code === "proof_expired",
  );

  // 6. Isolate mismatch
  await assert.rejects(
    () => compileSource({
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: rocFiles,
      service,
      options: { now },
      buildProof: { bytes: validWasm, signature: sig, at: now, record: stmt, isolate: "0".repeat(64) },
    }),
    (err) => err && err.status === 400 && err.code === "isolate_mismatch",
  );

  // 7. Missing service.builder
  await assert.rejects(
    () => compileSource({
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: rocFiles,
      service: null,
      options: { now },
      buildProof: { bytes: validWasm, signature: sig, at: now, record: stmt },
    }),
    (err) => err && err.status === 400 && err.code === "missing_builder_key",
  );
});

test("oracle: remoteCompile dispatches Roc and isolated-builder cartridges (wasm4 .zig, gba .zig) and always verifies Ed25519 signatures fail-closed", async () => {
  const kp = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const attackerKp = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const builderPub = hex(await crypto.subtle.exportKey("raw", kp.publicKey));
  const wasm4Fixture = new Uint8Array(readFileSync(path.join(EXPLORER_DIR, "platforms/fixtures/wasm4/beacon.wasm")));
  const gbaFixture = new Uint8Array(readFileSync(path.join(EXPLORER_DIR, "platforms/fixtures/gba/homebrew.gba")));
  const validRocWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

  const makeRemoteService = (signingKey) =>
    createLiveCompileService({
      COMPILE_BUILDER_PUBLIC_KEY: builderPub,
      COMPILE_SERVICE_SVC: {
        async fetch(_url, init) {
          const req = JSON.parse(init.body);
          const at = Date.now();
          if (req.targetKind === "roc") {
            const record = buildRocSourcePlanProofStatement(req.plan, validRocWasm, at);
            const signature = hex(await crypto.subtle.sign("Ed25519", signingKey, encode(record)));
            return Response.json({
              base64: Buffer.from(validRocWasm).toString("base64"),
              signature,
              at,
              record,
              builder: builderPub,
            });
          }
          const fixture = req.systemId === "gba" ? gbaFixture : wasm4Fixture;
          const record = buildCartridgeProofStatement(req.plan, fixture, at);
          const signature = hex(await crypto.subtle.sign("Ed25519", signingKey, encode(record)));
          return Response.json({
            base64: Buffer.from(fixture).toString("base64"),
            signature,
            at,
            record,
            builder: builderPub,
          });
        },
      },
    });

  const trustedSvc = makeRemoteService(kp.privateKey);
  const forgedSvc = makeRemoteService(attackerKp.privateKey);

  // 1. Roc remote compile: valid -> admitted; forged -> rejected fail-closed
  const rocFiles = [
    {
      path: "apps/remote/web/main.roc",
      content: 'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }\nprogram = 7\n',
    },
  ];
  const rocOk = await compileSource({
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: rocFiles,
    spdx: "MIT",
    service: trustedSvc,
  });
  assert.equal(rocOk.ok, true);
  assert.equal(rocOk.compiled, true);
  assert.equal(rocOk.proofVerified, true);
  assert.deepEqual(rocOk.artifactBytes, validRocWasm);

  await assert.rejects(
    () => compileSource({ targetKind: "roc", profile: "roc-web-wasm", files: rocFiles, spdx: "MIT", service: forgedSvc }),
    (err) => err && err.status === 400 && err.code === "invalid_proof_signature",
  );

  // 2. WASM-4 .zig remote compile: valid -> admitted; forged -> rejected fail-closed
  const wasm4Zig = [{ path: "src/main.zig", content: "export fn update() void {}\n" }];
  const wasm4Ok = await compileSource({
    targetKind: "cartridge",
    systemId: "wasm4",
    files: wasm4Zig,
    spdx: "MIT",
    service: trustedSvc,
  });
  assert.equal(wasm4Ok.ok, true);
  assert.equal(wasm4Ok.compiled, true);
  assert.equal(wasm4Ok.proofVerified, true);
  assert.deepEqual(wasm4Ok.artifactBytes, wasm4Fixture);

  await assert.rejects(
    () => compileSource({ targetKind: "cartridge", systemId: "wasm4", files: wasm4Zig, spdx: "MIT", service: forgedSvc }),
    (err) => err && err.status === 400 && err.code === "invalid_proof_signature",
  );

  // 3. GBA .zig remote compile: valid -> admitted; forged -> rejected fail-closed
  const gbaZig = [{ path: "src/main.zig", content: "export fn main() void {}\n" }];
  const gbaOk = await compileSource({
    targetKind: "cartridge",
    systemId: "gba",
    files: gbaZig,
    spdx: "MIT",
    service: trustedSvc,
  });
  assert.equal(gbaOk.ok, true);
  assert.equal(gbaOk.compiled, true);
  assert.equal(gbaOk.proofVerified, true);
  assert.deepEqual(gbaOk.artifactBytes, gbaFixture);

  await assert.rejects(
    () => compileSource({ targetKind: "cartridge", systemId: "gba", files: gbaZig, spdx: "MIT", service: forgedSvc }),
    (err) => err && err.status === 400 && err.code === "invalid_proof_signature",
  );
});

test("oracle: clean-room pure-ESM .wat compiler compiles executable WASM-4 and MicroW8 cartridges and fails closed on malformed .wat", async () => {
  // 1. WASM-4 .wat cartridge (imports env.memory + env.rect, uses globals, data, flat + folded ops, loop/if, exports update)
  const wasm4Wat = `
    ;; Clean-room WASM-4 WAT demo
    (; nested (; block ;) comment ;)
    (module
      (import "env" "memory" (memory 1))
      (import "env" "rect" (func $rect (param i32 i32 i32 i32)))
      (global $frame (mut i32) (i32.const 0))
      (data (i32.const 0x100) "W4\\00\\ff")

      (func $step (param $n i32) (result i32)
        (local $acc i32)
        (local $i i32)
        (local.set $acc (i32.const 0))
        (local.set $i (i32.const 0))
        (block $done
          (loop $again
            (br_if $done (i32.ge_u (local.get $i) (local.get $n)))
            (local.set $acc (i32.add (local.get $acc) (i32.const 2)))
            (local.set $i (i32.add (local.get $i) (i32.const 1)))
            (br $again)
          )
        )
        (if (result i32) (i32.gt_s (local.get $acc) (i32.const 0))
          (then (local.get $acc))
          (else (i32.const 4))
        )
      )

      (func (export "update")
        (local $x i32)
        ;; Set WASM-4 DRAW_COLORS at 0x0014 to 0x0023
        (i32.store16 (i32.const 0x14) (i32.const 0x0023))
        ;; Advance frame counter and compute x via helper
        (global.set $frame (i32.add (global.get $frame) (i32.const 1)))
        local.get $x
        drop
        (local.set $x (call $step (global.get $frame)))
        (call $rect (local.get $x) (i32.const 16) (i32.const 24) (i32.const 24))
      )
    )
  `;

  const w4Compiled = await compileSource({
    targetKind: "cartridge",
    systemId: "wasm4",
    files: [{ path: "src/demo.wat", content: wasm4Wat }],
    spdx: "MIT",
  });
  assert.equal(w4Compiled.ok, true);
  assert.equal(w4Compiled.status, "compiled");
  assert.equal(w4Compiled.compilerMode, "in-runtime");
  assert.equal(w4Compiled.artifactFilename, "demo.wasm");
  assert.equal(validateCartridgeArtifact("wasm4", w4Compiled.artifactBytes).ok, true);

  // Compile and execute the generated WASM-4 binary with real WebAssembly.Instance
  const w4Mod = new WebAssembly.Module(w4Compiled.artifactBytes);
  const w4Mem = new WebAssembly.Memory({ initial: 1, maximum: 1 });
  const rectCalls = [];
  const w4Inst = new WebAssembly.Instance(w4Mod, {
    env: {
      memory: w4Mem,
      rect: (x, y, w, h) => rectCalls.push([x, y, w, h]),
    },
  });
  const w4View = new Uint8Array(w4Mem.buffer);
  assert.deepEqual(Array.from(w4View.subarray(0x100, 0x104)), [0x57, 0x34, 0x00, 0xff]);
  w4Inst.exports.update();
  w4Inst.exports.update();
  assert.equal(w4View[0x14] | (w4View[0x15] << 8), 0x0023);
  assert.deepEqual(rectCalls, [
    [2, 16, 24, 24],
    [4, 16, 24, 24],
  ]);

  // 2. MicroW8 .wat cartridge (exports memory + upd, writes framebuffer at 0x00078 using f32 & loop ops)
  const mw8Wat = `
    (module
      (memory (export "memory") 2 4)
      (global $color (mut i32) (i32.const 10))
      (data (i32.const 0x14000) "\\01\\02\\03\\04")
      (func $plot (param $idx i32) (param $c i32)
        (i32.store8 offset=0x78 (local.get $idx) (local.get $c))
      )
      (func $upd
        (local $i i32)
        (local $c i32)
        (local.set $c
          (i32.add
            (global.get $color)
            (i32.trunc_f32_s (f32.add (f32.const 1.5) (f32.const 2.5)))
          )
        )
        (block $exit
          (loop $fill
            (br_if $exit (i32.ge_u (local.get $i) (i32.const 8)))
            (call $plot (local.get $i) (i32.add (local.get $c) (local.get $i)))
            (local.set $i (i32.add (local.get $i) (i32.const 1)))
            (br $fill)
          )
        )
      )
      (export "upd" (func $upd))
    )
  `;

  const mw8Compiled = await compileSource({
    targetKind: "cartridge",
    systemId: "microw8",
    files: [{ path: "cart.wat", content: mw8Wat }],
    spdx: "MIT",
  });
  assert.equal(mw8Compiled.ok, true);
  assert.equal(mw8Compiled.status, "compiled");
  assert.equal(mw8Compiled.compilerMode, "in-runtime");
  assert.equal(mw8Compiled.artifactFilename, "cart.wasm");
  assert.equal(validateCartridgeArtifact("microw8", mw8Compiled.artifactBytes).ok, true);

  const mw8Mod = new WebAssembly.Module(mw8Compiled.artifactBytes);
  const mw8Inst = new WebAssembly.Instance(mw8Mod, {});
  mw8Inst.exports.upd();
  const mw8Mem = new Uint8Array(mw8Inst.exports.memory.buffer);
  assert.deepEqual(Array.from(mw8Mem.subarray(0x14000, 0x14004)), [1, 2, 3, 4]);
  // color = 10 + trunc(1.5 + 2.5) = 14; pixels 0..7 = 14..21
  assert.deepEqual(Array.from(mw8Mem.subarray(0x78, 0x80)), [14, 15, 16, 17, 18, 19, 20, 21]);

  // 3. Malformed and policy-violating .wat MUST fail closed
  const badWats = [
    ["wasm4", "(module (func (export \"update\") (i32.const 1)"], // unbalanced paren
    ["wasm4", "(module (func (export \"update\") (bogus.op)))"], // unknown opcode
    ["wasm4", "(module (func (export \"update\") (call $missing)))"], // unknown identifier
    ["wasm4", "(; unterminated comment (module)"], // unclosed block comment
    ["wasm4", "(module (memory (export \"memory\") 1 1) (func (export \"update\")))"], // wasm4 forbids guest memory
    ["wasm4", "(module (import \"env\" \"evil\" (func $e)) (func (export \"update\") (call $e)))"], // disallowed import
    ["microw8", "(module (memory (export \"memory\") 8 8) (func (export \"upd\")))"], // microw8 > 4 pages
    ["microw8", "(module (memory (export \"memory\") 1 4) (func $s) (start $s))"], // start section forbidden
  ];
  for (const [sys, src] of badWats) {
    const res = await compileCartridgeSource({
      systemId: sys,
      files: [{ path: "bad.wat", content: src }],
    });
    assert.equal(res.ok, false, `expected ${sys} malformed/disallowed WAT to fail closed: ${src}`);
  }

  // 4. Flat-syntax WAT instructions (flat block/loop/if/else/end, local.tee, select, i32 bitwise/shift/div/rem/load/load8_u, i64/f64)
  const flatWat = `
    (module
      (memory (export "memory") 1 4)
      (func (export "upd"))
      (func (export "calc") (param $a i32) (param $b i32) (result i32)
        (local $tmp i32)
        local.get $a
        i32.const 1
        i32.shl
        local.tee $tmp
        local.get $b
        i32.or
        i32.const 0xff
        i32.and
        local.set $tmp
        i32.const 0
        local.get $tmp
        i32.store
        i32.const 0
        i32.load8_u
        i32.const 5
        i32.gt_u
        if (result i32)
          local.get $tmp
          i32.const 2
          i32.div_s
        else
          local.get $tmp
          i32.const 3
          i32.rem_u
        end
        nop
        return
      )
    )
  `;
  const flatCompiled = await compileCartridgeSource({
    systemId: "microw8",
    files: [{ path: "flat.wat", content: flatWat }],
  });
  assert.equal(flatCompiled.ok, true, `flat WAT compile failed: ${flatCompiled.reason}`);
  const flatInst = new WebAssembly.Instance(new WebAssembly.Module(flatCompiled.artifactBytes), {});
  // a=5 -> (5<<1)=10, 10|3=11, 11&0xff=11, >5 -> 11/2 = 5
  assert.equal(flatInst.exports.calc(5, 3), 5);
  // a=1 -> (1<<1)=2, 2|1=3, 3&0xff=3, <=5 -> 3%3 = 0
  assert.equal(flatInst.exports.calc(1, 1), 0);
});

test("oracle: storeResponse integrates createLiveCompileService for live HTTP Roc Ed25519 proof and in-runtime WASM-4 .wat publish", async (t) => {
  const db = catalogDb();
  const graphSqlite = new DatabaseSync(":memory:");
  t.after(() => {
    db.close();
    graphSqlite.close();
  });
  const d1 = makeD1Adapter(graphSqlite);
  const r2 = makeR2Mock();
  const actor = await storeActor("issuer/live-compile", "live@example.org", "owner@example.org", "live@example.org");

  const kp = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const builderPub = hex(await crypto.subtle.exportKey("raw", kp.publicKey));
  const compileService = createLiveCompileService({ COMPILE_BUILDER_PUBLIC_KEY: builderPub });
  const rocFiles = [
    {
      path: "apps/http-roc/web/main.roc",
      content: 'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }\nprogram = 123\n',
    },
  ];
  const validRocWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

  // 1. Get Roc source plan via storeResponse op: "compile_source"
  const planRes = await storeResponse(
    postJson({ op: "compile_source", targetKind: "roc", profile: "roc-web-wasm", files: rocFiles, spdx: "MIT" }),
    db,
    actor,
    null,
    null,
    { graph: d1, graphBlobs: r2, compileService },
  );
  assert.equal(planRes.status, 200);
  const planBody = await planRes.json();
  assert.equal(planBody.ok, false);
  assert.equal(planBody.status, "isolated-build-required");

  // 2. Submit Ed25519 proof without explicit `record` (using `at` + `base64` + `signature`)
  const at = Date.now();
  const stmt = buildRocSourcePlanProofStatement(planBody.buildPlan, validRocWasm, at);
  const signature = hex(await crypto.subtle.sign("Ed25519", kp.privateKey, encode(stmt)));
  const compileRes = await storeResponse(
    postJson({
      op: "compile_source",
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: rocFiles,
      spdx: "MIT",
      buildProof: {
        base64: Buffer.from(validRocWasm).toString("base64"),
        signature,
        at,
      },
    }),
    db,
    actor,
    null,
    null,
    { graph: d1, graphBlobs: r2, compileService },
  );
  assert.equal(compileRes.status, 200);
  const compileBody = await compileRes.json();
  assert.equal(compileBody.ok, true);
  assert.equal(compileBody.status, "compiled");
  assert.equal(compileBody.compilerMode, "isolated-proof");
  assert.equal(compileBody.graphPersisted, true);

  // 3. Publish WASM-4 .wat cartridge directly with zero buildProof via op: "publish"
  const watRes = await storeResponse(
    postJson({
      op: "publish",
      sourceFiles: [
        {
          path: "game.wat",
          content: '(module (import "env" "memory" (memory 1)) (func (export "update") (i32.store8 (i32.const 0xa0) (i32.const 3))))',
        },
      ],
      spdx: "MIT",
      listing: {
        namespace: actor.id,
        kind: "cartridge",
        systemId: "wasm4",
        name: "wasm4-wat-live",
        title: "WASM-4 WAT Live",
        version: "1.0.0",
        description: "Compiled in-runtime from pure WAT source.",
        primaryGenre: "arcade",
        genres: ["arcade"],
        platforms: ["Web"],
        required: [],
        optional: [],
        degraded: "",
        audience: "Everyone",
        topology: "local",
        shards: 1,
        image: "",
        video: "",
        launch: "",
        pages: [],
        spdx: "MIT",
        licenseState: "declared",
      },
    }),
    db,
    actor,
    null,
    null,
    { graph: d1, graphBlobs: r2, compileService },
  );
  assert.equal(watRes.status, 200);
  const watBody = await watRes.json();
  assert.ok(watBody.id);
  assert.ok(watBody.launch.startsWith("/try/system/wasm4/"));
  assert.equal(watBody.provenance?.graphPersisted, true);
});

test("oracle: Defect #3 regression — Roc buildProof Ed25519 signature cryptographically binds isolate digest (spoofing outer proof.isolate fails closed)", async () => {
  const kp = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const builderPub = hex(await crypto.subtle.exportKey("raw", kp.publicKey));
  const isoA = "1".repeat(64);
  const isoB = "2".repeat(64);
  const now = 1_750_000_000_000;
  const validWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const rocFiles = [
    {
      path: "src/game.roc",
      content: 'app [init, step] { pf: platform "../examples/roc-world/platform.roc" }\ninit = 0\nstep = \\s -> s\n',
    },
  ];

  const planRes = await compileSource({
    targetKind: "roc",
    profile: "roc-world-wasm",
    files: rocFiles,
    spdx: "MIT",
    service: { builder: builderPub, isolate: isoA },
  });
  assert.equal(planRes.ok, false);
  assert.equal(planRes.status, "isolated-build-required");

  // Sign a genuine proof for isoB
  const stmtB = buildRocSourcePlanProofStatement(planRes.buildPlan, validWasm, now, isoB);
  assert.equal(JSON.parse(stmtB).isolate, isoB);
  const sigB = hex(await crypto.subtle.sign("Ed25519", kp.privateKey, encode(stmtB)));
  const proofFromIsoB = {
    bytes: validWasm,
    signature: sigB,
    at: now,
    builder: builderPub,
    isolate: isoB,
  };

  // Attack 1: Overwrite outer proof.isolate from isoB -> isoA without re-signing (no record field)
  await assert.rejects(
    () => compileSource({
      targetKind: "roc",
      profile: "roc-world-wasm",
      files: rocFiles,
      spdx: "MIT",
      service: { builder: builderPub, isolate: isoA },
      options: { now },
      buildProof: { ...proofFromIsoB, isolate: isoA },
    }),
    (err) => err && err.status === 400 && err.code === "invalid_proof_signature",
  );

  // Attack 2: Overwrite outer proof.isolate -> isoA AND forge record string for isoA without re-signing
  const stmtA = buildRocSourcePlanProofStatement(planRes.buildPlan, validWasm, now, isoA);
  assert.equal(JSON.parse(stmtA).isolate, isoA);
  await assert.rejects(
    () => compileSource({
      targetKind: "roc",
      profile: "roc-world-wasm",
      files: rocFiles,
      spdx: "MIT",
      service: { builder: builderPub, isolate: isoA },
      options: { now },
      buildProof: { ...proofFromIsoB, isolate: isoA, record: stmtA },
    }),
    (err) => err && err.status === 400 && err.code === "invalid_proof_signature",
  );

  // Attack 3: Overwrite outer proof.isolate -> isoA while retaining stmtB record
  await assert.rejects(
    () => compileSource({
      targetKind: "roc",
      profile: "roc-world-wasm",
      files: rocFiles,
      spdx: "MIT",
      service: { builder: builderPub, isolate: isoA },
      options: { now },
      buildProof: { ...proofFromIsoB, isolate: isoA, record: stmtB },
    }),
    (err) => err && err.status === 400 && err.code === "proof_mismatch",
  );

  // Attack 4: Proof signed without any isolate cannot be replayed against an isolate-pinned service
  const stmtUnpinned = buildRocSourcePlanProofStatement(planRes.buildPlan, validWasm, now);
  assert.equal("isolate" in JSON.parse(stmtUnpinned), false);
  const sigUnpinned = hex(await crypto.subtle.sign("Ed25519", kp.privateKey, encode(stmtUnpinned)));
  await assert.rejects(
    () => compileSource({
      targetKind: "roc",
      profile: "roc-world-wasm",
      files: rocFiles,
      spdx: "MIT",
      service: { builder: builderPub, isolate: isoA },
      options: { now },
      buildProof: { bytes: validWasm, signature: sigUnpinned, at: now, builder: builderPub, isolate: isoA },
    }),
    (err) => err && err.status === 400 && err.code === "invalid_proof_signature",
  );

  // Genuine proof signed over isoA MUST pass
  const sigA = hex(await crypto.subtle.sign("Ed25519", kp.privateKey, encode(stmtA)));
  const admitted = await compileSource({
    targetKind: "roc",
    profile: "roc-world-wasm",
    files: rocFiles,
    spdx: "MIT",
    service: { builder: builderPub, isolate: isoA },
    options: { now },
    buildProof: { bytes: validWasm, signature: sigA, at: now, record: stmtA, builder: builderPub, isolate: isoA },
  });
  assert.equal(admitted.ok, true);
  assert.equal(admitted.proofVerified, true);
  assert.equal(admitted.admission?.isolate, isoA);
});

test("oracle: wrangler.launchpad.jsonc provisions live createLiveCompileService with valid 64-hex Ed25519 builder key while empty/malformed envs fail closed", async () => {
  const rawJsonc = readFileSync(path.join(EXPLORER_DIR, "wrangler.launchpad.jsonc"), "utf8");
  // Strip single-line // comments outside strings so standard JSON.parse handles JSONC cleanly.
  const stripped = rawJsonc.replace(/(^|\s)\/\/.*$/gm, "");
  const config = JSON.parse(stripped);
  const prodEnv = config.vars;
  assert.ok(prodEnv && typeof prodEnv === "object", "wrangler.launchpad.jsonc must define vars");

  const liveService = createLiveCompileService(prodEnv);
  assert.ok(liveService !== null, "createLiveCompileService(prodEnv) must return a non-null live compileService");
  assert.equal(isHex64(liveService.builder), true, "liveService.builder must be a valid 64-hex lowercase Ed25519 public key");
  assert.match(liveService.builder, /^[0-9a-f]{64}$/);

  // Verify the provisioned builder key imports cleanly as a real WebCrypto Ed25519 public key.
  const keyBytes = Uint8Array.from(Buffer.from(liveService.builder, "hex"));
  assert.equal(keyBytes.byteLength, 32);
  const importedKey = await crypto.subtle.importKey("raw", keyBytes, "Ed25519", false, ["verify"]);
  assert.equal(importedKey.type, "public");

  // Verify isolated-builder cartridge planning binds the live builder key in the build plan.
  const planRes = await compileSource({
    targetKind: "cartridge",
    systemId: "wasm4",
    files: [{ path: "src/main.zig", content: "export fn update() void {}\n" }],
    spdx: "MIT",
    service: liveService,
  });
  assert.equal(planRes.ok, false);
  assert.equal(planRes.status, "isolated-build-required");
  assert.equal(planRes.buildPlan?.isolation?.builder, liveService.builder);

  // Fail-closed checks: empty, undefined, and malformed keys MUST still yield null and refuse untrusted proofs.
  assert.equal(createLiveCompileService({}), null);
  assert.equal(createLiveCompileService(undefined), null);
  assert.equal(createLiveCompileService({ COMPILE_BUILDER_PUBLIC_KEY: "" }), null);
  assert.equal(createLiveCompileService({ COMPILE_BUILDER_PUBLIC_KEY: "not-a-valid-key" }), null);
  assert.equal(createLiveCompileService({ COMPILE_BUILDER_PUBLIC_KEY: "z".repeat(64) }), null);

  await assert.rejects(
    () => compileSource({
      targetKind: "cartridge",
      systemId: "wasm4",
      files: [{ path: "src/main.zig", content: "export fn update() void {}\n" }],
      spdx: "MIT",
      service: createLiveCompileService({}),
      buildProof: {
        record: "{}",
        signature: "00".repeat(64),
        bytes: new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]),
      },
    }),
    (err) => err && err.status === 400,
  );
});

