// Tier 3 — Cross-Feature Pairwise Interactions: Registry, Declarations, Notices & Cabinets.
// Verifies system-registry <-> TOMLs, TOMLs <-> id-caps catalog.rs, notices <-> ALL_SYSTEM_IDS
// <-> check_licenses.py, fixtures/*/manifest.json <-> on-disk files, packaged/cabinet/metadata
// 3-way parity, chip8 4-way consistency, #21467 platform_conformance_shortfall.py, and
// console-switcher <-> cabinetURL.

import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import {
  getRepoRoot,
  importRepoModule,
  oracleName,
  repoPath,
  runPythonIsolated,
  sha256HexBytes,
} from "../helpers/env.mjs";
import {
  ALL_SYSTEM_IDS,
  SYSTEM_SPECS,
  loadAndCheckSystemNotice,
  loadSystemAdapter,
  loadSystemFixtures,
} from "../helpers/systems.mjs";

test(
  oracleName(
    "ORA-REG-CONTRACT1",
    "defaultRegistry registers all 25 systems and every declarationPath resolves to an existing cartridge-machine TOML on disk",
  ),
  async () => {
    const { defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );

    const ids = [...ALL_SYSTEM_IDS].sort();
    assert.equal(ids.length, 25);
    assert.deepEqual(Object.keys(SYSTEM_SPECS).sort(), ids);
    assert.deepEqual(defaultRegistry.list().map((d) => d.systemId).sort(), ids);
    const missingInRegistry = [];
    const missingToml = [];
    for (const systemId of ALL_SYSTEM_IDS) {
      const desc = defaultRegistry.get(systemId);
      if (!desc) {
        missingInRegistry.push(systemId);
        continue;
      }
      if (!existsSync(repoPath(desc.declarationPath))) {
        missingToml.push(`${systemId} -> ${desc.declarationPath}`);
      }
    }

    assert.deepEqual(
      missingInRegistry,
      [],
      `defaultRegistry missing ${missingInRegistry.length}/25 systems: ${missingInRegistry.join(", ")}`,
    );
    assert.deepEqual(
      missingToml,
      [],
      `defaultRegistry entries pointing to missing TOMLs: ${missingToml.join(", ")}`,
    );
  },
);

test("homebrew fixtures and their public adapter factories resolve actual cores", async () => {
  for (const id of ["dos", "snes", "genesis", "psx", "n64"]) {
    const { positive, negative } = loadSystemFixtures(getRepoRoot(), id);
    assert.ok(positive.length > 0, id);
    assert.ok(positive.every((cart) => cart.entry.systemId === id), id);
    assert.ok(!negative.some((cart) => [".gitattributes", "README.md"].includes(cart.file)), id);
    if (id === "genesis") {
      assert.ok(positive.some((cart) => cart.file === "homebrew.md"));
      assert.ok(negative.some((cart) => cart.file === "bad-vector.md"));
    }
    const { adapter } = await loadSystemAdapter(getRepoRoot(), id);
    const cart = positive[0];
    const result = adapter.load(cart.bytes, { cartId: cart.entry.cartridgeId });
    assert.equal(result.ok, true, id + ": " + result.code);
    if (adapter.getDiagnostics().paused) assert.equal(adapter.resume().ok, true, id);
    assert.equal(adapter.runFrame().ok, true, id);
  }
});

test(
  oracleName(
    "ORA-REG-CAPS",
    "every capability in capabilities.required and capabilities.optional across all fantasy-console/*.toml exists in id-caps catalog.rs and honors #32083 cartridge-machine classification",
  ),
  () => {
    const script = [
      "import json, pathlib, re, sys, tomllib",
      "root = pathlib.Path(sys.argv[1])",
      "cat_text = (root / 'pkgs/id/crates/id-caps/src/world_caps/catalog.rs').read_text('utf-8')",
      "registered = set(re.findall(r'\"([^\"]+)\"\\s*=>\\s*\\{', cat_text))",
      "toml_dir = root / 'pkgs/id/platforms/fantasy-console'",
      "missing = {}",
      "classification_violations = {}",
      "total_tomls = 0",
      "for p in sorted(toml_dir.glob('*.toml')):",
      "    if p.name == 'minimal-profile.toml': continue",
      "    total_tomls += 1",
      "    data = tomllib.loads(p.read_text('utf-8'))",
      "    caps = data.get('capabilities', {})",
      "    declared = list(caps.get('required', [])) + list(caps.get('optional', []))",
      "    unreg = sorted(set(c for c in declared if c not in registered))",
      "    if unreg: missing[p.name] = unreg",
      "    violations = []",
      "    if data.get('kind') != 'cartridge-machine':",
      "        violations.append(f'kind={data.get(\"kind\")!r}')",
      "    if data.get('roc_app_platform') is not False:",
      "        violations.append(f'roc_app_platform={data.get(\"roc_app_platform\")!r}')",
      "    if 'conformance' in data:",
      "        violations.append('unexpected [conformance] table')",
      "    compat = data.get('compatibility')",
      "    tier = compat.get('tier') if isinstance(compat, dict) else None",
      "    if not isinstance(tier, str) or not tier.strip() or tier == 'id-roc-catalog':",
      "        violations.append(f'invalid compatibility.tier={tier!r}')",
      "    if violations: classification_violations[p.name] = violations",
      "print(json.dumps({'total_tomls': total_tomls, 'missing': missing, 'classification_violations': classification_violations}, sort_keys=True))",
    ].join("\n");

    const res = runPythonIsolated(["-c", script, getRepoRoot()]);
    assert.equal(res.status, 0, `TOML <-> catalog.rs check errored: ${res.stderr}`);
    const parsed = JSON.parse(res.stdout);
    assert.equal(
      parsed.total_tomls,
      23,
      `expected exactly 23 cartridge-machine declaration TOMLs, found ${parsed.total_tomls}`,
    );
    assert.deepEqual(
      parsed.missing,
      {},
      `Capability drift detected between fantasy-console/*.toml and id-caps catalog.rs: ${JSON.stringify(parsed.missing)}`,
    );
    assert.deepEqual(
      parsed.classification_violations,
      {},
      `#32083 classification violations in fantasy-console/*.toml: ${JSON.stringify(parsed.classification_violations)}`,
    );
  },
);

test(
  oracleName(
    "ORA-LIC-POLICY",
    "all 25 systems have valid commercial-safe notices passing check_licenses.py and unified THIRD_PARTY_NOTICES.md",
  ),
  () => {
    const root = getRepoRoot();
    const missingNotices = [];
    const components = [];

    for (const systemId of ALL_SYSTEM_IDS) {
      try {
        const { notice } = loadAndCheckSystemNotice(root, systemId);
        components.push(notice.component);
      } catch (err) {
        missingNotices.push(`${systemId}: ${err instanceof Error ? err.message : String(err)}`);
      }
    }

    const cliCheck = runPythonIsolated([
      repoPath("pkgs/id/scripts/check_licenses.py"),
      "--check",
      "--notices-dir",
      repoPath("pkgs/id-explorer/platforms/notices"),
    ]);
    assert.equal(cliCheck.status, 0, `check_licenses.py --check failed: ${cliCheck.stderr}`);

    assert.deepEqual(
      missingNotices,
      [],
      `Missing or invalid license notices across ALL_SYSTEM_IDS (${missingNotices.length} gaps):\n${missingNotices.join("\n")}`,
    );

    const unifiedPath = repoPath("pkgs/id-explorer/platforms/notices/THIRD_PARTY_NOTICES.md");
    assert.equal(
      existsSync(unifiedPath),
      true,
      `Canonical unified THIRD_PARTY_NOTICES.md missing at ${unifiedPath}`,
    );

    const freshness = runPythonIsolated([
      repoPath("pkgs/id/scripts/check_licenses.py"),
      "--check",
      "--notices-dir",
      repoPath("pkgs/id-explorer/platforms/notices"),
      "--output",
      unifiedPath,
    ]);
    assert.equal(freshness.status, 0, `Unified THIRD_PARTY_NOTICES.md stale: ${freshness.stderr}`);

    const text = readFileSync(unifiedPath, "utf8");
    assert.match(text, /Integrity SHA-256: `[0-9a-f]{64}`/);
    for (const comp of new Set(components)) {
      assert.ok(text.includes(comp), `Unified THIRD_PARTY_NOTICES.md missing component '${comp}'`);
    }
  },
);

test(
  oracleName(
    "ORA-MAN-CONTRACT2",
    "every existing platforms/fixtures/*/manifest.json matches real on-disk bytes, SHA-256, deepLink parsing, and commercial SPDX policy",
  ),
  async () => {
    const { validateCartridgeManifest } = await importRepoModule(
      "pkgs/id-explorer/platforms/cartridge-manifest.mjs",
    );
    const { checkSpdxPolicy, defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const { parseConsoleRoute } = await importRepoModule(
      "pkgs/id-explorer/platforms/console-switcher.mjs",
    );

    const fixturesRoot = repoPath("pkgs/id-explorer/platforms/fixtures");
    const dirs = readdirSync(fixturesRoot)
      .sort()
      .filter((name) => statSync(path.join(fixturesRoot, name)).isDirectory());
    // GBC shares GB's directory, all CHIP-8 profiles use chip8, and
    // _shared contains source code rather than runnable cartridges.
    const fixtureIds = ALL_SYSTEM_IDS.filter((id) => !["superchip", "xochip", "gbc"].includes(id));
    assert.deepEqual(dirs, [...fixtureIds, "_shared"].sort());
    const shared = readdirSync(path.join(fixturesRoot, "_shared"));
    assert.ok(shared.includes("lua_subset.zig"));
    assert.ok(shared.every((name) => name.endsWith(".zig")), "non-source file under _shared");

    let checkedEntries = 0;
    for (const dirName of fixtureIds) {
      const dirAbs = path.join(fixturesRoot, dirName);
      const manifestPath = path.join(dirAbs, "manifest.json");
      assert.equal(existsSync(manifestPath), true, `fixtures/${dirName} missing manifest.json`);

      const raw = JSON.parse(readFileSync(manifestPath, "utf8"));
      const entries = Array.isArray(raw) ? raw : Array.isArray(raw?.cartridges) ? raw.cartridges : [];
      assert.ok(entries.length > 0, `fixtures/${dirName}/manifest.json must contain >=1 entry`);

      const filesBySha = new Map();
      for (const fileName of readdirSync(dirAbs)) {
        const abs = path.join(dirAbs, fileName);
        if (!statSync(abs).isFile() || fileName === "manifest.json") continue;
        const buf = readFileSync(abs);
        filesBySha.set(sha256HexBytes(buf), { fileName, size: buf.byteLength });
      }

      for (const entry of entries) {
        checkedEntries += 1;
        const systemDesc = defaultRegistry.get(entry?.systemId);
        assert.ok(
          systemDesc,
          `fixtures/${dirName}/manifest.json entry '${entry?.cartridgeId}' targets unregistered systemId '${entry?.systemId}'`,
        );
        const val = validateCartridgeManifest(entry, systemDesc);
        assert.equal(
          val.ok,
          true,
          `fixtures/${dirName}/manifest.json entry '${entry?.cartridgeId}' invalid: ${val.errors?.join("; ")}`,
        );

        const spdx = checkSpdxPolicy(entry.spdx);
        assert.equal(spdx.ok, true, `${entry.cartridgeId}: disallowed SPDX '${entry.spdx}'`);

        const onDisk = filesBySha.get(entry.sha256);
        assert.ok(
          onDisk,
          `fixtures/${dirName}: manifest entry '${entry.cartridgeId}' sha256 ${entry.sha256} matches no file on disk`,
        );
        assert.equal(
          onDisk.size,
          entry.sizeBytes,
          `fixtures/${dirName}/${onDisk.fileName}: sizeBytes mismatch (${onDisk.size} != ${entry.sizeBytes})`,
        );

        const linkUrl = new URL(entry.deepLink, "https://developing.today");
        const parsed = parseConsoleRoute(linkUrl.pathname, linkUrl.search);
        assert.equal(
          parsed.ok,
          true,
          `${entry.cartridgeId}: deepLink '${entry.deepLink}' failed parseConsoleRoute: ${parsed.reason}`,
        );
        assert.equal(parsed.value.kind, "cart");
        assert.equal(parsed.value.systemId, entry.systemId);
        assert.equal(entry.sha256.startsWith(parsed.value.sha256Prefix), true);
      }
    }
    assert.ok(checkedEntries >= 42, `expected >=42 verified manifest entries across fixtures/, checked ${checkedEntries}`);
  },
);

test(
  oracleName(
    "ORA-CAB-SHELL",
    "3-way parity across src/packaged.json, super/cabinet-registry.mjs, and src/app-metadata.json",
  ),
  async () => {
    const { CABINET_REGISTRY, CABINET_INDEX } = await importRepoModule(
      "pkgs/id-explorer/super/cabinet-registry.mjs",
    );
    const packaged = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/src/packaged.json"), "utf8"),
    );
    const metadata = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/src/app-metadata.json"), "utf8"),
    );

    assert.equal(Object.isFrozen(CABINET_REGISTRY), true);
    assert.equal(Object.isFrozen(CABINET_INDEX), true);
    assert.equal(CABINET_REGISTRY[51], "chip8");
    assert.equal(CABINET_INDEX.chip8, 51);
    assert.equal(
      new Set(CABINET_REGISTRY).size,
      CABINET_REGISTRY.length,
      "CABINET_REGISTRY must contain zero duplicate IDs",
    );

    for (let i = 0; i < CABINET_REGISTRY.length; i += 1) {
      assert.equal(
        CABINET_INDEX[CABINET_REGISTRY[i]],
        i,
        `CABINET_INDEX mismatch at index ${i} (${CABINET_REGISTRY[i]})`,
      );
    }

    const packagedIds = new Set(packaged.map((item) => item.id));
    assert.equal(packagedIds.size, packaged.length, "packaged.json must not have duplicate app IDs");

    const missingFromCabinet = [];
    const missingFromMetadata = [];
    for (const item of packaged) {
      if (!item.service && !(item.id in CABINET_INDEX)) {
        missingFromCabinet.push(item.id);
      }
      if (!Object.prototype.hasOwnProperty.call(metadata, item.id)) {
        missingFromMetadata.push(item.id);
      }
    }

    assert.deepEqual(
      missingFromCabinet,
      [],
      `Non-service packaged apps missing from CABINET_INDEX: ${missingFromCabinet.join(", ")}`,
    );
    assert.deepEqual(
      missingFromMetadata,
      [],
      `Packaged apps missing from app-metadata.json: ${missingFromMetadata.join(", ")}`,
    );
  },
);

test(
  oracleName(
    "ORA-DEC-PLATFORMS",
    "4-way CHIP-8 consistency across apps/chip8/app.toml, app-roster.md, app-receipts.toml, and fantasy-console/chip8.toml",
  ),
  () => {
    const script = [
      "import json, pathlib, sys, tomllib",
      "root = pathlib.Path(sys.argv[1])",
      "app = tomllib.loads((root / 'pkgs/id/apps/chip8/app.toml').read_text('utf-8'))",
      "plat = tomllib.loads((root / 'pkgs/id/platforms/fantasy-console/chip8.toml').read_text('utf-8'))",
      "receipts = tomllib.loads((root / 'pkgs/id/book/reference/app-receipts.toml').read_text('utf-8'))",
      "chip8_receipts = [r for r in receipts.get('receipt', []) if r.get('app') == 'chip8']",
      "print(json.dumps({",
      "  'app_id': app['app']['id'],",
      "  'purity': app['platforms']['purity'],",
      "  'permissions': app['platforms']['permissions'],",
      "  'supported': app['platforms']['supported'],",
      "  'wasm_bundle': app['platforms']['wasm_bundle'],",
      "  'plat_name': plat['name'],",
      "  'plat_kind': plat.get('kind'),",
      "  'plat_roc_app_platform': plat.get('roc_app_platform'),",
      "  'plat_compat_tier': plat.get('compatibility', {}).get('tier'),",
      "  'plat_caps': plat['capabilities']['required'],",
      "  'plat_width': plat['components']['display']['width'],",
      "  'plat_height': plat['components']['display']['height'],",
      "  'receipt_surfaces': [r.get('surface') for r in chip8_receipts],",
      "}))",
    ].join("\n");

    const res = runPythonIsolated(["-c", script, getRepoRoot()]);
    assert.equal(res.status, 0, `4-way CHIP-8 TOML parse failed: ${res.stderr}`);
    const data = JSON.parse(res.stdout);

    assert.equal(data.app_id, "chip8");
    assert.equal(data.purity, "pure");
    assert.deepEqual(data.permissions, []);
    assert.ok(data.supported.includes("roc-web-wasm"));
    assert.ok(data.supported.includes("roc-world"));
    assert.equal(data.wasm_bundle, "web/chip8-web.wasm");
    assert.equal(data.plat_name, "chip-8");
    assert.equal(data.plat_kind, "cartridge-machine");
    assert.equal(data.plat_roc_app_platform, false);
    assert.equal(data.plat_compat_tier, "cartridge-runtime");
    assert.equal(data.plat_width, 64);
    assert.equal(data.plat_height, 32);
    assert.deepEqual(data.plat_caps.sort(), [
      "audio.beep",
      "display.framebuffer",
      "input.keypad",
      "timer.delay",
      "timer.sound",
    ]);
    assert.ok(
      data.receipt_surfaces.includes("host:roc-web-wasm"),
      `app-receipts.toml missing host:roc-web-wasm receipt for chip8 (got: ${data.receipt_surfaces.join(", ")})`,
    );

    const roster = readFileSync(repoPath("pkgs/id/book/reference/app-roster.md"), "utf8");
    assert.match(roster, /\|\s*`chip8`\s*\|\s*`program\/`\s*\|[^\n]*roc-web-wasm/);
  },
);

test(
  oracleName(
    "ORA-CONF-21467",
    "#21467 platform_conformance_shortfall.py passes its unit test suite and enforces 6 suites, 2 negative probes, and non-mutating dry-run diff change notices",
  ),
  () => {
    const unitRes = runPythonIsolated([
      "-m",
      "unittest",
      "discover",
      "-s",
      repoPath("scripts/tests"),
      "-p",
      "test_platform_conformance_shortfall.py",
    ]);
    assert.equal(
      unitRes.status,
      0,
      `test_platform_conformance_shortfall.py failed (exit ${unitRes.status}):\nstdout: ${unitRes.stdout}\nstderr: ${unitRes.stderr}`,
    );

    const probeScript = [
      "import json, sys",
      "sys.path.insert(0, sys.argv[1])",
      "import platform_conformance_shortfall as pcs",
      "full = {s: {'status': 'pass', 'evidence': 'e2e-verified'} for s in pcs.SUITES}",
      "no_ev = dict(full); no_ev['capability_honesty'] = {'status': 'pass', 'evidence': '   '}",
      "before = {'capabilities': ['display.framebuffer', 'input.keypad']}",
      "after = {'capabilities': ['display.framebuffer']}",
      "diff = pcs.diff_platforms(before, after)",
      "print(json.dumps({",
      "  'suites': list(pcs.SUITES),",
      "  'probes': list(pcs.NEGATIVE_PROBES),",
      "  'conforms_full': pcs.conforms(full),",
      "  'findings_no_ev': list(pcs.suite_findings(no_ev)),",
      "  'probes_refused': list(pcs.probe_findings({'cwe22_path_traversal': 'refused', 'ssrf': 'refused'})),",
      "  'probes_allowed': list(pcs.probe_findings({'cwe22_path_traversal': 'allowed', 'ssrf': 'refused'})),",
      "  'diff': diff,",
      "  'before_unmutated': before['capabilities'],",
      "  'notice_missing': list(pcs.change_notice_findings(diff, '')),",
      "  'notice_present': list(pcs.change_notice_findings(diff, 'Removed input.keypad in v2')),",
      "}))",
    ].join("\n");

    const contractRes = runPythonIsolated(["-c", probeScript, repoPath("scripts")]);
    assert.equal(contractRes.status, 0, `platform_conformance_shortfall probe failed: ${contractRes.stderr}`);
    const out = JSON.parse(contractRes.stdout);

    assert.equal(out.suites.length, 6);
    assert.deepEqual(out.probes, ["cwe22_path_traversal", "ssrf"]);
    assert.equal(out.conforms_full, true);
    assert.deepEqual(out.findings_no_ev, ["suite_pass_without_evidence:capability_honesty"]);
    assert.deepEqual(out.probes_refused, []);
    assert.deepEqual(out.probes_allowed, ["probe_not_refused:cwe22_path_traversal:allowed"]);
    assert.equal(out.diff.dry_run, true);
    assert.equal(out.diff.change_notice_required, true);
    assert.deepEqual(out.diff.removed_capabilities, ["input.keypad"]);
    assert.deepEqual(out.before_unmutated, ["display.framebuffer", "input.keypad"]);
    assert.deepEqual(out.notice_missing, ["capability_removed_without_change_notice"]);
    assert.deepEqual(out.notice_present, []);
  },
);

test(
  oracleName(
    "ORA-CAB-SHELL",
    "console-switcher buildSystemRoute and buildCartRoute integrate with super/cabinet.mjs cabinetURL preserving sha256, cabinet=1, and return=super",
  ),
  async () => {
    const { buildCartRoute, buildSystemRoute } = await importRepoModule(
      "pkgs/id-explorer/platforms/console-switcher.mjs",
    );
    const { cabinetURL } = await importRepoModule("pkgs/id-explorer/super/cabinet.mjs");

    const origin = "https://developing.today";
    const missingCabinetParam = [];

    for (const systemId of ALL_SYSTEM_IDS) {
      const route = buildSystemRoute(systemId);
      assert.equal(route, `/try/system/${systemId}/`);
      const url = cabinetURL({ id: systemId, launch: route }, origin);
      assert.ok(url instanceof URL, `cabinetURL returned null for ${systemId} (${route})`);
      assert.equal(url.origin, origin);
      assert.equal(url.pathname, route);
      assert.equal(url.searchParams.get("return"), "super");
      if (url.searchParams.get("cabinet") !== "1") {
        missingCabinetParam.push(`${systemId}: ${url.href}`);
      }

      const cartRoute = buildCartRoute(systemId, "smoke-cart", "0123456789ab");
      const cartUrl = cabinetURL({ id: systemId, launch: cartRoute }, origin);
      assert.ok(cartUrl instanceof URL, `cabinetURL returned null for cart deep link ${cartRoute}`);
      assert.equal(cartUrl.origin, origin);
      assert.equal(cartUrl.pathname, `/try/system/${systemId}/cart/smoke-cart/`);
      assert.equal(cartUrl.searchParams.get("sha256"), "0123456789ab");
      assert.equal(cartUrl.searchParams.get("return"), "super");
      assert.equal(cartUrl.searchParams.get("cabinet"), "1");
    }

    assert.deepEqual(
      missingCabinetParam,
      [],
      `cabinetURL did not set cabinet=1 for /try/system/<id>/ routes:\n${missingCabinetParam.slice(0, 5).join("\n")} (${missingCabinetParam.length}/${ALL_SYSTEM_IDS.length} systems)`,
    );
  },
);
