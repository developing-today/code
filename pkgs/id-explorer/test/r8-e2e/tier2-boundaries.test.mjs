// Round 8 E2E Suite — Tier 2: Boundary & Corner Cases (Fail-Closed Security & Edge Cases)
// Independent opaque-box tests derived strictly from ORIGINAL_REQUEST.md and PROJECT_R8.md.
// Every test dynamically loads its contract module inside the test body so the suite
// runs cleanly in isolation under plain `node --test` without top-level import crashes.

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  ALL_25_SYSTEMS,
  DOS_PROBE_CONSTANTS,
  NES_PROBE_CONSTANTS,
  buildCorruptMzExe,
  buildMinimalGbaMode5Rom,
  buildMinimalNesRom,
  buildMinimalWasm4Cart,
  buildMinimalWasmLoopCart,
  buildMinimalWasmOobCart,
  buildValidMzExe,
  catalogDb,
  createEd25519Keypair,
  createEd25519RunEnv,
  createFakeDom,
  createMockD1Database,
  createMockR2Bucket,
  createMockStorage,
  createSystemAdapter,
  readRepoJson,
  readRepoText,
  requireModule,
  sha256Hex,
  stripJsComments,
} from "./harness.mjs";

const ORIGIN = "https://launchpad.example.test";
const TEST_ACTOR = Object.freeze({
  id: "u-" + "a1".repeat(32),
  guest: false,
  admin: false,
});

// Helper: assert an async call fails closed (either rejects/throws OR returns { ok: false }).
async function assertFailsClosed(label, fn) {
  let threw = false;
  let result;
  try {
    result = await fn();
  } catch (err) {
    threw = true;
    assert.ok(
      err && (err instanceof Error || typeof err.message === "string"),
      `${label}: expected structured error on rejection`,
    );
  }
  if (!threw) {
    assert.equal(
      result?.ok,
      false,
      `${label}: expected fail-closed rejection or { ok: false }, got ${JSON.stringify(result)}`,
    );
  }
}

// Helper: flip one hex nibble in a 128-hex Ed25519 signature string.
function corruptHexSignature(sigHex) {
  assert.equal(typeof sigHex, "string");
  assert.ok(sigHex.length >= 2);
  const first = sigHex[0] === "a" ? "b" : "a";
  return first + sigHex.slice(1);
}

// Helper: extract a balanced `{ ... }` function/block body starting at or after anchorIndex.
function extractBraceBlock(source, anchorIndex) {
  const openIdx = source.indexOf("{", anchorIndex);
  if (openIdx === -1) return "";
  let depth = 0;
  let inSingle = false;
  let inDouble = false;
  let inTemplate = false;
  let escaped = false;
  for (let i = openIdx; i < source.length; i += 1) {
    const ch = source[i];
    if (escaped) {
      escaped = false;
      continue;
    }
    if (ch === "\\" && (inSingle || inDouble || inTemplate)) {
      escaped = true;
      continue;
    }
    if (!inDouble && !inTemplate && ch === "'") {
      inSingle = !inSingle;
      continue;
    }
    if (!inSingle && !inTemplate && ch === '"') {
      inDouble = !inDouble;
      continue;
    }
    if (!inSingle && !inDouble && ch === "`") {
      inTemplate = !inTemplate;
      continue;
    }
    if (inSingle || inDouble || inTemplate) continue;
    if (ch === "{") depth += 1;
    else if (ch === "}") {
      depth -= 1;
      if (depth === 0) return source.slice(openIdx, i + 1);
    }
  }
  return "";
}

// ---------------------------------------------------------------------------
// 1. Finding #2 — Forged / Tampered / Future-Skewed / Non-Positive buildProof Rejection
// ---------------------------------------------------------------------------
test("Tier 2.1 (Finding #2): forged, tampered, wrong-key, future-skewed (>60s), and non-positive-timestamp Ed25519 buildProofs fail closed for both Roc and isolated cartridges", async () => {
  const compileServiceMod = await requireModule("src/compile-service.mjs", [
    "createLiveCompileService",
  ]);
  const sourceCompileMod = await requireModule("src/source-compile.mjs", [
    "compileSource",
  ]);
  const cartCompilerMod = await requireModule("platforms/cartridge-compiler.mjs", [
    "prepareCartridgeIsolatedBuild",
    "buildCartridgeProofStatement",
  ]);

  const { createLiveCompileService } = compileServiceMod;
  const { compileSource } = sourceCompileMod;
  const { prepareCartridgeIsolatedBuild, buildCartridgeProofStatement } = cartCompilerMod;

  async function makeRocProofStatement(buildPlan, artifactBytes, at) {
    if (typeof sourceCompileMod.buildRocSourcePlanProofStatement === "function") {
      return sourceCompileMod.buildRocSourcePlanProofStatement(buildPlan, artifactBytes, at);
    }
    return JSON.stringify({
      schema: buildPlan.schema || "id.roc.source-plan/v1",
      planKey: buildPlan.planKey,
      profile: buildPlan.profile,
      artifactSha256: sha256Hex(artifactBytes),
      sizeBytes: artifactBytes.byteLength,
      at,
    });
  }

  // Unconfigured or malformed builder key must fail closed (return null).
  assert.equal(createLiveCompileService({}), null, "empty env must not synthesize a compileService");
  assert.equal(
    createLiveCompileService({ COMPILE_BUILDER_PUBLIC_KEY: "not-hex-64" }),
    null,
    "malformed builder public key must fail closed",
  );

  const trustedKp = createEd25519Keypair();
  const rogueKp = createEd25519Keypair();
  const service = createLiveCompileService({
    COMPILE_BUILDER_PUBLIC_KEY: trustedKp.publicKeyHex,
  });
  assert.ok(service && service.builder === trustedKp.publicKeyHex, "valid builder key must produce compileService");

  const now = Date.now();

  // --- Part A: Isolated Cartridge (`id.cartridge.build-proof/v1`) on wasm4 (.zig) ---
  const zigFiles = [{ path: "src/main.zig", content: "export fn update() void {}\n" }];
  const prepCart = prepareCartridgeIsolatedBuild({
    systemId: "wasm4",
    files: zigFiles,
    service,
  });
  assert.equal(prepCart.ok, true, "prepareCartridgeIsolatedBuild must succeed for wasm4 .zig");

  const validCartBytes = buildMinimalWasm4Cart({ scoreValue: 77, writeDisk: true });
  const validCartRecord = buildCartridgeProofStatement(prepCart.buildPlan, validCartBytes, now);
  const validCartSig = trustedKp.sign(validCartRecord);

  // Positive control: validly signed cartridge proof is admitted.
  const admittedCart = await compileSource({
    targetKind: "cartridge",
    systemId: "wasm4",
    files: zigFiles,
    spdx: "MIT",
    service,
    buildProof: {
      record: validCartRecord,
      signature: validCartSig,
      bytes: validCartBytes,
    },
  });
  assert.equal(admittedCart.ok, true, "validly signed cartridge buildProof must be admitted");
  assert.equal(admittedCart.status, "compiled");

  // Tampered artifact bytes with original valid signature.
  const tamperedCartBytes = validCartBytes.slice();
  tamperedCartBytes[tamperedCartBytes.length - 1] ^= 0xff;
  await assertFailsClosed("cartridge tampered bytes", () =>
    compileSource({
      targetKind: "cartridge",
      systemId: "wasm4",
      files: zigFiles,
      spdx: "MIT",
      service,
      buildProof: {
        record: validCartRecord,
        signature: validCartSig,
        bytes: tamperedCartBytes,
      },
    }),
  );

  // Forged / mutated signature hex.
  await assertFailsClosed("cartridge forged signature", () =>
    compileSource({
      targetKind: "cartridge",
      systemId: "wasm4",
      files: zigFiles,
      spdx: "MIT",
      service,
      buildProof: {
        record: validCartRecord,
        signature: corruptHexSignature(validCartSig),
        bytes: validCartBytes,
      },
    }),
  );

  // Wrong signing key (signed by rogueKp instead of trustedKp).
  const rogueCartSig = rogueKp.sign(validCartRecord);
  await assertFailsClosed("cartridge wrong key", () =>
    compileSource({
      targetKind: "cartridge",
      systemId: "wasm4",
      files: zigFiles,
      spdx: "MIT",
      service,
      buildProof: {
        record: validCartRecord,
        signature: rogueCartSig,
        bytes: validCartBytes,
      },
    }),
  );

  // Future timestamp skew (>60s ahead) and forged non-positive timestamps (at: 0, at: -1000).
  // Note: admitCartridgeIsolatedBuild deliberately allows past timestamps (at > 0 && at <= now + 60_000),
  // and buildCartridgeProofStatement throws synchronously on at <= 0, so we patch `at` directly onto
  // the JSON proof record and verify compileSource fails closed.
  const futureCartRec = buildCartridgeProofStatement(prepCart.buildPlan, validCartBytes, now + 120_000);
  const parsedValidCart = JSON.parse(validCartRecord);
  for (const [label, skewedRec] of [
    ["cartridge future timestamp (+120s skew)", futureCartRec],
    ["cartridge non-positive timestamp (at: 0)", JSON.stringify({ ...parsedValidCart, at: 0 })],
    ["cartridge negative timestamp (at: -1000)", JSON.stringify({ ...parsedValidCart, at: -1000 })],
  ]) {
    const skewedSig = trustedKp.sign(skewedRec);
    await assertFailsClosed(label, () =>
      compileSource({
        targetKind: "cartridge",
        systemId: "wasm4",
        files: zigFiles,
        spdx: "MIT",
        service,
        buildProof: {
          record: skewedRec,
          signature: skewedSig,
          bytes: validCartBytes,
        },
      }),
    );
  }

  // --- Part B: Roc Source Plan (`id.roc.source-plan/v1`) ---
  const rocFiles = [
    {
      path: "apps/r8boundary/web/main.roc",
      content: 'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }\nprogram = 1\n',
    },
  ];
  const rocPlanRes = await compileSource({
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: rocFiles,
    appId: "boundary-roc-app",
    spdx: "MIT OR Apache-2.0",
    service,
  });
  assert.equal(rocPlanRes.status, "isolated-build-required");
  assert.ok(rocPlanRes.buildPlan, "Roc compileSource without proof must return buildPlan");

  const validRocWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const validRocRecord = await makeRocProofStatement(rocPlanRes.buildPlan, validRocWasm, now);
  const validRocSig = trustedKp.sign(validRocRecord);

  // Positive control: validly signed Roc source-plan proof is admitted.
  const admittedRoc = await compileSource({
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: rocFiles,
    appId: "boundary-roc-app",
    spdx: "MIT OR Apache-2.0",
    service,
    buildProof: {
      record: validRocRecord,
      signature: validRocSig,
      bytes: validRocWasm,
    },
  });
  assert.equal(admittedRoc.ok, true, "validly signed Roc buildProof must be admitted");
  assert.equal(admittedRoc.status, "compiled");

  // Tampered Roc WASM bytes.
  const tamperedRocWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x01]);
  await assertFailsClosed("roc tampered bytes", () =>
    compileSource({
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: rocFiles,
      appId: "boundary-roc-app",
      spdx: "MIT OR Apache-2.0",
      service,
      buildProof: {
        record: validRocRecord,
        signature: validRocSig,
        bytes: tamperedRocWasm,
      },
    }),
  );

  // Forged Roc signature.
  await assertFailsClosed("roc forged signature", () =>
    compileSource({
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: rocFiles,
      appId: "boundary-roc-app",
      spdx: "MIT OR Apache-2.0",
      service,
      buildProof: {
        record: validRocRecord,
        signature: corruptHexSignature(validRocSig),
        bytes: validRocWasm,
      },
    }),
  );

  // Wrong signing key for Roc proof.
  const rogueRocSig = rogueKp.sign(validRocRecord);
  await assertFailsClosed("roc wrong key", () =>
    compileSource({
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: rocFiles,
      appId: "boundary-roc-app",
      spdx: "MIT OR Apache-2.0",
      service,
      buildProof: {
        record: validRocRecord,
        signature: rogueRocSig,
        bytes: validRocWasm,
      },
    }),
  );

  // Non-WASM bytes even if validly signed by trusted builder.
  const nonWasmBytes = new Uint8Array([0xde, 0xad, 0xbe, 0xef, 0x01, 0x02, 0x03, 0x04]);
  const parsedValidRoc = JSON.parse(validRocRecord);
  const nonWasmRec = JSON.stringify({
    ...parsedValidRoc,
    artifactSha256: sha256Hex(nonWasmBytes),
    sizeBytes: nonWasmBytes.byteLength,
  });
  const nonWasmSig = trustedKp.sign(nonWasmRec);
  await assertFailsClosed("roc non-wasm artifact bytes", () =>
    compileSource({
      targetKind: "roc",
      profile: "roc-web-wasm",
      files: rocFiles,
      appId: "boundary-roc-app",
      spdx: "MIT OR Apache-2.0",
      service,
      buildProof: {
        record: nonWasmRec,
        signature: nonWasmSig,
        bytes: nonWasmBytes,
      },
    }),
  );

  // Future skewed (>60s), non-positive (at: 0), and malformed JSON record for Roc proof.
  for (const [label, skewedRec] of [
    ["roc future timestamp (+120s skew)", JSON.stringify({ ...parsedValidRoc, at: now + 120_000 })],
    ["roc non-positive timestamp (at: 0)", JSON.stringify({ ...parsedValidRoc, at: 0 })],
    ["roc malformed JSON record", "{not-valid-json"],
  ]) {
    const skewedSig = trustedKp.sign(skewedRec);
    await assertFailsClosed(label, () =>
      compileSource({
        targetKind: "roc",
        profile: "roc-web-wasm",
        files: rocFiles,
        appId: "boundary-roc-app",
        spdx: "MIT OR Apache-2.0",
        service,
        buildProof: {
          record: skewedRec,
          signature: skewedSig,
          bytes: validRocWasm,
        },
      }),
    );
  }
});

// ---------------------------------------------------------------------------
// 2. Finding #7 (DOS) — Corrupt MZ .EXE Header Rejection (vs Valid MZ Boundary)
// ---------------------------------------------------------------------------
test("Tier 2.2 (Finding #7 — DOS): corrupt/truncated MZ .EXE headers fail closed with structured error while valid MZ .EXE loads cleanly", async () => {
  const adapter = await createSystemAdapter("dos");
  try {
    // Positive boundary: valid 32-byte MZ .EXE with 1 relocation must load, relocate, and execute cleanly
    // (ensuring the corrupt check below isn't merely blanket-rejecting all MZ files or using a no-op loader).
    const validExe = buildValidMzExe({ message: "R8OK" });
    const validRes = adapter.load(validExe, { filename: "valid.exe" });
    assert.equal(
      validRes.ok,
      true,
      `Valid MZ .EXE must be accepted by upgraded DOS adapter, got: ${JSON.stringify(validRes)}`,
    );
    for (let f = 0; f < 3; f += 1) {
      assert.notEqual(adapter.runFrame()?.ok, false, `Valid MZ .EXE runFrame #${f + 1} failed`);
    }
    const cpuByte = adapter.readMemory(DOS_PROBE_CONSTANTS.CPU_SENTINEL_ADDR, 1)[0];
    const relocByte = adapter.readMemory(DOS_PROBE_CONSTANTS.RELOC_OK_ADDR, 1)[0];
    const fsByte = adapter.readMemory(DOS_PROBE_CONSTANTS.FS_OK_ADDR, 1)[0];
    assert.equal(cpuByte, DOS_PROBE_CONSTANTS.CPU_SENTINEL_VALUE, "Valid MZ .EXE must execute 8086 entry point");
    assert.equal(relocByte, DOS_PROBE_CONSTANTS.RELOC_OK_VALUE, "Valid MZ .EXE must apply MZ relocation table");
    assert.equal(fsByte, DOS_PROBE_CONSTANTS.FS_OK_VALUE, "Valid MZ .EXE must pass sandboxed INT 21h FS round-trip");

    // Negative boundary 1: corrupt MZ header with out-of-bounds e_cparhdr and relocation table.
    const corruptExe = buildCorruptMzExe();
    const corruptRes = adapter.load(corruptExe, { filename: "corrupt.exe" });
    assert.equal(corruptRes.ok, false, "Corrupt MZ .EXE must fail closed");
    assert.equal(typeof corruptRes.code, "string", "Corrupt MZ rejection must include structured error code");
    assert.ok(corruptRes.code.length > 0, "Structured error code must be non-empty");
    assert.notEqual(
      corruptRes.code,
      "unsupported_mz_exe",
      "Corrupt MZ must fail due to header/relocation validation, not blanket unsupported_mz_exe",
    );
    assert.equal(typeof corruptRes.reason, "string", "Corrupt MZ rejection must include structured reason");

    // Negative boundary 2: truncated 10-byte MZ header (< 28-byte minimum MZ header).
    const truncatedMz = new Uint8Array([0x4d, 0x5a, 0x0a, 0x00, 0x01, 0x00, 0x00, 0x00, 0x02, 0x00]);
    const truncRes = adapter.load(truncatedMz, { filename: "truncated.exe" });
    assert.equal(truncRes.ok, false, "Truncated MZ header must fail closed");
    assert.equal(typeof truncRes.code, "string");
    assert.notEqual(truncRes.code, "unsupported_mz_exe");

    // Adapter must remain safe (no crash/OOB) if runFrame() is called after a rejected load.
    const freshAdapter = await createSystemAdapter("dos");
    try {
      const rej = freshAdapter.load(corruptExe, { filename: "corrupt.exe" });
      assert.equal(rej.ok, false);
      const stepRes = freshAdapter.runFrame();
      assert.equal(
        stepRes?.ok === true,
        false,
        "DOS adapter must not execute garbage after rejecting a corrupt MZ .EXE",
      );
    } finally {
      freshAdapter.dispose?.();
    }
  } finally {
    adapter.dispose?.();
  }
});

// ---------------------------------------------------------------------------
// 3. Finding #7 (NES) — Unsupported Mapper 99 Rejection vs Mappers 1, 4, 7
// ---------------------------------------------------------------------------
test("Tier 2.3 (Finding #7 — NES): unsupported Mapper 99 fails closed with unsupported_mapper while Mappers 1, 4, and 7 are accepted", async () => {
  const nesMod = await requireModule("platforms/adapters/nes.mjs", [
    "validateNesRom",
    "NES_SUPPORTED_MAPPERS",
  ]);
  const { validateNesRom, NES_SUPPORTED_MAPPERS } = nesMod;

  // Exact positive boundary: Mappers 1 (MMC1), 4 (MMC3), and 7 (AxROM) must be accepted.
  for (const mapper of [1, 4, 7]) {
    assert.ok(
      NES_SUPPORTED_MAPPERS.includes(mapper),
      `NES_SUPPORTED_MAPPERS must include Mapper ${mapper}, got [${NES_SUPPORTED_MAPPERS.join(", ")}]`,
    );
    const rom = buildMinimalNesRom(mapper);
    const valRes = validateNesRom(rom);
    assert.equal(
      valRes.ok,
      true,
      `validateNesRom must accept Mapper ${mapper}, got: ${JSON.stringify(valRes)}`,
    );
    assert.equal(valRes.mapper, mapper);

    const adapter = await createSystemAdapter("nes");
    try {
      const loadFn = typeof adapter.loadRom === "function" ? adapter.loadRom.bind(adapter) : adapter.load.bind(adapter);
      const loadRes = loadFn(rom);
      assert.equal(
        loadRes.ok,
        true,
        `NES adapter must load Mapper ${mapper}, got: ${JSON.stringify(loadRes)}`,
      );
      for (let f = 0; f < 4; f += 1) {
        const frameRes = adapter.runFrame();
        assert.equal(frameRes.ok, true, `NES Mapper ${mapper} must step cleanly without fault (frame ${f + 1})`);
      }
      const probeRam = adapter.readMemory(NES_PROBE_CONSTANTS.CPU_SENTINEL_ADDR, 5);
      const cpuSentinel = probeRam[0];
      const bankMarker = probeRam[NES_PROBE_CONSTANTS.BANK_MARKER_ADDR - NES_PROBE_CONSTANTS.CPU_SENTINEL_ADDR];
      const irqMarker = probeRam[NES_PROBE_CONSTANTS.MMC3_IRQ_MARKER_ADDR - NES_PROBE_CONSTANTS.CPU_SENTINEL_ADDR];
      const irqCount = probeRam[NES_PROBE_CONSTANTS.MMC3_IRQ_COUNT_ADDR - NES_PROBE_CONSTANTS.CPU_SENTINEL_ADDR];
      const bank0Check = probeRam[NES_PROBE_CONSTANTS.BANK0_CHECK_ADDR - NES_PROBE_CONSTANTS.CPU_SENTINEL_ADDR];
      assert.equal(
        cpuSentinel,
        NES_PROBE_CONSTANTS.CPU_SENTINEL_VALUE,
        `NES Mapper ${mapper} 6502 CPU must execute probe reset code`,
      );
      assert.equal(
        bank0Check,
        NES_PROBE_CONSTANTS.BANK0_MARKER,
        `NES Mapper ${mapper} must read bank 0 marker 0xB1 before bank switch`,
      );
      assert.equal(
        bankMarker,
        NES_PROBE_CONSTANTS.MAPPER_EXPECTED_MARKERS[mapper],
        `NES Mapper ${mapper} must actually switch PRG bank at $8000 (expected 0x${NES_PROBE_CONSTANTS.MAPPER_EXPECTED_MARKERS[mapper].toString(16)}, got 0x${(bankMarker ?? 0).toString(16)})`,
      );
      if (mapper === 4) {
        assert.equal(
          irqMarker,
          NES_PROBE_CONSTANTS.MMC3_IRQ_EXPECTED,
          `NES Mapper 4 (MMC3) must fire scanline IRQ vector ($E100), got marker 0x${(irqMarker ?? 0).toString(16)}`,
        );
        assert.ok(irqCount >= 1, `NES Mapper 4 (MMC3) IRQ count must be >= 1, got ${irqCount}`);
      }
    } finally {
      adapter.dispose?.();
    }
  }

  // Exact negative boundary: unsupported Mapper 99 must fail closed with `unsupported_mapper`.
  const unsupportedRom = buildMinimalNesRom(99);
  const badVal = validateNesRom(unsupportedRom);
  assert.equal(badVal.ok, false, "validateNesRom must reject Mapper 99");
  assert.equal(badVal.code, "unsupported_mapper");

  const nesAdapter = await createSystemAdapter("nes");
  try {
    const loadFn =
      typeof nesAdapter.loadRom === "function" ? nesAdapter.loadRom.bind(nesAdapter) : nesAdapter.load.bind(nesAdapter);
    const badLoad = loadFn(unsupportedRom);
    assert.equal(badLoad.ok, false, "NES adapter must reject Mapper 99 fail-closed");
    assert.equal(badLoad.code, "unsupported_mapper");
  } finally {
    nesAdapter.dispose?.();
  }
});

// ---------------------------------------------------------------------------
// 4. Finding #11 — Unconfigured vs Verified ROM Self-Reported Gating & Override
// ---------------------------------------------------------------------------
test("Tier 2.4 (Finding #11): unconfigured new ROM defaults defaultIncludeSelfReported=true (still segregated from rows[]), honors explicit includeSelfReported=0, and hides self-reported by default on verified RAM-watch and verified_roc apps", async (t) => {
  const leagueMod = await requireModule("src/league.mjs", ["leagueResponse"]);
  const { leagueResponse } = leagueMod;

  const storage = createMockStorage();
  t.after(() => storage.close());
  const env = {};

  async function callLeague(queryStr, body = undefined) {
    const isPost = body !== undefined;
    const raw = isPost ? JSON.stringify(body) : undefined;
    const req = new Request(`${ORIGIN}/try/league/api?${queryStr}`, {
      method: isPost ? "POST" : "GET",
      headers: isPost
        ? {
            origin: ORIGIN,
            "content-type": "application/json",
            "content-length": String(Buffer.byteLength(raw)),
          }
        : {},
      body: raw,
    });
    const res = await leagueResponse(req, storage, TEST_ACTOR, () => true, env);
    return { status: res.status, body: await res.json() };
  }

  // 1) Unconfigured new ROM (no RAM-watch descriptor, no native verified_roc validator).
  const unconfiguredScope = "nes/sha256-deadbeefcafebabe1234567890abcdef";
  const subUnconf = await callLeague(`scope=${encodeURIComponent(unconfiguredScope)}`, {
    op: "submit_self_reported",
    score: 2450,
  });
  assert.equal(subUnconf.status, 200, `self-reported submit failed: ${JSON.stringify(subUnconf.body)}`);

  // Default GET without query params -> defaultIncludeSelfReported === true, rows[] stays [], selfReportedRows populated.
  const unconfDefault = await callLeague(`scope=${encodeURIComponent(unconfiguredScope)}`);
  assert.equal(unconfDefault.status, 200);
  assert.equal(
    unconfDefault.body.defaultIncludeSelfReported,
    true,
    "Unconfigured new ROM without query params must set defaultIncludeSelfReported=true",
  );
  assert.deepEqual(
    unconfDefault.body.rows,
    [],
    "Unverified self-reported rows must NEVER mix into verified rows[]",
  );
  assert.equal(unconfDefault.body.selfReportedRows.length, 1, "selfReportedRows must be populated by default");
  assert.equal(unconfDefault.body.selfReportedRows[0].score, 2450);

  // Explicit `?includeSelfReported=0` on that SAME unconfigured ROM -> caller intent MUST win!
  const unconfOptOut = await callLeague(`scope=${encodeURIComponent(unconfiguredScope)}&includeSelfReported=0`);
  assert.equal(unconfOptOut.status, 200);
  assert.deepEqual(
    unconfOptOut.body.selfReportedRows,
    [],
    "Explicit ?includeSelfReported=0 must hide selfReportedRows even on an unconfigured ROM",
  );
  assert.deepEqual(unconfOptOut.body.rows, []);

  // 2) Configured RAM-watch cartridge (`wasm4/counter-save`) -> hidden by default.
  const ramWatchScope = "wasm4/counter-save";
  const subWatch = await callLeague(`scope=${encodeURIComponent(ramWatchScope)}`, {
    op: "submit_self_reported",
    score: 99,
  });
  assert.equal(subWatch.status, 200);

  const watchDefault = await callLeague(`scope=${encodeURIComponent(ramWatchScope)}`);
  assert.equal(watchDefault.status, 200);
  assert.equal(
    watchDefault.body.defaultIncludeSelfReported,
    false,
    "Configured RAM-watch cartridge must set defaultIncludeSelfReported=false",
  );
  assert.deepEqual(watchDefault.body.selfReportedRows, [], "RAM-watch cartridge must hide selfReportedRows by default");
  assert.deepEqual(watchDefault.body.rows, []);

  // 3) Native `verified_roc` app (`asteroids`) -> hidden by default, still inspectable via explicit includeSelfReported=1.
  const rocScope = "asteroids";
  const subRoc = await callLeague(`scope=${encodeURIComponent(rocScope)}`, {
    op: "submit_self_reported",
    score: 8800,
  });
  assert.equal(subRoc.status, 200);

  const rocDefault = await callLeague(`scope=${encodeURIComponent(rocScope)}`);
  assert.equal(rocDefault.status, 200);
  assert.equal(
    rocDefault.body.defaultIncludeSelfReported,
    false,
    "verified_roc app must set defaultIncludeSelfReported=false",
  );
  assert.deepEqual(rocDefault.body.selfReportedRows, [], "verified_roc app must hide selfReportedRows by default");
  assert.deepEqual(rocDefault.body.rows, []);

  const rocExplicit = await callLeague(`scope=${encodeURIComponent(rocScope)}&includeSelfReported=1`);
  assert.equal(rocExplicit.status, 200);
  assert.equal(rocExplicit.body.selfReportedRows.length, 1, "Explicit ?includeSelfReported=1 must allow lookup anywhere");
});

// ---------------------------------------------------------------------------
// 5. Finding #8 — >16 MiB ROM Cap & SHA-256 Mismatch on PUT /try/runs/:runId/rom
// ---------------------------------------------------------------------------
test("Tier 2.5 (Finding #8): PUT /try/runs/:runId/rom rejects >16 MiB payloads (413/400) and SHA-256 mismatches (400/422) fail-closed before persisting to R2", async (t) => {
  const runsMod = await requireModule("src/runs.mjs", ["routeRuns", "serveRuns"]);
  const liveMod = await requireModule("../id/examples/roc-web-wasm/web/live-session.mjs", [
    "RUN_FORMAT",
    "hashSettingsSync",
  ]);
  const { routeRuns, serveRuns } = runsMod;
  const { RUN_FORMAT, hashSettingsSync } = liveMod;

  const storage = createMockStorage();
  const d1 = createMockD1Database();
  const r2 = createMockR2Bucket();
  t.after(() => {
    storage.close();
    d1.close();
  });

  const env = {
    GRAPH: d1,
    GRAPH_BLOBS: r2,
    PACKAGES: createMockR2Bucket(),
    STORE: {
      idFromName(name) {
        return { toString: () => String(name) };
      },
      get(id) {
        return {
          fetch: (urlOrReq, init) => {
            const req =
              urlOrReq instanceof Request
                ? urlOrReq
                : new Request(
                    urlOrReq,
                    init && init.body && typeof init.body.getReader === "function" && !init.duplex
                      ? { ...init, duplex: "half" }
                      : init,
                  );
            return serveRuns({ id, storage }, env, req);
          },
        };
      },
    },
  };

  const validRom = buildMinimalGbaMode5Rom({ colorBgr555: 0x001f });
  const expectedSha = sha256Hex(validRom);
  const runId = "r8_rom_cap_boundary_0001";
  const settings = {
    abi: "id.vm-replay/v1",
    systemId: "gba",
    profileId: "gba-arm7-homebrew",
    cartridgeSha256: expectedSha,
    hz: 60,
  };
  const header = {
    format: RUN_FORMAT,
    runId,
    appId: `gba/sha256-${expectedSha.slice(0, 32)}`,
    buildSha256: expectedSha,
    seed: "1",
    settings,
    settingsHash: hashSettingsSync(settings),
    startedAt: Date.now(),
    offline: false,
    participants: [{ seat: 1, playerId: TEST_ACTOR.id }],
    consent: { privateArchive: true, publicGraph: false },
  };

  const startRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/start`, {
      method: "POST",
      headers: {
        origin: ORIGIN,
        "content-type": "application/json",
      },
      body: JSON.stringify({ header }),
    }),
    env,
    TEST_ACTOR,
  );
  assert.equal(startRes.status, 200, `POST /try/runs/start failed: ${await startRes.clone().text()}`);
  const putCountBefore = r2.putCount;

  // Boundary A: 16 MiB + 1 byte payload MUST fail closed with 413 or 400 (never 404/405/200).
  const MAX_ROM_CAP = 16 * 1024 * 1024;
  const oversized = new Uint8Array(MAX_ROM_CAP + 1);
  const oversizedRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: {
        origin: ORIGIN,
        "content-type": "application/octet-stream",
        "content-length": String(oversized.byteLength),
      },
      body: oversized,
    }),
    env,
    TEST_ACTOR,
  );
  assert.ok(
    oversizedRes.status === 413 || oversizedRes.status === 400,
    `PUT /try/runs/:runId/rom with 16 MiB + 1 byte must return 413 or 400, got ${oversizedRes.status}: ${await oversizedRes.clone().text()}`,
  );
  assert.equal(r2.putCount, putCountBefore, "Oversized ROM must NOT be persisted to GRAPH_BLOBS");

  // Boundary B: valid-size ROM with mismatched SHA-256 MUST fail closed with 400 or 422.
  const wrongRom = validRom.slice();
  wrongRom[wrongRom.length - 1] ^= 0xaa;
  assert.notEqual(sha256Hex(wrongRom), expectedSha);
  const mismatchRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: {
        origin: ORIGIN,
        "content-type": "application/octet-stream",
        "content-length": String(wrongRom.byteLength),
      },
      body: wrongRom,
    }),
    env,
    TEST_ACTOR,
  );
  assert.ok(
    mismatchRes.status === 400 || mismatchRes.status === 422,
    `PUT /try/runs/:runId/rom with mismatched SHA-256 must return 400 or 422, got ${mismatchRes.status}: ${await mismatchRes.clone().text()}`,
  );
  assert.equal(r2.putCount, putCountBefore, "SHA-mismatched ROM must NOT be persisted to GRAPH_BLOBS");

  // Positive control: exact matching ROM bytes MUST succeed (proves route exists & stores validated ROM).
  const okRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: {
        origin: ORIGIN,
        "content-type": "application/octet-stream",
        "content-length": String(validRom.byteLength),
      },
      body: validRom,
    }),
    env,
    TEST_ACTOR,
  );
  assert.equal(
    okRes.status,
    200,
    `PUT /try/runs/:runId/rom with exact SHA-matched ROM must return 200, got ${okRes.status}: ${await okRes.clone().text()}`,
  );
  assert.ok(r2.putCount > putCountBefore, "Validated ROM must be persisted to GRAPH_BLOBS");
});

// ---------------------------------------------------------------------------
// 6. Findings #12 & #14 — Epic Freeware TOWN.ZZT / MONSTER.SZT & Copyleft Guard
// ---------------------------------------------------------------------------
test("Tier 2.6 (Findings #12 & #14): vendor_sources, vendor_lock, and vendored-cartridges exclude Epic freeware TOWN.ZZT/MONSTER.SZT and enforce zero blocked copyleft licenses across all 25 kind:'vm' entries", () => {
  const vendorSourcesRaw = readRepoJson("pkgs/id/scripts/vendor_sources.json");
  const vendorLockRaw = readRepoJson("pkgs/id/scripts/vendor_lock.json");
  const vendoredCartsRaw = readRepoJson("pkgs/id-explorer/src/vendored-cartridges.json");

  const sources = Array.isArray(vendorSourcesRaw)
    ? vendorSourcesRaw
    : Array.isArray(vendorSourcesRaw.sources)
      ? vendorSourcesRaw.sources
      : Object.values(vendorSourcesRaw.sources ?? {});
  const lockSources = Array.isArray(vendorLockRaw)
    ? vendorLockRaw
    : Array.isArray(vendorLockRaw.sources)
      ? vendorLockRaw.sources
      : Object.values(vendorLockRaw.sources ?? {});
  const cartridges = Array.isArray(vendoredCartsRaw) ? vendoredCartsRaw : vendoredCartsRaw.cartridges ?? [];

  assert.ok(sources.length > 0, "vendor_sources.json must be non-empty");
  assert.ok(lockSources.length > 0, "vendor_lock.json must be non-empty");
  assert.ok(cartridges.length > 0, "vendored-cartridges.json must be non-empty");

  const EPIC_FREEWARE_RE = /(?:^|[/\\_-])(?:town\.zzt|monster\.szt)(?:$|[?#\s])/i;
  const BLOCKED_LICENSE_RE = /\b(?:A?L?GPL(?:-[0-9.]+)?|SSPL|BUSL|CommonsClause|NOASSERTION)\b|-NC\b/i;
  const STRICT_VM_DISALLOWED_RE = /\b(?:A?L?GPL(?:-[0-9.]+)?|SSPL|BUSL|CommonsClause|MPL-2\.0|NOASSERTION)\b|-NC\b/i;

  function assertNoEpicFreeware(entries, label) {
    const violations = [];
    for (const entry of entries) {
      if (!entry || typeof entry !== "object") continue;
      // Inspect actual references/artifacts (not explicit exclusion filters).
      const candidates = [
        entry.id,
        entry.cartridgeId,
        entry.slug,
        entry.title,
        entry.filename,
        entry.file,
        entry.path,
        entry.romPath,
        entry.relPath,
        entry.upstreamUrl,
        entry.vendorUrl,
        ...(Array.isArray(entry.discovery?.include) ? entry.discovery.include : []),
        ...(Array.isArray(entry.discovery?.globs) ? entry.discovery.globs : []),
        ...(Array.isArray(entry.cartridges)
          ? entry.cartridges.flatMap((c) => [
              c?.id,
              c?.cartridgeId,
              c?.path,
              c?.relPath,
              c?.filename,
              c?.title,
              c?.upstreamUrl,
              c?.vendorUrl,
            ])
          : []),
      ];
      for (const val of candidates) {
        if (typeof val === "string" && EPIC_FREEWARE_RE.test(val)) {
          violations.push(`${entry.id || entry.cartridgeId || "entry"}: ${val}`);
        }
      }
    }
    assert.deepEqual(
      violations,
      [],
      `${label} must NEVER reference Epic MegaGames freeware TOWN.ZZT or MONSTER.SZT under a permissive claim`,
    );
  }

  assertNoEpicFreeware(sources, "vendor_sources.json");
  assertNoEpicFreeware(lockSources, "vendor_lock.json");
  assertNoEpicFreeware(cartridges, "vendored-cartridges.json");

  // License guard across ALL sources in vendor_sources.json.
  const licenseViolations = [];
  const vmEntries = [];
  const coveredVmSystems = new Set();

  for (const src of sources) {
    const spdx = String(src.declaredSpdx ?? src.spdx ?? src.license ?? "").trim();
    if (!spdx || BLOCKED_LICENSE_RE.test(spdx)) {
      licenseViolations.push(`${src.id}: blocked or empty license "${spdx}"`);
    }
    if (src.kind === "vm") {
      vmEntries.push(src);
      if (typeof src.systemId === "string" && src.systemId !== "multi") {
        coveredVmSystems.add(src.systemId);
      }
      if (Array.isArray(src.systemIds)) {
        for (const s of src.systemIds) coveredVmSystems.add(s);
      }
      if (STRICT_VM_DISALLOWED_RE.test(spdx)) {
        licenseViolations.push(`${src.id} (kind:vm): non-permissive license "${spdx}"`);
      }
      if (src.copyleftFamily && src.copyleftFamily !== "none") {
        licenseViolations.push(`${src.id} (kind:vm): copyleftFamily must be "none", got "${src.copyleftFamily}"`);
      }
    }
  }

  assert.deepEqual(licenseViolations, [], "Zero blocked or copyleft licenses permitted in vendor_sources.json");

  // All 25 VM systems must have strictly permissive kind: "vm" coverage (Finding #12).
  const missingVmSystems = ALL_25_SYSTEMS.filter((sysId) => !coveredVmSystems.has(sysId));
  assert.deepEqual(
    missingVmSystems,
    [],
    `vendor_sources.json must declare kind:"vm" entries covering all 25 VM systems (found ${vmEntries.length} vm entries; missing: [${missingVmSystems.join(", ")}])`,
  );

  // Also ensure zero blocked licenses leaked into vendored-cartridges.json.
  const cartLicViolations = [];
  for (const cart of cartridges) {
    const spdx = String(cart.spdx ?? cart.license ?? "").trim();
    if (!spdx || BLOCKED_LICENSE_RE.test(spdx)) {
      cartLicViolations.push(`${cart.cartridgeId || cart.id}: blocked or empty license "${spdx}"`);
    }
  }
  assert.deepEqual(cartLicViolations, [], "Zero blocked licenses permitted in vendored-cartridges.json");
});

// ---------------------------------------------------------------------------
// 7. Finding #13 — Rapid Cartridge Switching Toast Replacement & Hide Preference
// ---------------------------------------------------------------------------
test("Tier 2.7 (Finding #13): first-load-notice replaces toasts cleanly without stacking and honors hide preference; system/system.mjs exports triggerFirstLoadNoticeForCurrentLoad with dedupe and prior-toast dismissal", async (t) => {
  const noticeMod = await requireModule("platforms/first-load-notice.mjs", [
    "showWebNoticeToast",
    "setFirstLoadNoticeHidden",
    "isFirstLoadNoticeHidden",
  ]);
  const systemMod = await requireModule("system/system.mjs", [
    "triggerFirstLoadNoticeForCurrentLoad",
  ]);

  const { showWebNoticeToast, setFirstLoadNoticeHidden, isFirstLoadNoticeHidden } = noticeMod;
  assert.equal(
    typeof systemMod.triggerFirstLoadNoticeForCurrentLoad,
    "function",
    "system/system.mjs must export triggerFirstLoadNoticeForCurrentLoad as a function",
  );

  // Part A: Exercise first-load-notice.mjs directly on a fake DOM for rapid replacement,
  // commit-pinned license links, explicit dismissal, and hide-preference suppression.
  const dom = createFakeDom({ href: `${ORIGIN}/try/system/` });
  t.after(() => dom.restore());

  const container = dom.document.createElement("div");
  container.id = "first-load-notice-mount";
  dom.document.body.appendChild(container);

  const backingStore = new Map();
  const memStorage = {
    getItem: (k) => (backingStore.has(k) ? backingStore.get(k) : null),
    setItem: (k, v) => backingStore.set(String(k), String(v)),
    removeItem: (k) => backingStore.delete(String(k)),
  };

  const activeToasts = () =>
    (container.children ?? []).filter(
      (el) => el?.getAttribute?.("data-first-load-notice") === "web-toast",
    );

  const makeCart = (label, ch) => ({
    cartridgeId: `nes/${label.toLowerCase().replace(/\s+/g, "-")}`,
    title: label,
    spdx: "MIT",
    upstreamUrl: `https://github.com/example/roms/tree/${ch.repeat(40)}/${label}`,
    licenseUrl: `https://github.com/example/roms/blob/${ch.repeat(40)}/LICENSE`,
  });

  const cartA = makeCart("Cart Alpha", "1");
  const cartB = makeCart("Cart Beta", "2");
  const cartC = makeCart("Cart Gamma", "3");
  const cartD = makeCart("Cart Delta", "4");

  const openHandles = [];
  t.after(() => {
    for (const h of openHandles) {
      try {
        h?.dismiss?.();
      } catch {
        // ignore cleanup errors
      }
    }
  });

  assert.equal(isFirstLoadNoticeHidden(memStorage), false, "Notice should be visible by default");

  // Cart A -> Cart B -> Cart C rapid replacement: dismiss prior handle before showing next.
  const hA = showWebNoticeToast({
    container,
    title: cartA.title,
    license: cartA.spdx,
    licenseUrl: cartA.licenseUrl,
    sourceUrl: cartA.upstreamUrl,
    storage: memStorage,
    document: dom.document,
    autoDismissMs: -1,
  });
  openHandles.push(hA);
  assert.ok(hA.element !== null, "Cart A toast must mount a DOM element");
  assert.equal(hA.dismissed, false, "Cart A toast must start active");
  assert.equal(activeToasts().length, 1, "Exactly 1 toast after loading Cart A");
  assert.match(activeToasts()[0].textContent ?? "", /Cart Alpha/);
  assert.ok(
    dom.document.body.querySelectorAll("a").some((a) => a.getAttribute("href") === cartA.licenseUrl),
    "Cart A toast must render commit-pinned licenseUrl link",
  );

  hA.dismiss();
  assert.equal(hA.dismissed, true, "Cart A toast handle must report dismissed=true after dismiss()");
  const hB = showWebNoticeToast({
    container,
    title: cartB.title,
    license: cartB.spdx,
    licenseUrl: cartB.licenseUrl,
    sourceUrl: cartB.upstreamUrl,
    storage: memStorage,
    document: dom.document,
    autoDismissMs: -1,
  });
  openHandles.push(hB);
  assert.ok(hB.element !== null, "Cart B toast must mount a DOM element");
  assert.equal(hB.dismissed, false, "Cart B toast must start active");
  assert.equal(activeToasts().length, 1, "Switching to Cart B must not stack a second toast");
  assert.match(activeToasts()[0].textContent ?? "", /Cart Beta/);
  assert.ok(
    !dom.document.body.querySelectorAll("a").some((a) => a.getAttribute("href") === cartA.licenseUrl),
    "Dismissed Cart A license link must be removed from DOM",
  );

  hB.dismiss();
  assert.equal(hB.dismissed, true, "Cart B toast handle must report dismissed=true after dismiss()");
  const hC = showWebNoticeToast({
    container,
    title: cartC.title,
    license: cartC.spdx,
    licenseUrl: cartC.licenseUrl,
    sourceUrl: cartC.upstreamUrl,
    storage: memStorage,
    document: dom.document,
    autoDismissMs: -1,
  });
  openHandles.push(hC);
  assert.ok(hC.element !== null, "Cart C toast must mount a DOM element");
  assert.equal(activeToasts().length, 1, "Switching to Cart C must keep exactly 1 active toast");
  assert.match(activeToasts()[0].textContent ?? "", /Cart Gamma/);

  hC.dismiss();
  assert.equal(hC.dismissed, true);
  assert.equal(activeToasts().length, 0, "Dismissing active toast must clear container cleanly");

  // Setting the hide preference must suppress display (dismissed === true && element === null).
  setFirstLoadNoticeHidden(true, memStorage);
  assert.equal(isFirstLoadNoticeHidden(memStorage), true, "setFirstLoadNoticeHidden(true) must persist");
  const hD = showWebNoticeToast({
    container,
    title: cartD.title,
    license: cartD.spdx,
    licenseUrl: cartD.licenseUrl,
    sourceUrl: cartD.upstreamUrl,
    storage: memStorage,
    document: dom.document,
    autoDismissMs: -1,
  });
  assert.equal(hD.element, null, "Hidden preference must return element === null");
  assert.equal(hD.dismissed, true, "Hidden preference must return dismissed === true");
  assert.equal(activeToasts().length, 0, "Hidden preference must mount 0 toasts");

  setFirstLoadNoticeHidden(false, memStorage);
  assert.equal(isFirstLoadNoticeHidden(memStorage), false, "setFirstLoadNoticeHidden(false) must re-enable notices");

  // Part B: Verify system/system.mjs wires triggerFirstLoadNoticeForCurrentLoad across in-page switches
  // and implements both consecutive-load deduplication and prior active toast dismissal.
  const sysSrc = stripJsComments(readRepoText("pkgs/id-explorer/system/system.mjs"));
  const callSites = sysSrc.match(/\btriggerFirstLoadNoticeForCurrentLoad\s*\(/g) ?? [];
  assert.ok(
    callSites.length >= 4,
    `Expected triggerFirstLoadNoticeForCurrentLoad to be invoked across in-page switch paths (>=4 sites), found ${callSites.length}`,
  );

  const trigMatch = /export\s+(?:async\s+)?function\s+triggerFirstLoadNoticeForCurrentLoad\s*\(/.exec(sysSrc);
  const maybeMatch = /export\s+(?:async\s+)?function\s+maybeShowFirstLoadNotice\s*\(/.exec(sysSrc);
  assert.ok(trigMatch, "system/system.mjs must define exported function triggerFirstLoadNoticeForCurrentLoad");
  const trigBody = extractBraceBlock(sysSrc, trigMatch.index);
  const maybeBody = maybeMatch ? extractBraceBlock(sysSrc, maybeMatch.index) : "";
  const combinedNoticeSrc = `${trigBody}\n${maybeBody}`;

  assert.ok(trigBody.length > 0, "triggerFirstLoadNoticeForCurrentLoad must have a non-empty implementation body");
  assert.match(
    combinedNoticeSrc,
    /\.dismiss\s*(?:\?\.)?\s*\(|data-first-load-notice/,
    "system/system.mjs notice lifecycle must dismiss or remove any prior active toast on rapid switches",
  );
  assert.match(
    trigBody,
    /\bif\s*\([^)]*(?:===|!==|\.has\()/,
    "triggerFirstLoadNoticeForCurrentLoad must guard against duplicate consecutive loads via dedupe check",
  );
});

// ---------------------------------------------------------------------------
// 8. Finding #15 — Contested Zones Edge Cases: 0, 1, and Many Groups
// ---------------------------------------------------------------------------
test("Tier 2.8 (Finding #15): computeContestedZones / computeClusterOverlay handles 0 groups, 1 group, and dense multi-group warehouses deterministically with finite bounds and <=64 cap", async () => {
  const wp = await requireModule("super/warehouse-placement.mjs", [
    "createPlacementState",
    "placeNextCabinet",
    "computeClusterOverlay",
    "computeContestedZones",
  ]);
  const { createPlacementState, placeNextCabinet, computeClusterOverlay, computeContestedZones } = wp;

  // Edge Case 1: Empty warehouse (0 cabinets / 0 groups) -> contestedZones === [], zero throw/NaN.
  const emptyState = createPlacementState();
  const emptyOverlay = computeClusterOverlay(emptyState);
  assert.ok(Array.isArray(emptyOverlay.contestedZones), "overlay.contestedZones must be an array");
  assert.deepEqual(emptyOverlay.contestedZones, [], "Empty warehouse must produce 0 contested zones");
  assert.deepEqual(computeContestedZones(emptyState, emptyOverlay.clusters), []);

  // Edge Case 2: Single-group warehouse (12 cabinets all in the exact same group) -> contestedZones === [].
  let singleState = createPlacementState();
  for (let i = 0; i < 12; i += 1) {
    const placed = placeNextCabinet(
      singleState,
      { id: `solo-roc-${i}`, title: `Solo Roc ${i}`, kind: "roc", origin: "repo" },
      { timestamp: `2026-01-01T00:00:${String(i).padStart(2, "0")}.000Z` },
    );
    singleState = placed.state;
  }
  const singleOverlay = computeClusterOverlay(singleState);
  assert.deepEqual(
    singleOverlay.contestedZones,
    [],
    "A single group must NEVER contest itself (contestedZones must be [])",
  );
  assert.deepEqual(computeContestedZones(singleState, singleOverlay.clusters), []);

  // Edge Case 3: Dense multi-group overlapping warehouse (7 distinct groups, 126 cabinets).
  const groupSpecs = [
    { kind: "roc", vmFamily: null, origin: "repo" },
    { kind: "roc", vmFamily: null, origin: "web" },
    { kind: "cartridge", vmFamily: "nes", origin: "repo" },
    { kind: "cartridge", vmFamily: "gb", origin: "repo" },
    { kind: "cartridge", vmFamily: "snes", origin: "repo" },
    { kind: "cartridge", vmFamily: "pico8", origin: "web" },
    { kind: "cartridge", vmFamily: "wasm4", origin: "repo" },
  ];
  let denseState = createPlacementState();
  for (let i = 0; i < 126; i += 1) {
    const spec = groupSpecs[i % groupSpecs.length];
    const placed = placeNextCabinet(
      denseState,
      {
        id: `dense-cab-${String(i).padStart(3, "0")}`,
        title: `Dense Cabinet ${i}`,
        kind: spec.kind,
        vmFamily: spec.vmFamily,
        origin: spec.origin,
      },
      { timestamp: "2026-01-01T00:00:00.000Z" },
    );
    denseState = placed.state;
  }

  const denseOverlay1 = computeClusterOverlay(denseState);
  const denseOverlay2 = computeClusterOverlay(denseState);
  const zones = denseOverlay1.contestedZones;

  assert.ok(Array.isArray(zones), "contestedZones must be an array");
  assert.ok(zones.length > 0, "Dense overlapping 7-group warehouse (126 cabinets) must detect contested zones");
  assert.ok(zones.length <= 64, `contestedZones must be capped at <= 64, got ${zones.length}`);
  assert.deepEqual(zones, denseOverlay2.contestedZones, "computeClusterOverlay contestedZones must be deterministic");

  // Validate deterministic ordering (`intensity DESC, id ASC`) and finite coordinates / intensity bounds.
  for (let i = 0; i < zones.length; i += 1) {
    const z = zones[i];
    const zid = z.id ?? z.zoneId;
    assert.equal(typeof zid, "string", `zone[${i}].id/zoneId must be a string`);
    assert.ok(zid.length > 0);
    assert.ok(Number.isFinite(z.intensity) && z.intensity > 0 && z.intensity <= 1, `zone[${i}].intensity must be finite in (0, 1], got ${z.intensity}`);
    const center = z.worldCenter ?? z.worldPos ?? z.center ?? { x: z.x ?? z.worldX, y: z.y ?? z.worldY };
    const wx = center?.x;
    const wy = center?.y;
    assert.ok(Number.isFinite(wx) && Number.isFinite(wy), `zone[${i}] must have finite coordinates, got (${wx}, ${wy})`);
    if (z.radius !== undefined) {
      assert.ok(Number.isFinite(z.radius) && z.radius > 0, `zone[${i}].radius must be finite > 0`);
    }
    if (i > 0) {
      const prev = zones[i - 1];
      const prevId = prev.id ?? prev.zoneId;
      const orderOk =
        prev.intensity > z.intensity ||
        (prev.intensity === z.intensity && prevId < zid);
      assert.ok(
        orderOk,
        `contestedZones must be sorted by intensity DESC, id ASC (violation at index ${i}: ${prevId}@${prev.intensity} before ${zid}@${z.intensity})`,
      );
    }
  }
});

// ---------------------------------------------------------------------------
// 9. Finding #16 — Idempotent SuperWorld History Replay
// ---------------------------------------------------------------------------
test("Tier 2.9 (Finding #16): replaying the exact same { placements, history } payload to SuperWorld /internal/cabinets/sync twice stores each history row exactly once", async (t) => {
  const worldMod = await requireModule("super/world.mjs", ["SuperWorld"]);
  const wpMod = await requireModule("super/warehouse-placement.mjs", [
    "createPlacementState",
    "placeNextCabinet",
    "moveCabinetManual",
  ]);
  const { SuperWorld } = worldMod;
  const { createPlacementState, placeNextCabinet, moveCabinetManual } = wpMod;

  const storage = createMockStorage();
  t.after(() => storage.close());

  const ctx = {
    storage,
    getWebSockets: () => [],
  };
  const world = new SuperWorld(ctx);

  // Build real placement + two history rows (initial auto-place + website admin move).
  let state = createPlacementState();
  const r1 = placeNextCabinet(
    state,
    { id: "history-test-cab", title: "History Test", kind: "roc", origin: "web" },
    { timestamp: "2026-06-01T12:00:00.000Z" },
  );
  state = r1.state;
  const moved = moveCabinetManual(state, "history-test-cab", {
    worldPos: { x: r1.placement.worldPos.x + 120, y: r1.placement.worldPos.y - 80 },
    actor: "admin-web",
    reason: "admin-web-move",
    timestamp: "2026-06-01T12:05:00.000Z",
  });
  state = moved.state;

  const payload = {
    placements: Object.values(state.placements),
    history: [
      { ...r1.historyEntry, seq: 1 },
      { ...moved.historyEntry, seq: 2 },
    ],
  };

  // First sync POST: must persist both history rows into super_cabinet_history.
  const firstRes = await world.fetch(
    new Request("https://super.internal/internal/cabinets/sync", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(payload),
    }),
  );
  assert.equal(firstRes.status, 200);
  const firstBody = await firstRes.json();
  assert.equal(firstBody.ok, true);

  const rowsAfterFirst = storage.sql
    .exec("SELECT cabinet_id, timestamp, actor, reason FROM super_cabinet_history ORDER BY seq ASC")
    .toArray();
  assert.equal(
    rowsAfterFirst.length,
    2,
    `Expected 2 synced history rows in super_cabinet_history after first POST, got ${rowsAfterFirst.length}`,
  );
  assert.deepEqual(
    rowsAfterFirst.map((r) => r.reason),
    [r1.historyEntry.reason, "admin-web-move"],
  );

  // Second identical replay POST: MUST be strictly idempotent (zero duplicate rows).
  const secondRes = await world.fetch(
    new Request("https://super.internal/internal/cabinets/sync", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(payload),
    }),
  );
  assert.equal(secondRes.status, 200);
  const secondBody = await secondRes.json();
  assert.equal(secondBody.ok, true);

  const rowsAfterSecond = storage.sql
    .exec("SELECT cabinet_id, timestamp, actor, reason FROM super_cabinet_history ORDER BY seq ASC")
    .toArray();
  assert.equal(
    rowsAfterSecond.length,
    2,
    `Replaying identical /internal/cabinets/sync must NOT duplicate super_cabinet_history rows (got ${rowsAfterSecond.length})`,
  );
});

// ---------------------------------------------------------------------------
// 10. Finding #5 — WASM Interpreter Fuel Trap, OOB Trap & Strict Opt-Out
// ---------------------------------------------------------------------------
test("Tier 2.10 (Finding #5): instantiateWasmInterpreted traps infinite loops on fuel exhaustion (<500ms) and traps OOB memory loads; verifyVmRun honors strict allowInterpreterFallback:false opt-out", async () => {
  const interpMod = await requireModule("platforms/wasm-interpreter.mjs", [
    "instantiateWasmInterpreted",
  ]);
  const verifierMod = await requireModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const replayMod = await requireModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const { instantiateWasmInterpreted } = interpMod;
  const { verifyVmRun } = verifierMod;
  const { createRecordedAdapter, encodeVmReplayToRunFrames } = replayMod;

  // 1) Infinite loop cartridge MUST trap cleanly on fuel exhaustion in <500ms (never hang).
  const loopBytes = buildMinimalWasmLoopCart();
  const loopInst = instantiateWasmInterpreted(loopBytes, {}, { maxMemoryPages: 1, fuel: 5000 });
  const t0 = performance.now();
  assert.throws(
    () => loopInst.instance.exports.run(),
    (err) => {
      const msg = String(err?.message ?? err ?? "");
      return /fuel|exhaust|budget|limit|trap/i.test(msg);
    },
    "Infinite loop must trap with fuel exhaustion error",
  );
  const elapsedMs = performance.now() - t0;
  assert.ok(elapsedMs < 500, `Fuel exhaustion trap must complete in <500ms, took ${elapsedMs.toFixed(1)}ms`);

  // 2) Out-of-bounds memory load cartridge MUST trap cleanly with OOB error.
  const oobBytes = buildMinimalWasmOobCart();
  const oobInst = instantiateWasmInterpreted(oobBytes, {}, { maxMemoryPages: 1, fuel: 50_000 });
  assert.throws(
    () => oobInst.instance.exports.run(),
    (err) => {
      const msg = String(err?.message ?? err ?? "");
      return /out of bounds|bounds|memory|oob|range|trap/i.test(msg);
    },
    "Out-of-bounds i32.load must trap cleanly with memory bounds error",
  );

  // 3) Strict container-only opt-out on verifyVmRun for wasm4:
  //    - With allowDynamicWasm: false (interpreter fallback allowed, no CONTAINER_VERIFIER) -> SUCCEEDS.
  //    - With allowDynamicWasm: false, allowInterpreterFallback: false (no CONTAINER_VERIFIER) -> FAILS CLOSED with requires_container_verifier.
  const rom = buildMinimalWasm4Cart({ scoreValue: 42, writeDisk: true });
  const rawAdapter = await createSystemAdapter("wasm4");
  const recorded = createRecordedAdapter(rawAdapter, {
    systemId: "wasm4",
    profileId: rawAdapter.describe().profileId,
    cartridgeSha256: sha256Hex(rom),
    keyframeInterval: 1,
  });
  let encoded;
  try {
    assert.equal(recorded.load(rom).ok, true);
    recorded.runFrame();
    recorded.runFrame();
    encoded = encodeVmReplayToRunFrames(recorded.getReplayRecording(), {
      appId: "wasm4/r8-boundary-cart",
      modeRoot: "system",
    });
  } finally {
    recorded.dispose?.();
  }

  const mockEnv = await createEd25519RunEnv(ORIGIN);

  // Positive boundary: workerd (allowDynamicWasm: false) succeeds via pure-ESM interpreter.
  const interpVerify = await verifyVmRun({
    env: mockEnv,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: rom,
    allowDynamicWasm: false,
  });
  assert.equal(
    interpVerify.ok,
    true,
    `verifyVmRun with allowDynamicWasm:false should verify via interpreter fallback, got: ${JSON.stringify(interpVerify)}`,
  );
  assert.equal(
    interpVerify.receipt?.format,
    "id.run.receipt/v1",
    `Expected signed id.run.receipt/v1 receipt, got: ${JSON.stringify(interpVerify.receipt)}`,
  );

  // Negative boundary: strict opt-out (allowInterpreterFallback: false, no CONTAINER_VERIFIER) MUST fail closed.
  const strictOptOut = await verifyVmRun({
    env: mockEnv,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: rom,
    allowDynamicWasm: false,
    allowInterpreterFallback: false,
  });
  assert.equal(strictOptOut.ok, false, "Strict allowInterpreterFallback:false without CONTAINER_VERIFIER must fail closed");
  assert.equal(strictOptOut.status, "requires_container_verifier");
  assert.equal(strictOptOut.receipt, null);
});

// ---------------------------------------------------------------------------
// 11. Finding #9 — roc-score-extractor.mjs Fail-Closed Anti-Cheat Boundaries
// ---------------------------------------------------------------------------
test("Tier 2.11 (Finding #9): extractVerifiedRocScore rejects mismatched app_id, non-terminal outcome, leaderboard_eligible:false, nextTickAssisted, restarted, debt>0, NaN, and Infinity fail-closed", async () => {
  const extractorMod = await requireModule("src/roc-score-extractor.mjs", [
    "extractVerifiedRocScore",
  ]);
  const { extractVerifiedRocScore } = extractorMod;

  const appId = "boundary-arcade";
  const manifestEntry = {
    appId,
    scoring: true,
    resultKind: "score",
    metric: "score",
    direction: "desc",
    maxScore: 1_000_000,
    terminalOutcomes: ["won", "lost", "completed", "finished", "game_over"],
    hasAppResult: true,
  };
  const baseHeader = {
    appId,
    settings: { hz: 60 },
  };
  const makeValidInputs = () => ({
    records: {
      debt: 0,
      hint_debt: 0,
      app_result: {
        app_id: appId,
        result_kind: "score",
        outcome: "won",
        leaderboard_eligible: true,
        score: 1250,
      },
    },
    replay: {
      nextTickAssisted: false,
      settingsChanged: false,
      restarted: false,
    },
  });

  // Positive control: clean terminal app_result must succeed and extract score=1250.
  const baseline = makeValidInputs();
  const okOut = extractVerifiedRocScore(appId, baseline.records, baseline.replay, baseHeader, manifestEntry);
  assert.equal(okOut?.ok, true, `Valid baseline app_result must succeed, got: ${JSON.stringify(okOut)}`);
  assert.equal(okOut.score, 1250);

  // Every anti-cheat boundary below MUST fail closed (reject / ok: false).
  const invalidCases = [
    [
      "mismatched app_id",
      () => {
        const x = makeValidInputs();
        x.records.app_result.app_id = "spoofed-other-game";
        return x;
      },
    ],
    [
      "non-terminal outcome: in_progress",
      () => {
        const x = makeValidInputs();
        x.records.app_result.outcome = "in_progress";
        return x;
      },
    ],
    [
      "leaderboard_eligible: false",
      () => {
        const x = makeValidInputs();
        x.records.app_result.leaderboard_eligible = false;
        return x;
      },
    ],
    [
      "nextTickAssisted: true",
      () => {
        const x = makeValidInputs();
        x.replay.nextTickAssisted = true;
        return x;
      },
    ],
    [
      "restarted: true",
      () => {
        const x = makeValidInputs();
        x.replay.restarted = true;
        return x;
      },
    ],
    [
      "records.debt: 1",
      () => {
        const x = makeValidInputs();
        x.records.debt = 1;
        return x;
      },
    ],
    [
      "score: NaN",
      () => {
        const x = makeValidInputs();
        x.records.app_result.score = Number.NaN;
        return x;
      },
    ],
    [
      "score: Infinity",
      () => {
        const x = makeValidInputs();
        x.records.app_result.score = Number.POSITIVE_INFINITY;
        return x;
      },
    ],
    [
      "score: -Infinity",
      () => {
        const x = makeValidInputs();
        x.records.app_result.score = Number.NEGATIVE_INFINITY;
        return x;
      },
    ],
  ];

  for (const [label, buildCase] of invalidCases) {
    const { records, replay } = buildCase();
    await assertFailsClosed(`extractVerifiedRocScore(${label})`, () =>
      extractVerifiedRocScore(appId, records, replay, baseHeader, manifestEntry),
    );
  }
});

// ---------------------------------------------------------------------------
// 12. Findings #3 & #6 — Atlas Missing Token 503 & Invalid Provenance prepare 400
// ---------------------------------------------------------------------------
test("Tier 2.12 (Findings #3 & #6): Atlas fails closed 503 when ATLAS_DOOR_TOKEN is missing, and >1 MiB op:'prepare' with invalid SPDX or malformed commit SHA fails closed 400 BEFORE reserving an R2 upload slot", async (t) => {
  const storeMod = await requireModule("src/store.mjs", [
    "atlasSearchResponse",
    "storeResponse",
    "storeActor",
  ]);
  const { atlasSearchResponse, storeResponse, storeActor } = storeMod;

  // --- Part A (Finding #3): Atlas search with PM_SEARCH_DOOR_SVC bound but ATLAS_DOOR_TOKEN missing ---
  let upstreamFetchInvoked = false;
  const spyDoorSvc = {
    async fetch() {
      upstreamFetchInvoked = true;
      return Response.json({ results: [{ id: "leaked" }] });
    },
  };

  for (const [label, tokenValue] of [
    ["missing ATLAS_DOOR_TOKEN", undefined],
    ["empty ATLAS_DOOR_TOKEN", ""],
    ["whitespace ATLAS_DOOR_TOKEN", "   "],
  ]) {
    const atlasReq = new Request(`${ORIGIN}/try/store/api/atlas?q=tetris`, { method: "GET" });
    const atlasRes = await atlasSearchResponse(
      atlasReq,
      {
        PM_SEARCH_DOOR_SVC: spyDoorSvc,
        ...(tokenValue !== undefined ? { ATLAS_DOOR_TOKEN: tokenValue } : {}),
      },
      TEST_ACTOR,
    );
    assert.equal(atlasRes.status, 503, `${label}: expected HTTP 503`);
    const atlasBody = await atlasRes.json();
    assert.equal(atlasBody.unavailable, true, `${label}: expected unavailable: true`);
    assert.deepEqual(atlasBody.results, [], `${label}: expected empty results[]`);
    assert.equal(upstreamFetchInvoked, false, `${label}: must fail closed BEFORE calling PM_SEARCH_DOOR_SVC`);
  }

  // --- Part B (Finding #6): >1 MiB op:"prepare" invalid provenance fails closed 400 BEFORE reserving R2 slot ---
  const db = catalogDb();
  t.after(db.close);
  const bucket = createMockR2Bucket();
  const assets = { fetch: () => new Response(null, { status: 404 }) };
  const member = await storeActor("issuer/sub", "builder@example.org", "owner@example.org", "builder@example.org");

  const largeSha = "c".repeat(64);
  const largeSize = 2 * 1024 * 1024; // 2 MiB (> 1 MiB threshold)
  const baseListing = {
    kind: "cartridge",
    namespace: member.id,
    name: "Large Boundary Cart",
    description: "Boundary test for >1 MiB R2 prepare provenance validation",
    platforms: ["Web"],
    version: "1.0.0",
    topology: "local",
    primaryGenre: "arcade",
    systemId: "gba",
    cartridgeSha256: largeSha,
    spdx: "MIT",
    licenseState: "declared",
    upstreamUrl: `https://github.com/developing-today/code/tree/${"a".repeat(40)}/roms`,
    upstreamRevision: "a".repeat(40),
  };

  function countReservedSlots() {
    try {
      const rows = db.sql.exec("SELECT count(*) AS n FROM package_objects").toArray();
      return Number(rows[0]?.n ?? 0);
    } catch {
      return 0;
    }
  }

  async function postPrepare(extraProvenance) {
    const req = new Request(`${ORIGIN}/try/store/api`, {
      method: "POST",
      headers: {
        origin: ORIGIN,
        "content-type": "application/json",
      },
      body: JSON.stringify({
        op: "prepare",
        listing: baseListing,
        filename: "large-boundary.gba",
        size: largeSize,
        sha256: largeSha,
        ...extraProvenance,
      }),
    });
    return storeResponse(req, db, member, assets, bucket);
  }

  // Invalid Case 1: invalid SPDX expression in prepare provenance.
  const badSpdxRes = await postPrepare({
    spdx: "NOT A VALID SPDX !!! ;;;",
  });
  assert.equal(
    badSpdxRes.status,
    400,
    `op:"prepare" with invalid SPDX must fail closed with HTTP 400, got ${badSpdxRes.status}: ${await badSpdxRes.clone().text()}`,
  );
  assert.equal(countReservedSlots(), 0, "Invalid SPDX prepare must NOT reserve any R2 upload slot in package_objects");
  assert.equal(bucket.putCount, 0);

  // Invalid Case 2: malformed commit SHA in prepare provenance.
  const badCommitRes = await postPrepare({
    spdx: "MIT",
    repo: { fullName: "developing-today/code" },
    commit: { sha: "not-a-valid-40-char-commit-sha" },
  });
  assert.equal(
    badCommitRes.status,
    400,
    `op:"prepare" with malformed commit SHA must fail closed with HTTP 400, got ${badCommitRes.status}: ${await badCommitRes.clone().text()}`,
  );
  assert.equal(countReservedSlots(), 0, "Malformed commit SHA prepare must NOT reserve any R2 upload slot in package_objects");
  assert.equal(bucket.putCount, 0);
});
