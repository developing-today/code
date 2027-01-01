// Tier 3 — Cross-Feature Pairwise Interactions: Full CHIP-8 Ecosystem (#31013, #31678, #31684, #31680).
// Verifies 76-ROM manifest <-> catalog <-> parseConsoleRoute deep links, 4-way parity across
// inventory/manifest/notices/THIRD_PARTY_NOTICES, real .ch8 ROMs <-> validateChip8RomHex,
// 3-profile descriptor <-> save-envelope isolation, and createChip8Console browse/select/fail-closed host.

import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";
import {
  getRepoRoot,
  importRepoModule,
  oracleName,
  repoPath,
  sha256HexBytes,
} from "../helpers/env.mjs";
import { CHIP8_FAMILY_SYSTEMS, loadSystemAdapter } from "../helpers/systems.mjs";

const FORBIDDEN_LIC_RE = /(?:^|[-_.+\s(])(?:nc|(?:a|l)?gpl|sspl|busl)(?:$|[-_.+\s)0-9])/i;

test(
  oracleName(
    "ORA-CHIP8-31684",
    "all 76 CC0 ROMs in manifest.json round-trip cleanly across createChip8Catalog, buildChip8DeepLink, parseConsoleRoute, and resolveDeepLink",
  ),
  async () => {
    const {
      createChip8Catalog,
      createChip8Console,
      buildChip8DeepLink,
      extractCartridgeSlug,
    } = await importRepoModule("pkgs/id-explorer/platforms/chip8-console.mjs");
    const { parseConsoleRoute } = await importRepoModule(
      "pkgs/id-explorer/platforms/console-switcher.mjs",
    );
    const { validateCartridgeManifest } = await importRepoModule(
      "pkgs/id-explorer/platforms/cartridge-manifest.mjs",
    );
    const { defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );

    const manifest = JSON.parse(
      readFileSync(repoPath("pkgs/id/apps/chip8/cartridges/manifest.json"), "utf8"),
    );
    const catalog = createChip8Catalog(manifest);
    const consoleCtrl = createChip8Console({ manifest });
    const entries = catalog.list();
    assert.equal(entries.length, 76);

    for (const cart of entries) {
      assert.equal(cart.systemId, cart.profileId);
      const system = defaultRegistry.get(cart.profileId);
      assert.ok(system, cart.profileId);
      const manifestCheck = validateCartridgeManifest(cart, system);
      assert.equal(
        manifestCheck.ok,
        true,
        `validateCartridgeManifest rejected archive entry ${cart.cartridgeId}: ${manifestCheck.errors?.join("; ")}`,
      );
      const slug = extractCartridgeSlug(cart.cartridgeId);
      const link = buildChip8DeepLink(cart);
      assert.equal(
        link,
        cart.deepLink,
        `deepLink mismatch for ${cart.cartridgeId}: built='${link}', manifest='${cart.deepLink}'`,
      );

      const url = new URL(link, "https://developing.today");
      const parsed = parseConsoleRoute(url.pathname, url.search);
      assert.equal(parsed.ok, true, `parseConsoleRoute rejected ${link}: ${parsed.reason}`);
      assert.equal(parsed.value.kind, "cart");
      assert.equal(parsed.value.systemId, cart.systemId);
      assert.equal(parsed.value.slug, slug);
      assert.equal(cart.sha256.startsWith(parsed.value.sha256Prefix), true);

      const resolved = consoleCtrl.resolveDeepLink(url.pathname, url.search);
      assert.equal(resolved.ok, true, `resolveDeepLink failed for ${link}: ${resolved.code} ${resolved.reason}`);
      assert.equal(resolved.cartridge.cartridgeId, cart.cartridgeId);
      assert.equal(resolved.cartridge.sha256, cart.sha256);
      const sibling = cart.systemId === "chip8" ? "xochip" : "chip8";
      const wrongProfile = url.pathname.replace(`/system/${cart.systemId}/`, `/system/${sibling}/`);
      assert.equal(consoleCtrl.resolveDeepLink(wrongProfile, url.search).ok, false);
    }
  },
);

test(
  oracleName(
    "ORA-CHIP8-31678",
    "4-way parity across inventory.json (104), manifest.json (76), notices/chip8-archive.json (76), and cartridges/THIRD_PARTY_NOTICES.md",
  ),
  () => {
    const inventory = JSON.parse(
      readFileSync(repoPath("pkgs/id/apps/chip8/cartridges/inventory.json"), "utf8"),
    );
    const manifest = JSON.parse(
      readFileSync(repoPath("pkgs/id/apps/chip8/cartridges/manifest.json"), "utf8"),
    );
    const archiveNotice = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/platforms/notices/chip8-archive.json"), "utf8"),
    );
    const noticesMd = readFileSync(
      repoPath("pkgs/id/apps/chip8/cartridges/THIRD_PARTY_NOTICES.md"),
      "utf8",
    );

    assert.equal(inventory.totalEntries, 104);
    assert.equal(inventory.entries.length, 104);
    assert.equal(inventory.counts.EXCLUDE_NC_OR_GPL, 0);

    const allowedBase = inventory.entries.filter((e) => e.verdict === "ALLOW_BASE_CHIP8");
    assert.equal(allowedBase.length, 40);
    assert.equal(manifest.cartridges.length, 76);
    assert.equal(archiveNotice.totalCartridges, 76);
    assert.equal(archiveNotice.cartridges.length, 76);

    // Every manifest/notice/inventory entry must share exact upstream revision and zero NC/GPL.
    assert.equal(manifest.upstreamRevision, inventory.upstreamRevision);
    assert.equal(archiveNotice.revision, inventory.upstreamRevision);
    assert.equal(archiveNotice.spdx, "CC0-1.0");
    assert.equal(archiveNotice.noNC, true);
    assert.equal(archiveNotice.noGPL, true);

    const approved = new Map([
      ["ALLOW_BASE_CHIP8", "chip8"],
      ["ALLOW_AFTER_31680_SCHIP", "superchip"],
      ["ALLOW_AFTER_31680_XOCHIP", "xochip"],
    ]);
    const allowedByUrl = new Map(
      inventory.entries.filter((e) => approved.has(e.verdict)).map((e) => [e.upstreamUrl, e]),
    );
    assert.equal(allowedByUrl.size, 76);
    const noticeById = new Map(archiveNotice.cartridges.map((c) => [c.cartridgeId, c]));

    for (const cart of manifest.cartridges) {
      assert.equal(cart.spdx, "CC0-1.0");
      assert.equal(FORBIDDEN_LIC_RE.test(cart.spdx), false);

      // 1. Inventory parity (note: inventory cartridgeId may use underscore while manifest normalizes kebab slug; upstreamUrl is exact 1-to-1 key).
      const invEntry = allowedByUrl.get(cart.upstreamUrl);
      assert.ok(invEntry, `manifest cartridge ${cart.cartridgeId} missing from approved inventory`);
      assert.equal(approved.get(invEntry.verdict), cart.profileId);
      allowedByUrl.delete(cart.upstreamUrl);
      assert.equal(invEntry.sizeBytes, cart.sizeBytes, `sizeBytes mismatch vs inventory for ${cart.cartridgeId}`);
      assert.equal(invEntry.spdx, "CC0-1.0");

      // 2. Notice JSON parity (exact cartridgeId, sha256, sizeBytes, upstreamUrl).
      const noticeEntry = noticeById.get(cart.cartridgeId);
      assert.ok(noticeEntry, `manifest cartridge ${cart.cartridgeId} missing in notices/chip8-archive.json`);
      assert.equal(noticeEntry.sha256, cart.sha256, `sha256 mismatch vs chip8-archive.json for ${cart.cartridgeId}`);
      assert.equal(noticeEntry.sizeBytes, cart.sizeBytes, `sizeBytes mismatch vs chip8-archive.json for ${cart.cartridgeId}`);
      assert.equal(noticeEntry.spdx, "CC0-1.0");
      assert.equal(noticeEntry.upstreamUrl, cart.upstreamUrl);
      noticeById.delete(cart.cartridgeId);

      // 3. THIRD_PARTY_NOTICES.md parity.
      assert.ok(
        noticesMd.includes(`\`${cart.cartridgeId}\``),
        `THIRD_PARTY_NOTICES.md missing cartridgeId '${cart.cartridgeId}'`,
      );
      assert.ok(
        noticesMd.includes(`\`${cart.sha256}\``),
        `THIRD_PARTY_NOTICES.md missing sha256 '${cart.sha256}' for '${cart.cartridgeId}'`,
      );
    }

    assert.equal(allowedByUrl.size, 0);
    assert.equal(noticeById.size, 0);

    // Verify no NC or GPL license token appears in any shipped inventory/manifest/notice entry.
    for (const entry of inventory.entries) {
      if (entry.verdict.startsWith("ALLOW_")) {
        assert.equal(FORBIDDEN_LIC_RE.test(String(entry.spdx || "")), false, `forbidden SPDX on ${entry.id}`);
      }
    }
  },
);

test(
  oracleName(
    "ORA-CHIP8-31013",
    "player/commands.mjs validateChip8RomHex accepts hex-encoded real .ch8 ROMs (76 archive + base_smoke.ch8) and rejects malformed/oversized inputs",
  ),
  async () => {
    const { validateChip8RomHex, CHIP8_MAX_ROM_BYTES } = await importRepoModule(
      "pkgs/id-explorer/player/commands.mjs",
    );

    const manifest = JSON.parse(
      readFileSync(repoPath("pkgs/id/apps/chip8/cartridges/manifest.json"), "utf8"),
    );

    const romPaths = manifest.cartridges.map((cart) => {
      const file = new URL(cart.upstreamUrl).pathname.split("/").pop();
      return {
        label: cart.cartridgeId,
        path: repoPath("pkgs/id/apps/chip8/cartridges/roms", file),
        expectedSize: cart.sizeBytes,
        profile: cart.profileId,
      };
    });
    romPaths.push({
      label: "fixtures/base_smoke.ch8",
      path: repoPath("pkgs/id/apps/chip8/fixtures/base_smoke.ch8"),
      expectedSize: null,
      profile: "chip8",
    });

    for (const item of romPaths) {
      assert.equal(existsSync(item.path), true, `missing ROM binary: ${item.path}`);
      const bytes = new Uint8Array(readFileSync(item.path));
      if (item.expectedSize !== null) {
        assert.equal(bytes.byteLength, item.expectedSize);
      }
      const hex = Buffer.from(bytes).toString("hex").toUpperCase();
      const checked = validateChip8RomHex(hex, item.profile);
      assert.equal(checked.ok, true, `validateChip8RomHex rejected real ROM ${item.label}: ${checked.error}`);
      assert.equal(checked.bytes, bytes.byteLength);
      assert.equal(checked.hex, hex);
      if (item.profile === "chip8") assert.equal(checked.command, `load ${hex}`);
      else assert.deepEqual(JSON.parse(checked.command), { kind: "LoadHex", profile: item.profile, hex });
    }

    // Fail-closed checks on oversized, odd-length, empty, and non-hex inputs.
    assert.equal(validateChip8RomHex("00E0", "unknown").ok, false);
    assert.equal(validateChip8RomHex("aa".repeat(3585), "superchip").ok, false);
    assert.equal(validateChip8RomHex("aa".repeat(65024), "xochip").ok, true);
    assert.equal(validateChip8RomHex("aa".repeat(65025), "xochip").ok, false);
    assert.equal(validateChip8RomHex("").ok, false);
    assert.equal(validateChip8RomHex("   \n\t ").ok, false);
    assert.equal(validateChip8RomHex("00E").ok, false);
    assert.equal(validateChip8RomHex("00E0ZZZZ").ok, false);
    assert.equal(validateChip8RomHex("AA".repeat(CHIP8_MAX_ROM_BYTES + 1)).ok, false);
    assert.equal(validateChip8RomHex("AA".repeat(CHIP8_MAX_ROM_BYTES)).ok, true);
  },
);

test(
  oracleName(
    "ORA-CHIP8-31680",
    "CHIP-8 family descriptors (chip8/superchip/xochip) <-> save-envelope isolate identical ROM bytes across all 3 profiles without sibling corruption",
  ),
  async () => {
    const root = getRepoRoot();
    const {
      buildSaveKey,
      createSaveEnvelope,
      validateSaveEnvelope,
      createMemorySaveStore,
    } = await importRepoModule("pkgs/id-explorer/platforms/save-envelope.mjs");

    const romBytes = new Uint8Array(
      readFileSync(repoPath("pkgs/id/apps/chip8/fixtures/base_smoke.ch8")),
    );
    const digest = sha256HexBytes(romBytes);
    const store = createMemorySaveStore();
    const keys = [];
    const envelopes = {};
    const descriptors = {};

    for (const profileId of CHIP8_FAMILY_SYSTEMS) {
      const { descriptor: desc } = await loadSystemAdapter(root, profileId);
      assert.ok(
        desc.systemId === "chip8" || desc.systemId === profileId,
        `unexpected systemId '${desc.systemId}' for CHIP-8 family profile '${profileId}'`,
      );
      assert.equal(desc.profileId, profileId);
      assert.equal(
        desc.runtimeKind,
        "cartridge-machine",
        `${profileId}: expected runtimeKind === "cartridge-machine"`,
      );
      assert.equal(
        desc.rocAppPlatform,
        false,
        `${profileId}: expected rocAppPlatform === false`,
      );
      assert.equal(
        desc.compatibility?.tier,
        "cartridge-runtime",
        `${profileId}: expected compatibility.tier === "cartridge-runtime"`,
      );
      descriptors[profileId] = desc;

      const key = buildSaveKey(desc.systemId, desc.profileId, digest);
      keys.push(key);
      const env = createSaveEnvelope({
        systemId: desc.systemId,
        profileId: desc.profileId,
        cartId: `${desc.systemId}/base-smoke`,
        sha256: digest,
        stateVersion: 3,
        payload: { marker: `state-for-${profileId}`, pc: profileId === "xochip" ? 0x220 : 0x208 },
      });
      envelopes[profileId] = env;
      const put = store.put(env);
      assert.equal(put.ok, true);
      assert.equal(put.key, key);
    }

    assert.equal(new Set(keys).size, 3, "3 profiles over same ROM digest must yield 3 distinct save keys");
    assert.equal(store.size(), 3);

    // Every cross-profile validation pair MUST fail closed.
    for (const srcProfile of CHIP8_FAMILY_SYSTEMS) {
      for (const targetProfile of CHIP8_FAMILY_SYSTEMS) {
        const targetDesc = descriptors[targetProfile];
        const res = validateSaveEnvelope(envelopes[srcProfile], {
          systemId: targetDesc.systemId,
          profileId: targetDesc.profileId,
          sha256: digest,
        });
        if (srcProfile === targetProfile) {
          assert.equal(res.ok, true);
        } else {
          assert.equal(res.ok, false, `cross-profile ${srcProfile} -> ${targetProfile} MUST fail`);
          assert.ok(
            res.code === "profile_mismatch" || res.code === "system_mismatch",
            `expected profile_mismatch or system_mismatch, got '${res.code}'`,
          );
        }
      }
    }

    // Sibling entries remain completely intact after cross-profile refusal checks.
    for (const profileId of CHIP8_FAMILY_SYSTEMS) {
      const desc = descriptors[profileId];
      const stored = store.get(desc.systemId, desc.profileId, digest);
      assert.equal(stored.payload.marker, `state-for-${profileId}`);
    }
  },
);

test(
  oracleName(
    "ORA-CHIP8-31684",
    "createChip8Console <-> 76-ROM catalog <-> chip8.mjs fail-closed host preserves catalog/selection state without auto-running",
  ),
  async () => {
    const { createChip8Console } = await importRepoModule(
      "pkgs/id-explorer/platforms/chip8-console.mjs",
    );
    const manifest = JSON.parse(
      readFileSync(repoPath("pkgs/id/apps/chip8/cartridges/manifest.json"), "utf8"),
    );

    const ctrl = createChip8Console({ manifest, host: null });
    const all = ctrl.browse();
    assert.equal(all.length, 40);

    // Browse, highlight, next/prev, and deep-link resolution NEVER start execution.
    const initial = ctrl.getConsoleState();
    assert.equal(initial.insertedCart, null);
    assert.equal(initial.running, false);
    assert.equal(initial.highlightedCart.cartridgeId, all[0].cartridgeId);

    const next = ctrl.highlightNext();
    assert.equal(next.ok, true);
    assert.equal(next.highlightedCart.cartridgeId, all[1].cartridgeId);
    const prev = ctrl.highlightPrevious();
    assert.equal(prev.ok, true);
    assert.equal(prev.highlightedCart.cartridgeId, all[0].cartridgeId);

    const target = all[5];
    assert.equal(ctrl.highlight(target.cartridgeId).ok, true);
    const linkUrl = new URL(target.deepLink, "https://developing.today");
    const resolved = ctrl.resolveDeepLink(linkUrl.pathname, linkUrl.search);
    assert.equal(resolved.ok, true);
    assert.equal(resolved.cartridge.cartridgeId, target.cartridgeId);
    assert.equal(ctrl.getConsoleState().insertedCart, null);
    assert.equal(ctrl.getConsoleState().running, false);

    // Explicit profile switching works cleanly and returns back to base chip8.
    assert.equal(ctrl.selectProfile("superchip").ok, true);
    assert.equal(ctrl.getConsoleState().profileId, "superchip");
    assert.equal(ctrl.browse().length, 17);
    assert.equal(ctrl.selectProfile("xochip").ok, true);
    assert.equal(ctrl.getConsoleState().profileId, "xochip");
    assert.equal(ctrl.browse().length, 19);
    assert.equal(ctrl.selectProfile("chip8").ok, true);
    assert.equal(ctrl.getConsoleState().profileId, "chip8");

    // Re-highlight target and verify real ROM insert/play fails closed with missing_vm_host
    // WITHOUT corrupting highlight, catalog, or saveStore.
    assert.equal(ctrl.highlight(target.cartridgeId).ok, true);
    const romFile = new URL(target.upstreamUrl).pathname.split("/").pop();
    const romBytes = new Uint8Array(
      readFileSync(repoPath("pkgs/id/apps/chip8/cartridges/roms", romFile)),
    );
    const insRes = ctrl.insertCartridge({ cartridgeId: target.cartridgeId, romBytes });
    assert.equal(insRes.ok, false);
    assert.equal(insRes.code, "missing_vm_host");

    const playRes = ctrl.playCartridge({ cartridgeId: target.cartridgeId, romBytes });
    assert.equal(playRes.ok, false);
    assert.equal(playRes.code, "missing_vm_host");

    const after = ctrl.getConsoleState();
    assert.equal(after.insertedCart, null);
    assert.equal(after.running, false);
    assert.equal(after.highlightedCart.cartridgeId, target.cartridgeId);
    assert.equal(ctrl.catalog.list().length, 76);
    assert.equal(ctrl.saveStore.size(), 0);
  },
);
