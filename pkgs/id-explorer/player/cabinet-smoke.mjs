// Run from pkgs/id-explorer after staging. A loopback host supplies the real
// generated worker and Midway bundle, with two synthetic account scopes.
import assert from "node:assert/strict";
import {once} from "node:events";
import {createHash} from "node:crypto";
import {createServer} from "node:http";
import {readFile} from "node:fs/promises";
import {extname,resolve} from "node:path";
import {chromium} from "playwright-core";

const dir=resolve(process.env.MIDWAY_STAGE||"built","try");
// Optional migration run. Use the prior release's real worker and complete
// collection, then install this checkout's worker without clearing storage.
const prior=process.env.MIDWAY_PREVIOUS_STAGE && resolve(process.env.MIDWAY_PREVIOUS_STAGE,"try");
let releaseDir=prior||dir;
const path="/try/midway.download";
const cacheName="id-player-midway-v1";
const types={".js":"text/javascript",".mjs":"text/javascript",".wasm":"application/wasm",
  ".json":"application/json",".css":"text/css",".html":"text/html",".download":"application/octet-stream"};
const owners={a:"u-"+"a".repeat(64),b:"u-"+"b".repeat(64)};
let broken=false,offline=false,downloads=0,leaked=false;
const server=createServer(async(req,res)=>{
  if(offline)return req.socket.destroy();
  const url=new URL(req.url,"http://localhost"),key=url.pathname;
  res.setHeader("Cache-Control","no-store");
  // Match the account-specific HTML annotation in public.ts without using a
  // real session. The cookie is HttpOnly and the offline GET must omit it.
  const owner=owners[req.headers.cookie?.match(/(?:^|; *)fixture=([ab])(?:;|$)/)?.[1]]??null;
  if(req.method==="POST"&&key==="/try/store/save-session"&&owner){
    let data="";
    for await(const chunk of req)data+=chunk;
    if(data==='{"op":"status"}'){
      res.setHeader("Content-Type","application/json");
      res.end(JSON.stringify({account:owner}));return;
    }
  }
  if(req.method!=="GET"||!key.startsWith("/try/")){res.writeHead(404);res.end();return}
  if(key==="/try/super/"){
    res.setHeader("Content-Type","text/html");
    res.end('<iframe width="1024" height="700" src="/try/player/?app=switchback"></iframe>');
    return;
  }
  if(key==="/try/player/profile"){
    res.setHeader("Content-Type","application/json");res.end(JSON.stringify({id:owner}));return;
  }
  if(key===path){
    downloads++;
    leaked ||= !!(req.headers.cookie || req.headers.referer);
    if(broken){res.end("incomplete bundle");return}
  }
  const relative=key==="/try/player/"?"player/index.html":key.slice(5);
  if(relative!=="store/device-id.mjs"&&(!types[extname(relative)]||!/^(?:player\/|community\/|midway\.download$)/.test(relative))){
    res.writeHead(404);res.end();return;
  }
  try {
    const asset=key===path||relative==="player/cabinet-sw.js";
    const bytes=await readFile(resolve(asset?releaseDir:dir,relative));
    res.setHeader("Content-Type",types[extname(relative)]);
    res.setHeader("Content-Security-Policy","default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; frame-ancestors 'self'");
    if(key==="/try/player/"&&owner){
      res.setHeader("Cache-Control","private, no-store");
      res.end(bytes.toString().replace("<body>",'<body data-launchpad data-private-saves="'+owner+'">'));
    }else res.end(bytes);
  } catch {res.writeHead(404);res.end()}
});
let browser;
try {
  await Promise.all(["player/cabinet-sw.js","midway.download"].map(p=>readFile(resolve(dir,p))));
  server.listen(0,"127.0.0.1");
  await once(server,"listening");
  const url="http://127.0.0.1:"+server.address().port;
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN||"/usr/bin/google-chrome"});
  const context=await browser.newContext();
  const signIn=value=>context.addCookies([{name:"fixture",value,url,httpOnly:true}]);
  await signIn("a");
  const page=await context.newPage(),errors=[];
  page.on("pageerror",e=>errors.push(e.name));
  page.on("pageerror",e=>console.log("Fixture exception",e.name,e.message.slice(0,130)))
  page.on("response",r=>{if(r.status()>=400)console.log("Fixture HTTP",r.status(),new URL(r.url()).pathname)})
  page.on("console",m=>{if(m.type()==="error")console.log("Fixture error",m.text().slice(0,150))})
  page.setDefaultTimeout(20000);
  const frame=page.frameLocator("iframe");
  const ready=id=>frame.locator('body[data-state="ready"][data-midway="'+id+'"]').waitFor({state:"attached"});
  const open=(id,suffix="")=>page.locator("iframe").evaluate((f,params)=>{f.src="/try/player/?app="+params},id+suffix);
  const fit=async(width,height)=>{
    await page.locator("iframe").evaluate((f,[w,h])=>{f.width=w;f.height=h},[width,height]);
    await frame.locator("#surface").evaluate(()=>new Promise(resolve=>
      requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))));
    const result=await frame.locator("body").evaluate(body=>{
      const visible=id=>!!document.querySelector(id)?.getClientRects().length;
      const rect=id=>document.querySelector(id).getBoundingClientRect();
      const field=rect("#surface"),pad=rect("#controls");
      const onScreen=selector=>{
        const b=rect(selector);
        return b.left>=0 && b.top>=0 && b.right<=innerWidth+1 && b.bottom<=innerHeight+1 && b.height>=44;
      };
      return {mode:body.dataset.cabinet,
        chrome:["#midway","#player-card","#session-tabs","#autosave","#status","#hint","[data-public-room]"].filter(visible),
        overlap:!(field.bottom<=pad.top || field.right<=pad.left),
        field:field.height>innerHeight*.45 && field.width>innerWidth*.5 && field.bottom<=innerHeight,
        controls:["#cabinet-tools","#pause","#step","#keys button:first-child","#keys button:last-child"].every(onScreen),
        scroll:document.documentElement.scrollHeight>innerHeight+1 || document.documentElement.scrollWidth>innerWidth+1};
    });
    assert.deepEqual(result,{mode:"play",chrome:[],overlap:false,field:true,controls:true,scroll:false});
  };
  const button=name=>frame.getByRole("button",{name,exact:true});
  const checkScope=async owner=>{
    const body=frame.locator("body");
    assert.equal(await body.getAttribute("data-private-saves"),owner);
    if(owner){
      const card=frame.locator('#player-card .player-card[data-account="launchpad"]');
      await card.locator('a[href="/try/community/?id='+owner+'"]').waitFor({state:"attached"});
    }else{
      assert.equal(await body.getAttribute("data-launchpad"),null);
      assert.equal(await frame.locator('[data-account="launchpad"]').count(),0);
    }
  };
  await page.goto(url+"/try/super/");
  await ready("switchback");
  await checkScope(owners.a);
  assert.equal(downloads,0);
  assert.equal(await frame.locator("#cabinet-tools").count(),0);
  await open("bricks","&cabinet=1");
  await ready("bricks");
  await fit(320,490);
  await fit(740,275);
  await fit(390,790);
  assert.equal(await frame.locator("#pause").textContent(),"Start");
  await frame.locator("#pause").click();
  assert.equal(await frame.locator("#pause").textContent(),"Pause");
  await frame.locator("#cabinet-tools").click();
  await button("Back to game").waitFor();
  await button("Keep games offline").waitFor();
  await frame.locator("#replay-panel > summary").click();
  await frame.locator("#replay-load").click();
  await frame.locator('body[data-cabinet="replay"] #replay-banner').waitFor();
  // The banner mounts before isolated verification produces the first frame.
  // Require a rendered view rather than sampling the transient empty surface.
  try{
    await frame.locator("#surface:not(:empty)").waitFor({state:"visible"});
  }catch(error){
    console.error("Replay verification",await frame.locator("#replay-verify-status").textContent());
    throw error;
  }
  assert.equal(await frame.locator("#keys").isVisible(),false);
  await frame.locator("#replay-exit").click();
  await frame.locator('body[data-cabinet="tools"] #cabinet-tools').waitFor();
  assert.equal(downloads,0);
  await button("Back to game").click();
  assert.equal(await frame.locator("#pause").textContent(),"Resume");
  assert.equal(await frame.locator("#surface").evaluate(e=>e===document.activeElement),true);
  await frame.locator("#cabinet-tools").click();
  console.log("PASS: cabinet controls stay in view in portrait and short landscape, options pause and restore focus");
  await page.evaluate(()=>localStorage.setItem("sentinel","private"));
  await button("Keep games offline").click();
  await button("Remove offline games").waitFor();
  assert.equal(downloads,1);
  assert.equal(leaked,false);
  assert.deepEqual(await page.evaluate(()=>caches.keys()),[cacheName]);
  const edition=async root=>createHash("sha256").update(await readFile(resolve(root,"midway.download"))).digest("hex");
  const savedEdition=()=>page.evaluate(async([cacheName,path])=>{
    const response=await caches.match(path,{cacheName});
    const digest=await crypto.subtle.digest("SHA-256",await response.arrayBuffer());
    return Array.from(new Uint8Array(digest),n=>n.toString(16).padStart(2,"0")).join("");
  },[cacheName,path]);
  const previous=await savedEdition();
  assert.equal(previous,await edition(releaseDir));
  if(prior){
    assert.notEqual(previous,await edition(dir),"Provide a distinct earlier release");
    releaseDir=dir;
    await frame.locator("body").evaluate(async()=>{
      const sw=navigator.serviceWorker, registration=await sw.ready;
      const changed=new Promise((resolve,reject)=>{
        const timer=setTimeout(()=>reject(new Error("New cabinet worker did not take control")),15000);
        sw.addEventListener("controllerchange",()=>{clearTimeout(timer);resolve()},{once:true});
      });
      await Promise.all([changed,registration.update()]);
    });
    assert.equal(await savedEdition(),previous);
    assert.equal(downloads,1);
    console.log("PASS: worker upgrade retained the previous collection byte for byte",previous);
  }
  // In single-stage runs, model an older cache with just Bricks in its manifest.
  // A bad release must leave that entry usable without network access.
  if(!prior)await page.evaluate(async([name,key])=>{
    const cache=await caches.open(name), saved=await cache.match(key);
    const headers=new Headers(saved.headers);
    headers.set("X-Games","bricks");
    await cache.put(key,new Response(saved.body,{headers}));
  },[cacheName,path]);
  const cachedGames=()=>page.evaluate(async([cacheName,key])=>
    (await caches.match(key,{cacheName})).headers.get("X-Games").split(","),[cacheName,path]);
  const update=async()=>{
    await button("Update offline games").click();
    await frame.locator("#refresh-games:enabled").waitFor();
  };
  const beforeUpdate=await cachedGames();
  assert.ok(beforeUpdate.includes("bricks"));
  broken=true;
  await update();
  assert.equal(downloads,2);
  assert.deepEqual(await cachedGames(),beforeUpdate);
  assert.equal(await savedEdition(),previous);
  broken=false;
  await signIn("b");
  await open("switchback");
  await ready("switchback");
  await checkScope(owners.b);
  const savedPaths=()=>page.evaluate(async name=>{
    const cache=await caches.open(name);
    return (await cache.keys()).map(r=>new URL(r.url).pathname);
  },cacheName);
  assert.deepEqual(await savedPaths(),[path]);
  offline=true;
  await context.setOffline(true);
  // The original viewer predates the cabinet layout and replay controls.
  await open("bricks",prior?"":"&cabinet=1");
  await ready("bricks");
  if(!prior){
    await frame.locator(".cabinet-offline").waitFor();
    await fit(320,490);
  }
  assert.match(await frame.locator("#status").textContent(),/^\* Offline/);
  await checkScope(null);
  assert.equal(await frame.locator("body").evaluate(()=>{
    try{localStorage.getItem("sentinel");return "readable"}catch(e){return e.name}
  }),"SecurityError");
  assert.equal(await frame.locator("body").evaluate(()=>{
    // Match the game code's open operation. Opaque origins must fail
    // synchronously before any transaction can reach host storage.
    try{indexedDB.open("cabinet-isolation-probe");return "readable"}catch(e){return e.name}
  }),"SecurityError");
  console.log("PASS: two account scopes, anonymous cartridge, denied host local storage and IndexedDB");
  const tick=()=>frame.locator("#surface").evaluate(el=>Number(el.textContent.match(/T=(\d+)/)?.[1]));
  const before=await tick();
  await frame.locator("#step").click();
  assert.equal(await tick(),before+1);
  // Keep the loopback server unavailable while the device reports a link.
  offline=false;
  await context.setOffline(false);
  await open("bricks","&cabinet=1");
  await ready("bricks");
  await checkScope(owners.b);
  await frame.locator("#cabinet-tools").click();
  await update();
  assert.equal(downloads,3);
  assert.equal(await savedEdition(),await edition(dir));
  assert.equal(leaked,false);
  assert.ok((await cachedGames()).includes("switchback"));
  console.log("PASS: corrupt refresh retains playable Bricks, retry updates the collection in place");
  offline=true;
  // Network fetch fails, so the same opaque cached edition must still mark
  // this new run as offline, even before any input has reached the game.
  await context.setOffline(false);
  await open("switchback","&cabinet=1");
  await ready("switchback");
  await checkScope(null);
  assert.equal(await frame.locator("body").evaluate(()=>navigator.onLine),true);
  await frame.locator(".cabinet-offline").waitFor();
  await frame.locator("#cabinet-tools").click();
  await frame.locator("#replay-panel > summary").click();
  await frame.locator("#replay-load").click();
  await frame.locator('#replay-timeline .replay-event span').first().waitFor();
  assert.match(await frame.locator('#replay-timeline .replay-event span').first().textContent(),/\*$/);
  console.log("PASS: offline replay provenance with a network link and unreachable server");
  offline=false;
  await signIn("a");
  await open("switchback");
  await ready("switchback");
  assert.equal(await frame.locator("#cabinet-tools").count(),0);
  await checkScope(owners.a);
  assert.deepEqual(await savedPaths(),[path]);
  await button("Remove offline games").click();
  await button("Keep games offline").waitFor();
  assert.equal(await page.evaluate(n=>caches.has(n),cacheName),false);
  assert.equal(await button("Update offline games").isVisible(),false);
  assert.equal(await page.evaluate(()=>localStorage.getItem("sentinel")),"private");
  assert.deepEqual(errors,[]);
  console.log("PASS: optional anonymous collection, offline Bricks frame, one step, opaque storage, reconnect and remove");
} finally {
  await browser?.close();
  server.closeAllConnections();
  server.close();
}
