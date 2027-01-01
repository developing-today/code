// Tier 1 — Area 6: Retro hardware homebrew lifecycle and notices (#31813).

import assert from "node:assert/strict";
import { existsSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { getRepoRoot, importRepoModule, oracleName } from "../helpers/env.mjs";
import {
  assertCompactTypedFrame,
  loadAndCheckSystemNotice,
  loadSystemAdapter,
  loadSystemFixtures,
  resolveFirstRepoFile,
  RETRO_SYSTEMS,
  SYSTEM_SPECS,
} from "../helpers/systems.mjs";

const FORBIDDEN_BIOS_FILENAMES = new Set([
  "gba_bios.bin",
  "dmg_boot.bin",
  "dmg_rom.bin",
  "cgb_bios.bin",
  "cgb_boot.bin",
  "sgb_bios.bin",
  "bios.bin",
]);

const FORBIDDEN_BIOS_FILENAME_RE =
  /\b(?:gba_bios|dmg_boot|dmg_rom|cgb_bios|cgb_boot|sgb_bios)\.bin\b/i;

const NON_NEGATED_PROPRIETARY_BIOS_RE =
  /(?<!\b(?:zero|no|without)\s+(?:proprietary\s+)?)\b(?:nintendo|sega|sony|proprietary)\s+bios\b/i;

test(
  oracleName("ORA-LIC-POLICY", "negation only applies to the adjacent BIOS claim"),
  () => {
    for (const vendor of ["Nintendo", "Sega", "Sony"]) {
      const claim = vendor + " BIOS";
      assert.equal(NON_NEGATED_PROPRIETARY_BIOS_RE.test("zero proprietary " + claim), false);
      assert.equal(NON_NEGATED_PROPRIETARY_BIOS_RE.test("without " + claim), false);
      assert.equal(NON_NEGATED_PROPRIETARY_BIOS_RE.test("includes proprietary " + claim), true);
      assert.equal(NON_NEGATED_PROPRIETARY_BIOS_RE.test("no ROMs, includes " + claim), true);
      assert.equal(NON_NEGATED_PROPRIETARY_BIOS_RE.test("zero " + claim + ", includes proprietary BIOS"), true);
    }
  },
);

function walkFiles(dir) {
  const out = [];
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir)) {
    const abs = path.join(dir, entry);
    const st = statSync(abs);
    if (st.isDirectory()) {
      out.push(...walkFiles(abs));
    } else if (st.isFile()) {
      out.push(abs);
    }
  }
  return out;
}

for (const systemId of RETRO_SYSTEMS) {
  const spec = SYSTEM_SPECS[systemId];
  test(
    oracleName(
      "ORA-RETRO-HOMEBREW",
      `${spec.issue} ${systemId} adapter executes original homebrew fixture through Contract #3 lifecycle, TOML & notice`,
    ),
    async () => {
      const root = getRepoRoot();
      const { validateDiagnostics } = await importRepoModule(
        "pkgs/id-explorer/platforms/adapter-contract.mjs",
      );
      const { validateSaveEnvelope } = await importRepoModule(
        "pkgs/id-explorer/platforms/save-envelope.mjs",
      );

      // 1. TOML declaration & authoritative notice check (incl. GBA MPL-2.0 source offer).
      const toml = resolveFirstRepoFile(root, spec.tomlPaths);
      assert.ok(
        toml,
        `Missing cartridge-machine TOML for retro system '${systemId}' (${spec.issue}); checked: ${spec.tomlPaths.join(", ")}`,
      );
      const { notice } = loadAndCheckSystemNotice(root, systemId);
      assert.ok(
        spec.allowedSpdx.some((allowed) => String(notice.spdx).includes(allowed)),
        `${systemId} notice SPDX '${notice.spdx}' expected one of [${spec.allowedSpdx.join(", ")}]`,
      );

      // 2. Public Contract #3 adapter.
      const { adapter, descriptor } = await loadSystemAdapter(root, systemId);
      assert.equal(descriptor.systemId, systemId);
      assert.equal(descriptor.capabilities.display, "framebuffer");
      assert.ok(
        descriptor.capabilities.stepMode === "frame" ||
          descriptor.capabilities.stepMode === "instruction",
        `${systemId}: stepMode must be 'frame' or 'instruction', got '${descriptor.capabilities.stepMode}'`,
      );

      // 3. Original homebrew fixture validation & execution.
      const fixtures = loadSystemFixtures(root, systemId);
      const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
      assert.ok(primary, `${systemId}: missing positive original homebrew fixture`);

      if (systemId === "nes") {
        // iNES / NES 2.0 magic header: "NES\x1a"
        assert.deepEqual(
          [...primary.bytes.slice(0, 4)],
          [0x4e, 0x45, 0x53, 0x1a],
          "NES homebrew fixture must begin with iNES/NES 2.0 header 'NES\\x1a'",
        );
      }

      const val = adapter.validate(primary.bytes);
      assert.equal(val.ok, true, `${systemId}: validate() failed: ${val?.code} ${val?.reason}`);
      assert.equal(val.digest, primary.sha256);

      const loadRes = adapter.load(primary.bytes, {
        cartId: primary.entry?.cartridgeId || `${systemId}/homebrew`,
      });
      assert.equal(loadRes.ok, true, `${systemId}: load() failed: ${loadRes?.code} ${loadRes?.reason}`);

      const before = adapter.getDiagnostics().frameCount;
      const run1 = adapter.runFrame();
      assert.equal(run1.ok, true, `${systemId}: runFrame() failed`);
      if (descriptor.capabilities.stepMode === "instruction") {
        const stepRes = adapter.step();
        assert.equal(
          stepRes.ok,
          true,
          `${systemId}: instruction step() failed: ${stepRes?.code} ${stepRes?.reason}`,
        );
      }
      adapter.keyDown(spec.sampleKey);
      const run2 = adapter.runFrame();
      assert.equal(run2.ok, true, `${systemId}: runFrame() with controller input failed`);
      adapter.keyUp(spec.sampleKey);

      assert.ok(adapter.getDiagnostics().frameCount > before, systemId + ": frames did not advance");
      assertCompactTypedFrame(adapter.getFrame(), descriptor, `${systemId}/${primary.file}`);

      // 4. Snapshot/restore, resetSameRom, diagnostics, eject.
      if (descriptor.capabilities.save) {
        const snap = adapter.snapshot();
        assert.equal(snap.ok, true, `${systemId}: snapshot() failed`);
        const envCheck = validateSaveEnvelope(snap.envelope, {
          systemId: descriptor.systemId,
          profileId: descriptor.profileId,
          sha256: primary.sha256,
        });
        assert.equal(envCheck.ok, true, `${systemId}: snapshot envelope invalid: ${envCheck.reason}`);
        assert.equal(adapter.restore(snap.envelope).ok, true, `${systemId}: restore() failed`);
      }

      if (descriptor.capabilities.resetSameRom) {
        assert.equal(adapter.resetSameRom().ok, true, `${systemId}: resetSameRom() failed`);
        assert.equal(adapter.runFrame().ok, true, `${systemId}: post-reset runFrame() failed`);
      }

      const diag = adapter.getDiagnostics();
      assert.equal(validateDiagnostics(diag).ok, true);
      adapter.eject();
      assert.equal(adapter.getDiagnostics().loaded, false);
    },
  );
}

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "every retro system exports Contract #3 createAdapter and uses a framebuffer",
  ),
  async () => {
    const root = getRepoRoot();
    const errors = [];
    const declared = Object.keys(SYSTEM_SPECS).filter((id) => SYSTEM_SPECS[id].category === "retro");
    assert.deepEqual([...RETRO_SYSTEMS].sort(), declared.sort());

    for (const systemId of RETRO_SYSTEMS) {
      try {
        const loaded = await loadSystemAdapter(root, systemId);
        if (!loaded.hasStandardCreateAdapter) {
          errors.push(`${systemId}: missing standard createAdapter export (found ${loaded.factoryName})`);
        }
        assert.equal(loaded.descriptor.capabilities.display, "framebuffer");
      } catch (err) {
        errors.push(`${systemId}: ${err instanceof Error ? err.message : String(err)}`);
      }
    }

    assert.deepEqual(
      errors,
      [],
      `Retro hardware Contract #3 gaps:\n${errors.join("\n")}`,
    );
  },
);

test(
  oracleName(
    "ORA-LIC-POLICY",
    "retro homebrew notices enforce zero NC/GPL, zero proprietary BIOS/ROM provenance, and MPL-2.0 source offer for GBA",
  ),
  () => {
    const root = getRepoRoot();
    for (const systemId of RETRO_SYSTEMS) {
      const spec = SYSTEM_SPECS[systemId];
      const { notice, rel } = loadAndCheckSystemNotice(root, systemId);
      assert.equal(notice.commercialUse, true, `${rel}: commercialUse must be true`);

      // 1. Reject forbidden BIOS binary filenames anywhere in the system's fixture tree on disk.
      const fixtureDir = resolveFirstRepoFile(root, spec.fixtureDirs);
      if (fixtureDir) {
        for (const filePath of walkFiles(fixtureDir.abs)) {
          const base = path.basename(filePath).toLowerCase();
          assert.equal(
            FORBIDDEN_BIOS_FILENAMES.has(base),
            false,
            `${systemId}: forbidden proprietary BIOS binary found on disk: ${filePath}`,
          );
        }
      }

      // 2. Reject BIOS binary filenames or proprietary BIOS claims in structured provenance fields.
      for (const field of ["component", "licenseFile", "upstreamUrl", "attribution"]) {
        const val = String(notice[field] || "");
        assert.equal(
          FORBIDDEN_BIOS_FILENAME_RE.test(val),
          false,
          `${rel}: field '${field}' must not reference proprietary BIOS binaries`,
        );
        assert.equal(
          NON_NEGATED_PROPRIETARY_BIOS_RE.test(val),
          false,
          `${rel}: field '${field}' must not claim proprietary BIOS provenance`,
        );
      }

      // 3. In evidence prose, allow honest negated statements ("zero proprietary BIOS", "zero Nintendo BIOS")
      // while still rejecting non-negated proprietary BIOS claims or BIOS binary filenames.
      const evidence = String(notice.evidence || "");
      assert.equal(
        NON_NEGATED_PROPRIETARY_BIOS_RE.test(evidence),
        false,
        `${rel}: evidence contains non-negated proprietary BIOS claim`,
      );
      assert.equal(
        /(?<!\b(?:zero|no|without)\s+)\b(?:gba_bios|dmg_boot|dmg_rom|cgb_bios|cgb_boot|sgb_bios)\.bin\b/i.test(
          evidence,
        ),
        false,
        `${rel}: evidence references proprietary BIOS binary filename`,
      );
    }
  },
);
