// Round 3 E2E — Tier 2: Boundary & Corner Cases (Provenance Graph, SPDX Licenses & Live Source Compile)
// Covers Features F15, F16, F17 (PROJECT.md § Feature Inventory & Interface Contracts #3 & #4).

import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest, merge as mergeGraph, unpack as unpackGraph } from "../../graph/pack.mjs";
import {
  assertValidGraphPack,
  createMockCatalogDb,
  findLinks,
  findNodesByLabel,
  findNodesBySchema,
  loadContractModule,
  makeActor,
  makeStoreRequest,
  makeTestEd25519KeyPair,
  sha256Hex,
} from "./harness.mjs";

const utf8 = new TextEncoder();

const SAMPLE_MIT = "MIT License\n\nCopyright (c) 2026 Example Contributors\nPermission is hereby granted, free of charge.";
const VALID_COMMIT_SHA = "477b981ec2ac9cbb60900154ed92640456e7dca6";

const VALID_PICO8_SOURCE = [
  "pico-8 cartridge // http://www.pico-8.com",
  "version 41",
  "__lua__",
  "function _draw() cls() end",
  "",
].join("\n");

const VALID_ROC_ENTRY = "apps/demo/web/main.roc";
const VALID_ROC_SOURCE = [
  'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }',
  "",
  'program = "hello-r3"',
  "",
].join("\n");

async function makeRocIsolatedService(entryPath, sourceText, app = "demo") {
  const builderKey = await makeTestEd25519KeyPair();
  const admissionKey = await makeTestEd25519KeyPair();
  const graph = new Map();
  let stored = null;

  function makeFileNode(label, bytes, format = "bytes") {
    const file = { kind: "file", format, label, size: bytes.length, hash: digest(bytes), sources: [] };
    return { id: descriptor(file), file, bytes };
  }
  function put(object) {
    graph.set(object.id, {
      ...object,
      allowed: true,
      evidence: digest(utf8.encode(object.id)),
      dependencies: [],
      library: null,
      expires: Date.now() + 60_000,
    });
    return object.id;
  }

  const sourceId = put(makeFileNode(entryPath, utf8.encode(sourceText), "text"));
  const hostId = put(makeFileNode("examples/roc-web-wasm/targets/wasm32/host.wasm", Uint8Array.of(1), "bytes"));
  const platformId = put(makeFileNode("examples/roc-web-wasm/platform.roc", utf8.encode("platform"), "text"));

  const service = {
    app,
    source: sourceId,
    publisher: "u-" + "1".repeat(64),
    scope: digest(utf8.encode("private")),
    compiler: sha256Hex(utf8.encode("roc-compiler")),
    isolate: sha256Hex(utf8.encode("roc-isolate-image")),
    admissionKey: admissionKey.privateKey,
    builder: builderKey.publicKeyHex,
    budget: { timeMs: 100, work: 100, memoryBytes: 1 << 20, outputBytes: 256 << 10 },
    host: hostId,
    platform: platformId,
    authorizedFile: ({ id }) => graph.get(id),
    status: () => "active",
    archive: {
      get: () => stored && { size: stored.length, arrayBuffer: () => stored.slice().buffer },
      put: (_, bytes) => {
        stored = bytes;
      },
    },
  };

  return { service, builderKey };
}

async function assertCompileRejected(compileSource, input, label) {
  let result;
  try {
    result = await compileSource(input);
  } catch (err) {
    assert.ok(err instanceof Error && err.message.length > 0, `${label}: thrown error must have message`);
    return { code: err.code ?? null, message: err.message };
  }
  assert.equal(result?.ok, false, `${label}: expected structured rejection (ok: false), got ${JSON.stringify(result)}`);
  assert.equal(result?.artifactBytes ?? null, null, `${label}: rejected compile must not emit artifactBytes`);
  const reason = result?.error ?? result?.reason ?? result?.message;
  assert.ok(typeof reason === "string" && reason.length > 0, `${label}: rejection must include a non-empty error/reason`);
  return { code: result?.code ?? null, message: reason };
}

// ===========================================================================
// F15 Boundary & Negative Tests (>= 5)
// ===========================================================================

test("F15.B1 forbidden SPDX identifiers are rejected before graph emission (oracle: PROJECT.md F15 + Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", [
    "parseSpdxTokens",
    "spdxLicenseNode",
    "buildLicenseGraph",
  ]);

  const forbidden = [
    "GPL-3.0-only",
    "AGPL-3.0",
    "CC-BY-NC-4.0",
    "CC-BY-NC-4.0 OR MIT",
    "SSPL-1.0",
    "Proprietary",
  ];

  for (const expr of forbidden) {
    assert.throws(
      () => mod.parseSpdxTokens(expr),
      `parseSpdxTokens must reject forbidden SPDX "${expr}"`,
    );
    assert.throws(
      () =>
        mod.buildLicenseGraph({
          subject: { id: "bad-app", title: "Bad App" },
          spdxExpression: expr,
          licenseFiles: [{ filename: "LICENSE", bytes: SAMPLE_MIT, spdxExpression: expr }],
        }),
      `buildLicenseGraph must reject forbidden SPDX "${expr}" before graph emission`,
    );
  }
});

test("F15.B2 single-byte trailing-newline difference in LicenseFile produces distinct BLAKE3 hash & node ID while linking to same SpdxLicense (oracle: Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["buildLicenseGraph"]);

  const withoutNewline = utf8.encode(SAMPLE_MIT);
  const withNewline = utf8.encode(SAMPLE_MIT + "\n");
  assert.equal(withNewline.length, withoutNewline.length + 1);

  const g1 = mod.buildLicenseGraph({
    subject: { id: "app-a", title: "App A" },
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: withoutNewline, spdxIds: ["MIT"] }],
  });
  const g2 = mod.buildLicenseGraph({
    subject: { id: "app-b", title: "App B" },
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: withNewline, spdxIds: ["MIT"] }],
  });

  const lf1 = g1.ids.licenseFileIds[0];
  const lf2 = g2.ids.licenseFileIds[0];
  assert.notEqual(lf1.hash, lf2.hash, "1-byte trailing newline must change BLAKE3 hash");
  assert.notEqual(lf1.id, lf2.id, "1-byte trailing newline must change LicenseFile node ID");
  assert.equal(lf1.hash, digest(withoutNewline));
  assert.equal(lf2.hash, digest(withNewline));
  assert.equal(g1.ids.spdxIds.MIT, g2.ids.spdxIds.MIT, "both variants must share exact same SpdxLicense(MIT) ID");

  const merged = mergeGraph(unpackGraph(g1.packBytes), unpackGraph(g2.packBytes));
  const { objects } = assertValidGraphPack(merged, { expectV2: true });
  const spdxMitId = g1.ids.spdxIds.MIT;
  assert.equal(findLinks(objects, { from: lf1.id, to: spdxMitId, relation: "spdx-license" }).length, 1);
  assert.equal(findLinks(objects, { from: lf2.id, to: spdxMitId, relation: "spdx-license" }).length, 1);
});

test("F15.B3 empty or whitespace-only LicenseFile bytes are rejected cleanly (oracle: Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["licenseFileNode", "buildLicenseGraph"]);

  for (const invalidBytes of [new Uint8Array(0), "", "   \n\t\r\n  "]) {
    assert.throws(
      () => mod.licenseFileNode(invalidBytes),
      `licenseFileNode must reject empty/whitespace-only content: ${JSON.stringify(invalidBytes)}`,
    );
    assert.throws(
      () =>
        mod.buildLicenseGraph({
          subject: { id: "empty-lf", title: "Empty LF" },
          spdxIds: ["MIT"],
          licenseFiles: [{ filename: "LICENSE-MIT", bytes: invalidBytes, spdxIds: ["MIT"] }],
        }),
      "buildLicenseGraph must reject empty/whitespace-only license files",
    );
  }
});

test("F15.B4 filename lives in link note/property, never in LicenseFile.label or sources, preventing ID splits (oracle: Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["buildLicenseGraph"]);

  const exactBytes = utf8.encode(SAMPLE_MIT);
  const res = mod.buildLicenseGraph({
    subject: { id: "multi-path-app", title: "Multi Path App" },
    spdxIds: ["MIT"],
    licenseFiles: [
      { filename: "LICENSE-MIT", bytes: exactBytes, spdxIds: ["MIT"] },
      { filename: "docs/legal/NOTICE", bytes: exactBytes, spdxIds: ["MIT"] },
    ],
  });

  const { objects } = assertValidGraphPack(res.packBytes, { expectV2: true });
  const lfNodes = findNodesByLabel(objects, "id.license-file/v1");
  assert.equal(lfNodes.length, 1, "two paths with identical bytes must collapse to exactly 1 LicenseFile node");

  const [lfId, lfObj] = lfNodes[0];
  assert.equal(lfObj.label, "id.license-file/v1");
  assert.deepEqual(lfObj.sources, [], "LicenseFile.sources must be empty so filenames never split IDs");

  const lfLinks = findLinks(objects, { from: res.ids.subjectId, to: lfId, relation: "license-file" });
  assert.equal(lfLinks.length, 2, "subject should hold two license-file links carrying distinct filename notes");
  const notes = lfLinks.map(([, link]) => link.note).sort();
  assert.deepEqual(notes, ["LICENSE-MIT", "docs/legal/NOTICE"]);
});

test("F15.B5 malformed or lowercase SPDX expressions are rejected (oracle: Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["parseSpdxTokens", "buildLicenseGraph"]);

  const malformed = [
    "mit or apache-2.0",
    "mit",
    "MIT AND (Apache-2.0",
    "(MIT))",
    "MIT OR",
    "",
    "   ",
  ];

  for (const expr of malformed) {
    assert.throws(
      () => mod.parseSpdxTokens(expr),
      `parseSpdxTokens must reject malformed SPDX expression "${expr}"`,
    );
    assert.throws(
      () =>
        mod.buildLicenseGraph({
          subject: { id: "bad-spdx", title: "Bad SPDX" },
          spdxExpression: expr,
        }),
      `buildLicenseGraph must reject malformed SPDX expression "${expr}"`,
    );
  }
});

// ===========================================================================
// F16 Boundary & Negative Tests (>= 5)
// ===========================================================================

test("F16.B1 branch/tag refs and short/uppercase SHAs are rejected in GitCommit and commit URLs (oracle: ORIGINAL_REQUEST.md + Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["gitCommitNode", "buildRepoCommitGraph"]);

  const badShas = [
    "main",
    "v1.0.0",
    "refs/heads/main",
    "477b981e",
    VALID_COMMIT_SHA.toUpperCase(),
    "g".repeat(40),
    "",
  ];

  for (const sha of badShas) {
    assert.throws(
      () => mod.gitCommitNode({ sha, repoFullName: "developing-today/code" }),
      `gitCommitNode must reject non-40-hex-lowercase ref "${sha}"`,
    );
    assert.throws(
      () => mod.buildRepoCommitGraph({ repo: "developing-today/code", commitSha: sha }),
      `buildRepoCommitGraph must reject non-40-hex-lowercase ref "${sha}"`,
    );
  }

  assert.throws(
    () =>
      mod.gitCommitNode({
        sha: VALID_COMMIT_SHA,
        repoFullName: "developing-today/code",
        url: "https://github.com/developing-today/code/tree/main",
      }),
    "gitCommitNode must reject commit URL that does not pin the commit SHA",
  );
});

test("F16.B2 vendored repo and upstream repo produce distinct Repo/GitHubRepo/GitCommit IDs without collision (oracle: ORIGINAL_REQUEST.md + Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["buildRepoCommitGraph"]);

  const vendored = mod.buildRepoCommitGraph({
    repo: "developing-today-vendored/foo",
    commitSha: VALID_COMMIT_SHA,
  });
  const upstream = mod.buildRepoCommitGraph({
    repo: "upstream-org/foo",
    commitSha: VALID_COMMIT_SHA,
  });

  assert.notEqual(vendored.ids.repoId, upstream.ids.repoId);
  assert.notEqual(vendored.ids.githubRepoId, upstream.ids.githubRepoId);
  assert.notEqual(vendored.ids.commitId, upstream.ids.commitId);

  const merged = mergeGraph(unpackGraph(vendored.packBytes), unpackGraph(upstream.packBytes));
  const { objects, blobs } = assertValidGraphPack(merged, { expectV2: true });
  assert.equal(findNodesBySchema(objects, "id.repo/v1", blobs).length, 2);
  assert.equal(findNodesBySchema(objects, "id.github-repo/v1", blobs).length, 2);
  assert.equal(findNodesBySchema(objects, "id.git-commit/v1", blobs).length, 2);
});

test("F16.B3 malformed org/repo slugs are rejected (oracle: Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["repoNode", "githubRepoNode"]);

  const badSlugs = [
    "noslash",
    "../evil/repo",
    "org/../repo",
    "org/repo name",
    "/repo",
    "org/",
    "a/b/c",
    "",
  ];

  for (const fullName of badSlugs) {
    assert.throws(() => mod.repoNode({ fullName }), `repoNode must reject malformed slug "${fullName}"`);
    assert.throws(() => mod.githubRepoNode({ fullName }), `githubRepoNode must reject malformed slug "${fullName}"`);
  }
});

test("F16.B4 non-HTTPS or userinfo-bearing repo and dt-repo URLs are rejected (oracle: Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["githubRepoNode", "dtRepoNode"]);

  const badUrls = [
    "http://github.com/developing-today/code",
    "https://user:pass@github.com/developing-today/code",
    "https://token@github.com/developing-today/code",
    "http://git.security.cab/developing-today/code.git",
    "https://user:pass@git.security.cab/developing-today/code.git",
    "ftp://git.security.cab/developing-today/code.git",
    "javascript:alert(1)",
  ];

  for (const url of badUrls) {
    assert.throws(
      () => mod.githubRepoNode({ fullName: "developing-today/code", url }),
      `githubRepoNode must reject unsafe URL "${url}"`,
    );
    assert.throws(
      () => mod.dtRepoNode({ fullName: "developing-today/code", url }),
      `dtRepoNode must reject unsafe URL "${url}"`,
    );
  }
});

test("F16.B5 merging graph packs with and without optional DtRepo succeeds cleanly and preserves all links (oracle: Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["buildRepoCommitGraph"]);

  const withoutDt = mod.buildRepoCommitGraph({
    repo: "developing-today/code",
    commitSha: VALID_COMMIT_SHA,
  });
  const withDt = mod.buildRepoCommitGraph({
    repo: "developing-today/code",
    dtRepoUrl: "https://git.security.cab/developing-today/code.git",
    commitSha: VALID_COMMIT_SHA,
  });

  assert.equal(withoutDt.ids.dtRepoId, null);
  assert.ok(withDt.ids.dtRepoId);
  assert.equal(withoutDt.ids.repoId, withDt.ids.repoId);
  assert.equal(withoutDt.ids.githubRepoId, withDt.ids.githubRepoId);
  assert.equal(withoutDt.ids.commitId, withDt.ids.commitId);

  const merged = mergeGraph(unpackGraph(withoutDt.packBytes), unpackGraph(withDt.packBytes));
  const { objects, blobs } = assertValidGraphPack(merged, { expectV2: true });
  assert.equal(findNodesBySchema(objects, "id.repo/v1", blobs).length, 1);
  assert.equal(findNodesBySchema(objects, "id.github-repo/v1", blobs).length, 1);
  assert.equal(findNodesBySchema(objects, "id.dt-repo/v1", blobs).length, 1);
  assert.equal(findNodesBySchema(objects, "id.git-commit/v1", blobs).length, 1);

  assert.equal(findLinks(objects, { from: withDt.ids.repoId, to: withDt.ids.githubRepoId, relation: "github-repo" }).length, 1);
  assert.equal(findLinks(objects, { from: withDt.ids.repoId, to: withDt.ids.dtRepoId, relation: "dt-repo" }).length, 1);
  assert.equal(findLinks(objects, { from: withDt.ids.commitId, to: withDt.ids.githubRepoId, relation: "in-repo" }).length, 1);
  assert.equal(findLinks(objects, { from: withDt.ids.commitId, to: withDt.ids.repoId, relation: "commit-of" }).length, 1);
  assert.equal(findLinks(objects, { from: withDt.ids.commitId, to: withDt.ids.dtRepoId, relation: "in-dt-repo" }).length, 1);
});

// ===========================================================================
// F17 Boundary & Negative Tests (>= 5)
// ===========================================================================

test("F17.B1 unsupported systemId or unknown targetKind is rejected cleanly with structured error (oracle: Contract #4)", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);

  await assertCompileRejected(
    compileSource,
    {
      targetKind: "cartridge",
      systemId: "nonexistent-console-999",
      files: [{ path: "main.src", content: "noop" }],
      entry: "main.src",
      spdxIds: ["MIT"],
      licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(SAMPLE_MIT), spdxIds: ["MIT"] }],
    },
    "unsupported systemId",
  );

  await assertCompileRejected(
    compileSource,
    {
      targetKind: "unknown-target-kind",
      files: [{ path: "main.src", content: "noop" }],
      entry: "main.src",
      spdxIds: ["MIT"],
      licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(SAMPLE_MIT), spdxIds: ["MIT"] }],
    },
    "unknown targetKind",
  );
});

test("F17.B2 path traversal and unsafe characters in files are rejected (oracle: Contract #4)", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);

  const badPaths = [
    "../secret.p8",
    "/etc/passwd",
    "a\\b.p8",
    "main\x00.p8",
    "sub/../../escape.p8",
  ];

  for (const badPath of badPaths) {
    await assertCompileRejected(
      compileSource,
      {
        targetKind: "cartridge",
        systemId: "pico8",
        files: [{ path: badPath, content: VALID_PICO8_SOURCE }],
        entry: badPath,
        spdxIds: ["MIT"],
        licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(SAMPLE_MIT), spdxIds: ["MIT"] }],
      },
      `unsafe path "${badPath}"`,
    );
  }
});

test("F17.B3 empty files, missing entry, or syntax-invalid source rejected cleanly without emitting an artifact (oracle: Contract #4)", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);
  const baseLicenses = {
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(SAMPLE_MIT), spdxIds: ["MIT"] }],
  };

  await assertCompileRejected(
    compileSource,
    {
      targetKind: "cartridge",
      systemId: "pico8",
      files: [],
      entry: "main.p8",
      ...baseLicenses,
    },
    "empty files",
  );

  await assertCompileRejected(
    compileSource,
    {
      targetKind: "cartridge",
      systemId: "pico8",
      files: [{ path: "main.p8", content: VALID_PICO8_SOURCE }],
      entry: "missing.p8",
      ...baseLicenses,
    },
    "missing entry",
  );

  await assertCompileRejected(
    compileSource,
    {
      targetKind: "cartridge",
      systemId: "chip8",
      files: [{ path: "broken.ch8asm", content: "NOT_A_VALID_OPCODE ??? $$$ 999999" }],
      entry: "broken.ch8asm",
      ...baseLicenses,
    },
    "syntax-invalid chip8 assembly",
  );
});

test("F17.B4 targetKind: 'roc' with forged or tampered Ed25519 buildProof fails closed (oracle: Contract #4)", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);
  const { buildStatement } = await loadContractModule("src/roc-build.mjs", ["buildStatement"]);

  const { service, builderKey } = await makeRocIsolatedService(VALID_ROC_ENTRY, VALID_ROC_SOURCE, "demo");
  const baseReq = {
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: [{ path: VALID_ROC_ENTRY, content: VALID_ROC_SOURCE }],
    entry: VALID_ROC_ENTRY,
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(SAMPLE_MIT), spdxIds: ["MIT"] }],
    service,
  };

  // Obtain a valid recipe plan first so we know roc-entry validation passes.
  const planRes = await compileSource(baseReq);
  assert.equal(planRes.ok, false);
  assert.equal(planRes.status, "isolated-build-required");
  assert.equal(planRes.buildPlan?.schema, "id.roc.recipe/v1");

  const { planKey: _planKey, ...recipe } = planRes.buildPlan;
  const artifactBytes = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const outputSha256 = sha256Hex(artifactBytes);
  const record = await buildStatement(recipe, artifactBytes, Date.now(), {
    timeMs: 30,
    work: 50,
    memoryBytes: 1 << 16,
    outputBytes: artifactBytes.length,
  });
  const validSig = await builderKey.sign(record);

  // 1. Forged signature (flipped byte) — must reach Ed25519 verification, NOT fail on roc-entry.
  const forgedSig = new Uint8Array(validSig);
  forgedSig[0] ^= 0xff;
  const forgedRejection = await assertCompileRejected(
    compileSource,
    {
      ...baseReq,
      buildProof: {
        record,
        signature: Buffer.from(forgedSig).toString("hex"),
        bytes: artifactBytes,
      },
    },
    "forged Ed25519 signature",
  );
  assert.notEqual(forgedRejection.message, "roc-entry", "forged proof must not fail early on roc-entry");
  assert.notEqual(forgedRejection.code, "roc_plan_failed", "forged proof must reach proof admission, not fail planning");
  assert.match(forgedRejection.message, /builder-proof/i, `expected builder-proof rejection, got: ${forgedRejection.message}`);

  // 2. Tampered artifact bytes (valid signature over original record, bytes mutated).
  const tamperedBytes = new Uint8Array(artifactBytes);
  tamperedBytes[tamperedBytes.length - 1] ^= 0x01;
  const tamperedRejection = await assertCompileRejected(
    compileSource,
    {
      ...baseReq,
      buildProof: {
        record,
        signature: Buffer.from(validSig).toString("hex"),
        bytes: tamperedBytes,
      },
    },
    "tampered artifact bytes",
  );
  assert.notEqual(tamperedRejection.message, "roc-entry", "tampered artifact must not fail early on roc-entry");
  assert.notEqual(tamperedRejection.code, "roc_plan_failed", "tampered artifact must reach proof admission, not fail planning");
  assert.match(tamperedRejection.message, /build-mismatch|build-output/i, `expected build-mismatch rejection, got: ${tamperedRejection.message}`);

  // 3. Control: the exact same untampered signed proof must be admitted cleanly.
  const admitted = await compileSource({
    ...baseReq,
    buildProof: {
      record,
      signature: Buffer.from(validSig).toString("hex"),
      bytes: artifactBytes,
    },
  });
  assert.equal(admitted.ok, true, "untampered Ed25519 control proof must succeed");
  assert.equal(admitted.artifactSha256, outputSha256);
});

test("F17.B5 unauthorized/guest POST /try/store/api op: 'compile_source' and cross-origin POST rejected with 403 (oracle: Contract #4)", async () => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const storage = createMockCatalogDb();

  const payload = {
    targetKind: "cartridge",
    systemId: "pico8",
    files: [{ path: "main.p8", content: VALID_PICO8_SOURCE }],
    entry: "main.p8",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", text: SAMPLE_MIT, spdxIds: ["MIT"] }],
  };

  try {
    // 1. Guest actor rejected with 403
    const guestActor = makeActor({ id: "guest-user", guest: true, admin: false });
    const guestReq = makeStoreRequest("compile_source", payload);
    const guestRes = await storeResponse(guestReq, storage, guestActor, null, null);
    assert.equal(guestRes.status, 403, `guest compile_source must be rejected with 403, got ${guestRes.status}`);

    // 2. Unauthenticated actor rejected with 403
    const unauthReq = makeStoreRequest("compile_source", payload);
    const unauthRes = await storeResponse(unauthReq, storage, null, null, null);
    assert.equal(unauthRes.status, 403, `unauthenticated compile_source must be rejected with 403, got ${unauthRes.status}`);

    // 3. Cross-origin POST rejected with 403
    const signedInActor = makeActor({ id: "normal-user", guest: false, admin: false });
    const crossOriginReq = makeStoreRequest("compile_source", payload, {
      origin: "https://id.test",
      headers: { origin: "https://evil.example" },
    });
    const crossOriginRes = await storeResponse(crossOriginReq, storage, signedInActor, null, null);
    assert.equal(
      crossOriginRes.status,
      403,
      `cross-origin compile_source POST must be rejected with 403, got ${crossOriginRes.status}`,
    );
  } finally {
    storage.close();
  }
});
