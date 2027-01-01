// Round 7 Opaque-Box E2E — Tier 4 Full Cross-Round Acceptance Suite (All 11 Areas)
// Every test names its oracle per doc/agents/testing-doctrine.md.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";

import {
  ALL_25_SYSTEMS,
  ID_EXPLORER_ROOT,
  REPO_ROOT,
  readRepoFile,
  sha256Hex,
} from "../r6-e2e/harness.mjs";
import { defaultRegistry } from "../../platforms/system-registry.mjs";
import {
  VM_CORE_SHA256_MAP,
  VM_CORE_SYSTEM_MAP,
} from "../../src/vm-score-verifier.mjs";
import { BUILTIN_WATCH_DESCRIPTORS } from "../../platforms/ram-watch/index.mjs";
import { CABINET_REGISTRY } from "../../super/cabinet-registry.mjs";

const SHA1_40_RE = /^[0-9a-f]{40}$/;
const SHA256_64_RE = /^[0-9a-f]{64}$/;

// ---------------------------------------------------------------------------
// Acceptance 1 (Area 4): 206/206 mirrored sources in vendor_lock.json
// ---------------------------------------------------------------------------

test("Acceptance 1 (Area 4): 206/206 mirrored permissive vendor sources in vendor_lock.json (oracle: ORIGINAL_REQUEST Area 4)", async () => {
  const lockRaw = await readRepoFile("pkgs/id/scripts/vendor_lock.json");
  const lock = JSON.parse(lockRaw);
  const sourcesObj = lock.sources && typeof lock.sources === "object" ? lock.sources : {};
  const entries = Array.isArray(sourcesObj) ? sourcesObj : Object.entries(sourcesObj).map(([id, v]) => ({ id, ...v }));

  assert.ok(entries.length >= 206, `Expected >= 206 sources in vendor_lock.json, got ${entries.length}`);

  const unmirrored = [];
  const badSha = [];
  for (const src of entries) {
    if (src.mirrored !== true) {
      unmirrored.push(src.id || src.sourceId || "unknown");
    }
    const rev = src.upstreamRevision || src.commit || src.rev || "";
    if (!SHA1_40_RE.test(rev)) {
      badSha.push(`${src.id || src.sourceId}: ${rev}`);
    }
  }
  assert.deepEqual(unmirrored, [], `Expected 206/206 mirrored sources, unmirrored: ${unmirrored.slice(0, 10).join(", ")}`);
  assert.deepEqual(badSha, [], `Expected valid 40-hex commit SHA on all sources: ${badSha.slice(0, 10).join(", ")}`);
});

// ---------------------------------------------------------------------------
// Acceptance 2 (Area 11): 1,393 unique cartridges in vendored-cartridges.json
// ---------------------------------------------------------------------------

test("Acceptance 2 (Area 11): 1,393 unique cartridges in vendored-cartridges.json with zero duplicates (oracle: ORIGINAL_REQUEST Area 11)", async () => {
  const raw = readFileSync(resolve(ID_EXPLORER_ROOT, "src/vendored-cartridges.json"), "utf8");
  const index = JSON.parse(raw);
  const carts = Array.isArray(index.cartridges) ? index.cartridges : [];

  assert.ok(carts.length >= 1393, `Expected >= 1,393 unique cartridges, got ${carts.length}`);

  const seenIds = new Set();
  const seenSysSha = new Set();
  const dupIds = [];
  const dupSysSha = [];

  for (const c of carts) {
    assert.ok(typeof c.cartridgeId === "string" && c.cartridgeId.length > 0, "Every cartridge needs cartridgeId");
    assert.ok(ALL_25_SYSTEMS.includes(c.systemId), `Unknown systemId "${c.systemId}" on ${c.cartridgeId}`);
    assert.match(c.sha256 || "", SHA256_64_RE, `Invalid sha256 on ${c.cartridgeId}`);

    if (seenIds.has(c.cartridgeId)) dupIds.push(c.cartridgeId);
    seenIds.add(c.cartridgeId);

    const sysSha = `${c.systemId}:${c.sha256}`;
    if (seenSysSha.has(sysSha)) dupSysSha.push(`${c.cartridgeId} (${sysSha})`);
    seenSysSha.add(sysSha);
  }

  assert.deepEqual(dupIds, [], `Found duplicate cartridgeIds: ${dupIds.slice(0, 10).join(", ")}`);
  assert.deepEqual(dupSysSha, [], `Found duplicate (systemId, sha256): ${dupSysSha.slice(0, 10).join(", ")}`);
});

// ---------------------------------------------------------------------------
// Acceptance 3 (Area 5): 25/25 VM profiles in system-registry.mjs
// ---------------------------------------------------------------------------

test("Acceptance 3 (Area 5): all 25/25 cartridge-machine VM profiles registered in system-registry.mjs (oracle: ORIGINAL_REQUEST Area 5)", () => {
  const profiles = defaultRegistry.list();
  assert.equal(profiles.length, 25, `Expected 25 VM profiles, got ${profiles.length}`);
  const registeredIds = new Set(profiles.map((p) => p.systemId));
  for (const sysId of ALL_25_SYSTEMS) {
    assert.ok(registeredIds.has(sysId), `Missing VM profile in system-registry.mjs: ${sysId}`);
  }
});

// ---------------------------------------------------------------------------
// Acceptance 4 (Area 10): 23/23 exact VM_CORE_SHA256_MAP hashes match on-disk WASM cores
// ---------------------------------------------------------------------------

test("Acceptance 4 (Area 10): all 23/23 VM_CORE_SHA256_MAP entries match exact SHA-256 of on-disk Zig WASM cores (oracle: Ed25519 verifier core integrity)", () => {
  const keys = Object.keys(VM_CORE_SHA256_MAP);
  assert.equal(keys.length, 23, `Expected 23 entries in VM_CORE_SHA256_MAP, got ${keys.length}`);

  const mismatches = [];
  for (const sysId of keys) {
    const relFromSrc = VM_CORE_SYSTEM_MAP[sysId];
    assert.ok(relFromSrc, `Missing VM_CORE_SYSTEM_MAP entry for ${sysId}`);
    const absWasm = resolve(ID_EXPLORER_ROOT, "src", relFromSrc);
    if (!existsSync(absWasm)) {
      mismatches.push(`${sysId}: missing WASM core file at ${absWasm}`);
      continue;
    }
    const actualSha = sha256Hex(readFileSync(absWasm));
    const expectedSha = VM_CORE_SHA256_MAP[sysId];
    if (actualSha !== expectedSha) {
      mismatches.push(`${sysId}: expected ${expectedSha}, got ${actualSha}`);
    }
  }
  assert.deepEqual(mismatches, [], `VM_CORE_SHA256_MAP mismatches:\n${mismatches.join("\n")}`);
});

// ---------------------------------------------------------------------------
// Acceptance 5 (Area 10): 60 RAM-watch descriptors spanning all 25/25 VMs
// ---------------------------------------------------------------------------

test("Acceptance 5 (Area 10): >= 60 RAM-watch descriptors covering all 25/25 VMs (oracle: ORIGINAL_REQUEST Area 10)", () => {
  assert.ok(
    BUILTIN_WATCH_DESCRIPTORS.length >= 60,
    `Expected >= 60 RAM-watch descriptors, got ${BUILTIN_WATCH_DESCRIPTORS.length}`,
  );
  const seenIds = new Set();
  const coveredSystems = new Set();
  for (const desc of BUILTIN_WATCH_DESCRIPTORS) {
    const descId = desc.descriptorId || desc.id;
    assert.ok(typeof descId === "string" && descId.length > 0, "Every RAM-watch descriptor needs an id");
    assert.equal(seenIds.has(descId), false, `Duplicate RAM-watch descriptor id: ${descId}`);
    seenIds.add(descId);
    if (typeof desc.systemId === "string") {
      coveredSystems.add(desc.systemId);
    }
  }
  const missingVms = ALL_25_SYSTEMS.filter((id) => !coveredSystems.has(id));
  assert.deepEqual(missingVms, [], `RAM-watch descriptors missing coverage for VMs: ${missingVms.join(", ")}`);
});

// ---------------------------------------------------------------------------
// Acceptance 6 (Areas 8 & 11): 0 duplicate cabinets in cabinet-registry.mjs
// ---------------------------------------------------------------------------

test("Acceptance 6 (Areas 8 & 11): zero duplicate cabinets in super/cabinet-registry.mjs (oracle: Warehouse deduplication invariant)", () => {
  assert.ok(CABINET_REGISTRY.length >= 420, `Expected >= 420 cabinets in CABINET_REGISTRY, got ${CABINET_REGISTRY.length}`);
  const seen = new Set();
  const dups = [];
  for (const id of CABINET_REGISTRY) {
    if (seen.has(id)) dups.push(id);
    seen.add(id);
  }
  assert.deepEqual(dups, [], `Duplicate cabinet IDs in super/cabinet-registry.mjs: ${dups.join(", ")}`);
});

// ---------------------------------------------------------------------------
// Acceptance 7 (Deployment / Staging): staged-imports compliance
// ---------------------------------------------------------------------------

test("Acceptance 7 (Staging): build-starter.sh passes staged-imports compliance with zero missing static imports (oracle: test/staged-imports.test.mjs)", () => {
  const result = spawnSync(
    process.execPath,
    ["--test", resolve(ID_EXPLORER_ROOT, "test/staged-imports.test.mjs")],
    { cwd: REPO_ROOT, encoding: "utf8", timeout: 30_000 },
  );
  assert.equal(
    result.status,
    0,
    `staged-imports.test.mjs failed (exit ${result.status}):\n${result.stdout}\n${result.stderr}`,
  );
});
