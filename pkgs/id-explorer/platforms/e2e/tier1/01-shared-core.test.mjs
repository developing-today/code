// Tier 1 — Area 1: Shared Core & System Registry (Happy-Path Feature Coverage).
// Covers Feature Inventory #1, #3, #5, #6 (Contract #1, #2, #3, #4 & id-caps).

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import {
  getRepoRoot,
  importRepoModule,
  oracleName,
  repoPath,
  runCli,
  sha256HexBytes,
} from "../helpers/env.mjs";
import { ALL_20_SYSTEMS } from "../helpers/systems.mjs";

test(
  oracleName(
    "ORA-REG-CONTRACT1",
    "defaultRegistry registers all 20 Epic #31813 systems with valid immutable descriptors",
  ),
  async () => {
    const regMod = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");
    const { defaultRegistry, validateSystemDescriptor } = regMod;

    const missing = ALL_20_SYSTEMS.filter((id) => !defaultRegistry.has(id));
    assert.deepEqual(
      missing,
      [],
      `defaultRegistry missing ${missing.length}/20 Epic #31813 systems (M7 integration pending): ${missing.join(", ")}`,
    );

    for (const id of ALL_20_SYSTEMS) {
      const desc = defaultRegistry.get(id);
      assert.ok(desc, `defaultRegistry.get('${id}') returned null`);
      const validated = validateSystemDescriptor(desc);
      assert.equal(validated.ok, true, `descriptor '${id}' failed validation: ${validated.errors?.join("; ")}`);
      assert.equal(Object.isFrozen(desc), true, `descriptor '${id}' must be frozen`);
    }
  },
);

test(
  oracleName(
    "ORA-REG-CONTRACT1",
    "defaultRegistry wasm4 pilot descriptor satisfies Contract #1 and is deeply frozen",
  ),
  async () => {
    const { defaultRegistry, validateSystemDescriptor } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const wasm4 = defaultRegistry.get("wasm4");
    assert.ok(wasm4, "wasm4 must be registered in defaultRegistry");
    assert.equal(wasm4.systemId, "wasm4");
    assert.equal(wasm4.cabinetRoute, "/try/system/wasm4/");
    assert.equal(wasm4.capabilities.display, "framebuffer");
    assert.equal(wasm4.capabilities.stepMode, "frame");
    assert.equal(Object.isFrozen(wasm4), true);
    assert.equal(Object.isFrozen(wasm4.limits), true);
    assert.equal(Object.isFrozen(wasm4.capabilities), true);
    assert.equal(Object.isFrozen(wasm4.license), true);
    const check = validateSystemDescriptor(wasm4);
    assert.equal(check.ok, true);
  },
);

test(
  oracleName(
    "ORA-REG-CONTRACT1",
    "createSystemRegistry indexes descriptors by systemId, status, and extension",
  ),
  async () => {
    const { BUILTIN_SYSTEMS, createSystemRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const reg = createSystemRegistry([...BUILTIN_SYSTEMS]);
    assert.equal(reg.has("wasm4"), true);
    assert.equal(reg.has("nonexistent"), false);
    assert.equal(reg.listByStatus("active").some((d) => d.systemId === "wasm4"), true);
    assert.equal(reg.findByExtension(".wasm").some((d) => d.systemId === "wasm4"), true);
    assert.equal(reg.findByExtension(".WASM").some((d) => d.systemId === "wasm4"), true);
  },
);

test(
  oracleName(
    "ORA-MAN-CONTRACT2",
    "cartridge-manifest.schema.json defines id.cartridge-manifest/v1 with 17 required keys and additionalProperties=false",
  ),
  () => {
    const schemaPath = repoPath("pkgs/id-explorer/platforms/cartridge-manifest.schema.json");
    const schema = JSON.parse(readFileSync(schemaPath, "utf8"));
    assert.equal(schema.additionalProperties, false);
    assert.equal(schema.properties.schema.const, "id.cartridge-manifest/v1");
    assert.equal(schema.required.length, 17);
    for (const key of [
      "schema",
      "cartridgeId",
      "systemId",
      "profileId",
      "title",
      "creator",
      "releaseDate",
      "spdx",
      "upstreamUrl",
      "upstreamRevision",
      "sha256",
      "sizeBytes",
      "description",
      "licenseEvidence",
      "quirks",
      "keyMap",
      "deepLink",
    ]) {
      assert.ok(schema.required.includes(key), `schema missing required key '${key}'`);
    }
  },
);

test(
  oracleName(
    "ORA-MAN-CONTRACT2",
    "validateCartridgeManifest and createCartridgeCatalog accept valid entries and support lookup/search",
  ),
  async () => {
    const { defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const { validateCartridgeManifest, createCartridgeCatalog } = await importRepoModule(
      "pkgs/id-explorer/platforms/cartridge-manifest.mjs",
    );
    const manifestPath = repoPath("pkgs/id-explorer/platforms/fixtures/wasm4/manifest.json");
    const entries = JSON.parse(readFileSync(manifestPath, "utf8"));
    assert.ok(Array.isArray(entries) && entries.length >= 2, "wasm4 manifest must list >=2 fixtures");

    const wasm4 = defaultRegistry.get("wasm4");
    for (const entry of entries) {
      const res = validateCartridgeManifest(entry, wasm4);
      assert.equal(res.ok, true, `manifest entry '${entry.cartridgeId}' invalid: ${res.errors?.join("; ")}`);
    }

    const catalog = createCartridgeCatalog(entries, defaultRegistry);
    assert.equal(catalog.list().length, entries.length);
    assert.ok(catalog.get("wasm4/beacon"));
    assert.equal(catalog.findBySystem("wasm4", wasm4.profileId).length, entries.length);
    assert.equal(catalog.search({ systemId: "wasm4", query: "beacon" }).length, 1);
  },
);

test(
  oracleName(
    "ORA-SAV-CONTRACT4",
    "save-envelope builds canonical id:vm:v1 key, deep-freezes envelopes, and persists in memory store",
  ),
  async () => {
    const {
      SAVE_SCHEMA,
      buildSaveKey,
      createSaveEnvelope,
      validateSaveEnvelope,
      createMemorySaveStore,
    } = await importRepoModule("pkgs/id-explorer/platforms/save-envelope.mjs");

    const sha = "a".repeat(64);
    assert.equal(buildSaveKey("wasm4", "wasm4-v1", sha), `id:vm:v1:wasm4:wasm4-v1:${sha}`);

    const env = createSaveEnvelope({
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: "wasm4/beacon",
      sha256: sha,
      stateVersion: 1,
      payload: { score: 42, ram: new Uint8Array([1, 2, 3, 4]) },
    });
    assert.equal(env.schema, SAVE_SCHEMA);
    assert.equal(Object.isFrozen(env), true);

    const validated = validateSaveEnvelope(env, {
      systemId: "wasm4",
      profileId: "wasm4-v1",
      sha256: sha,
    });
    assert.equal(validated.ok, true);

    const store = createMemorySaveStore();
    const put = store.put(env);
    assert.equal(put.ok, true);
    assert.equal(store.has("wasm4", "wasm4-v1", sha), true);
    assert.equal(store.get("wasm4", "wasm4-v1", sha).payload.score, 42);
    assert.equal(store.size(), 1);
  },
);

test(
  oracleName(
    "ORA-SAV-CONTRACT4",
    "migrateSaveEnvelope upgrades v1->v2->v3 purely without mutating source envelope",
  ),
  async () => {
    const { createSaveEnvelope, migrateSaveEnvelope } = await importRepoModule(
      "pkgs/id-explorer/platforms/save-envelope.mjs",
    );
    const orig = createSaveEnvelope({
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: "wasm4/counter-save",
      sha256: "b".repeat(64),
      stateVersion: 1,
      payload: { count: 7 },
    });

    const migrated = migrateSaveEnvelope(orig, {
      currentVersion: 3,
      migrations: {
        1: (p) => ({ ...p, doubled: p.count * 2 }),
        2: (p) => ({ ...p, tag: "v3" }),
      },
    });
    assert.equal(migrated.ok, true);
    assert.equal(migrated.value.stateVersion, 3);
    assert.equal(migrated.value.payload.count, 7);
    assert.equal(migrated.value.payload.doubled, 14);
    assert.equal(migrated.value.payload.tag, "v3");
    assert.equal(orig.stateVersion, 1, "original envelope must remain unmodified");
    assert.equal("doubled" in orig.payload, false);
  },
);

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "console-switcher builds/parses deep links and switches cartridges while preserving isolated saves",
  ),
  async () => {
    const { defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const { createCartridgeCatalog } = await importRepoModule(
      "pkgs/id-explorer/platforms/cartridge-manifest.mjs",
    );
    const {
      buildSystemRoute,
      buildCartRoute,
      parseConsoleRoute,
      createConsoleSwitcher,
    } = await importRepoModule("pkgs/id-explorer/platforms/console-switcher.mjs");
    const { createWasm4Adapter } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapters/wasm4.mjs",
    );

    assert.equal(buildSystemRoute("wasm4"), "/try/system/wasm4/");
    const cartUrl = buildCartRoute("wasm4", "beacon", "f5bfd2be3af8");
    assert.equal(cartUrl, "/try/system/wasm4/cart/beacon/?sha256=f5bfd2be3af8");
    const parsed = parseConsoleRoute("/try/system/wasm4/cart/beacon/", "?sha256=f5bfd2be3af8");
    assert.equal(parsed.ok, true);
    assert.equal(parsed.value.kind, "cart");
    assert.equal(parsed.value.systemId, "wasm4");
    assert.equal(parsed.value.slug, "beacon");
    assert.equal(parsed.value.sha256Prefix, "f5bfd2be3af8");

    const fixDir = repoPath("pkgs/id-explorer/platforms/fixtures/wasm4");
    const entries = JSON.parse(readFileSync(path.join(fixDir, "manifest.json"), "utf8"));
    const beaconBytes = new Uint8Array(readFileSync(path.join(fixDir, "beacon.wasm")));
    const counterBytes = new Uint8Array(readFileSync(path.join(fixDir, "counter-save.wasm")));
    assert.equal(sha256HexBytes(beaconBytes), entries.find((e) => e.cartridgeId === "wasm4/beacon").sha256);

    const catalog = createCartridgeCatalog(entries, defaultRegistry);
    const switcher = createConsoleSwitcher({
      registry: defaultRegistry,
      catalog,
      adapterFactories: { wasm4: (desc) => createWasm4Adapter(desc) },
    });

    const sw1 = switcher.switchTo({ systemId: "wasm4", cartridgeId: "wasm4/beacon", romBytes: beaconBytes });
    assert.equal(sw1.ok, true);
    switcher.getState().adapter.runFrame();

    const sw2 = switcher.switchTo({ systemId: "wasm4", cartridgeId: "wasm4/counter-save", romBytes: counterBytes });
    assert.equal(sw2.ok, true);
    assert.equal(switcher.getSaveStore().size(), 1, "prior cart save persisted on switch");

    const sw3 = switcher.switchTo({ systemId: "wasm4", cartridgeId: "wasm4/beacon", romBytes: beaconBytes });
    assert.equal(sw3.ok, true);
    assert.equal(sw3.restored, true, "returning to wasm4/beacon auto-restores its save");
    assert.equal(switcher.ejectActive().ok, true);
  },
);

test(
  oracleName(
    "ORA-ADAPT-CONTRACT3",
    "assertAdapterContract validates all 18 Contract #3 methods, descriptor alignment, and diagnostics",
  ),
  async () => {
    const { REQUIRED_ADAPTER_METHODS, assertAdapterContract, validateDiagnostics } =
      await importRepoModule("pkgs/id-explorer/platforms/adapter-contract.mjs");
    const { createWasm4Adapter } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapters/wasm4.mjs",
    );

    assert.equal(REQUIRED_ADAPTER_METHODS.length, 18);
    const adapter = createWasm4Adapter();
    const desc = assertAdapterContract(adapter);
    assert.equal(desc.systemId, "wasm4");
    const diagRes = validateDiagnostics(adapter.getDiagnostics());
    assert.equal(diagRes.ok, true);
  },
);

test(
  oracleName(
    "ORA-REG-CAPS",
    "id-caps catalog.rs registers the 12 core fantasy-console capabilities with DefaultCeiling::Excluded",
  ),
  () => {
    const catalogSrc = readFileSync(
      repoPath("pkgs/id/crates/id-caps/src/world_caps/catalog.rs"),
      "utf8",
    );
    const expectedCoreCaps = [
      "display.framebuffer",
      "input.gamepad",
      "input.keypad",
      "input.pointer",
      "input.keyboard",
      "audio.tone",
      "audio.beep",
      "storage.disk",
      "program.cartridge",
      "timer.delay",
      "timer.sound",
      "netplay.rollback",
    ];

    for (const cap of expectedCoreCaps) {
      const escaped = cap.replace(".", "\\.");
      const entryRe = new RegExp(
        `"${escaped}"\\s*=>\\s*\\{[\\s\\S]{0,600}?default_ceiling:\\s*DefaultCeiling::Excluded`,
      );
      assert.match(
        catalogSrc,
        entryRe,
        `catalog.rs must register '${cap}' with DefaultCeiling::Excluded`,
      );
    }
  },
);

test(
  oracleName(
    "ORA-REG-CAPS",
    "every capability declared in fantasy-console/*.toml is registered in id-caps catalog.rs",
  ),
  () => {
    const script = [
      "import json, pathlib, re, sys, tomllib",
      "root = pathlib.Path(sys.argv[1])",
      "cat_text = (root / 'pkgs/id/crates/id-caps/src/world_caps/catalog.rs').read_text('utf-8')",
      "registered = set(re.findall(r'\"([^\"]+)\"\\s*=>\\s*\\{', cat_text))",
      "toml_dir = root / 'pkgs/id/platforms/fantasy-console'",
      "missing = {}",
      "for p in sorted(toml_dir.glob('*.toml')):",
      "    if p.name == 'minimal-profile.toml': continue",
      "    data = tomllib.loads(p.read_text('utf-8'))",
      "    caps = data.get('capabilities', {})",
      "    declared = list(caps.get('required', [])) + list(caps.get('optional', []))",
      "    unreg = sorted(c for c in declared if c not in registered)",
      "    if unreg: missing[p.name] = unreg",
      "print(json.dumps(missing, sort_keys=True))",
    ].join("\n");

    const res = runCli("python3", ["-c", script, getRepoRoot()]);
    assert.equal(res.status, 0, `python3 capability cross-check failed: ${res.stderr}`);
    const missing = JSON.parse(res.stdout);
    assert.deepEqual(
      missing,
      {},
      `Unregistered fantasy-console TOML capabilities missing from id-caps catalog.rs: ${JSON.stringify(missing)}`,
    );
  },
);

test(
  oracleName(
    "ORA-ADAPT-CONTRACT3",
    "vm-abi-v1.md declares bounded framebuffer/dirty-region, audio ring, fuel/memory bounds, snapshot/restore, and privacy-safe diagnostics contracts",
  ),
  () => {
    const abiPath = repoPath("pkgs/id-explorer/platforms/vm-abi-v1.md");
    const doc = readFileSync(abiPath, "utf8");
    assert.ok(doc.trim().length > 200, "vm-abi-v1.md must be non-empty");
    assert.match(doc, /Shared VM ABI v1/i, "must title Shared VM ABI v1 contract");
    assert.match(doc, /Uint8Array/i, "must specify compact typed Uint8Array framebuffer");
    assert.match(doc, /frameDirty/, "must declare frameDirty tracking");
    assert.match(doc, /dirtyRects/, "must declare dirtyRects dirty-region contract");
    assert.match(doc, /ring buffer/i, "must declare bounded audio ring buffer contract");
    assert.match(doc, /maxRomBytes/, "must declare maxRomBytes limit");
    assert.match(doc, /maxMemoryBytes/, "must declare maxMemoryBytes limit");
    assert.match(doc, /maxFuelPerFrame/, "must declare maxFuelPerFrame fuel bound");
    assert.match(doc, /id\.vm-save\/v1/, "must declare id.vm-save/v1 snapshot/restore envelope");
    assert.match(doc, /id:vm:v1:/, "must declare canonical save storage key format");
    assert.match(doc, /getDiagnostics\(\)/, "must declare low-cardinality getDiagnostics() contract");
  },
);

