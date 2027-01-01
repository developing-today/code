// Usage: node test/catalog-runtime.mjs STAGED_TRY_DIRECTORY
// Exercise the same import-free guest ABI as the player, before publication.
// Checked-in apps only. Never fetch or execute user-uploaded packages.
import assert from "node:assert/strict";
import { readFile, readdir, stat } from "node:fs/promises";
import { join, resolve, sep } from "node:path";
import { pathToFileURL } from "node:url";

const base = "https://id.test/try/";

export async function checkLaunch(root, entry) {
  const { id, launch, asset } = entry;
  const page = new URL(launch, base);
  const localFile = url => {
    assert.ok(url.href.startsWith(base), "outside staged /try/ tree: " + url.href);
    return join(root, url.pathname.slice(5), url.pathname.endsWith("/") ? "index.html" : "");
  };
  assert.ok(launch?.startsWith("/try/"), "missing local launch route");
  if (page.pathname === "/try/player/") {
    assert.deepEqual(page.searchParams.getAll("app"), [id], "wrong player target");
  }
  if (page.pathname === "/try/runtimes/v1/" || page.pathname === "/try/platforms/") {
    assert.deepEqual(page.searchParams.getAll("id"), [id], "wrong runtime preview target");
  }
  if (page.pathname === "/try/" && page.hash) {
    assert.equal(page.hash, "#" + id, "wrong Everyday tool");
  }
  const html = await readFile(localFile(page), "utf8");
  assert.match(html, /<body\b/i, "missing launch document body");
  // The staged first-party pages load their code from external files under
  // the Worker's self-only script policy. Check each script, not only HTML.
  const scripts = [...html.matchAll(/<script\b[^>]*?\ssrc\s*=\s*["']([^"']+)["']/gi)];
  assert.ok(scripts.length, "missing script entry point");
  const entries = scripts.map(match => localFile(new URL(match[1], page)));
  for (const file of asset ? [...entries, localFile(new URL(asset, page))] : entries) {
    const info = await stat(file);
    assert.ok(info.isFile() && info.size > 0, "empty or non-file asset: " + file);
  }
  return entries;
}

// Link the staged modules together without running them or producing files.
// Only resolve actual browser paths so an unstaged import cannot silently
// resolve to a dependency or a neighbouring file from the build checkout.
export async function checkScripts(root, entries) {
  const { build } = await import("esbuild");
  const dir = resolve(root);
  await build({
    entryPoints: [...entries], bundle: true, write: false, logLevel: "silent",
    format: "esm", outbase: dir, outdir: join(dir, "output"),
    plugins: [{
      name: "staged-imports",
      setup(build) {
        build.onResolve({ filter: /.*/ }, ({ kind, path, resolveDir }) => {
          if (kind === "entry-point") return;
          // A browser version query or fragment is not part of the staged filename.
          const [pathname] = path.split(/[?#]/, 1);
          const file = pathname.startsWith("/try/") ? resolve(dir, pathname.slice(5))
            : /^\.{1,2}\//.test(pathname) ? resolve(resolveDir, pathname) : "";
          assert.ok(file.startsWith(dir + sep), "unstaged module import: " + path);
          return { path: file };
        });
      },
    }],
  });
}

export function checkGuest(app) {
  // Reading the initial render, records, and requests exercises the ABI,
  // including memory and string transfer. Nothing grants a host capability.
  const view = app.view();
  assert.ok(view.trim(), "blank initial view");
  assert.ok(app.layout(40, 24).trim(), "blank compact layout");
  JSON.parse(app.recordsRaw());
  const wants = JSON.parse(app.wantsRaw());
  // A pure guest with no host requests returns {}. Only declared fields
  // must be arrays. Parsing raw data avoids masking malformed guest JSON.
  assert.ok(wants && typeof wants === "object" && !Array.isArray(wants), "invalid host requests");
  for (const field of ["subscribe", "requests"]) {
    if (Object.hasOwn(wants, field)) assert.ok(Array.isArray(wants[field]), "invalid host " + field);
  }
  // An empty string is the valid initial state of many calculators. A
  // restore may replace a welcome hint with a status message. Check the
  // portable state itself when that happens, not transient UI copy.
  const saved = app.snapshot();
  assert.equal(typeof saved, "string", "invalid snapshot");
  app.reset(2n);
  app.restore(saved);
  const restored = app.view();
  assert.ok(restored.trim(), "blank restored view");
  assert.ok(restored === view || app.snapshot() === saved,
    "restoring the initial snapshot changed both state and view");
}

export async function checkCatalog(root) {
  const { discoverCatalog } = await import("../src/store.mjs");
  const { WebWasmApp } = await import("../../id/examples/roc-web-wasm/web/runtime.mjs");
  const roster = JSON.parse(await readFile(new URL("../src/packaged.json", import.meta.url), "utf8"));
  const player = join(root, "player");
  const catalog = JSON.parse(await readFile(join(player, "catalog.json"), "utf8"));
  const metadata = catalog.map(({ wasmSha256, ...app }) => app);
  assert.deepEqual(metadata, roster.filter(app => !app.service), "player and store metadata diverged");
  assert.ok(catalog.length, "empty staged player");
  const names = catalog.map(({id}) => id + "-web.wasm");
  assert.deepEqual((await readdir(join(player,"apps"))).filter(f => f.endsWith(".wasm")).sort(),
    names.sort(), "unexpected or missing staged module");
  const { apps } = discoverCatalog({ includeWorldOnly:false, includeFixtures:false });
  const ids = new Set(apps.map(app => app.id));
  for (const app of roster) assert.ok(ids.has(app.id), "not discoverable: " + app.id);
  const failures = [];
  const entries = new Set();
  for (const entry of apps) {
    try { for (const file of await checkLaunch(root, entry)) entries.add(file); }
    catch (error) { failures.push(entry.id + " launch: " + error.message); }
  }
  try { await checkScripts(root, entries); }
  catch (error) { failures.push("script imports: " + error.message); }
  for (const {id, wasmSha256} of catalog) {
    try {
      const bytes = await readFile(join(player, "apps", id + "-web.wasm"));
      const guest = await WebWasmApp.instantiate(bytes, 1n);
      assert.equal(guest.buildSha256, wasmSha256, "wrong wasmSha256");
      checkGuest(guest);
    } catch (error) {
      failures.push(id + " guest: " + error.message);
    }
  }
  if (failures.length) throw Error("Catalog conformance failed:\n" + failures.join("\n"));
  return { launches: apps.length, scripts: entries.size, modules: catalog.length, services: roster.length - catalog.length };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv.length !== 3 || !process.argv[2] || process.argv[2].startsWith("-"))
    throw Error("Usage: node test/catalog-runtime.mjs STAGED_TRY_DIRECTORY");
  console.log("Staged catalog verified", await checkCatalog(process.argv[2]));
}
