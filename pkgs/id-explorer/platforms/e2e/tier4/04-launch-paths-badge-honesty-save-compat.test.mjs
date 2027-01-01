// Tier 4 — Real-World End-User Scenarios S08–S11 (Issue #32083 + Epic #31813):
//   S08  every one of the 25 cabinet deep links /try/system/<id>/ boots in real Chromium with an honest
//        cartridge-machine badge (never a generic "Platforms"/"Browser platform"/"Platform previews" label)
//   S09  launch paths: /try/platforms/?id=<machine> -> action link -> /try/system/<id>/, /try/super/ menu
//        links, /try/store/ Platforms vs Cartridge machines tabs, genuine Roc platforms stay platforms
//   S10  catalog honesty: every cartridge-machine listing in listings.mjs carries no generic platform badge
//   S11  backward compatibility: stable system IDs, byte-exact id:vm:v1 save keys and legacy id.vm-save/v1
//        envelopes survive a real browser localStorage reload and still validate/migrate

import assert from "node:assert/strict";
import test, { after, before } from "node:test";
import {
  getRepoRoot,
  importRepoModule,
  launchHeadlessChrome,
  oracleName,
  startStaticExplorerServer,
} from "../helpers/env.mjs";
import { ALL_SYSTEM_IDS } from "../helpers/systems.mjs";

const FORBIDDEN_GENERIC_BADGE_RE = /\b(?:browser platform|platform previews?)\b/i;
const FORBIDDEN_GENERIC_LABELS = Object.freeze(["Platforms", "Browser platform", "Platform previews"]);

// Golden, hard-coded pre-#32083 system IDs (the public contract of /try/system/<id>/ and save keys).
const LEGACY_SYSTEM_IDS = Object.freeze([
  "wasm4", "chip8", "superchip", "xochip", "tic80", "uxn", "zmachine", "glulx", "pico8", "microw8",
  "pyxel", "vircon32", "liko12", "zzt", "makecode-arcade", "lowres-nx", "nes", "gb", "gbc", "gba",
]);

// Preserve every legacy route and exercise the five later additions too.
const GOLDEN_SYSTEM_IDS = Object.freeze([
  ...LEGACY_SYSTEM_IDS, "dos", "snes", "genesis", "psx", "n64",
]);

let server = null;
let browser = null;

before(async () => {
  server = await startStaticExplorerServer(getRepoRoot());
  ({ browser } = await launchHeadlessChrome());
});

after(async () => {
  if (browser) {
    await browser.close();
    browser = null;
  }
  if (server) {
    await server.close();
    server = null;
  }
});

function newPageWithErrorCapture(context) {
  return context.newPage().then((page) => {
    const pageErrors = [];
    page.on("pageerror", (err) => pageErrors.push(err instanceof Error ? err.message : String(err)));
    return { page, pageErrors };
  });
}

test(
  oracleName(
    "ORA-TAX-32083",
    "S08 all 25 /try/system/<id>/ cabinet deep links boot ready in Chromium with honest cartridge-machine classification matching the registry and no generic platform badge",
  ),
  async () => {
    assert.deepEqual([...ALL_SYSTEM_IDS].sort(), [...GOLDEN_SYSTEM_IDS].sort(), "harness 25-system list drifted from golden IDs");
    const { defaultRegistry } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const { page, pageErrors } = await newPageWithErrorCapture(context);
    try {
      const failures = [];
      for (const systemId of GOLDEN_SYSTEM_IDS) {
        const desc = defaultRegistry.get(systemId);
        assert.ok(desc, `registry lost golden system '${systemId}'`);
        const resp = await page.goto(`${server.origin}/try/system/${systemId}/`, {
          waitUntil: "domcontentloaded",
          timeout: 20000,
        });
        if (resp.status() !== 200) {
          failures.push(`${systemId}: HTTP ${resp.status()}`);
          continue;
        }
        await page.waitForSelector('body[data-state="ready"]', { timeout: 20000 });
        const dom = await page.evaluate(() => {
          const cls = document.querySelector("#runtime-classification");
          return {
            heading: document.querySelector("#system-heading")?.textContent?.trim() || "",
            selectedId: document.querySelector("#system-select")?.value,
            currentIds: [...document.querySelectorAll('nav[data-system-switcher] a[aria-current="page"]')].map(
              (link) => link.dataset.systemId,
            ),
            runtimeKind: cls?.dataset.runtimeKind ?? null,
            rocAppPlatform: cls?.dataset.rocAppPlatform ?? null,
            tier: cls?.dataset.compatibilityTier ?? null,
            badge: document.querySelector("#classification-badge")?.textContent?.trim() || "",
            clsText: cls?.innerText || "",
            bodyText: document.body.innerText,
            switcherIds: [...document.querySelectorAll("nav[data-system-switcher] a[data-system-id]")].map(
              (a) => a.dataset.systemId,
            ),
          };
        });
        if (dom.runtimeKind !== "cartridge-machine") failures.push(`${systemId}: runtimeKind=${dom.runtimeKind}`);
        if (dom.rocAppPlatform !== "false") failures.push(`${systemId}: rocAppPlatform=${dom.rocAppPlatform}`);
        if (dom.tier !== desc.compatibility.tier) {
          failures.push(`${systemId}: tier ${dom.tier} != registry ${desc.compatibility.tier}`);
        }
        if (!/^Cartridge Machine/.test(dom.badge)) failures.push(`${systemId}: badge '${dom.badge}'`);
        if (FORBIDDEN_GENERIC_BADGE_RE.test(dom.clsText) || FORBIDDEN_GENERIC_BADGE_RE.test(dom.bodyText)) {
          failures.push(`${systemId}: generic platform label rendered`);
        }
        if (dom.heading !== desc.displayName) failures.push(`${systemId}: heading '${dom.heading}' != '${desc.displayName}'`);
        if (dom.selectedId !== systemId) failures.push(`${systemId}: selected '${dom.selectedId}'`);
        if (dom.currentIds.length !== 1 || dom.currentIds[0] !== systemId) {
          failures.push(`${systemId}: current links [${dom.currentIds.join(",")}]`);
        }
        const missing = GOLDEN_SYSTEM_IDS.filter((id) => !dom.switcherIds.includes(id));
        if (missing.length > 0) failures.push(`${systemId}: switcher missing ${missing.join(",")}`);
      }
      assert.deepEqual(failures, [], `cabinet deep-link failures:\n${failures.join("\n")}`);
      assert.deepEqual(pageErrors, [], `pageerrors: ${pageErrors.join("; ")}`);
    } finally {
      await context.close();
    }
  },
);

test(
  oracleName(
    "ORA-TAX-32083",
    "S09 launch paths: /try/platforms/?id=<machine> classification + consoleRoute -> /try/system/<id>/, /try/super/ menu links, /try/store/ tabs, and genuine Roc platforms remain platforms",
  ),
  async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const { page, pageErrors } = await newPageWithErrorCapture(context);
    try {
      const { platforms } = await importRepoModule("pkgs/id-explorer/platforms/listings.mjs");
      // 1. Machine detail pages -> console launch.
      for (const [id, systemId, heading] of [
        ["chip-8", "chip8", /CHIP-8/i],
        ["wasm-4", "wasm4", /WASM-4/i],
      ]) {
        await page.goto(`${server.origin}/try/platforms/?id=${id}`, { waitUntil: "domcontentloaded", timeout: 20000 });
        await page.waitForSelector("#classification[data-runtime-kind]", { timeout: 20000 });
        const cls = await page.$eval("#classification", (el) => ({
          kind: el.dataset.runtimeKind,
          roc: el.dataset.rocAppPlatform,
          text: el.innerText,
        }));
        assert.equal(cls.kind, "cartridge-machine", `${id} classification`);
        assert.equal(cls.roc, "false", `${id} must not be an ID/Roc app platform`);
        assert.match(cls.text, /Not an ID\/Roc app platform/);
        assert.doesNotMatch(await page.innerText("body"), FORBIDDEN_GENERIC_BADGE_RE, `${id} detail page badge honesty`);
        // The static harness server ships no compiled preview wasm, so platform.mjs never renders the
        // "#actions" console link here (Tier 3 clicks it under the unified server). Launch via the
        // listing's consoleRoute, the exact value platform.mjs uses for that link, plus the shared fixture.
        const listing = platforms.find((p) => p.id === id);
        assert.equal(listing.consoleRoute, `/try/system/${systemId}/`, `${id} console launch route`);
        await page.goto(`${server.origin}${listing.consoleRoute}`, { waitUntil: "domcontentloaded", timeout: 20000 });
        await page.waitForSelector('body[data-state="ready"]', { timeout: 20000 });
        assert.match(await page.textContent("#system-heading"), heading);
      }

      // 2. Genuine Roc platform stays a platform (negative control for over-reclassification).
      await page.goto(`${server.origin}/try/platforms/?id=roc-world`, { waitUntil: "domcontentloaded", timeout: 20000 });
      await page.waitForSelector("#classification[data-runtime-kind]", { timeout: 20000 });
      assert.equal(await page.$eval("#classification", (el) => el.dataset.runtimeKind), "id-roc-platform");
      assert.equal(await page.$eval("#classification", (el) => el.dataset.rocAppPlatform), "true");

      // 3. /try/super/ menu exposes real launch links to consoles and the store.
      await page.goto(`${server.origin}/try/super/`, { waitUntil: "domcontentloaded", timeout: 20000 });
      await page.waitForSelector("canvas#world", { timeout: 20000 });
      await page.click("button#menu");
      await page.waitForSelector("dialog#panel[open]", { timeout: 10000 });
      await page.waitForSelector('dialog#panel a[href="/try/system/wasm4/"]', { timeout: 10000 });
      await page.waitForSelector('dialog#panel a[href="/try/store/"]', { timeout: 10000 });
      await Promise.all([
        page.waitForURL("**/try/system/wasm4/", { timeout: 20000 }),
        page.click('dialog#panel a[href="/try/system/wasm4/"]'),
      ]);
      await page.waitForSelector('body[data-state="ready"]', { timeout: 20000 });

      // 4. /try/store/ shell keeps Platforms and Cartridge machines as distinct, separately labelled tabs
      //    and offers no generic "Browser platform"/"Platform previews" wording.
      const resp = await page.goto(`${server.origin}/try/store/`, { waitUntil: "domcontentloaded", timeout: 20000 });
      assert.equal(resp.status(), 200);
      await page.waitForSelector('button[data-tab="platform"]', { timeout: 10000 });
      await page.waitForSelector('button[data-tab="machine"]', { timeout: 10000 });
      const tabs = await page.$$eval("button[data-tab]", (els) =>
        els.map((e) => ({ tab: e.dataset.tab, label: e.textContent.trim() })),
      );
      assert.equal(tabs.find((t) => t.tab === "platform")?.label, "Platforms");
      assert.equal(tabs.find((t) => t.tab === "machine")?.label, "Cartridge machines");
      assert.doesNotMatch(await page.innerText("body"), FORBIDDEN_GENERIC_BADGE_RE);

      assert.deepEqual(pageErrors, [], `pageerrors: ${pageErrors.join("; ")}`);
    } finally {
      await context.close();
    }
  },
);

test(
  oracleName(
    "ORA-TAX-32083",
    "S10 every cartridge-machine catalog listing carries machine classification and none carries a generic Platforms / Browser platform / Platform previews badge",
  ),
  async () => {
    const { platforms } = await importRepoModule("pkgs/id-explorer/platforms/listings.mjs");
    const machines = platforms.filter((p) => p.kind === "cartridge-machine");
    assert.deepEqual(machines.map((p) => p.id).sort(), ["chip-8", "wasm-4"], "cartridge machine listings");
    for (const m of machines) {
      assert.equal(m.rocAppPlatform, false, `${m.id}.rocAppPlatform`);
      assert.equal(m.runtimeKind, "cartridge-machine", `${m.id}.runtimeKind`);
      assert.notEqual(m.primaryGenre, "platform", `${m.id}.primaryGenre must not be 'platform'`);
      assert.ok(!m.genres.includes("platform"), `${m.id}.genres must not include 'platform'`);
      assert.ok(m.consoleRoute?.startsWith("/try/system/"), `${m.id} lacks console launch route`);
      for (const field of ["title", "description", "compatibilityScope", "audience", "compatibilityTier", "kind"]) {
        const v = String(m[field] ?? "");
        assert.doesNotMatch(v, FORBIDDEN_GENERIC_BADGE_RE, `${m.id}.${field}='${v}'`);
        assert.ok(!FORBIDDEN_GENERIC_LABELS.includes(v), `${m.id}.${field} is a generic label '${v}'`);
      }
      for (const label of [...m.genres, ...m.platforms]) {
        assert.ok(!FORBIDDEN_GENERIC_LABELS.includes(label), `${m.id} carries generic badge '${label}'`);
      }
    }
    // Negative control: genuine Roc platforms keep the 'platform' genre.
    const rocWorld = platforms.find((p) => p.id === "roc-world");
    assert.equal(rocWorld.rocAppPlatform, true);
    assert.equal(rocWorld.primaryGenre, "platform");
  },
);

test(
  oracleName(
    "ORA-SAV-CONTRACT4",
    "S11 stable system IDs and byte-exact id:vm:v1 save keys; legacy id.vm-save/v1 envelopes persist across a real browser reload and still validate and migrate",
  ),
  async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const { page, pageErrors } = await newPageWithErrorCapture(context);
    try {
      await page.goto(`${server.origin}/try/system/wasm4/`, { waitUntil: "domcontentloaded", timeout: 20000 });
      await page.waitForSelector('body[data-state="ready"]', { timeout: 20000 });
      const sha = "ab".repeat(32);
      const report = await page.evaluate(async (args) => {
        const env = await import("/try/platforms/save-envelope.mjs");
        const reg = await import("/try/platforms/system-registry.mjs");
        const ids = reg.defaultRegistry.list().map((d) => d.systemId);
        const keys = reg.defaultRegistry
          .list()
          .map((d) => [d.systemId, env.buildSaveKey(d.systemId, d.profileId, args.sha)]);
        const legacy = {
          schema: "id.vm-save/v1",
          systemId: "wasm4",
          profileId: "wasm4-v1",
          cartId: "legacy-cart",
          sha256: args.sha,
          stateVersion: 0,
          payload: { score: 7 },
        };
        const key = env.buildSaveKey("wasm4", "wasm4-v1", args.sha);
        localStorage.setItem(key, JSON.stringify(legacy));
        return { ids, keys, schema: env.SAVE_SCHEMA, key };
      }, { sha });
      assert.equal(report.schema, "id.vm-save/v1");
      for (const id of GOLDEN_SYSTEM_IDS) assert.ok(report.ids.includes(id), `registry lost system id '${id}'`);
      for (const [systemId, key] of report.keys) {
        const prof = key.split(":")[4];
        assert.equal(key, `id:vm:v1:${systemId}:${prof}:${sha}`, `save key shape for ${systemId}`);
      }
      assert.equal(report.key, `id:vm:v1:wasm4:wasm4-v1:${sha}`, "golden wasm4 save key");

      await page.reload({ waitUntil: "domcontentloaded" });
      await page.waitForSelector('body[data-state="ready"]', { timeout: 20000 });
      const after = await page.evaluate(async (args) => {
        const env = await import("/try/platforms/save-envelope.mjs");
        const raw = localStorage.getItem(env.buildSaveKey("wasm4", "wasm4-v1", args.sha));
        const parsed = JSON.parse(raw);
        const valid = env.validateSaveEnvelope(parsed, { systemId: "wasm4", profileId: "wasm4-v1", sha256: args.sha });
        const wrongSystem = env.validateSaveEnvelope(parsed, { systemId: "nes" });
        const migrated = env.migrateSaveEnvelope(parsed, {
          currentVersion: 1,
          migrations: { 0: (e) => ({ ...e, stateVersion: 1, payload: { ...e.payload, migrated: true } }) },
        });
        return {
          validOk: valid.ok,
          wrongOk: wrongSystem.ok,
          migratedOk: migrated.ok,
          migratedVersion: migrated.value?.stateVersion,
          migratedScore: migrated.value?.payload?.score,
          inputVersionAfter: parsed.stateVersion,
        };
      }, { sha });
      assert.equal(after.validOk, true, "legacy v1 envelope must validate after reload");
      assert.equal(after.wrongOk, false, "legacy save must not validate for another system (isolation)");
      assert.equal(after.migratedOk, true, "legacy stateVersion 0 save must migrate");
      assert.equal(after.migratedVersion, 1);
      assert.equal(after.migratedScore, 7, "migration must preserve legacy payload");
      assert.equal(after.inputVersionAfter, 0, "migration must be pure");
      assert.deepEqual(pageErrors, [], `pageerrors: ${pageErrors.join("; ")}`);
    } finally {
      await context.close();
    }
  },
);
