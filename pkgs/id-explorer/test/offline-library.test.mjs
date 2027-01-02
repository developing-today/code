// Chromium proof with actual Store and Super entry modules, a private
// SQLite catalog, signed release and catalog-pinned owned Checklist build.
import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { createHash,randomBytes } from "node:crypto";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { fixture } from "./offline-install-fixture.mjs";
import { owner } from "./release-fixture.mjs";
import { owned } from "./owned-checklist-fixture.mjs";
import { createOfflineLibrary } from "../player/isolation/offline-library.mjs";
import { offlinePlan } from "../src/offline-install.mjs";

test("offline controls require a matching active account and reject a guest or withdrawn lifetime",()=>{
  const live = new AbortController();
  const account = ()=>owner;
  const guest = "u-"+"0".repeat(64);
  for (const props of [{ owner:guest,account:()=>guest },{ owner,account:()=>null },
    { owner,account:()=>guest },{ owner,account,signal:AbortSignal.abort() }]) {
    assert.throws(()=>createOfflineLibrary({ signal:live.signal,...props }),/private-account-required/);
  }
});

const browserScript = async options => Buffer.from((await build({ platform:"browser",format:"esm",
  write:false,bundle:true,external:["node:zlib","/try/*"],...options })).outputFiles[0].contents);
const exportKey = async key=>[...new Uint8Array(await crypto.subtle.exportKey("raw",key))];

test("pin a published app in Store, reopen offline from Super, inspect and remove only its copy",
  { skip:!process.env.CHROME_BIN || !process.env.ID_OWNED_PLAYER,timeout:120000 },async t=>{
    const { wasm:module } = await owned();
    const f = await fixture(t,{ bytes:module.bytes,actions:[
      { op:"input",text:"add a Milk",participant:1 },{ op:"touch",text:"check a",participant:1 },
    ] });
    const { host,boot,extra,record,binding,status,trust,app,wasm,db } = f;
    const second = await f.publish(boot.manifest,"2");
    const newer = offlinePlan({ ...record,query:{ ...record.query,version:"2",
      pin:{ binding:second.id,target:boot.manifest.id } } });
    const actor = { id:owner };
    const advertise = version=>db.transactionSync(()=>host.catalog.write(actor,{ op:"publish",
      listing:{ namespace:owner,name:"test",version,title:"Checklist",description:"Published test release",
        shards:1,kind:"app",category:"tool",platforms:["Web"],tags:[] },
      filename:"checklist.wasm",sha256:record.variant.buildSha256,bytes:wasm.bytes.slice().buffer }));
    advertise("1");
    const catalog = host.catalog.read(actor);
    assert.ok(catalog.listings.some(row=>row.id===app && row.sha256===record.variant.buildSha256));
    const decoder = await readFile("graph/brotli/target/wasm32-unknown-unknown/release/id_brotli_decoder.wasm");
    const data = {
      owner, binding, second, home:host.home, record, newer, app, secret:[...randomBytes(32)], signed:status.packet.record,
      signature:[...status.packet.signature], manifest:{ ...boot.manifest,bytes:[...boot.manifest.bytes] },
      plans:[boot.plan,extra.plan],issuer:await exportKey(trust.key),admission:await exportKey(host.authority),
      decoderPin:createHash("sha256").update(decoder).digest("hex"),
    };
    const files = new Map([
      ["/worker.mjs",await browserScript({ entryPoints:["player/isolation/worker.mjs"] })],
      ["/private.mjs",await browserScript({ stdin:{ resolveDir:process.cwd(),contents:[
        'export { browserObjects } from "./player/graph-read.mjs";',
        'export { createBootCache } from "./graph/boot-cache.mjs";',
        'export { resolveCachePolicy } from "./graph/cache-policy.mjs";',
        'export { createOfflineLibrary } from "./player/isolation/offline-library.mjs";',
        'export { createBrotliDecoder } from "./graph/brotli-decoder.mjs";',
      ].join("\n") } })],
    ]);
    const browser = await chromium.launch({ executablePath:process.env.CHROME_BIN });
    t.after(()=>browser.close());
    const context = await browser.newContext({ viewport:{ width:390,height:844 },hasTouch:true,serviceWorkers:"block" });
    context.setDefaultTimeout(12000);
    const errors = [], downloads = [];
    context.on("page",page=>page.on("pageerror",error=>errors.push(error.message)));
    await context.routeWebSocket("**/*",socket=>socket.close());
    const late = Promise.withResolvers(), unlock = Promise.withResolvers();
    const held = Promise.withResolvers(), release = Promise.withResolvers();
    let first = true, pauseSet = false, disconnected = false;
    t.after(()=>{ unlock.resolve();release.resolve(); });
    const origin = "https://offline.test";
    await context.route("**/*",async route=>{
      const url = new URL(route.request().url());
      if (url.origin!==origin) return route.abort();
      const path = url.pathname;
      if (path==="/try/store/api") return route.fulfill({ json:host.catalog.read(actor),headers:{"cache-control":"private, no-store"} });
      if (path==="/try/player/profile") return route.fulfill({ json:actor });
      if (files.has(path)) return route.fulfill({ contentType:"text/javascript",body:files.get(path) });
      if (path==="/decoder") return route.fulfill({ contentType:"application/wasm",body:decoder });
      if (path==="/try/store/launchpad.wasm") return route.fulfill({ contentType:"application/wasm",
        body:await readFile(join(process.env.ID_OWNED_PLAYER,"apps/launchpad-web.wasm")) });
      if (path==="/pack") {
        const key = [boot.id,extra.id][Number(url.searchParams.get("part"))];
        downloads.push(key);
        if (disconnected) return route.abort();
        if (first && key===extra.id) {
          first = false;
          late.resolve();
          await unlock.promise;
          return route.abort().catch(()=>{});
        }
        if (pauseSet && key===extra.id) {
          pauseSet = false;
          held.resolve();
          await release.promise;
          return route.abort().catch(()=>{});
        }
        const response = await f.pack(key).request(url.searchParams.getAll("id"));
        return route.fulfill({ headers:Object.fromEntries(response.headers),body:Buffer.from(await response.arrayBuffer()) });
      }
      if (path==="/try/store/" || path==="/try/super/") {
        const html = await readFile(path.slice(5)+"index.html","utf8");
        return route.fulfill({ contentType:"text/html",body:html.replace("<body>","<body data-private-offline>") });
      }
      // Store imports this one public registry. Do not expose other src modules.
      if (path==="/try/src/board-specs.mjs" ||
          /^\/try\/(store|super|player|community|platforms|services)\/[a-z0-9_./-]+\.(mjs|css|svg)$/.test(path)) {
        const source = path==="/try/store/runtime.mjs" || path==="/try/player/midway.mjs" ?
          "../id/examples/roc-web-wasm/web/"+path.split("/").at(-1) : path.slice(5);
        const contentType = path.endsWith(".mjs")?"text/javascript":path.endsWith(".css")?"text/css":"image/svg+xml";
        try { return await route.fulfill({ contentType,body:await readFile(source) }); }
        catch { if (path.endsWith(".mjs")) errors.push("missing "+path); }
      }
      if (path.endsWith(".mjs")) errors.push("unhandled module "+path);
      return route.fulfill({ status:404,body:"unavailable" });
    });

    async function attach(page,surface,missing=false) {
      await page.goto(origin+"/try/"+surface+"/"+(surface==="store"?"?id="+app:""));
      await page.evaluate(async ({ data,surface })=>{
        const { createBootCache,resolveCachePolicy,createOfflineLibrary,browserObjects,createBrotliDecoder } =
          await import("/private.mjs");
        const shell = await import(surface==="store"?"/try/store/store.mjs":"/try/super/main.mjs");
        const { owner,record,newer,binding,second,manifest,plans } = data;
        const bindings = new Map([[binding.id,binding],[second.id,second]]);
        const records = new Map([[record.id,record],[newer.id,newer]]);
        const importKey = raw=>crypto.subtle.importKey("raw",new Uint8Array(raw),"Ed25519",false,["verify"]);
        const key = await crypto.subtle.importKey("raw",new Uint8Array(data.secret),"AES-GCM",false,["encrypt","decrypt"]);
        const decodeBrotli = await createBrotliDecoder(new Uint8Array(await (await fetch("/decoder")).arrayBuffer()),
          data.decoderPin);
        const authority = await importKey(data.admission), issuer = await importKey(data.issuer);
        const active = new AbortController();
        const state = window.testAccount = { active,account:owner,answer:"current",allowed:true };
        const account = ()=>state.account;
        const policy = resolveCachePolicy({ user:{ label:"explicit",settings:{ pin:true,allowStale:true } } });
        const cache = createBootCache({ owner,account,policy,key,objects:browserObjects(),deviceBytes:4<<20,
          upstream:"catalog",signal:active.signal,allowPin:()=>true,
          status:id=>id===record.late[0] ? state.lateAnswer ?? state.answer : state.answer,
          expectedVersion:()=>policy.version });
        const host = {
          authority,home:data.home,releaseSignal:active.signal,ceiling:()=>"public",status:()=>"active",
          resolve:query=>bindings.get(query.pin.binding),
          current:projection=>bindings.has(projection.binding) && projection.target===manifest.id && state.account===owner,
          catalog:{ published:()=>state.account===owner,watchPublication:()=>()=>{} },
          budget:{ timeMs:15000,source:"offline-test" },createWorker:()=>new Worker("/worker.mjs",{ type:"module" }),
          admission:()=>({ record:data.signed,signature:new Uint8Array(data.signature) }),
          read:id=>id===manifest.id?{ file:manifest.file,bytes:new Uint8Array(manifest.bytes) }:null,
        };
        const library = createOfflineLibrary({
          owner,account,cache,host,signal:active.signal,setLimit:8,
          selection:kind=>{
            const ids = kind==="complete"?[record.id,newer.id]:[kind==="recommended"?newer.id:record.id];
            return { kind,scope:"Checklist versions",count:ids.length,ids };
          },
          forListing:item=>item.id===data.app ? (item.version==="2" ? newer.id : record.id) : null,
          lookup:id=>{
            if (data.missing) return null;
            const row = records.has(id) ? { ...records.get(id),title:"Checklist" } : null;
            if (id!==newer.id || !state.hold) return row;
            return new Promise(resolve=>{ state.release=()=>{ state.hold=false; resolve(row); }; });
          },
          authorized:plan=>state.allowed && records.has(plan.id) && account()===owner,
          pack:id=>{
            const part = [record.boot,...record.late].indexOf(id);
            return { plan:plans[part],decodeBrotli,authorize:()=>"public",
              trust:{ actor:"release",role:"publisher",key:issuer },
              request(ids,signal) {
                const url = new URL("/pack",location.href);
                url.searchParams.set("part",part);
                for (const id of ids) url.searchParams.append("id",id);
                return fetch(url,{ signal,credentials:"omit",redirect:"error" });
              } };
          },
        });
        state.sync = library.syncState;
        const connect = surface==="store" ? shell.attachOfflineStore : shell.attachOfflineSuper;
        document.body.removeAttribute("data-private-offline");
        let refused = false;
        try { connect(library); } catch { refused = true; }
        if (!refused) throw Error("accepted unmarked host");
        document.body.setAttribute("data-private-offline","");
        connect(library);
      },{ data:{ ...data,missing },surface });
    }
    const store = await context.newPage();
    const superPage = await context.newPage();
    t.after(async ()=>{
      if (errors.length) t.diagnostic(JSON.stringify(errors.slice(0,6)));
    });
    const tap = (page,name)=>page.getByRole("button",{ name,exact:true }).tap();
    await attach(store,"store");
    const card = store.getByRole("region",{ name:"Offline copy" });
    await card.getByRole("button",{ name:"Keep offline" }).waitFor();
    assert.match(await card.innerText(),/bytes total.*0 of 2 packs pinned/);
    assert.ok(await card.evaluate(node=>node.scrollWidth<=node.clientWidth));
    assert.equal(await card.getByRole("button",{ name:"Open offline" }).count(),0);
    await card.getByRole("button",{ name:"Keep offline" }).evaluate(node=>node.click());
    assert.deepEqual(downloads,[]);
    await tap(store,"Keep offline");
    const requested = gate=>Promise.race([gate.promise,new Promise((_,reject)=>{
      const timer = setTimeout(()=>reject(Error("late pack not requested")),12000);
      timer.unref();
    })]);
    await requested(late);
    await tap(store,"Pause download");
    unlock.resolve();
    await tap(store,"Inspect storage");
    await card.getByText(/Additional required files are missing/).waitFor();
    assert.equal(await card.getByRole("button",{ name:"Open offline" }).count(),0);
    // A second signed-in shell has lost the catalog while Store can
    // still resume this download. No app details belong on the fallback.
    const orphan = await context.newPage();
    await attach(orphan,"super",true);
    await orphan.locator("#menu").tap();
    await tap(orphan,"Offline apps");
    await tap(orphan,"Remove incomplete download");
    await tap(orphan,"Cancel");
    await tap(orphan,"Remove incomplete download");
    await tap(store,"Resume download");
    await card.getByText("Ready offline.",{ exact:true }).waitFor();
    await tap(orphan,"Remove this download");
    await orphan.getByText(/Storage changed or is unavailable/).waitFor();
    await orphan.close();
    assert.deepEqual(downloads,[boot.id,extra.id,extra.id]);
    await tap(store,"Inspect storage");
    await card.getByText("Ready offline.",{ exact:true }).waitFor();
    await store.close();

    await attach(superPage,"super");
    await superPage.locator("#menu").tap();
    await tap(superPage,"Offline apps");
    await tap(superPage,"Checklist · 1");
    await superPage.getByText("Ready offline.",{ exact:true }).waitFor();
    disconnected = true;
    await context.setOffline(true);
    await superPage.evaluate(()=>{ window.testAccount.answer="unavailable"; });
    await tap(superPage,"Open offline");
    await superPage.getByText(/Offline play.*last-known permission/).waitFor();
    await tap(superPage,"Start app");
    await superPage.getByText("Ready",{ exact:true }).waitFor();
    await superPage.getByLabel("App command").fill("add a Milk");
    await tap(superPage,"Send command");
    await superPage.getByLabel("App view").filter({ hasText:"Milk" }).waitFor();
    await superPage.evaluate(()=>testAccount.sync({ state:"unresolved" }));
    await superPage.getByText(/progress needs review/).waitFor();
    const oldView = await superPage.getByLabel("App view").elementHandle();
    await superPage.evaluate(()=>{ testAccount.account=null; testAccount.active.abort(); });
    assert.equal(await oldView.textContent(),"");
    assert.equal(await superPage.getByLabel("App command").count(),0);
    assert.equal(await superPage.getByText(/progress needs review/).count(),0);
    await context.setOffline(false);
    await attach(superPage,"super");
    await superPage.locator("#menu").tap();
    await tap(superPage,"Offline apps");
    await superPage.evaluate(()=>{ testAccount.answer="unavailable"; });
    await tap(superPage,"Checklist · 1 · Last used");
    await tap(superPage,"Remove offline copy");
    await tap(superPage,"Cancel");
    await superPage.getByText(/Ready offline with last-known permission/).waitFor();
    await superPage.evaluate(()=>{ testAccount.answer="revoked"; });
    await tap(superPage,"Open offline");
    await superPage.getByText(/withdrawn. Opening is blocked/).waitFor();
    assert.equal(await superPage.getByLabel("App command").count(),0);
    await superPage.evaluate(()=>{ testAccount.allowed=false; });
    await tap(superPage,"All offline apps");
    await tap(superPage,"Unavailable app");
    await superPage.getByText(/no longer have permission/).waitFor();
    const denied = superPage.getByRole("region",{ name:"Offline copy" });
    assert.doesNotMatch(await denied.innerText(),/Checklist|Version|Build/);
    assert.equal(await denied.getByRole("button",{ name:"Open offline" }).count(),0);
    await tap(superPage,"Remove offline copy");
    await tap(superPage,"Remove this copy");
    await superPage.getByText(/No offline copies yet/).waitFor();
    assert.deepEqual(downloads,[boot.id,extra.id,extra.id]);
    disconnected = false;
    await superPage.evaluate(()=>{ testAccount.answer="current";testAccount.allowed=true; });
    const preview = superPage.getByRole("region",{ name:"Offline set" });
    for (const kind of ["Recommended","Popular","Complete set"]) {
      await tap(superPage,kind);
      await preview.getByRole("button",{ name:"Keep set offline" }).waitFor();
      const text = await preview.innerText();
      assert.match(text,/Checklist versions.*bytes total.*bytes missing/);
      const versions = await preview.getByRole("listitem").allTextContents();
      const expected = kind==="Complete set" ? ["1","2"] : [kind==="Popular" ? "1" : "2"];
      assert.deepEqual(versions,expected.map(v=>"Checklist · "+v+" · Build "+record.variant.buildSha256.slice(0,12)));
      if (kind==="Complete set") assert.match(text,/2 releases.*[1-9][0-9,]* bytes saved by reusing files/);
      assert.ok(await preview.evaluate(node=>node.scrollWidth<=node.clientWidth));
      assert.deepEqual(downloads,[boot.id,extra.id,extra.id]);
      if (kind!=="Complete set") await tap(superPage,"All offline apps");
    }
    pauseSet = true;
    await tap(superPage,"Keep set offline");
    await requested(held);
    await tap(superPage,"Pause set download");
    release.resolve();
    await tap(superPage,"Review set");
    await preview.getByText(/1 of 4 packs pinned/).waitFor();
    await tap(superPage,"Resume set download");
    await superPage.getByText(/Set pinned. Select each app/).waitFor();
    assert.match(await preview.innerText(),/0 bytes missing.*4 of 4 packs pinned/);
    await superPage.evaluate(()=>{ testAccount.hold=true; });
    await tap(superPage,"All offline apps");
    await superPage.waitForFunction(()=>typeof testAccount.release==="function");
    await tap(superPage,"Checklist · 1");
    await superPage.evaluate(()=>testAccount.release());
    await superPage.getByText("Ready offline.",{ exact:true }).waitFor();
    await tap(superPage,"Open offline");
    await superPage.getByText(/Offline play/).waitFor();
    assert.equal(await superPage.getByRole("button",{ name:"Checklist · 2" }).count(),0);
    await tap(superPage,"All offline apps");
    await tap(superPage,"Checklist · 2");
    await superPage.getByText("Ready offline.",{ exact:true }).waitFor();
    await superPage.evaluate(()=>{ testAccount.account=null;testAccount.active.abort(); });
    assert.equal(await superPage.getByRole("region",{ name:"Offline copy" }).count(),0);

    // These two signed releases have identical bytes. Only a deliberate
    // open may move the bookmark. A readiness check must leave it alone.
    advertise("2");
    const returned = await context.newPage();
    await attach(returned,"store");
    const copy = returned.getByRole("region",{ name:"Offline copy" });
    await copy.getByText("Ready offline.",{ exact:true }).waitFor();
    assert.match(await copy.innerText(),/Version 1 · Build/);
    await tap(returned,"View Store version");
    await copy.getByText("Ready offline.",{ exact:true }).waitFor();
    assert.match(await copy.innerText(),/Version 2 · Build/);
    await tap(returned,"View last-used copy");
    await copy.getByText("Ready offline.",{ exact:true }).waitFor();
    assert.match(await copy.innerText(),/Version 1 · Build/);
    await returned.evaluate(()=>{ testAccount.lateAnswer="not-held"; });
    await tap(returned,"Open offline");
    await copy.getByText(/source does not have the required files/).waitFor();
    assert.equal(await copy.getByRole("button",{ name:"Start app" }).count(),0);
    await returned.evaluate(()=>{ testAccount.lateAnswer="current"; });
    await tap(returned,"Inspect storage");
    await tap(returned,"Open offline");
    await tap(returned,"Start app");
    await copy.getByText("Ready",{ exact:true }).waitFor();
    await copy.getByLabel("App command").fill("add b Eggs");
    await tap(returned,"Send command");
    const activeView = await copy.getByLabel("App view").filter({ hasText:"Eggs" }).elementHandle();
    await context.setOffline(true);
    await returned.evaluate(()=>{ testAccount.answer="not-held";testAccount.lateAnswer="revoked"; });
    await context.setOffline(false);
    await copy.getByText(/withdrawn. Opening is blocked/).waitFor();
    assert.equal(await activeView.textContent(),"");
    assert.equal(await copy.getByLabel("App command").count(),0);
    assert.equal(await copy.getByRole("button",{ name:"Open offline" }).count(),0);
    assert.deepEqual(downloads,[boot.id,extra.id,extra.id,boot.id,extra.id,extra.id]);
    assert.deepEqual(errors,[]);
    t.diagnostic("Store pin and resume, Super offline open and command, exact bookmark, withdrawal, removal and scoped sets");
  });
