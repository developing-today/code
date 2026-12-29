// Fleet only. Run in a clean temporary checkout. Usage:
//   node test/ordered-read-android.mjs --stage NEW_PLAYER_DIR
//   node test/ordered-read-android.mjs --apk UNSIGNED_DEBUG_APK
//   node test/ordered-read-android.mjs --assets EXTRACTED_ASSET_DIRECTORY
// The APK must be a disposable test package. No module bytes go into the
// package. No signer, emulator bridge, live API or download is involved.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { canonicalRunJson } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { digest } from "../graph/pack.mjs";
import { capacity, expectations } from "./ordered-read-fixture.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const [mode, target] = process.argv.slice(2);
if (process.argv.length !== 4 || !["--stage", "--apk", "--assets"].includes(mode) ||
    !target || target.startsWith("-")) throw Error("Expected --stage DIR, --apk APK or --assets DIR");
const id = "ordered-probe";
const data = expectations.cold[3], content = new TextEncoder().encode(data), ref = digest(content);
const guest = buildSyntheticRocWasmBytes({}, { afterUpdateWants: "{}",
  wants: JSON.stringify({ requests: [{ cap: "graph.get", id: "draw", args: { ref } }] }) });
const sha = createHash("sha256").update(guest).digest("hex");
const entry = { id, title: "Private drawing", version: "1", permissions: ["graph.get"],
  platforms: ["roc-web-wasm"], wasmSha256: sha };

// Stage the actual player HTML and its local module closure. Gradle must
// supply the separate graph, platform and community dependencies itself.
async function stage(dir) {
  await mkdir(dir);
  const seen = new Set();
  async function copy(relative) {
    if (seen.has(relative)) return;
    seen.add(relative);
    const source = ["runtime.mjs", "renderer.mjs", "live-session.mjs", "run-replay.mjs",
      "midway.mjs", "styles.css"].includes(relative)
      ? "../id/examples/roc-web-wasm/web/" + relative : "player/" + relative;
    const out = join(dir, relative);
    await mkdir(dirname(out), { recursive: true });
    await copyFile(source, out);
    if (!/\.(html|mjs)$/.test(relative)) return;
    const body = await readFile(source, "utf8");
    const pattern = relative.endsWith(".html") ? /<(?:script|link)\b[^>]*?\b(?:src|href)="([^"]+)"/g :
      /^\s*(?:import|export)\s+(?:(?:[^;"']*?)\bfrom\s*)?["']([^"']+)["']/gm;
    for (const [, dep] of body.matchAll(pattern)) {
      const url = new URL(dep, "https://test.invalid/try/player/" + relative);
      if (url.pathname.startsWith("/try/player/")) await copy(url.pathname.slice("/try/player/".length));
    }
  }
  for (const file of ["index.html", "replay.css", "graph-read.mjs"]) await copy(file);
  await writeFile(join(dir, "catalog.json"), JSON.stringify([entry]));
  console.log("Staged private player", seen.size, sha);
}

async function inventory(work) {
  const assets = mode === "--apk" ? join(work, "assets") : resolve(target);
  if (mode === "--apk") {
    const files = execFileSync("unzip", ["-Z1", resolve(target)], { encoding: "utf8" }).split("\n");
    assert.ok(files.includes("AndroidManifest.xml") && files.includes("classes.dex"));
    assert.ok(!files.some(path => path.startsWith("assets/") && path.endsWith(".wasm")));
    execFileSync("unzip", ["-q", resolve(target), "assets/*", "-d", work]);
  }
  assert.deepEqual(JSON.parse(await readFile(join(assets, "try/player/catalog.json"))), [entry]);
  await writeFile(join(work, "probe.wasm"), guest);
  const java = "../id/android/launchpad/src";
  const pkg = "java/today/developing/id/launchpad";
  const sources = ["OfflineAssets", "OfflineBundleDiff", "OfflineBundleStore", "CatalogRouting"];
  execFileSync("javac", ["--release", "17", "-d", work,
    ...sources.map(file => join(java, "main", pkg, file + ".java")),
    join(java, "test", pkg, "OrderedReadAssets.java")]);
  const output = execFileSync("java", ["-cp", work, "today.developing.id.launchpad.OrderedReadAssets",
    assets, work, sha], { encoding: "utf8" });
  return new Map(output.trim().split("\n").map(row => {
    const [url, contentType, file] = row.split("\t");
    return [url, { contentType, file }];
  }));
}

async function verifyPackedRead(page) {
  // Resolve the importer from the same installed assets as the player.
  const outcome = await page.evaluate(async ({ data, ref }) => {
    const { androidGraphReader, androidObjects } = await import("../graph/android-ordered.mjs");
    const { orderedKey } = await import("../graph/ordered-reads.mjs");
    const { digest, descriptor, pack } = await import("../graph/pack.mjs");
    const { browserObjects, MAX_ANSWER } = await import("./graph-read.mjs");
    const objects = new Map(), blobs = new Map(), cache = androidObjects();
    function add(bytes) {
      const file = { label: "sample", format: "bytes", kind: "file", sources: [],
        hash: digest(bytes), size: bytes.length };
      const object = descriptor(file);
      objects.set(object, file);
      blobs.set(file.hash, bytes);
      return [object, file.hash];
    }
    const picture = add(new TextEncoder().encode("packed picture"));
    const skipped = add(new TextEncoder().encode("unselected"));
    const oversized = add(new Uint8Array(MAX_ANSWER + 1));
    add(new TextEncoder().encode(data));
    const input = pack({ objects, blobs }, true);
    const get = ref => androidGraphReader()({ ref }).then(answer => answer.data, error => error.code);
    const read = refs => Promise.all(refs.map(get));
    const refusal = job => job().then(() => "accepted", err => err.message);
    const selection = { refs: picture, keep: true, authorize: row => row.scope === "anonymous-v1" &&
      row.policy === "public" && row.keep && picture.includes(row.ref) };
    const result = {};
    result.denied = await refusal(() => cache.importPack(input,
      { ...selection, authorize: row => row.ref === picture[0] }));
    result.quota = await refusal(() => androidObjects({ bytes: 400 }).importPack(input, selection));
    result.large = await refusal(() => cache.importPack(input, { refs: oversized, authorize: () => true }));
    Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
    try { result.hidden = await refusal(() => cache.importPack(input, selection)); }
    finally { delete document.visibilityState; }
    result.before = await read(picture);
    await cache.importPack(input, selection);
    result.imported = await read(picture);
    result.skipped = await read([...skipped, ...oversized]);
    // Inject oversized and corrupt rows beneath the cache. A new reader
    // must still enforce the scalar limit and verify the bytes on disk.
    const disk = browserObjects(), key = id => orderedKey("anonymous-v1", "public", id);
    await disk.set(key(oversized[1]), blobs.get(oversized[1]));
    result.atRest = await get(oversized[1]);
    await disk.delete(key(oversized[1]));
    await disk.set(key(picture[1]), new Uint8Array(blobs.get(picture[1]).length));
    result.corrupt = await read(picture);
    for (const id of picture) await cache.remove(id);
    result.removed = await read(picture);

    // Force the actual ABI guest's next launch to depend on the importer.
    await cache.remove(ref);
    result.beforeRestart = await get(ref);
    await cache.importPack(input, { refs: [ref], authorize: row => row.kind === "bytes" && row.ref === ref });
    return result;
  }, { data, ref });
  const missing = ["unavailable", "unavailable"];
  assert.deepEqual(outcome, {
    denied: "not authorized", quota: "quota", large: "result_too_large", hidden: "foreground-player-required",
    before: missing, imported: ["packed picture", "packed picture"], skipped: [...missing, ...missing],
    atRest: "unavailable", corrupt: missing, removed: missing, beforeRestart: "unavailable",
  });
  console.log("PASS Android foreground pack selection, quota, corruption, removal and scalar limit");
}

async function check(work) {
  const files = await inventory(work);
  const origin = "https://appassets.androidplatform.net";
  const home = origin + "/try/player/?app=" + id + "&offline=1";
  const served = new Set(), errors = [];
  // This is the same probe and oracle as ordered-read-matrix, supplied only
  // by the test process. No fixture code is linked into an Android asset.
  const harness = (await build({ entryPoints: ["test/ordered-read-fixture.mjs"], bundle: true,
    platform: "browser", format: "iife", globalName: "exercise", write: false })).outputFiles[0].text;
  let time = 1_768_000_000_000;
  let previous;
  for (const [phase, expected] of Object.entries(expectations)) {
    // Close the entire host between phases. No process memory can carry
    // the fixture's evidence, activity or bytes to the next invocation.
    const context = await chromium.launchPersistentContext(join(work, "profile"), {
      executablePath: process.env.CHROME_BIN || undefined, serviceWorkers: "block", hasTouch: true,
      userAgent: "Mozilla/5.0 (Linux; Android 14) IDLaunchpadAndroid/1.0 IDOffline/1" });
    await context.route("**/*", async route => {
      const request = route.request(), url = request.url();
      const asset = files.get(url);
      if (!url.startsWith(origin + "/") || url.startsWith(origin + "/try/graph/api"))
        errors.push("unexpected request " + url);
      if (!asset || request.method() !== "GET" || request.isNavigationRequest() !== (url === home)) {
        if (/\.mjs(?:\?|$)/.test(url)) errors.push("missing APK script " + url);
        return route.fulfill({ status: 404, body: "" });
      }
      served.add(url);
      return route.fulfill({ body: await readFile(asset.file), contentType: asset.contentType,
        headers: { "cache-control": "no-store", "x-content-type-options": "nosniff",
          "content-security-policy": "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self' blob:; style-src 'self'; worker-src 'none'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'" } });
    });
    try {
      const page = context.pages()[0] ?? await context.newPage();
      page.on("pageerror", error => errors.push(String(error)));
      await page.clock.setFixedTime(new Date(++time));
      await page.goto(home);
      await page.bringToFront();
      assert.deepEqual(errors, []);
      const ready = () => page.waitForFunction(() => document.body.dataset.state === "ready" &&
        document.querySelector("#records")?.textContent.includes('"steps":1'), null, { timeout: 12_000 })
        .catch(async error => { console.error(phase, errors, await page.locator("#status").textContent()); throw error; });
      await ready();
      if (previous) {
        // Reopening resumes the saved guest. Start a fresh guest through
        // the real UI. Its graph store must outlive the activity reset.
        assert.deepEqual(JSON.parse(await page.locator("#records").textContent()), previous);
        page.once("dialog", async dialog => {
          if (dialog.type() === "confirm" && dialog.message().startsWith("Start over in this browser?"))
            return dialog.accept();
          errors.push("unexpected reset dialog");
          await dialog.dismiss();
        });
        await Promise.all([page.waitForEvent("load", { timeout: 12_000 }),
          page.locator("#restart").click({ timeout: 5_000 })]);
        await ready();
      }
      // The unmodified player delivers a canonical result to the guest. Its
      // deterministic accumulator must equal a direct ABI run of that event.
      const oracle = await WebWasmApp.instantiate(guest, BigInt(time));
      const ok = phase !== "cold" && phase !== "removed";
      const value = ok ? { ref, size: content.length, encoding: "utf8", data } : { error: "unavailable" };
      oracle.sendHostEvent(JSON.parse(canonicalRunJson({ cap: "result", id: "draw", ok, value })));
      assert.deepEqual(JSON.parse(await page.locator("#records").textContent()), oracle.records(), phase);
      previous = oracle.records();
      const answer = await page.evaluate(`(async () => {
        ${harness}
        const host = await import("../graph/android-ordered.mjs");
        return exercise.probe(host.androidObjects({ bytes: ${capacity(phase)} }), ${JSON.stringify(phase)});
      })()`);
      assert.deepEqual(answer, expected, phase);
      assert.equal(await page.evaluate(async () => {
        const { androidGraphReader, androidObjects } = await import("../graph/android-ordered.mjs");
        const cache = androidObjects();
        const read = androidGraphReader();
        const key = JSON.stringify(["id.ordered/v1", "private", "public", "not-readable"]);
        try { await cache.set(key, new Uint8Array(1)); return false; } catch {}
        try { await read({ name: "u-" + "d".repeat(64) + "/drawing", version: "3" }); return false; }
        catch (err) { return err.code === "unavailable" && await cache.get(key) === undefined; }
      }), true);
      if (phase === "retract") await verifyPackedRead(page);
      console.log("PASS", phase, "ordered probe and real player graph.get");
    } finally { await context.close(); }
  }
  for (const file of ["player/player.mjs", "graph/android-ordered.mjs", "graph/ordered-reads.mjs", "graph/ordered-cache.mjs",
      "graph/blake3.mjs", "graph/cache-summary.mjs", "player/graph-stream.mjs", "player/apps/" + id + "-web.wasm"])
      assert.ok(served.has(origin + "/try/" + file), file);
  assert.deepEqual(errors, []);
  console.log("PASS", mode, served.size, "Android local asset URLs including app-private module");
}

if (mode === "--stage") await stage(resolve(target));
else {
  const work = await mkdtemp(join(tmpdir(), "ordered-android-"));
  try { await check(work); } finally { await rm(work, { recursive: true, force: true }); }
}
