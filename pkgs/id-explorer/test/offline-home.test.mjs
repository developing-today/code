import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "node:http";
import { once } from "node:events";
import { createHash,randomBytes } from "node:crypto";
import { copyFile,mkdtemp,readFile,rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { buildOfflineShell } from "../offline-shell-build.mjs";
import { bootHistory } from "../graph/boot-cache.mjs";
import { offlineInstallation,removeInstallation } from "../src/offline-install.mjs";
import { useOfflineHistory } from "../src/offline-history.mjs";
import { fixture } from "./offline-install-fixture.mjs";
import { owner } from "./release-fixture.mjs";
import { owned } from "./owned-checklist-fixture.mjs";

const exported = async key=>[...new Uint8Array(await crypto.subtle.exportKey("raw",key))];
const adapter = "test/offline-home-adapter.mjs";
const sha256 = data=>createHash("sha256").update(data).digest("hex");

test("encrypted catalog restores exact history without source reads or transfer and obeys withdrawal",async t=>{
  const f = await fixture(t);
  const cache = f.cache(), id = f.record.id;
  const install = await f.install(cache,{ keepHistory:true });
  await install.advance();
  await install.advance();
  const opened = await install.open({ remember:true });
  opened.release.disconnect();
  const snapshot = await bootHistory(cache,id);
  assert.equal(snapshot.plan.id,id);
  assert.equal(snapshot.binding.id,f.binding.id);
  assert.ok(!JSON.stringify(snapshot).includes("privateKey"));
  const cold = useOfflineHistory({ cache:f.cache(),host:{ ...f.host,
    resolve:()=>assert.fail("live name lookup"),read:()=>assert.fail("remote manifest"),
    admission:()=>assert.fail("remote admission") },
    pack:()=>({ trust:f.trust,authorize:()=>"public",request:()=>assert.fail("network") }),
    authorized:plan=>plan.id===id });
  f.state.status = "unavailable";
  const restored = await offlineInstallation(id,cold);
  const ready = await restored.open();
  assert.ok(ready.stale);
  assert.equal(ready.release.binding,opened.release.binding);
  assert.deepEqual((await ready.readLate(f.extra.id,f.late.id)).bytes,f.late.bytes);
  ready.release.disconnect();
  f.state.account = "other";
  await assert.rejects(bootHistory(cache,id),{ code:"forbidden" });
  f.state.account = "user";
  f.state.status = "revoked";
  await assert.rejects(restored.open(),{ code:"revoked" });
  await removeInstallation(cache,f.record);
  await assert.rejects(bootHistory(cache,id),{ code:"offline-incomplete" });
  assert.ok(![...f.objects.keys()].some(key=>key.endsWith(":catalog")));
});

test("the compiler pins four static files and refuses a substituted decoder",async()=>{
  const decoder = Uint8Array.of(0,97,115,109,1,0,0,0);
  await assert.rejects(buildOfflineShell({ adapter,decoder,decoderPin:"0".repeat(64) }),/pinned decoder/);
  const { files,generation } = await buildOfflineShell({ adapter,decoder,decoderPin:sha256(decoder) });
  assert.deepEqual([...files.keys()],["./","home.mjs","worker.mjs","decoder.wasm","sw.mjs"]);
  const text = name=>new TextDecoder().decode(files.get(name).bytes);
  assert.match(text("./"),/Unlock offline apps/);
  assert.ok(!text("home.mjs").includes('new URL("/pack"'));
  assert.ok(text("sw.mjs").includes(generation));
  for (const [name,{ bytes }] of files) if (name!=="sw.mjs")
    assert.ok(text("sw.mjs").includes(sha256(bytes)));
});

test("cold private startup with Chromium restarted and the origin stopped",
  { skip:!process.env.CHROME_BIN || !process.env.ID_OWNED_PLAYER,timeout:120000 },async t=>{
    const { wasm } = await owned();
    const f = await fixture(t,{ bytes:wasm.bytes,actions:[
      { op:"input",text:"add a Milk",participant:1 },{ op:"touch",text:"check a",participant:1 },
    ] });
    const { host,boot,extra,record,binding,status,trust } = f;
    const decoder = await readFile("graph/brotli/target/wasm32-unknown-unknown/release/id_brotli_decoder.wasm");
    const pin = sha256(decoder);
    const { files,generation } = await buildOfflineShell({ adapter,decoder,decoderPin:pin });
    const setup = (await build({ entryPoints:[adapter],write:false,bundle:true,format:"esm",
      platform:"browser",external:["node:zlib"] })).outputFiles[0].contents;
    const data = { record,binding,pin,signed:status.packet.record,signature:[...status.packet.signature],
      manifest:{ ...boot.manifest,bytes:[...boot.manifest.bytes] },plans:[boot.plan,extra.plan] };
    const device = { owner,secret:[...randomBytes(32)],authority:await exported(host.authority),
      issuer:await exported(trust.key),home:host.home,approved:record.id,status:"current",fresh:false };
    const requests = [], errors = [];
    let phase = "online";
    const path = "/private-offline/";
    const server = createServer(async (req,res)=>{
      const url = new URL(req.url,"http://localhost");
      const reply = (code,headers,body)=>{ res.writeHead(code,headers); res.end(body); };
      const privatePage = { "content-type":"text/html","cache-control":"private, no-store" };
      try {
        if (req.url==="/prepare") return reply(200,privatePage,"<title>Prepare</title>");
        if (req.url==="/prepare.mjs") return reply(200,{ ...privatePage,"content-type":"text/javascript" },setup);
        if (url.pathname==="/pack") {
          const id = [boot.id,extra.id][Number(url.searchParams.get("part"))];
          requests.push(id);
          const response = await f.pack(id).request(url.searchParams.getAll("id"));
          return reply(200,Object.fromEntries(response.headers),Buffer.from(await response.arrayBuffer()));
        }
        if (req.url.startsWith(path)) {
          const file = req.url.slice(path.length)||"./";
          const asset = files.get(file);
          if (phase==="broken-update" && file==="sw.mjs") {
            const next = new TextDecoder().decode(asset.bytes).replace(generation,sha256("broken update"));
            return reply(200,asset.headers,next);
          }
          if (file==="decoder.wasm") {
            if (phase==="withdrawn") return reply(410,privatePage,"removed");
            if (phase==="private") return reply(200,{ ...asset.headers,vary:"Cookie" },asset.bytes);
            if (phase==="damaged" || phase==="broken-update") return reply(200,asset.headers,Uint8Array.of(1,2,3));
          }
          if (asset) return reply(200,asset.headers,asset.bytes);
        }
        return reply(404,privatePage,"unavailable");
      } catch (error) { errors.push(error.message); res.destroy(); }
    });
    server.listen(0,"127.0.0.1");
    await once(server,"listening");
    const origin = "http://127.0.0.1:"+server.address().port;
    const home = origin+path;
    const profile = await mkdtemp(join(tmpdir(),"offline-home-"));
    let context;
    async function stop() {
      if (!server.listening) return;
      const closed = once(server,"close");
      server.close();
      server.closeAllConnections();
      await closed;
    }
    t.after(async()=>{
      await context?.close();
      await stop();
      await rm(profile,{ recursive:true,force:true });
    });
    let bridge = device;
    async function launch() {
      context = await chromium.launchPersistentContext(profile,{ executablePath:process.env.CHROME_BIN,
        headless:true,viewport:{ width:390,height:844 },hasTouch:true });
      context.setDefaultTimeout(12000);
      await context.exposeBinding("unlockTestDevice",({ frame,page })=>{
        assert.equal(frame,page.mainFrame());
        assert.ok([origin+"/prepare",home].includes(frame.url()));
        return bridge;
      });
      await context.exposeBinding("testAuthorityStatus",()=>bridge.status);
      const page = context.pages()[0]??await context.newPage();
      page.on("pageerror",error=>errors.push(error.message));
      return page;
    }
    const first = await launch();
    await first.goto(origin+"/prepare");
    await first.evaluate(async data=>(await import("/prepare.mjs")).acquire(data),data);
    assert.deepEqual(requests,[boot.id,extra.id]);
    await first.goto(home);
    await first.waitForFunction(()=>navigator.serviceWorker.controller!==null);
    await first.getByText(/Offline shell installed/).waitFor();
    const staticPaths = await first.evaluate(async()=>{
      const entries = [];
      for (const key of await caches.keys())
        for (const req of await (await caches.open(key)).keys()) entries.push(new URL(req.url).pathname);
      return entries.sort();
    });
    assert.deepEqual(staticPaths,[path,path+"decoder.wasm",path+"home.mjs",path+"worker.mjs"]);
    const fetchStatus = (page,url)=>page.evaluate(url=>fetch(url).then(r=>r.status,()=>0),url);
    assert.equal(await fetchStatus(first,"./?account=other"),404);
    phase = "withdrawn";
    assert.equal(await fetchStatus(first,"./decoder.wasm"),410);
    for (phase of ["private","damaged"]) assert.equal(await fetchStatus(first,"./decoder.wasm"),0);
    phase = "broken-update";
    assert.equal(await first.evaluate(async()=>{
      const registration = await navigator.serviceWorker.ready;
      const result = new Promise(resolve=>registration.addEventListener("updatefound",()=>{
        const candidate = registration.installing;
        candidate.addEventListener("statechange",()=>{
          if (["redundant","installed"].includes(candidate.state)) resolve(candidate.state);
        });
      },{ once:true }));
      await registration.update();
      return Promise.race([result,new Promise(resolve=>setTimeout(()=>resolve("no update"),10000))]);
    }),"redundant");
    assert.deepEqual(await first.evaluate(()=>caches.keys()),["id.offline-shell/v1:"+path+":"+generation]);
    await first.context().close();
    context = null;
    await stop();
    device.status = "unavailable";
    bridge = { ...device,owner:"u-"+"4".repeat(64),secret:[...randomBytes(32)] };
    const cold = await launch();
    const response = await cold.goto(home);
    assert.equal(response.status(),200);
    assert.ok(response.fromServiceWorker());
    const tap = label=>cold.getByRole("button",{ name:label,exact:true }).tap();
    await cold.getByText(/^Locked/).waitFor();
    assert.doesNotMatch(await cold.locator("body").innerText(),/Checklist/);
    await tap("Unlock offline apps");
    await cold.getByText(/No offline copies yet/).waitFor();
    await tap("Lock library");
    bridge = { ...device,fresh:true };
    await tap("Unlock offline apps");
    await tap("Checklist · 1 · Last used");
    await cold.getByText(/Connect to recheck permission/).waitFor();
    assert.equal(await cold.getByRole("button",{ name:"Open offline" }).count(),0);
    await tap("Lock library");
    bridge = device;
    await tap("Unlock offline apps");
    await tap("Checklist · 1 · Last used");
    await tap("Open offline");
    await cold.getByText(/Offline play.*last-known permission/).waitFor();
    await tap("Start app");
    await cold.getByText("Ready",{ exact:true }).waitFor();
    await cold.getByLabel("App command").fill("add a Milk");
    await tap("Send command");
    await cold.getByLabel("App view").filter({ hasText:"Milk" }).waitFor();
    const prior = await cold.getByLabel("App view").elementHandle();
    await context.setOffline(true);
    device.status = "revoked";
    await context.setOffline(false);
    await cold.getByText(/withdrawn. Opening is blocked/).waitFor();
    assert.equal(await prior.textContent(),"");
    assert.equal(await cold.getByLabel("App command").count(),0);
    assert.equal(await cold.getByRole("button",{ name:"Open offline" }).count(),0);
    await tap("Lock library");
    device.status = "unavailable";
    await tap("Unlock offline apps");
    await tap("Checklist · 1 · Last used");
    await cold.getByText(/Connect to recheck permission/).waitFor();
    assert.equal(await cold.getByRole("button",{ name:"Open offline" }).count(),0);
    await tap("Lock library");
    assert.doesNotMatch(await cold.locator("body").innerText(),/Checklist|Milk/);
    // The console has no library credential or network requirement. Its
    // restart closes the old shell and does not automatically unlock it.
    const freshHome = async label => {
      const [response] = await Promise.all([
        cold.waitForResponse(r => r.request().isNavigationRequest() && r.url() === home),
        tap(label),
      ]);
      assert.equal(response.status(),200);
      assert.ok(response.fromServiceWorker());
    };
    await freshHome("Cartridges and notices");
    await cold.waitForSelector('body[data-state="ready"]');
    assert.equal(cold.url(),home);
    assert.equal(await cold.locator("#console-status").getAttribute("data-mode"),"supported");
    assert.equal(await cold.locator("#unlock, #library").count(),0);
    assert.doesNotMatch(await cold.locator("body").innerText(),/Milk/);
    await freshHome("Return to library");
    await cold.getByText(/^Locked/).waitFor();
    assert.doesNotMatch(await cold.locator("body").innerText(),/Checklist|Milk/);
    assert.equal(await fetchStatus(cold,"./?account=other"),0);
    await cold.evaluate(async()=>{
      const cache = await caches.open((await caches.keys())[0]);
      await cache.put("./decoder.wasm",new Response(new Uint8Array([1,2,3]),{
        headers:{ "content-type":"application/wasm" } }));
    });
    assert.equal(await fetchStatus(cold,"./decoder.wasm"),0);
    assert.deepEqual(errors,[]);
    t.diagnostic("Original Chromium process closed, origin stopped, exact app ran and an online event stopped it on withdrawal.");
  });

test("oracle: all release downloads open the embedded console, credits and return path without networking",
  { skip:!process.env.CHROME_BIN || !process.env.ID_OWNED_PLAYER,timeout:120000 }, async t => {
    const dir = await mkdtemp(join(tmpdir(), "staged-machines-"));
    t.after(() => rm(dir, { recursive:true,force:true }));
    const browser = await chromium.launch({ executablePath:process.env.CHROME_BIN });
    t.after(() => browser.close());
    for (const file of ["everyday", "tables", "midway", "cartridges"]) {
      const local = join(dir, file + ".html");
      await copyFile(join(process.env.ID_OWNED_PLAYER, "..", file + ".download"), local);
      const page = await browser.newPage({ offline:true,serviceWorkers:"block" });
      const errors = [];
      page.on("pageerror", error => errors.push(error.message));
      page.on("request", request => {
        if (!request.url().startsWith("file:")) errors.push(request.url());
      });
      page.setDefaultTimeout(12000);
      try {
        await page.goto(pathToFileURL(local).href);
        if (file !== "cartridges") await page.locator("#offline-cartridges").click();
        await page.waitForSelector('body[data-state="ready"]');
        assert.equal(await page.locator("#console-status").getAttribute("data-mode"), "supported");
        await page.locator("#offline-attribution").click();
        await page.locator("#offline-notices[open]").waitFor({ state: "visible" });
        assert.equal(await page.locator("#offline-source").textContent(),
          await readFile(new URL("../platforms/notices/THIRD_PARTY_NOTICES.md", import.meta.url),"utf8"));
        await page.locator("#offline-close").click();
        if (file !== "cartridges") {
          await page.locator("#offline-return").click();
          await page.waitForSelector("#offline-cartridges");
        }
        assert.deepEqual(errors, [], file);
      } finally {
        await page.close();
      }
    }
  });
