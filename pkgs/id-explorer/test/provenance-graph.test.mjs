import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";

import { descriptor, digest, unpack } from "../graph/pack.mjs";
import {
  PROVENANCE_RELATIONS,
  PROVENANCE_SCHEMAS,
  buildArtifactProvenanceGraph,
  buildLicenseGraph,
  buildProvenanceGraph,
  buildRepoCommitGraph,
  deployRecordNode,
  dtRepoNode,
  gitCommitNode,
  githubRepoNode,
  ingestProvenanceGraph,
  licenseFileNode,
  parseSpdxTokens,
  repoNode,
  sourceBuildNode,
  sourceBundleNode,
  spdxLicenseNode,
} from "../src/provenance-graph.mjs";

const EXPLORER_DIR = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");
const REPO_ROOT = path.resolve(EXPLORER_DIR, "../..");
const utf8 = new TextEncoder();
const utf8Dec = new TextDecoder("utf-8", { fatal: true });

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
      return { key: k, size: entry.size, checksums: entry.checksums };
    },
    async put(k, data, opts = {}) {
      let bytes;
      if (data instanceof Uint8Array) bytes = new Uint8Array(data);
      else if (data instanceof ArrayBuffer) bytes = new Uint8Array(data);
      else bytes = new Uint8Array(await new Response(data).arrayBuffer());
      if (opts?.onlyIf?.etagDoesNotMatch === "*" && store.has(k)) {
        return null;
      }
      putCount += 1;
      const shaBuf = createHash("sha256").update(bytes).digest();
      const entry = { bodyBytes: bytes, size: bytes.byteLength, checksums: { sha256: shaBuf.buffer } };
      store.set(k, entry);
      return { key: k, size: entry.size, checksums: entry.checksums, etag: shaBuf.toString("hex") };
    },
    async get(k) {
      const entry = store.get(k);
      if (!entry) return null;
      return {
        size: entry.size,
        checksums: entry.checksums,
        async arrayBuffer() {
          return entry.bodyBytes.slice().buffer;
        },
      };
    },
    async delete(k) {
      store.delete(k);
    },
  };
}

function findLinks(objects, { from, relation, to } = {}) {
  const matches = [];
  for (const obj of objects.values()) {
    if (obj.kind !== "link") continue;
    if (from !== undefined && obj.from !== from) continue;
    if (relation !== undefined && obj.relation !== relation) continue;
    if (to !== undefined && obj.to !== to) continue;
    matches.push(obj);
  }
  return matches;
}

test("repo LICENSE-MIT and NOTICE deduplicate to the exact same LicenseFile descriptor ID and blob hash (oracle: F15 content-addressed LicenseFile)", () => {
  const mitBytes = new Uint8Array(readFileSync(path.join(REPO_ROOT, "LICENSE-MIT")));
  const noticeBytes = new Uint8Array(readFileSync(path.join(REPO_ROOT, "NOTICE")));
  const apacheBytes = new Uint8Array(readFileSync(path.join(REPO_ROOT, "LICENSE-APACHE-2.0")));

  const mitNode = licenseFileNode(mitBytes);
  const noticeNode = licenseFileNode(noticeBytes);
  const apacheNode = licenseFileNode(apacheBytes);

  assert.equal(mitNode.id, noticeNode.id, "LICENSE-MIT and NOTICE must share one LicenseFile descriptor ID");
  assert.equal(mitNode.hash, noticeNode.hash, "LICENSE-MIT and NOTICE must share one BLAKE3 blob hash");
  assert.equal(mitNode.descriptor.format, "text");
  assert.equal(mitNode.descriptor.label, PROVENANCE_SCHEMAS.LICENSE_FILE);
  assert.deepEqual(mitNode.descriptor.sources, []);
  assert.equal(mitNode.descriptor.size, mitBytes.length);
  assert.notEqual(mitNode.id, apacheNode.id);

  // Two distinct apps referencing LICENSE-MIT / NOTICE and MIT OR Apache-2.0 share identical LicenseFile and SpdxLicense IDs
  const appA = buildProvenanceGraph({
    artifact: { bytes: utf8.encode("app-a-wasm-bytes"), label: "app-a.wasm" },
    spdxExpression: "MIT OR Apache-2.0",
    licenseFiles: [
      { filename: "LICENSE-MIT", bytes: mitBytes, spdxIds: ["MIT"] },
      { filename: "LICENSE-APACHE-2.0", bytes: apacheBytes, spdxIds: ["Apache-2.0"] },
    ],
  });
  const appB = buildProvenanceGraph({
    artifact: { bytes: utf8.encode("app-b-wasm-bytes"), label: "app-b.wasm" },
    spdxExpression: "MIT OR Apache-2.0",
    licenseFiles: [
      { filename: "NOTICE", bytes: noticeBytes, spdxIds: ["MIT"] },
      { filename: "LICENSE-APACHE-2.0", bytes: apacheBytes, spdxIds: ["Apache-2.0"] },
    ],
  });

  assert.notEqual(appA.ids.artifactId, appB.ids.artifactId);
  assert.equal(appA.ids.spdxIds.MIT, appB.ids.spdxIds.MIT);
  assert.equal(appA.ids.spdxIds["Apache-2.0"], appB.ids.spdxIds["Apache-2.0"]);
  assert.equal(appA.ids.licenseFileIds[0].id, appB.ids.licenseFileIds[0].id);
  assert.equal(appA.ids.licenseFileIds[0].hash, appB.ids.licenseFileIds[0].hash);
  assert.equal(appA.ids.licenseFileIds[1].id, appB.ids.licenseFileIds[1].id);

  // Filenames live on the incoming link note, never on the LicenseFile descriptor
  const linksA = findLinks(appA.objects, { from: appA.ids.artifactId, relation: PROVENANCE_RELATIONS.LICENSE_FILE });
  const linksB = findLinks(appB.objects, { from: appB.ids.artifactId, relation: PROVENANCE_RELATIONS.LICENSE_FILE });
  assert.equal(linksA.find((l) => l.to === mitNode.id)?.note, "LICENSE-MIT");
  assert.equal(linksB.find((l) => l.to === noticeNode.id)?.note, "NOTICE");
});

test("updating LICENSE-MIT bytes in a future release creates a new LicenseFile hash while preserving SpdxLicense and linking BOTH old and new LicenseFile hashes to MIT (oracle: F15 license update resilience)", async () => {
  const mitV1Bytes = new Uint8Array(readFileSync(path.join(REPO_ROOT, "LICENSE-MIT")));
  const mitV2Text = utf8Dec.decode(mitV1Bytes) + "\nUpdated copyright year 2027.\n";
  const mitV2Bytes = utf8.encode(mitV2Text);

  const release1 = buildLicenseGraph({
    subject: { schema: "id.app-release/v1", record: { appId: "demo-app", release: "1.0.0" } },
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: mitV1Bytes, spdxIds: ["MIT"] }],
  });

  const release2 = buildLicenseGraph({
    subject: { schema: "id.app-release/v1", record: { appId: "demo-app", release: "2.0.0" } },
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: mitV2Bytes, spdxIds: ["MIT"] }],
    previousLicenseFiles: [{ filename: "LICENSE-MIT", bytes: mitV1Bytes, spdxIds: ["MIT"] }],
  });

  const v1LicenseId = release1.ids.licenseFileIds[0].id;
  const v2LicenseId = release2.ids.licenseFileIds[0].id;
  assert.notEqual(v1LicenseId, v2LicenseId, "updated license text must produce a new LicenseFile hash/ID");
  assert.equal(release1.ids.spdxIds.MIT, release2.ids.spdxIds.MIT, "SpdxLicense(MIT) ID must remain unchanged");
  assert.equal(release2.ids.previousLicenseFileIds[0].id, v1LicenseId);

  // Release 2 links to new LicenseFile, NOT old LicenseFile, while keeping app->MIT SPDX link
  const r2LicenseLinks = findLinks(release2.objects, {
    from: release2.ids.subjectId,
    relation: PROVENANCE_RELATIONS.LICENSE_FILE,
  });
  assert.equal(r2LicenseLinks.length, 1);
  assert.equal(r2LicenseLinks[0].to, v2LicenseId);

  const r2SpdxLinks = findLinks(release2.objects, {
    from: release2.ids.subjectId,
    relation: PROVENANCE_RELATIONS.SPDX_LICENSE,
  });
  assert.equal(r2SpdxLinks.length, 1);
  assert.equal(r2SpdxLinks[0].to, release1.ids.spdxIds.MIT);

  // Both v1 and v2 LicenseFile hashes link to the same SpdxLicense(MIT) node in release2's graph
  assert.equal(
    findLinks(release2.objects, { from: v1LicenseId, relation: PROVENANCE_RELATIONS.SPDX_LICENSE, to: release1.ids.spdxIds.MIT }).length,
    1,
  );
  assert.equal(
    findLinks(release2.objects, { from: v2LicenseId, relation: PROVENANCE_RELATIONS.SPDX_LICENSE, to: release1.ids.spdxIds.MIT }).length,
    1,
  );

  // Persist both releases into the same SQLite D1 + R2 graph and verify all edges coexist
  const sqlite = new DatabaseSync(":memory:");
  const db = makeD1Adapter(sqlite);
  const bucket = makeR2Mock();

  const res1 = await ingestProvenanceGraph(db, bucket, release1);
  const res2 = await ingestProvenanceGraph(db, bucket, release2);
  assert.equal(res1.persisted, true);
  assert.equal(res2.persisted, true);

  const spdxMitId = release1.ids.spdxIds.MIT;
  const rows = sqlite.prepare("SELECT src, dst, body FROM objects WHERE dst = ?").all(spdxMitId);
  const srcs = new Set(rows.map((r) => r.src));
  assert.ok(srcs.has(release1.ids.subjectId), "release 1 subject -> MIT link must remain intact");
  assert.ok(srcs.has(release2.ids.subjectId), "release 2 subject -> MIT link must point to same MIT node");
  assert.ok(srcs.has(v1LicenseId), "old LICENSE-MIT v1 -> MIT link must exist");
  assert.ok(srcs.has(v2LicenseId), "new LICENSE-MIT v2 -> MIT link must exist");
});

test("SPDX policy enforcement rejects forbidden and malformed identifiers (oracle: F15 commercial-safe SPDX policy)", () => {
  assert.deepEqual(parseSpdxTokens("MIT OR Apache-2.0"), ["Apache-2.0", "MIT"]);
  assert.deepEqual(parseSpdxTokens("(MIT AND CC0-1.0) OR BSD-3-Clause"), ["BSD-3-Clause", "CC0-1.0", "MIT"]);

  for (const bad of ["GPL-3.0-only", "LGPL-2.1-only", "CC-BY-NC-4.0", "Proprietary", "Unknown", ""]) {
    assert.throws(() => spdxLicenseNode(bad), TypeError, `expected spdxLicenseNode to reject ${JSON.stringify(bad)}`);
    assert.throws(() => parseSpdxTokens(bad), TypeError, `expected parseSpdxTokens to reject ${JSON.stringify(bad)}`);
  }
  assert.throws(() => spdxLicenseNode("MIT OR Apache-2.0"), TypeError, "spdxLicenseNode expects a single leaf SPDX ID");
  assert.throws(() => licenseFileNode(new Uint8Array(0)), TypeError, "licenseFileNode rejects empty bytes");
});

test("Repo -> GitHubRepo + DtRepo <- GitCommit <- DeployRecord graph links and SHA validation (oracle: F16 repo & commit provenance)", () => {
  const sha = "477b981ec2ac9cbb60900154ed92640456e7dca6";
  const dtUrl = "https://git.security.cab/developing-today/code.git";

  const graph = buildRepoCommitGraph({
    repo: { fullName: "developing-today/code" },
    dtRepoUrl: dtUrl,
    commitSha: sha,
    deploy: { worker: "id-explorer", deployedAt: "2026-12-28T04:00:00Z" },
  });

  assert.ok(graph.ids.repoId);
  assert.ok(graph.ids.githubRepoId);
  assert.ok(graph.ids.dtRepoId);
  assert.ok(graph.ids.commitId);
  assert.ok(graph.ids.deployId);

  // Verify direct node builders produce identical IDs
  assert.equal(graph.ids.repoId, repoNode({ fullName: "developing-today/code" }).id);
  assert.equal(graph.ids.githubRepoId, githubRepoNode({ org: "developing-today", repo: "code" }).id);
  assert.equal(graph.ids.dtRepoId, dtRepoNode({ org: "developing-today", repo: "code", url: dtUrl }).id);
  assert.equal(graph.ids.commitId, gitCommitNode({ sha, repoFullName: "developing-today/code" }).id);
  assert.equal(
    graph.ids.deployId,
    deployRecordNode({ worker: "id-explorer", commitSha: sha, deployedAt: "2026-12-28T04:00:00Z" }).id,
  );

  // Verify directed links
  assert.equal(
    findLinks(graph.objects, { from: graph.ids.repoId, relation: PROVENANCE_RELATIONS.GITHUB_REPO, to: graph.ids.githubRepoId }).length,
    1,
  );
  assert.equal(
    findLinks(graph.objects, { from: graph.ids.repoId, relation: PROVENANCE_RELATIONS.DT_REPO, to: graph.ids.dtRepoId }).length,
    1,
  );
  assert.equal(
    findLinks(graph.objects, { from: graph.ids.commitId, relation: PROVENANCE_RELATIONS.IN_REPO, to: graph.ids.githubRepoId }).length,
    1,
  );
  assert.equal(
    findLinks(graph.objects, { from: graph.ids.commitId, relation: PROVENANCE_RELATIONS.COMMIT_OF, to: graph.ids.repoId }).length,
    1,
  );
  assert.equal(
    findLinks(graph.objects, { from: graph.ids.commitId, relation: PROVENANCE_RELATIONS.IN_DT_REPO, to: graph.ids.dtRepoId }).length,
    1,
  );
  assert.equal(
    findLinks(graph.objects, { from: graph.ids.deployId, relation: PROVENANCE_RELATIONS.DEPLOYED_COMMIT, to: graph.ids.commitId }).length,
    1,
  );

  // Rejects invalid / mutable commit refs
  for (const badSha of ["main", "HEAD", "477b981", "477B981EC2AC9CBB60900154ED92640456E7DCA6", ""]) {
    assert.throws(() => gitCommitNode({ sha: badSha, repoFullName: "developing-today/code" }), TypeError);
    assert.throws(() => deployRecordNode({ worker: "id-explorer", commitSha: badSha }), TypeError);
  }
});

test("artifact + source bundle + source build + license + repo graph round-trips cleanly through id.graph-pack/v2 unpack() (oracle: zero wire-format changes & closure)", () => {
  const mitBytes = new Uint8Array(readFileSync(path.join(REPO_ROOT, "LICENSE-MIT")));
  const srcBytes = utf8.encode("app [main] { pf: platform \"...\" }\nmain = 42\n");
  const artifactBytes = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const sha = "a".repeat(40);

  const srcNode = sourceBundleNode({
    targetKind: "roc",
    entry: "main.roc",
    files: [{ path: "main.roc", bytes: srcBytes }],
  });
  const buildNode = sourceBuildNode({
    sourceId: srcNode.id,
    artifactHash: digest(artifactBytes),
    targetKind: "roc",
    compiler: "roc-isolated-builder",
    mode: "isolated-builder",
    verified: true,
  });

  const graph = buildArtifactProvenanceGraph({
    artifactBytes,
    artifactLabel: "demo.wasm",
    sourceFiles: [{ path: "main.roc", bytes: srcBytes }],
    sourceEntry: "main.roc",
    targetKind: "roc",
    buildMeta: {
      compiler: "roc-isolated-builder",
      mode: "isolated-builder",
      targetKind: "roc",
      verified: true,
    },
    spdxExpression: "MIT",
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: mitBytes, spdxIds: ["MIT"] }],
    repo: { fullName: "developing-today/code" },
    dtRepoUrl: "https://git.security.cab/developing-today/code.git",
    commitSha: sha,
  });

  assert.equal(graph.ids.sourceId, srcNode.id);
  assert.equal(graph.ids.buildId, buildNode.id);

  // Pack magic must be id.graph-pack/v2\n and unpack() must validate full closure & all hashes
  const magic = utf8Dec.decode(graph.packBytes.subarray(0, 17));
  assert.equal(magic, "id.graph-pack/v2\n");

  const unpacked = unpack(graph.packBytes);
  assert.equal(unpacked.objects.size, graph.objects.size);
  assert.equal(unpacked.blobs.size, graph.blobs.size);
  for (const [oid, obj] of unpacked.objects) {
    assert.equal(descriptor(obj), oid);
  }
  assert.equal(
    findLinks(unpacked.objects, { from: graph.ids.artifactId, relation: PROVENANCE_RELATIONS.COMPILED_FROM, to: graph.ids.sourceId }).length,
    1,
  );
  assert.equal(
    findLinks(unpacked.objects, { from: graph.ids.artifactId, relation: PROVENANCE_RELATIONS.BUILT_BY, to: graph.ids.buildId }).length,
    1,
  );
  assert.equal(
    findLinks(unpacked.objects, { from: graph.ids.buildId, relation: PROVENANCE_RELATIONS.BUILT_FROM, to: graph.ids.sourceId }).length,
    1,
  );
});

test("ingestProvenanceGraph persists idempotently into SQLite D1 + R2 and degrades gracefully when bindings are null (oracle: D1+R2 idempotency & null guard)", async () => {
  const mitBytes = new Uint8Array(readFileSync(path.join(REPO_ROOT, "LICENSE-MIT")));
  const apacheBytes = new Uint8Array(readFileSync(path.join(REPO_ROOT, "LICENSE-APACHE-2.0")));
  const sha = "477b981ec2ac9cbb60900154ed92640456e7dca6";

  const graph = buildProvenanceGraph({
    artifact: { bytes: utf8.encode("sample-cartridge-bytes"), label: "sample.ch8" },
    spdxExpression: "MIT OR Apache-2.0",
    licenseFiles: [
      { filename: "LICENSE-MIT", bytes: mitBytes, spdxIds: ["MIT"] },
      { filename: "LICENSE-APACHE-2.0", bytes: apacheBytes, spdxIds: ["Apache-2.0"] },
    ],
    repo: { fullName: "developing-today/code" },
    dtRepo: { url: "https://git.security.cab/developing-today/code.git" },
    commit: { sha },
  });

  // Null/unavailable bindings guard
  assert.deepEqual(await ingestProvenanceGraph(null, null, graph), {
    persisted: false,
    reason: "graph-unavailable",
  });
  assert.deepEqual(await ingestProvenanceGraph({}, graph), {
    persisted: false,
    reason: "graph-unavailable",
  });

  // Real node:sqlite D1 + in-memory R2 mock
  const sqlite = new DatabaseSync(":memory:");
  const db = makeD1Adapter(sqlite);
  const bucket = makeR2Mock();

  const first = await ingestProvenanceGraph(db, bucket, graph, { actor: "id:test", created: 1700000000000 });
  assert.equal(first.persisted, true);
  assert.equal(first.objectCount, graph.objects.size);
  assert.equal(first.uniqueBlobs, graph.blobs.size);
  assert.equal(first.dedupedBlobs, 0);
  // LICENSE-APACHE-2.0 (10,141 bytes > 4096 INLINE) must be uploaded to R2
  assert.equal(bucket.putCount, 1);

  const objectRowsAfterFirst = sqlite.prepare("SELECT COUNT(*) AS n FROM objects").get().n;
  const blobRowsAfterFirst = sqlite.prepare("SELECT COUNT(*) AS n FROM blobs").get().n;
  assert.equal(objectRowsAfterFirst, graph.objects.size);
  assert.equal(blobRowsAfterFirst, graph.blobs.size);

  // Second ingest (via env object form) must be 100% idempotent with all blobs deduped
  const second = await ingestProvenanceGraph({ GRAPH: db, GRAPH_BLOBS: bucket }, graph, {
    actor: "id:test",
    created: 1700000001000,
  });
  assert.equal(second.persisted, true);
  assert.equal(second.dedupedBlobs, graph.blobs.size);
  assert.equal(bucket.putCount, 1, "R2 must not re-upload already stored blobs");
  assert.equal(sqlite.prepare("SELECT COUNT(*) AS n FROM objects").get().n, objectRowsAfterFirst);
  assert.equal(sqlite.prepare("SELECT COUNT(*) AS n FROM blobs").get().n, blobRowsAfterFirst);
});

test("oracle: parseRepoIdentity, githubRepoNode, dtRepoNode, and gitCommitNode reject dot-segment path traversal", () => {
  const sha = "477b981ec2ac9cbb60900154ed92640456e7dca6";
  for (const badFull of ["../evil", "org/..", "./repo", "org/.", "../.."]) {
    assert.throws(() => repoNode({ fullName: badFull }), TypeError, `repoNode must reject ${badFull}`);
    assert.throws(() => githubRepoNode({ fullName: badFull }), TypeError, `githubRepoNode must reject ${badFull}`);
    assert.throws(
      () => gitCommitNode({ sha, repoFullName: badFull }),
      TypeError,
      `gitCommitNode must reject ${badFull}`,
    );
  }
  for (const badUrl of [
    "https://git.security.cab/../evil",
    "https://git.security.cab/org/..",
    "https://git.security.cab/./repo",
    "https://git.security.cab/org/.",
    "https://git.security.cab/%2e%2e/evil",
    "https://git.security.cab/%252e%252e/evil",
    "https://git.security.cab\\..\\evil",
    "https://git.security.cab/org\\..",
    "https://git.security.cab/org/..%2f..",
    "https://git.security.cab/org/%2e%2e%2fevil",
    "https://git.security.cab/org/..%5cevil",
    "https://git.security.cab/org/..%252f..",
    "https://git.security.cab/org/..%255cevil",
  ]) {
    assert.throws(() => dtRepoNode({ url: badUrl }), TypeError, `dtRepoNode must reject ${badUrl}`);
    assert.throws(
      () => dtRepoNode({ org: "developing-today", repo: "code", url: badUrl }),
      TypeError,
      `dtRepoNode with explicit org/repo must reject ${badUrl}`,
    );
    assert.throws(
      () => buildProvenanceGraph({ repo: { fullName: "developing-today/code" }, dtRepo: { url: badUrl } }),
      TypeError,
      `buildProvenanceGraph must reject dtRepo.url ${badUrl}`,
    );
  }
});

