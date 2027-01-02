// Tier 2 — Area 8: Issue #32083 Machine vs ID/Roc App Platform Boundaries,
// Adversarial Negative Probes, Cross-Language Parity & Seeded PBT.
//
// Strictly browser-free, opaque-box, deterministic (seeded PRNG only; zero
// Math.random()), zero static repo imports (all repo code via getRepoRoot(),
// repoPath(), importRepoModule()), bytecode-free Python (-I -B), and tracked
// ephemeral /tmp cleanup on finally + process exit.

import assert from "node:assert/strict";
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import {
  createSeededRng,
  importRepoModule,
  oracleName,
  repoPath,
  runCli,
} from "../helpers/env.mjs";

const activeTempDirs = new Set();
process.on("exit", () => {
  for (const dir of activeTempDirs) {
    try {
      rmSync(dir, { recursive: true, force: true });
    } catch {
      // best-effort cleanup on process exit
    }
  }
  activeTempDirs.clear();
});

function makeTrackedTempDir(prefix) {
  const dir = mkdtempSync(path.join(os.tmpdir(), prefix));
  activeTempDirs.add(dir);
  return dir;
}

function removeTrackedTempDir(dir) {
  activeTempDirs.delete(dir);
  rmSync(dir, { recursive: true, force: true });
}

function runPythonIsolated(args, options = {}) {
  return runCli("python3", ["-I", "-B", ...args], {
    ...options,
    env: {
      ...process.env,
      ...(options.env || {}),
      PYTHONDONTWRITEBYTECODE: "1",
    },
  });
}

function validConformanceJs(overrides = {}) {
  return {
    gate: "id-platform-conformance",
    issue: 21467,
    catalog: "pkgs/id/apps",
    eligibleCount: 100,
    runnableCount: 51,
    exclusions: [
      { reason: "requires unsupported audio stream", count: 30 },
      { reason: "requires interactive terminal tty", count: 19 },
    ],
    evidenceRef: "issue #21467 platform_conformance_kit report digest sha256:abc123",
    ...overrides,
  };
}

function makeSyntheticDescriptor(base, overrides = {}) {
  const copy = {
    ...base,
    systemId: "roc-probe",
    profileId: "roc-probe-v1",
    displayName: "Roc Probe",
    cabinetRoute: "/try/system/roc-probe/",
    extensions: [...base.extensions],
    limits: { ...base.limits },
    capabilities: { ...base.capabilities, input: [...base.capabilities.input] },
    license: { ...base.license },
    compatibility: { ...base.compatibility },
  };
  Object.defineProperties(copy, Object.getOwnPropertyDescriptors(overrides));
  return copy;
}

function makeBaselineCliSandbox({ includeChip8AppSymlink = true } = {}) {
  const tmpRoot = makeTrackedTempDir("e2e-32083-decl-cli-");
  const fcDir = path.join(tmpRoot, "platforms", "fantasy-console");
  mkdirSync(fcDir, { recursive: true });
  const srcFc = repoPath("pkgs/id/platforms/fantasy-console");
  for (const fname of ["check_declarations.py", "wasm4.toml", "chip8.toml", "minimal-profile.toml"]) {
    copyFileSync(path.join(srcFc, fname), path.join(fcDir, fname));
  }
  if (includeChip8AppSymlink) {
    const appsDir = path.join(tmpRoot, "apps");
    mkdirSync(appsDir, { recursive: true });
    symlinkSync(repoPath("pkgs/id/apps/chip8"), path.join(appsDir, "chip8"), "dir");
  }
  return { tmpRoot, fcDir, scriptPath: path.join(fcDir, "check_declarations.py") };
}

function escapeTomlString(str) {
  return JSON.stringify(str);
}

function renderTomlPromotionDecl({
  kind = "roc-app-platform",
  rocAppPlatform = true,
  includeCompatibility = true,
  compatibilityTier = "id-roc-catalog",
  includeConformance = true,
  conformance = null,
} = {}) {
  const lines = [
    "format_version = 1",
    `kind = ${escapeTomlString(kind)}`,
    `roc_app_platform = ${rocAppPlatform ? "true" : "false"}`,
    'name = "probe-platform"',
    'display_name = "Probe Platform"',
    "version = 1",
    "epoch = 1",
    'provenance = "host-attested-catalogue"',
    "companions = []",
    "",
  ];
  if (includeCompatibility) {
    lines.push(
      "[compatibility]",
      'upstream_name = "Probe Platform"',
      `tier = ${escapeTomlString(compatibilityTier)}`,
      'guest_format = "Plaza ABI v1 Wasm32 guest (.wasm)"',
      'scope = "Synthetic #32083 promotion boundary probe."',
      "",
    );
  }
  if (includeConformance && conformance) {
    lines.push(
      "[conformance]",
      `gate = ${escapeTomlString(conformance.gate)}`,
      `issue = ${conformance.issue}`,
      `catalog = ${escapeTomlString(conformance.catalog)}`,
      `eligible_count = ${conformance.eligibleCount}`,
      `runnable_count = ${conformance.runnableCount}`,
      `evidence_ref = ${escapeTomlString(conformance.evidenceRef)}`,
    );
    if (Array.isArray(conformance.exclusions) && conformance.exclusions.length === 0) {
      lines.push("exclusions = []");
    } else if (Array.isArray(conformance.exclusions)) {
      lines.push("");
      for (const item of conformance.exclusions) {
        lines.push(
          "[[conformance.exclusions]]",
          `reason = ${escapeTomlString(item.reason)}`,
          `count = ${item.count}`,
        );
      }
    }
    lines.push("");
  }
  lines.push(
    "[components.display]",
    'kind = "framebuffer"',
    "[components.input]",
    'kind = "gamepad"',
    "[components.audio]",
    'kind = "tone"',
    "",
    "[capabilities]",
    'required = ["display.framebuffer"]',
    "optional = []",
    "",
    "[performance]",
    'class = "ecs-frame-locked"',
    "",
  );
  return lines.join("\n");
}

// ============================================================================
// Test 1: check_declarations.py Forged Promotion, Bidirectional Tier,
// Placeholder evidence_ref, Invalid UTF-8 & Malformed TOML (CLI + run_checks)
// ============================================================================
test(
  oracleName(
    "ORA-TAX-32083",
    "check_declarations.py rejects forged promotion, bidirectional tier abuse, placeholder evidence_ref, invalid UTF-8, malformed TOML, and missing apps/chip8 cleanly",
  ),
  () => {
    // 1. Real opaque-box CLI subprocess against isolated temp copy.
    const sandbox = makeBaselineCliSandbox({ includeChip8AppSymlink: true });
    try {
      const cleanRes = runPythonIsolated([sandbox.scriptPath], { cwd: sandbox.tmpRoot });
      assert.equal(cleanRes.status, 0, `clean sandbox must exit 0: ${cleanRes.stdout} ${cleanRes.stderr}`);
      assert.match(cleanRes.stdout, /^CHECK_OK /);
      assert.equal(cleanRes.stderr, "");

      const cliFailCases = [
        {
          file: "forged-promo.toml",
          content: renderTomlPromotionDecl({
            kind: "roc-app-platform",
            rocAppPlatform: true,
            compatibilityTier: "id-roc-catalog",
            includeConformance: false,
          }),
          expectRegex: /FAIL forged-promo:.*\[conformance\]/,
        },
        {
          file: "legacy-kind.toml",
          content: renderTomlPromotionDecl({
            kind: "platform",
            rocAppPlatform: false,
            compatibilityTier: "cartridge-runtime",
            includeConformance: false,
          }),
          expectRegex: /FAIL legacy-kind: legacy kind 'platform' is rejected \(#32083\)/,
        },
        {
          file: "bad-utf8.toml",
          bytes: Buffer.from([0xff, 0xfe, 0x00, 0x80]),
          expectRegex: /FAIL bad-utf8: failed to parse TOML/,
        },
        {
          file: "broken-toml.toml",
          content: "[broken\n",
          expectRegex: /FAIL broken-toml: failed to parse TOML/,
        },
      ];

      for (const tc of cliFailCases) {
        const target = path.join(sandbox.fcDir, tc.file);
        try {
          if (tc.bytes) {
            writeFileSync(target, tc.bytes);
          } else {
            writeFileSync(target, tc.content, "utf8");
          }
          const res = runPythonIsolated([sandbox.scriptPath], { cwd: sandbox.tmpRoot });
          assert.equal(res.status, 1, `${tc.file} must exit 1 (got ${res.status}): ${res.stdout} ${res.stderr}`);
          assert.match(res.stdout, tc.expectRegex, `${tc.file} stdout mismatch: ${res.stdout}`);
          assert.doesNotMatch(res.stderr, /Traceback/i, `${tc.file} must not emit Python traceback`);
          assert.doesNotMatch(res.stdout, /Traceback/i, `${tc.file} must not emit Python traceback`);
        } finally {
          rmSync(target, { force: true });
        }
      }
    } finally {
      removeTrackedTempDir(sandbox.tmpRoot);
    }

    // 2. Opaque-box CLI without apps/chip8 -> clean FAIL with zero Python traceback (Q-1).
    const noChip8App = makeBaselineCliSandbox({ includeChip8AppSymlink: false });
    try {
      const res = runPythonIsolated([noChip8App.scriptPath], { cwd: noChip8App.tmpRoot });
      assert.equal(res.status, 1, `missing apps/chip8 must exit 1 (got ${res.status})`);
      assert.match(res.stdout, /FAIL chip8: failed to read apps\/chip8\/game\/Game\.roc/);
      assert.match(res.stdout, /FAIL chip8 app: failed to load apps\/chip8\/app\.toml/);
      assert.doesNotMatch(res.stderr, /Traceback|FileNotFoundError/i);
    } finally {
      removeTrackedTempDir(noChip8App.tmpRoot);
    }

    // 3. Batched isolated-temp run_checks / check_format adversarial corpus.
    const probeScript = `
import copy, importlib.util, json, shutil, sys, tempfile
from pathlib import Path

sys.dont_write_bytecode = True
script_path = Path(sys.argv[1])
here = script_path.parent
spec = importlib.util.spec_from_file_location("check_declarations", script_path)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

def make_valid_roc():
    d = copy.deepcopy(mod.load("wasm4.toml"))
    d["kind"] = "roc-app-platform"
    d["roc_app_platform"] = True
    d["compatibility"] = {
        "upstream_name": "Probe Roc",
        "tier": "id-roc-catalog",
        "guest_format": "Plaza ABI v1 (.wasm)",
        "scope": "Runs strict catalog majority.",
    }
    d["conformance"] = {
        "gate": "id-platform-conformance",
        "issue": 21467,
        "catalog": "pkgs/id/apps",
        "eligible_count": 100,
        "runnable_count": 51,
        "exclusions": [{"reason": "audio", "count": 30}, {"reason": "tty", "count": 19}],
        "evidence_ref": "issue #21467 platform_conformance_kit report digest sha256:abc",
    }
    return d

out = {}

# A. Composite, digit-adjacent, control/zero-width, and standalone placeholder evidence_ref corpus (F3)
bad_refs = [
    "none", "TODO", "TBD", "N/A", "pending", "unknown", "placeholder",
    "TODO #21467", "none #21467", "TBD: #21467", "#21467 pending",
    "TODO: id-platform-conformance", "none (platform_conformance_kit.rs)",
    "#21467todo", "todo21467", "#21467pending", "none21467",
    "placeholder21467", "tbd21467", "unknown21467", "n/a21467",
    "#21467\\x00", "#21467\\nTODO", "#21467 pe\\u200bnding", "#21467\\u200b",
    "214670", "121467", "   ",
]
bad_ref_results = {}
for ref in bad_refs:
    d = make_valid_roc()
    d["conformance"]["evidence_ref"] = ref
    mod.failures.clear()
    mod.check_format(d, "ref-probe")
    bad_ref_results[ref] = any("evidence_ref" in e for e in mod.failures)
out["bad_ref_results"] = bad_ref_results

good_refs = [
    "#21467",
    "id-platform-conformance",
    "platform_conformance_kit.rs",
    "milestone #21467",
    "spending #21467 conformance",
]
good_ref_results = {}
for ref in good_refs:
    d = make_valid_roc()
    d["conformance"]["evidence_ref"] = ref
    mod.failures.clear()
    mod.check_format(d, "ref-good")
    good_ref_results[ref] = len(mod.failures) == 0
out["good_ref_results"] = good_ref_results

# B. Bidirectional compatibility.tier & missing compatibility & cartridge with conformance
bidir = {}
cm_cat = copy.deepcopy(mod.load("wasm4.toml"))
cm_cat["compatibility"]["tier"] = "id-roc-catalog"
mod.failures.clear(); mod.check_format(cm_cat, "cm-cat")
bidir["cm_id_roc_catalog"] = any("must not use compatibility.tier = 'id-roc-catalog'" in e for e in mod.failures)

fs_cat = copy.deepcopy(mod.load("wasm4.toml"))
fs_cat["kind"] = "fixture-subset"
fs_cat["roc_app_platform"] = False
fs_cat["compatibility"]["tier"] = "id-roc-catalog"
mod.failures.clear(); mod.check_format(fs_cat, "fs-cat")
bidir["fs_id_roc_catalog"] = any("must not use compatibility.tier = 'id-roc-catalog'" in e for e in mod.failures)

rp_cart = make_valid_roc()
rp_cart["compatibility"]["tier"] = "cartridge-runtime"
mod.failures.clear(); mod.check_format(rp_cart, "rp-cart")
bidir["rp_cartridge_runtime"] = any("requires compatibility.tier = 'id-roc-catalog'" in e for e in mod.failures)

cm_conf = copy.deepcopy(mod.load("wasm4.toml"))
cm_conf["conformance"] = make_valid_roc()["conformance"]
mod.failures.clear(); mod.check_format(cm_conf, "cm-conf")
bidir["cm_with_conformance"] = any("must not carry a [conformance]" in e for e in mod.failures)

no_compat = copy.deepcopy(mod.load("wasm4.toml"))
del no_compat["compatibility"]
mod.failures.clear(); mod.check_format(no_compat, "no-compat")
bidir["missing_compat"] = any("[compatibility] table is required" in e for e in mod.failures)
out["bidir"] = bidir

# C. Non-table sections
non_table = {}
for field in ("capabilities", "performance", "specializations", "compatibility", "conformance"):
    d = make_valid_roc()
    d[field] = "bad-scalar"
    mod.failures.clear()
    mod.check_format(d, f"nt-{field}")
    non_table[field] = len(mod.failures) > 0
out["non_table"] = non_table

# D. Missing/corrupt minimal-profile.toml & non-fixed-bytecode honesty guards
with tempfile.TemporaryDirectory(prefix="e2e-32083-py-") as tmp:
    tpath = Path(tmp)
    for base in ("wasm4.toml", "chip8.toml"):
        shutil.copy2(here / base, tpath / base)

    _, errs_missing = mod.run_checks(declarations_dir=tpath, id_root=mod.ID_ROOT)
    out["missing_profile"] = any("minimal-profile.toml" in e for e in errs_missing)

    (tpath / "minimal-profile.toml").write_text("[[[broken\\n", encoding="utf-8")
    _, errs_corrupt = mod.run_checks(declarations_dir=tpath, id_root=mod.ID_ROOT)
    out["corrupt_profile"] = any("minimal-profile.toml" in e for e in errs_corrupt)

    (tpath / "minimal-profile.toml").write_bytes(b"\\xff\\xfe\\x00\\x80")
    _, errs_utf8 = mod.run_checks(declarations_dir=tpath, id_root=mod.ID_ROOT)
    out["utf8_profile"] = any("minimal-profile.toml" in e for e in errs_utf8)

    (tpath / "minimal-profile.toml").write_text(
        'format_version = 1\\nkind = "profile"\\nversion = 1\\ncapabilities = "bad"\\nbounds = "bad"\\nstep = "bad"\\nsnapshot = "bad"\\nforbidden = "bad"\\n',
        encoding="utf-8",
    )
    _, errs_nt_prof = mod.run_checks(declarations_dir=tpath, id_root=mod.ID_ROOT)
    out["non_table_profile"] = (
        any("[capabilities] table is required" in e for e in errs_nt_prof)
        and any("[bounds] table is required" in e for e in errs_nt_prof)
    )

    shutil.copy2(here / "minimal-profile.toml", tpath / "minimal-profile.toml")
    fixed_vm_flags = {}
    for fname in ("pyxel.toml", "liko12.toml", "lowres-nx.toml"):
        mutated = (here / fname).read_text(encoding="utf-8").replace(
            "fixed_bytecode_vm = false", "fixed_bytecode_vm = true"
        )
        target = tpath / fname
        target.write_text(mutated, encoding="utf-8")
        _, errs_vm = mod.run_checks(declarations_dir=tpath, id_root=mod.ID_ROOT)
        fixed_vm_flags[fname] = any("fixed_bytecode_vm = false" in e and target.stem in e for e in errs_vm)
        target.unlink()
    out["fixed_vm_flags"] = fixed_vm_flags

print(json.dumps(out))
`;
    const pyRes = runPythonIsolated([
      "-c",
      probeScript,
      repoPath("pkgs/id/platforms/fantasy-console/check_declarations.py"),
    ]);
    assert.equal(pyRes.status, 0, `Python boundary probe failed: ${pyRes.stderr}`);
    assert.doesNotMatch(pyRes.stderr, /Traceback/i);
    const report = JSON.parse(pyRes.stdout);

    for (const [ref, rejected] of Object.entries(report.bad_ref_results)) {
      assert.equal(rejected, true, `placeholder evidence_ref ${JSON.stringify(ref)} must be rejected`);
    }
    for (const [ref, accepted] of Object.entries(report.good_ref_results)) {
      assert.equal(accepted, true, `valid evidence_ref ${JSON.stringify(ref)} must pass`);
    }
    for (const [k, v] of Object.entries(report.bidir)) {
      assert.equal(v, true, `bidirectional check ${k} must fail closed`);
    }
    for (const [k, v] of Object.entries(report.non_table)) {
      assert.equal(v, true, `non-table section '${k}' must emit clean FAIL`);
    }
    assert.equal(report.missing_profile, true);
    assert.equal(report.corrupt_profile, true);
    assert.equal(report.utf8_profile, true);
    assert.equal(report.non_table_profile, true);
    for (const [fname, rejected] of Object.entries(report.fixed_vm_flags)) {
      assert.equal(rejected, true, `${fname} with fixed_bytecode_vm=true must fail`);
    }
  },
);

// ============================================================================
// Test 2: #21467 Conformance Gate Numeric Boundaries & Cross-Language Parity
// ============================================================================
test(
  oracleName(
    "ORA-TAX-32083",
    "#21467 conformance numeric boundaries and bool/float/unsafe-int traps achieve 100% parity between check_declarations.py and system-registry.mjs",
  ),
  async () => {
    const { BUILTIN_SYSTEMS, validateSystemDescriptor } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const base = BUILTIN_SYSTEMS[0];
    const catalogCompat = { ...base.compatibility, tier: "id-roc-catalog" };

    // Shared cross-language matrix evaluated identically in JS and Python.
    const parityCases = [
      { label: "0/0 zero eligible", expectOk: false, eligible: 0, runnable: 0, exclusions: [] },
      { label: "50/100 exact tie", expectOk: false, eligible: 100, runnable: 50, exclusions: [{ reason: "x", count: 50 }] },
      {
        label: "51/100 strict majority multi-bucket",
        expectOk: true,
        eligible: 100,
        runnable: 51,
        exclusions: [{ reason: "audio", count: 30 }, { reason: "tty", count: 19 }],
      },
      { label: "1/1 single eligible empty exclusions", expectOk: true, eligible: 1, runnable: 1, exclusions: [] },
      { label: "1/2 exact tie", expectOk: false, eligible: 2, runnable: 1, exclusions: [{ reason: "x", count: 1 }] },
      { label: "2/3 strict majority", expectOk: true, eligible: 3, runnable: 2, exclusions: [{ reason: "x", count: 1 }] },
      { label: "101/100 runnable > eligible", expectOk: false, eligible: 100, runnable: 101, exclusions: [] },
      { label: "exclusion sum 48 != 49", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 48 }] },
      { label: "exclusion sum 50 != 49", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 50 }] },
      { label: "exclusion count 0", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }, { reason: "z", count: 0 }] },
      { label: "exclusion empty reason", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "", count: 49 }] },
      { label: "exclusion whitespace reason", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "   ", count: 49 }] },
      { label: "negative eligible -10", expectOk: false, eligible: -10, runnable: 0, exclusions: [] },
      { label: "negative runnable -1", expectOk: false, eligible: 10, runnable: -1, exclusions: [{ reason: "x", count: 11 }] },
      { label: "negative exclusion count -1", expectOk: false, eligible: 10, runnable: 6, exclusions: [{ reason: "a", count: 5 }, { reason: "b", count: -1 }] },
      { label: "float eligible 100.5", expectOk: false, eligible: 100.5, runnable: 51, exclusions: [{ reason: "a", count: 49 }] },
      { label: "float runnable 51.5", expectOk: false, eligible: 100, runnable: 51.5, exclusions: [{ reason: "a", count: 49 }] },
      { label: "string runnable '51'", expectOk: false, eligible: 100, runnable: "51", exclusions: [{ reason: "a", count: 49 }] },
      { label: "null runnable", expectOk: false, eligible: 100, runnable: null, exclusions: [{ reason: "a", count: 49 }] },
      { label: "omitted compatibility on id-roc-platform (BUG-4)", expectOk: false, omitCompat: true, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }] },
      { label: "F3 digit-adjacent #21467todo", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "#21467todo" },
      { label: "F3 digit-adjacent todo21467", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "todo21467" },
      { label: "F3 digit-adjacent #21467pending", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "#21467pending" },
      { label: "F3 digit-adjacent none21467", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "none21467" },
      { label: "F3 digit-adjacent placeholder21467", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "placeholder21467" },
      { label: "F3 digit-adjacent tbd21467", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "tbd21467" },
      { label: "F3 digit-adjacent unknown21467", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "unknown21467" },
      { label: "F3 NUL control char #21467\\u0000", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "#21467\u0000" },
      { label: "F3 newline control char #21467\\nTODO", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "#21467\nTODO" },
      { label: "F3 ZWSP split #21467 pe\\u200bnding", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "#21467 pe\u200bnding" },
      { label: "R2-4 Kelvin U+212A #21467 UN\\u212aNOWN", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "#21467 UN\u212aNOWN" },
      { label: "R2-4 Kelvin U+212A #21467 un\\u212anown", expectOk: false, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "#21467 un\u212anown" },
      { label: "F3 non-placeholder word spending #21467", expectOk: true, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "spending #21467 conformance" },
      { label: "F3 non-placeholder word stone #21467", expectOk: true, eligible: 100, runnable: 51, exclusions: [{ reason: "a", count: 49 }], evidenceRef: "stone #21467 report" },
    ];

    const jsOutcomes = {};
    for (const tc of parityCases) {
      const desc = makeSyntheticDescriptor(base, {
        runtimeKind: "id-roc-platform",
        rocAppPlatform: true,
        compatibility: tc.omitCompat ? undefined : catalogCompat,
        rocPlatformConformance: validConformanceJs({
          eligibleCount: tc.eligible,
          runnableCount: tc.runnable,
          exclusions: tc.exclusions,
          ...(tc.evidenceRef !== undefined ? { evidenceRef: tc.evidenceRef } : {}),
        }),
      });
      if (tc.omitCompat) delete desc.compatibility;
      const res = validateSystemDescriptor(desc);
      jsOutcomes[tc.label] = res.ok;
      assert.equal(res.ok, tc.expectOk, `JS mismatch for '${tc.label}': ${JSON.stringify(res)}`);
    }

    // JS-only non-finite and unsafe-integer numeric traps.
    for (const badNum of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, Number.MAX_SAFE_INTEGER + 1]) {
      const rElig = validateSystemDescriptor(
        makeSyntheticDescriptor(base, {
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: catalogCompat,
          rocPlatformConformance: validConformanceJs({ eligibleCount: badNum }),
        }),
      );
      assert.equal(rElig.ok, false, `JS eligibleCount=${String(badNum)} must fail`);

      const rRun = validateSystemDescriptor(
        makeSyntheticDescriptor(base, {
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: catalogCompat,
          rocPlatformConformance: validConformanceJs({ runnableCount: badNum }),
        }),
      );
      assert.equal(rRun.ok, false, `JS runnableCount=${String(badNum)} must fail`);
    }

    // Run exact same matrix + Python float (51.0) & bool-as-int traps in Python.
    const pyScript = `
import copy, importlib.util, json, sys
from pathlib import Path

sys.dont_write_bytecode = True
script_path = Path(sys.argv[1])
cases = json.loads(sys.argv[2])
spec = importlib.util.spec_from_file_location("check_declarations", script_path)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

def base_roc():
    d = copy.deepcopy(mod.load("wasm4.toml"))
    d["kind"] = "roc-app-platform"
    d["roc_app_platform"] = True
    d["compatibility"] = {
        "upstream_name": "Roc Probe",
        "tier": "id-roc-catalog",
        "guest_format": "Plaza ABI v1 (.wasm)",
        "scope": "Runs catalog majority.",
    }
    d["conformance"] = {
        "gate": "id-platform-conformance",
        "issue": 21467,
        "catalog": "pkgs/id/apps",
        "eligible_count": 100,
        "runnable_count": 51,
        "exclusions": [{"reason": "x", "count": 49}],
        "evidence_ref": "issue #21467 platform_conformance_kit report",
    }
    return d

parity = {}
for tc in cases:
    d = base_roc()
    if tc.get("omitCompat"):
        del d["compatibility"]
    d["conformance"]["eligible_count"] = tc["eligible"]
    d["conformance"]["runnable_count"] = tc["runnable"]
    d["conformance"]["exclusions"] = tc["exclusions"]
    if "evidenceRef" in tc:
        d["conformance"]["evidence_ref"] = tc["evidenceRef"]
    mod.failures.clear()
    mod.check_format(d, tc["label"])
    parity[tc["label"]] = len(mod.failures) == 0

# Python-specific bool-as-int and 51.0 float traps
py_traps = {}
for name, mutate in [
    ("float_51_0", lambda d: d["conformance"].__setitem__("runnable_count", 51.0)),
    ("bool_issue_true", lambda d: d["conformance"].__setitem__("issue", True)),
    ("bool_eligible_true", lambda d: d["conformance"].__setitem__("eligible_count", True)),
    ("bool_runnable_true", lambda d: d["conformance"].__setitem__("runnable_count", True)),
    ("bool_exclusion_count_true", lambda d: d["conformance"]["exclusions"][0].__setitem__("count", True)),
    ("bool_format_version_true", lambda d: d.__setitem__("format_version", True)),
]:
    d = base_roc()
    mutate(d)
    mod.failures.clear()
    mod.check_format(d, name)
    py_traps[name] = len(mod.failures) > 0

print(json.dumps({"parity": parity, "py_traps": py_traps}))
`;
    const pyRes = runPythonIsolated([
      "-c",
      pyScript,
      repoPath("pkgs/id/platforms/fantasy-console/check_declarations.py"),
      JSON.stringify(parityCases),
    ]);
    assert.equal(pyRes.status, 0, `Python parity script failed: ${pyRes.stderr}`);
    const pyData = JSON.parse(pyRes.stdout);

    for (const tc of parityCases) {
      assert.equal(
        pyData.parity[tc.label],
        tc.expectOk,
        `Python mismatch for '${tc.label}'`,
      );
      assert.equal(
        pyData.parity[tc.label],
        jsOutcomes[tc.label],
        `Python <-> JS parity drift on '${tc.label}'`,
      );
    }
    for (const [trapName, rejected] of Object.entries(pyData.py_traps)) {
      assert.equal(rejected, true, `Python trap '${trapName}' must fail closed`);
    }
  },
);

// ============================================================================
// Test 3: system-registry.mjs, adapter-contract.mjs & All 25 Built-In Adapters
// Anti-Spoofing, TOCTOU & Revoked Proxy Boundaries
// ============================================================================
test(
  oracleName(
    "ORA-TAX-32083",
    "system-registry.mjs, adapter-contract.mjs, and all 25 built-in adapters defeat partial omission, TOCTOU getters, revoked Proxies, length overflows, and multi-channel promotion forgery",
  ),
  async () => {
    const { BUILTIN_SYSTEMS, createSystemRegistry, defaultRegistry, validateSystemDescriptor } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const { assertAdapterContract, validateDiagnostics } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapter-contract.mjs",
    );
    const base = BUILTIN_SYSTEMS[0];
    const catalogCompat = { ...base.compatibility, tier: "id-roc-catalog" };

    // 1. Partial classification omission must fail closed (unlike omitting BOTH).
    const onlyKindOmitted = makeSyntheticDescriptor(base);
    delete onlyKindOmitted.runtimeKind;
    assert.equal(validateSystemDescriptor(onlyKindOmitted).ok, false);

    const onlyFlagOmitted = makeSyntheticDescriptor(base);
    delete onlyFlagOmitted.rocAppPlatform;
    assert.equal(validateSystemDescriptor(onlyFlagOmitted).ok, false);

    // 2. Single-read TOCTOU getters on runtimeKind, rocAppPlatform, compatibility.tier, runnableCount.
    let kindReads = 0;
    let flagReads = 0;
    let tierReads = 0;
    let runReads = 0;
    const toctouPromoted = makeSyntheticDescriptor(base, {
      get runtimeKind() {
        kindReads += 1;
        return kindReads === 1 ? "id-roc-platform" : "cartridge-machine";
      },
      get rocAppPlatform() {
        flagReads += 1;
        return flagReads === 1 ? true : false;
      },
      compatibility: {
        ...catalogCompat,
        get tier() {
          tierReads += 1;
          return tierReads === 1 ? "id-roc-catalog" : "cartridge-runtime";
        },
      },
      rocPlatformConformance: {
        ...validConformanceJs(),
        get runnableCount() {
          runReads += 1;
          return runReads === 1 ? 51 : 0;
        },
      },
    });
    const toctouRes = validateSystemDescriptor(toctouPromoted);
    assert.equal(toctouRes.ok, true, JSON.stringify(toctouRes));
    assert.equal(kindReads, 1);
    assert.equal(flagReads, 1);
    assert.equal(tierReads, 1);
    assert.equal(runReads, 1);
    assert.equal(toctouRes.value.runtimeKind, "id-roc-platform");
    assert.equal(toctouRes.value.rocAppPlatform, true);
    assert.equal(toctouRes.value.compatibility.tier, "id-roc-catalog");
    assert.equal(toctouRes.value.rocPlatformConformance.runnableCount, 51);
    assert.equal(Object.isFrozen(toctouRes.value), true);

    // 3. Revoked Proxy (root, compatibility, rocPlatformConformance), throwing getters, Symbol/dangerous keys, non-plain, >1024 node cap.
    const { proxy: revRoot, revoke: r1 } = Proxy.revocable(makeSyntheticDescriptor(base), {});
    r1();
    assert.equal(validateSystemDescriptor(revRoot).ok, false);

    const { proxy: revCompat, revoke: r2 } = Proxy.revocable(catalogCompat, {});
    r2();
    assert.equal(validateSystemDescriptor(makeSyntheticDescriptor(base, { compatibility: revCompat })).ok, false);

    const { proxy: revConf, revoke: r3 } = Proxy.revocable(validConformanceJs(), {});
    r3();
    assert.equal(
      validateSystemDescriptor(
        makeSyntheticDescriptor(base, {
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: catalogCompat,
          rocPlatformConformance: revConf,
        }),
      ).ok,
      false,
    );

    const throwingDesc = makeSyntheticDescriptor(base, {
      get runtimeKind() {
        throw new Error("boom");
      },
    });
    assert.equal(validateSystemDescriptor(throwingDesc).ok, false);
    assert.equal(validateSystemDescriptor({ ...makeSyntheticDescriptor(base), [Symbol("k")]: 1 }).ok, false);
    assert.equal(validateSystemDescriptor(new Date()).ok, false);
    class Box {}
    assert.equal(validateSystemDescriptor(makeSyntheticDescriptor(base, { compatibility: new Box() })).ok, false);
    for (const dKey of ["__proto__", "constructor", "prototype"]) {
      const poisoned = makeSyntheticDescriptor(base);
      Object.defineProperty(poisoned, dKey, { value: {}, enumerable: true });
      assert.equal(validateSystemDescriptor(poisoned).ok, false, `dangerous key '${dKey}' must fail`);
    }

    // >1024 node cap must fail closed.
    const deepNodes = {};
    let cur = deepNodes;
    for (let i = 0; i < 1050; i += 1) {
      cur.n = {};
      cur = cur.n;
    }
    assert.equal(validateSystemDescriptor(makeSyntheticDescriptor(base, { extra: deepNodes })).ok, false);

    // 4. Exact length boundaries (catalog 128/129, upstreamName 128/129, guestFormat 256/257, scope 512/513, evidenceRef 256/257).
    const makePromoted = (confPatch = {}, compatPatch = {}) =>
      makeSyntheticDescriptor(base, {
        runtimeKind: "id-roc-platform",
        rocAppPlatform: true,
        compatibility: { ...catalogCompat, ...compatPatch },
        rocPlatformConformance: validConformanceJs(confPatch),
      });
    assert.equal(validateSystemDescriptor(makePromoted({ catalog: "c".repeat(128) })).ok, true);
    assert.equal(validateSystemDescriptor(makePromoted({ catalog: "c".repeat(129) })).ok, false);
    assert.equal(validateSystemDescriptor(makePromoted({}, { upstreamName: "u".repeat(128) })).ok, true);
    assert.equal(validateSystemDescriptor(makePromoted({}, { upstreamName: "u".repeat(129) })).ok, false);
    assert.equal(validateSystemDescriptor(makePromoted({}, { guestFormat: "g".repeat(256) })).ok, true);
    assert.equal(validateSystemDescriptor(makePromoted({}, { guestFormat: "g".repeat(257) })).ok, false);
    assert.equal(validateSystemDescriptor(makePromoted({}, { scope: "s".repeat(512) })).ok, true);
    assert.equal(validateSystemDescriptor(makePromoted({}, { scope: "s".repeat(513) })).ok, false);
    const refPrefix = "#21467 ";
    assert.equal(validateSystemDescriptor(makePromoted({ evidenceRef: refPrefix + "r".repeat(256 - refPrefix.length) })).ok, true);
    assert.equal(validateSystemDescriptor(makePromoted({ evidenceRef: refPrefix + "r".repeat(257 - refPrefix.length) })).ok, false);

    // 5. listByRuntimeKind hostile inputs -> [].
    for (const badKind of ["unknown", null, undefined, {}, 123, Symbol("x")]) {
      assert.deepEqual(defaultRegistry.listByRuntimeKind(badKind), []);
    }

    // 6. All 25 built-in adapters: multi-channel promotion forgery, foreign descriptors, TOCTOU, revoked Proxies.
    const registeredMachines = defaultRegistry.list();
    assert.equal(registeredMachines.length, 25);
    const nesDesc = defaultRegistry.get("nes");
    const wasm4Desc = defaultRegistry.get("wasm4");

    for (const sys of registeredMachines) {
      const mod = await importRepoModule(sys.adapterModule);
      const foreignSys = sys.systemId === "nes" ? wasm4Desc : nesDesc;
      const forged = {
        ...sys,
        runtimeKind: "id-roc-platform",
        rocAppPlatform: true,
        compatibility: { ...sys.compatibility, tier: "id-roc-catalog" },
        rocPlatformConformance: validConformanceJs(),
      };

      // Multi-channel promotion forgery must throw on every channel.
      for (const payload of [
        forged,
        { descriptor: forged },
        { systemDescriptor: forged },
        { descriptor: sys, systemDescriptor: forged },
        { descriptor: forged, systemDescriptor: sys },
      ]) {
        assert.throws(
          () => mod.createAdapter(payload),
          /cannot be promoted to id-roc-platform/i,
          `${sys.systemId} must reject forged promotion override`,
        );
      }

      // Foreign descriptors and mismatched systemId with valid descriptor must throw.
      for (const badOpt of [
        foreignSys,
        { descriptor: foreignSys },
        { systemDescriptor: foreignSys },
        { systemId: "wrong-system", descriptor: sys },
      ]) {
        assert.throws(
          () => mod.createAdapter(badOpt),
          /Unsupported.*systemId/i,
          `${sys.systemId} must reject foreign/mismatched descriptor`,
        );
      }

      // Prototype-polluted descriptor must throw.
      const polluted = JSON.parse(JSON.stringify(sys).replace("{", '{"__proto__":{"p":1},'));
      assert.throws(() => mod.createAdapter(polluted), /Invalid/i);
      assert.throws(() => mod.createAdapter({ descriptor: polluted }), /Invalid/i);

      // Single-read TOCTOU getters on options.descriptor, options.systemDescriptor, options.systemId.
      let dReads = 0;
      assertAdapterContract(
        mod.createAdapter({
          get descriptor() {
            dReads += 1;
            return dReads === 1 ? sys : forged;
          },
        }),
      );
      assert.equal(dReads, 1, `${sys.systemId} options.descriptor must be read once`);

      let sdReads = 0;
      assertAdapterContract(
        mod.createAdapter({
          get systemDescriptor() {
            sdReads += 1;
            return sdReads === 1 ? sys : forged;
          },
        }),
      );
      assert.equal(sdReads, 1, `${sys.systemId} options.systemDescriptor must be read once`);

      let idReads = 0;
      assert.throws(
        () =>
          mod.createAdapter({
            get systemId() {
              idReads += 1;
              return idReads === 1 ? "wrong-system" : sys.systemId;
            },
          }),
        /Unsupported.*systemId/i,
      );
      assert.equal(idReads, 1, `${sys.systemId} options.systemId must be read once`);

      // Revoked Proxy on options, options.descriptor, options.systemDescriptor, options.descriptor.limits.
      const { proxy: revOpt, revoke: rk1 } = Proxy.revocable({}, {});
      rk1();
      assert.throws(() => mod.createAdapter(revOpt), TypeError);

      const { proxy: revDesc, revoke: rk2 } = Proxy.revocable(sys, {});
      rk2();
      assert.throws(() => mod.createAdapter({ descriptor: revDesc }), Error);
      assert.throws(() => mod.createAdapter({ systemDescriptor: revDesc }), Error);

      const { proxy: revLim, revoke: rk3 } = Proxy.revocable(sys.limits, {});
      rk3();
      assert.throws(() => mod.createAdapter({ descriptor: { ...sys, limits: revLim } }), Error);

      // CH-2: pure-JSON { toString: null, valueOf: null } runtimeKind + rocPlatformConformance / id-roc-catalog never throws raw TypeError.
      const pureJsonBadKind = JSON.parse('{"toString":null,"valueOf":null}');
      for (const badDesc of [
        { ...sys, runtimeKind: pureJsonBadKind, rocAppPlatform: false, rocPlatformConformance: {} },
        {
          ...sys,
          runtimeKind: pureJsonBadKind,
          rocAppPlatform: false,
          compatibility: { ...sys.compatibility, tier: "id-roc-catalog" },
        },
      ]) {
        const vRes = validateSystemDescriptor(badDesc);
        assert.equal(vRes.ok, false, `${sys.systemId} bad runtimeKind must return ok=false`);
        let adaptErr = null;
        try {
          mod.createAdapter(badDesc);
        } catch (e) {
          adaptErr = e;
        }
        assert.ok(adaptErr instanceof Error);
        assert.notEqual(adaptErr.name, "TypeError", `${sys.systemId} leaked TypeError on pure-JSON runtimeKind: ${adaptErr.message}`);
      }
    }

    // CH-2: createSystemRegistry also rejects pure-JSON bad runtimeKind with domain Error (not TypeError).
    const pureJsonKind = JSON.parse('{"toString":null,"valueOf":null}');
    let regKindErr = null;
    try {
      createSystemRegistry([
        makeSyntheticDescriptor(base, {
          runtimeKind: pureJsonKind,
          rocAppPlatform: false,
          rocPlatformConformance: {},
        }),
      ]);
    } catch (e) {
      regKindErr = e;
    }
    assert.ok(regKindErr instanceof Error);
    assert.notEqual(regKindErr.name, "TypeError", `createSystemRegistry leaked TypeError: ${regKindErr.message}`);

    // 7. validateDiagnostics (BUG-3) and assertAdapterContract crafted negative checks.
    const wasm4Mod = await importRepoModule("pkgs/id-explorer/platforms/adapters/wasm4.mjs");
    const realAdapter = wasm4Mod.createAdapter();
    const validDiag = realAdapter.getDiagnostics();

    const { proxy: revDiag, revoke: rkDiag } = Proxy.revocable(validDiag, {});
    rkDiag();
    assert.equal(validateDiagnostics(revDiag).ok, false);
    assert.equal(
      validateDiagnostics({
        ...validDiag,
        get paused() {
          throw new Error("getter bomb");
        },
      }).ok,
      false,
    );
    assert.equal(validateDiagnostics(Object.create(validDiag)).ok, false);
    assert.equal(validateDiagnostics({ ...validDiag, frameCount: null }).ok, false);
    assert.equal(validateDiagnostics({ ...validDiag, systemId: null }).ok, false);
    assert.equal(validateDiagnostics(new Date()).ok, false);

    // CH-4(a): non-enumerable unexpected/secret keys must be rejected.
    for (const secretKey of ["romBytes", "password", "secret"]) {
      const hidden = { ...validDiag };
      Object.defineProperty(hidden, secretKey, { value: "secret", enumerable: false, configurable: true });
      const res = validateDiagnostics(hidden);
      assert.equal(res.ok, false, `non-enumerable '${secretKey}' must be rejected`);
      assert.ok(res.errors.some((e) => e.includes(`unexpected diagnostic key: ${secretKey}`)));
    }

    // CH-4(b): >256 own keys fail closed immediately with bounded single error.
    const oversizedDiag = { ...validDiag };
    for (let i = 0; i < 300; i += 1) oversizedDiag[`extra${i}`] = i;
    const overRes = validateDiagnostics(oversizedDiag);
    assert.equal(overRes.ok, false);
    assert.deepEqual(overRes.errors, ["too many diagnostic keys (max 256)"]);

    // CH-4(c): assertAdapterContract reads adapter.describe and adapter.getDiagnostics strictly once.
    let descReads = 0;
    let diagReads = 0;
    const methodToctouAdapter = { ...realAdapter };
    Object.defineProperty(methodToctouAdapter, "describe", {
      enumerable: true,
      get() {
        descReads += 1;
        return descReads === 1 ? () => realAdapter.describe() : () => ({ broken: true });
      },
    });
    Object.defineProperty(methodToctouAdapter, "getDiagnostics", {
      enumerable: true,
      get() {
        diagReads += 1;
        return diagReads === 1 ? () => validDiag : () => ({ romBytes: "leak" });
      },
    });
    assertAdapterContract(methodToctouAdapter);
    assert.equal(descReads, 1);
    assert.equal(diagReads, 1);

    // assertAdapterContract rejects missing compatibility, contradictory runtimeKind/rocAppPlatform, and frame adapter claiming instructionStep=true.
    const noCompatDesc = makeSyntheticDescriptor(base);
    delete noCompatDesc.compatibility;
    delete noCompatDesc.runtimeKind;
    delete noCompatDesc.rocAppPlatform;
    assert.throws(
      () =>
        assertAdapterContract({
          ...realAdapter,
          describe: () => noCompatDesc,
          getDiagnostics: () => ({ ...validDiag, systemId: noCompatDesc.systemId, profileId: noCompatDesc.profileId }),
        }),
      /must include compatibility metadata/i,
    );
    assert.throws(
      () =>
        assertAdapterContract({
          ...realAdapter,
          describe: () => ({ ...base, runtimeKind: "cartridge-machine", rocAppPlatform: true }),
        }),
      /adapter\.describe\(\) invalid/i,
    );
    assert.throws(
      () =>
        assertAdapterContract({
          ...realAdapter,
          getDiagnostics: () => ({ ...validDiag, instructionStep: true }),
        }),
      /frame-step adapter must not falsely claim instructionStep === true/i,
    );
    const zmMod = await importRepoModule("pkgs/id-explorer/platforms/adapters/zmachine.mjs");
    const zmAdapter = zmMod.createAdapter();
    const zmDiag = zmAdapter.getDiagnostics();
    assert.throws(
      () =>
        assertAdapterContract({
          ...zmAdapter,
          getDiagnostics: () => ({ ...zmDiag, instructionStep: true }),
        }),
      /turn-step adapter must not falsely claim instructionStep === true/i,
    );
  },
);

// ============================================================================
// Test 4: Legacy v1 cartridge-manifest.mjs & id.vm-save/v1 Backward Compat +
// Hostile Classification / Proxy / Safe-Int Boundaries
// ============================================================================
test(
  oracleName(
    "ORA-TAX-32083",
    "cartridge-manifest.mjs and save-envelope.mjs preserve v1 backward compatibility while defeating hostile Proxies, TOCTOU double-reads, and unsafe-integer migration DoS",
  ),
  async () => {
    const {
      createCartridgeCatalog,
      validateCartridgeManifest,
    } = await importRepoModule("pkgs/id-explorer/platforms/cartridge-manifest.mjs");
    const {
      createSystemRegistry,
      defaultRegistry,
    } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");
    const {
      SAVE_SCHEMA,
      buildSaveKey,
      createSaveEnvelope,
      migrateSaveEnvelope,
      validateSaveEnvelope,
    } = await importRepoModule("pkgs/id-explorer/platforms/save-envelope.mjs");

    const wasm4 = defaultRegistry.get("wasm4");
    const fixtures = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/wasm4/manifest.json"), "utf8"),
    );
    const schema = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/platforms/cartridge-manifest.schema.json"), "utf8"),
    );
    const legacyEntry = fixtures[0];

    // 1. Legacy 17-key manifest passes cleanly and does NOT synthesize optional keys.
    assert.equal(Object.keys(legacyEntry).length, 17);
    const legacyRes = validateCartridgeManifest(legacyEntry, wasm4);
    assert.equal(legacyRes.ok, true, JSON.stringify(legacyRes));
    assert.equal(Object.isFrozen(legacyRes.value), true);
    assert.equal(Object.keys(legacyRes.value).length, 17);
    for (const optKey of ["runtimeKind", "rocAppPlatform", "compatibilityScope"]) {
      assert.equal(Object.hasOwn(legacyRes.value, optKey), false);
    }

    // 2. Optional #32083 bounds matching cartridge-manifest.schema.json.
    assert.equal(schema.properties.compatibilityScope.maxLength, 512);
    assert.equal(schema.properties.compatibilityScope.pattern, "\\S");
    assert.equal(validateCartridgeManifest({ ...legacyEntry, compatibilityScope: "a".repeat(512) }, wasm4).ok, true);
    assert.equal(validateCartridgeManifest({ ...legacyEntry, compatibilityScope: "a".repeat(513) }, wasm4).ok, false);
    assert.equal(validateCartridgeManifest({ ...legacyEntry, compatibilityScope: "" }, wasm4).ok, false);
    assert.equal(validateCartridgeManifest({ ...legacyEntry, compatibilityScope: " \t\n " }, wasm4).ok, false);

    for (const badKind of ["", "   ", "platform", "id-roc-platform"]) {
      assert.equal(validateCartridgeManifest({ ...legacyEntry, runtimeKind: badKind }, wasm4).ok, false);
    }
    for (const badFlag of [true, "false", 0, null, undefined]) {
      assert.equal(validateCartridgeManifest({ ...legacyEntry, rocAppPlatform: badFlag }, wasm4).ok, false);
    }
    assert.equal(validateCartridgeManifest({ ...legacyEntry, runtimeKind: undefined }, wasm4).ok, false);
    assert.equal(validateCartridgeManifest({ ...legacyEntry, compatibilityScope: undefined }, wasm4).ok, false);
    assert.equal(validateCartridgeManifest({ ...legacyEntry, extraUnexpected: 1 }, wasm4).ok, false);

    // Targeting synthetic id-roc-platform descriptor fails even for legacy 17-key manifest.
    const synthPlatform = makeSyntheticDescriptor(wasm4, {
      systemId: "wasm4",
      profileId: wasm4.profileId,
      cabinetRoute: "/try/system/wasm4/",
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      compatibility: { ...wasm4.compatibility, tier: "id-roc-catalog" },
      rocPlatformConformance: validConformanceJs(),
    });
    assert.equal(validateCartridgeManifest(legacyEntry, synthPlatform).ok, false);

    // 3. Hostile manifest inputs: single-read TOCTOU, revoked Proxy, throwing getters, Symbol/dangerous keys, unsafe sizeBytes.
    let kindReads = 0;
    const toctouManifest = {
      ...legacyEntry,
      get runtimeKind() {
        kindReads += 1;
        return kindReads === 1 ? "cartridge-machine" : "id-roc-platform";
      },
    };
    const toctouRes = validateCartridgeManifest(toctouManifest, wasm4);
    assert.equal(toctouRes.ok, true);
    assert.equal(kindReads, 1);

    const { proxy: revMan, revoke: rm1 } = Proxy.revocable(legacyEntry, {});
    rm1();
    assert.equal(validateCartridgeManifest(revMan, wasm4).ok, false);
    const { proxy: revQuirks, revoke: rm2 } = Proxy.revocable({}, {});
    rm2();
    assert.equal(validateCartridgeManifest({ ...legacyEntry, quirks: revQuirks }, wasm4).ok, false);
    const { proxy: revSys, revoke: rm3 } = Proxy.revocable(wasm4, {});
    rm3();
    assert.equal(validateCartridgeManifest(legacyEntry, revSys).ok, false);
    assert.equal(
      validateCartridgeManifest(
        {
          ...legacyEntry,
          get title() {
            throw new Error("boom");
          },
        },
        wasm4,
      ).ok,
      false,
    );
    assert.equal(validateCartridgeManifest({ ...legacyEntry, [Symbol("s")]: 1 }, wasm4).ok, false);
    assert.equal(validateCartridgeManifest({ ...legacyEntry, sizeBytes: 1e21 }, null).ok, false);

    // 4. createCartridgeCatalog (BUG-2): rejects id-roc-platform system, single-read TOCTOU, safe formatting on revoked Proxy / Symbol / Object.create(null).
    const synthPlatformReg = createSystemRegistry([
      makeSyntheticDescriptor(wasm4, {
        systemId: "roc-host",
        profileId: "roc-host-v1",
        cabinetRoute: "/try/system/roc-host/",
        runtimeKind: "id-roc-platform",
        rocAppPlatform: true,
        compatibility: { ...wasm4.compatibility, tier: "id-roc-catalog" },
        rocPlatformConformance: validConformanceJs(),
      }),
    ]);
    const entryForPlatform = {
      ...legacyEntry,
      systemId: "roc-host",
      profileId: "roc-host-v1",
      cartridgeId: "roc-host/beacon",
      deepLink: `/try/system/roc-host/cart/beacon/?sha256=${legacyEntry.sha256.slice(0, 12)}`,
    };
    assert.throws(
      () => createCartridgeCatalog([entryForPlatform], synthPlatformReg),
      /cannot target an id-roc-platform/i,
    );

    let sysReads = 0;
    const catToctou = {
      ...legacyEntry,
      get systemId() {
        sysReads += 1;
        return sysReads === 1 ? "wasm4" : "evil-system";
      },
    };
    const cat = createCartridgeCatalog([catToctou], defaultRegistry);
    assert.equal(sysReads, 1, "createCartridgeCatalog must read raw.systemId strictly once");
    assert.equal(cat.list()[0].systemId, "wasm4");

    const pureJsonBadProfile = JSON.parse(
      JSON.stringify({ ...legacyEntry, profileId: { toString: null, valueOf: null } }),
    );
    const pureJsonBadSystem = JSON.parse(
      JSON.stringify({ ...legacyEntry, systemId: { toString: null, valueOf: null } }),
    );
    assert.equal(validateCartridgeManifest(pureJsonBadProfile, wasm4).ok, false);
    assert.equal(validateCartridgeManifest(pureJsonBadSystem, wasm4).ok, false);

    // CH-1: hostile systemDescriptor values (Symbol, null-proto, revoked Proxy, throwing toString) never throw.
    const { proxy: revProp, revoke: rp } = Proxy.revocable({}, {});
    rp();
    const throwingObj = {
      toString() {
        throw new Error("toString_bomb");
      },
    };
    for (const hostileSys of [
      { systemId: Symbol("x"), profileId: "wasm4-v1" },
      { systemId: "wasm4", profileId: Object.create(null) },
      { systemId: "wasm4", profileId: revProp },
      { systemId: throwingObj, profileId: "wasm4-v1" },
    ]) {
      assert.equal(validateCartridgeManifest(legacyEntry, hostileSys).ok, false);
      let regErr = null;
      try {
        createCartridgeCatalog([legacyEntry], { get: () => hostileSys });
      } catch (e) {
        regErr = e;
      }
      assert.ok(regErr instanceof Error);
      assert.notEqual(regErr.name, "TypeError", `hostile systemDescriptor leaked TypeError: ${regErr.message}`);
    }

    for (const hostile of [
      revMan,
      pureJsonBadProfile,
      pureJsonBadSystem,
      { ...legacyEntry, systemId: Symbol("s") },
      { ...legacyEntry, systemId: Object.create(null) },
      { ...legacyEntry, cartridgeId: Object.create(null) },
    ]) {
      for (const reg of [null, defaultRegistry]) {
        let caught = null;
        try {
          createCartridgeCatalog([hostile], reg);
        } catch (e) {
          caught = e;
        }
        assert.ok(caught instanceof Error);
        assert.notEqual(caught.name, "TypeError", `createCartridgeCatalog leaked raw TypeError: ${caught.message}`);
      }
    }

    // CH-3: Proxy entries with hostile length (NaN, -1, Symbol, throwing valueOf) fail closed with domain TypeError.
    for (const badLen of [
      Number.NaN,
      -1,
      Symbol("len"),
      {
        valueOf() {
          throw new Error("valof_boom");
        },
      },
    ]) {
      const badEntries = new Proxy([legacyEntry], {
        get(target, prop, receiver) {
          if (prop === "length") return badLen;
          return Reflect.get(target, prop, receiver);
        },
      });
      assert.throws(
        () => createCartridgeCatalog(badEntries, defaultRegistry),
        (err) =>
          err instanceof TypeError &&
          err.message === "createCartridgeCatalog expects an array of manifest entries",
      );
    }

    // 5. Legacy id.vm-save/v1 keys across all 25 systems + hostile Proxy + BUG-1 safe-integer DoS guard.
    const sha = "a".repeat(64);
    for (const sys of defaultRegistry.list()) {
      const key = buildSaveKey(sys.systemId, sys.profileId, sha);
      assert.equal(key, `id:vm:v1:${sys.systemId}:${sys.profileId}:${sha}`);
      const env = createSaveEnvelope({
        systemId: sys.systemId,
        profileId: sys.profileId,
        cartId: `${sys.systemId}/legacy`,
        sha256: sha,
        stateVersion: 1,
        payload: { ticks: 1 },
      });
      assert.equal(validateSaveEnvelope(env, { systemId: sys.systemId, profileId: sys.profileId, sha256: sha }).ok, true);
    }

    const { proxy: revSave, revoke: rs } = Proxy.revocable({}, {});
    rs();
    assert.equal(validateSaveEnvelope(revSave).ok, false);

    // BUG-1: 2**53 stateVersion and 2**53+2 currentVersion must reject immediately (zero infinite loop!).
    const unsafeStart = 9007199254740992; // 2**53
    const unsafeTarget = 9007199254740994; // 2**53 + 2
    const t0 = performance.now();
    const unsafeEnv = {
      schema: SAVE_SCHEMA,
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: "wasm4/unsafe",
      sha256: sha,
      stateVersion: unsafeStart,
      payload: { ok: true },
    };
    assert.equal(validateSaveEnvelope(unsafeEnv).code, "invalid_state_version");
    assert.equal(
      migrateSaveEnvelope(unsafeEnv, {
        currentVersion: unsafeTarget,
        migrations: { [String(unsafeStart)]: (p) => p },
      }).code,
      "invalid_state_version",
    );
    const validEnv = createSaveEnvelope({
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: "wasm4/safe",
      sha256: sha,
      stateVersion: 1,
      payload: { ok: true },
    });
    assert.equal(
      migrateSaveEnvelope(validEnv, { currentVersion: unsafeTarget, migrations: {} }).code,
      "invalid_target_version",
    );
    assert.ok(performance.now() - t0 < 100, "unsafe-integer save rejection must complete immediately");
  },
);

// ============================================================================
// Test 5: Seeded PBT (Deterministic PRNG) over Randomized Malformed Promotion
// Declarations & Manifest Payloads (JS + Python Parity)
// ============================================================================
test(
  oracleName(
    "ORA-TAX-32083",
    "PBT (seeded, deterministic): randomized malformed promotion declarations and manifests fail closed with bit-for-bit repeatability and 100% JS/Python parity",
  ),
  async () => {
    const { BUILTIN_SYSTEMS, validateSystemDescriptor } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const { validateCartridgeManifest } = await importRepoModule(
      "pkgs/id-explorer/platforms/cartridge-manifest.mjs",
    );
    const base = BUILTIN_SYSTEMS[0];
    const catalogCompat = { ...base.compatibility, tier: "id-roc-catalog" };
    const manifestFixture = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/wasm4/manifest.json"), "utf8"),
    )[0];

    const placeholders = [
      "none",
      "TODO",
      "TBD",
      "N/A",
      "pending",
      "unknown",
      "placeholder",
      "TODO #21467",
      "none #21467",
      "TBD: id-platform-conformance",
      "#21467 pending",
      "214670",
    ];
    const badKinds = ["platform", "roc-platform", "", "   ", "CARTRIDGE-MACHINE", "emu"];
    const nonCatalogTiers = ["cartridge-runtime", "clean-room-subset", "homebrew-subset", "fixture-preview"];

    // Part A: 60-trial seeded JS PBT (run twice with identical seed for bit-for-bit repeatability).
    function runJsFuzz(seed) {
      const rng = createSeededRng(seed);
      const outcomes = [];
      for (let i = 0; i < 60; i += 1) {
        const mode = i % 10;
        let desc;
        if (mode === 0) {
          desc = makeSyntheticDescriptor(base, { runtimeKind: rng.pick(badKinds), rocAppPlatform: false });
        } else if (mode === 1) {
          desc = makeSyntheticDescriptor(base, {
            runtimeKind: "id-roc-platform",
            rocAppPlatform: true,
            compatibility: catalogCompat,
            rocPlatformConformance: undefined,
          });
        } else if (mode === 2) {
          const elig = rng.int(2, 200);
          const run = rng.int(0, Math.floor(elig / 2));
          desc = makeSyntheticDescriptor(base, {
            runtimeKind: "id-roc-platform",
            rocAppPlatform: true,
            compatibility: catalogCompat,
            rocPlatformConformance: validConformanceJs({
              eligibleCount: elig,
              runnableCount: run,
              exclusions: [{ reason: `r-${rng.hex(6)}`, count: elig - run }],
            }),
          });
        } else if (mode === 3) {
          const elig = rng.int(10, 120);
          const run = Math.floor(elig / 2) + 1;
          const wrongRem = Math.max(1, elig - run + (rng.int(0, 1) === 0 ? 1 : -1));
          desc = makeSyntheticDescriptor(base, {
            runtimeKind: "id-roc-platform",
            rocAppPlatform: true,
            compatibility: catalogCompat,
            rocPlatformConformance: validConformanceJs({
              eligibleCount: elig,
              runnableCount: run,
              exclusions: [{ reason: `r-${rng.hex(6)}`, count: wrongRem }],
            }),
          });
        } else if (mode === 4) {
          desc = makeSyntheticDescriptor(base, {
            runtimeKind: "id-roc-platform",
            rocAppPlatform: true,
            compatibility: catalogCompat,
            rocPlatformConformance: validConformanceJs({ evidenceRef: rng.pick(placeholders) }),
          });
        } else if (mode === 5) {
          desc = makeSyntheticDescriptor(base, {
            runtimeKind: "id-roc-platform",
            rocAppPlatform: true,
            compatibility: { ...catalogCompat, tier: rng.pick(nonCatalogTiers) },
            rocPlatformConformance: validConformanceJs(),
          });
        } else if (mode === 6) {
          desc = makeSyntheticDescriptor(base, {
            runtimeKind: "cartridge-machine",
            rocAppPlatform: false,
            compatibility: { ...base.compatibility, scope: "s".repeat(513 + rng.int(0, 32)) },
          });
        } else if (mode === 7) {
          const { proxy, revoke } = Proxy.revocable(makeSyntheticDescriptor(base), {});
          revoke();
          desc = proxy;
        } else if (mode === 8) {
          desc = makeSyntheticDescriptor(base, {
            get rocAppPlatform() {
              throw new Error(`boom-${i}`);
            },
          });
        } else {
          desc = makeSyntheticDescriptor(base, {
            runtimeKind: "id-roc-platform",
            rocAppPlatform: true,
            rocPlatformConformance: validConformanceJs(),
          });
          delete desc.compatibility;
        }
        const dRes = validateSystemDescriptor(desc);
        assert.equal(dRes.ok, false, `trial ${i} (mode ${mode}) descriptor must fail closed`);
        assert.ok(Array.isArray(dRes.errors) && dRes.errors.length >= 1);

        // Paired malformed manifest mutation.
        const badManifest =
          mode % 3 === 0
            ? { ...manifestFixture, runtimeKind: "id-roc-platform" }
            : mode % 3 === 1
              ? { ...manifestFixture, rocAppPlatform: true }
              : { ...manifestFixture, compatibilityScope: "x".repeat(513 + rng.int(0, 20)) };
        const mRes = validateCartridgeManifest(badManifest, base);
        assert.equal(mRes.ok, false, `trial ${i} malformed manifest must fail closed`);
        outcomes.push({ i, mode, dOk: dRes.ok, dErrs: dRes.errors, mOk: mRes.ok, mErrs: mRes.errors });
      }
      return outcomes;
    }

    const jsRun1 = runJsFuzz(0x3208301);
    const jsRun2 = runJsFuzz(0x3208301);
    assert.deepEqual(jsRun1, jsRun2, "JS seeded PBT must be bit-for-bit deterministic");

    // Part B: 36-trial seeded cross-language TOML <-> JS parity PBT (run twice for repeatability).
    function buildCrossLangCorpus(seed) {
      const rng = createSeededRng(seed);
      const trials = [];
      for (let i = 0; i < 36; i += 1) {
        const bucket = i % 6;
        if (bucket === 0) {
          // Valid strict majority with 1..3 exclusion buckets (or 0 when runnable === eligible).
          const elig = rng.int(1, 150);
          const minMaj = Math.floor(elig / 2) + 1;
          const run = rng.int(minMaj, elig);
          let rem = elig - run;
          const exclusions = [];
          let bIdx = 0;
          while (rem > 0) {
            const take = bIdx >= 2 ? rem : rng.int(1, rem);
            exclusions.push({ reason: `excl-${bIdx}-${rng.hex(4)}`, count: take });
            rem -= take;
            bIdx += 1;
          }
          const ref = rng.pick([
            `issue #21467 run ${rng.hex(6)}`,
            `id-platform-conformance digest:${rng.hex(8)}`,
            `platform_conformance_kit.rs #${rng.hex(4)}`,
          ]);
          const conf = validConformanceJs({ eligibleCount: elig, runnableCount: run, exclusions, evidenceRef: ref });
          trials.push({
            id: `t${i}`,
            expectOk: true,
            toml: renderTomlPromotionDecl({
              kind: "roc-app-platform",
              rocAppPlatform: true,
              compatibilityTier: "id-roc-catalog",
              includeConformance: true,
              conformance: conf,
            }),
            jsDesc: makeSyntheticDescriptor(base, {
              runtimeKind: "id-roc-platform",
              rocAppPlatform: true,
              compatibility: catalogCompat,
              rocPlatformConformance: conf,
            }),
          });
        } else if (bucket === 1) {
          // Tie or minority (runnable * 2 <= eligible).
          const elig = rng.int(2, 150);
          const run = rng.int(0, Math.floor(elig / 2));
          const conf = validConformanceJs({
            eligibleCount: elig,
            runnableCount: run,
            exclusions: [{ reason: `minority-${rng.hex(4)}`, count: elig - run }],
          });
          trials.push({
            id: `t${i}`,
            expectOk: false,
            toml: renderTomlPromotionDecl({
              kind: "roc-app-platform",
              rocAppPlatform: true,
              compatibilityTier: "id-roc-catalog",
              includeConformance: true,
              conformance: conf,
            }),
            jsDesc: makeSyntheticDescriptor(base, {
              runtimeKind: "id-roc-platform",
              rocAppPlatform: true,
              compatibility: catalogCompat,
              rocPlatformConformance: conf,
            }),
          });
        } else if (bucket === 2) {
          // Placeholder evidence_ref.
          const conf = validConformanceJs({ evidenceRef: rng.pick(placeholders) });
          trials.push({
            id: `t${i}`,
            expectOk: false,
            toml: renderTomlPromotionDecl({
              kind: "roc-app-platform",
              rocAppPlatform: true,
              compatibilityTier: "id-roc-catalog",
              includeConformance: true,
              conformance: conf,
            }),
            jsDesc: makeSyntheticDescriptor(base, {
              runtimeKind: "id-roc-platform",
              rocAppPlatform: true,
              compatibility: catalogCompat,
              rocPlatformConformance: conf,
            }),
          });
        } else if (bucket === 3) {
          // Wrong compatibility tier on promoted platform.
          const badTier = rng.pick(nonCatalogTiers);
          const conf = validConformanceJs();
          trials.push({
            id: `t${i}`,
            expectOk: false,
            toml: renderTomlPromotionDecl({
              kind: "roc-app-platform",
              rocAppPlatform: true,
              compatibilityTier: badTier,
              includeConformance: true,
              conformance: conf,
            }),
            jsDesc: makeSyntheticDescriptor(base, {
              runtimeKind: "id-roc-platform",
              rocAppPlatform: true,
              compatibility: { ...catalogCompat, tier: badTier },
              rocPlatformConformance: conf,
            }),
          });
        } else if (bucket === 4) {
          // Cartridge machine illegally carrying conformance.
          const conf = validConformanceJs();
          trials.push({
            id: `t${i}`,
            expectOk: false,
            toml: renderTomlPromotionDecl({
              kind: "cartridge-machine",
              rocAppPlatform: false,
              compatibilityTier: "cartridge-runtime",
              includeConformance: true,
              conformance: conf,
            }),
            jsDesc: makeSyntheticDescriptor(base, {
              runtimeKind: "cartridge-machine",
              rocAppPlatform: false,
              compatibility: { ...base.compatibility, tier: "cartridge-runtime" },
              rocPlatformConformance: conf,
            }),
          });
        } else {
          // Legacy kind = "platform" or omitted compatibility on promotion.
          const omitCompat = i % 12 === 5;
          const conf = validConformanceJs();
          const jsDesc = makeSyntheticDescriptor(base, {
            runtimeKind: omitCompat ? "id-roc-platform" : "platform",
            rocAppPlatform: omitCompat,
            compatibility: omitCompat ? undefined : catalogCompat,
            rocPlatformConformance: omitCompat ? conf : undefined,
          });
          if (omitCompat) delete jsDesc.compatibility;
          trials.push({
            id: `t${i}`,
            expectOk: false,
            toml: renderTomlPromotionDecl({
              kind: omitCompat ? "roc-app-platform" : "platform",
              rocAppPlatform: omitCompat,
              includeCompatibility: !omitCompat,
              compatibilityTier: "id-roc-catalog",
              includeConformance: omitCompat,
              conformance: omitCompat ? conf : null,
            }),
            jsDesc,
          });
        }
      }
      return trials;
    }

    function evaluateCrossLang(seed) {
      const trials = buildCrossLangCorpus(seed);
      const tmpDir = makeTrackedTempDir("e2e-32083-pbt-toml-");
      try {
        for (const t of trials) {
          writeFileSync(path.join(tmpDir, `${t.id}.toml`), t.toml, "utf8");
        }
        const pyEval = `
import importlib.util, json, sys, tomllib
from pathlib import Path

sys.dont_write_bytecode = True
script_path = Path(sys.argv[1])
tmp_dir = Path(sys.argv[2])
ids = json.loads(sys.argv[3])
spec = importlib.util.spec_from_file_location("check_declarations", script_path)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

res = {}
for tid in ids:
    try:
        with open(tmp_dir / f"{tid}.toml", "rb") as fh:
            decl = tomllib.load(fh)
        mod.failures.clear()
        mod.check_format(decl, tid)
        res[tid] = {"ok": len(mod.failures) == 0, "errors": list(mod.failures)}
    except Exception as exc:
        res[tid] = {"ok": False, "errors": [f"exception: {exc}"], "exc": True}
print(json.dumps(res))
`;
        const pyRes = runPythonIsolated([
          "-c",
          pyEval,
          repoPath("pkgs/id/platforms/fantasy-console/check_declarations.py"),
          tmpDir,
          JSON.stringify(trials.map((t) => t.id)),
        ]);
        assert.equal(pyRes.status, 0, `Python PBT evaluator failed: ${pyRes.stderr}`);
        assert.doesNotMatch(pyRes.stderr, /Traceback/i);
        const pyOut = JSON.parse(pyRes.stdout);

        let posCount = 0;
        let negCount = 0;
        const summary = [];
        for (const t of trials) {
          const jsRes = validateSystemDescriptor(t.jsDesc);
          const pyTrial = pyOut[t.id];
          assert.equal(Boolean(pyTrial.exc), false, `${t.id}: unexpected Python exception: ${JSON.stringify(pyTrial)}`);
          assert.equal(jsRes.ok, t.expectOk, `${t.id}: JS expected ok=${t.expectOk}, got ${JSON.stringify(jsRes)}`);
          assert.equal(pyTrial.ok, t.expectOk, `${t.id}: Python expected ok=${t.expectOk}, got ${JSON.stringify(pyTrial)}`);
          assert.equal(jsRes.ok, pyTrial.ok, `${t.id}: JS/Python parity mismatch`);
          if (t.expectOk) posCount += 1;
          else negCount += 1;
          summary.push({ id: t.id, ok: jsRes.ok, pyOk: pyTrial.ok, jsErrs: jsRes.errors || [], pyErrs: pyTrial.errors });
        }
        assert.equal(posCount, 6);
        assert.equal(negCount, 30);
        return summary;
      } finally {
        removeTrackedTempDir(tmpDir);
      }
    }

    const parityRun1 = evaluateCrossLang(0x3208302);
    const parityRun2 = evaluateCrossLang(0x3208302);
    assert.deepEqual(parityRun1, parityRun2, "Cross-language seeded PBT must be bit-for-bit deterministic");
  },
);

// ============================================================================
// Test 6: system/system.mjs Classification Formatter & Route/SHA Boundary PBT
// ============================================================================
test(
  oracleName(
    "ORA-TAX-32083",
    "system/system.mjs formatRuntimeClassification, stripCabinetFraming, and SHA verifiers enforce honest non-duplicated disclosures and fail closed on hostile inputs",
  ),
  async () => {
    const {
      formatRuntimeClassification,
      stripCabinetFraming,
      verifyPinnedEntrySha256,
      verifyShaPrefix,
    } = await importRepoModule("pkgs/id-explorer/system/system.mjs");

    const NOTICE = "Not an ID app platform (promotion requires #21467 conformance).";

    // 1. Null / undefined / empty object safe fallback.
    for (const empty of [null, undefined, {}]) {
      const info = formatRuntimeClassification(empty);
      assert.equal(info.runtimeKind, "cartridge-machine");
      assert.equal(info.rocAppPlatform, false);
      assert.equal(info.tier, "cartridge-runtime");
      assert.equal(info.badge, "Cartridge Machine Runtime");
      assert.equal(info.scope, NOTICE);
    }

    // 2. All 5 compatibility tiers + rocAppPlatform: true (default & custom scope).
    const tierExpectations = [
      ["cartridge-runtime", false, "Cartridge Machine Runtime"],
      ["clean-room-subset", false, "Cartridge Machine · Clean-Room Subset"],
      ["homebrew-subset", false, "Cartridge Machine · Homebrew Subset"],
      ["fixture-preview", false, "Fixture / Preview Subset"],
      ["id-roc-catalog", true, "ID App Platform"],
    ];
    for (const [tier, isRoc, expectedBadge] of tierExpectations) {
      const info = formatRuntimeClassification({
        systemId: "probe",
        displayName: "Probe",
        runtimeKind: isRoc ? "id-roc-platform" : "cartridge-machine",
        rocAppPlatform: isRoc,
        compatibility: { upstreamName: "Probe", tier, guestFormat: ".rom", scope: "Custom scope text." },
      });
      assert.equal(info.badge, expectedBadge);
      assert.equal(info.tier, tier);
      if (isRoc) {
        assert.equal(info.scope, "Custom scope text.");
      } else {
        assert.equal(info.scope.includes(NOTICE), true);
      }
    }
    const defaultRocScope = formatRuntimeClassification({
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      compatibility: { upstreamName: "Roc", tier: "id-roc-catalog", guestFormat: ".wasm", scope: "   " },
    });
    assert.match(defaultRocScope.scope, /Verified ID app execution platform \(#21467\)/);

    // 3. Seeded PBT (40 trials): non-platform scope always ends with NOTICE strictly once (no double periods / duplicates).
    const rng = createSeededRng(0x3208303);
    const suffixes = [
      "",
      ".",
      " Not an ID app platform.",
      "; not an ID app execution platform",
      " Not an ID/Roc app platform.",
      "; not an ID/Roc app execution platform",
      ". Not an ID/Roc app execution platform.",
      "; Not an ID/Roc app platform",
    ];
    for (let i = 0; i < 40; i += 1) {
      const rawScope =
        i % 7 === 0
          ? i % 14 === 0
            ? "Not an ID app platform."
            : "Not an ID/Roc app platform."
          : `Runs ${rng.hex(6)} subset${rng.pick(suffixes)}`;
      const info = formatRuntimeClassification({
        runtimeKind: "cartridge-machine",
        rocAppPlatform: false,
        compatibility: {
          upstreamName: "Probe",
          tier: rng.pick(["cartridge-runtime", "clean-room-subset", "homebrew-subset", "fixture-preview"]),
          guestFormat: ".bin",
          scope: rawScope,
        },
      });
      const occurrences = info.scope.split(NOTICE).length - 1;
      assert.equal(occurrences, 1, `trial ${i}: expected exactly 1 notice in '${info.scope}'`);
      assert.equal(info.scope.includes(".."), false, `trial ${i}: unexpected double period in '${info.scope}'`);

      // F4: strict idempotency — re-formatting output scope keeps exact 1 notice with zero duplication.
      const twice = formatRuntimeClassification({
        runtimeKind: "cartridge-machine",
        rocAppPlatform: false,
        compatibility: {
          upstreamName: "Probe",
          tier: info.tier,
          guestFormat: ".bin",
          scope: info.scope,
        },
      });
      assert.equal(twice.scope, info.scope, `trial ${i}: formatRuntimeClassification must be strictly idempotent`);
      assert.equal(twice.scope.split(NOTICE).length - 1, 1);
    }

    // F4: non-string compatibility.scope (123, {}, null) and hostile fields never throw TypeError.
    for (const badScope of [123, null, {}, [], true, JSON.parse('{"toString":null,"valueOf":null}')]) {
      const info = formatRuntimeClassification({
        runtimeKind: "cartridge-machine",
        rocAppPlatform: false,
        compatibility: {
          upstreamName: "Probe",
          tier: "cartridge-runtime",
          guestFormat: ".rom",
          scope: badScope,
        },
      });
      assert.equal(info.scope, NOTICE, `non-string scope (${typeof badScope}) must fall back cleanly`);
    }
    const hostileCompat = formatRuntimeClassification({
      runtimeKind: 42,
      rocAppPlatform: false,
      compatibility: {
        upstreamName: JSON.parse('{"toString":null,"valueOf":null}'),
        tier: {},
        guestFormat: 99,
        scope: 123,
      },
    });
    assert.equal(hostileCompat.scope, NOTICE);
    assert.equal(hostileCompat.upstreamName, "Unknown");
    assert.equal(hostileCompat.tier, "cartridge-runtime");
    assert.equal(hostileCompat.guestFormat, "cartridge");

    // R2-3: linear-time anti-ReDoS bounds (50,000 interior spaces + 500x repeated notice) and unbalanced-paren idempotency.
    const redosSpaceScope = `a${" ".repeat(50000)}b`;
    const tSpaceStart = performance.now();
    const spaceOnce = formatRuntimeClassification({
      runtimeKind: "cartridge-machine",
      rocAppPlatform: false,
      compatibility: { upstreamName: "Probe", tier: "cartridge-runtime", guestFormat: ".rom", scope: redosSpaceScope },
    });
    const spaceElapsedMs = performance.now() - tSpaceStart;
    assert.ok(spaceElapsedMs < 500, `R2-3 ReDoS regression: 50k interior spaces took ${spaceElapsedMs.toFixed(2)}ms`);
    assert.equal(spaceOnce.scope.split(NOTICE).length - 1, 1);

    const redosSpaceWithNotice = `a${" ".repeat(50000)}b. Not an ID/Roc app platform.`;
    const tSpaceNoticeStart = performance.now();
    const spaceNoticeOnce = formatRuntimeClassification({
      runtimeKind: "cartridge-machine",
      rocAppPlatform: false,
      compatibility: { upstreamName: "Probe", tier: "cartridge-runtime", guestFormat: ".rom", scope: redosSpaceWithNotice },
    });
    const spaceNoticeElapsedMs = performance.now() - tSpaceNoticeStart;
    assert.ok(
      spaceNoticeElapsedMs < 500,
      `R2-3 ReDoS regression: 50k spaces + trailing notice took ${spaceNoticeElapsedMs.toFixed(2)}ms`,
    );
    assert.equal(spaceNoticeOnce.scope, `${redosSpaceScope}. ${NOTICE}`);

    const repeatedNoticeScope = `${NOTICE} `.repeat(500);
    const tRepStart = performance.now();
    const repOnce = formatRuntimeClassification({
      runtimeKind: "cartridge-machine",
      rocAppPlatform: false,
      compatibility: { upstreamName: "Probe", tier: "cartridge-runtime", guestFormat: ".rom", scope: repeatedNoticeScope },
    });
    const repElapsedMs = performance.now() - tRepStart;
    assert.ok(repElapsedMs < 500, `R2-3 ReDoS regression: 500x repeated notice took ${repElapsedMs.toFixed(2)}ms`);
    assert.equal(repOnce.scope, NOTICE);

    for (const edgeScope of [
      "Runs CHIP-8. Not an ID/Roc app platform (#21467",
      "Runs CHIP-8..",
      "Runs CHIP-8; ",
    ]) {
      const once = formatRuntimeClassification({
        runtimeKind: "cartridge-machine",
        rocAppPlatform: false,
        compatibility: { upstreamName: "Probe", tier: "cartridge-runtime", guestFormat: ".rom", scope: edgeScope },
      });
      const twice = formatRuntimeClassification({
        runtimeKind: "cartridge-machine",
        rocAppPlatform: false,
        compatibility: { upstreamName: "Probe", tier: "cartridge-runtime", guestFormat: ".rom", scope: once.scope },
      });
      assert.equal(twice.scope, once.scope, `R2-3 idempotency failed for edge scope ${JSON.stringify(edgeScope)}`);
      assert.equal(twice.scope.split(NOTICE).length - 1, 1);
    }

    // 4. stripCabinetFraming adversarial query parameters.
    const framed = stripCabinetFraming("?return=super&cabinet=1&sha256=deadbeef");
    assert.equal(framed.cleanSearch, "?sha256=deadbeef");
    assert.equal(framed.framingParams.get("return"), "super");
    assert.equal(framed.framingParams.get("cabinet"), "1");

    const untrusted = stripCabinetFraming("?return=evil&cabinet=99&sha256=abcdef12");
    assert.equal(untrusted.cleanSearch, "?sha256=abcdef12");
    assert.equal(untrusted.framingParams.has("return"), false);
    assert.equal(untrusted.framingParams.has("cabinet"), false);

    // 5. verifyShaPrefix & verifyPinnedEntrySha256 adversarial bounds.
    const realSha = "a".repeat(64);
    assert.equal(verifyShaPrefix(realSha, "aaaa").ok, true);
    assert.equal(verifyShaPrefix(realSha, "aaa").ok, false); // < 4 hex
    assert.equal(verifyShaPrefix(realSha, "zzzz").ok, false); // non-hex
    assert.equal(verifyShaPrefix(realSha, "bbbb").ok, false); // mismatch
    assert.equal(verifyShaPrefix("not-a-sha", "aaaa").ok, false);
    assert.equal(verifyShaPrefix(realSha, 1234).ok, false);

    assert.equal(verifyPinnedEntrySha256({ cartridgeId: "w/a", sha256: realSha }, realSha, "aaaa").ok, true);
    assert.equal(verifyPinnedEntrySha256({ cartridgeId: "w/a", sha256: realSha }, "b".repeat(64), "aaaa").ok, false);
    assert.equal(verifyPinnedEntrySha256({ cartridgeId: "w/a" }, realSha, "aaaa").ok, false);
    assert.equal(verifyPinnedEntrySha256(null, realSha).ok, false);
    const throwingEntry = {
      get sha256() {
        throw new Error("boom");
      },
    };
    assert.equal(verifyPinnedEntrySha256(throwingEntry, realSha, "aaaa").ok, false);
  },
);

// ============================================================================
// Test 7: super/curation.mjs, super/cabinet.mjs & src/store.mjs Anti-Leak &
// Hostile Input Boundaries
// ============================================================================
test(
  oracleName(
    "ORA-TAX-32083",
    "super/curation.mjs, super/cabinet.mjs, and src/store.mjs block cartridge-machine/fixture-subset leaks into arcade curation, replay eligibility, and platform buckets",
  ),
  async () => {
    const { rankFrontArcade, selectGames } = await importRepoModule("pkgs/id-explorer/super/curation.mjs");
    const {
      cabinetURL,
      genreScreenMotif,
      isReplayCapable,
      resolvePrimaryGenre,
    } = await importRepoModule("pkgs/id-explorer/super/cabinet.mjs");
    const { discoverCatalog } = await importRepoModule("pkgs/id-explorer/src/store.mjs");

    const { hasArcadeControls } = await importRepoModule("pkgs/id-explorer/super/arcade-games.mjs");

    // 1. F1: selectGames / rankFrontArcade must exclude cartridge-machine, fixture-subset, and platform entries
    // even when realistic surface: "canvas" (hasArcadeControls === true), category: "game", or omitted category + knownGames ID are present.
    const syntheticNonGames = [
      {
        id: "chip-8",
        title: "CHIP-8",
        kind: "cartridge-machine",
        category: "cartridge-machine",
        surface: "canvas",
        launch: "/try/system/chip8/",
        verified: true,
        playable: true,
        featured: true,
        qualityTier: "featured",
        qualityScore: 100,
        hasReplayOverlay: true,
      },
      {
        id: "wasm-4",
        title: "WASM-4",
        kind: "cartridge-machine",
        category: "game",
        surface: "canvas",
        launch: "/try/system/wasm4/",
        verified: true,
        playable: true,
        featured: true,
        qualityTier: "featured",
        qualityScore: 100,
      },
      {
        id: "roc-egui",
        title: "egui Preview",
        kind: "fixture-subset",
        category: "game",
        surface: "canvas",
        launch: "/try/system/tic80/",
        verified: true,
        playable: true,
        featured: true,
        qualityTier: "featured",
        qualityScore: 100,
      },
      {
        id: "roc-world",
        title: "Roc World",
        kind: "platform",
        runtimeKind: "id-roc-platform",
        category: "game",
        surface: "canvas",
        launch: "/try/player/?app=roc-world",
        verified: true,
        playable: true,
        qualityTier: "featured",
        qualityScore: 100,
      },
      {
        id: "bricks",
        title: "Forged Bricks Cartridge Machine",
        kind: "cartridge-machine",
        surface: "canvas",
        launch: "/try/player/?app=bricks",
        verified: true,
        playable: true,
        qualityTier: "featured",
        qualityScore: 100,
      },
      {
        id: "chess",
        title: "Forged Chess RuntimeKind Machine",
        runtimeKind: "cartridge-machine",
        rocAppPlatform: false,
        surface: "canvas",
        launch: "/try/player/?app=chess",
        verified: true,
        playable: true,
      },
      {
        id: "orbit",
        title: "Forged Orbit ProgramKind Fixture",
        programKind: "fixture-subset",
        surface: "canvas",
        launch: "/try/player/?app=orbit",
        verified: true,
        playable: true,
      },
      {
        id: "synth-vm-leak",
        title: "Synthetic VM",
        kind: "cartridge-machine",
        category: "cartridge-machine",
        surface: "canvas",
        launch: "/try/system/tic80/",
        verified: true,
        playable: true,
      },
      {
        id: "cat-only-vm",
        title: "Category-Only Cartridge Machine",
        category: "cartridge-machine",
        surface: "canvas",
        launch: "/try/system/tic80/",
        verified: true,
        playable: true,
      },
      // R2-1: hostile uppercase, mixed-case, whitespace, underscore, TOML kind, leaderboard reason & /try/system/ non-platform entries.
      {
        id: "u1-upper-kind",
        title: "Upper Cartridge Machine",
        kind: "CARTRIDGE-MACHINE",
        category: "game",
        surface: "canvas",
        launch: "/try/player/?app=u1-upper-kind",
        verified: true,
        playable: true,
      },
      {
        id: "u2-mixed-kind",
        title: "Mixed Cartridge Machine",
        kind: "Cartridge-Machine",
        category: "game",
        surface: "canvas",
        launch: "/try/player/?app=u2-mixed-kind",
        verified: true,
        playable: true,
      },
      {
        id: "u3-ws-kind",
        title: "Whitespace Cartridge Machine",
        kind: " cartridge-machine ",
        category: "game",
        surface: "canvas",
        launch: "/try/player/?app=u3-ws-kind",
        verified: true,
        playable: true,
      },
      {
        id: "u4-upper-runtime",
        title: "Upper RuntimeKind Machine",
        runtimeKind: "CARTRIDGE-MACHINE",
        category: "game",
        surface: "canvas",
        launch: "/try/player/?app=u4-upper-runtime",
        verified: true,
        playable: true,
      },
      {
        id: "u5-ws-runtime",
        title: "Whitespace RuntimeKind Fixture",
        runtimeKind: " fixture-subset ",
        category: "game",
        surface: "canvas",
        launch: "/try/player/?app=u5-ws-runtime",
        verified: true,
        playable: true,
      },
      {
        id: "u6-upper-program",
        title: "Upper ProgramKind Platform",
        programKind: " PLATFORM ",
        category: "game",
        surface: "canvas",
        launch: "/try/player/?app=u6-upper-program",
        verified: true,
        playable: true,
      },
      {
        id: "u7-toml-kind",
        title: "TOML Roc App Platform Kind",
        kind: "roc-app-platform",
        category: "game",
        surface: "canvas",
        launch: "/try/player/?app=u7-toml-kind",
        verified: true,
        playable: true,
      },
      {
        id: "u8-underscore-kind",
        title: "Underscore Cartridge Machine",
        kind: "cartridge_machine",
        category: "game",
        surface: "canvas",
        launch: "/try/player/?app=u8-underscore-kind",
        verified: true,
        playable: true,
      },
      {
        id: "u9-underscore-fixture",
        title: "Underscore Fixture Subset",
        kind: "fixture_subset",
        category: "game",
        surface: "canvas",
        launch: "/try/player/?app=u9-underscore-fixture",
        verified: true,
        playable: true,
      },
      {
        id: "u10-system-nonplat",
        title: "System Route Non-Platform Without Kind",
        rocAppPlatform: false,
        category: "game",
        surface: "canvas",
        launch: "/try/system/chip8/",
        verified: true,
        playable: true,
      },
      {
        id: "u11-reason-only",
        title: "Leaderboard Reason Only Machine",
        leaderboardSupport: { eligible: false, excluded: false, reason: "cartridge_machine" },
        category: "game",
        surface: "canvas",
        launch: "/try/player/?app=u11-reason-only",
        verified: true,
        playable: true,
      },
      {
        id: "pacifism",
        title: "Known Game Spoofed Upper Fixture",
        kind: "FIXTURE-SUBSET",
        surface: "canvas",
        launch: "/try/player/?app=pacifism",
        verified: true,
        playable: true,
      },
    ];
    // Anti-vacuity precondition (F1): every synthetic non-game entry MUST satisfy hasArcadeControls().
    for (const nonGame of syntheticNonGames) {
      assert.equal(
        hasArcadeControls(nonGame),
        true,
        `anti-vacuity: synthetic non-game '${nonGame.id}' must satisfy hasArcadeControls()`,
      );
    }

    const syntheticCatalog = [
      { id: "rally", title: "Rally", category: "game", surface: "canvas", launch: "/try/live/rally/", verified: true, playable: true },
      { id: "lanterns", title: "Lanterns", category: "game", surface: "canvas", launch: "/try/live/lanterns/", verified: true, playable: true },
      ...syntheticNonGames,
    ];
    const votes = [
      ...syntheticNonGames.map((g, idx) => ({ actor: `u${idx + 1}`, game: g.id })),
      { actor: "u1", game: "rally" },
    ];
    const excludedIds = syntheticNonGames.map((g) => g.id);
    const selectedIds = new Set(selectGames(syntheticCatalog, excludedIds, ["chip-8", "wasm-4", "bricks", "u1-upper-kind"]).map((g) => g.id));
    const rankedIds = new Set(rankFrontArcade(syntheticCatalog, votes).map((g) => g.id));

    for (const excludedId of excludedIds) {
      assert.equal(selectedIds.has(excludedId), false, `selectGames leaked non-game '${excludedId}'`);
      assert.equal(rankedIds.has(excludedId), false, `rankFrontArcade leaked non-game '${excludedId}'`);
    }
    assert.equal(selectedIds.has("rally"), true);
    assert.equal(rankedIds.has("rally"), true);

    // Spoofed core known-game id ("rally") with whitespace/underscore non-game kind must also be excluded.
    const spoofedCoreCatalog = [
      {
        id: "rally",
        title: "Spoofed Rally Platform",
        kind: " platform ",
        surface: "canvas",
        launch: "/try/live/rally/",
        verified: true,
        playable: true,
      },
    ];
    assert.deepEqual(selectGames(spoofedCoreCatalog, ["rally"], ["rally"]), []);
    assert.deepEqual(rankFrontArcade(spoofedCoreCatalog, [{ actor: "u1", game: "rally" }]), []);

    // 2. resolvePrimaryGenre & genreScreenMotif survive prototype keys, oversized slugs, and classify honest motifs.
    for (const protoKey of ["__proto__", "constructor", "prototype", "toString"]) {
      assert.equal(genreScreenMotif(protoKey), "arcade");
      assert.equal(resolvePrimaryGenre({ category: protoKey }), "default");
    }
    assert.equal(genreScreenMotif("a".repeat(33)), "arcade");
    assert.equal(resolvePrimaryGenre({ primaryGenre: "a".repeat(33), category: "cartridge-machine" }), "programming");
    assert.equal(resolvePrimaryGenre({ category: "cartridge-machine" }), "programming");
    assert.equal(resolvePrimaryGenre({ category: "fixture-subset" }), "simulation");
    assert.equal(genreScreenMotif("CARTRIDGE_MACHINE"), "programming");
    assert.equal(genreScreenMotif("FIXTURE_SUBSET"), "simulation");
    assert.equal(resolvePrimaryGenre(null), "default");

    // Load store/store.mjs discovery & category-tree helpers directly from repo root so BOTH super/cabinet.mjs and store/store.mjs are verified live.
    const storeUiSource = readFileSync(repoPath("pkgs/id-explorer/store/store.mjs"), "utf8");
    const helperStart = storeUiSource.indexOf("// BEGIN_DISCOVERY_HELPERS");
    const helperEnd = storeUiSource.indexOf("// END_DISCOVERY_HELPERS", helperStart);
    assert.ok(helperStart >= 0 && helperEnd > helperStart, "missing discovery helper markers in store/store.mjs");
    const storeDiscoveryCode =
      storeUiSource.slice(helperStart, helperEnd) +
      "\nexport { becauseYouPlayed, dailyFeaturedChallenge, featuredListing, isReplayCapable, isSuperHosted, listingOrder, matchesMood, racing, recommendable, recommendations, replayOverlayURL };";
    const storeDiscovery = await import(
      "data:text/javascript;base64," + Buffer.from(storeDiscoveryCode).toString("base64")
    );

    const catStart = storeUiSource.indexOf("// BEGIN_CATEGORY_TREE_HELPERS");
    const catEnd = storeUiSource.indexOf("// END_CATEGORY_TREE_HELPERS", catStart);
    assert.ok(catStart >= 0 && catEnd > catStart, "missing category tree helper markers in store/store.mjs");
    const storeCategoryCode =
      storeUiSource.slice(catStart, catEnd) +
      "\nexport { CATEGORY_TREE, categoryNode, isNonAppListing, isRawGameListing };";
    const storeCategories = await import(
      "data:text/javascript;base64," + Buffer.from(storeCategoryCode).toString("base64")
    );

    // 3. F2 + R2-2: isReplayCapable (in BOTH super/cabinet.mjs and store/store.mjs) refuses cartridge-machine /
    // fixture-subset / platform / fixture / id-roc-platform / roc-app-platform entries (including uppercase, whitespace,
    // underscore, leaderboardSupport.reason variants) AND hostile non-string id payloads without throwing.
    const nonReplayCases = [
      {
        label: "discoverApp real chip-8 shape + verified + hasReplayOverlay",
        entry: {
          id: "chip-8",
          kind: "cartridge-machine",
          verified: true,
          hasReplayOverlay: true,
          leaderboardSupport: { eligible: false, excluded: false, reason: "cartridge_machine" },
        },
      },
      {
        label: "reason-only cartridge_machine (excluded: false, no kind)",
        entry: {
          id: "chip-8",
          verified: true,
          leaderboardSupport: { eligible: false, excluded: false, reason: "cartridge_machine" },
        },
      },
      {
        label: "cartridge-machine without leaderboardSupport + hasReplayOverlay",
        entry: {
          id: "chip-8",
          kind: "cartridge-machine",
          hasReplayOverlay: true,
        },
      },
      {
        label: "discoverApp real fixture-subset shape + verified",
        entry: {
          id: "roc-egui",
          kind: "fixture-subset",
          verified: true,
          leaderboardSupport: { eligible: false, excluded: false, reason: "fixture_subset" },
        },
      },
      {
        label: "discoverApp real fixture shape (M1b) + verified",
        entry: {
          id: "custom-fixture",
          kind: "fixture",
          verified: true,
          hasReplayOverlay: true,
        },
      },
      {
        label: "discoverApp real platform shape + verified",
        entry: {
          id: "roc-world",
          kind: "platform",
          verified: true,
          leaderboardSupport: { eligible: false, excluded: false, reason: "platform" },
        },
      },
      {
        label: "id-roc-platform kind (M1c) + verified",
        entry: {
          id: "roc-host",
          kind: "id-roc-platform",
          verified: true,
          hasReplayOverlay: true,
        },
      },
      {
        label: "spoofed rally with kind: cartridge-machine",
        entry: {
          id: "rally",
          kind: "cartridge-machine",
          verified: true,
          hasReplayOverlay: true,
        },
      },
      {
        label: "spoofed rally with runtimeKind: cartridge-machine",
        entry: {
          id: "rally",
          runtimeKind: "cartridge-machine",
        },
      },
      {
        label: "spoofed rally with programKind: fixture-subset",
        entry: {
          id: "rally",
          programKind: "fixture-subset",
        },
      },
      {
        label: "explicit leaderboardSupport.excluded=true without non-app kind",
        entry: {
          id: "excluded-game",
          verified: true,
          hasReplayOverlay: true,
          leaderboardSupport: { eligible: false, excluded: true },
        },
      },
      // R2-2 normalized variants & hostile non-string IDs:
      {
        label: "R2-2 UPPER kind CARTRIDGE-MACHINE + verified",
        entry: { id: "chip-8", kind: "CARTRIDGE-MACHINE", verified: true, hasReplayOverlay: true },
      },
      {
        label: "R2-2 WS kind ' cartridge-machine ' + verified",
        entry: { id: "chip-8", kind: " cartridge-machine ", verified: true },
      },
      {
        label: "R2-2 UPPER runtimeKind FIXTURE-SUBSET + rally",
        entry: { id: "rally", runtimeKind: "FIXTURE-SUBSET", verified: true },
      },
      {
        label: "R2-2 WS programKind ' platform ' + rally",
        entry: { id: "rally", programKind: " platform ", verified: true },
      },
      {
        label: "R2-2 TOML kind roc-app-platform + verified",
        entry: { id: "roc-web", kind: "roc-app-platform", verified: true },
      },
      {
        label: "R2-2 UPPER reason CARTRIDGE_MACHINE + verified",
        entry: { id: "chip-8", verified: true, leaderboardSupport: { reason: "CARTRIDGE_MACHINE" } },
      },
      {
        label: "R2-2 WS reason ' cartridge_machine ' + verified",
        entry: { id: "chip-8", verified: true, leaderboardSupport: { reason: " cartridge_machine " } },
      },
      {
        label: "R2-2 HYPHEN reason cartridge-machine + verified",
        entry: { id: "chip-8", verified: true, leaderboardSupport: { reason: "cartridge-machine" } },
      },
      {
        label: "R2-2 hostile non-string id {toString:null,valueOf:null} + verified",
        entry: { id: JSON.parse('{"toString":null,"valueOf":null}'), verified: true },
      },
      {
        label: "R2-2 hostile Symbol id + verified",
        entry: { id: Symbol("x"), verified: true },
      },
    ];
    for (const tc of nonReplayCases) {
      assert.equal(isReplayCapable(tc.entry), false, `super/cabinet isReplayCapable leaked for '${tc.label}'`);
      assert.equal(
        storeDiscovery.isReplayCapable(tc.entry),
        false,
        `store/store isReplayCapable leaked for '${tc.label}'`,
      );
      assert.equal(
        storeDiscovery.isReplayCapable(tc.entry, true),
        false,
        `store/store isReplayCapable(extraReplay=true) leaked for '${tc.label}'`,
      );
    }
    assert.equal(isReplayCapable({ id: "rally" }), true, "legitimate rally game remains replay-capable");
    assert.equal(storeDiscovery.isReplayCapable({ id: "rally" }), true, "store rally remains replay-capable");
    assert.equal(isReplayCapable(null), false);
    assert.equal(isReplayCapable({ id: "" }), false);

    // R2-2 + R5: store/store.mjs isSuperHosted, dailyFeaturedChallenge, recommendable, becauseYouPlayed,
    // recommendations, AND Launchpad M1 CATEGORY_TREE / isRawGameListing / isNonAppListing enforce full parity
    // across all normalized non-app variants and hostile non-string/whitespace IDs without throwing.
    const sharedGameAttrs = {
      namespace: "id",
      category: "game",
      primaryGenre: "arcade",
      genres: ["arcade"],
      mechanics: ["steering"],
      tags: ["river"],
      playStyle: "real-time",
      featured: true,
    };
    const hostileStoreEntries = [
      { ...sharedGameAttrs, id: "c1", kind: "CARTRIDGE-MACHINE", launch: "/try/player/?app=c1", expectedGroup: "Cartridge machines" },
      { ...sharedGameAttrs, id: "c2", runtimeKind: " fixture_subset ", launch: "/try/player/?app=c2", expectedGroup: "Examples & Fixtures" },
      { ...sharedGameAttrs, id: "c3", programKind: "ROC-APP-PLATFORM", launch: "/try/player/?app=c3", expectedGroup: "Platforms" },
      { ...sharedGameAttrs, id: "c4", leaderboardSupport: { reason: "CARTRIDGE_MACHINE" }, launch: "/try/player/?app=c4", expectedGroup: "Cartridge machines" },
      { ...sharedGameAttrs, id: "c5", kind: "fixture", launch: "/try/player/?app=c5", expectedGroup: "Examples & Fixtures" },
      { ...sharedGameAttrs, id: "c6", kind: "id-roc-platform", launch: "/try/player/?app=c6", expectedGroup: "Platforms" },
      { ...sharedGameAttrs, id: "c7", runtimeKind: "CARTRIDGE_MACHINE", launch: "/try/player/?app=c7", expectedGroup: "Cartridge machines" },
      { ...sharedGameAttrs, id: "c8", programKind: " id_roc_platform ", launch: "/try/player/?app=c8", expectedGroup: "Platforms" },
      { ...sharedGameAttrs, id: "c9", leaderboardSupport: { reason: " fixture_subset " }, launch: "/try/player/?app=c9", expectedGroup: "Examples & Fixtures" },
      { ...sharedGameAttrs, id: "c10", kind: " PLATFORM ", launch: "/try/player/?app=c10", expectedGroup: "Platforms" },
    ];
    for (const entry of hostileStoreEntries) {
      assert.equal(storeDiscovery.isSuperHosted(entry), false, `store isSuperHosted leaked '${entry.id}'`);
      assert.equal(storeDiscovery.recommendable(entry), false, `store recommendable leaked '${entry.id}'`);
      assert.equal(storeCategories.isRawGameListing(entry, false), false, `store isRawGameListing(false) leaked '${entry.id}'`);
      assert.equal(storeCategories.isRawGameListing(entry, true), false, `store isRawGameListing(true) leaked '${entry.id}'`);
      assert.equal(storeCategories.isNonAppListing(entry), true, `store isNonAppListing failed to flag '${entry.id}'`);
      const node = storeCategories.categoryNode(entry, false);
      assert.equal(node.isGameGroup, false, `store CATEGORY_TREE classified '${entry.id}' into game group '${node.label}'`);
      assert.equal(node.group, entry.expectedGroup, `store CATEGORY_TREE misclassified '${entry.id}' into '${node.group}'`);
    }

    // Null/primitive safety for isNonAppListing (DEFECT-3c) + anti-vacuity on legitimate game.
    assert.equal(storeCategories.isNonAppListing(null), true, "isNonAppListing(null) must return true without throwing");
    assert.equal(storeCategories.isNonAppListing(undefined), true, "isNonAppListing(undefined) must return true without throwing");
    assert.equal(storeCategories.isNonAppListing(123), true, "isNonAppListing(123) must return true without throwing");

    const legitPlayed = {
      ...sharedGameAttrs,
      id: "driftline",
      kind: "app",
      launch: "/try/player/?app=driftline",
    };
    const legitMatch = {
      ...sharedGameAttrs,
      id: "summit-circuit",
      kind: "app",
      launch: "/try/player/?app=summit-circuit",
    };
    assert.equal(storeCategories.isNonAppListing(legitPlayed), false, "legitimate game must not be flagged as non-app");
    assert.equal(storeCategories.isRawGameListing(legitPlayed, false), true, "legitimate game must pass isRawGameListing");
    assert.equal(storeCategories.categoryNode(legitPlayed, false).group, "Games");
    assert.equal(storeDiscovery.recommendable(legitPlayed), true, "legitimate game must be recommendable");
    assert.equal(storeDiscovery.isSuperHosted(legitPlayed), true, "legitimate game must be super-hosted");

    // Hostile non-string / empty / whitespace-fixture IDs across isSuperHosted (kills M4b), recommendable, becauseYouPlayed (kills M3d), and recommendations.
    const nullProtoId = Object.assign(Object.create(null), { toString: null, valueOf: null });
    const jsonNullProtoId = JSON.parse('{"toString":null,"valueOf":null}');
    const hostileIdEntries = [
      { ...sharedGameAttrs, id: Symbol("x"), kind: "app", launch: "/try/player/?app=x" },
      { ...sharedGameAttrs, id: Symbol("y"), kind: "app", launch: "/try/player/?app=y" },
      { ...sharedGameAttrs, id: nullProtoId, kind: "app", launch: "/try/player/?app=np" },
      { ...sharedGameAttrs, id: jsonNullProtoId, kind: "app", launch: "/try/player/?app=jnp" },
      { ...sharedGameAttrs, id: 123, kind: "app", launch: "/try/player/?app=123" },
      { ...sharedGameAttrs, id: "   ", kind: "app", launch: "/try/player/?app=ws" },
      { ...sharedGameAttrs, id: undefined, kind: "app", launch: "/try/player/?app=undef" },
    ];
    for (const bad of hostileIdEntries) {
      assert.equal(storeDiscovery.isSuperHosted(bad), false, "isSuperHosted must reject hostile non-string/empty id without throwing");
      assert.equal(storeDiscovery.recommendable(bad), false, "recommendable must reject hostile non-string/empty id without throwing");
    }
    for (const fixtureId of [" orbit ", "ORBIT", " cells ", "COLONY", "BURROW"]) {
      const fixtureEntry = { ...sharedGameAttrs, id: fixtureId, kind: "app", launch: "/try/player/?app=orbit" };
      assert.equal(
        storeDiscovery.recommendable(fixtureEntry),
        false,
        `recommendable must reject normalized fixture id '${fixtureId}'`,
      );
      // Kills M5h-cat-fixture-id-norm: Launchpad category helpers must also normalize fixture IDs.
      assert.equal(
        storeCategories.isRawGameListing(fixtureEntry, false),
        false,
        `isRawGameListing must reject normalized fixture id '${fixtureId}'`,
      );
      assert.equal(
        storeCategories.categoryNode(fixtureEntry, false).group,
        "Examples & Fixtures",
        `categoryNode must route normalized fixture id '${fixtureId}' to Examples & Fixtures`,
      );
    }

    // Kills M5i-byp-nonstring-genre & M5j-byp-trimmed-played:
    const symMetaCandidate = {
      ...sharedGameAttrs,
      id: "sym-meta-cand",
      kind: "app",
      genres: [Symbol("arcade")],
      mechanics: [Symbol("m")],
      tags: [Symbol("t")],
      launch: "/try/player/?app=sym-meta-cand",
    };
    const symMetaPlayed = {
      ...sharedGameAttrs,
      id: "sym-meta-played",
      kind: "app",
      genres: [Symbol("arcade"), "arcade"],
      mechanics: [Symbol("m")],
      tags: [Symbol("t")],
      launch: "/try/player/?app=sym-meta-played",
    };
    const bypResults = storeDiscovery.becauseYouPlayed(
      [...hostileStoreEntries, ...hostileIdEntries, legitPlayed, legitMatch, symMetaCandidate],
      [legitPlayed.id],
      10,
    );
    assert.deepEqual(
      bypResults.map((x) => x.id),
      [legitMatch.id, symMetaCandidate.id],
      "becauseYouPlayed must exclude non-app/malformed-id entries and survive Symbol metadata without throwing",
    );
    assert.deepEqual(
      storeDiscovery.becauseYouPlayed([symMetaPlayed, legitMatch], [symMetaPlayed.id], 6).map((x) => x.id),
      [legitMatch.id],
      "becauseYouPlayed must survive Symbol metadata on played items without throwing",
    );
    assert.deepEqual(
      storeDiscovery.becauseYouPlayed([{ ...legitPlayed, id: " driftline " }], ["driftline"], 6),
      [],
      "becauseYouPlayed must not self-recommend whitespace-padded played IDs (kills M5j)",
    );

    // DEFECT-3R5-1: Pure-JSON non-array genres/mechanics/tags (and string tags) never throw TypeError or iterate characters.
    const badMetaPayloads = [
      JSON.parse('{"id":"bad-tags-num","namespace":"id","kind":"app","category":"game","launch":"/try/player/?app=bad-tags-num","tags":123}'),
      JSON.parse('{"id":"bad-genres-obj","namespace":"id","kind":"app","category":"game","launch":"/try/player/?app=bad-genres-obj","genres":{}}'),
      JSON.parse('{"id":"bad-mech-num","namespace":"id","kind":"app","category":"game","launch":"/try/player/?app=bad-mech-num","mechanics":123}'),
      JSON.parse('{"id":"bad-tags-bool","namespace":"id","kind":"app","category":"game","launch":"/try/player/?app=bad-tags-bool","tags":true,"genres":123}'),
    ];
    assert.doesNotThrow(() => {
      const fromGoodPlayed = storeDiscovery.becauseYouPlayed([legitPlayed, ...badMetaPayloads], [legitPlayed.id], 10);
      assert.ok(Array.isArray(fromGoodPlayed));
      for (const badPlayed of badMetaPayloads) {
        assert.ok(Array.isArray(storeDiscovery.becauseYouPlayed([badPlayed, legitMatch], [badPlayed.id], 6)));
        assert.ok(Array.isArray(storeDiscovery.recommendations([badPlayed, legitMatch], [badPlayed.id], 6).items));
      }
      assert.ok(Array.isArray(storeDiscovery.recommendations([legitPlayed, ...badMetaPayloads], [legitPlayed.id], 6).items));
    }, "becauseYouPlayed and recommendations must not throw on pure-JSON non-array tags/genres/mechanics");

    // String tags must NOT iterate character-by-character in becauseYouPlayed (pure-JSON repro).
    const strTagsA = JSON.parse('{"id":"str-a","namespace":"id","kind":"app","tags":"xyz"}');
    const strTagsB = JSON.parse('{"id":"str-b","namespace":"id","kind":"app","tags":["x"]}');
    assert.deepEqual(
      storeDiscovery.becauseYouPlayed([strTagsA, strTagsB], ["str-a"], 6),
      [],
      "string tags on played item must not spuriously match single-char array tag",
    );
    assert.deepEqual(
      storeDiscovery.becauseYouPlayed([strTagsB, strTagsA], ["str-b"], 6),
      [],
      "string tags on candidate item must not spuriously match single-char played tag",
    );

    // DEFECT-3R5-2: Pure-JSON non-primitive & Symbol qualityScore never throws; finite/string qualityScore tie-breaks cleanly.
    const badQualityJson = JSON.parse(
      '{"id":"bad-q-json","namespace":"id","kind":"app","category":"game","launch":"/try/player/?app=bad-q-json","tags":["river"],"qualityScore":{"toString":null,"valueOf":null}}',
    );
    const badQualitySym = { ...legitMatch, id: "bad-q-sym", qualityScore: Symbol("q") };
    assert.doesNotThrow(() => {
      const qRes = storeDiscovery.becauseYouPlayed([legitPlayed, badQualityJson, badQualitySym], [legitPlayed.id], 6);
      assert.ok(qRes.some((x) => x.id === "bad-q-json"));
      assert.ok(qRes.some((x) => x.id === "bad-q-sym"));
      const qRec = storeDiscovery.recommendations([legitPlayed, badQualityJson, badQualitySym], [legitPlayed.id], 6);
      assert.ok(Array.isArray(qRec.items));
    }, "becauseYouPlayed and recommendations must not throw on non-primitive/Symbol qualityScore");

    // Anti-vacuity tie-break checks for safeNum (kills mutating safeNum to 0, dropping numeric strings, or dropping isFinite).
    const qBase = { namespace: "id", kind: "app", tags: ["tiebreak-only"], launch: "/try/player/?app=tie" };
    const qPlayed = { ...qBase, id: "tie-played" };
    assert.deepEqual(
      storeDiscovery.becauseYouPlayed(
        [qPlayed, { ...qBase, id: "a-low-num", qualityScore: 10 }, { ...qBase, id: "z-high-num", qualityScore: 95 }],
        ["tie-played"],
        6,
      ).map((x) => x.id),
      ["z-high-num", "a-low-num"],
      "finite numeric qualityScore must rank ahead of lower score on tie-break",
    );
    assert.deepEqual(
      storeDiscovery.becauseYouPlayed(
        [qPlayed, { ...qBase, id: "a-low-str", qualityScore: 10 }, { ...qBase, id: "z-high-str", qualityScore: "95" }],
        ["tie-played"],
        6,
      ).map((x) => x.id),
      ["z-high-str", "a-low-str"],
      "finite numeric-string qualityScore must rank ahead of lower score on tie-break",
    );
    assert.deepEqual(
      storeDiscovery.becauseYouPlayed(
        [qPlayed, { ...qBase, id: "a-inf", qualityScore: Infinity }, { ...qBase, id: "z-finite", qualityScore: 50 }],
        ["tie-played"],
        6,
      ).map((x) => x.id),
      ["z-finite", "a-inf"],
      "non-finite Infinity qualityScore must coerce to 0 and lose to finite 50",
    );

    // DEFECT-3R5-1/2 in matchesMood: non-object, non-string moodId, non-array lists, Symbol, and null-proto JSON never throw + anti-vacuity.
    assert.equal(storeDiscovery.matchesMood(null, "arcade"), false);
    assert.equal(storeDiscovery.matchesMood(123, "arcade"), false);
    assert.equal(storeDiscovery.matchesMood(legitPlayed, jsonNullProtoId), true);
    assert.equal(storeDiscovery.matchesMood(JSON.parse('{"id":"m-bad1","genres":123}'), "arcade"), false);
    assert.equal(storeDiscovery.matchesMood(JSON.parse('{"id":"m-bad2","tags":123}'), "arcade"), false);
    assert.equal(storeDiscovery.matchesMood(JSON.parse('{"id":"m-bad3","mechanics":123}'), "arcade"), false);
    assert.equal(storeDiscovery.matchesMood(JSON.parse('{"id":"m-bad4","title":{"toString":null,"valueOf":null}}'), "arcade"), false);
    assert.equal(storeDiscovery.matchesMood({ id: "m-bad5", tags: [123, jsonNullProtoId, Symbol("t")] }, "arcade"), false);
    assert.equal(storeDiscovery.matchesMood(legitPlayed, "arcade"), true);
    assert.equal(storeDiscovery.matchesMood({ id: "m-g", genres: ["arcade"] }, "arcade"), true);
    assert.equal(storeDiscovery.matchesMood({ id: "m-t", tags: ["arcade"] }, "arcade"), true);
    assert.equal(storeDiscovery.matchesMood({ id: "m-m", mechanics: ["arcade"] }, "arcade"), true);

    // DEFECT-3R5-1 in racing(): null/non-app/non-array safety + normalized RACE_TITLES & genre/tag anti-vacuity.
    const nonRaceGame = { namespace: "id", id: "plain-game", kind: "app", category: "game", primaryGenre: "puzzle", launch: "/try/player/?app=plain-game" };
    assert.equal(storeDiscovery.racing(null), false);
    assert.equal(storeDiscovery.racing({ ...nonRaceGame, id: "driftline", kind: "cartridge-machine" }), false);
    assert.equal(storeDiscovery.racing({ ...nonRaceGame, genres: 123, tags: [] }), false);
    assert.equal(storeDiscovery.racing({ ...nonRaceGame, genres: [], tags: 123 }), false);
    assert.equal(storeDiscovery.racing({ ...nonRaceGame, genres: {}, tags: true }), false);
    assert.equal(storeDiscovery.racing({ ...nonRaceGame, id: " DRIFTLINE " }), true);
    assert.equal(storeDiscovery.racing({ ...nonRaceGame, genres: ["racing"] }), true);
    assert.equal(storeDiscovery.racing({ ...nonRaceGame, tags: ["sailing"] }), true);

    // featuredListing & listingOrder hardening + anti-vacuity.
    assert.equal(storeDiscovery.featuredListing(null), false);
    assert.equal(storeDiscovery.featuredListing(123), false);
    assert.equal(storeDiscovery.featuredListing({ ...sharedGameAttrs, id: "c1", kind: "CARTRIDGE-MACHINE", featured: true }), false);
    assert.equal(storeDiscovery.featuredListing({ ...nonRaceGame, id: Symbol("s") }), false);
    assert.equal(storeDiscovery.featuredListing({ ...nonRaceGame, id: " CHESS " }), true);
    assert.equal(storeDiscovery.featuredListing(legitPlayed), true);
    assert.equal(storeDiscovery.featuredListing(nonRaceGame), false);

    assert.deepEqual(
      [
        { id: "a", title: "A", active: jsonNullProtoId },
        { id: "b", title: "B", active: 5 },
      ].sort(storeDiscovery.listingOrder("active")).map((x) => x.id),
      ["b", "a"],
      "listingOrder(metric) must handle non-primitive metric via safeNum without throwing",
    );
    assert.deepEqual(
      [
        { id: "a", title: "A", qualityScore: jsonNullProtoId, users: 0 },
        { id: "b", title: "B", qualityScore: 50, users: 0 },
      ].sort(storeDiscovery.listingOrder("recommended")).map((x) => x.id),
      ["b", "a"],
      "listingOrder(recommended) must handle non-primitive qualityScore via safeNum without throwing",
    );
    assert.deepEqual(
      [
        { id: "a", title: "A", qualityScore: 10, users: jsonNullProtoId },
        { id: "b", title: "B", qualityScore: 10, users: 50 },
      ].sort(storeDiscovery.listingOrder("recommended")).map((x) => x.id),
      ["b", "a"],
      "listingOrder(recommended) must handle non-primitive users via safeNum without throwing",
    );

    const recResults = storeDiscovery.recommendations(
      [...hostileStoreEntries, ...hostileIdEntries, legitPlayed, legitMatch],
      [legitPlayed.id],
      6,
    );
    assert.deepEqual(
      recResults.items.map((x) => x.id),
      [legitMatch.id],
      "recommendations must exclude all non-app and malformed-id entries without throwing",
    );

    assert.equal(
      storeDiscovery.dailyFeaturedChallenge(hostileStoreEntries, "2026-12-26"),
      null,
      "store dailyFeaturedChallenge must return null when only non-app items exist",
    );
    const superVariants = [
      { ...sharedGameAttrs, id: " super ", kind: "app", launch: "/try/player/?app=super" },
      { ...sharedGameAttrs, id: "SUPER", kind: "app", launch: "/try/player/?app=super" },
    ];
    for (const sv of superVariants) {
      assert.equal(storeDiscovery.isSuperHosted(sv), false, `isSuperHosted must reject '${sv.id}'`);
    }
    assert.equal(
      storeDiscovery.dailyFeaturedChallenge(superVariants, "2026-12-26"),
      null,
      "dailyFeaturedChallenge must reject whitespace/uppercase 'super' variants",
    );
    assert.equal(
      storeDiscovery.dailyFeaturedChallenge([...superVariants, legitPlayed], "2026-12-26")?.id,
      legitPlayed.id,
      "dailyFeaturedChallenge must select legitimate app instead of ' super '/'SUPER'",
    );

    // 4. cabinetURL enforces same-origin /try/ containment while framing valid /try/system/<id>/ launches.
    const origin = "https://launchpad.example";
    const okUrl = cabinetURL({ id: "chip8", launch: "/try/system/chip8/" }, origin);
    assert.ok(okUrl);
    assert.equal(okUrl.pathname, "/try/system/chip8/");
    assert.equal(okUrl.searchParams.get("return"), "super");
    assert.equal(okUrl.searchParams.get("cabinet"), "1");

    for (const badLaunch of [
      "https://evil.example/try/system/chip8/",
      "javascript:alert(1)",
      "https://user:pass@launchpad.example/try/system/chip8/",
      "/try/system/../../etc/passwd",
      "/admin/panel",
    ]) {
      assert.equal(cabinetURL({ id: "chip8", launch: badLaunch }, origin), null, `must reject launch '${badLaunch}'`);
    }

    // 5. discoverCatalog has zero ID overlap across platform / cartridge-machine / fixture-subset buckets.
    const catalog = discoverCatalog({ includeFixtures: false });
    const platIds = new Set(catalog.apps.filter((a) => a.kind === "platform").map((a) => a.id));
    const cartIds = new Set(catalog.apps.filter((a) => a.kind === "cartridge-machine").map((a) => a.id));
    const fixIds = new Set(catalog.apps.filter((a) => a.kind === "fixture-subset").map((a) => a.id));

    assert.ok(platIds.size >= 8, `expected >= 8 platform entries, got ${platIds.size}`);
    assert.equal(cartIds.size, 2, "expected exact 2 cartridge-machine preview entries (chip-8, wasm-4)");
    assert.equal(fixIds.size, 5, "expected exact 5 fixture-subset entries");

    for (const id of cartIds) {
      assert.equal(platIds.has(id), false, `ID '${id}' overlapped platform and cartridge-machine`);
      assert.equal(fixIds.has(id), false, `ID '${id}' overlapped fixture-subset and cartridge-machine`);
    }
    for (const id of fixIds) {
      assert.equal(platIds.has(id), false, `ID '${id}' overlapped platform and fixture-subset`);
    }

    for (const entry of catalog.apps.filter((a) => a.kind === "cartridge-machine" || a.kind === "fixture-subset")) {
      assert.notEqual(entry.rocAppPlatform, true, `${entry.id} must not claim rocAppPlatform=true`);
      assert.notEqual(entry.leaderboardSupport?.eligible, true, `${entry.id} must not be leaderboard-eligible`);
      assert.notEqual(entry.hosts?.world?.status, "supported", `${entry.id} must not claim world host support`);
      assert.equal(isReplayCapable(entry), false, `${entry.id} must not be replay-capable`);
    }
  },
);

// ============================================================================
// Test 8: Cross-Surface Negative Classification Audit
// (profiles.mjs <-> listings.mjs <-> defaultRegistry <-> fantasy-console/*.toml)
// ============================================================================
test(
  oracleName(
    "ORA-TAX-32083",
    "cross-surface audit verifies zero non-platform entry claims platform badges/genres/id-roc-catalog and all cartridge machines align across profiles, listings, registry, and TOMLs",
  ),
  async () => {
    const { profiles } = await importRepoModule("pkgs/id-explorer/platforms/profiles.mjs");
    const { platforms: listings } = await importRepoModule("pkgs/id-explorer/platforms/listings.mjs");
    const { defaultRegistry } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");

    assert.equal(profiles.length, listings.length);
    const forbiddenCopyRe = /\b(?:browser platform|platform previews?)\b/i;

    for (const entry of [...profiles, ...listings]) {
      const isPlatform = entry.kind === "platform";
      if (!isPlatform) {
        assert.equal(entry.rocAppPlatform, false, `${entry.id}: non-platform must have rocAppPlatform=false`);
        assert.notEqual(entry.compatibilityTier, "id-roc-catalog", `${entry.id}: non-platform must not use id-roc-catalog`);
        assert.notEqual(entry.primaryGenre, "platform", `${entry.id}: non-platform must not have primaryGenre='platform'`);
        if (Array.isArray(entry.genres)) {
          assert.equal(entry.genres.includes("platform"), false, `${entry.id}: non-platform genres must not include 'platform'`);
        }
        const combinedText = [
          entry.title,
          entry.description,
          entry.instructions,
          entry.compatibilityScope,
        ]
          .filter((s) => typeof s === "string")
          .join(" ");
        assert.doesNotMatch(
          combinedText,
          forbiddenCopyRe,
          `${entry.id}: non-platform copy must not use legacy 'Browser platform' or 'Platform preview' wording`,
        );
      }

      if (entry.kind === "cartridge-machine") {
        assert.equal(typeof entry.consoleRoute, "string", `${entry.id}: cartridge-machine must expose consoleRoute`);
        const matched = defaultRegistry.list().find((sys) => sys.cabinetRoute === entry.consoleRoute);
        assert.ok(matched, `${entry.id}: consoleRoute '${entry.consoleRoute}' must match a defaultRegistry cabinetRoute`);
        assert.equal(matched.rocAppPlatform, false, `${entry.id}: matched registry entry must have rocAppPlatform=false`);
        assert.equal(matched.runtimeKind, "cartridge-machine");
      }
    }

    // Parse all 23 fantasy-console/*.toml declarations via isolated python3 -I -B and verify cross-surface parity.
    const tomlAuditScript = `
import json, sys, tomllib
from pathlib import Path

sys.dont_write_bytecode = True
fc_dir = Path(sys.argv[1])
decls = {}
for p in sorted(fc_dir.glob("*.toml")):
    if p.name == "minimal-profile.toml":
        continue
    with open(p, "rb") as fh:
        decls[p.stem] = tomllib.load(fh)
print(json.dumps(decls))
`;
    const pyRes = runPythonIsolated([
      "-c",
      tomlAuditScript,
      repoPath("pkgs/id/platforms/fantasy-console"),
    ]);
    assert.equal(pyRes.status, 0, `TOML audit failed: ${pyRes.stderr}`);
    const decls = JSON.parse(pyRes.stdout);
    assert.equal(Object.keys(decls).length, 23, "expected exact 23 cartridge-machine TOML declarations");

    for (const [stem, decl] of Object.entries(decls)) {
      assert.equal(decl.kind, "cartridge-machine", `${stem}.toml must declare kind='cartridge-machine'`);
      assert.equal(decl.roc_app_platform, false, `${stem}.toml must declare roc_app_platform=false`);
      assert.equal(Object.hasOwn(decl, "conformance"), false, `${stem}.toml must not carry [conformance]`);
      assert.ok(decl.compatibility && typeof decl.compatibility === "object", `${stem}.toml missing [compatibility]`);
      assert.notEqual(
        decl.compatibility.tier,
        "id-roc-catalog",
        `${stem}.toml must not claim compatibility.tier='id-roc-catalog'`,
      );

      const mappedSystems = stem === "chip8" ? ["chip8", "superchip", "xochip"] : [stem];
      for (const sysId of mappedSystems) {
        const regSys = defaultRegistry.get(sysId);
        assert.ok(regSys, `defaultRegistry missing '${sysId}' for ${stem}.toml`);
        assert.equal(regSys.rocAppPlatform, false);
        assert.equal(regSys.runtimeKind, "cartridge-machine");
        assert.equal(
          regSys.compatibility.tier,
          decl.compatibility.tier,
          `tier mismatch between ${stem}.toml and defaultRegistry.${sysId}`,
        );
        if (stem !== "chip8" || sysId === "chip8") {
          assert.equal(
            regSys.compatibility.upstreamName,
            decl.compatibility.upstream_name,
            `upstreamName mismatch between ${stem}.toml and defaultRegistry.${sysId}`,
          );
        }
      }
    }
  },
);
