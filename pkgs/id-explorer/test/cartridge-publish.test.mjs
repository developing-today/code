import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import {
  ALLOWED_LICENSE_STATES,
  ALLOWED_LISTING_KINDS,
  cartridgeLaunchUrl,
  cartridgeSlug,
  manifest,
  storeActor,
  storeResponse,
} from "../src/store.mjs";
import {
  CARTRIDGE_LICENSE_STATES,
  bindReleasePreview,
  publishForm,
} from "../store/publish.mjs";
import { defaultRegistry } from "../platforms/system-registry.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { fetchPublishedCartridges, mergeAndFilterCartridges } from "../system/system.mjs";

const COMMIT_A = "a".repeat(40);
const COMMIT_B = "b".repeat(40);
const SHA256_A = "0".repeat(64);
const SHA256_B = "f".repeat(64);
const sha256Hex = bytes => createHash("sha256").update(bytes).digest("hex");

function validCartridgeListing(overrides = {}) {
  return {
    namespace: "u-alice",
    kind: "cartridge",
    name: "Brick Breaker",
    title: "Brick Breaker",
    version: "1.0.0",
    description: "Classic CHIP-8 paddle game.",
    primaryGenre: "arcade",
    genres: ["arcade"],
    platforms: ["Web"],
    required: [],
    optional: [],
    degraded: "",
    audience: "Retro gamers",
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
    spdx: "CC0-1.0",
    licenseState: "declared",
    upstreamUrl: `https://github.com/JohnEarnest/chip8Archive/tree/${COMMIT_A}/roms`,
    upstreamRevision: COMMIT_A,
    cartridgeSha256: SHA256_A,
    ...overrides,
  };
}

function postJson(body) {
  return new Request("https://example.org/try/store/api", {
    method: "POST",
    headers: {
      origin: "https://example.org",
      "content-type": "application/json",
    },
    body: JSON.stringify(body),
  });
}

function getReq(path = "/try/store/api") {
  return new Request("https://example.org" + path, { method: "GET" });
}

test("oracle: manifest() accepts valid cartridge listings for registered systems and auto-defaults profileId and launch URL", () => {
  assert.deepEqual([...ALLOWED_LISTING_KINDS], ["app", "platform", "cartridge"]);
  assert.deepEqual([...ALLOWED_LICENSE_STATES], ["declared", "detected", "disagreement", "unknown"]);

  for (const systemId of ["chip8", "wasm4", "nes", "gba"]) {
    const desc = defaultRegistry.get(systemId);
    assert.ok(desc, `expected ${systemId} in defaultRegistry`);
    const out = manifest(validCartridgeListing({ systemId }));
    assert.equal(out.kind, "cartridge");
    assert.equal(out.systemId, systemId);
    assert.equal(out.profileId, desc.profileId);
    assert.equal(out.spdx, "CC0-1.0");
    assert.equal(out.licenseState, "declared");
    assert.equal(out.cartridgeSha256, SHA256_A);
    assert.equal(out.cartridgeSlug, "brick-breaker");
    assert.equal(out.launch, `/try/system/${systemId}/?cart=brick-breaker`);
  }
});

test("oracle: manifest() accepts all licenseState values, optional vendor mirror, and original cartridges without upstreamUrl", () => {
  for (const state of ALLOWED_LICENSE_STATES) {
    const out = manifest(validCartridgeListing({ licenseState: state }));
    assert.equal(out.licenseState, state);
  }

  const withVendor = manifest(validCartridgeListing({
    vendorUrl: `https://github.com/developing-today-vendored/chip8Archive/tree/${COMMIT_B}`,
    vendorRevision: COMMIT_B,
  }));
  assert.equal(withVendor.vendorUrl, `https://github.com/developing-today-vendored/chip8Archive/tree/${COMMIT_B}`);
  assert.equal(withVendor.vendorRevision, COMMIT_B);

  const original = manifest(validCartridgeListing({
    upstreamUrl: "",
    upstreamRevision: "",
  }));
  assert.equal(original.upstreamUrl, undefined);
  assert.equal(original.upstreamRevision, undefined);
});

test("oracle: manifest() rejects invalid cartridge fields with status 400", () => {
  const cases = [
    ["unregistered systemId", { systemId: "amiga500" }],
    ["mismatched profileId", { systemId: "chip8", profileId: "nes-nrom-v1" }],
    ["forbidden SPDX GPL-3.0-only", { spdx: "GPL-3.0-only" }],
    ["forbidden SPDX CC-BY-NC-4.0", { spdx: "CC-BY-NC-4.0" }],
    ["forbidden SPDX CC-BY-ND-4.0", { spdx: "CC-BY-ND-4.0" }],
    ["forbidden SPDX SSPL-1.0", { spdx: "SSPL-1.0" }],
    ["unknown SPDX", { spdx: "Proprietary-Custom" }],
    ["invalid licenseState", { licenseState: "pending" }],
    ["short cartridgeSha256", { cartridgeSha256: "abcd" }],
    ["uppercase cartridgeSha256", { cartridgeSha256: "A".repeat(64) }],
    ["non-hex upstreamRevision", { upstreamRevision: "main" }],
    ["uppercase upstreamRevision", { upstreamRevision: "A".repeat(40) }],
    ["upstreamUrl without upstreamRevision", { upstreamRevision: "" }],
    ["upstreamRevision without upstreamUrl", { upstreamUrl: "", upstreamRevision: COMMIT_A }],
    ["GitHub upstreamUrl commit SHA mismatch (/tree/)", {
      upstreamUrl: `https://github.com/JohnEarnest/chip8Archive/tree/${COMMIT_A}/roms`,
      upstreamRevision: COMMIT_B,
    }],
    ["GitHub upstreamUrl commit SHA mismatch (/blob/)", {
      upstreamUrl: `https://github.com/JohnEarnest/chip8Archive/blob/${COMMIT_A}/roms/game.ch8`,
      upstreamRevision: COMMIT_B,
    }],
    ["GitHub upstreamUrl commit SHA mismatch (/commit/)", {
      upstreamUrl: `https://github.com/JohnEarnest/chip8Archive/commit/${COMMIT_A}`,
      upstreamRevision: COMMIT_B,
    }],
    ["raw.githubusercontent upstreamUrl commit SHA mismatch", {
      upstreamUrl: `https://raw.githubusercontent.com/JohnEarnest/chip8Archive/${COMMIT_A}/roms/game.ch8`,
      upstreamRevision: COMMIT_B,
    }],
    ["GitHub upstreamUrl branch ref /tree/main", { upstreamUrl: "https://github.com/org/repo/tree/main" }],
    ["GitHub upstreamUrl branch ref /blob/master", { upstreamUrl: "https://github.com/org/repo/blob/master/rom.ch8" }],
    ["raw.githubusercontent branch ref", { upstreamUrl: "https://raw.githubusercontent.com/org/repo/main/rom.ch8" }],
    ["non-HTTPS upstreamUrl", { upstreamUrl: "http://example.org/rom.ch8" }],
    ["vendorUrl without vendorRevision", {
      vendorUrl: `https://github.com/developing-today-vendored/repo/tree/${COMMIT_B}`,
      vendorRevision: "",
    }],
    ["vendorRevision without vendorUrl", {
      vendorUrl: "",
      vendorRevision: COMMIT_B,
    }],
    ["GitHub vendorUrl commit SHA mismatch", {
      vendorUrl: `https://github.com/developing-today-vendored/repo/tree/${COMMIT_A}`,
      vendorRevision: COMMIT_B,
    }],
    ["raw.githubusercontent vendorUrl commit SHA mismatch", {
      vendorUrl: `https://raw.githubusercontent.com/developing-today-vendored/repo/${COMMIT_A}/rom.ch8`,
      vendorRevision: COMMIT_B,
    }],
    ["GitHub vendorUrl branch ref", {
      vendorUrl: "https://github.com/developing-today-vendored/repo/tree/main",
      vendorRevision: COMMIT_B,
    }],
    ["invalid vendorRevision", {
      vendorUrl: `https://github.com/developing-today-vendored/repo/tree/${COMMIT_B}`,
      vendorRevision: "v1.0.0",
    }],
  ];

  for (const [label, overrides] of cases) {
    assert.throws(
      () => manifest(validCartridgeListing(overrides)),
      err => err && err.status === 400,
      `expected 400 rejection for: ${label}`,
    );
  }
});

test("oracle: storeResponse publishes cartridges, hydrates launch URLs across all GET paths, and filters by ?kind & ?systemId", async t => {
  const db = catalogDb();
  t.after(() => db.close());
  const actor = await storeActor("issuer/alice", "alice@example.org", "owner@example.org", "alice@example.org");
  const romBytes = Buffer.from([0x00, 0xe0, 0x60, 0x01, 0x12, 0x00]);
  const romBase64 = romBytes.toString("base64");
  const romSha256 = sha256Hex(romBytes);
  const nesBytes = Buffer.from([0x4e, 0x45, 0x53, 0x1a, 0x01, 0x00]);
  const nesBase64 = nesBytes.toString("base64");
  const nesSha256 = sha256Hex(nesBytes);

  // 1. Publish a CHIP-8 cartridge with matching cartridgeSha256 -> 200
  const pubRes = await storeResponse(
    postJson({
      op: "publish",
      filename: "brick-breaker.ch8",
      base64: romBase64,
      listing: validCartridgeListing({
        namespace: actor.id,
        cartridgeSha256: romSha256,
        vendorUrl: `https://github.com/developing-today-vendored/chip8Archive/tree/${COMMIT_B}`,
        vendorRevision: COMMIT_B,
      }),
    }),
    db,
    actor,
  );
  assert.equal(pubRes.status, 200);
  const pubBody = await pubRes.json();
  assert.ok(pubBody.id);
  const expectedLaunch = cartridgeLaunchUrl("chip8", cartridgeSlug("Brick Breaker"), pubBody.id);
  assert.equal(pubBody.launch, expectedLaunch);
  assert.equal(pubBody.launch, `/try/system/chip8/?cart=brick-breaker&appId=${encodeURIComponent(pubBody.id)}`);

  // 2. Publish a NES cartridge and a standard app to verify filtering & backward compatibility
  const nesRes = await storeResponse(
    postJson({
      op: "publish",
      filename: "nes-demo.nes",
      base64: nesBase64,
      listing: validCartridgeListing({
        namespace: actor.id,
        name: "NES Demo",
        title: "NES Demo",
        systemId: "nes",
        spdx: "MIT",
        licenseState: "detected",
        cartridgeSha256: nesSha256,
      }),
    }),
    db,
    actor,
  );
  assert.equal(nesRes.status, 200);
  const nesBody = await nesRes.json();
  assert.equal(nesBody.launch, `/try/system/nes/?cart=nes-demo&appId=${encodeURIComponent(nesBody.id)}`);

  const appRes = await storeResponse(
    postJson({
      op: "publish",
      filename: "hello.wasm",
      base64: romBase64,
      listing: {
        namespace: actor.id,
        kind: "app",
        name: "Hello App",
        title: "Hello App",
        version: "1.0.0",
        description: "Standard app listing.",
        primaryGenre: "utility",
        genres: ["utility"],
        platforms: ["Web"],
        required: [],
        optional: [],
        degraded: "",
        audience: "Everyone",
        topology: "local",
        shards: 1,
        image: "",
        video: "",
        launch: "https://example.org/hello",
        pages: [],
      },
    }),
    db,
    actor,
  );
  assert.equal(appRes.status, 200);
  const appBody = await appRes.json();
  assert.ok(appBody.id);
  assert.equal(appBody.launch, undefined);

  const platRes = await storeResponse(
    postJson({
      op: "publish",
      filename: "host.wasm",
      base64: romBase64,
      listing: {
        namespace: actor.id,
        kind: "platform",
        name: "Custom Host",
        title: "Custom Host",
        version: "1.0.0",
        description: "Standard platform listing.",
        primaryGenre: "platform",
        genres: ["platform"],
        platforms: ["Linux"],
        required: [],
        optional: [],
        degraded: "",
        audience: "Developers",
        topology: "local",
        shards: 1,
        image: "",
        video: "",
        launch: "",
        pages: [],
      },
    }),
    db,
    actor,
  );
  assert.equal(platRes.status, 200);

  // 3. Default GET /try/store/api hydrates cartridge launch URL with &appId=<id>
  const allRes = await storeResponse(getReq("/try/store/api"), db, actor);
  assert.equal(allRes.status, 200);
  const allBody = await allRes.json();
  const foundChip8 = allBody.listings.find(item => item.id === pubBody.id);
  assert.ok(foundChip8);
  assert.equal(foundChip8.kind, "cartridge");
  assert.equal(foundChip8.systemId, "chip8");
  assert.equal(foundChip8.profileId, defaultRegistry.get("chip8").profileId);
  assert.equal(foundChip8.spdx, "CC0-1.0");
  assert.equal(foundChip8.licenseState, "declared");
  assert.equal(foundChip8.vendorRevision, COMMIT_B);
  assert.equal(foundChip8.cartridgeSha256, romSha256);
  assert.equal(foundChip8.launch, expectedLaunch);

  // 4. Filtered GET /try/store/api?kind=cartridge
  const onlyCartsRes = await storeResponse(getReq("/try/store/api?kind=cartridge"), db, actor);
  assert.equal(onlyCartsRes.status, 200);
  const onlyCarts = await onlyCartsRes.json();
  assert.equal(onlyCarts.listings.length, 2);
  assert.ok(onlyCarts.listings.every(item => item.kind === "cartridge"));

  // 5. Filtered GET /try/store/api?kind=cartridge&systemId=chip8
  const chip8Res = await storeResponse(getReq("/try/store/api?kind=cartridge&systemId=chip8"), db, actor);
  assert.equal(chip8Res.status, 200);
  const chip8Body = await chip8Res.json();
  assert.equal(chip8Body.listings.length, 1);
  assert.equal(chip8Body.listings[0].id, pubBody.id);
  assert.equal(chip8Body.listings[0].launch, expectedLaunch);

  // 6. Filtered GET /try/store/api?kind=cartridge&systemId=wasm4 -> empty
  const wasm4Res = await storeResponse(getReq("/try/store/api?kind=cartridge&systemId=wasm4"), db, actor);
  assert.equal(wasm4Res.status, 200);
  const wasm4Body = await wasm4Res.json();
  assert.equal(wasm4Body.listings.length, 0);

  // 7. Discovery GET /try/store/api?discovery=1
  const discRes = await storeResponse(getReq("/try/store/api?discovery=1"), db, actor);
  assert.equal(discRes.status, 200);
  const discBody = await discRes.json();
  const discChip8 = discBody.apps.find(item => item.id === pubBody.id);
  assert.ok(discChip8);
  assert.equal(discChip8.kind, "cartridge");
  assert.equal(discChip8.systemId, "chip8");
  assert.equal(discChip8.launch, expectedLaunch);
  assert.equal(discChip8.leaderboardSupport.eligible, false);
  assert.equal(discChip8.leaderboardSupport.reason, "cartridge");

  // 8. Private paged GET /try/store/api?page=1
  const pageRes = await storeResponse(getReq("/try/store/api?page=1&q=Brick"), db, actor, null, null, { privatePages: true });
  assert.equal(pageRes.status, 200);
  const pageBody = await pageRes.json();
  const pagedChip8 = pageBody.listings.find(item => item.id === pubBody.id);
  assert.ok(pagedChip8);
  assert.equal(pagedChip8.launch, expectedLaunch);

  // 9. Validation failure through HTTP POST returns 400
  const badRes = await storeResponse(
    postJson({
      op: "publish",
      filename: "bad.ch8",
      base64: romBase64,
      listing: validCartridgeListing({ namespace: actor.id, spdx: "GPL-3.0-only", cartridgeSha256: romSha256 }),
    }),
    db,
    actor,
  );
  assert.equal(badRes.status, 400);

  // 10. POST publish with mismatched cartridgeSha256 vs uploaded bytes returns 400
  const badShaRes = await storeResponse(
    postJson({
      op: "publish",
      filename: "mismatch.ch8",
      base64: romBase64,
      listing: validCartridgeListing({
        namespace: actor.id,
        name: "Mismatched Hash",
        cartridgeSha256: SHA256_A,
      }),
    }),
    db,
    actor,
  );
  assert.equal(badShaRes.status, 400);
  const badShaBody = await badShaRes.json();
  assert.match(badShaBody.error, /cartridgeSha256 does not match uploaded bytes/i);

  // 11. POST prepare with mismatched cartridgeSha256 vs declared sha256 returns 400
  const badPrepareRes = await storeResponse(
    postJson({
      op: "prepare",
      filename: "mismatch-large.ch8",
      size: 2048,
      sha256: romSha256,
      listing: validCartridgeListing({
        namespace: actor.id,
        name: "Mismatched Prepare Hash",
        cartridgeSha256: SHA256_B,
      }),
    }),
    db,
    actor,
  );
  assert.equal(badPrepareRes.status, 400);
  const badPrepareBody = await badPrepareRes.json();
  assert.match(badPrepareBody.error, /cartridgeSha256 does not match uploaded bytes/i);
});

test("oracle: store/publish.mjs publishForm renders cartridge fields, auto-fills SHA-256, and submits cartridge payload", async t => {
  assert.deepEqual([...CARTRIDGE_LICENSE_STATES], ["declared", "detected", "disagreement", "unknown"]);

  const listeners = new Map();
  const makeEl = (tag, extra = {}) => ({
    tagName: tag.toUpperCase(),
    className: "",
    textContent: "",
    innerHTML: "",
    value: "",
    valueAsNumber: NaN,
    disabled: false,
    required: false,
    hidden: false,
    readOnly: false,
    files: [],
    children: [],
    parentElement: { hidden: false },
    attributes: new Map(),
    setAttribute(k, v) { this.attributes.set(k, String(v)); },
    removeAttribute(k) { this.attributes.delete(k); },
    getAttribute(k) { return this.attributes.get(k) ?? null; },
    append(...xs) { this.children.push(...xs); },
    replaceChildren(...xs) { this.children = [...xs]; },
    add(o) { this.children.push(o); },
    closest() { return null; },
    remove() {},
    focus() {},
    addEventListener(ev, fn) {
      if (!listeners.has(this)) listeners.set(this, new Map());
      const m = listeners.get(this);
      if (!m.has(ev)) m.set(ev, []);
      m.get(ev).push(fn);
    },
    async dispatch(ev) {
      for (const fn of listeners.get(this)?.get(ev) ?? []) {
        await fn({ preventDefault() {}, target: this });
      }
    },
    ...extra,
  });

  const fieldNames = [
    "namespace", "kind", "name", "title", "version", "primaryGenre", "genres",
    "description", "release", "launch", "platforms", "required", "optional",
    "degraded", "audience", "topology", "shards", "capacity", "tickRate",
    "serverFps", "minFps", "recommendedFps", "image", "video",
    "systemId", "profileId", "spdx", "licenseState",
    "upstreamUrl", "upstreamRevision", "vendorUrl", "vendorRevision", "cartridgeSha256",
  ];
  const fields = Object.fromEntries(fieldNames.map(n => [n, makeEl("input", { name: n })]));
  fields.kind.value = "app";
  fields.topology.value = "local";
  fields.shards.value = "2";
  fields.shards.valueAsNumber = 2;
  fields.licenseState.value = "declared";

  const cartridgeBox = makeEl("fieldset", { hidden: true });
  const spdxList = makeEl("datalist");
  const roleEl = makeEl("p");
  const errorEl = makeEl("p");
  const previewEl = makeEl("small");
  const limitEl = makeEl("small");
  const submitEl = makeEl("button", { textContent: "Publish release" });
  const pagesEl = makeEl("div");
  const addEl = makeEl("button");

  const formStub = makeEl("form", {
    elements: Object.assign(Object.values(fields), {
      namedItem: name => fields[name] ?? null,
    }),
    querySelector: sel => ({
      ".pub-cartridge": cartridgeBox,
      "#pub-spdx-list": spdxList,
      ".pub-role": roleEl,
      ".pub-error": errorEl,
      ".pub-preview": previewEl,
      ".pub-limit": limitEl,
      '[type="submit"]': submitEl,
      ".pub-pages": pagesEl,
      ".pub-add": addEl,
      "h2": makeEl("h2"),
    }[sel] ?? makeEl("div")),
  });

  const prevDoc = globalThis.document;
  const prevOption = globalThis.Option;
  globalThis.document = { createElement: tag => (tag === "form" ? formStub : makeEl(tag)) };
  globalThis.Option = function FakeOption(text = "", value = text) {
    return makeEl("option", { textContent: String(text), value: String(value) });
  };
  t.after(() => {
    if (prevDoc === undefined) delete globalThis.document;
    else globalThis.document = prevDoc;
    if (prevOption === undefined) delete globalThis.Option;
    else globalThis.Option = prevOption;
  });

  const submitted = [];
  const container = makeEl("div");
  publishForm(
    container,
    { actor: { id: "u-alice" }, namespaces: ["u-alice"], listings: [], maxPackageBytes: 1048576 },
    async cmd => { submitted.push(cmd); return { id: "cart-1" }; },
  );

  // Template includes cartridge option and dynamic system list matches defaultRegistry
  assert.match(formStub.innerHTML, /<option value="cartridge">/);
  assert.equal(fields.systemId.children.length, defaultRegistry.list().length);
  assert.equal(cartridgeBox.hidden, true);
  assert.equal(fields.systemId.disabled, true);

  // Switch kind to cartridge -> reveals fieldset and enables fields
  fields.kind.value = "cartridge";
  fields.kind.onchange();
  assert.equal(cartridgeBox.hidden, false);
  assert.equal(fields.systemId.disabled, false);
  assert.equal(fields.systemId.required, true);

  // Select chip8 -> auto-syncs profileId from defaultRegistry
  fields.systemId.value = "chip8";
  fields.systemId.onchange();
  assert.equal(fields.profileId.value, defaultRegistry.get("chip8").profileId);

  // Select a ROM file -> release preview computes SHA-256 and auto-fills cartridgeSha256
  const romBytes = new Uint8Array([0x00, 0xe0, 0x60, 0x01]);
  const romFile = {
    name: "pong.ch8",
    size: romBytes.byteLength,
    arrayBuffer: async () => romBytes.buffer,
  };
  fields.release.files = [romFile];
  await fields.release.dispatch("change");
  assert.match(fields.cartridgeSha256.value, /^[0-9a-f]{64}$/);
  const computedSha = fields.cartridgeSha256.value;

  // Populate remaining required fields
  fields.namespace.value = "u-alice";
  fields.name.value = "Pong Cartridge";
  fields.version.value = "1.0.0";
  fields.primaryGenre.value = "arcade";
  fields.description.value = "A CHIP-8 pong cartridge.";
  fields.platforms.value = "Web";
  fields.spdx.value = "CC0-1.0";
  fields.licenseState.value = "declared";
  fields.upstreamUrl.value = `https://github.com/JohnEarnest/chip8Archive/tree/${COMMIT_A}`;
  fields.upstreamRevision.value = COMMIT_A;

  // Submit invalid vendorUrl without vendorRevision -> blocked client-side
  fields.vendorUrl.value = `https://github.com/developing-today-vendored/chip8Archive/tree/${COMMIT_B}`;
  fields.vendorRevision.value = "";
  await formStub.onsubmit({ preventDefault() {} });
  assert.equal(submitted.length, 0);
  assert.match(errorEl.textContent, /Vendor commit SHA/i);

  // Submit orphan vendorRevision without vendorUrl -> blocked client-side
  fields.vendorUrl.value = "";
  fields.vendorRevision.value = COMMIT_B;
  await formStub.onsubmit({ preventDefault() {} });
  assert.equal(submitted.length, 0);
  assert.match(errorEl.textContent, /Vendor mirror URL is required/i);

  // Submit mismatched GitHub vendorUrl commit SHA vs vendorRevision -> blocked client-side
  fields.vendorUrl.value = `https://github.com/developing-today-vendored/chip8Archive/tree/${COMMIT_A}`;
  fields.vendorRevision.value = COMMIT_B;
  await formStub.onsubmit({ preventDefault() {} });
  assert.equal(submitted.length, 0);
  assert.match(errorEl.textContent, /Vendor commit SHA must match/i);

  // Submit orphan upstreamRevision without upstreamUrl -> blocked client-side
  fields.vendorUrl.value = `https://github.com/developing-today-vendored/chip8Archive/tree/${COMMIT_B}`;
  fields.vendorRevision.value = COMMIT_B;
  fields.upstreamUrl.value = "";
  fields.upstreamRevision.value = COMMIT_A;
  await formStub.onsubmit({ preventDefault() {} });
  assert.equal(submitted.length, 0);
  assert.match(errorEl.textContent, /Upstream source URL is required/i);

  // Submit mismatched GitHub upstreamUrl commit SHA vs upstreamRevision -> blocked client-side
  fields.upstreamUrl.value = `https://github.com/JohnEarnest/chip8Archive/tree/${COMMIT_B}`;
  fields.upstreamRevision.value = COMMIT_A;
  await formStub.onsubmit({ preventDefault() {} });
  assert.equal(submitted.length, 0);
  assert.match(errorEl.textContent, /Upstream commit SHA must match/i);

  // Provide matching upstreamUrl + vendorUrl + revisions -> submits clean cartridge payload
  fields.upstreamUrl.value = `https://github.com/JohnEarnest/chip8Archive/tree/${COMMIT_A}`;
  fields.upstreamRevision.value = COMMIT_A;
  fields.vendorUrl.value = `https://github.com/developing-today-vendored/chip8Archive/tree/${COMMIT_B}`;
  fields.vendorRevision.value = COMMIT_B;
  await formStub.onsubmit({ preventDefault() {} });
  assert.equal(submitted.length, 1);
  assert.equal(submitted[0].op, "publish");
  assert.equal(submitted[0].listing.kind, "cartridge");
  assert.equal(submitted[0].listing.systemId, "chip8");
  assert.equal(submitted[0].listing.profileId, defaultRegistry.get("chip8").profileId);
  assert.equal(submitted[0].listing.spdx, "CC0-1.0");
  assert.equal(submitted[0].listing.licenseState, "declared");
  assert.equal(submitted[0].listing.upstreamRevision, COMMIT_A);
  assert.equal(submitted[0].listing.vendorRevision, COMMIT_B);
  assert.equal(submitted[0].listing.cartridgeSha256, computedSha);
});

test("oracle: bindReleasePreview invokes optional onInspect callback with sha256", async () => {
  const input = new EventTarget();
  const preview = { textContent: "" };
  let inspected = null;
  const onChange = bindReleasePreview(
    input,
    preview,
    async () => ({ summary: "demo.ch8 (4 B)", sha256: SHA256_A }),
    info => { inspected = info; },
  );
  input.files = [{ name: "demo.ch8", size: 4 }];
  await onChange();
  assert.equal(inspected?.sha256, SHA256_A);
});

test("oracle: publish with sourceFiles + licenseFiles + repo/commit compiles and emits provenance graph without base64", async t => {
  const db = catalogDb();
  t.after(() => db.close());
  const actor = await storeActor("issuer/bob", "bob@example.org", "owner@example.org", "bob@example.org");

  const mitText = "MIT License\nPermission is hereby granted, free of charge.\n";
  const res = await storeResponse(
    postJson({
      op: "publish",
      sourceFiles: [{ path: "main.8o", content: "start:\n  CLS\n  LD V0, 0x05\n  JP start\n" }],
      licenseFiles: [{ filename: "LICENSE-MIT", content: mitText, spdxId: "MIT" }],
      repo: "developing-today/code",
      dtRepo: "https://git.security.cab/developing-today/code.git",
      commit: COMMIT_A,
      listing: validCartridgeListing({
        namespace: actor.id,
        name: "Compiled Chip8",
        title: "Compiled Chip8",
        systemId: "chip8",
        spdx: "MIT",
        cartridgeSha256: "",
        upstreamUrl: "",
        upstreamRevision: "",
      }),
    }),
    db,
    actor,
  );
  assert.equal(res.status, 200);
  const body = await res.json();
  assert.ok(body.id);
  assert.equal(body.launch, `/try/system/chip8/?cart=compiled-chip8&appId=${encodeURIComponent(body.id)}`);
  assert.ok(body.provenance);
  assert.equal(body.provenance.graphPersisted, false);
  assert.ok(body.provenance.graphIds.artifactId);
  assert.ok(body.provenance.graphIds.sourceId);
  assert.ok(body.provenance.graphIds.buildId);
  assert.equal(body.provenance.graphIds.licenseFileIds.length, 1);
  assert.ok(body.provenance.graphIds.spdxIds.MIT);
  assert.ok(body.provenance.graphIds.repoId);
  assert.ok(body.provenance.graphIds.githubRepoId);
  assert.ok(body.provenance.graphIds.dtRepoId);
  assert.ok(body.provenance.graphIds.commitId);
});

test("oracle: store/publish.mjs .pub-compile-btn calls compile_source and submits compiled artifact with provenance", async t => {
  const makeEl = (tag, extra = {}) => ({
    tagName: tag.toUpperCase(),
    className: "",
    textContent: "",
    innerHTML: "",
    value: "",
    valueAsNumber: NaN,
    disabled: false,
    required: false,
    hidden: false,
    readOnly: false,
    files: [],
    children: [],
    parentElement: { hidden: false },
    attributes: new Map(),
    setAttribute(k, v) { this.attributes.set(k, String(v)); },
    removeAttribute(k) { this.attributes.delete(k); },
    getAttribute(k) { return this.attributes.get(k) ?? null; },
    append(...xs) { this.children.push(...xs); },
    replaceChildren(...xs) { this.children = [...xs]; },
    add(o) { this.children.push(o); },
    closest() { return null; },
    remove() {},
    focus() {},
    addEventListener() {},
    ...extra,
  });

  const fieldNames = [
    "namespace", "kind", "name", "title", "version", "primaryGenre", "genres",
    "description", "release", "launch", "platforms", "required", "optional",
    "degraded", "audience", "topology", "shards", "capacity", "tickRate",
    "serverFps", "minFps", "recommendedFps", "image", "video",
    "systemId", "profileId", "spdx", "licenseState",
    "upstreamUrl", "upstreamRevision", "vendorUrl", "vendorRevision", "cartridgeSha256",
    "sourceFiles", "sourceEntry", "licenseFiles", "provenanceSpdx",
    "repoFullName", "repoUrl", "dtRepoUrl", "commitSha",
  ];
  const fields = Object.fromEntries(fieldNames.map(n => [n, makeEl("input", { name: n })]));
  fields.kind.value = "cartridge";
  fields.topology.value = "local";
  fields.shards.value = "2";
  fields.shards.valueAsNumber = 2;
  fields.licenseState.value = "declared";

  const compileBtn = makeEl("button");
  const compileStatus = makeEl("small");
  const errorEl = makeEl("p");
  const submitEl = makeEl("button", { textContent: "Publish release" });
  const formStub = makeEl("form", {
    elements: Object.assign(Object.values(fields), {
      namedItem: name => fields[name] ?? null,
    }),
    querySelector: sel => ({
      ".pub-cartridge": makeEl("fieldset"),
      "#pub-spdx-list": makeEl("datalist"),
      ".pub-role": makeEl("p"),
      ".pub-error": errorEl,
      ".pub-preview": makeEl("small"),
      ".pub-limit": makeEl("small"),
      ".pub-compile-btn": compileBtn,
      ".pub-compile-status": compileStatus,
      '[type="submit"]': submitEl,
      ".pub-pages": makeEl("div"),
      ".pub-add": makeEl("button"),
      "h2": makeEl("h2"),
    }[sel] ?? makeEl("div")),
  });

  const prevDoc = globalThis.document;
  const prevOption = globalThis.Option;
  globalThis.document = { createElement: tag => (tag === "form" ? formStub : makeEl(tag)) };
  globalThis.Option = function FakeOption(text = "", value = text) {
    return makeEl("option", { textContent: String(text), value: String(value) });
  };
  t.after(() => {
    if (prevDoc === undefined) delete globalThis.document;
    else globalThis.document = prevDoc;
    if (prevOption === undefined) delete globalThis.Option;
    else globalThis.Option = prevOption;
  });

  const apiCalls = [];
  const submitted = [];
  const compiledBytes = new Uint8Array([0x00, 0xe0, 0x12, 0x00]);
  const compiledSha = sha256Hex(compiledBytes);
  const compiledBase64 = Buffer.from(compiledBytes).toString("base64");

  publishForm(
    makeEl("div"),
    { actor: { id: "u-bob" }, namespaces: ["u-bob"], listings: [], maxPackageBytes: 1048576 },
    async cmd => { submitted.push(cmd); return { id: "cart-src-1" }; },
    null,
    async req => {
      apiCalls.push(req);
      return {
        ok: true,
        status: "compiled",
        artifactBase64: compiledBase64,
        artifactSha256: compiledSha,
        artifactFilename: "main.ch8",
        artifactSize: compiledBytes.byteLength,
        graphIds: { artifactId: "content/raw-blake3-256." + "1".repeat(64) },
      };
    },
  );

  assert.match(formStub.innerHTML, /class="pub-provenance"/);
  assert.match(formStub.innerHTML, /class="pub-compile-btn"/);

  const srcBytes = new TextEncoder().encode("CLS\n");
  const licBytes = new TextEncoder().encode("MIT License\n");
  fields.systemId.value = "chip8";
  fields.systemId.onchange();
  fields.spdx.value = "MIT";
  fields.repoFullName.value = "developing-today/code";
  fields.dtRepoUrl.value = "https://git.security.cab/developing-today/code.git";
  fields.commitSha.value = COMMIT_A;
  fields.sourceFiles.files = [{ name: "main.8o", size: srcBytes.byteLength, arrayBuffer: async () => srcBytes.buffer }];
  fields.licenseFiles.files = [{ name: "LICENSE-MIT", size: licBytes.byteLength, arrayBuffer: async () => licBytes.buffer }];

  await compileBtn.onclick();
  assert.equal(apiCalls.length, 1);
  assert.equal(apiCalls[0].op, "compile_source");
  assert.equal(apiCalls[0].targetKind, "cartridge");
  assert.equal(apiCalls[0].systemId, "chip8");
  assert.equal(fields.cartridgeSha256.value, compiledSha);
  assert.match(compileStatus.textContent, /Compiled main\.ch8/);

  // Submit without choosing a manual binary file in fields.release
  fields.namespace.value = "u-bob";
  fields.name.value = "Compiled UI Cart";
  fields.version.value = "1.0.0";
  fields.primaryGenre.value = "arcade";
  fields.description.value = "Compiled via UI button.";
  fields.platforms.value = "Web";
  await formStub.onsubmit({ preventDefault() {} });

  assert.equal(errorEl.textContent, "");
  assert.equal(submitted.length, 1);
  assert.equal(submitted[0].op, "publish");
  assert.equal(submitted[0].base64, compiledBase64);
  assert.equal(submitted[0].filename, "main.ch8");
  assert.equal(submitted[0].repo.fullName, "developing-today/code");
  assert.equal(submitted[0].dtRepo, "https://git.security.cab/developing-today/code.git");
  assert.equal(submitted[0].commit, COMMIT_A);
  assert.equal(submitted[0].licenseFiles.length, 1);
});

test("an off-page cartridge link resolves by ID even when the first window has the same slug", async () => {
  const requests = [];
  const listing = id => ({ kind:"cartridge", systemId:"chip8", id, cartridgeSlug:"same" });
  const fetchImpl = async path => {
    requests.push(path);
    return Response.json({ listings: path.endsWith("?id=last") ? [listing("last")] : [listing("first")] });
  };
  const published = await fetchPublishedCartridges("chip8", "last", fetchImpl);
  assert.deepEqual(requests, ["/try/store/api?kind=cartridge&systemId=chip8", "/try/store/api?id=last"]);
  assert.equal(mergeAndFilterCartridges({ published })[0].appId, "last");
  const refetched = await fetchPublishedCartridges("chip8", "last", async () => Response.json({listings:[]}));
  assert.ok(!refetched.some(row => row.appId === "last"));
});
