// Round 3 E2E — Tier 1: Feature Coverage (Provenance Graph, SPDX Licenses & Live Source Compile)
// Covers Features F15, F16, F17 (PROJECT.md § Feature Inventory & Interface Contracts #3 & #4).

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { descriptor, digest, merge as mergeGraph, pack as packGraph, unpack as unpackGraph } from "../../graph/pack.mjs";
import {
  ALL_25_SYSTEMS,
  ID_EXPLORER_ROOT,
  REPO_ROOT,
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

const SAMPLE_MIT_V1 = [
  "MIT License",
  "",
  "Copyright (c) 2025 Example Contributors",
  "",
  "Permission is hereby granted, free of charge, to any person obtaining a copy",
  "of this software and associated documentation files (the \"Software\"), to deal",
  "in the Software without restriction.",
  "",
].join("\n");

const SAMPLE_MIT_V2 = SAMPLE_MIT_V1.replace("2025", "2026");

const SAMPLE_APACHE = [
  "Apache License",
  "Version 2.0, January 2004",
  "https://www.apache.org/licenses/",
  "",
  "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION",
  "",
].join("\n");

const VALID_COMMIT_SHA = "477b981ec2ac9cbb60900154ed92640456e7dca6";

const VALID_PICO8_SOURCE = [
  "pico-8 cartridge // http://www.pico-8.com",
  "version 41",
  "__lua__",
  "function _init()",
  " x = 16",
  "end",
  "function _update()",
  " x += 1",
  "end",
  "function _draw()",
  " cls()",
  " pset(x % 128, 16, 7)",
  "end",
  "",
].join("\n");

const VALID_ROC_ENTRY = "apps/demo/web/main.roc";
const VALID_ROC_SOURCE = [
  'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }',
  "",
  'program = "hello-r3-compile"',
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

function getHeadSha() {
  return execFileSync("git", ["rev-parse", "HEAD"], {
    cwd: REPO_ROOT,
    encoding: "utf8",
  }).trim();
}

function normalizeGraphPackResult(rawPack) {
  if (rawPack instanceof Uint8Array) return rawPack;
  if (rawPack && typeof rawPack === "object") {
    if (rawPack.packBytes instanceof Uint8Array) return rawPack.packBytes;
    if (typeof rawPack.packBase64 === "string") {
      return new Uint8Array(Buffer.from(rawPack.packBase64, "base64"));
    }
    return rawPack;
  }
  if (typeof rawPack === "string") {
    return new Uint8Array(Buffer.from(rawPack, "base64"));
  }
  assert.fail(`Unsupported graphPack representation: ${typeof rawPack}`);
}

function getCompilerEntry(mod, systemId) {
  if (typeof mod.getCartridgeCompiler === "function") {
    return mod.getCartridgeCompiler(systemId);
  }
  if (typeof mod.getCompilerCapabilities === "function") {
    return mod.getCompilerCapabilities(systemId);
  }
  if (mod.CARTRIDGE_COMPILERS && typeof mod.CARTRIDGE_COMPILERS === "object") {
    return mod.CARTRIDGE_COMPILERS instanceof Map
      ? mod.CARTRIDGE_COMPILERS.get(systemId)
      : mod.CARTRIDGE_COMPILERS[systemId];
  }
  if (typeof mod.listCartridgeCompilers === "function") {
    const list = mod.listCartridgeCompilers();
    return list.find((item) => item?.systemId === systemId || item?.id === systemId);
  }
  assert.fail(
    `platforms/cartridge-compiler.mjs must export getCartridgeCompiler, CARTRIDGE_COMPILERS, or listCartridgeCompilers (found: [${Object.keys(mod).join(", ")}])`,
  );
}

// ===========================================================================
// F15: Content-Addressed LicenseFile & SpdxLicense Graph (>= 5 happy-path tests)
// ===========================================================================

test("F15.1 builds canonical id.spdx-license/v1 and id.license-file/v1 nodes valid under id.graph-pack/v2 (oracle: PROJECT.md Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", [
    "buildLicenseGraph",
    "spdxLicenseNode",
    "licenseFileNode",
  ]);

  const exactBytes = utf8.encode(SAMPLE_MIT_V1);
  const res = mod.buildLicenseGraph({
    subject: { id: "app-alpha", title: "App Alpha" },
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: exactBytes, spdxIds: ["MIT"] }],
  });

  const { objects, blobs } = assertValidGraphPack(res.packBytes, { expectV2: true });

  const spdxNodes = findNodesBySchema(objects, "id.spdx-license/v1", blobs);
  assert.equal(spdxNodes.length, 1, "expected exactly 1 SpdxLicense node");
  const [spdxId, spdxObj, spdxBody] = spdxNodes[0];
  assert.equal(spdxObj.format, "record");
  assert.equal(spdxBody.schema, "id.spdx-license/v1");
  assert.equal(spdxBody.spdxId, "MIT");

  const lfNodes = findNodesByLabel(objects, "id.license-file/v1");
  assert.equal(lfNodes.length, 1, "expected exactly 1 LicenseFile node");
  const [lfId, lfObj] = lfNodes[0];
  assert.equal(lfObj.format, "text");
  assert.equal(lfObj.label, "id.license-file/v1");
  assert.deepEqual(lfObj.sources, []);
  assert.equal(lfObj.hash, digest(exactBytes));
  assert.equal(lfObj.size, exactBytes.length);

  const lfToSpdx = findLinks(objects, { from: lfId, to: spdxId, relation: "spdx-license" });
  assert.equal(lfToSpdx.length, 1, "LicenseFile must link to SpdxLicense via spdx-license");
});

test("F15.2 deduplicates identical LicenseFile bytes across different apps and filenames to exact same node IDs (oracle: ORIGINAL_REQUEST.md + Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["buildLicenseGraph"]);

  const exactBytes = utf8.encode(SAMPLE_MIT_V1);
  const appA = mod.buildLicenseGraph({
    subject: { id: "app-one", title: "App One" },
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: exactBytes, spdxIds: ["MIT"] }],
  });
  const appB = mod.buildLicenseGraph({
    subject: { id: "app-two", title: "App Two" },
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE", bytes: exactBytes, spdxIds: ["MIT"] }],
  });

  assert.equal(appA.ids.licenseFileIds.length, 1);
  assert.equal(appB.ids.licenseFileIds.length, 1);
  assert.equal(
    appA.ids.licenseFileIds[0].id,
    appB.ids.licenseFileIds[0].id,
    "Identical license bytes with different filenames must share one LicenseFile object ID",
  );
  assert.equal(
    appA.ids.licenseFileIds[0].hash,
    appB.ids.licenseFileIds[0].hash,
    "Identical license bytes must share one BLAKE3 blob hash",
  );
  assert.equal(
    appA.ids.spdxIds.MIT,
    appB.ids.spdxIds.MIT,
    "Both apps must share the exact same SpdxLicense(MIT) object ID",
  );

  const merged = mergeGraph(unpackGraph(appA.packBytes), unpackGraph(appB.packBytes));
  const verified = assertValidGraphPack(merged, { expectV2: true });
  assert.equal(findNodesByLabel(verified.objects, "id.license-file/v1").length, 1);
  assert.equal(findNodesBySchema(verified.objects, "id.spdx-license/v1", verified.blobs).length, 1);
});

test("F15.3 dual-licensed repo apps (MIT OR Apache-2.0) link to both SpdxLicense nodes and both LicenseFile hashes (oracle: ORIGINAL_REQUEST.md + Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["buildLicenseGraph"]);

  const mitBytes = readFileSync(join(REPO_ROOT, "LICENSE-MIT"));
  const apacheBytes = readFileSync(join(REPO_ROOT, "LICENSE-APACHE-2.0"));

  const res = mod.buildLicenseGraph({
    subject: { id: "repo-app-demo", title: "Repo App Demo" },
    spdxExpression: "MIT OR Apache-2.0",
    licenseFiles: [
      { filename: "LICENSE-MIT", bytes: new Uint8Array(mitBytes), spdxIds: ["MIT"] },
      { filename: "LICENSE-APACHE-2.0", bytes: new Uint8Array(apacheBytes), spdxIds: ["Apache-2.0"] },
    ],
  });

  const { objects, blobs } = assertValidGraphPack(res.packBytes, { expectV2: true });
  const spdxNodes = findNodesBySchema(objects, "id.spdx-license/v1", blobs);
  const spdxByName = new Map(spdxNodes.map(([id, , body]) => [body.spdxId, id]));
  assert.ok(spdxByName.has("MIT"), "must emit SpdxLicense(MIT)");
  assert.ok(spdxByName.has("Apache-2.0"), "must emit SpdxLicense(Apache-2.0)");

  const subjectId = res.ids.subjectId;
  assert.ok(subjectId, "subjectId must be populated");
  assert.equal(findLinks(objects, { from: subjectId, to: spdxByName.get("MIT"), relation: "spdx-license" }).length, 1);
  assert.equal(findLinks(objects, { from: subjectId, to: spdxByName.get("Apache-2.0"), relation: "spdx-license" }).length, 1);

  assert.equal(res.ids.licenseFileIds.length, 2);
  const mitLf = res.ids.licenseFileIds.find((f) => f.filename === "LICENSE-MIT");
  const apacheLf = res.ids.licenseFileIds.find((f) => f.filename === "LICENSE-APACHE-2.0");
  assert.ok(mitLf && apacheLf);
  assert.notEqual(mitLf.id, apacheLf.id);
  assert.equal(findLinks(objects, { from: subjectId, to: mitLf.id, relation: "license-file" }).length, 1);
  assert.equal(findLinks(objects, { from: subjectId, to: apacheLf.id, relation: "license-file" }).length, 1);
  assert.equal(findLinks(objects, { from: mitLf.id, to: spdxByName.get("MIT"), relation: "spdx-license" }).length, 1);
  assert.equal(findLinks(objects, { from: apacheLf.id, to: spdxByName.get("Apache-2.0"), relation: "spdx-license" }).length, 1);
});

test("F15.4 updating LicenseFile text across releases creates new LicenseFile hash while linking both old and new to same SpdxLicense(MIT) (oracle: ORIGINAL_REQUEST.md + Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["buildLicenseGraph"]);

  const rel1 = mod.buildLicenseGraph({
    subject: { id: "app-v1", title: "App v1" },
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: SAMPLE_MIT_V1, spdxIds: ["MIT"] }],
  });
  const rel2 = mod.buildLicenseGraph({
    subject: { id: "app-v2", title: "App v2" },
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: SAMPLE_MIT_V2, spdxIds: ["MIT"] }],
  });

  const lf1 = rel1.ids.licenseFileIds[0];
  const lf2 = rel2.ids.licenseFileIds[0];
  assert.notEqual(lf1.id, lf2.id, "updated license text must produce a new LicenseFile ID");
  assert.notEqual(lf1.hash, lf2.hash, "updated license text must produce a new BLAKE3 hash");
  assert.equal(rel1.ids.spdxIds.MIT, rel2.ids.spdxIds.MIT, "SpdxLicense(MIT) ID must remain unchanged");

  const merged = mergeGraph(unpackGraph(rel1.packBytes), unpackGraph(rel2.packBytes));
  const { objects } = assertValidGraphPack(merged, { expectV2: true });
  const spdxMitId = rel1.ids.spdxIds.MIT;

  assert.equal(findNodesByLabel(objects, "id.license-file/v1").length, 2, "merged graph must contain both old and new LicenseFile nodes");
  assert.equal(findLinks(objects, { from: lf1.id, to: spdxMitId, relation: "spdx-license" }).length, 1);
  assert.equal(findLinks(objects, { from: lf2.id, to: spdxMitId, relation: "spdx-license" }).length, 1);
});

test("F15.5 provenance license graph packs round-trip cleanly through graph/pack.mjs pack/unpack/merge (oracle: Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["buildLicenseGraph"]);

  const g1 = mod.buildLicenseGraph({
    subject: { id: "pkg-a", title: "Pkg A" },
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: SAMPLE_MIT_V1, spdxIds: ["MIT"] }],
  });
  const g2 = mod.buildLicenseGraph({
    subject: { id: "pkg-b", title: "Pkg B" },
    spdxIds: ["Apache-2.0"],
    licenseFiles: [{ filename: "LICENSE-APACHE-2.0", bytes: SAMPLE_APACHE, spdxIds: ["Apache-2.0"] }],
  });

  const packed1 = packGraph({ objects: g1.objects, blobs: g1.blobs }, true);
  assert.deepEqual(packed1, g1.packBytes, "pack(g1, true) must match emitted packBytes");

  const u1 = unpackGraph(packed1);
  const u2 = unpackGraph(g2.packBytes);
  const merged = mergeGraph(u1, u2);
  const mergedBytes = packGraph(merged, true);
  const repacked = packGraph(unpackGraph(mergedBytes), true);
  assert.deepEqual(repacked, mergedBytes, "merged pack must round-trip byte-identically");
  assert.equal(findNodesByLabel(merged.objects, "id.license-file/v1").length, 2);
});

// ===========================================================================
// F16: Repo, GitHubRepo, DtRepo & GitCommit Graph (>= 5 happy-path tests)
// ===========================================================================

test("F16.1 builds canonical id.repo/v1, id.github-repo/v1, id.dt-repo/v1, and id.git-commit/v1 nodes (oracle: PROJECT.md Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["buildRepoCommitGraph"]);

  const res = mod.buildRepoCommitGraph({
    repo: "developing-today/code",
    dtRepoUrl: "https://git.security.cab/developing-today/code.git",
    commitSha: VALID_COMMIT_SHA,
    deploy: { worker: "id-explorer", commitSha: VALID_COMMIT_SHA, deployedAt: "2026-12-28T00:00:00Z" },
  });

  const { objects, blobs } = assertValidGraphPack(res.packBytes, { expectV2: true });

  const [, , repoBody] = findNodesBySchema(objects, "id.repo/v1", blobs)[0];
  assert.equal(repoBody.fullName, "developing-today/code");
  assert.equal(repoBody.org, "developing-today");
  assert.equal(repoBody.name, "code");

  const [, , ghBody] = findNodesBySchema(objects, "id.github-repo/v1", blobs)[0];
  assert.equal(ghBody.host, "github.com");
  assert.equal(ghBody.org, "developing-today");
  assert.equal(ghBody.repo, "code");
  assert.equal(ghBody.url, "https://github.com/developing-today/code");

  const [, , dtBody] = findNodesBySchema(objects, "id.dt-repo/v1", blobs)[0];
  assert.equal(dtBody.provider, "cloudflare-r2");
  assert.equal(dtBody.host, "git.security.cab");
  assert.equal(dtBody.url, "https://git.security.cab/developing-today/code.git");

  const [, , commitBody] = findNodesBySchema(objects, "id.git-commit/v1", blobs)[0];
  assert.equal(commitBody.sha, VALID_COMMIT_SHA);
  assert.equal(commitBody.repoFullName, "developing-today/code");
  assert.equal(commitBody.url, `https://github.com/developing-today/code/commit/${VALID_COMMIT_SHA}`);
});

test("F16.2 emits all Contract #3 directed links between Repo, GitHubRepo, DtRepo, GitCommit, and DeployRecord (oracle: PROJECT.md Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["buildRepoCommitGraph"]);

  const res = mod.buildRepoCommitGraph({
    repo: "developing-today/code",
    dtRepoUrl: "https://git.security.cab/developing-today/code.git",
    commitSha: VALID_COMMIT_SHA,
    deploy: { worker: "id-explorer", commitSha: VALID_COMMIT_SHA, deployedAt: "2026-12-28T01:00:00Z" },
  });

  const { objects } = assertValidGraphPack(res.packBytes, { expectV2: true });
  const { repoId, githubRepoId, dtRepoId, commitId, deployId } = res.ids;

  assert.ok(repoId && githubRepoId && dtRepoId && commitId && deployId);
  assert.equal(findLinks(objects, { from: repoId, to: githubRepoId, relation: "github-repo" }).length, 1);
  assert.equal(findLinks(objects, { from: repoId, to: dtRepoId, relation: "dt-repo" }).length, 1);
  assert.equal(findLinks(objects, { from: commitId, to: githubRepoId, relation: "in-repo" }).length, 1);
  assert.equal(findLinks(objects, { from: commitId, to: repoId, relation: "commit-of" }).length, 1);
  assert.equal(findLinks(objects, { from: commitId, to: dtRepoId, relation: "in-dt-repo" }).length, 1);
  assert.equal(findLinks(objects, { from: deployId, to: commitId, relation: "deployed-commit" }).length, 1);
});

test("F16.3 deduplicates identical org/repo + commit SHA across two apps/deploys to exact same node IDs (oracle: Contract #3)", async () => {
  const mod = await loadContractModule("src/provenance-graph.mjs", ["buildProvenanceGraph"]);

  const g1 = mod.buildProvenanceGraph({
    subject: { id: "app-x", title: "App X" },
    repo: "developing-today/code",
    commit: VALID_COMMIT_SHA,
  });
  const g2 = mod.buildProvenanceGraph({
    subject: { id: "app-y", title: "App Y" },
    repo: "developing-today/code",
    commit: VALID_COMMIT_SHA,
  });

  assert.equal(g1.ids.repoId, g2.ids.repoId);
  assert.equal(g1.ids.githubRepoId, g2.ids.githubRepoId);
  assert.equal(g1.ids.commitId, g2.ids.commitId);

  const merged = mergeGraph(unpackGraph(g1.packBytes), unpackGraph(g2.packBytes));
  const { objects, blobs } = assertValidGraphPack(merged, { expectV2: true });
  assert.equal(findNodesBySchema(objects, "id.repo/v1", blobs).length, 1);
  assert.equal(findNodesBySchema(objects, "id.github-repo/v1", blobs).length, 1);
  assert.equal(findNodesBySchema(objects, "id.git-commit/v1", blobs).length, 1);
});

test("F16.4 catalog.py --provenance-json emits commit-pinned Repo/GitHubRepo/DtRepo/GitCommit and license provenance (oracle: PROJECT.md F16)", async () => {
  const headSha = getHeadSha();
  const stdout = execFileSync(
    "python3",
    ["catalog.py", "--provenance-json", "--dt-repo-url", "https://git.security.cab/developing-today/code.git"],
    { cwd: ID_EXPLORER_ROOT, encoding: "utf8" },
  );
  const prov = JSON.parse(stdout);

  assert.equal(prov.repo?.fullName, "developing-today/code");
  assert.equal(prov.githubRepo?.url, "https://github.com/developing-today/code");
  assert.equal(prov.githubRepo?.host, "github.com");
  assert.equal(prov.gitCommit?.sha, headSha);
  assert.ok(prov.gitCommit?.url.includes(headSha), "gitCommit.url must pin the exact HEAD commit SHA");
  assert.equal(prov.dtRepo?.provider, "cloudflare-r2");
  assert.equal(prov.dtRepo?.host, "git.security.cab");
  assert.equal(prov.spdxExpression, "MIT OR Apache-2.0");
  assert.ok(Array.isArray(prov.licenseFiles) && prov.licenseFiles.some((f) => f.path === "LICENSE-MIT"));
  assert.ok(prov.licenseFiles.some((f) => f.path === "LICENSE-APACHE-2.0"));
});

test("F16.5 deploy.mjs emits GitCommit/Repo/GitHubRepo provenance matching git rev-parse HEAD (oracle: PROJECT.md F16)", async () => {
  const headSha = getHeadSha();
  const deployMod = await loadContractModule("deploy.mjs", ["buildDeployProvenance"]);

  const prov = deployMod.buildDeployProvenance({
    commit: headSha,
    dtRepoUrl: "https://git.security.cab/developing-today/code.git",
  });

  assert.equal(prov.repo?.schema, "id.repo/v1");
  assert.equal(prov.repo?.fullName, "developing-today/code");
  assert.equal(prov.githubRepo?.schema, "id.github-repo/v1");
  assert.equal(prov.githubRepo?.url, "https://github.com/developing-today/code");
  assert.equal(prov.gitCommit?.schema, "id.git-commit/v1");
  assert.equal(prov.gitCommit?.sha, headSha);
  assert.equal(prov.gitCommit?.url, `https://github.com/developing-today/code/commit/${headSha}`);
  assert.equal(prov.dtRepo?.provider, "cloudflare-r2");
  assert.equal(prov.deployRecord?.commitSha, headSha);

  // When built/ assets are present, also verify the CLI --dry-run --json output directly.
  if (existsSync(join(ID_EXPLORER_ROOT, "built"))) {
    const cliOut = execFileSync("node", ["deploy.mjs", "--dry-run", "--json"], {
      cwd: ID_EXPLORER_ROOT,
      encoding: "utf8",
    });
    const parsed = JSON.parse(cliOut);
    assert.equal(parsed.dryRun, true);
    assert.equal(parsed.version, headSha);
    assert.equal(parsed.provenance?.gitCommit?.sha, headSha);
    assert.equal(parsed.provenance?.repo?.fullName, "developing-today/code");
    assert.equal(parsed.provenance?.githubRepo?.url, "https://github.com/developing-today/code");
  }
});

// ===========================================================================
// F17: Live Runtime Source Compilation for Cartridges & Roc Apps (>= 5 tests)
// ===========================================================================

test("F17.1 platforms/cartridge-compiler.mjs covers all 25 registered systems from system-registry.mjs (oracle: PROJECT.md F17 + Contract #4)", async () => {
  const compilerMod = await loadContractModule("platforms/cartridge-compiler.mjs");
  const registryMod = await loadContractModule("platforms/system-registry.mjs", [
    "BUILTIN_SYSTEMS",
    "defaultRegistry",
  ]);

  const builtinIds = registryMod.BUILTIN_SYSTEMS.map((entry) => entry.systemId);
  const registryIds = registryMod.defaultRegistry.list().map((entry) => entry.systemId);
  assert.equal(builtinIds.length, 25, "expected 25 registered systems in BUILTIN_SYSTEMS");
  assert.equal(registryIds.length, 25, "expected 25 registered systems in defaultRegistry");

  for (const systemId of ALL_25_SYSTEMS) {
    assert.ok(registryIds.includes(systemId), `system ${systemId} must exist in defaultRegistry`);
    const entry = getCompilerEntry(compilerMod, systemId);
    assert.ok(entry && typeof entry === "object", `missing compiler metadata for system "${systemId}"`);
    const mode = entry.mode ?? entry.compileMode ?? entry.strategy;
    assert.ok(typeof mode === "string" && mode.length > 0, `compiler for "${systemId}" must declare a mode`);
  }
});

test("F17.2 compileSource() deterministically compiles cartridge source in-runtime with bit-identical output (oracle: PROJECT.md Contract #4)", async () => {
  const mod = await loadContractModule("src/source-compile.mjs", ["compileSource"]);

  const request = {
    targetKind: "cartridge",
    systemId: "pico8",
    files: [{ path: "main.p8", content: VALID_PICO8_SOURCE }],
    entry: "main.p8",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(SAMPLE_MIT_V1), spdxIds: ["MIT"] }],
  };

  const run1 = await mod.compileSource(request);
  const run2 = await mod.compileSource(request);

  assert.equal(run1.ok, true, `compileSource run 1 failed: ${run1.error ?? run1.reason}`);
  assert.equal(run2.ok, true, `compileSource run 2 failed: ${run2.error ?? run2.reason}`);
  assert.ok(run1.artifactBytes instanceof Uint8Array && run1.artifactBytes.length > 0);
  assert.equal(run1.artifactSha256, sha256Hex(run1.artifactBytes));
  assert.deepEqual(run1.artifactBytes, run2.artifactBytes, "compiled artifact bytes must be bit-identical across runs");
  assert.equal(run1.artifactSha256, run2.artifactSha256, "compiled artifactSha256 must be identical across runs");
  assert.ok(run1.graphIds && typeof run1.graphIds === "object");
  assertValidGraphPack(normalizeGraphPackResult(run1.graphPack), { expectV2: true });
});

test("F17.3 compileSource() for targetKind: 'roc' produces buildPlan without proof and admits Ed25519-signed id.roc.build/v1 proof (oracle: PROJECT.md Contract #4)", async () => {
  const mod = await loadContractModule("src/source-compile.mjs", ["compileSource"]);
  const rocBuild = await loadContractModule("src/roc-build.mjs", ["buildStatement"]);

  const baseReq = {
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: [{ path: VALID_ROC_ENTRY, content: VALID_ROC_SOURCE }],
    entry: VALID_ROC_ENTRY,
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(SAMPLE_MIT_V1), spdxIds: ["MIT"] }],
  };

  // Without a signed proof, Roc compile returns a deterministic buildPlan for isolated-builder handoff.
  const planRes = await mod.compileSource(baseReq);
  assert.equal(planRes.ok, false, "without buildProof, Roc compile must require isolated build");
  assert.equal(planRes.status, "isolated-build-required");
  assert.ok(planRes.buildPlan && typeof planRes.buildPlan === "object", "must return a buildPlan for isolated-builder handoff");
  assert.equal(planRes.buildPlan.schema, "id.roc.source-plan/v1");
  assert.equal(planRes.buildPlan.abi, "id.roc-web-wasm/v1");
  assert.equal(planRes.buildPlan.entry, VALID_ROC_ENTRY);
  assertValidGraphPack(normalizeGraphPackResult(planRes.graphPack), { expectV2: true });

  // With an isolated builder service, obtain the recipe plan and admit a real Ed25519-signed id.roc.build/v1 proof.
  const { service, builderKey } = await makeRocIsolatedService(VALID_ROC_ENTRY, VALID_ROC_SOURCE, "demo");
  const servicePlanRes = await mod.compileSource({ ...baseReq, service });
  assert.equal(servicePlanRes.ok, false, "service plan without proof must require isolated build");
  assert.equal(servicePlanRes.status, "isolated-build-required");
  assert.equal(servicePlanRes.buildPlan?.schema, "id.roc.recipe/v1");

  const { planKey: _planKey, ...recipe } = servicePlanRes.buildPlan;
  const fakeWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const outputHash = sha256Hex(fakeWasm);
  const record = await rocBuild.buildStatement(recipe, fakeWasm, Date.now(), {
    timeMs: 30,
    work: 50,
    memoryBytes: 1 << 16,
    outputBytes: fakeWasm.length,
  });
  const signature = Buffer.from(await builderKey.sign(record)).toString("hex");

  const admitted = await mod.compileSource({
    ...baseReq,
    service,
    buildProof: {
      record,
      signature,
      bytes: fakeWasm,
    },
  });

  assert.equal(admitted.ok, true, `expected signed id.roc.build/v1 proof admission to succeed: ${admitted.error ?? admitted.reason}`);
  assert.equal(admitted.status, "compiled");
  assert.ok(admitted.artifactBytes instanceof Uint8Array && admitted.artifactBytes.length > 0);
  assert.equal(admitted.artifactSha256, outputHash);
  assertValidGraphPack(normalizeGraphPackResult(admitted.graphPack), { expectV2: true });
});

test("F17.4 compileSource() graphPack links Artifact, SourceBundle, LicenseFile, SpdxLicense, Repo, GitHubRepo, and GitCommit (oracle: Contracts #3 & #4)", async () => {
  const mod = await loadContractModule("src/source-compile.mjs", ["compileSource"]);

  const res = await mod.compileSource({
    targetKind: "cartridge",
    systemId: "pico8",
    files: [{ path: "main.p8", content: VALID_PICO8_SOURCE }],
    entry: "main.p8",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(SAMPLE_MIT_V1), spdxIds: ["MIT"] }],
    repo: "developing-today/code",
    commit: VALID_COMMIT_SHA,
  });

  assert.equal(res.ok, true, `compileSource failed: ${res.error ?? res.reason}`);
  const { objects } = assertValidGraphPack(normalizeGraphPackResult(res.graphPack), { expectV2: true });
  const ids = res.graphIds;

  assert.ok(ids.artifactId && ids.sourceId && ids.repoId && ids.githubRepoId && ids.commitId);
  const spdxMitId = typeof ids.spdxIds === "object" && !Array.isArray(ids.spdxIds)
    ? ids.spdxIds.MIT
    : ids.spdxIds?.[0];
  const lfEntry = ids.licenseFileIds?.[0];
  const lfId = typeof lfEntry === "string" ? lfEntry : lfEntry?.id;
  assert.ok(spdxMitId && lfId, "graphIds must include spdxIds and licenseFileIds");

  assert.equal(findLinks(objects, { from: ids.artifactId, to: ids.sourceId, relation: "compiled-from" }).length, 1);
  assert.equal(findLinks(objects, { from: ids.artifactId, to: lfId, relation: "license-file" }).length, 1);
  assert.equal(findLinks(objects, { from: ids.artifactId, to: spdxMitId, relation: "spdx-license" }).length, 1);
  assert.equal(findLinks(objects, { from: lfId, to: spdxMitId, relation: "spdx-license" }).length, 1);
  assert.equal(findLinks(objects, { from: ids.repoId, to: ids.githubRepoId, relation: "github-repo" }).length, 1);
  assert.equal(findLinks(objects, { from: ids.commitId, to: ids.githubRepoId, relation: "in-repo" }).length, 1);
  assert.equal(findLinks(objects, { from: ids.commitId, to: ids.repoId, relation: "commit-of" }).length, 1);
});

test("F17.5 POST /try/store/api supports op: 'compile_source' and op: 'publish' with sourceFiles + licenseFiles + repo/commit (oracle: PROJECT.md Contract #4)", async () => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const storage = createMockCatalogDb();
  const actorId = "u-" + "c".repeat(64);
  const actor = makeActor({ id: actorId, admin: false, guest: false });

  try {
    const compileReq = makeStoreRequest("compile_source", {
      targetKind: "cartridge",
      systemId: "pico8",
      files: [{ path: "main.p8", content: VALID_PICO8_SOURCE }],
      entry: "main.p8",
      spdxIds: ["MIT"],
      licenseFiles: [{ filename: "LICENSE-MIT", text: SAMPLE_MIT_V1, spdxIds: ["MIT"] }],
      repo: "developing-today/code",
      commit: VALID_COMMIT_SHA,
    });
    const compileRes = await storeResponse(compileReq, storage, actor, null, null);
    assert.equal(compileRes.status, 200, `expected HTTP 200 for compile_source, got ${compileRes.status}`);
    const compileJson = await compileRes.json();
    assert.equal(compileJson.ok, true);
    assert.match(String(compileJson.artifactSha256), /^[0-9a-f]{64}$/);
    assert.ok(compileJson.graphIds, "compile_source response must include graphIds");
    assertValidGraphPack(normalizeGraphPackResult(compileJson.graphPack), { expectV2: true });

    const publishReq = makeStoreRequest("publish", {
      listing: {
        namespace: actorId,
        name: "r3-compiled-pico8",
        title: "R3 Compiled PICO-8",
        version: "0.1.0",
        description: "Compiled live from source in Round 3 E2E test",
        kind: "cartridge",
        topology: "local",
        shards: 1,
        primaryGenre: "arcade",
        genres: ["arcade"],
        platforms: ["Web"],
        required: [],
        optional: [],
        degraded: "",
        audience: "Everyone",
        image: "",
        video: "",
        launch: "",
        pages: [],
        systemId: "pico8",
        spdx: "MIT",
        licenseState: "declared",
      },
      spdxIds: ["MIT"],
      sourceFiles: [{ path: "main.p8", content: VALID_PICO8_SOURCE }],
      entry: "main.p8",
      licenseFiles: [{ filename: "LICENSE-MIT", text: SAMPLE_MIT_V1, spdxIds: ["MIT"] }],
      repo: "developing-today/code",
      commit: VALID_COMMIT_SHA,
    });
    const publishRes = await storeResponse(publishReq, storage, actor, null, null);
    assert.ok(
      publishRes.status === 200 || publishRes.status === 201,
      `expected HTTP 200/201 for publish with sourceFiles, got ${publishRes.status}`,
    );
    const publishJson = await publishRes.json();
    assert.ok(publishJson.graphIds || publishJson.provenance, "publish response must return provenance graphIds");
    if (publishJson.graphPack) {
      assertValidGraphPack(normalizeGraphPackResult(publishJson.graphPack), { expectV2: true });
    }
  } finally {
    storage.close();
  }
});
