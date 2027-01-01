// Assemble exactly the Worker and Wasm artifacts used by the release.
// This helper is imported from browser fixtures after build-starter.sh.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { posix, relative, resolve, sep } from "node:path";
import { build, transform } from "esbuild";
import { VM_CORE_SHA256_MAP, VM_CORE_SYSTEM_MAP, VM_HISTORICAL_CORES } from "../src/vm-score-verifier.mjs";

// onResolve can be cached by specifier. Check declarations before the bundle
// combines duplicate imports, including aliases unused by the final code.
export async function declaredReleaseInputs(source) {
  const { code } = await transform(source, {
    loader: "ts", format: "esm", treeShaking: false,
    tsconfigRaw: { compilerOptions: { verbatimModuleSyntax: true } },
  });
  return [...code.matchAll(/^import (?:[^;\n]* from )?"([^"\n]+\.wasm)";$/gm)]
    .map(match => posix.join("src", match[1]));
}

export function verifyReleaseInputs(paths, catalog) {
  assert.ok(Array.isArray(catalog), "release catalog must be an array");
  const expected = new Map([
    ["built/try/live/driftline.wasm", null],
    ["built/try/garden/rules.wasm", null],
    ["built/try/realms/realm.wasm", null],
  ]);
  for (const id of ["aurora-reach", "asteroids", "space-invaders", "trio-drop", "bricks", "yacht", "pacifism"]) {
    const rows = catalog.filter(row => row.id === id);
    assert.equal(rows.length, 1, "missing or duplicate validator " + id);
    assert.match(rows[0].wasmSha256, /^[a-f0-9]{64}$/);
    expected.set("built/try/player/apps/" + id + "-web.wasm", rows[0].wasmSha256);
  }
  for (const [id, spec] of Object.entries(VM_CORE_SYSTEM_MAP)) {
    const path = posix.join("src", spec);
    const pin = VM_CORE_SHA256_MAP[id];
    assert.match(pin, /^[a-f0-9]{64}$/);
    if (expected.has(path)) assert.equal(pin, expected.get(path), "conflicting shared core pin " + id);
    expected.set(path, pin);
  }
  return verifyReleaseInventory(paths, expected);
}

export function verifyReleaseInventory(paths, current) {
  assert.equal(current.size, 30, "review changes to the release module inventory");
  const expected = new Map(current);
  // A deployed pin may coincide with the active module during a transition.
  // Require one additional file for every other retained engine.
  assert.equal(VM_HISTORICAL_CORES.length, 3, "review changes to the historical inventory");
  let archiveCount = 0;
  for (const { systemId, sha256, path } of VM_HISTORICAL_CORES) {
    const active = current.get(posix.join("src", VM_CORE_SYSTEM_MAP[systemId]));
    assert.match(active, /^[a-f0-9]{64}$/, "missing active pin " + systemId);
    if (active === sha256) continue;
    expected.set(posix.join("src", path), sha256);
    archiveCount++;
  }
  assert.equal(expected.size, 30 + archiveCount, "historical engine inventory");
  assert.deepEqual([...paths].sort(), [...expected.keys()].sort(), "release Wasm import inventory");
  return expected;
}

export async function releaseHost(version) {
  const declarations = await declaredReleaseInputs(await readFile("src/realms-release.ts", "utf8"));
  const paths = new Set();
  const { outputFiles } = await build({
    entryPoints: ["src/realms-release.ts"], format: "esm", bundle: true,
    write: false, external: ["cloudflare:*", "node:*"],
    plugins: [{
      name: "staged-wasm",
      setup(builder) {
        builder.onResolve({ filter: /\.wasm$/ }, args => {
          const path = relative(process.cwd(), resolve(args.resolveDir, args.path)).split(sep).join("/");
          paths.add(path);
          return { path: "./" + path, external: true };
        });
      },
    }],
  });
  const catalog = JSON.parse(await readFile("built/try/player/catalog.json", "utf8"));
  const entries = verifyReleaseInputs(declarations, catalog);
  assert.deepEqual([...paths].sort(), [...entries.keys()].sort(), "bundled Wasm inventory");
  const modules = [{ type: "ESModule", path: "release.mjs", contents: outputFiles[0].text }];
  for (const [path, pin] of entries) {
    const contents = await readFile(path);
    if (pin) assert.equal(createHash("sha256").update(contents).digest("hex"), pin, path);
    modules.push({ type: "CompiledWasm", path, contents });
  }
  console.log("Staged realms-release Worker", version, entries.size, "Wasm imports");
  return {
    modules,
    bindings: { VERSION: version, RUN_ISSUER_ORIGIN: "https://id.test" },
    durableObjects: {
      STORE: { className: "PublicLaunchpad", useSQLite: true },
      SUPER_WORLD: { className: "SuperWorld", useSQLite: true },
      LEDGER: { className: "CurrencyLedger", useSQLite: true },
    },
  };
}
