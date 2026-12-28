import assert from "node:assert/strict";
import test from "node:test";
import { DatabaseSync } from "node:sqlite";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { accountKey, scenario } from "./graph-boot-cache-fixture.mjs";
import { createBootCache } from "../graph/boot-cache.mjs";
import { serveBootPack } from "../graph/boot.mjs";
import { resolveCachePolicy } from "../graph/cache-policy.mjs";
import { bootReader, prepareBootRelease } from "../src/release-boot.mjs";
import { key, setup } from "./release-fixture.mjs";

const exclusive = (_,run) => run();

test("offline policy, exact pins and denials survive a native SQLite reopen", async t => {
  const dir = mkdtempSync(join(tmpdir(),"id-boot-"));
  let db;
  t.after(() => {
    db?.close();
    rmSync(dir,{ force:true, recursive:true });
  });
  function reopen() {
    db?.close();
    db = new DatabaseSync(join(dir,"graph.db"));
    db.exec("CREATE TABLE IF NOT EXISTS objects (key TEXT PRIMARY KEY, value BLOB NOT NULL)");
    return {
      get: key => db.prepare("SELECT value FROM objects WHERE key = ?").get(key)?.value,
      set: (key,value) => db.prepare("INSERT OR REPLACE INTO objects VALUES (?,?)").run(key,value),
      delete: key => db.prepare("DELETE FROM objects WHERE key = ?").run(key),
    };
  }
  const result = await scenario(reopen,exclusive);
  t.diagnostic(JSON.stringify(result));
  assert.equal(result.warm,0);
});

test("the same policy and signed packs work with browserObjects and Web Locks",
  { skip: !process.env.CHROME_BIN }, async t => {
    const js = await build({ platform:"browser", format:"esm", bundle:true, write:false,
      external:["node:zlib"], stdin:{ resolveDir:process.cwd(), contents:[
        'export { scenario } from "./test/graph-boot-cache-fixture.mjs";',
        'export { browserObjects } from "./player/graph-read.mjs";',
      ].join("\n") } });
    const browser = await chromium.launch({ executablePath:process.env.CHROME_BIN });
    t.after(()=>browser.close());
    const page = await browser.newPage();
    const errors = [];
    page.on("pageerror",error=>errors.push(String(error)));
    await page.route("**/*",route=>{
      const { origin, pathname } = new URL(route.request().url());
      if (origin !== "https://cache.test") return route.abort();
      if (pathname === "/") return route.fulfill({ contentType:"text/html", body:"<!doctype html>" });
      if (pathname === "/test.mjs") return route.fulfill({ contentType:"text/javascript",
        body:Buffer.from(js.outputFiles[0].contents) });
      return route.abort();
    });
    await page.goto("https://cache.test/");
    const result = await page.evaluate(async () => {
      const { scenario, browserObjects } = await import("./test.mjs");
      return scenario(()=>browserObjects());
    });
    t.diagnostic(JSON.stringify(result));
    assert.equal(result.warm,0);
    assert.deepEqual(errors,[]);
  });

test("a reviewed signed release uses a new approved stage on every opening", async t => {
  const { graph, host, status, wasm, publish, payload, open, demo } = await setup(t,"reviewed",true);
  const keys = await key();
  const signer = { role:"publisher", actor:"release", issued:Date.now(), key:keys.privateKey };
  const trust = { role:signer.role, actor:signer.actor, key:keys.publicKey };
  const read = hash => [...graph.values()].find(row=>row.file.hash===hash)?.bytes;
  const authorize = () => "public";
  const pack = await prepareBootRelease({ host, signer, read, authorize, resolve:id=>graph.get(id)?.file,
    release:{ ...status.packet, bytes:wasm.bytes }, ...payload });
  const server = { ...pack, variant:pack.plan.variant, trust, signer, read, authorize };
  await publish(pack.manifest);
  const objects = new Map(), reports = [];
  const policy = resolveCachePolicy({ user:{ label:"request", settings:{ pin:true } } });
  let account = "reader", cacheIntent = "install";
  const cache = createBootCache({ objects, owner:account, account:()=>account, upstream:"test", policy,
    key:await accountKey(), exclusive, expectedVersion:()=>policy.version,
    deviceBytes:1<<20, status:()=>"current", allowPin:()=>true });
  const openBoot = bootReader(()=>({ plan:pack.plan, trust, cache, cacheIntent, store:new Map(),
    authorize, request:ids=>serveBootPack(ids,server) }), row=>reports.push(row));
  status.allowed = false;
  const cold = await open({}, { openBoot });
  assert.ok((await cold.checkDemo(demo.id)).summary.replayed);
  cacheIntent = "open";
  const warm = await open({}, { openBoot });
  assert.deepEqual(reports.map(row=>[row.requests,row.cacheHits]),[[1,0],[0,2]]);
  assert.ok((await warm.run({ actions:[{ op:"view" }] })).ok);
  account = "different";
  await assert.rejects(warm.checkDemo(demo.id),/demo-unavailable/);
  await assert.rejects(warm.run(),/release-unavailable/);
  await assert.rejects(open({}, { openBoot }),/release-unavailable/);
});
