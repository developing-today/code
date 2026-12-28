import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdir, mkdtemp, readFile, rm, symlink, truncate, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { descriptor, digest, MAX_PACK } from "../graph/pack.mjs";
import { browserRebuild, browserSources } from "../scripts/browser-sources.mjs";

const compactGames = ["boids-flock", "brass-lantern-if", "core-arena", "dragon-inn-door", "fillomino"];
const compactApps = [...compactGames, "drive-time", "fifteen-puzzle", "file-explorer",
  "pet-feeding-calc", "race-pace-splits", "whiteboard"];
const compactBuilder = "examples/roc-web-wasm/build-compact.sh";

test("the browser review accepts only local, complete first-party package headers", async t => {
  const root = await mkdtemp(join(tmpdir(), "source-review-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const web = join(root, "apps/sample/web");
  const core = join(root, "apps/sample/core");
  await mkdir(web, { recursive: true });
  await mkdir(core);
  await writeFile(join(root, "apps/sample/app.toml"), '[app]\nid = "sample"');
  const review = async () => (await browserSources(root))("sample");
  await assert.rejects((await browserSources(root))("../sample"), /builtin-source/);
  const main = join(web, "main.roc");
  const pf = 'pf: platform "../../../examples/roc-web-wasm/platform.roc"';
  for (const slot of ['core: "../../../other/main.roc"', 'core: "https://other/package.roc"',
    'core: "../core/main.roc", core: "../game/main.roc"', 'core: env']) {
    await writeFile(main, "app [program] { " + pf + ", " + slot + " }");
    await assert.rejects(review(), /builtin-source/);
  }
  await writeFile(main, "app [program] { " + pf + ', core: "../core/main.roc" }');
  await writeFile(join(core, "main.roc"), "package [App] {}");
  await assert.rejects(review(), /builtin-source: apps\/sample\/core/);
  const module = join(core, "App.roc");
  await symlink(main, module);
  await assert.rejects(review(), /builtin-source: apps\/sample\/core\/App/);
  await rm(module);
  await writeFile(module, 'import "hidden.dat" as bytes : List(U8)');
  await assert.rejects(review(), /builtin-source: apps\/sample\/core\/App/);
  await writeFile(module, "value = 1");
  await writeFile(join(core, "main.roc"), 'package [App] { self: "../core/main.roc" }');
  await assert.rejects(review(), /builtin-source: apps\/sample\/core/);
});

if (process.env.ID_BUILTIN_SOURCES === "1") test("inventory the browser registry against the built host", async () => {
  const inventory = await browserSources("../id");
  const rows = JSON.parse(await readFile("src/packaged.json", "utf8")).filter(row => row.service === false);
  const objects = new Set(), sources = new Set(), platforms = new Set();
  let total = 0, largest = 0;
  for (const { id } of rows) {
    const { files, source, platform, inputs } = await inventory(id);
    assert.equal(inputs.length, files.length);
    const prefix = id === "notes-wall" ? "examples/tutorials/notes-wall/" : "apps/" + id + "/";
    assert.ok(files.some(item => item.path === prefix + "app.toml"));
    const driver = files.find(item => item.path === "examples/roc-web-wasm/build-apps.sh");
    assert.equal(Boolean(driver), id !== "notes-wall", id);
    if (driver) assert.ok(inputs.find(item => item.id === source).dependencies.includes(driver.id));
    const reached = new Set([source]);
    const edges = new Map(inputs.map(input => [input.id, input.dependencies]));
    for (const key of reached) for (const child of edges.get(key)) reached.add(child);
    assert.equal(reached.size, files.length);
    assert.ok(reached.has(platform));
    sources.add(source);
    platforms.add(platform);
    largest = Math.max(largest, files.length);
    for (const item of files) {
      assert.equal(descriptor(item.file), item.id);
      if (!objects.has(item.id)) assert.equal(digest(item.bytes), item.file.hash);
      objects.add(item.id);
      total++;
    }
    if (["pacifism", "sprite-studio"].includes(id)) {
      const gallery = files.find(item => item.path === "packages/id-sprites/Gallery.roc");
      assert.ok(gallery.dependencies.includes(files.find(item => item.path === "packages/id-sprites/generate.mjs").id));
    }
    if (id === "chip8") {
      const provenance = files.find(item => item.path === prefix + "cartridges/manifest.json");
      assert.ok(provenance);
      assert.deepEqual(files.find(item => item.path === prefix + "app.toml").dependencies, [provenance.id]);
      const vendor = JSON.parse(new TextDecoder().decode(provenance.bytes));
      const row = rows.find(entry => entry.id === id);
      assert.equal(vendor.upstreamRevision, row.upstreamRevision);
      assert.equal(vendor.vendorRevision, row.vendorRevision);
    }
    if (id === "abyss-ledger") assert.ok(files.some(item => item.path === "scripts/build-midway.sh"));
    if (compactApps.includes(id)) {
      assert.ok(files.some(item => item.path === compactBuilder), id);
      assert.ok(!files.some(item => item.path === "scripts/build-midway.sh"), id);
      const entry = compactGames.includes(id) ? "game/main.roc" : "core/main.roc";
      assert.ok(files.some(item => item.path === prefix + entry), id);
    }
    if (id === "rain-harvest-calc" || id === "launchpad" || compactApps.includes(id)) {
      const linked = files.find(item => /\.review-host-[0-9a-f]{64}\.wasm$/.test(item.path));
      assert.ok(linked);
      assert.ok(!files.some(item => item.path === "examples/roc-web-wasm/targets/wasm32/host.wasm"));
      assert.deepEqual(files.find(item => item.id === platform).file.sources, [linked.id]);
    }
    if (id === "checklist") {
      const names = files.map(file => file.path);
      for (const path of ["packages/id-sync/OrderedLog.roc", "examples/roc-web-wasm/host/src/host.zig",
        "examples/roc-web-wasm/targets/wasm32/host.wasm"]) assert.ok(names.includes(path), path);
      files[0].bytes.fill(0);
      const again = await inventory(id);
      assert.equal(digest(again.files[0].bytes), again.files[0].file.hash);
      assert.deepEqual(again.inputs, inputs);
    }
  }
  assert.equal(sources.size, rows.length);
  assert.equal(platforms.size, 2);
  assert.ok(objects.size < total);
  console.log("Browser build inputs", JSON.stringify({ apps: rows.length, total, unique: objects.size, largest }));
});

for (const id of ["rain-harvest-calc", "launchpad", ...compactApps])
test(id + " pins its private linked host to the final module digest and respects the execution ceiling", async t => {
  const root = await mkdtemp(join(tmpdir(), "source-review-linked-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const put = async (name, value) => {
    const file = join(root, name);
    await mkdir(dirname(file), { recursive: true });
    await writeFile(file, value);
  };
  const base = "apps/" + id, web = "examples/roc-web-wasm";
  const output = base + "/web/" + id + "-web.wasm";
  const bytes = new Uint8Array(MAX_PACK + 1);
  const build = createHash("sha256").update(bytes).digest("hex");
  await put(output, bytes);
  await put(base + "/app.toml", '[app]\nid = "' + id + '"');
  const [folder, exposed] = compactGames.includes(id) ? ["game", "Game"] : ["core", "App"];
  await put(base + "/web/main.roc",
    'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc", ' +
    folder + ': "../' + folder + '/main.roc" }');
  await put(base + "/" + folder + "/main.roc", "package [" + exposed + "] {}");
  await put(base + "/" + folder + "/" + exposed + ".roc", "value = 1");
  for (const name of ["platform.roc", "host/build.zig", "host/build.zig.zon",
    "host/src/host.zig", "host/src/roc_platform_abi.zig"]) await put(web + "/" + name, name);
  for (const name of [base + "/web/build.sh", "nix/roc-version", "examples/roc-toolchain.sh",
    "examples/wasm-size-budget.sh", "examples/wasm-size-budgets.txt"]) await put(name, name);
  if (compactApps.includes(id)) {
    await put(base + "/web/build.sh", "exec bash ../../../" + compactBuilder + " " + id);
    await put(compactBuilder, "compact host build");
  }
  const driver = web + "/build-apps.sh";
  await put(driver, "cold compiler cache");
  const host = base + "/web/.review-host-" + build + ".wasm";
  // Neither the shared host nor a sidecar for another build proves the link.
  await put(web + "/targets/wasm32/host.wasm", "shared host");
  await put(base + "/web/.review-host-" + "0".repeat(64) + ".wasm", "stale host");
  await assert.rejects((await browserSources(root))(id), error => error.code === "ENOENT" && error.path.endsWith("/" + host));
  await put(host, "private linked host");
  const inspect = await browserSources(root);
  await assert.rejects(inspect(id, undefined, "0".repeat(64)), { message: "builtin-source: " + output });
  const { files, platform } = await inspect(id, undefined, build);
  assert.deepEqual(files.find(row => row.id === platform).dependencies, [files.find(row => row.path === host).id]);
  // Reconstruct the same catalog and keep the output, platform and Roc
  // sources unchanged. A different driver still invalidates this review.
  const app = "edcba123-3210-4ffe-9012-4bc9917ab999";
  const reviewed = await inspect(id, app, build);
  const registry = [{ id, version: "1", service: false, sourceCommit: "a".repeat(40), sourcePath: "pkgs/id/" + base }];
  const catalog = createHash("sha256").update(JSON.stringify([{ ...registry[0], wasmSha256: build }])).digest("hex");
  const pins = new Map([[id, { id, app, version: "1", revision: registry[0].sourceCommit, wasmSha256: build,
    source: reviewed.source, platform: reviewed.platform }]]);
  const verify = async () => (await browserRebuild({ root, registry }, pins, catalog))(id, reviewed.inputs);
  await verify();
  if (compactApps.includes(id)) {
    const wrapper = files.find(row => row.path === base + "/web/build.sh");
    assert.deepEqual(wrapper.dependencies, [files.find(row => row.path === compactBuilder).id]);
    await put(base + "/web/build.sh", "exec bash ../../../" + compactBuilder + " other-app");
    await assert.rejects(verify(), { message: "builtin-source: " + base + "/web/build.sh" });
    await put(base + "/web/build.sh", "exec bash ../../../" + compactBuilder + " " + id);
    await put(compactBuilder, "changed build flags");
    await assert.rejects(verify(), { message: "builtin-source: " + id });
    await rm(join(root, compactBuilder));
    await assert.rejects(verify(), /ENOENT/);
    await put(compactBuilder, "compact host build");
    await verify();
  }
  await put(driver, "shared compiler cache");
  await assert.rejects(verify(), { message: "builtin-source: " + id });
  await rm(join(root, driver));
  await assert.rejects(verify(), /ENOENT/);
  await symlink(join(root, base, "web/build.sh"), join(root, driver));
  await assert.rejects(verify(), /builtin-source: .*build-apps/);
  await truncate(join(root, output), (24 << 20) + 1);
  await assert.rejects((await browserSources(root))(id), { message: "builtin-source: " + output });
});
