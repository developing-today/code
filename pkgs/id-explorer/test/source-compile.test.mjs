import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";

import { unpack } from "../graph/pack.mjs";
import {
  buildCartridgeProofStatement,
  prepareCartridgeIsolatedBuild,
} from "../platforms/cartridge-compiler.mjs";
import { PROVENANCE_RELATIONS } from "../src/provenance-graph.mjs";
import {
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
