// Round 8 Independent Opaque-Box E2E Tests — Tier 3: Cross-Feature Combinations.
//
// Exercises multi-component integration pipelines across Launchpad Store, R2/D1
// Provenance Graph, SuperWorld DO, First-Load Attribution Notices, Upgraded Retro
// Zig Cores, RAM-Watch, >4 MiB Binary Run ROM Uploads, workerd WASM-1.0 Interpreter
// Replay Verification, Ed25519 Receipts, Live WAT Source Compilation, Exact
// Incremental Warehouse Placement & Contested Zones, Option 3 Zero-Impact Telemetry,
// and Default-Unhide / Verified Roc Leaderboards.
//
// All R8 contracts are loaded dynamically inside test bodies via `./harness.mjs`
// so `node --check` passes and every test runs cleanly in isolation under `node --test`.

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  buildMinimalGbaMode5Rom,
  buildMinimalNesRom,
  buildMinimalWasm4Cart,
  buildMinimalWatSource,
  buildValidMzExe,
  createEd25519Keypair,
  createMockD1Database,
  createMockR2Bucket,
  createMockStorage,
  createSystemAdapter,
  isCommitPinnedGitHubBlobUrl,
  readRepoJson,
  readRepoText,
  requireModule,
  sha256Hex,
  stripJsComments,
} from "./harness.mjs";

const ORIGIN = "https://id.test";
const OWNER_EMAIL = "owner@example.org";
const ARTIST_EMAIL = "artist@example.org";
const EMPTY_ASSETS = { fetch: () => new Response(null, { status: 404 }) };

function makeActorId(n = 1) {
  return "u-" + n.toString(16).padStart(64, "0");
}

function makeEd25519RunServices(issuer = ORIGIN) {
  const kp = createEd25519Keypair();
  const keyId = sha256Hex(Buffer.from(kp.publicKeyHex, "hex"));
  const prefix = (text) => `id.run.receipt/v1\n${text}`;
  const services = {
    RUN_ISSUER: issuer,
    async runKey() {
      return { algorithm: "Ed25519", keyId, publicKey: kp.publicKeyHex };
    },
    async signRunReceipt(text) {
      return {
        algorithm: "Ed25519",
        keyId,
        signature: kp.sign(prefix(text)),
      };
    },
    async verifyRunReceipt(text, proof) {
      if (
        proof?.algorithm !== "Ed25519" ||
        proof.keyId !== keyId ||
        !/^[a-f0-9]{128}$/.test(proof.signature ?? "")
      ) {
        return false;
      }
      return kp.verify(prefix(text), proof.signature);
    },
  };
  return { keypair: kp, keyId, services };
}

function makeRunsEnv(t, { d1, packages, blobs, runServices, serveRuns }) {
  const tenantStates = new Map();
  const env = {
    ...runServices,
    RUN_SERVICES: runServices,
    GRAPH: d1,
    PACKAGES: packages,
    GRAPH_BLOBS: blobs,
    STORE: {
      idFromName(name) {
        return { toString: () => String(name) };
      },
      get(id) {
        const key = id.toString();
        if (!tenantStates.has(key)) {
          const storage = createMockStorage();
          t.after(() => storage.close());
          tenantStates.set(key, { id, storage });
        }
        const state = tenantStates.get(key);
        return {
          fetch: (url, init) => serveRuns(state, env, new Request(url, init)),
        };
      },
    },
  };
  return env;
}

function makeNoticeDom() {
  const createEl = (tag) => {
    const attrs = new Map();
    const children = [];
    const listeners = new Map();
    const el = {
      tagName: String(tag).toUpperCase(),
      className: "",
      style: {},
      parentNode: null,
      ownerDocument: null,
      _text: "",
      setAttribute(k, v) {
        attrs.set(String(k), String(v));
      },
      getAttribute(k) {
        return attrs.get(String(k)) ?? null;
      },
      appendChild(child) {
        child.parentNode = el;
        children.push(child);
        return child;
      },
      removeChild(child) {
        const idx = children.indexOf(child);
        if (idx >= 0) {
          children.splice(idx, 1);
          child.parentNode = null;
        }
        return child;
      },
      remove() {
        if (el.parentNode) el.parentNode.removeChild(el);
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        listeners.get(type).add(fn);
      },
      removeEventListener(type, fn) {
        listeners.get(type)?.delete(fn);
      },
      get children() {
        return children;
      },
      get textContent() {
        return this._text + children.map((c) => c.textContent).join("");
      },
      set textContent(v) {
        this._text = String(v);
        children.length = 0;
      },
    };
    return el;
  };
  const doc = {
    createElement(tag) {
      const el = createEl(tag);
      el.ownerDocument = doc;
      return el;
    },
    createTextNode(text) {
      return { textContent: String(text), parentNode: null };
    },
  };
  const container = doc.createElement("div");
  const storageMap = new Map();
  const storage = {
    getItem: (k) => (storageMap.has(k) ? storageMap.get(k) : null),
    setItem: (k, v) => storageMap.set(String(k), String(v)),
    removeItem: (k) => storageMap.delete(String(k)),
  };
  return { doc, container, storage };
}

function findElements(root, predicate, out = []) {
  if (!root) return out;
  if (predicate(root)) out.push(root);
  if (Array.isArray(root.children)) {
    for (const child of root.children) findElements(child, predicate, out);
  }
  return out;
}

function makeChunkedStream(bytes, chunkSize = 131072) {
  let offset = 0;
  return new ReadableStream({
    pull(controller) {
      if (offset >= bytes.byteLength) {
        controller.close();
        return;
      }
      const end = Math.min(offset + chunkSize, bytes.byteLength);
      controller.enqueue(bytes.subarray(offset, end));
      offset = end;
    },
  });
}

function extractManifestEntries(manifest) {
  if (Array.isArray(manifest)) return manifest;
  if (Array.isArray(manifest?.apps)) return manifest.apps;
  if (manifest?.apps && typeof manifest.apps === "object") {
    return Object.entries(manifest.apps).map(([appId, entry]) => ({
      appId,
      ...(entry && typeof entry === "object" ? entry : {}),
    }));
  }
  if (Array.isArray(manifest?.entries)) return manifest.entries;
  if (manifest?.entries && typeof manifest.entries === "object") {
    return Object.entries(manifest.entries).map(([appId, entry]) => ({
      appId,
      ...(entry && typeof entry === "object" ? entry : {}),
    }));
  }
  return [];
}

async function leagueRequest(leagueResponse, storage, env, { method = "GET", params = {}, body, viewer = null } = {}) {
  const qs = new URLSearchParams(params).toString();
  const url = `${ORIGIN}/try/league/api${qs ? `?${qs}` : ""}`;
  const init = { method, headers: {} };
  if (method === "POST") {
    const raw = JSON.stringify(body ?? {});
    init.headers = {
      origin: ORIGIN,
      "content-type": "application/json",
      "content-length": String(Buffer.byteLength(raw)),
    };
    init.body = raw;
  }
  const res = await leagueResponse(new Request(url, init), storage, viewer, () => true, env);
  return { status: res.status, body: await res.json() };
}

function extractBalancedBlock(source, openIdx, openChar = "{", closeChar = "}") {
  if (openIdx < 0 || source[openIdx] !== openChar) return null;
  let depth = 0;
  let quote = null;
  let escaped = false;
  for (let i = openIdx; i < source.length; i += 1) {
    const ch = source[i];
    if (quote) {
      if (escaped) {
        escaped = false;
      } else if (ch === "\\") {
        escaped = true;
      } else if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === "'" || ch === '"' || ch === "`") {
      quote = ch;
      continue;
    }
    if (ch === openChar) {
      depth += 1;
    } else if (ch === closeChar) {
      depth -= 1;
      if (depth === 0) return source.slice(openIdx, i + 1);
    }
  }
  return null;
}

function extractFunctionBody(source, fnName) {
  const re = new RegExp(
    `\\b(?:(?:async\\s+)?function\\s+${fnName}\\s*\\(|(?:const|let|var)\\s+${fnName}\\s*=\\s*(?:async\\s*)?(?:function(?:\\s+${fnName})?\\s*\\(|\\(|[A-Za-z_$][A-Za-z0-9_$]*\\s*=>))`,
  );
  const match = re.exec(source);
  if (!match) return null;
  let searchFrom = match.index + match[0].length;
  if (match[0].endsWith("(")) {
    const parenIdx = searchFrom - 1;
    const params = extractBalancedBlock(source, parenIdx, "(", ")");
    if (!params) return null;
    searchFrom = parenIdx + params.length;
  }
  const braceIdx = source.indexOf("{", searchFrom);
  if (braceIdx < 0) return null;
  return extractBalancedBlock(source, braceIdx, "{", "}");
}

// ===========================================================================
// Combination 1: >1 MiB Cartridge Publish -> Provenance Graph -> SuperWorld
// Sync -> super_cabinet_history -> Clickable Commit-Pinned licenseUrl
// [Findings #6, #13, #16; Pass-1 B2, D1, D2, D6]
// ===========================================================================

test("Combination 1: >1 MiB cartridge publish -> O(1) provenance graph -> SuperWorld sync & history mirror -> clickable commit-pinned licenseUrl", async (t) => {
  const { storeActor, storeCatalog, storeResponse } = await requireModule("src/store.mjs", [
    "storeActor",
    "storeCatalog",
    "storeResponse",
  ]);
  const { SuperWorld } = await requireModule("super/world.mjs", ["SuperWorld"]);
  const { catalog: buildSuperCatalog } = await requireModule("super/play.mjs", ["catalog"]);
  const { showWebNoticeToast, showSuperFirstLoadNotice } = await requireModule("platforms/first-load-notice.mjs", [
    "showWebNoticeToast",
    "showSuperFirstLoadNotice",
  ]);

  const catalogStorage = createMockStorage();
  const superStorage = createMockStorage();
  const packagesBucket = createMockR2Bucket();
  const graphDb = createMockD1Database();
  const graphBlobs = createMockR2Bucket();
  t.after(() => {
    catalogStorage.close();
    superStorage.close();
    graphDb.close();
  });

  const actor = await storeActor("issuer/r8-c1", ARTIST_EMAIL, OWNER_EMAIL, ARTIST_EMAIL);
  const world = new SuperWorld({ storage: superStorage, getWebSockets: () => [] });

  // Build > 1 MiB (1,100,000 bytes) synthetic third-party GBA cartridge ROM
  const romPrefix = buildMinimalGbaMode5Rom({ colorBgr555: 0x03e0 });
  const largeCartBytes = new Uint8Array(1_100_000);
  largeCartBytes.set(romPrefix, 0);
  for (let i = romPrefix.byteLength; i < largeCartBytes.byteLength; i += 4096) {
    largeCartBytes[i] = (i >>> 12) & 0xff;
  }
  const cartSha = sha256Hex(largeCartBytes);
  const commitSha = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
  const upstreamUrl = `https://github.com/r8-indie-studio/gba-mega-cart/tree/${commitSha}`;
  const licenseUrl = `https://github.com/r8-indie-studio/gba-mega-cart/blob/${commitSha}/LICENSE-MIT`;
  const mitText = "MIT License\n\nCopyright (c) 2026 R8 Indie Studio\nPermission is hereby granted, free of charge.\n";
  // > 4096-byte NOTICE file genuinely exercises R2 GRAPH_BLOBS spillover beyond graph.mjs INLINE = 4096 (while staying << 1.1 MiB).
  const noticeText =
    "THIRD-PARTY NOTICES — Mega GBA Cartridge (R8 Indie Studio)\n\n" +
    "This notice file exceeds the 4096-byte D1 inline blob threshold to exercise R2 GRAPH_BLOBS spillover.\n" +
    "Attribution line: MIT License — Copyright (c) 2026 R8 Indie Studio.\n".repeat(80);

  const listing = {
    kind: "cartridge",
    namespace: actor.id,
    name: "Mega GBA Cartridge",
    title: "Mega GBA Cartridge",
    description: "Over 1 MiB third-party GBA cartridge with MIT provenance.",
    platforms: ["Web"],
    version: "1.0.0",
    topology: "local",
    primaryGenre: "arcade",
    systemId: "gba",
    spdx: "MIT",
    licenseState: "declared",
    upstreamUrl,
    upstreamRevision: commitSha,
    licenseUrl,
    cartridgeSha256: cartSha,
  };

  const extraProvenance = {
    spdx: "MIT",
    licenseFiles: [
      { path: "LICENSE-MIT", text: mitText },
      { path: "NOTICE", text: noticeText },
    ],
    repo: { fullName: "r8-indie-studio/gba-mega-cart" },
    commit: { sha: commitSha },
  };

  // Step 1: POST op: "prepare" with > 1 MiB size + extraProvenance
  const prepRes = await storeResponse(
    new Request(`${ORIGIN}/try/store/api`, {
      method: "POST",
      headers: { origin: ORIGIN, "content-type": "application/json" },
      body: JSON.stringify({
        op: "prepare",
        listing,
        filename: "mega-gba.gba",
        size: largeCartBytes.byteLength,
        sha256: cartSha,
        ...extraProvenance,
      }),
    }),
    catalogStorage,
    actor,
    EMPTY_ASSETS,
    packagesBucket,
    { graph: graphDb, graphBlobs },
  );
  assert.equal(prepRes.status, 200, "op: prepare for >1 MiB cartridge must succeed");
  const prepBody = await prepRes.json();
  assert.match(prepBody.upload, /^[0-9a-f-]{36}$/, "prepare must return upload UUID");

  // Step 2: Stream-upload via PUT /try/store/api?upload=<uuid>
  const putReq = new Request(`${ORIGIN}/try/store/api?upload=${encodeURIComponent(prepBody.upload)}`, {
    method: "PUT",
    headers: {
      origin: ORIGIN,
      "content-type": "application/octet-stream",
      "content-length": String(largeCartBytes.byteLength),
    },
    body: makeChunkedStream(largeCartBytes),
    duplex: "half",
  });
  const putRes = await storeResponse(putReq, catalogStorage, actor, EMPTY_ASSETS, packagesBucket, {
    graph: graphDb,
    graphBlobs,
  });
  assert.equal(putRes.status, 200, "PUT /try/store/api?upload=<uuid> must commit >1 MiB cartridge");
  const putBody = await putRes.json();
  assert.ok(putBody.id, "PUT commit must return listing id");
  assert.equal(packagesBucket.putCount, 1, "PACKAGES R2 bucket must store streamed >1 MiB object");

  await t.test("(a) O(1) id.r2-package-artifact/v1 provenance graph persisted in GRAPH D1 + GRAPH_BLOBS R2", async () => {
    assert.ok(
      putBody.provenance && putBody.provenance.graphPersisted === true,
      `>1 MiB PUT response must persist extraProvenance graph (got: ${JSON.stringify(putBody.provenance)})`,
    );
    const graphIds = putBody.provenance.graphIds;
    assert.ok(graphIds && typeof graphIds === "object", "provenance.graphIds must be returned");
    assert.ok(graphIds.artifactId, "provenance must record artifactId");
    const c1SpdxKeys = Array.isArray(graphIds.spdxIds)
      ? graphIds.spdxIds
      : Object.keys(graphIds.spdxIds ?? {});
    const c1SpdxValues = Array.isArray(graphIds.spdxIds)
      ? graphIds.spdxIds
      : Object.values(graphIds.spdxIds ?? {});
    assert.ok(
      c1SpdxValues.length >= 1 &&
        typeof c1SpdxValues[0] === "string" &&
        c1SpdxValues[0].length > 0 &&
        (Array.isArray(graphIds.spdxIds) || c1SpdxKeys.includes("MIT")),
      `provenance must record MIT SPDX node (got: ${JSON.stringify(graphIds.spdxIds)})`,
    );
    assert.ok(
      Array.isArray(graphIds.licenseFileIds) && graphIds.licenseFileIds.length >= 1,
      "provenance must record content-addressed LICENSE-MIT node",
    );
    const c1LicEntry = graphIds.licenseFileIds[0];
    const c1LicId = typeof c1LicEntry === "string" ? c1LicEntry : c1LicEntry?.id;
    assert.ok(typeof c1LicId === "string" && c1LicId.length > 0, "licenseFileIds[0] must include node id");
    if (c1LicEntry && typeof c1LicEntry === "object") {
      assert.ok(typeof c1LicEntry.hash === "string" && c1LicEntry.hash.length > 0, "licenseFileIds[0] must include content hash");
      assert.ok(
        Array.isArray(c1LicEntry.spdxIds) && c1LicEntry.spdxIds.includes("MIT"),
        "licenseFileIds[0].spdxIds must include MIT",
      );
    }
    assert.ok(graphIds.repoId && graphIds.githubRepoId && graphIds.commitId, "provenance must record repo/commit nodes");

    // Verify real persistence in GRAPH D1 (objects + inline blobs) & GRAPH_BLOBS R2 (>4096-byte spillover)
    const objRows = (await graphDb.prepare("SELECT id, body FROM objects").all()).results;
    assert.ok(objRows.length > 0, "GRAPH D1 objects table must contain persisted provenance nodes");
    const blobRows = (await graphDb.prepare("SELECT hash, size FROM blobs").all()).results;
    assert.ok(blobRows.length > 0, "GRAPH D1 blobs table must contain persisted provenance blob metadata/inline blobs");
    const artifactRow = objRows.find((r) => r.id === graphIds.artifactId);
    assert.ok(artifactRow, "GRAPH D1 must contain the persisted artifact object");
    const allBlobTexts = [];
    for (const key of graphBlobs.store.keys()) {
      const obj = await graphBlobs.get(key);
      if (obj) allBlobTexts.push(await obj.text());
    }
    const combinedGraph = objRows.map((r) => r.body).join("\n") + "\n" + allBlobTexts.join("\n");
    assert.ok(
      combinedGraph.includes("id.r2-package-artifact/v1"),
      "Persisted >1 MiB provenance graph must use O(1) id.r2-package-artifact/v1 artifact descriptor",
    );
    assert.ok(graphBlobs.store.size > 0, "GRAPH_BLOBS R2 must hold >4096-byte spilled provenance blobs");
    // Ensure O(1) streaming: no blob in GRAPH_BLOBS should buffer the entire 1.1 MiB binary
    for (const entry of graphBlobs.store.values()) {
      assert.ok(
        entry.size < largeCartBytes.byteLength,
        `GRAPH_BLOBS must not buffer full 1.1 MiB package (blob ${entry.key} was ${entry.size} bytes)`,
      );
    }

    // Verify client publish.mjs forwards ...extraProvenance on >1 MiB prepare path
    const publishSrc = stripJsComments(readRepoText("pkgs/id-explorer/store/publish.mjs"));
    assert.match(
      publishSrc,
      /op:\s*["']prepare["'][\s\S]{0,200}\.\.\.extraProvenance/,
      "store/publish.mjs must forward ...extraProvenance on >1 MiB op: prepare uploads",
    );
  });

  await t.test("(b)+(c) Catalog auto-placement & history -> SuperWorld /internal/cabinets/sync mirrors into super_cabinet_placements AND super_cabinet_history", async () => {
    assert.ok(putBody.placement, "Catalog publish must auto-place a Warehouse cabinet for >1 MiB cartridge");
    assert.equal(putBody.placement.kind, "cartridge");
    assert.equal(putBody.placement.vmFamily, "gba");
    assert.equal(putBody.placement.origin, "web");

    // Verify Catalog recorded cabinet_location_history
    const histRes = await storeResponse(
      new Request(`${ORIGIN}/try/store/api?cabinet_history=${encodeURIComponent(putBody.id)}`),
      catalogStorage,
      actor,
      EMPTY_ASSETS,
      packagesBucket,
    );
    assert.equal(histRes.status, 200);
    const histBody = await histRes.json();
    assert.ok(Array.isArray(histBody.history) && histBody.history.length >= 1, "Catalog must record cabinet_location_history");
    assert.equal(histBody.history[0].reason, "auto");
    assert.deepEqual(histBody.history[0].nextSlot, putBody.placement.slot);

    // Sync { placements, history } to SuperWorld /internal/cabinets/sync
    const catalog = storeCatalog(catalogStorage);
    const placements = catalog.listPlacements().placements;
    const syncHistory = histBody.history.map((h) => ({ ...h, cabinetId: putBody.id, id: putBody.id }));

    const syncRes = await world.fetch(
      new Request("https://super.internal/internal/cabinets/sync", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ placements, history: syncHistory }),
      }),
    );
    assert.equal(syncRes.status, 200);
    const syncBody = await syncRes.json();
    assert.equal(syncBody.ok, true);

    // Verify super_cabinet_placements contains the new cartridge cabinet
    const superPlRows = superStorage.sql
      .exec("SELECT * FROM super_cabinet_placements WHERE id = ?", putBody.id)
      .toArray();
    assert.equal(superPlRows.length, 1, "SuperWorld super_cabinet_placements must contain synced >1 MiB cartridge");
    assert.equal(superPlRows[0].slot_x, putBody.placement.slot.x);
    assert.equal(superPlRows[0].slot_y, putBody.placement.slot.y);
    assert.equal(superPlRows[0].slot_index, putBody.placement.slot.slotIndex);

    // Verify super_cabinet_history mirrored the Catalog history row (Finding #16)
    const superHistRows = superStorage.sql
      .exec("SELECT * FROM super_cabinet_history WHERE cabinet_id = ? ORDER BY cabinet_seq ASC", putBody.id)
      .toArray();
    assert.ok(
      superHistRows.length >= 1,
      `SuperWorld /internal/cabinets/sync must mirror history rows into super_cabinet_history (got ${superHistRows.length})`,
    );
    assert.equal(superHistRows[0].reason, "auto");
    assert.deepEqual(JSON.parse(superHistRows[0].next_slot_json), putBody.placement.slot);

    // Idempotency: re-syncing the exact same history MUST NOT create duplicate rows
    const dupSyncRes = await world.fetch(
      new Request("https://super.internal/internal/cabinets/sync", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ placements, history: syncHistory }),
      }),
    );
    assert.equal(dupSyncRes.status, 200);
    const superHistAfterDup = superStorage.sql
      .exec("SELECT * FROM super_cabinet_history WHERE cabinet_id = ?", putBody.id)
      .toArray();
    assert.equal(
      superHistAfterDup.length,
      superHistRows.length,
      "Re-syncing identical history to /internal/cabinets/sync must be idempotent",
    );

    // Verify public.ts triggers SuperWorld sync on PUT uploads AND forwards history
    const publicSrc = stripJsComments(readRepoText("pkgs/id-explorer/src/public.ts"));
    assert.match(
      publicSrc,
      /request\.method\s*===\s*["']PUT["']/,
      "src/public.ts must trigger SuperWorld cabinet sync on PUT /try/store/api uploads",
    );
    assert.match(
      publicSrc,
      /\/internal\/cabinets\/sync[\s\S]{0,400}\bhistory\b/,
      "src/public.ts must forward cabinet history rows in /internal/cabinets/sync payload",
    );
  });

  await t.test("(d) Hydrated launch metadata + clickable commit-pinned licenseUrl rendered in Web Notice Toast & Super Cabinet Notice", async () => {
    // Query catalog listing back
    const listRes = await storeResponse(
      new Request(`${ORIGIN}/try/store/api`),
      catalogStorage,
      actor,
      EMPTY_ASSETS,
      packagesBucket,
    );
    assert.equal(listRes.status, 200);
    const listBody = await listRes.json();
    const published = listBody.listings.find((x) => x.id === putBody.id);
    assert.ok(published, "Published >1 MiB cartridge must appear in catalog listings");
    assert.ok(
      typeof published.launch === "string" && published.launch.startsWith("/try/system/gba/"),
      `Published cartridge must carry hydrated launch URL (got: ${published.launch})`,
    );
    assert.ok(
      typeof putBody.launch === "string" && putBody.launch.startsWith("/try/system/gba/"),
      `PUT response itself must carry hydrated launch metadata (got: ${putBody.launch})`,
    );
    assert.equal(
      published.licenseUrl,
      licenseUrl,
      `Published listing must preserve commit-pinned licenseUrl (got: ${published.licenseUrl})`,
    );
    assert.equal(
      isCommitPinnedGitHubBlobUrl(published.licenseUrl, commitSha),
      true,
      "Listing licenseUrl must be a commit-SHA-pinned GitHub blob URL",
    );

    // Super catalog propagation (super/play.mjs) preserves licenseUrl
    const superEntries = buildSuperCatalog([published]);
    const superEntry = superEntries.find((g) => g.id === putBody.id);
    assert.ok(superEntry, "Published cartridge must enter Super catalog");
    assert.equal(
      superEntry.licenseUrl,
      licenseUrl,
      `super/play.mjs catalog() must propagate commit-pinned licenseUrl (got: ${superEntry.licenseUrl})`,
    );

    // Mount showWebNoticeToast and verify <a data-notice-link="license" href="...">
    const webDom = makeNoticeDom();
    const toastHandle = showWebNoticeToast({
      container: webDom.container,
      document: webDom.doc,
      storage: webDom.storage,
      title: published.title,
      license: published.spdx || "MIT",
      licenseUrl: published.licenseUrl,
      sourceUrl: published.upstreamUrl,
      autoDismissMs: -1,
    });
    t.after(() => toastHandle.dismiss());
    const toastLinks = findElements(
      toastHandle.element,
      (el) => el.tagName === "A" && el.getAttribute("data-notice-link") === "license",
    );
    assert.equal(toastLinks.length, 1, "showWebNoticeToast must render a clickable <a data-notice-link='license'>");
    assert.equal(
      toastLinks[0].getAttribute("href"),
      licenseUrl,
      "Web notice license link href must match exact commit-pinned licenseUrl",
    );

    // Mount showSuperFirstLoadNotice and verify <a data-notice-link="license" href="...">
    const superDom = makeNoticeDom();
    const superHandle = showSuperFirstLoadNotice({
      container: superDom.container,
      document: superDom.doc,
      storage: superDom.storage,
      title: superEntry.title,
      license: superEntry.license || published.spdx || "MIT",
      licenseUrl: superEntry.licenseUrl,
      sourceUrl: published.upstreamUrl,
      autoDismissMs: -1,
    });
    t.after(() => superHandle.dismiss());
    const superLinks = findElements(
      superHandle.element,
      (el) => el.tagName === "A" && el.getAttribute("data-notice-link") === "license",
    );
    assert.equal(superLinks.length, 1, "showSuperFirstLoadNotice must render <a data-notice-link='license'>");
    assert.equal(superLinks[0].getAttribute("href"), licenseUrl);

    // Verify super/main.mjs mountCabinetNotice passes licenseUrl into showSuperFirstLoadNotice
    const superMainSrc = stripJsComments(readRepoText("pkgs/id-explorer/super/main.mjs"));
    const mountNoticeBody = extractFunctionBody(superMainSrc, "mountCabinetNotice");
    assert.ok(mountNoticeBody, "super/main.mjs must define mountCabinetNotice");
    assert.match(
      mountNoticeBody,
      /\bshowSuperFirstLoadNotice\b/,
      "super/main.mjs mountCabinetNotice must invoke showSuperFirstLoadNotice",
    );
    assert.match(
      mountNoticeBody,
      /\blicenseUrl\b/,
      "super/main.mjs mountCabinetNotice must pass licenseUrl into showSuperFirstLoadNotice",
    );
  });
});

// ===========================================================================
// Combination 2: Upgraded Retro ROM -> RAM-Watch -> >4 MiB Binary Run ROM
// Upload -> Multi-Metric Elo & Splits Leaderboard + 3-Surface UI Support
// [Findings #7, #8, #10; Pass-1 C3, E1, E5]
// ===========================================================================

test("Combination 2: upgraded retro ROM -> RAM-watch -> >4 MiB binary run ROM upload -> multi-metric Elo & splits leaderboard + UI surfaces", async (t) => {
  const { findWatchDescriptor, listWatchDescriptors } = await requireModule("platforms/vm-watch.mjs", [
    "findWatchDescriptor",
    "listWatchDescriptors",
  ]);
  const { routeRuns, runsPublicSchemaSql, serveRuns } = await requireModule("src/runs.mjs", [
    "routeRuns",
    "runsPublicSchemaSql",
    "serveRuns",
  ]);
  const { leagueResponse } = await requireModule("src/league.mjs", ["leagueResponse"]);

  await t.test("(a) Upgraded retro ROMs (NES Mapper 4 MMC3 & DOS MZ .EXE) load, step, and support RAM-watch inspection", async () => {
    // 1. NES Mapper 4 (MMC3)
    const nes = await createSystemAdapter("nes");
    t.after(() => nes.eject());
    const mmc3Rom = buildMinimalNesRom(4);
    const nesLoad = nes.load(mmc3Rom);
    assert.equal(
      nesLoad.ok,
      true,
      `Upgraded NES core must accept Mapper 4 (MMC3) ROM (got: ${JSON.stringify(nesLoad)})`,
    );
    for (let i = 0; i < 4; i += 1) {
      const stepRes = nes.runFrame ? nes.runFrame() : nes.step({ kind: "frame" });
      assert.equal(stepRes.ok, true, `NES MMC3 frame ${i} must execute cleanly`);
    }
    const nesMem = nes.readMemory(0, 64);
    assert.ok(nesMem instanceof Uint8Array && nesMem.byteLength === 64, "NES RAM-watch readMemory must return 64 bytes");
    const nesFrame = nes.getFrame();
    assert.ok(nesFrame && nesFrame.rgba instanceof Uint8Array && nesFrame.rgba.byteLength > 0);

    // 2. DOS MZ .EXE
    const dos = await createSystemAdapter("dos");
    t.after(() => dos.eject());
    const mzExe = buildValidMzExe({ message: "R8OK" });
    const dosLoad = dos.load(mzExe);
    assert.equal(
      dosLoad.ok,
      true,
      `Upgraded DOS core must accept valid MZ .EXE binary (got: ${JSON.stringify(dosLoad)})`,
    );
    for (let i = 0; i < 4; i += 1) {
      const stepRes = dos.runFrame ? dos.runFrame() : dos.step({ kind: "frame" });
      assert.equal(stepRes.ok, true, `DOS MZ .EXE frame ${i} must execute cleanly`);
    }
    const dosMem = dos.readMemory(0, 64);
    assert.ok(dosMem instanceof Uint8Array && dosMem.byteLength === 64, "DOS RAM-watch readMemory must return 64 bytes");

    // 3. Verify RAM-watch registry lookup & expanded R8 descriptor coverage (> 60 baseline)
    const allDescs = listWatchDescriptors();
    assert.ok(
      allDescs.length > 100,
      `R8 RAM-watch registry must expand well beyond 60 baseline descriptors (got ${allDescs.length})`,
    );
    const sampleDesc = findWatchDescriptor({
      systemId: "nes",
      cartridgeSha256: sha256Hex(mmc3Rom),
    });
    assert.ok(
      sampleDesc === null || typeof sampleDesc.descriptorId === "string",
      "findWatchDescriptor must return either null or a valid descriptor",
    );
  });

  await t.test("(b) >4 MiB (5 MiB) binary ROM upload via PUT /try/runs/:runId/rom pins SHA-256 into GRAPH_BLOBS", async () => {
    const d1 = createMockD1Database();
    const packages = createMockR2Bucket();
    const blobs = createMockR2Bucket();
    t.after(() => d1.close());
    for (const stmt of runsPublicSchemaSql) {
      await d1.exec(stmt);
    }
    const { services } = makeEd25519RunServices(ORIGIN);
    const env = makeRunsEnv(t, { d1, packages, blobs, runServices: services, serveRuns });
    const viewer = { id: makeActorId(201), guest: false };

    const { canonicalRunJson } = await requireModule("../id/examples/roc-web-wasm/web/live-session.mjs", [
      "canonicalRunJson",
    ]);

    // Build 5 MiB GBA ROM (> 4 MiB legacy romBase64 cap)
    const bigRom = new Uint8Array(5 * 1024 * 1024);
    bigRom.set(buildMinimalGbaMode5Rom({ colorBgr555: 0x001f }), 0);
    bigRom[bigRom.byteLength - 1] = 0x5a;
    const bigRomSha = sha256Hex(bigRom);
    const runId = "vm-r8-big-rom-5mib-0001";
    const appId = `gba-sha256-${bigRomSha}`;
    const runSettings = {
      vmReplaySchema: "id.vm-replay/v1",
      vmReplayCodecVersion: 1,
      systemId: "gba",
      profileId: "gba-homebrew",
      cartridgeId: `gba/${bigRomSha.slice(0, 12)}`,
      cartridgeSha256: bigRomSha,
      coreWasmSha256: null,
      enableTelemetry: false,
      totalFrames: 1,
      finalStateSha256: bigRomSha,
      finalFbSha256: bigRomSha,
      descriptorSha256: null,
      recordingSha256: bigRomSha,
      boardId: "main",
      sourceAppId: `gba/sha256-${bigRomSha}`,
    };

    const startRes = await routeRuns(
      new Request(`${ORIGIN}/try/runs/start`, {
        method: "POST",
        headers: { origin: ORIGIN, "content-type": "application/json" },
        body: JSON.stringify({
          header: {
            format: "id.run/v1",
            runId,
            appId,
            appVersion: "1",
            buildSha256: bigRomSha,
            modeRoot: "system",
            seed: "0",
            startedAt: 0,
            participants: [viewer.id],
            offline: false,
            consent: { privateArchive: true, publicGraph: true },
            settings: runSettings,
            settingsHash: sha256Hex(canonicalRunJson(runSettings)),
          },
        }),
      }),
      env,
      viewer,
    );
    assert.equal(startRes.status, 200, `POST /try/runs/start must succeed (got ${startRes.status})`);

    // Negative check: mismatched bytes MUST fail closed on SHA-256 pinning
    const wrongBytes = new Uint8Array(1024);
    wrongBytes.fill(0xee);
    const badPutRes = await routeRuns(
      new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
        method: "PUT",
        headers: {
          origin: ORIGIN,
          "content-type": "application/octet-stream",
          "content-length": String(wrongBytes.byteLength),
        },
        body: wrongBytes,
      }),
      env,
      viewer,
    );
    assert.ok(
      badPutRes.status === 400 || badPutRes.status === 422,
      `Mismatched ROM SHA-256 on PUT /try/runs/:runId/rom must fail closed with 400/422 (got ${badPutRes.status})`,
    );

    // Positive check: exact 5 MiB binary ROM upload succeeds and pins SHA-256 into GRAPH_BLOBS
    const putRes = await routeRuns(
      new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
        method: "PUT",
        headers: {
          origin: ORIGIN,
          "content-type": "application/octet-stream",
          "content-length": String(bigRom.byteLength),
        },
        body: bigRom,
      }),
      env,
      viewer,
    );
    assert.equal(putRes.status, 200, `PUT /try/runs/:runId/rom for 5 MiB ROM must return 200 (got ${putRes.status})`);
    const putBody = await putRes.json();
    assert.equal(putBody.ok, true);
    assert.equal(putBody.sha256 ?? putBody.cartridgeSha256, bigRomSha);

    const expectedKey = `runs/v1/${viewer.id}/${runId}/rom/${bigRomSha}`;
    const storedObj = (await blobs.get(expectedKey)) ??
      (await (async () => {
        for (const k of blobs.store.keys()) {
          if (k.includes(bigRomSha)) return blobs.get(k);
        }
        return null;
      })());
    assert.ok(storedObj, "GRAPH_BLOBS must contain the SHA-256-pinned 5 MiB ROM");
    assert.equal(storedObj.size, bigRom.byteLength, "Stored ROM size in GRAPH_BLOBS must match 5 MiB exactly");
  });

  await t.test("(c) Multi-metric Elo (record_match) + Racing laps/bestLapMs/splitsMs (submit_self_reported) on leagueResponse AND 3-surface UI support", async () => {
    const leagueStorage = createMockStorage();
    const d1 = createMockD1Database();
    t.after(() => {
      leagueStorage.close();
      d1.close();
    });
    for (const stmt of runsPublicSchemaSql) {
      await d1.exec(stmt);
    }
    const { services } = makeEd25519RunServices(ORIGIN);
    const env = { ...services, RUN_SERVICES: services, GRAPH: d1 };
    const viewer = { id: makeActorId(202), guest: false };
    const scope = "lantern-karts";

    // Create player profile
    const profRes = await leagueRequest(leagueResponse, leagueStorage, env, {
      method: "POST",
      params: { scope },
      body: { op: "profile", name: "R8 Racer" },
      viewer,
    });
    assert.equal(profRes.status, 200, JSON.stringify(profRes.body));

    // 1. Competitive match: op: "record_match" (win, KDA 9/2/5, opponentElo 1400)
    const matchRes = await leagueRequest(leagueResponse, leagueStorage, env, {
      method: "POST",
      params: { scope, boardId: "match:elo" },
      body: {
        op: "record_match",
        boardId: "match:elo",
        outcome: "win",
        kills: 9,
        deaths: 2,
        assists: 5,
        opponentElo: 1400,
      },
      viewer,
    });
    assert.equal(matchRes.status, 200, JSON.stringify(matchRes.body));
    assert.ok(matchRes.body.matchStats.elo > 1200, "Win against 1400 Elo opponent must increase Elo above 1200");
    assert.equal(matchRes.body.matchStats.wins, 1);
    assert.equal(matchRes.body.matchStats.losses, 0);
    assert.equal(matchRes.body.matchStats.draws, 0);
    assert.equal(matchRes.body.matchStats.kda, 7);

    // Standings for match:elo
    const eloBoard = await leagueRequest(leagueResponse, leagueStorage, env, {
      method: "GET",
      params: { scope, boardId: "match:elo", includeSelfReported: "1" },
    });
    assert.equal(eloBoard.status, 200);
    const eloRow = eloBoard.body.selfReportedRows.find((r) => r.playerId === viewer.id);
    assert.ok(eloRow, "Player must appear in match:elo standings");
    assert.ok(eloRow.matchStats.elo > 1200);
    assert.equal(eloRow.matchStats.wins, 1);
    assert.equal(eloRow.matchStats.losses, 0);
    assert.equal(eloRow.matchStats.draws, 0);
    assert.equal(eloRow.matchStats.kills, 9);
    assert.equal(eloRow.matchStats.deaths, 2);
    assert.equal(eloRow.matchStats.assists, 5);
    assert.equal(eloRow.matchStats.kda, 7);

    // 2. Racing run: op: "submit_self_reported" with laps, bestLapMs, splitsMs
    const splits = [21400, 19820, 21230];
    const raceRes = await leagueRequest(leagueResponse, leagueStorage, env, {
      method: "POST",
      params: { scope, boardId: "main" },
      body: {
        op: "submit_self_reported",
        boardId: "main",
        score: 62450,
        metrics: {
          timeMs: 62450,
          laps: 3,
          bestLapMs: 19820,
          splitsMs: splits,
        },
      },
      viewer,
    });
    assert.equal(raceRes.status, 200, JSON.stringify(raceRes.body));

    const raceBoard = await leagueRequest(leagueResponse, leagueStorage, env, {
      method: "GET",
      params: { scope, boardId: "main", includeSelfReported: "1" },
    });
    assert.equal(raceBoard.status, 200);
    const raceRow = raceBoard.body.selfReportedRows.find((r) => r.playerId === viewer.id);
    assert.ok(raceRow, "Player must appear in racing main standings");
    assert.equal(raceRow.metrics.laps, 3);
    assert.equal(raceRow.metrics.bestLapMs, 19820);
    assert.deepEqual(raceRow.metrics.splitsMs, splits);

    // 3. Verify all 3 UI surfaces support displaying & submitting Elo, W-L-D, KDA, laps, bestLapMs, splitsMs
    const systemSrc = stripJsComments(readRepoText("pkgs/id-explorer/system/system.mjs"));
    const systemHtml = readRepoText("pkgs/id-explorer/system/index.html");
    assert.match(systemSrc, /["']record_match["']/, "system/system.mjs must call op: 'record_match' for competitive Elo updates");
    assert.match(systemSrc, /bestLapMs/, "system/system.mjs must support bestLapMs");
    assert.match(systemSrc, /splitsMs/, "system/system.mjs must support splitsMs");
    assert.match(systemSrc, /opponentElo/, "system/system.mjs must support opponentElo");
    assert.match(systemHtml, /pb-outcome|outcome/i, "system/index.html must provide match outcome input");
    assert.match(systemHtml, /pb-splits-ms|splits/i, "system/index.html must provide splitsMs input");

    const cabinetSrc = stripJsComments(readRepoText("pkgs/id-explorer/super/cabinet.mjs"));
    assert.match(cabinetSrc, /bestLapMs/, "super/cabinet.mjs must display bestLapMs");
    assert.match(cabinetSrc, /splitsMs/, "super/cabinet.mjs must display splitsMs");
    assert.match(
      cabinetSrc,
      /\b(?:stats|matchStats|combined|row|metrics)\??\.elo\b|["'`][^"'`]*\bElo\b/,
      "super/cabinet.mjs must render secondary Elo metric",
    );
    assert.match(cabinetSrc, /["']record_match["']/, "super/cabinet.mjs must include leaderboard submit UI supporting record_match");
    assert.match(cabinetSrc, /["']submit_self_reported["']/, "super/cabinet.mjs must include leaderboard submit UI supporting submit_self_reported");

    const storeSrc = stripJsComments(readRepoText("pkgs/id-explorer/store/store.mjs"));
    const fmtIdx = storeSrc.indexOf("function formatLeaderboardDetails");
    assert.ok(fmtIdx >= 0, "store/store.mjs must define formatLeaderboardDetails");
    const fmtSlice = storeSrc.slice(fmtIdx, fmtIdx + 2500);
    assert.match(fmtSlice, /splitsMs/, "store/store.mjs formatLeaderboardDetails must render splitsMs");
    assert.match(storeSrc, /splitsMsInput|splitsMs/i, "store/store.mjs submit form must support splitsMs");
    assert.match(storeSrc, /opponentElo/, "store/store.mjs submit form must support opponentElo");
    assert.match(storeSrc, /bestLapMsInput|bestLapMs/, "store/store.mjs submit form must support bestLapMs");
  });
});

// ===========================================================================
// Combination 3: wasm4 workerd Interpreter Replay -> Ed25519 Receipt ->
// Verified League Standings
// [Findings #5, #8; Pass-1 E2]
// ===========================================================================

test("Combination 3: wasm4 workerd interpreter replay -> bit-identical finalStateHash & Ed25519 receipt -> verified league standings", async (t) => {
  // Require pure-ESM WebAssembly 1.0 MVP interpreter contract
  await requireModule("platforms/wasm-interpreter.mjs", ["instantiateWasmInterpreted"]);

  const { createWasm4Adapter } = await requireModule("platforms/adapters/wasm4.mjs", ["createWasm4Adapter"]);
  const { createRecordedAdapter, encodeVmReplayToRunFrames } = await requireModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const { resolveWatchDescriptor } = await requireModule("platforms/vm-watch.mjs", ["resolveWatchDescriptor"]);
  const { verifyVmRun } = await requireModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const { routeRuns, runsPublicSchemaSql, serveRuns } = await requireModule("src/runs.mjs", [
    "routeRuns",
    "runsPublicSchemaSql",
    "serveRuns",
  ]);
  const { leagueResponse } = await requireModule("src/league.mjs", ["leagueResponse"]);
  const { verifyPeerReceipt } = await requireModule("player/club/score-proof.mjs", ["verifyPeerReceipt"]);
  const { canonicalRunJson } = await requireModule("../id/examples/roc-web-wasm/web/live-session.mjs", [
    "canonicalRunJson",
  ]);

  const cartBytes = buildMinimalWasm4Cart({ scoreValue: 99, writeDisk: true });
  const cartSha = sha256Hex(cartBytes);
  const scope = `wasm4/sha256-${cartSha.slice(0, 32)}`;

  const watchDescriptor = resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "r8-e2e/wasm4-score-99",
    systemId: "wasm4",
    cartridgeSha256: cartSha,
    fields: {
      score: { domain: "ram", addr: 0x2000, type: "u32le" },
    },
    boards: [
      {
        boardId: "main",
        label: "Score",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "score" },
      },
    ],
  });

  // Record a short deterministic 5-frame WASM-4 input transcript
  const rawAdapter = createWasm4Adapter();
  const recorded = createRecordedAdapter(rawAdapter, {
    systemId: "wasm4",
    profileId: rawAdapter.describe().profileId,
    cartridgeSha256: cartSha,
    watchDescriptor,
    keyframeInterval: 2,
  });
  t.after(() => rawAdapter.eject());
  assert.equal(recorded.load(cartBytes).ok, true);
  for (let frame = 0; frame < 5; frame += 1) {
    assert.equal(recorded.runFrame().ok, true);
  }
  const recording = recorded.getReplayRecording();
  const encoded = encodeVmReplayToRunFrames(recording, { appId: scope });

  const d1 = createMockD1Database();
  const packages = createMockR2Bucket();
  const blobs = createMockR2Bucket();
  const leagueStorage = createMockStorage();
  t.after(() => {
    d1.close();
    leagueStorage.close();
  });
  for (const stmt of runsPublicSchemaSql) {
    await d1.exec(stmt);
  }
  const { services } = makeEd25519RunServices(ORIGIN);
  const env = makeRunsEnv(t, { d1, packages, blobs, runServices: services, serveRuns });
  assert.equal(env.CONTAINER_VERIFIER, undefined, "Test must run with NO CONTAINER_VERIFIER bound");

  // 1. Native Node WebAssembly.Instance reference replay
  const nativeRes = await verifyVmRun({
    env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: cartBytes,
    watchDescriptor,
    allowDynamicWasm: true,
  });
  assert.equal(nativeRes.ok, true, `Native reference replay failed: ${JSON.stringify(nativeRes)}`);
  assert.equal(nativeRes.score, 99);
  assert.ok(nativeRes.finalStateHash, "Native replay must produce finalStateHash");

  // 2. Simulated production workerd replay (allowDynamicWasm: false, NO CONTAINER_VERIFIER)
  const workerdRes = await verifyVmRun({
    env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: cartBytes,
    watchDescriptor,
    allowDynamicWasm: false,
    hostBackend: "workerd",
  });
  assert.equal(
    workerdRes.ok,
    true,
    `Simulated workerd wasm4 replay must succeed via wasm-interpreter.mjs (got status=${workerdRes.status}: ${workerdRes.reason})`,
  );
  assert.equal(workerdRes.verified, true);
  assert.equal(workerdRes.score, 99);
  assert.equal(
    workerdRes.finalStateHash,
    nativeRes.finalStateHash,
    "Interpreter replay finalStateHash must be bit-identical to native WebAssembly.Instance",
  );
  assert.ok(workerdRes.receipt, "workerd interpreter replay must mint a signed id.run.receipt/v1");
  assert.equal(workerdRes.receipt.format, "id.run.receipt/v1");

  const keyInfo = await services.runKey();
  const sigValid = await verifyPeerReceipt(workerdRes.receipt, keyInfo.publicKey, canonicalRunJson);
  assert.equal(sigValid, true, "Minted Ed25519 receipt signature must verify against run public key");

  // 3. Submit through /try/runs -> D1 -> leagueResponse and verify player appears in verified rows[] (NOT selfReportedRows[])
  const viewer = { id: makeActorId(301), guest: false };
  const runId = "vm_r8_wasm4_workerd_0001";
  const runHeader = {
    ...encoded.header,
    runId,
    appId: scope,
    participants: [viewer.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  const verifyContext = {
    allowDynamicWasm: false,
    hostBackend: "workerd",
    romBytes: cartBytes,
    watchDescriptor,
  };

  const startRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/start`, {
      method: "POST",
      headers: { origin: ORIGIN, "content-type": "application/json" },
      body: JSON.stringify({ header: runHeader }),
    }),
    env,
    viewer,
    null,
    verifyContext,
  );
  assert.equal(startRes.status, 200);

  const framesRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/frames`, {
      method: "POST",
      headers: { origin: ORIGIN, "content-type": "application/json" },
      body: JSON.stringify({ frames: encoded.frames }),
    }),
    env,
    viewer,
    null,
    verifyContext,
  );
  assert.equal(framesRes.status, 200);
  const framesBody = await framesRes.json();
  if (!framesBody.verified) {
    const verifyRes = await routeRuns(
      new Request(`${ORIGIN}/try/runs/${runId}/verify`, {
        method: "POST",
        headers: { origin: ORIGIN, "content-type": "application/json" },
        body: JSON.stringify({ boardId: "main" }),
      }),
      env,
      viewer,
      null,
      verifyContext,
    );
    assert.equal(verifyRes.status, 200);
    const verifyBody = await verifyRes.json();
    assert.equal(verifyBody.verified, true, `Run verification in workerd mode failed: ${JSON.stringify(verifyBody)}`);
  }

  // Query default verified league standings (NO includeSelfReported flag)
  const standings = await leagueRequest(leagueResponse, leagueStorage, env, {
    method: "GET",
    params: { scope },
  });
  assert.equal(standings.status, 200);
  const verifiedRows = standings.body.rows ?? [];
  assert.equal(verifiedRows.length, 1, "Verified wasm4 workerd run must appear in verified rows[]");
  assert.equal(verifiedRows[0].playerId, viewer.id);
  assert.equal(verifiedRows[0].score, 99);
  assert.notEqual(verifiedRows[0].verificationTier, "self_reported");
  assert.equal(
    (standings.body.selfReportedRows ?? []).length,
    0,
    "Verified run must NOT be placed in selfReportedRows[]",
  );
});

// ===========================================================================
// Combination 4: compile_source .wat -> Publish with Content-Addressed
// License Graph -> Automatic Warehouse Placement -> Exact Incremental Session
// + Contested Zones
// [Findings #2, #15, #17; Pass-1 D1, D2, D4, D5, D6]
// ===========================================================================

test("Combination 4: compile_source .wat -> content-addressed license graph dedup -> warehouse placement -> exact incremental session parity & contested zones", async (t) => {
  const { storeActor, storeResponse } = await requireModule("src/store.mjs", ["storeActor", "storeResponse"]);
  const { createWasm4Adapter } = await requireModule("platforms/adapters/wasm4.mjs", ["createWasm4Adapter"]);

  const catalogStorage = createMockStorage();
  const packagesBucket = createMockR2Bucket();
  const graphDb = createMockD1Database();
  const graphBlobs = createMockR2Bucket();
  t.after(() => {
    catalogStorage.close();
    graphDb.close();
  });

  const actor = await storeActor("issuer/r8-c4", ARTIST_EMAIL, OWNER_EMAIL, ARTIST_EMAIL);
  const sharedMitLicense = "MIT License\n\nCopyright (c) 2026 Developing Today R8 Tests\n";
  const commitSha = "b2c3d4e5f60718293a4b5c6d7e8f901234567890";
  const dtRepoUrl = "https://git.security.cab/developing-today/r8-wat-demo.git";

  const compileWat = async (pixelByte) => {
    const watSource = buildMinimalWatSource({ system: "wasm4", pixelByte });
    const res = await storeResponse(
      new Request(`${ORIGIN}/try/store/api`, {
        method: "POST",
        headers: { origin: ORIGIN, "content-type": "application/json" },
        body: JSON.stringify({
          op: "compile_source",
          targetKind: "cartridge",
          systemId: "wasm4",
          files: [{ path: "src/main.wat", text: watSource }],
          entry: "src/main.wat",
          spdx: "MIT OR Apache-2.0",
          licenseFiles: [{ path: "LICENSE-MIT", text: sharedMitLicense }],
          repo: { fullName: "developing-today/r8-wat-demo" },
          dtRepo: { url: dtRepoUrl },
          commit: { sha: commitSha },
        }),
      }),
      catalogStorage,
      actor,
      EMPTY_ASSETS,
      packagesBucket,
      { graph: graphDb, graphBlobs },
    );
    return { status: res.status, body: await res.json() };
  };

  let compiledWasmBytes = null;
  let compiledSha = null;
  let publishedCabinetId = null;

  await t.test("(a) compile_source compiles .wat in-runtime to valid \\0asm WASM and deduplicates content-addressed LICENSE-MIT graph nodes", async () => {
    const build1 = await compileWat(0x55);
    assert.equal(build1.status, 200, JSON.stringify(build1.body));
    assert.equal(
      build1.body.ok,
      true,
      `compile_source .wat for wasm4 must compile in-runtime (got status=${build1.body.status})`,
    );
    assert.equal(build1.body.status, "compiled");
    assert.equal(build1.body.graphPersisted, true);

    compiledWasmBytes = new Uint8Array(Buffer.from(build1.body.artifactBase64, "base64"));
    compiledSha = sha256Hex(compiledWasmBytes);
    assert.deepEqual(
      [...compiledWasmBytes.subarray(0, 8)],
      [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00],
      "Compiled .wat output must start with valid WASM 1.0 magic header \\0asm\\x01\\0\\0\\0",
    );
    assert.equal(build1.body.artifactSha256, compiledSha);

    // Load compiled .wasm into real wasm4 adapter and verify framebuffer write at 0x00A0
    const adapter = createWasm4Adapter();
    t.after(() => adapter.eject());
    const loadRes = adapter.load(compiledWasmBytes);
    assert.equal(loadRes.ok, true, `Compiled .wat wasm4 binary must load cleanly: ${JSON.stringify(loadRes)}`);
    assert.equal(adapter.runFrame().ok, true);
    assert.equal(adapter.readMemory(0x00a0, 1)[0], 0x55, "Compiled .wat cart must write pixel byte 0x55 to framebuffer 0x00A0");

    // Second build with identical LICENSE-MIT bytes must deduplicate to exact same licenseFileId
    const build2 = await compileWat(0xaa);
    assert.equal(build2.status, 200);
    assert.equal(build2.body.ok, true);
    assert.notEqual(build2.body.artifactSha256, build1.body.artifactSha256, "Different pixelByte must produce distinct artifact");
    assert.ok(
      Array.isArray(build1.body.graphIds?.licenseFileIds) && build1.body.graphIds.licenseFileIds.length === 1,
      "Build 1 must emit content-addressed licenseFileId",
    );
    const licEntry1 = build1.body.graphIds.licenseFileIds[0];
    const licEntry2 = build2.body.graphIds.licenseFileIds[0];
    const licId = typeof licEntry1 === "string" ? licEntry1 : licEntry1?.id;
    const licId2 = typeof licEntry2 === "string" ? licEntry2 : licEntry2?.id;
    assert.ok(typeof licId === "string" && licId.length > 0, "Build 1 licenseFileIds[0] must include node id");
    assert.equal(
      licId2,
      licId,
      "Identical LICENSE-MIT bytes must deduplicate to the exact same content-addressed licenseFileId",
    );
    if (licEntry1 && typeof licEntry1 === "object" && licEntry2 && typeof licEntry2 === "object") {
      assert.ok(typeof licEntry1.hash === "string" && licEntry1.hash.length > 0, "licenseFileIds[0] must include content hash");
      assert.equal(licEntry2.hash, licEntry1.hash, "Identical LICENSE-MIT bytes must deduplicate to the exact same hash");
      assert.ok(
        Array.isArray(licEntry1.spdxIds) && licEntry1.spdxIds.includes("MIT"),
        "licenseFileIds[0].spdxIds must include MIT",
      );
    }
    const build1Spdx = build1.body.graphIds?.spdxIds;
    const build1SpdxKeys = Array.isArray(build1Spdx) ? build1Spdx : Object.keys(build1Spdx ?? {});
    const build1SpdxValues = Array.isArray(build1Spdx) ? build1Spdx : Object.values(build1Spdx ?? {});
    assert.ok(
      build1SpdxValues.length >= 2 &&
        (Array.isArray(build1Spdx) || (build1SpdxKeys.includes("MIT") && build1SpdxKeys.includes("Apache-2.0"))),
      `MIT OR Apache-2.0 must emit both SPDX identifier nodes (got: ${JSON.stringify(build1Spdx)})`,
    );
    assert.ok(build1.body.graphIds.repoId && build1.body.graphIds.githubRepoId && build1.body.graphIds.dtRepoId && build1.body.graphIds.commitId);

    // Verify D1 edges link licenseFileId -> MIT SPDX node
    const edgeRows = (
      await graphDb.prepare("SELECT src, dst, body FROM objects WHERE src = ? OR dst = ?").bind(licId, licId).all()
    ).results;
    assert.ok(edgeRows.length > 0, "Content-addressed LICENSE-MIT node must be graph-linked in D1");
    assert.ok(
      edgeRows.some((r) => build1SpdxValues.includes(r.dst) || build1SpdxValues.includes(r.src)),
      "LICENSE-MIT hash node must link to an SPDX license node (MIT)",
    );

    // Publish the compiled cartridge and confirm automatic Warehouse cabinet placement
    const pubRes = await storeResponse(
      new Request(`${ORIGIN}/try/store/api`, {
        method: "POST",
        headers: { origin: ORIGIN, "content-type": "application/json" },
        body: JSON.stringify({
          op: "publish",
          listing: {
            kind: "cartridge",
            namespace: actor.id,
            name: "WAT Compiled Cart",
            title: "WAT Compiled Cart",
            description: "Compiled from .wat in runtime.",
            platforms: ["Web"],
            version: "1.0.0",
            topology: "local",
            primaryGenre: "arcade",
            systemId: "wasm4",
            spdx: "MIT OR Apache-2.0",
            licenseState: "declared",
            cartridgeSha256: compiledSha,
          },
          filename: "wat-cart.wasm",
          base64: Buffer.from(compiledWasmBytes).toString("base64"),
          spdx: "MIT OR Apache-2.0",
          licenseFiles: [{ path: "LICENSE-MIT", text: sharedMitLicense }],
          repo: { fullName: "developing-today/r8-wat-demo" },
          dtRepo: { url: dtRepoUrl },
          commit: { sha: commitSha },
        }),
      }),
      catalogStorage,
      actor,
      EMPTY_ASSETS,
      packagesBucket,
      { graph: graphDb, graphBlobs },
    );
    assert.equal(pubRes.status, 200);
    const pubBody = await pubRes.json();
    assert.ok(pubBody.placement && pubBody.placement.kind === "cartridge" && pubBody.placement.vmFamily === "wasm4");
    publishedCabinetId = pubBody.id;
  });

  await t.test("(b) Exact deterministic coordinate parity between placeNextCabinet and createIncrementalPlacementSession + contestedZones detection", async () => {
    const {
      createPlacementState,
      placeNextCabinet,
      moveCabinetManual,
      computeClusterOverlay,
      computeContestedZones,
      createIncrementalPlacementSession,
      WAREHOUSE_W,
      WAREHOUSE_H,
    } = await requireModule("super/warehouse-placement.mjs", [
      "createPlacementState",
      "placeNextCabinet",
      "moveCabinetManual",
      "computeClusterOverlay",
      "computeContestedZones",
      "createIncrementalPlacementSession",
      "WAREHOUSE_W",
      "WAREHOUSE_H",
    ]);

    const batch = [];
    const vmFamilies = ["wasm4", "nes", "snes", "gb", "gba"];
    // Include the published .wat cartridge alongside repo Roc & multi-VM cabinets
    batch.push({
      id: publishedCabinetId || "r8-wat-compiled-cart",
      title: "WAT Compiled Cart",
      kind: "cartridge",
      vmFamily: "wasm4",
      origin: "web",
    });
    for (let i = 0; i < 44; i += 1) {
      const isCart = i % 2 === 0;
      const vmFamily = isCart ? vmFamilies[i % vmFamilies.length] : null;
      batch.push({
        id: `r8-cab-${String(i).padStart(3, "0")}`,
        title: `R8 Cabinet ${i}`,
        kind: isCart ? "cartridge" : "roc",
        vmFamily,
        origin: i % 5 === 0 ? "web" : "repo",
      });
    }

    const placeOpts = { timestamp: "2026-12-31T00:00:00.000Z" };
    let exactState = createPlacementState();
    const session = createIncrementalPlacementSession(createPlacementState(), placeOpts);

    for (const cab of batch) {
      const rExact = placeNextCabinet(exactState, cab, placeOpts);
      exactState = rExact.state;

      const rInc = session.placeNext(cab, placeOpts);
      const incPl = rInc?.placement ?? rInc;
      assert.deepEqual(
        incPl.slot,
        rExact.placement.slot,
        `Slot parity mismatch for ${cab.id}: incremental=${JSON.stringify(incPl.slot)} vs exact=${JSON.stringify(rExact.placement.slot)}`,
      );
      assert.deepEqual(
        incPl.worldPos,
        rExact.placement.worldPos,
        `worldPos parity mismatch for ${cab.id}`,
      );
      assert.deepEqual(
        incPl.slotOffset,
        rExact.placement.slotOffset,
        `slotOffset parity mismatch for ${cab.id}`,
      );
      assert.equal(incPl.familyAccent, rExact.placement.familyAccent, `familyAccent parity mismatch for ${cab.id}`);
    }

    // Verify placeNextCabinetFast heuristic has been removed from warehouse-sim/app.mjs (Finding #17)
    const simSrc = stripJsComments(readRepoText("pkgs/id-explorer/warehouse-sim/app.mjs"));
    assert.ok(
      !/function\s+placeNextCabinetFast\b/.test(simSrc),
      "warehouse-sim/app.mjs must delete the divergent placeNextCabinetFast heuristic",
    );
    assert.match(
      simSrc,
      /createIncrementalPlacementSession/,
      "warehouse-sim/app.mjs must use exact createIncrementalPlacementSession",
    );

    // Ensure rival VM/repo clusters overlap at an overlapping border station so contestedZones fires deterministically
    let contestedState = exactState;
    const nesCab = batch.find((c) => c.vmFamily === "nes");
    const snesCab = batch.find((c) => c.vmFamily === "snes");
    const rocCab = batch.find((c) => c.kind === "roc" && c.origin === "repo");
    const overlapX = 2 * WAREHOUSE_W + 200;
    const overlapY = -2 * WAREHOUSE_H - 200;
    contestedState = moveCabinetManual(contestedState, nesCab.id, {
      worldPos: { x: overlapX, y: overlapY },
      actor: "r8-test",
      reason: "admin-pickup-drop",
      timestamp: "2026-12-31T00:01:00.000Z",
    }).state;
    contestedState = moveCabinetManual(contestedState, snesCab.id, {
      worldPos: { x: overlapX + 24, y: overlapY + 12 },
      actor: "r8-test",
      reason: "admin-pickup-drop",
      timestamp: "2026-12-31T00:01:01.000Z",
    }).state;
    contestedState = moveCabinetManual(contestedState, rocCab.id, {
      worldPos: { x: overlapX - 24, y: overlapY - 12 },
      actor: "r8-test",
      reason: "admin-pickup-drop",
      timestamp: "2026-12-31T00:01:02.000Z",
    }).state;

    const overlay = computeClusterOverlay(contestedState);
    assert.ok(Array.isArray(overlay.contestedZones), "computeClusterOverlay must return contestedZones[]");
    assert.ok(
      overlay.contestedZones.length > 0,
      "computeClusterOverlay must detect contestedZones when rival VM/repo clusters overlap",
    );
    const directContested = computeContestedZones(contestedState, overlay.clusters);
    assert.deepEqual(
      directContested,
      overlay.contestedZones,
      "computeContestedZones must deterministically match overlay.contestedZones",
    );
    const topZone = overlay.contestedZones[0];
    assert.ok(typeof topZone.intensity === "number" && topZone.intensity > 0, "Contested zone must carry positive intensity");
  });
});

// ===========================================================================
// Combination 5: Unconfigured New ROM + Option 3 Zero-Impact Telemetry ->
// Default-Unhide Segregated Fallback Board + Explicit Non-Scoring Inspection
// [Findings #9, #11; Pass-1 E3, E4]
// ===========================================================================

test("Combination 5: unconfigured new ROM + Option 3 zero-impact telemetry -> default-unhide segregated fallback board + roc-validators-manifest cross-check", async (t) => {
  const { createAdapter: createWasm4AdapterWithOpts } = await requireModule("platforms/adapters/wasm4.mjs", [
    "createAdapter",
  ]);
  const { collectAdapterTelemetryEvents } = await requireModule("platforms/vm-telemetry.mjs", [
    "collectAdapterTelemetryEvents",
  ]);
  const { leagueResponse } = await requireModule("src/league.mjs", ["leagueResponse"]);
  const { runsPublicSchemaSql } = await requireModule("src/runs.mjs", ["runsPublicSchemaSql"]);

  await t.test("(a) Option 3 telemetry produces zero framebuffer/state impact on an unconfigured new ROM and system.mjs removes hardcoded enableTelemetry: false", async () => {
    const unconfiguredWasm4 = buildMinimalWasm4Cart({ scoreValue: 77, writeDisk: false });

    const runWithTelemetry = (enableTelemetry) => {
      const adapter = createWasm4AdapterWithOpts();
      try {
        assert.equal(adapter.load(unconfiguredWasm4, { enableTelemetry }).ok, true);
        for (let i = 0; i < 6; i += 1) {
          assert.equal(adapter.runFrame().ok, true);
        }
        const frame = adapter.getFrame();
        assert.ok(
          frame?.rgba instanceof Uint8Array && frame.rgba.byteLength > 0,
          "wasm4 getFrame() must return non-empty RGBA buffer",
        );
        const snap = adapter.snapshot();
        assert.equal(snap?.ok, true, "wasm4 snapshot() must succeed");
        assert.ok(
          snap.envelope != null && typeof snap.envelope === "object",
          "wasm4 snapshot() must return a non-null save envelope",
        );
        const serialized = JSON.stringify(snap.envelope);
        assert.ok(serialized.length > 0, "Serialized wasm4 snapshot envelope must be non-empty");
        const events = collectAdapterTelemetryEvents(adapter, { systemId: "wasm4" });
        return {
          frameSha: sha256Hex(frame.rgba),
          stateSha: sha256Hex(serialized),
          stateBytesLen: serialized.length,
          eventCount: events.length,
        };
      } finally {
        adapter.eject();
      }
    };

    const disabled = runWithTelemetry(false);
    const enabled = runWithTelemetry(true);
    assert.ok(disabled.stateBytesLen > 0 && enabled.stateBytesLen > 0, "Snapshot state serialization must be non-empty");
    assert.equal(enabled.frameSha, disabled.frameSha, "Option 3 telemetry must have zero framebuffer impact on existing ROMs");
    assert.equal(enabled.stateSha, disabled.stateSha, "Option 3 telemetry must have zero state snapshot impact on existing ROMs");
    assert.equal(enabled.eventCount, 0, "Unconfigured ROM without id_telemetry_v1 import must emit 0 telemetry events");

    // Verify system/system.mjs no longer hardcodes `enableTelemetry: false` (Finding #11)
    const systemSrc = stripJsComments(readRepoText("pkgs/id-explorer/system/system.mjs"));
    assert.ok(
      !/createRecordedAdapter\([\s\S]{0,400}enableTelemetry:\s*false\b/.test(systemSrc),
      "system/system.mjs must replace hardcoded enableTelemetry: false with safe zero-impact policy",
    );
  });

  await t.test("(b) Unconfigured new ROM defaults to unhidden segregated selfReportedRows[], while roc-validators-manifest + live roc-score-extractor verify scoring apps and keep utility apps hidden by default yet inspectable", async () => {
    // Load generated R8 roc-validators-manifest.json and live fail-closed extractor (Finding #9)
    const manifest = readRepoJson("pkgs/id-explorer/src/roc-validators-manifest.json");
    const { extractVerifiedRocScore } = await requireModule("src/roc-score-extractor.mjs", [
      "extractVerifiedRocScore",
    ]);
    const entries = extractManifestEntries(manifest);
    const scoringEntries = entries.filter((e) => e.scoring === true);
    const nonScoringEntries = entries.filter((e) => e.scoring === false);
    assert.ok(
      scoringEntries.length >= 200,
      `roc-validators-manifest.json must cover >=200 scoring Roc apps (got ${scoringEntries.length})`,
    );
    assert.ok(
      nonScoringEntries.length >= 100,
      `roc-validators-manifest.json must explicitly list >=100 non-scoring utility/tool apps (got ${nonScoringEntries.length})`,
    );

    // Pick a real scoring: true Roc app beyond the original 6 hardcoded validators and a real scoring: false utility ("bill-split")
    const legacySix = new Set(["asteroids", "space-invaders", "trio-drop", "bricks", "yacht", "pacifism"]);
    const scoringApp =
      scoringEntries.find((e) => !legacySix.has(e.appId || e.id) && (!e.resultKind || e.resultKind === "score")) ??
      scoringEntries.find((e) => !legacySix.has(e.appId || e.id)) ??
      scoringEntries[0];
    const utilityApp =
      nonScoringEntries.find((e) => (e.appId || e.id) === "bill-split") ??
      nonScoringEntries.find((e) => e.category === "utility") ??
      nonScoringEntries[0];
    const scoringScope = scoringApp.appId || scoringApp.id;
    const utilityScope = utilityApp.appId || utilityApp.id;
    assert.ok(scoringScope && utilityScope);
    assert.equal(
      nonScoringEntries.some((e) => (e.appId || e.id) === "bill-split"),
      true,
      "Real utility app 'bill-split' must be explicitly marked scoring: false in roc-validators-manifest.json",
    );

    // Exercise live extractVerifiedRocScore on the real scoring: true manifest entry
    const terminalOutcome =
      Array.isArray(scoringApp.terminalOutcomes) && scoringApp.terminalOutcomes.length > 0
        ? scoringApp.terminalOutcomes[0]
        : "win";
    const sampleScore =
      Number.isFinite(scoringApp.maxScore) && scoringApp.maxScore > 0
        ? Math.max(1, Math.min(1250, Math.floor(scoringApp.maxScore)))
        : 1250;
    const cleanReplay = {
      ok: true,
      nextTickAssisted: false,
      settingsChanged: false,
      restarted: false,
      offline: false,
      ticks: 240,
      updates: 240,
    };
    const extracted = extractVerifiedRocScore(
      scoringScope,
      {
        debt: 0,
        hint_debt: 0,
        app_result: {
          app_id: scoringScope,
          outcome: terminalOutcome,
          score: sampleScore,
          leaderboard_eligible: true,
          level: 3,
        },
      },
      cleanReplay,
      {
        format: "id.run/v1",
        runId: "r8-c5-roc-extract-001",
        appId: scoringScope,
        offline: false,
      },
      scoringApp,
    );
    assert.ok(extracted && typeof extracted === "object", "extractVerifiedRocScore must return an object");
    assert.equal(
      extracted.ok ?? extracted.eligible ?? extracted.verified,
      true,
      `Real scoring: true app '${scoringScope}' must extract cleanly via extractVerifiedRocScore (got: ${JSON.stringify(extracted)})`,
    );
    assert.equal(
      extracted.score,
      sampleScore,
      `extractVerifiedRocScore for '${scoringScope}' must preserve finite score ${sampleScore}`,
    );

    // Fail-closed check: scoring: false utility app ("bill-split") must be rejected by extractVerifiedRocScore
    const utilExtract = extractVerifiedRocScore(
      utilityScope,
      {
        debt: 0,
        hint_debt: 0,
        app_result: {
          app_id: utilityScope,
          outcome: "complete",
          score: 89,
          leaderboard_eligible: true,
        },
      },
      cleanReplay,
      {
        format: "id.run/v1",
        runId: "r8-c5-roc-extract-util-001",
        appId: utilityScope,
        offline: false,
      },
      utilityApp,
    );
    assert.ok(
      !(utilExtract && (utilExtract.ok === true || utilExtract.eligible === true || utilExtract.verified === true)),
      `Non-scoring utility '${utilityScope}' must fail closed in extractVerifiedRocScore (got: ${JSON.stringify(utilExtract)})`,
    );

    // Brand-new unconfigured GBA ROM scope (no RAM-watch descriptor, no native Roc scorer; <= 64-char slug)
    const freshRom = buildMinimalGbaMode5Rom({ colorBgr555: 0x7c00 });
    const unconfiguredScope = `gba/sha256-${sha256Hex(freshRom).slice(0, 32)}`;

    const leagueStorage = createMockStorage();
    const d1 = createMockD1Database();
    t.after(() => {
      leagueStorage.close();
      d1.close();
    });
    for (const stmt of runsPublicSchemaSql) {
      await d1.exec(stmt);
    }
    const { services } = makeEd25519RunServices(ORIGIN);
    const env = { ...services, RUN_SERVICES: services, GRAPH: d1 };
    const viewer = { id: makeActorId(501), guest: false };

    // Create profile and submit self-reported scores across all 3 scopes
    const prof5 = await leagueRequest(leagueResponse, leagueStorage, env, {
      method: "POST",
      params: { scope: unconfiguredScope },
      body: { op: "profile", name: "R8 Tester" },
      viewer,
    });
    assert.equal(prof5.status, 200, JSON.stringify(prof5.body));
    for (const [scope, score] of [
      [unconfiguredScope, 1234],
      [scoringScope, 4567],
      [utilityScope, 89],
    ]) {
      const sub = await leagueRequest(leagueResponse, leagueStorage, env, {
        method: "POST",
        params: { scope },
        body: { op: "submit_self_reported", boardId: "main", score },
        viewer,
      });
      assert.equal(sub.status, 200, `Self-reported submit failed on ${scope}: ${JSON.stringify(sub.body)}`);
    }

    // 1. Unconfigured new ROM without explicit flags -> defaultIncludeSelfReported === true, segregated in selfReportedRows[]
    const unconfDefault = await leagueRequest(leagueResponse, leagueStorage, env, {
      method: "GET",
      params: { scope: unconfiguredScope },
    });
    assert.equal(unconfDefault.status, 200);
    assert.equal(
      unconfDefault.body.defaultIncludeSelfReported,
      true,
      `Unconfigured new ROM scope ${unconfiguredScope} must set defaultIncludeSelfReported === true`,
    );
    assert.equal(
      (unconfDefault.body.rows ?? []).length,
      0,
      "Self-reported entries on unconfigured ROM MUST NEVER appear in verified rows[]",
    );
    assert.equal(
      (unconfDefault.body.selfReportedRows ?? []).length,
      1,
      "Unconfigured new ROM must unhide selfReportedRows[] by default",
    );
    assert.equal(unconfDefault.body.selfReportedRows[0].score, 1234);

    // Explicit opt-out on unconfigured ROM must still hide selfReportedRows[]
    const unconfOptOut = await leagueRequest(leagueResponse, leagueStorage, env, {
      method: "GET",
      params: { scope: unconfiguredScope, includeSelfReported: "0" },
    });
    assert.equal(unconfOptOut.status, 200);
    assert.equal(
      (unconfOptOut.body.selfReportedRows ?? []).length,
      0,
      "Explicit includeSelfReported=0 must suppress selfReportedRows[] even on unconfigured ROMs",
    );

    // 2. scoring: true Roc app from roc-validators-manifest.json -> defaultIncludeSelfReported === false, hidden by default
    const scoringDefault = await leagueRequest(leagueResponse, leagueStorage, env, {
      method: "GET",
      params: { scope: scoringScope },
    });
    assert.equal(scoringDefault.status, 200);
    assert.equal(
      scoringDefault.body.defaultIncludeSelfReported,
      false,
      `Scoring Roc app ${scoringScope} must have defaultIncludeSelfReported === false`,
    );
    assert.equal((scoringDefault.body.rows ?? []).length, 0);
    assert.equal((scoringDefault.body.selfReportedRows ?? []).length, 0, "Scoring Roc app must hide selfReportedRows[] by default");

    // 3. scoring: false utility app -> hidden by default, inspectable when includeSelfReported=1 is passed
    const utilDefault = await leagueRequest(leagueResponse, leagueStorage, env, {
      method: "GET",
      params: { scope: utilityScope },
    });
    assert.equal(utilDefault.status, 200);
    assert.equal(
      utilDefault.body.defaultIncludeSelfReported,
      false,
      `Non-scoring utility app ${utilityScope} must have defaultIncludeSelfReported === false`,
    );
    assert.equal((utilDefault.body.selfReportedRows ?? []).length, 0, "Utility app must hide selfReportedRows[] by default");

    const utilInspect = await leagueRequest(leagueResponse, leagueStorage, env, {
      method: "GET",
      params: { scope: utilityScope, includeSelfReported: "1" },
    });
    assert.equal(utilInspect.status, 200);
    assert.equal((utilInspect.body.rows ?? []).length, 0, "Utility self-reported entry must never enter verified rows[]");
    assert.equal(
      (utilInspect.body.selfReportedRows ?? []).length,
      1,
      "Non-scoring utility app must remain inspectable when includeSelfReported=1 is passed",
    );
    assert.equal(utilInspect.body.selfReportedRows[0].score, 89);
  });
});
