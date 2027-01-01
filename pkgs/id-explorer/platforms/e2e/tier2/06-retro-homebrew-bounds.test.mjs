// Tier 2 — Area 6: Retro homebrew input boundaries and cross-system saves (#31813).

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
  RETRO_SYSTEMS,
} from "../helpers/systems.mjs";

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "#31719 nes rejects invalid iNES magic, truncated header, oversized ROM, malicious WASM cores, and negative fixtures fail-closed",
  ),
  async () => {
    const root = getRepoRoot();
    const { adapter, descriptor, mod } = await loadSystemAdapter(root, "nes");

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
    assert.ok(fixtures.negative.length >= 1, "nes must have >= 1 negative fixture");
    for (const neg of fixtures.negative) {
      if (!(neg.bytes instanceof Uint8Array)) continue;
      const val = adapter.validate(neg.bytes);
      if (val.ok) {
        assert.equal(adapter.load(neg.bytes, { cartId: "nes/neg" }).ok, false);
      }
    }

    // Exercise malicious WASM core fixtures through the actual NES core WASM loader channel.
    const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
    assert.ok(primary, "nes positive fixture required");
    const expectedCoreCodes = {
      "bad-import.wasm": "disallowed_import",
      "oversized-mem.wasm": "memory_too_large",
      "start-section.wasm": "disallowed_start_section",
    };
    const wasmNegs = fixtures.negative.filter((f) => f.file.endsWith(".wasm"));
    assert.equal(wasmNegs.length, 3, "nes must include all 3 negative WASM core fixtures");
    for (const negCore of wasmNegs) {
      const coreAdapter = mod.createAdapter({ wasmBytes: negCore.bytes });
      const loadRes = coreAdapter.load(primary.bytes, { cartId: "nes/core-neg" });
      assert.equal(loadRes.ok, false, `nes core fixture ${negCore.file} must fail closed`);
      assert.equal(
        loadRes.code,
        expectedCoreCodes[negCore.file],
        `nes core fixture ${negCore.file} unexpected code: ${JSON.stringify(loadRes)}`,
      );
    }
  },
);

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "#31717 gb rejects malformed header, truncated/oversized ROM, malicious WASM cores, and negative fixtures fail-closed",
  ),
  async () => {
    const root = getRepoRoot();
    const { adapter, descriptor, mod } = await loadSystemAdapter(root, "gb");

    assert.equal(adapter.validate(new Uint8Array(0)).ok, false);
    assert.equal(adapter.validate(new Uint8Array(128)).ok, false);
    assert.equal(adapter.validate(new Uint8Array(descriptor.limits.maxRomBytes + 16)).ok, false);

    const fixtures = loadSystemFixtures(root, "gb");
    assert.ok(fixtures.negative.length >= 1, "gb must have >= 1 negative fixture");
    for (const neg of fixtures.negative) {
      if (!(neg.bytes instanceof Uint8Array)) continue;
      const val = adapter.validate(neg.bytes);
      if (val.ok) {
        assert.equal(adapter.load(neg.bytes, { cartId: "gb/neg" }).ok, false);
      }
    }

    // Exercise malicious WASM core fixtures through the actual GB coreWasm loader channel.
    const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
    assert.ok(primary, "gb positive fixture required");
    const expectedCoreCodes = {
      "bad-import.wasm": "forbidden_wasm_import",
      "oversized-mem.wasm": "wasm_memory_exceeds_cap",
      "start-section.wasm": "forbidden_wasm_start",
    };
    const wasmNegs = fixtures.negative.filter((f) => f.file.endsWith(".wasm"));
    assert.equal(wasmNegs.length, 3, "gb must include all 3 negative WASM core fixtures");
    for (const negCore of wasmNegs) {
      const coreAdapter = mod.createAdapter({ systemId: "gb", coreWasm: negCore.bytes });
      const loadRes = coreAdapter.load(primary.bytes, { cartId: "gb/core-neg" });
      assert.equal(loadRes.ok, false, `gb core fixture ${negCore.file} must fail closed`);
      assert.equal(
        loadRes.code,
        expectedCoreCodes[negCore.file],
        `gb core fixture ${negCore.file} unexpected code: ${JSON.stringify(loadRes)}`,
      );
    }
  },
);

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "#31717 gbc rejects malformed ROM and enforces strict GB vs GBC cross-system and cross-profile save isolation",
  ),
  async () => {
    const root = getRepoRoot();
    const { createSaveEnvelope } = await importRepoModule(
      "pkgs/id-explorer/platforms/save-envelope.mjs",
    );
    const { descriptor: gbDesc } = await loadSystemAdapter(root, "gb");
    const { adapter: gbcAdapter, descriptor: gbcDesc } = await loadSystemAdapter(root, "gbc");
    assert.equal(gbDesc.profileId, "dmg-homebrew");
    assert.equal(gbcDesc.profileId, "cgb-homebrew");
    assert.equal(gbcAdapter.validate(new Uint8Array(16)).ok, false);

    const fixtures = loadSystemFixtures(root, "gbc");
    const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
    assert.ok(primary);
    assert.equal(gbcAdapter.load(primary.bytes, { cartId: "gbc/pos" }).ok, true);
    gbcAdapter.runFrame();
    const frameBefore = gbcAdapter.getDiagnostics().frameCount;
    const sha = sha256HexBytes(primary.bytes);

    // 1. Cross-system GB envelope MUST be rejected with system_mismatch without corrupting state.
    const gbEnvelope = createSaveEnvelope({
      systemId: "gb",
      profileId: gbDesc.profileId,
      cartId: "gb/other",
      sha256: sha,
      stateVersion: 1,
      payload: { regs: [0] },
    });
    const sysRes = gbcAdapter.restore(gbEnvelope);
    assert.equal(sysRes.ok, false, "GB save envelope must be rejected by GBC adapter");
    assert.equal(sysRes.code, "system_mismatch");
    assert.equal(gbcAdapter.getDiagnostics().loaded, true);
    assert.equal(gbcAdapter.getDiagnostics().frameCount, frameBefore);

    // 2. Same systemId ("gbc") with GB profileId ("dmg-homebrew") MUST fail with profile_mismatch.
    const crossProfileEnvelope = createSaveEnvelope({
      systemId: "gbc",
      profileId: gbDesc.profileId,
      cartId: "gbc/pos",
      sha256: sha,
      stateVersion: 1,
      payload: { regs: [1] },
    });
    const profRes = gbcAdapter.restore(crossProfileEnvelope);
    assert.equal(profRes.ok, false, "GB profileId save envelope must be rejected by GBC adapter");
    assert.equal(profRes.code, "profile_mismatch");
    assert.equal(gbcAdapter.getDiagnostics().loaded, true);
    assert.equal(gbcAdapter.getDiagnostics().frameCount, frameBefore);
    gbcAdapter.eject();
  },
);

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "#31718 gba rejects truncated, oversized, corrupt ROMs, and malicious WASM cores and operates firmware-free",
  ),
  async () => {
    const root = getRepoRoot();
    const { adapter, descriptor, mod } = await loadSystemAdapter(root, "gba");

    assert.equal(adapter.validate(new Uint8Array(0)).ok, false);
    assert.equal(adapter.validate(new Uint8Array(64)).ok, false);
    assert.equal(adapter.validate(new Uint8Array(descriptor.limits.maxRomBytes + 16)).ok, false);

    const fixtures = loadSystemFixtures(root, "gba");
    assert.ok(fixtures.negative.length >= 1, "gba must have >= 1 negative fixture");
    for (const neg of fixtures.negative) {
      if (!(neg.bytes instanceof Uint8Array)) continue;
      const val = adapter.validate(neg.bytes);
      if (val.ok) {
        assert.equal(adapter.load(neg.bytes, { cartId: "gba/neg" }).ok, false);
      }
    }

    // Exercise malicious WASM core fixtures through the actual GBA coreWasmBytes loader channel.
    const expectedCorePatterns = {
      "bad-import.wasm": /imports_forbidden/,
      "oversized-mem.wasm": /memory_too_large/,
      "start-section.wasm": /start_section_forbidden/,
    };
    const wasmNegs = fixtures.negative.filter((f) => f.file.endsWith(".wasm"));
    assert.equal(wasmNegs.length, 3, "gba must include all 3 negative WASM core fixtures");
    for (const negCore of wasmNegs) {
      assert.throws(
        () => mod.createAdapter({ coreWasmBytes: negCore.bytes }),
        expectedCorePatterns[negCore.file],
        `gba core fixture ${negCore.file} must fail closed at adapter construction`,
      );
    }
  },
);

// Some unlisted files are alternate valid encodings (e.g. a copier
// header on a SNES ROM). List the refusal oracles explicitly.
const refusalCodes = {
  dos: {
    "empty.com": "empty_rom",
    "oversized.com": "rom_too_large",
    "bad-mz.bin": "invalid_mz_exe",
    "mz-exe.com": "invalid_mz_exe",
    "elf-header.com": "invalid_format",
  },
  snes: {
    "empty.sfc": "empty_rom",
    "truncated.sfc": "truncated_rom",
    "bad-checksum.sfc": "bad_checksum",
    "bad-reset-vector.sfc": "invalid_reset_vector",
    "unsupported-hirom.sfc": "unsupported_hirom",
  },
  genesis: {
    "empty.md": "truncated_rom",
    "truncated.md": "truncated_rom",
    "bad-magic.md": "bad_magic",
    "bad-vector.md": "invalid_reset_vector",
    "bad-bounds.md": "invalid_rom_bounds",
  },
  psx: {
    "empty.exe": "empty_rom",
    "truncated.exe": "truncated_rom",
    "bad-magic.exe": "bad_magic",
    "bad-load-addr.exe": "invalid_load_addr",
  },
  n64: {
    "empty.z64": "empty_rom",
    "truncated.z64": "truncated_rom",
    "bad-magic.z64": "bad_magic",
    "bad-entry.z64": "invalid_entry_point",
    "swapped-v64.z64": "unsupported_byte_order",
    "little-n64.z64": "unsupported_byte_order",
  },
};

for (const [id, expected] of Object.entries(refusalCodes)) {
  test(
    oracleName("ORA-RETRO-HOMEBREW", id + " rejects malformed cartridges and invalid core fixtures"),
    async () => {
      const root = getRepoRoot();
      const { adapter, mod } = await loadSystemAdapter(root, id);
      const { negative } = loadSystemFixtures(root, id);
      const fixtures = new Map(negative.map((record) => [record.file, record.bytes]));
      for (const [file, code] of Object.entries(expected)) {
        const bytes = fixtures.get(file);
        assert.ok(bytes instanceof Uint8Array, id + ": missing " + file);
        for (const result of [adapter.validate(bytes), adapter.load(bytes, { cartId: id + "/invalid" })]) {
          assert.equal(result.ok, false, file);
          assert.equal(result.code, code, file);
        }
        assert.equal(adapter.getDiagnostics().loaded, false, file);
      }
      const validateCore = mod["validate" + id[0].toUpperCase() + id.slice(1) + "CoreWasm"];
      for (const [file, code] of Object.entries({
        "bad-import.wasm": "imports_forbidden",
        "oversized-mem.wasm": "memory_too_large",
        "start-section.wasm": "start_section_forbidden",
      })) {
        const bytes = fixtures.get(file);
        assert.ok(bytes instanceof Uint8Array, id + ": missing " + file);
        const result = validateCore(bytes);
        assert.equal(result.ok, false, file);
        assert.equal(result.code, code, file);
      }
    },
  );
}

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

    for (const systemId of RETRO_SYSTEMS) {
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
    "PBT (seeded): retro adapters reject malformed seeded inputs without throwing",
  ),
  async () => {
    const root = getRepoRoot();
    const rng = createSeededRng(0x31719);

    for (const systemId of RETRO_SYSTEMS) {
      const { adapter } = await loadSystemAdapter(root, systemId);
      for (let i = 0; i < 16; i += 1) {
        // A COM program has no magic bytes. A DOS negative must instead
        // have a recognized MZ signature and an incomplete 28-byte header.
        const len = systemId === "dos" ? rng.int(2, 27) : rng.int(1, 256);
        const junk = rng.bytes(len);
        if (systemId === "dos") junk.set(i % 2 ? [0x4d, 0x5a] : [0x5a, 0x4d]);
        const val = adapter.validate(junk);
        if (systemId === "dos") assert.equal(val.code, "invalid_mz_exe");
        assert.equal(
          val.ok,
          false,
          `${systemId} trial ${i}: random ${len}B garbage must fail validate()`,
        );
      }
    }
  },
);
