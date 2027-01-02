import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  discoverApp,
  discoverCatalog,
  hydrateCartridgeListing,
  manifest,
  storeActor,
  storeResponse,
} from "../src/store.mjs";
import rocValidatorsManifest from "../src/roc-validators-manifest.json" with { type: "json" };
import { catalogDb } from "./catalog-db.mjs";

const here = fileURLToPath(new URL(".", import.meta.url));
const repoRoot = resolve(here, "../../..");

const COMMIT_PINNED_DT_TREE_RE =
  /^https:\/\/github\.com\/developing-today\/code\/tree\/([0-9a-f]{40})\/(.+)$/;
const COMMIT_PINNED_DT_BLOB_RE =
  /^https:\/\/github\.com\/developing-today\/code\/blob\/([0-9a-f]{40})\/(.+)$/;
const MUTABLE_REF_RE = /\/(?:tree|blob)\/(?:main|master)(?:\/|$|[?#])|\/refs\/(?:heads|tags)\//i;

test("oracle: 100% of /try/store/api listings have non-empty license, author, copyright, and 40-hex commit-pinned sourceUrl & licenseUrl whose repo paths exist on disk (Round 7 G3 + Round 8 F13/B2)", async t => {
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/subject", "owner@example.org", "owner@example.org");
  const res = await storeResponse(new Request("https://id.test/try/store/api"), db, actor);
  assert.equal(res.status, 200);
  const { listings } = await res.json();

  assert.ok(Array.isArray(listings) && listings.length >= 424, `Expected >=424 listings, got ${listings?.length}`);

  const missingLicense = [];
  const missingSourceUrl = [];
  const badSourceUrl = [];
  const missingOnDisk = [];
  const missingLicenseUrl = [];
  const badLicenseUrl = [];
  const missingLicenseFileOnDisk = [];

  for (const item of listings) {
    if (typeof item.license !== "string" || !item.license.trim()) {
      missingLicense.push(item.id);
    }
    if (typeof item.author !== "string" || !item.author.trim()) {
      missingLicense.push(`${item.id}(author)`);
    }
    if (typeof item.copyright !== "string" || !item.copyright.trim()) {
      missingLicense.push(`${item.id}(copyright)`);
    }
    if (typeof item.sourceUrl !== "string" || !item.sourceUrl.trim()) {
      missingSourceUrl.push(item.id);
    } else {
      const match = COMMIT_PINNED_DT_TREE_RE.exec(item.sourceUrl);
      if (!match) {
        badSourceUrl.push(`${item.id}: ${item.sourceUrl}`);
      } else {
        const repoRelPath = match[2];
        const absPath = resolve(repoRoot, repoRelPath);
        if (!existsSync(absPath)) {
          missingOnDisk.push(`${item.id}: ${repoRelPath}`);
        }
      }
    }
    if (typeof item.licenseUrl !== "string" || !item.licenseUrl.trim()) {
      missingLicenseUrl.push(item.id);
    } else {
      const licMatch = COMMIT_PINNED_DT_BLOB_RE.exec(item.licenseUrl);
      if (!licMatch || MUTABLE_REF_RE.test(item.licenseUrl)) {
        badLicenseUrl.push(`${item.id}: ${item.licenseUrl}`);
      } else {
        const licRelPath = licMatch[2];
        if (!existsSync(resolve(repoRoot, licRelPath))) {
          missingLicenseFileOnDisk.push(`${item.id}: ${licRelPath}`);
        }
      }
    }
  }

  assert.deepEqual(missingLicense, [], `Listings missing license/author/copyright: ${missingLicense.join(", ")}`);
  assert.deepEqual(missingSourceUrl, [], `Listings missing sourceUrl: ${missingSourceUrl.join(", ")}`);
  assert.deepEqual(badSourceUrl, [], `Listings with non-40-hex commit-pinned sourceUrl: ${badSourceUrl.join(", ")}`);
  assert.deepEqual(missingOnDisk, [], `Listings whose sourceUrl repo path does not exist on disk: ${missingOnDisk.join(", ")}`);
  assert.deepEqual(missingLicenseUrl, [], `Listings missing licenseUrl: ${missingLicenseUrl.join(", ")}`);
  assert.deepEqual(badLicenseUrl, [], `Listings with unpinned/invalid licenseUrl: ${badLicenseUrl.join(", ")}`);
  assert.deepEqual(missingLicenseFileOnDisk, [], `Listings whose licenseUrl file does not exist on disk: ${missingLicenseFileOnDisk.join(", ")}`);

  // Spot-check the 12 web-native/platform seeds and everyday-tool seeds explicitly
  const byId = new Map(listings.map(x => [x.id, x]));
  for (const id of [
    "flight", "warehouse-sim", "crew-calls", "signal-loom", "table-workshop",
    "peers", "graph", "summit-circuit", "powder-gates", "windward", "skyline-roll",
    "web-wasm", "bill-split", "trip-cost", "garden", "driftline", "super", "chip-8", "wasm-4",
  ]) {
    const item = byId.get(id);
    assert.ok(item, `Expected seed listing "${id}" in /try/store/api`);
    assert.ok(item.license && item.license.trim(), `${id} must have license`);
    assert.match(item.sourceUrl, COMMIT_PINNED_DT_TREE_RE, `${id} must have 40-hex commit-pinned sourceUrl`);
    assert.match(item.licenseUrl, COMMIT_PINNED_DT_BLOB_RE, `${id} must have 40-hex commit-pinned licenseUrl`);
    assert.doesNotMatch(item.licenseUrl, MUTABLE_REF_RE, `${id} licenseUrl must not use a mutable ref`);
  }
});

test("oracle: 100% of visible seeds from discoverCatalog({ includeFixtures: false }) carry a 40-char commit-SHA-pinned licenseUrl (Round 8 F13/B2)", () => {
  const catalog = discoverCatalog({ includeFixtures: false });
  assert.ok(Array.isArray(catalog.apps) && catalog.apps.length >= 424, `Expected >=424 visible seeds, got ${catalog.apps?.length}`);

  const bad = [];
  for (const app of catalog.apps) {
    if (typeof app.licenseUrl !== "string" || !COMMIT_PINNED_DT_BLOB_RE.test(app.licenseUrl) || MUTABLE_REF_RE.test(app.licenseUrl)) {
      bad.push(`${app.id}: ${JSON.stringify(app.licenseUrl)}`);
    }
  }
  assert.deepEqual(bad, [], `discoverCatalog visible seeds missing/unpinned licenseUrl (${bad.length}/${catalog.apps.length}): ${bad.slice(0, 10).join("; ")}`);
});

test("oracle: hydrateCartridgeListing preserves/derives commit-pinned licenseUrl and rejects unsafe or unpinned URLs (Round 8 F13/B2)", () => {
  const sha = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
  const pinnedLicenseUrl = `https://github.com/indie-org/cool-cart/blob/${sha}/LICENSE-MIT`;

  // 1. Preserves explicit valid commit-pinned licenseUrl
  const direct = hydrateCartridgeListing({
    id: "cart-1",
    kind: "cartridge",
    systemId: "gba",
    name: "Cool Cart",
    licenseUrl: pinnedLicenseUrl,
  });
  assert.equal(direct.licenseUrl, pinnedLicenseUrl);

  // 2. Derives commit-pinned licenseUrl from licenseFiles + sourceUrl
  const fromFiles = hydrateCartridgeListing({
    id: "cart-2",
    kind: "cartridge",
    systemId: "nes",
    name: "Files Cart",
    sourceUrl: `https://github.com/indie-org/nes-cart/tree/${sha}/src`,
    licenseFiles: [{ path: "LICENSES/LICENSE-APACHE-2.0" }],
  });
  assert.equal(
    fromFiles.licenseUrl,
    `https://github.com/indie-org/nes-cart/blob/${sha}/LICENSES/LICENSE-APACHE-2.0`,
  );

  // 3. Derives commit-pinned licenseUrl from sourceUrl alone
  const fromSource = hydrateCartridgeListing({
    id: "cart-3",
    kind: "cartridge",
    systemId: "wasm4",
    name: "Source Cart",
    sourceUrl: `https://github.com/indie-org/w4-cart/tree/${sha}`,
  });
  assert.equal(
    fromSource.licenseUrl,
    `https://github.com/indie-org/w4-cart/blob/${sha}/LICENSE`,
  );

  // 4. Rejects unpinned / unsafe licenseUrl values fail-closed
  for (const unsafeUrl of [
    "https://github.com/indie-org/cool-cart/blob/main/LICENSE-MIT",
    "https://github.com/indie-org/cool-cart/blob/master/LICENSE",
    `https://github.com/indie-org/cool-cart/blob/${sha}/../main/LICENSE`,
    `https://github.com/indie-org/cool-cart/blob/${sha}/%2e%2e/main/LICENSE`,
    `http://github.com/indie-org/cool-cart/blob/${sha}/LICENSE`,
    `https://user:pass@github.com/indie-org/cool-cart/blob/${sha}/LICENSE`,
    `javascript:alert('${sha}')`,
    `https://github.com/indie-org/cool-cart/tree/${sha}/LICENSE`,
  ]) {
    const stripped = hydrateCartridgeListing({
      id: "cart-unsafe",
      kind: "cartridge",
      systemId: "gba",
      name: "Unsafe Cart",
      licenseUrl: unsafeUrl,
    });
    assert.equal(stripped.licenseUrl, undefined, `unsafe licenseUrl must be stripped: ${unsafeUrl}`);
  }

  // 5. manifest() preserves valid commit-pinned licenseUrl and rejects unpinned licenseUrl
  const validManifest = manifest({
    namespace: "u-" + "1".repeat(64),
    name: "Pinned Cart",
    description: "Cart with commit-pinned licenseUrl",
    kind: "cartridge",
    systemId: "gba",
    spdx: "MIT",
    licenseState: "declared",
    cartridgeSha256: "b".repeat(64),
    upstreamUrl: `https://github.com/indie-org/cool-cart/tree/${sha}`,
    upstreamRevision: sha,
    licenseUrl: pinnedLicenseUrl,
    platforms: ["Web"],
    version: "1.0.0",
    topology: "local",
    primaryGenre: "arcade",
  });
  assert.equal(validManifest.licenseUrl, pinnedLicenseUrl);

  assert.throws(
    () =>
      manifest({
        namespace: "u-" + "1".repeat(64),
        name: "Unpinned Cart",
        description: "Cart with branch licenseUrl",
        kind: "cartridge",
        systemId: "gba",
        spdx: "MIT",
        licenseState: "declared",
        cartridgeSha256: "b".repeat(64),
        licenseUrl: "https://github.com/indie-org/cool-cart/blob/main/LICENSE-MIT",
        platforms: ["Web"],
        version: "1.0.0",
        topology: "local",
        primaryGenre: "arcade",
      }),
    { status: 400 },
  );
});

test("oracle: all 254 manifest-scoring Roc apps expose ['verified_roc', 'self_reported'] while non-scoring utilities/tools never claim verified_roc (Round 8 F9)", () => {
  const entries = Object.entries(rocValidatorsManifest.apps ?? {});
  const scoringIds = entries.filter(([, e]) => e?.scoring === true).map(([id]) => id).sort();
  const nonScoringIds = entries.filter(([, e]) => e?.scoring === false).map(([id]) => id).sort();

  assert.equal(scoringIds.length, 254, `Expected 254 scoring apps in roc-validators-manifest.json, got ${scoringIds.length}`);
  assert.ok(nonScoringIds.length >= 140, `Expected >=140 non-scoring apps in roc-validators-manifest.json, got ${nonScoringIds.length}`);

  const missingVerified = [];
  for (const id of scoringIds) {
    const app = discoverApp({ id });
    const tiers = app?.leaderboardSupport?.verificationTiers ?? [];
    if (
      app?.leaderboardSupport?.eligible !== true ||
      tiers.length !== 2 ||
      tiers[0] !== "verified_roc" ||
      tiers[1] !== "self_reported"
    ) {
      missingVerified.push(`${id}: eligible=${app?.leaderboardSupport?.eligible} tiers=${JSON.stringify(tiers)}`);
    }
  }
  assert.deepEqual(
    missingVerified,
    [],
    `Manifest-scoring Roc apps missing ['verified_roc', 'self_reported'] (${missingVerified.length}/${scoringIds.length}): ${missingVerified.slice(0, 10).join("; ")}`,
  );

  const falsePositives = [];
  for (const id of nonScoringIds) {
    const app = discoverApp({ id });
    const tiers = app?.leaderboardSupport?.verificationTiers ?? [];
    if (app?.leaderboardSupport?.eligible !== false || tiers.includes("verified_roc")) {
      falsePositives.push(`${id}: eligible=${app?.leaderboardSupport?.eligible} tiers=${JSON.stringify(tiers)}`);
    }
  }
  assert.deepEqual(
    falsePositives,
    [],
    `Non-scoring apps falsely claiming verified_roc (${falsePositives.length}/${nonScoringIds.length}): ${falsePositives.slice(0, 10).join("; ")}`,
  );

  // Explicit check on bill-split utility
  const billSplit = discoverApp({ id: "bill-split" });
  assert.equal(billSplit.leaderboardSupport.eligible, false);
  assert.deepEqual(billSplit.leaderboardSupport.verificationTiers, ["self_reported"]);
});

test("oracle: store.mjs manifest() and hydrateCartridgeListing() reject all 9 adversarial URL bypass classes and cross-check cartridge revision SHA (Round 8 M4 hardening)", () => {
  const shaA = "0123456789abcdef0123456789abcdef01234567";
  const shaB = "fedcba9876543210fedcba9876543210fedcba98";

  const baseCartridge = (overrides = {}) => ({
    namespace: "u-" + "1".repeat(64),
    name: "Hardened Cart",
    description: "Adversarial URL hardening test cartridge",
    kind: "cartridge",
    systemId: "gba",
    spdx: "MIT",
    licenseState: "declared",
    cartridgeSha256: "b".repeat(64),
    platforms: ["Web"],
    version: "1.0.0",
    topology: "local",
    primaryGenre: "arcade",
    ...overrides,
  });

  const baseApp = (overrides = {}) => ({
    namespace: "u-" + "1".repeat(64),
    name: "Hardened App",
    description: "Adversarial URL hardening test app",
    kind: "app",
    launch: "https://example.org/app/",
    platforms: ["Web"],
    version: "1.0.0",
    topology: "local",
    primaryGenre: "arcade",
    ...overrides,
  });

  // Positive cases: GitHub blob, raw.githubusercontent, and non-GitHub commit-pinned URLs pass
  for (const validLicenseUrl of [
    `https://github.com/indie-org/cool-cart/blob/${shaA}/LICENSE-MIT`,
    `https://raw.githubusercontent.com/indie-org/cool-cart/${shaA}/LICENSE`,
    `https://codeberg.org/indie-org/cool-cart/src/commit/${shaA}/LICENSE`,
    `https://gitlab.com/indie-org/cool-cart/-/blob/${shaA}/LICENSE`,
  ]) {
    const cartM = manifest(baseCartridge({ licenseUrl: validLicenseUrl }));
    assert.equal(cartM.licenseUrl, validLicenseUrl, `cartridge manifest should accept ${validLicenseUrl}`);
    const appM = manifest(baseApp({ licenseUrl: validLicenseUrl }));
    assert.equal(appM.licenseUrl, validLicenseUrl, `app manifest should accept ${validLicenseUrl}`);
    const hydrated = hydrateCartridgeListing({
      id: "cart-valid",
      kind: "cartridge",
      systemId: "gba",
      name: "Valid Cart",
      licenseUrl: validLicenseUrl,
    });
    assert.equal(hydrated.licenseUrl, validLicenseUrl, `hydrateCartridgeListing should preserve ${validLicenseUrl}`);
  }

  // Positive case: legitimate %20-encoded space in upstreamUrl path passes (matches real vendored ROM paths)
  const pct20Upstream = `https://github.com/SimonChris/AndroidIF/blob/${shaA}/Inform%20Source/story.ni`;
  const withPct20 = manifest(baseCartridge({
    upstreamUrl: pct20Upstream,
    upstreamRevision: shaA,
    licenseUrl: `https://github.com/SimonChris/AndroidIF/blob/${shaA}/LICENSE`,
  }));
  assert.equal(withPct20.upstreamUrl, pct20Upstream);

  // All 9+ adversarial URL attack classes must fail closed in manifest(cartridge), manifest(app), and hydrateCartridgeListing()
  const adversarialLicenseUrls = [
    // 1. Raw dot-segment traversal before new URL() collapse
    `https://github.com/a/b/blob/${shaA}/foo/../LICENSE`,
    `https://github.com/a/b/blob/${shaA}/./LICENSE`,
    // 2. Mutable-ref dot-segment traversal collapsing into a commit-pinned path
    `https://github.com/a/b/tree/main/../../blob/${shaA}/LICENSE`,
    `https://codeberg.org/a/b/src/branch/main/../../commit/${shaA}/LICENSE`,
    // 3. Triple-encoded & over-nested percent-encoding
    `https://github.com/a/b/blob/${shaA}/%25252e%25252e/LICENSE`,
    `https://github.com/a/b/blob/${shaA}/%2525252e%2525252e/LICENSE`,
    `https://github.com/a/b/blob/${shaA}/%252525252541/LICENSE`,
    `https://github.com/a/b/blob/${shaA}/foo%252fbar/LICENSE`,
    `https://github.com/a/b/blob/${shaA}/foo%255cbar/LICENSE`,
    // 4. Invalid UTF-8 & malformed percent-escapes
    `https://github.com/a/b/blob/${shaA}/%ff/LICENSE`,
    `https://github.com/a/b/blob/${shaA}/%25ff/LICENSE`,
    `https://github.com/a/b/blob/${shaA}/%2525ff/LICENSE`,
    `https://github.com/a/b/blob/${shaA}/%2/LICENSE`,
    `https://github.com/a/b/blob/${shaA}/%ZZ/LICENSE`,
    // 5. Empty path segments (//)
    `https://github.com/a/b/blob/${shaA}//LICENSE`,
    `https://github.com//a/b/blob/${shaA}/LICENSE`,
    // 6. Explicit ports (GitHub & non-GitHub, including :443, :8443, empty :)
    `https://github.com:443/a/b/blob/${shaA}/LICENSE`,
    `https://github.com:8443/a/b/blob/${shaA}/LICENSE`,
    `https://github.com:/a/b/blob/${shaA}/LICENSE`,
    `https://codeberg.org:443/a/b/src/commit/${shaA}/LICENSE`,
    `https://codeberg.org:8443/a/b/src/commit/${shaA}/LICENSE`,
    // 7. Queries & fragments on GitHub AND non-GitHub hosts (including bare ? and #)
    `https://github.com/a/b/blob/${shaA}/LICENSE?raw=1`,
    `https://github.com/a/b/blob/${shaA}/LICENSE#L1`,
    `https://github.com/a/b/blob/${shaA}/LICENSE?`,
    `https://github.com/a/b/blob/${shaA}/LICENSE#`,
    `https://codeberg.org/a/b/src/commit/${shaA}/LICENSE?evil=1`,
    `https://codeberg.org/a/b/src/commit/${shaA}/LICENSE#frag`,
    `https://codeberg.org/a/b/src/commit/${shaA}/LICENSE?evil=1#frag`,
    `https://codeberg.org/a/b/src/commit/${shaA}/LICENSE?`,
    `https://codeberg.org/a/b/src/commit/${shaA}/LICENSE#`,
    // 8. Userinfo / trailing-dot host
    `https://user:pass@github.com/a/b/blob/${shaA}/LICENSE`,
    `https://@codeberg.org/a/b/src/commit/${shaA}/LICENSE`,
    `https://github.com./a/b/blob/${shaA}/LICENSE`,
    // 9. Unicode BiDi / ZWSP / line-separator / format controls (raw & percent-encoded)
    `https://github.com/a/b/blob/${shaA}/LIC\u202eENSE`,
    `https://github.com/a/b/blob/${shaA}/LIC\u200bENSE`,
    `https://github.com/a/b/blob/${shaA}/LIC\u2028ENSE`,
    `https://github.com/a/b/blob/${shaA}/LIC\u2029ENSE`,
    `https://github.com/a/b/blob/${shaA}/LIC%e2%80%aeENSE`,
    `https://github.com/a/b/blob/${shaA}/LIC%e2%80%8bENSE`,
    `https://github.com/a/b/blob/${shaA}/LICENSE%00`,
    // 10. Leading/trailing ASCII control whitespace & raw whitespace/quotes/angle-brackets/backslash
    `https://github.com/a/b/blob/${shaA}/LICENSE\n`,
    `https://github.com/a/b/blob/${shaA}/LICENSE\r`,
    `\thttps://github.com/a/b/blob/${shaA}/LICENSE`,
    ` https://github.com/a/b/blob/${shaA}/LICENSE `,
    `https://github.com/a/b/blob/${shaA}/LICENSE MIT`,
    `https://github.com/a/b/blob/${shaA}/LIC"ENSE`,
    `https://github.com/a/b/blob/${shaA}/LIC<ENSE>`,
    `https://github.com/a/b/blob/${shaA}/foo\\bar/LICENSE`,
  ];

  for (const badUrl of adversarialLicenseUrls) {
    assert.throws(
      () => manifest(baseCartridge({ licenseUrl: badUrl })),
      { status: 400 },
      `manifest(cartridge) must reject adversarial licenseUrl: ${JSON.stringify(badUrl)}`,
    );
    assert.throws(
      () => manifest(baseApp({ licenseUrl: badUrl })),
      { status: 400 },
      `manifest(app) must reject adversarial licenseUrl: ${JSON.stringify(badUrl)}`,
    );
    const hydrated = hydrateCartridgeListing({
      id: "cart-adv",
      kind: "cartridge",
      systemId: "gba",
      name: "Adversarial Cart",
      licenseUrl: badUrl,
    });
    assert.equal(
      hydrated.licenseUrl,
      undefined,
      `hydrateCartridgeListing must strip adversarial licenseUrl: ${JSON.stringify(badUrl)}`,
    );
  }

  // SHA cross-check: cartridge manifest with upstreamRevision/vendorRevision SHA_A must reject licenseUrl pinned to SHA_B
  assert.throws(
    () =>
      manifest(
        baseCartridge({
          upstreamUrl: `https://github.com/indie-org/cool-cart/tree/${shaA}`,
          upstreamRevision: shaA,
          licenseUrl: `https://github.com/indie-org/cool-cart/blob/${shaB}/LICENSE`,
        }),
      ),
    { status: 400 },
    "manifest(cartridge) must reject licenseUrl pinned to SHA_B when upstreamRevision is SHA_A",
  );
  assert.throws(
    () =>
      manifest(
        baseCartridge({
          vendorUrl: `https://github.com/developing-today-vendored/cool-cart/tree/${shaA}`,
          vendorRevision: shaA,
          licenseUrl: `https://github.com/developing-today-vendored/cool-cart/blob/${shaB}/LICENSE`,
        }),
      ),
    { status: 400 },
    "manifest(cartridge) must reject licenseUrl pinned to SHA_B when vendorRevision is SHA_A",
  );
  assert.throws(
    () =>
      manifest(
        baseCartridge({
          upstreamUrl: `https://github.com/indie-org/cool-cart/tree/${shaA}`,
          upstreamRevision: shaA,
          licenseUrl: `https://codeberg.org/indie-org/cool-cart/src/commit/${shaB}/LICENSE`,
        }),
      ),
    { status: 400 },
    "manifest(cartridge) must reject non-GitHub licenseUrl pinned to SHA_B when upstreamRevision is SHA_A",
  );

  // hydrateCartridgeListing also strips mismatched licenseUrl when upstreamRevision is set and no fallback source exists
  const mismatchedHydrated = hydrateCartridgeListing({
    id: "cart-sha-mismatch",
    kind: "cartridge",
    systemId: "gba",
    name: "Mismatch Cart",
    upstreamRevision: shaA,
    licenseUrl: `https://github.com/indie-org/cool-cart/blob/${shaB}/LICENSE`,
  });
  assert.equal(mismatchedHydrated.licenseUrl, undefined);

  // sourceUrl and licenseFile also enforce the same hardening in manifest()
  for (const badSourceUrl of [
    `https://github.com/a/b/tree/${shaA}/%25252e%25252e/src`,
    `https://github.com/a/b/tree/${shaA}/%25ff/src`,
    `https://github.com/a/b/tree/${shaA}//src`,
    `https://github.com:8443/a/b/tree/${shaA}/src`,
    `https://github.com/a/b/tree/${shaA}/src\n`,
    `https://github.com/a/b/tree/${shaA}/sr\u202ec`,
  ]) {
    assert.throws(
      () => manifest(baseApp({ sourceUrl: badSourceUrl })),
      { status: 400 },
      `manifest(app) must reject adversarial sourceUrl: ${JSON.stringify(badSourceUrl)}`,
    );
  }
  for (const badLicenseFile of [
    "LICENSE\n",
    "\tLICENSE",
    "LIC\u202eENSE",
    "LIC\u200bENSE",
    "%25252e%25252e/LICENSE",
    "%ff/LICENSE",
    "dir//LICENSE",
    "LICENSE MIT",
    "javascript:alert(1)",
    "LICENSE%3fevil=1",
    "LICENSE%253fevil=1",
    "LICENSE%23frag",
    "LICENSE%20MIT",
    "LICENSE%3afoo",
  ]) {
    assert.throws(
      () => manifest(baseCartridge({ licenseFile: badLicenseFile })),
      { status: 400 },
      `manifest(cartridge) must reject adversarial licenseFile: ${JSON.stringify(badLicenseFile)}`,
    );
    assert.throws(
      () => manifest(baseApp({ licenseFile: badLicenseFile })),
      { status: 400 },
      `manifest(app) must reject adversarial licenseFile: ${JSON.stringify(badLicenseFile)}`,
    );
    const hydratedWithBadFile = hydrateCartridgeListing({
      id: "cart-bad-license-file",
      kind: "cartridge",
      systemId: "gba",
      name: "Bad LicenseFile Cart",
      sourceUrl: `https://github.com/indie-org/cool-cart/tree/${shaA}`,
      licenseFile: badLicenseFile,
    });
    assert.equal(
      hydratedWithBadFile.licenseUrl,
      `https://github.com/indie-org/cool-cart/blob/${shaA}/LICENSE`,
      `hydrateCartridgeListing must ignore unsafe licenseFile ${JSON.stringify(badLicenseFile)} and fall back to LICENSE`,
    );
  }

  // Positive licenseFile cases pass cleanly across manifest() and hydrateCartridgeListing()
  for (const validLicenseFile of ["LICENSE", "LICENSE-MIT", "LICENSES/MIT.txt"]) {
    const cartOk = manifest(baseCartridge({ licenseFile: validLicenseFile }));
    assert.equal(cartOk.licenseFile, validLicenseFile);
    const appOk = manifest(baseApp({ licenseFile: validLicenseFile }));
    assert.equal(appOk.licenseFile, validLicenseFile);
    const hydratedOk = hydrateCartridgeListing({
      id: "cart-good-license-file",
      kind: "cartridge",
      systemId: "gba",
      name: "Good LicenseFile Cart",
      sourceUrl: `https://github.com/indie-org/cool-cart/tree/${shaA}`,
      licenseFile: validLicenseFile,
    });
    assert.equal(
      hydratedOk.licenseUrl,
      `https://github.com/indie-org/cool-cart/blob/${shaA}/${validLicenseFile}`,
    );
  }

  // Wave 2 hardening: 9 non-GitHub mutable-ref smuggling URLs + 4 trailing-slash/bare commit URLs
  const wave2BlockedLicenseUrls = [
    // Non-GitHub mutable branch/tag smuggling (40-hex dir inside mutable ref)
    `https://codeberg.org/a/b/blob/HEAD/${shaA}/LICENSE`,
    `https://codeberg.org/a/b/raw/main/${shaA}/LICENSE`,
    `https://codeberg.org/a/b/src/branch/main/${shaA}/LICENSE`,
    `https://codeberg.org/a/b/src/tag/v1/${shaA}/LICENSE`,
    `https://gitlab.com/a/b/-/blob/HEAD/${shaA}/LICENSE`,
    `https://gitlab.com/a/b/-/raw/main/${shaA}/LICENSE`,
    `https://gitlab.com/a/b/-/raw/master/${shaA}/LICENSE`,
    `https://gitlab.com/a/b/commits/main/${shaA}/LICENSE`,
    `https://bitbucket.org/a/b/src/HEAD/${shaA}/LICENSE`,
    // Trailing-slash & bare commit URLs without a file path
    `https://github.com/a/b/blob/${shaA}/LICENSE/`,
    `https://raw.githubusercontent.com/a/b/${shaA}/LICENSE/`,
    `https://codeberg.org/a/b/src/commit/${shaA}`,
    `https://codeberg.org/a/b/src/commit/${shaA}/`,
  ];

  for (const blockedUrl of wave2BlockedLicenseUrls) {
    assert.throws(
      () => manifest(baseCartridge({ licenseUrl: blockedUrl })),
      { status: 400 },
      `manifest(cartridge) must reject Wave 2 blocked licenseUrl: ${blockedUrl}`,
    );
    assert.throws(
      () => manifest(baseApp({ licenseUrl: blockedUrl })),
      { status: 400 },
      `manifest(app) must reject Wave 2 blocked licenseUrl: ${blockedUrl}`,
    );
    const hydrated = hydrateCartridgeListing({
      id: "cart-wave2-blocked",
      kind: "cartridge",
      systemId: "gba",
      name: "Wave 2 Blocked Cart",
      licenseUrl: blockedUrl,
    });
    assert.equal(
      hydrated.licenseUrl,
      undefined,
      `hydrateCartridgeListing must strip Wave 2 blocked licenseUrl: ${blockedUrl}`,
    );
  }
});


