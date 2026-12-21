// Run from pkgs/id-explorer after staging. A loopback host supplies the real
// generated worker and Midway bundle, with a synthetic guest HTML annotation.
import assert from "node:assert/strict";
import {once} from "node:events";
import {createServer} from "node:http";
import {readFile} from "node:fs/promises";
import {extname,resolve} from "node:path";
import {chromium} from "playwright-core";

const dir=resolve(process.env.MIDWAY_STAGE||"built","try");
const path="/try/midway.download";
const cacheName="id-player-midway-v1";
const types={".js":"text/javascript",".mjs":"text/javascript",".wasm":"application/wasm",
  ".json":"application/json",".css":"text/css",".html":"text/html",".download":"application/octet-stream"};
let broken=false,offline=false,downloads=0,leaked=false;
const server=createServer(async(req,res)=>{
  if(offline)return req.socket.destroy();
  const url=new URL(req.url,"http://localhost"),key=url.pathname;
  res.setHeader("Cache-Control","no-store");
  if(req.method!=="GET"||!key.startsWith("/try/")){res.writeHead(404);res.end();return}
  if(key==="/try/super/"){
    res.setHeader("Content-Type","text/html");
    res.end('<iframe width="1024" height="700" src="/try/player/?app=switchback"></iframe>');
    return;
  }
  if(key==="/try/player/profile"){
    res.setHeader("Content-Type","application/json");res.end('{"id":null}');return;
  }
  if(key===path){
    downloads++;
    leaked ||= !!(req.headers.cookie || req.headers.referer);
    if(broken){res.end("incomplete bundle");return}
  }
  const relative=key==="/try/player/"?"player/index.html":key.slice(5);
  if(!types[extname(relative)]||!/^(?:player\/|community\/|midway\.download$)/.test(relative)){
    res.writeHead(404);res.end();return;
  }
  try {
    const bytes=await readFile(resolve(dir,relative));
    res.setHeader("Content-Type",types[extname(relative)]);
    res.setHeader("Content-Security-Policy","default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; frame-ancestors 'self'");
    res.end(key==="/try/player/"?bytes.toString().replace("<body>",'<body data-launchpad data-sentinel="account">'):bytes);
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
  await context.addCookies([{name:"dummy",value:"not-a-real-login",url}]);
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
  await page.goto(url+"/try/super/");
  await ready("switchback");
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
  assert.equal(await frame.locator("#surface").isVisible(),true);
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
  // Model an older cache entry with just Bricks in its game manifest.
  // A bad release must leave that entry usable without network access.
  await page.evaluate(async([name,key])=>{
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
  broken=true;
  await update();
  assert.equal(downloads,2);
  assert.deepEqual(await cachedGames(),["bricks"]);
  broken=false;
  offline=true;
  await context.setOffline(true);
  await open("bricks","&cabinet=1");
  await ready("bricks");
  await frame.locator(".cabinet-offline").waitFor();
  await fit(320,490);
  assert.match(await frame.locator("#status").textContent(),/^\* Offline/);
  assert.equal(await frame.locator("body[data-sentinel]").count(),0);
  assert.equal(await frame.locator("body").evaluate(()=>{
    try{localStorage.getItem("sentinel");return "readable"}catch(e){return e.name}
  }),"SecurityError");
  const tick=()=>frame.locator("#surface").evaluate(el=>Number(el.textContent.match(/T=(\d+)/)?.[1]));
  const before=await tick();
  await frame.locator("#step").click();
  assert.equal(await tick(),before+1);
  // Keep the loopback server unavailable while the device reports a link.
  offline=false;
  await context.setOffline(false);
  await open("bricks","&cabinet=1");
  await ready("bricks");
  await frame.locator("#cabinet-tools").click();
  await update();
  assert.equal(downloads,3);
  assert.equal(leaked,false);
  assert.ok((await cachedGames()).includes("switchback"));
  console.log("PASS: corrupt refresh retains playable Bricks, retry updates the collection in place");
  offline=true;
  // Network fetch fails, so the same opaque cached edition must still mark
  // this new run as offline, even before any input has reached the game.
  await context.setOffline(false);
  await open("switchback","&cabinet=1");
  await ready("switchback");
  assert.equal(await frame.locator("body").evaluate(()=>navigator.onLine),true);
  await frame.locator(".cabinet-offline").waitFor();
  await frame.locator("#cabinet-tools").click();
  await frame.locator("#replay-panel > summary").click();
  await frame.locator("#replay-load").click();
  await frame.locator('#replay-timeline .replay-event span').first().waitFor();
  assert.match(await frame.locator('#replay-timeline .replay-event span').first().textContent(),/\*$/);
  console.log("PASS: offline replay provenance with a network link and unreachable server");
  offline=false;
  await open("switchback");
  await ready("switchback");
  assert.equal(await frame.locator("#cabinet-tools").count(),0);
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
