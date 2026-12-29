import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";

import { checkSpdxPolicy, defaultRegistry } from "../../platforms/system-registry.mjs";
import { assertAdapterContract, validateDiagnostics } from "../../platforms/adapter-contract.mjs";
import { validateCartridgeManifest } from "../../platforms/cartridge-manifest.mjs";
import { extractSafeNoticeEntry } from "../../platforms/notices-panel.mjs";
import { buildSaveKey } from "../../platforms/save-envelope.mjs";
import { storeActor, storeResponse } from "../../src/store.mjs";
import { catalogDb } from "../catalog-db.mjs";

import {
  FORBIDDEN_BRANCH_OR_TAG_REF_RE,
  NEW_RETRO_SYSTEMS,
  SHA40_RE,
  SHA256_RE,
  dynamicImportRepo,
  fileExists,
  instantiateAdapter,
  isCommitPinnedGitHubUrl,
  isVendorMirrorUrl,
  readJson,
  repoPath,
  runPython,
  sha256Bytes,
  sha256File,
} from "./_helpers.mjs";

// ---------------------------------------------------------------------------
// Workload 1: Full-Catalog Sweep (all ~380+ packaged apps)
// ---------------------------------------------------------------------------
test("Workload: full-catalog sweep verifies SPDX license, author, copyright, 40-char sourceCommit, and commit-pinned sourceUrl on every app (oracle: F1, F9, F19)", () => {
  const packaged = readJson(repoPath("pkgs/id-explorer/src/packaged.json"));
  assert.ok(packaged.length >= 380, `expected >= 380 packaged apps (including 4 new #23598 games), found ${packaged.length}`);

  const commits = new Set();
  for (const app of packaged) {
    assert.equal(checkSpdxPolicy(app.license).ok, true, `${app.id}: invalid license '${app.license}'`);
    assert.ok(typeof app.author === "string" && app.author.trim().length > 0, `${app.id}: missing author`);
    assert.ok(typeof app.copyright === "string" && app.copyright.trim().length > 0, `${app.id}: missing copyright`);
    assert.match(String(app.sourceCommit ?? ""), SHA40_RE, `${app.id}: sourceCommit must be 40-char hex`);
    assert.ok(isCommitPinnedGitHubUrl(app.sourceUrl), `${app.id}: sourceUrl must be commit-SHA pinned`);
    assert.doesNotMatch(app.sourceUrl, FORBIDDEN_BRANCH_OR_TAG_REF_RE, `${app.id}: sourceUrl must not use branch/tag`);
    commits.add(app.sourceCommit);
  }
  assert.equal(commits.size, 1, `all in-repo packaged apps should share a single build sourceCommit (found ${commits.size})`);
});

// ---------------------------------------------------------------------------
// Workload 2: Full 76-ROM CHIP-8 Archive Sweep
// ---------------------------------------------------------------------------
test("Workload: all 76 vetted CHIP-8/S-CHIP/XO-CHIP ROMs exist on disk with matching SHA-256 and pass validateCartridgeManifest (oracle: F7, F8)", () => {
  const cartDir = repoPath("pkgs/id/apps/chip8/cartridges");
  const manifest = readJson(path.join(cartDir, "manifest.json"));
  const entries = Array.isArray(manifest) ? manifest : (manifest.cartridges ?? manifest.entries ?? []);
  assert.equal(entries.length, 76, `expected exactly 76 vetted CHIP-8 archive cartridges, found ${entries.length}`);

  const seenIds = new Set();
  const profileCounts = { chip8: 0, superchip: 0, xochip: 0 };
  for (const entry of entries) {
    const id = entry.cartridgeId;
    assert.ok(!seenIds.has(id), `duplicate cartridgeId: ${id}`);
    seenIds.add(id);

    const sysDesc = defaultRegistry.get(entry.systemId);
    const v = validateCartridgeManifest(entry, sysDesc);
    assert.equal(v.ok, true, `${id}: manifest invalid: ${v.errors?.join("; ")}`);
    assert.equal(entry.spdx, "CC0-1.0", `${id}: expected CC0-1.0`);
    assert.match(entry.sha256, SHA256_RE, `${id}: invalid sha256`);

    // Locate ROM file under cartridges/roms/ or cartridges/ using upstreamUrl filename or slug
    const slug = id.split("/").pop();
    const urlBase = entry.upstreamUrl ? path.basename(new URL(entry.upstreamUrl).pathname) : `${slug}.ch8`;
    const candidates = [
      path.join(cartDir, "roms", urlBase),
      path.join(cartDir, urlBase),
      path.join(cartDir, "roms", `${slug}.ch8`),
      path.join(cartDir, `${slug}.ch8`),
    ];
    const romFile = candidates.find((p) => fileExists(p));
    assert.ok(romFile, `${id}: missing ROM binary (checked ${candidates.join(", ")})`);
    assert.equal(sha256File(romFile), entry.sha256, `${id}: SHA-256 mismatch on disk`);

    profileCounts[entry.profileId] = (profileCounts[entry.profileId] ?? 0) + 1;
  }

  assert.equal(profileCounts.chip8, 40);
  assert.equal(profileCounts.superchip, 17);
  assert.equal(profileCounts.xochip, 19);
});

// ---------------------------------------------------------------------------
// Workload 3: 25-VM Registry & 5-New-Retro-VM 60-Frame Determinism Sweep
// ---------------------------------------------------------------------------
test("Workload: all 5 new retro VMs (dos, snes, genesis, psx, n64) are deterministic across two independent 60-frame runs (oracle: F16, F18)", async () => {
  assert.ok(defaultRegistry.list().length >= 25, `expected >= 25 registered systems, found ${defaultRegistry.list().length}`);

  for (const sysId of NEW_RETRO_SYSTEMS) {
    const mod = await dynamicImportRepo(`pkgs/id-explorer/platforms/adapters/${sysId}.mjs`);
    const fixtureDir = repoPath(`pkgs/id-explorer/platforms/fixtures/${sysId}`);
    const manifest = readJson(path.join(fixtureDir, "manifest.json"));
    const list = Array.isArray(manifest) ? manifest : (manifest.cartridges ?? manifest.entries ?? manifest.fixtures ?? []);
    assert.ok(list.length > 0, `${sysId}: fixture manifest must list at least one fixture`);

    const first = list[0];
    const candidateRel = first.file ?? first.path ?? first.romPath ?? first.filename;
    const romPath = candidateRel
      ? (fileExists(path.join(fixtureDir, candidateRel)) ? path.join(fixtureDir, candidateRel) : repoPath(candidateRel))
      : fs
          .readdirSync(fixtureDir)
          .map((f) => path.join(fixtureDir, f))
          .find((f) => fs.statSync(f).isFile() && !f.endsWith(".json") && !f.endsWith(".md") && !f.endsWith(".wasm"));
    assert.ok(romPath && fileExists(romPath), `${sysId}: fixture binary not found`);
    const romBytes = fs.readFileSync(romPath);

    const runOnce = async () => {
      const adapter = instantiateAdapter(mod, sysId);
      assertAdapterContract(adapter);
      await adapter.load(romBytes);
      for (let f = 0; f < 60; f += 1) {
        adapter.runFrame();
      }
      const frame = adapter.getFrame();
      const dbg = adapter.getDebugState();
      const mem = adapter.readMemory(0, 64);
      const diag = adapter.getDiagnostics();
      assert.equal(validateDiagnostics(diag).ok, true, `${sysId}: diagnostics invalid after 60 frames`);
      return {
        frameHash: frame?.pixels ? sha256Bytes(frame.pixels) : sha256Bytes(Buffer.from(JSON.stringify(frame ?? {}))),
        memHash: sha256Bytes(mem),
        pc: dbg.pc,
      };
    };

    const runA = await runOnce();
    const runB = await runOnce();
    assert.deepEqual(runA, runB, `${sysId}: 60-frame execution must be byte-for-byte deterministic`);
  }
});

// ---------------------------------------------------------------------------
// Workload 4: Multi-Cartridge Publishing, Filtering & Isolated Save Keys
// ---------------------------------------------------------------------------
test("Workload: publish 10 cartridges across multiple systems in catalogDb, verify search/filtering and distinct save keys (oracle: F14, F15, F17)", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/sub", "publisher@example.org", "owner@example.org", "publisher@example.org");
  const origin = "https://id.test";
  const systems = ["chip8", "nes", "dos", "snes", "genesis"];
  const publishedIds = [];
  const saveKeys = new Set();

  for (let i = 0; i < 10; i += 1) {
    const sysId = systems[i % systems.length];
    const profileId = defaultRegistry.get(sysId)?.profileId ?? sysId;
    const rev = String(i).repeat(40).slice(0, 40);
    const payload = Uint8Array.from([0x00, 0xe0, 0x60, i, 0x12, 0x00, i * 3, i * 7]);
    const sha = sha256Bytes(payload);
    saveKeys.add(buildSaveKey(sysId, profileId, sha));

    const resp = await storeResponse(
      new Request(`${origin}/try/store/api`, {
        method: "POST",
        headers: { origin, "content-type": "application/json" },
        body: JSON.stringify({
          op: "publish",
          listing: {
            kind: "cartridge",
            name: `Workload Cart ${i} (${sysId})`,
            namespace: actor.id,
            description: `Workload cartridge #${i} targeting ${sysId}`,
            platforms: ["Web"],
            version: "1.0.0",
            topology: "local",
            primaryGenre: "arcade",
            systemId: sysId,
            profileId,
            spdx: "MIT",
            licenseState: "declared",
            cartridgeSha256: sha,
            upstreamUrl: `https://github.com/example-org/workload/blob/${rev}/cart_${i}.bin`,
            upstreamRevision: rev,
            vendorUrl: `https://github.com/developing-today-vendored/workload/blob/${rev}/cart_${i}.bin`,
            vendorRevision: rev,
          },
          filename: `cart_${i}.bin`,
          base64: Buffer.from(payload).toString("base64"),
        }),
      }),
      db,
      actor,
      { fetch: () => new Response(null, { status: 404 }) },
    );
    assert.equal(resp.status, 200, `cartridge #${i} (${sysId}) publish failed: ${resp.status}`);
    const { id } = await resp.json();
    publishedIds.push(id);
  }

  assert.equal(saveKeys.size, 10, "all 10 cartridges must resolve to 10 distinct save keys");

  const listResp = await storeResponse(
    new Request(`${origin}/try/store/api`),
    db,
    actor,
    { fetch: () => new Response(null, { status: 404 }) },
  );
  const { listings } = await listResp.json();
  const carts = listings.filter((x) => x.kind === "cartridge" && publishedIds.includes(x.id));
  assert.equal(carts.length, 10, "all 10 published cartridges must be returned by Store API");
  for (const sysId of systems) {
    const forSys = carts.filter((c) => c.systemId === sysId);
    assert.equal(forSys.length, 2, `expected 2 published cartridges for ${sysId}, got ${forSys.length}`);
  }
});

// ---------------------------------------------------------------------------
// Workload 5: Full Notices Directory Audit
// ---------------------------------------------------------------------------
test("Workload: all notice JSONs under platforms/notices/ pass check_licenses.py, extractSafeNoticeEntry, commercialUse, SPDX, and commit-SHA vendor URLs (oracle: F2, F8, F10, F18)", () => {
  const noticesDir = repoPath("pkgs/id-explorer/platforms/notices");
  const noticeFiles = fs.readdirSync(noticesDir).filter((f) => f.endsWith(".json")).sort();
  assert.ok(noticeFiles.length >= 17, `expected >= 17 notice JSONs, found ${noticeFiles.length}`);

  const requiredPinnedVendorNotices = new Set([
    ...NEW_RETRO_SYSTEMS.map((s) => `${s}.json`),
    "chip8-archive.json",
  ]);
  for (const requiredFile of requiredPinnedVendorNotices) {
    assert.ok(
      noticeFiles.includes(requiredFile),
      `expected required Round 2 notice file to exist under platforms/notices/: ${requiredFile}`,
    );
  }

  const licCheck = runPython("pkgs/id/scripts/check_licenses.py", ["--check"]);
  assert.equal(licCheck.status, 0, `check_licenses.py --check failed:\n${licCheck.combined}`);

  const round2PinViolations = [];

  for (const file of noticeFiles) {
    const raw = readJson(path.join(noticesDir, file));
    const safe = extractSafeNoticeEntry(raw);
    assert.ok(safe, `${file}: failed extractSafeNoticeEntry()`);
    assert.equal(checkSpdxPolicy(safe.spdx).ok, true, `${file}: non-commercial-safe SPDX '${safe.spdx}'`);
    assert.equal(raw.commercialUse, true, `${file}: commercialUse must be true`);
    if (safe.upstreamUrl) {
      assert.doesNotMatch(
        safe.upstreamUrl,
        FORBIDDEN_BRANCH_OR_TAG_REF_RE,
        `${file}: upstreamUrl must not use branch/tag/short-SHA: ${safe.upstreamUrl}`,
      );
    }
    if (safe.vendorUrl) {
      assert.doesNotMatch(
        safe.vendorUrl,
        FORBIDDEN_BRANCH_OR_TAG_REF_RE,
        `${file}: vendorUrl must not use branch/tag/short-SHA: ${safe.vendorUrl}`,
      );
      assert.ok(
        isVendorMirrorUrl(safe.vendorUrl),
        `${file}: vendorUrl must be a 40-char commit-SHA pinned developing-today-vendored URL, got: ${safe.vendorUrl}`,
      );
      assert.ok(
        SHA40_RE.test(String(safe.vendorRevision ?? "")),
        `${file}: vendorRevision must be 40-char lowercase hex SHA when vendorUrl is present, got: ${safe.vendorRevision}`,
      );
    }
    if (requiredPinnedVendorNotices.has(file)) {
      if (!isCommitPinnedGitHubUrl(safe.upstreamUrl)) {
        round2PinViolations.push(
          `${file}: upstreamUrl must be 40-char commit-SHA pinned GitHub URL (rejects bare repo URLs and branch/tag refs), got: ${safe.upstreamUrl}`,
        );
      }
      if (!isVendorMirrorUrl(safe.vendorUrl)) {
        round2PinViolations.push(
          `${file}: vendorUrl must be present and pinned to a 40-char commit SHA in developing-today-vendored, got: ${safe.vendorUrl}`,
        );
      }
      if (!SHA40_RE.test(String(safe.vendorRevision ?? ""))) {
        round2PinViolations.push(
          `${file}: vendorRevision must be 40-char lowercase hex SHA, got: ${safe.vendorRevision}`,
        );
      }
    }
  }

  assert.equal(
    round2PinViolations.length,
    0,
    `Round 2 notices failed commit-SHA upstream/vendor pin contract:\n- ${round2PinViolations.join("\n- ")}`,
  );
});
