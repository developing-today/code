import assert from "node:assert/strict";
import { mkdir, mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { browserSources } from "../scripts/browser-sources.mjs";

test("the browser review accepts only local, complete first-party package headers", async t => {
  const root = await mkdtemp(join(tmpdir(), "source-review-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const web = join(root, "apps/sample/web");
  const core = join(root, "apps/sample/core");
  await mkdir(web, { recursive: true });
  await mkdir(core);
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
    if (id === "abyss-ledger") assert.ok(files.some(item => item.path === "scripts/build-midway.sh"));
    if (id === "rain-harvest-calc") {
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
