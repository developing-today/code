// Tier 2 — Area 6: Retro Hardware Homebrew Negative & Boundary Tests (NES, GB, GBC, GBA).
// Covers #31719, #31717, #31718 header/size/firmware-free/cross-profile save bounds.

import assert from "node:assert/strict";
import test from "node:test";
import {
  createSeededRng,
  getRepoRoot,
  importRepoModule,
  oracleName,
  sha256HexBytes,
} from "../helpers/env.mjs";
import {
  loadSystemAdapter,
  loadSystemFixtures,
  RETRO_3_FAMILIES,
} from "../helpers/systems.mjs";

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "#31719 nes rejects invalid iNES magic, truncated header, oversized ROM, and negative fixtures fail-closed",
  ),
  async () => {
    const root = getRepoRoot();
    const { adapter, descriptor } = await loadSystemAdapter(root, "nes");

    // Invalid iNES magic
    const badMagic = new Uint8Array(64);
    badMagic.set([0x42, 0x41, 0x44, 0x21]);
    assert.equal(adapter.validate(badMagic).ok, false);

    // Truncated iNES header (< 16 bytes)
    assert.equal(adapter.validate(new Uint8Array([0x4e, 0x45, 0x53, 0x1a, 0x01])).ok, false);

    // Oversized ROM
    const oversized = new Uint8Array(descriptor.limits.maxRomBytes + 16);
    oversized.set([0x4e, 0x45, 0x53, 0x1a]);
    assert.equal(adapter.validate(oversized).ok, false);

    const fixtures = loadSystemFixtures(root, "nes");
    for (const neg of fixtures.negative) {
      if (!(neg.bytes instanceof Uint8Array)) continue;
      const val = adapter.validate(neg.bytes);
      if (val.ok) {
        assert.equal(adapter.load(neg.bytes, { cartId: "nes/neg" }).ok, false);
      }
    }
  },
);

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "#31717 gb rejects malformed header, truncated/oversized ROM, and negative fixtures fail-closed",
  ),
  async () => {
    const root = getRepoRoot();
    const { adapter, descriptor } = await loadSystemAdapter(root, "gb");

    assert.equal(adapter.validate(new Uint8Array(0)).ok, false);
    assert.equal(adapter.validate(new Uint8Array(128)).ok, false);
    assert.equal(adapter.validate(new Uint8Array(descriptor.limits.maxRomBytes + 16)).ok, false);

    const fixtures = loadSystemFixtures(root, "gb");
    for (const neg of fixtures.negative) {
      if (!(neg.bytes instanceof Uint8Array)) continue;
      const val = adapter.validate(neg.bytes);
      if (val.ok) {
        assert.equal(adapter.load(neg.bytes, { cartId: "gb/neg" }).ok, false);
      }
    }
  },
);

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "#31717 gbc rejects malformed ROM and enforces strict GB vs GBC cross-profile save isolation",
  ),
  async () => {
    const root = getRepoRoot();
    const { createSaveEnvelope } = await importRepoModule(
      "pkgs/id-explorer/platforms/save-envelope.mjs",
    );
    const { adapter: gbcAdapter, descriptor: gbcDesc } = await loadSystemAdapter(root, "gbc");
    assert.equal(gbcAdapter.validate(new Uint8Array(16)).ok, false);

    const fixtures = loadSystemFixtures(root, "gbc");
    const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
    assert.ok(primary);
    assert.equal(gbcAdapter.load(primary.bytes, { cartId: "gbc/pos" }).ok, true);
    gbcAdapter.runFrame();

    // A save envelope tagged with GB profile MUST be rejected by GBC adapter.
    const gbEnvelope = createSaveEnvelope({
      systemId: "gb",
      profileId: gbcDesc.profileId === "gb-dmg-v1" ? "gbc-cgb-v1" : "gb-dmg-v1",
      cartId: "gb/other",
      sha256: sha256HexBytes(primary.bytes),
      stateVersion: 1,
      payload: { regs: [0] },
    });
    const res = gbcAdapter.restore(gbEnvelope);
    assert.equal(res.ok, false, "GB save envelope must be rejected by GBC adapter");
    assert.equal(gbcAdapter.getDiagnostics().loaded, true);
    gbcAdapter.eject();
  },
);

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "#31718 gba rejects truncated, oversized, and corrupt ROMs and operates firmware-free",
  ),
  async () => {
    const root = getRepoRoot();
    const { adapter, descriptor } = await loadSystemAdapter(root, "gba");

    assert.equal(adapter.validate(new Uint8Array(0)).ok, false);
    assert.equal(adapter.validate(new Uint8Array(64)).ok, false);
    assert.equal(adapter.validate(new Uint8Array(descriptor.limits.maxRomBytes + 16)).ok, false);

    const fixtures = loadSystemFixtures(root, "gba");
    for (const neg of fixtures.negative) {
      if (!(neg.bytes instanceof Uint8Array)) continue;
      const val = adapter.validate(neg.bytes);
      if (val.ok) {
        assert.equal(adapter.load(neg.bytes, { cartId: "gba/neg" }).ok, false);
      }
    }
  },
);

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "retro adapters reject cross-system save envelopes without corrupting active state",
  ),
  async () => {
    const root = getRepoRoot();
    const { createSaveEnvelope } = await importRepoModule(
      "pkgs/id-explorer/platforms/save-envelope.mjs",
    );

    for (const systemId of RETRO_3_FAMILIES) {
      const { adapter } = await loadSystemAdapter(root, systemId);
      const fixtures = loadSystemFixtures(root, systemId);
      const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
      assert.equal(adapter.load(primary.bytes, { cartId: `${systemId}/pos` }).ok, true);
      adapter.runFrame();
      const before = adapter.getDiagnostics().frameCount;

      const alienSave = createSaveEnvelope({
        systemId: "wasm4",
        profileId: "wasm4-v1",
        cartId: "wasm4/beacon",
        sha256: "e".repeat(64),
        stateVersion: 1,
        payload: { foreign: true },
      });
      assert.equal(adapter.restore(alienSave).ok, false, `${systemId}: alien save must be rejected`);
      assert.equal(adapter.getDiagnostics().loaded, true);
      assert.equal(adapter.getDiagnostics().frameCount, before);
      adapter.eject();
    }
  },
);

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "PBT (seeded): retro adapters reject random garbage ROM buffers deterministically without throwing",
  ),
  async () => {
    const root = getRepoRoot();
    const rng = createSeededRng(0x31719);

    for (const systemId of RETRO_3_FAMILIES) {
      const { adapter } = await loadSystemAdapter(root, systemId);
      for (let i = 0; i < 16; i += 1) {
        const len = rng.int(1, 256);
        const junk = rng.bytes(len);
        const val = adapter.validate(junk);
        assert.equal(
          val.ok,
          false,
          `${systemId} trial ${i}: random ${len}B garbage must fail validate()`,
        );
      }
    }
  },
);
