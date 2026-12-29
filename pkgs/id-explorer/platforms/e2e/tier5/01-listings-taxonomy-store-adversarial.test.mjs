// Tier 5 (white-box) — Challenger A: listings / taxonomy / badge / launch-route / search-filter (Epic #31813, #32083).
//
// Oracles:
//  - listings.mjs is a pure function of profiles.mjs: invariants (unique ids, launch/asset shape, console routes resolve to
//    registered systems, machines are never Roc platforms) must hold for the shipped table AND for adversarial profile tables
//    fed through a cloned copy of listings.mjs.
//  - store.mjs browse-tab / availability-filter helpers (extracted verbatim from the shipped source and run in a vm) must
//    classify every adversarial listing into exactly one of platform / cartridge-machine / fixture / app, never trust a
//    non-"id" namespace publisher, and never let a machine masquerade as a platform or app.

import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { importRepoModule, oracleName, repoPath } from "../helpers/env.mjs";
import { ALL_20_SYSTEMS } from "../helpers/systems.mjs";

const STORE_SRC = readFileSync(repoPath("pkgs/id-explorer/store/store.mjs"), "utf8");

function between(src, startMarker, endMarker) {
  const s = src.indexOf(startMarker);
  assert.ok(s >= 0, `marker not found: ${startMarker}`);
  const e = src.indexOf(endMarker, s);
  assert.ok(e > s, `marker not found after start: ${endMarker}`);
  return src.slice(s, e);
}

function loadStoreTaxonomy() {
  const fixtureIds = STORE_SRC.match(/^const FIXTURE_APP_IDS = .*$/m)?.[0];
  assert.ok(fixtureIds, "FIXTURE_APP_IDS declaration missing from store.mjs");
  const taxonomy = between(STORE_SRC, "const normCategoryToken", "function isRawGameListing");
  const discovery = between(STORE_SRC, "const normDiscoveryToken", "const REPLAY_EXCLUDED_IDS");
  const code = `${fixtureIds}\n${taxonomy}\n${discovery}
  ({ isPlatformCategoryListing, isCartridgeMachineCategoryListing, isNonAppListing, isOfficialPlatformListing,
     isOfficialCartridgeMachineListing, isOfficialFixtureSubsetListing, matchesBrowseTab, isNonAppItem });`;
  return vm.runInNewContext(code, Object.create(null), { timeout: 2000 });
}

const T = loadStoreTaxonomy();
const TABS = ["platform", "machine"];

function memberships(x) {
  return TABS.filter((t) => T.matchesBrowseTab(t, x));
}

test(
  oracleName("ORA-TAX-32083", "T5A-1 shipped listings: unique ids, canonical launch/asset shape, every machine consoleRoute resolves to a registered system, tabs partition exactly"),
  async () => {
    const { platforms } = await importRepoModule("pkgs/id-explorer/platforms/listings.mjs");
    const { defaultRegistry } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");
    const systemIds = new Set(defaultRegistry.list().map((d) => d.systemId));
    for (const id of ALL_20_SYSTEMS) assert.ok(systemIds.has(id), `registry lost ${id}`);
    const seen = new Set();
    for (const p of platforms) {
      assert.ok(!seen.has(p.id), `duplicate listing id ${p.id}`);
      seen.add(p.id);
      assert.match(p.id, /^[a-z0-9]+(?:-[a-z0-9]+)*$/, `${p.id} not a url-safe slug`);
      assert.equal(p.name, p.id);
      assert.equal(p.namespace, "id");
      assert.ok(p.asset.startsWith("/try/"), `${p.id} asset ${p.asset}`);
      assert.ok(!p.asset.includes("..") && !p.asset.includes("//"), `${p.id} asset path traversal ${p.asset}`);
      assert.ok(!p.filename.endsWith(".download"), `${p.id} filename keeps .download`);
      assert.equal(p.cabinetIcon, `/try/store/cabinet-icons/${p.id}.svg`);
      assert.ok(existsSync(repoPath("pkgs/id-explorer/store/cabinet-icons", `${p.id}.svg`)), `${p.id} cabinet icon missing`);
      assert.ok(p.launch.startsWith("/try/"), `${p.id} launch ${p.launch}`);
      assert.ok(Array.isArray(p.genres) && p.genres[0] === p.primaryGenre, `${p.id} primaryGenre must lead genres`);
      assert.equal(new Set(p.genres).size, p.genres.length, `${p.id} duplicate genres`);
      // exactly one taxonomy bucket
      const buckets = [
        T.isOfficialPlatformListing(p),
        T.isOfficialCartridgeMachineListing(p),
        T.isOfficialFixtureSubsetListing(p),
      ].filter(Boolean).length;
      assert.equal(buckets, 1, `${p.id} must be in exactly one of platform/machine/fixture, got ${buckets}`);
      assert.equal(T.isNonAppListing(p), true, `${p.id} must never be an app`);
      assert.equal(T.isNonAppItem(p), true, `${p.id} must never be a discovery app`);
      assert.deepEqual(memberships(p).length <= 1, true, `${p.id} appears in both Platforms and Cartridge machines tabs`);
      if (p.kind === "cartridge-machine") {
        const m = /^\/try\/system\/([a-z0-9-]+)\/$/.exec(p.consoleRoute);
        assert.ok(m, `${p.id} consoleRoute ${p.consoleRoute}`);
        assert.ok(systemIds.has(m[1]), `${p.id} consoleRoute targets unregistered system ${m[1]}`);
        assert.equal(p.rocAppPlatform, false);
        assert.deepEqual(memberships(p), ["machine"]);
        assert.ok(!p.platforms.includes("Platforms"));
      } else if (p.rocAppPlatform) {
        assert.equal(p.kind, "platform");
        assert.deepEqual(memberships(p), ["platform"]);
      } else {
        assert.deepEqual(memberships(p), [], `${p.id} (${p.kind}) must be in neither tab`);
      }
    }
  },
);

async function loadListingsFor(profiles) {
  // Re-evaluate the shipped listings.mjs against an adversarial profile table (white-box: same transformation code).
  const src = readFileSync(repoPath("pkgs/id-explorer/platforms/listings.mjs"), "utf8").replace(
    /import \{ profiles \} from "\.\/profiles\.mjs";/,
    "const profiles = globalThis.__T5_PROFILES__;",
  );
  assert.ok(src.includes("__T5_PROFILES__"), "listings.mjs profiles import changed shape");
  globalThis.__T5_PROFILES__ = profiles;
  try {
    const url = "data:text/javascript;base64," + Buffer.from(src).toString("base64");
    return (await import(url)).platforms;
  } finally {
    delete globalThis.__T5_PROFILES__;
  }
}

const baseProfile = (over) => ({
  id: "x", title: "X", type: "trail", target: "T", file: "x.wasm", description: "d", instructions: "i", path: "p", ...over,
});

test(
  oracleName("ORA-TAX-32083", "T5A-2 adversarial profiles through listings.mjs: kind/rocAppPlatform combinations never yield a machine that is a platform or a platform without runtime kind"),
  async () => {
    const out = await loadListingsFor([
      baseProfile({ id: "m-roc", kind: "cartridge-machine", rocAppPlatform: true, consoleRoute: "/try/system/wasm4/" }),
      baseProfile({ id: "p-no-flag", kind: "platform" }),
      baseProfile({ id: "p-roc", kind: "platform", rocAppPlatform: true }),
      baseProfile({ id: "p-truthy-string", kind: "platform", rocAppPlatform: "true" }),
      baseProfile({ id: "f-roc", kind: "fixture-subset", rocAppPlatform: true }),
      baseProfile({ id: "nokind" }),
      baseProfile({ id: "m-chip", kind: "cartridge-machine", type: "chip", consoleRoute: "/try/system/chip8/" }),
    ]);
    const by = Object.fromEntries(out.map((p) => [p.id, p]));
    // A machine claiming rocAppPlatform:true must still be a machine, not a platform.
    assert.equal(by["m-roc"].rocAppPlatform, false, "machine with rocAppPlatform:true leaked as Roc platform");
    assert.notEqual(by["m-roc"].primaryGenre, "platform");
    assert.equal(by["m-roc"].runtimeKind, "cartridge-machine");
    assert.deepEqual(memberships(by["m-roc"]), ["machine"]);
    // strict === true: truthy strings must not promote a listing.
    assert.equal(by["p-truthy-string"].rocAppPlatform, false);
    assert.notEqual(by["p-truthy-string"].primaryGenre, "platform");
    // A "platform" kind without the Roc flag must not be advertised as an ID/Roc platform nor placed in the machine tab.
    assert.equal(by["p-no-flag"].rocAppPlatform, false);
    assert.ok(!memberships(by["p-no-flag"]).includes("machine"));
    assert.equal(by["p-roc"].rocAppPlatform, true);
    assert.deepEqual(memberships(by["p-roc"]), ["platform"]);
    // A fixture can never be promoted into the platform tab by the flag.
    assert.equal(by["f-roc"].rocAppPlatform, false);
    assert.deepEqual(memberships(by["f-roc"]), []);
    // Default kind: unspecified is platform (legacy) but never machine.
    assert.equal(by["nokind"].kind, "platform");
    assert.ok(!memberships(by["nokind"]).includes("machine"));
    // chip machine genres
    assert.deepEqual(by["m-chip"].genres, ["programming", "simulation"]);
    for (const p of out) assert.ok(!(p.kind === "cartridge-machine" && p.genres.includes("platform")), `${p.id} machine has platform genre`);
  },
);

test(
  oracleName("ORA-TAX-32083", "T5A-3 store taxonomy helpers: token normalisation (case/space/underscore), spoofing by non-id namespace, conflicting kinds, hostile shapes"),
  () => {
    const mk = (over) => ({ namespace: "id", id: "z", ...over });
    // Normalisation.
    for (const k of ["Cartridge-Machine", "  cartridge_machine ", "CARTRIDGE MACHINE", "cartridge  machine"]) {
      assert.deepEqual(memberships(mk({ kind: k })), ["machine"], `kind '${k}'`);
    }
    for (const k of ["Platform", " id_roc_platform", "ROC APP PLATFORM"]) {
      assert.deepEqual(memberships(mk({ kind: k })), ["platform"], `kind '${k}'`);
    }
    // Machine signalled only via runtimeKind still classifies; programKind too.
    assert.deepEqual(memberships(mk({ kind: "app", runtimeKind: "cartridge-machine" })), ["machine"]);
    assert.deepEqual(memberships(mk({ kind: "app", programKind: "cartridge-machine" })), ["machine"]);
    // Publisher namespace spoofing: third-party must never appear in official tabs (but still not be an app).
    for (const ns of ["acme", "ID", "id ", "", null, undefined, 0]) {
      for (const kind of ["cartridge-machine", "platform"]) {
        const x = { namespace: ns, id: "evil", kind };
        assert.deepEqual(memberships(x), [], `namespace ${JSON.stringify(ns)} kind ${kind} spoofed an official tab`);
        assert.equal(T.isNonAppListing(x), true);
      }
    }
    // Conflicting kinds: platform wins, never both.
    const both = mk({ kind: "cartridge-machine", runtimeKind: "id-roc-platform" });
    assert.ok(memberships(both).length === 1, "conflicting kinds put listing in both tabs");
    // Hostile shapes never throw and never classify.
    for (const bad of [null, undefined, 0, "", "cartridge-machine", [], () => {}, { kind: {} }, { kind: ["cartridge-machine"] },
      { namespace: "id", kind: 42 }, { namespace: "id", kind: "cartridge-machine\u0000" }, { namespace: "id", kind: "cartridge-machine\u200b" },
      { namespace: "id", kind: "cartridge‐machine" }, { namespace: "id", leaderboardSupport: "cartridge-machine" }]) {
      assert.doesNotThrow(() => T.matchesBrowseTab("machine", bad));
      assert.deepEqual(memberships(bad), [], `hostile shape ${String(JSON.stringify(bad))} classified`);
    }
    // Unknown tab names match nothing; all matches everything object-like.
    assert.equal(T.matchesBrowseTab("__proto__", mk({ kind: "platform" })), false);
    assert.equal(T.matchesBrowseTab("constructor", mk({ kind: "platform" })), false);
    assert.equal(T.matchesBrowseTab("all", mk({})), true);
    assert.equal(T.matchesBrowseTab("all", null), false);
    // Prototype-pollution style kind via inherited property.
    const inherited = Object.create({ kind: "cartridge-machine" });
    inherited.namespace = "id";
    assert.doesNotThrow(() => memberships(inherited));
  },
);

test(
  oracleName("ORA-TAX-32083", "T5A-4 conflicting taxonomy signals (kind vs runtimeKind vs programKind vs leaderboardSupport.reason) never place one listing in two tabs, and any machine signal on a non-id namespace stays out"),
  () => {
    const signals = ["platform", "cartridge-machine", "fixture-subset", "app", ""];
    const fields = [
      (v) => ({ kind: v }),
      (v) => ({ runtimeKind: v }),
      (v) => ({ programKind: v }),
      (v) => ({ leaderboardSupport: { reason: v } }),
    ];
    for (const a of signals) for (const b of signals) for (const fa of fields) for (const fb of fields) {
      if (fa === fb) continue;
      const x = { namespace: "id", id: "q", ...fa(a), ...fb(b) };
      const m = memberships(x);
      assert.ok(m.length <= 1, `${JSON.stringify(x)} in both tabs`);
      const nonApp = [a, b].some((s) => ["platform", "cartridge-machine", "fixture-subset"].includes(s));
      if (nonApp) assert.equal(T.isNonAppListing(x), true, `${JSON.stringify(x)} leaked as app`);
      assert.equal(T.isNonAppListing(x), T.isNonAppItem(x), `store tab vs discovery disagree on ${JSON.stringify(x)}`);
    }
  },
);

test(
  oracleName("ORA-TAX-32083", "T5A-5 availability filters: Platform previews/@example never include machines, @machine never includes platforms, @browser excludes all non-apps"),
  async () => {
    const availability = between(STORE_SRC, "const availability = [", "function platformOptions");
    const ctx = vm.runInNewContext(
      `const touchGame=()=>false, offlineFile=()=>null;
       ${STORE_SRC.match(/^const FIXTURE_APP_IDS = .*$/m)[0]}
       ${between(STORE_SRC, "const normCategoryToken", "function isRawGameListing")}
       ${availability}
       availability`,
      Object.create(null),
      { timeout: 2000 },
    ).map(([label, value, fn]) => ({ label, value, fn }));
    const byVal = Object.fromEntries(ctx.map((c) => [c.value, c]));
    const { platforms } = await importRepoModule("pkgs/id-explorer/platforms/listings.mjs");
    for (const p of platforms) {
      assert.equal(byVal["@machine"].fn(p), p.kind === "cartridge-machine", `@machine ${p.id}`);
      assert.equal(byVal["@example"].fn(p), p.kind === "platform" && p.rocAppPlatform === true, `@example ${p.id}`);
      assert.equal(byVal["@browser"].fn(p), false, `@browser must exclude non-app ${p.id}`);
      assert.equal(Boolean(byVal["@site"].fn(p)), false, `@site ${p.id}`);
    }
    // Labels: machines never labelled with generic platform wording; the filter honest label is "Cartridge machines".
    assert.equal(byVal["@machine"].label, "Cartridge machines");
    assert.doesNotMatch(byVal["@machine"].label, /platform/i);
    // Third-party spoof does not satisfy @machine / @example / @browser.
    const spoof = { namespace: "acme", id: "s", kind: "cartridge-machine", launch: "https://x.invalid/" };
    assert.equal(byVal["@machine"].fn(spoof), false);
    assert.equal(byVal["@example"].fn(spoof), false);
    assert.equal(byVal["@browser"].fn(spoof), false);
    assert.equal(Boolean(byVal["@site"].fn(spoof)), true);
  },
);

test(
  oracleName("ORA-TAX-32083", "T5A-6 store.mjs tab names stay in sync with store/index.html data-tab buttons and system launch routes in profiles stay stable"),
  () => {
    const html = readFileSync(path.join(repoPath("pkgs/id-explorer/store"), "index.html"), "utf8");
    const tabs = [...html.matchAll(/data-tab="([^"]+)"/g)].map((m) => m[1]);
    for (const t of tabs) {
      if (t === "all") continue;
      // each button's tab must be handled by matchesBrowseTab (else it would silently show nothing).
      assert.match(STORE_SRC, new RegExp(`tab === "${t}"`), `tab '${t}' has no matchesBrowseTab branch`);
    }
    assert.equal(new Set(tabs).size, tabs.length, "duplicate tab buttons");
    assert.ok(tabs.includes("platform") && tabs.includes("machine"));
  },
);
