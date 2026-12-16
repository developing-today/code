// Usage: CHROME_BIN="$(command -v chromium)" node test/reach-browser.mjs
// Run from pkgs/id-explorer after staging built/try. Real HTTPS, browser
// contexts, WebSockets, Worker routing, Durable Objects and the Roc guest.
// The DNS rule confines both players to this disposable workerd instance.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { mkdir, readFile } from "node:fs/promises";
import { build } from "esbuild";
import { chromium } from "playwright-core";

const relay=process.argv.length===3 && process.argv[2]==="--relay";
if (!relay && process.argv.length!==2) throw new Error("Usage: node test/reach-browser.mjs [--relay]");
const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const { outputFiles } = await build({
  entryPoints:["src/public.ts"], bundle:true, format:"esm", write:false,
  external:["cloudflare:*","node:*"],
});
const types = {mjs:"text/javascript", html:"text/html", css:"text/css", wasm:"application/wasm"};
async function assets(req) {
  let path = new URL(req.url).pathname;
  if (path.endsWith("/")) path += "index.html";
  if (!/^\/try\/[a-z0-9_\/-]+\.(?:html|mjs|css|wasm)$/.test(path)) return new Response(null,{status:404});
  try {
    return new Response(await readFile("built"+path),{headers:{"content-type":types[path.split(".").at(-1)]}});
  } catch (e) {
    if (e.code === "ENOENT") return new Response(null,{status:404});
    throw e;
  }
}
const options = {
  host:"127.0.0.1", port:0, https:true, cf:{},
  workers:[{
    name:"reach",
    modules:[{type:"ESModule",path:"reach-worker.mjs",contents:outputFiles[0].text}],
    compatibilityDate:"2026-10-01", compatibilityFlags:["nodejs_compat"],
    durableObjects:{STORE:{className:"PublicLaunchpad",useSQLite:true}},
    serviceBindings:{STARTER:assets},
  }],
};
const home = "https://id.test/try/reach/#meet=4,8";
const output = "../../fleet-output";
const errors = [], pages = new Map();
let browser;

async function sailor(name,width,height) {
  const context = await browser.newContext({
    viewport:{width,height}, hasTouch:true, serviceWorkers:"block", ignoreHTTPSErrors:true,
  });
  const page = await context.newPage();
  page.setDefaultTimeout(14000);
  pages.set(name,page);
  const zones = new Set();
  page.on("pageerror", e=>errors.push(name+" "+e.message));
  page.on("response", r=>{
    if (r.url().includes("/try/") && r.status()>=400) errors.push(name+" HTTP "+r.status()+" "+r.url());
  });
  page.on("websocket", ws=>{
    const u = new URL(ws.url());
    if (relay && u.protocol==="wss:" && u.pathname==="/relay") return;
    if (u.origin !== "wss://id.test" || u.pathname !== "/try/reach/ws") {
      errors.push("Unexpected WebSocket "+u.origin+u.pathname);
    }
    ws.on("framereceived", ({payload})=>{
      const frame = JSON.parse(payload);
      if (frame.t === "frame") zones.add(frame.z);
    });
  });
  page.on("console", m=>{
    if (m.type()==="error") console.error(name,m.text().slice(0,260));
  });
  const response=await page.goto(home);
  assert.equal(response.status(),200);
  await at(page,4,8);
  await fits(page);
  assert.equal(zones.size,0,"solo mode must start without a cloud session");
  return {page,zones};
}

async function at(page,x,y) {
  await page.waitForFunction(([x,y])=>{
    const pos=document.querySelector("#position").textContent.match(/\d+/g);
    return pos && Number(pos[0])===x && Number(pos[1])===y;
  },[x,y]);
}
async function read(page,id,n) {
  await page.waitForFunction(([id,n])=>Number(document.getElementById(id).textContent)===n,[id,n]);
}
async function fits(page) {
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1),"horizontal overflow");
}
async function crew(page,open) {
  if ((await page.locator("#crew").evaluate(node=>node.open)) !== open) {
    await page.tap("#crew summary");
  }
  assert.equal(await page.locator("#crew").evaluate(node=>node.open),open);
  await fits(page);
}
async function online(page,hull) {
  await crew(page,true);
  await page.tap('[data-hull="'+hull+'"]');
  assert.equal(await page.getAttribute('[data-hull="'+hull+'"]',"aria-pressed"),"true");
  await page.tap("#cloud");
  await crew(page,false);
}
async function travel(page,x,y) {
  await crew(page,true);
  await page.fill("#x",String(x));
  await page.fill("#y",String(y));
  assert.equal(await page.inputValue("#x"),String(x));
  assert.equal(await page.inputValue("#y"),String(y));
  await page.tap("#travel [type=submit]");
  assert.equal(await page.locator("#position").innerText(),x+", "+y);
  await at(page,x,y);
  await crew(page,false);
}
async function snapshot(page,name) {
  await fits(page);
  await page.evaluate(()=>window.scrollTo(0,0));
  await page.waitForFunction(()=>["sea","chart"].every(id=>{
    const source=document.getElementById(id);
    const sample=document.createElement("canvas");
    sample.width=128; sample.height=96;
    const ctx=sample.getContext("2d");
    ctx.drawImage(source,0,0,128,96);
    return new Set(new Uint32Array(ctx.getImageData(0,0,128,96).data.buffer)).size>5;
  }));
  await page.screenshot({path:output+"/reach-"+name+".png",fullPage:true});
}

// The sector already has its first light. A fresh pilot still needs to
// collect it. Sharing a replay with a second profile never moves that boat.
async function beaconSprint(phone,desktop) {
  const score = await phone.locator("#score").textContent();
  await phone.tap("#sprint");
  await read(phone,"personal",0);
  await fits(phone);
  const chart=phone.locator("#chart"), box=await chart.boundingBox();
  await chart.tap({position:{x:box.width*24.5/64,y:box.height*8.5/64}});
  await read(phone,"personal",2);
  await read(desktop,"lit",2);
  await read(phone,"lit",2);
  await phone.tap("#sprint");
  await at(phone,8,8);
  assert.equal(await phone.locator("#score").textContent(),score);

  await crew(phone,true);
  const [download]=await Promise.all([phone.waitForEvent("download"),phone.tap("#saveRace")]);
  const buffer=await readFile(await download.path());
  const race=JSON.parse(buffer.toString());
  assert.deepEqual(Object.keys(race).sort(),["id","result","runs","seed","tick"]);
  assert.equal(race.id,"reach.sprint.1");
  assert.equal(race.seed,0);
  assert.ok(race.tick>=312 && race.tick<=14400);
  assert.equal(race.result[5],3,"only the two lamps on the first row");
  assert.equal(race.result[6],race.tick);
  await crew(phone,false);

  await crew(desktop,true);
  const load=async (buffer,expected)=>{
    await desktop.setInputFiles("#loadRace",{name:"sprint.json",mimeType:"application/json",buffer});
    await desktop.waitForFunction(text=>document.querySelector("#raceCheck").textContent.includes(text),expected);
  };
  await load(buffer,"Replay matched");
  await crew(desktop,false);
  await desktop.tap("#sprint");
  await desktop.waitForFunction(()=>{
    const seconds=Number.parseFloat(document.querySelector("#remaining").textContent);
    return seconds>0 && seconds<=57;
  });
  await read(desktop,"personal",0);
  await desktop.tap("#sprint");
  await at(desktop,4,8);
  await read(desktop,"score",0);
  await read(desktop,"lit",2);
  await crew(desktop,true);
  await load(Buffer.from(JSON.stringify({...race,result:[]})),"Invalid");
  await crew(desktop,false);
  console.log("Beacon Sprint passed with two profiles, shared lights, isolated ghost, replay download and tamper rejection");
}

async function exercise() {
  const probe=await browser.newPage({ignoreHTTPSErrors:true,viewport:{width:390,height:790},hasTouch:true});
  let sockets=0;
  probe.on("websocket",()=>sockets++);
  probe.on("pageerror",e=>errors.push(e.message));
  await probe.goto(home.split("#")[0]);
  await probe.waitForSelector("#surf[data-mode=ready]");
  await probe.tap("#surfStart");
  await probe.waitForFunction(()=>Number(document.querySelector("#surf").dataset.frame)>25);
  await probe.tap("#surfPause");
  assert.ok(await probe.locator("#surfDialog").isVisible());
  await probe.keyboard.press("Escape");
  await probe.tap('a[href="#rescue"]');
  await probe.waitForSelector("#rescue[data-status=playing]");
  await probe.tap('[data-find="fox"]');
  await read(probe,"rScore",150);
  await fits(probe);
  assert.equal(sockets,0);
  const scenes=await probe.evaluate(async()=>{
    const {showScreens}=await import("../store/showcase.mjs");
    const box=document.createElement("div"), poster=document.createElement("div");
    box.hidden=true;
    box.append(poster);
    document.body.append(box);
    await showScreens({id:"aurora-reach",title:"Aurora Reach"},poster,
      document.createElement("div"),document.createElement("details"));
    const frames=new Set();
    for(let i=0;i<3;i++) {
      frames.add(box.querySelector("canvas").toDataURL());
      box.querySelector('[aria-label="Next screenshot"]').click();
    }
    return frames.size;
  });
  assert.equal(scenes,3);
  await probe.close();
  console.log("Rescue default HTTPS launch, offline pickup and three store screenshots passed");

  const {page:phone,zones:a}=await sailor("mobile",360,820);
  // Oracle: the first four eastward moves sail the tutorial leg exactly
  // on par, earning 100 + a 25 point streak bonus. Reload must keep it.
  for (let x=5;x<=8;x++) {
    await phone.tap('[data-key="d"]');
    await at(phone,x,8);
  }
  await read(phone,"score",125);
  await read(phone,"visits",1);
  await phone.reload();
  await at(phone,8,8);
  await read(phone,"score",125);
  await read(phone,"visits",1);
  assert.equal(a.size,0);
  const {page:desktop,zones:b}=await sailor("desktop",1280,840);
  await read(desktop,"score",0);
  // Both pages explicitly choose the meeting point. Independent contexts
  // cannot communicate via local storage or BroadcastChannel.
  await online(phone,0);
  await online(desktop,1);
  await read(phone,"nearby",1);
  await read(desktop,"nearby",1);
  await at(desktop,4,8);
  await travel(phone,8,8);
  for (const page of [phone,desktop]) {
    await read(page,"nearby",1);
    await read(page,"lit",1);
  }
  assert.ok(a.has(0) && b.has(0),"both sessions receive real sector 0 frames");
  await read(desktop,"visits",0);
  await snapshot(phone,"mobile");
  await snapshot(desktop,"desktop");
  await beaconSprint(phone,desktop);
  // Remove the first player from the old sector before trying a seam. Two
  // neighbors one cell apart must see each other across x=4095 / x=0.
  await travel(phone,4095,72);
  await read(desktop,"nearby",0);
  await travel(desktop,0,72);
  await read(phone,"nearby",1);
  await read(desktop,"nearby",1);
  assert.ok(a.has(127) && b.has(64),"both edge sectors are live");
  await phone.tap('[data-key="d"]');
  await at(phone,0,72);
  // The chart displays one sector. Tap the middle of local cell (8,8)
  // to sail east to global (8,72). The stationary skipper sees the light.
  const chart=phone.locator("#chart");
  const box=await chart.boundingBox();
  await chart.tap({position:{x:box.width*8.5/64,y:box.height*8.5/64}});
  await at(phone,8,72);
  for (const page of [phone,desktop]) {
    await read(page,"lit",1);
    await read(page,"nearby",1);
    await fits(page);
  }
  await crew(phone,true);
  await phone.tap("#offline");
  await read(desktop,"nearby",0);
  assert.deepEqual(errors,[]);
  console.log("Aurora Reach HTTPS workerd + Chromium OK: solo save, two isolated players, shared lights, world wrap, chart navigation, departure");
  if (relay) {
    // These are the same two pages after leaving the shared ocean. The
    // invite stays in memory and must never appear in a log or screenshot.
    await crew(desktop,true);
    await desktop.tap("#offline");
    await phone.tap("#host");
    await phone.waitForFunction(()=>!document.querySelector("#copy").disabled,null,{timeout:50000});
    const url=await phone.inputValue("#link");
    assert.ok(url.startsWith("https://id.test/try/reach/#meet="));
    await desktop.fill("#invite",url);
    await desktop.tap("#join");
    await at(desktop,8,72);
    await crew(phone,false);
    await crew(desktop,false);
    await read(desktop,"nearby",1);
    await read(phone,"nearby",1);
    await travel(desktop,24,72);
    await read(phone,"lit",2);
    await read(desktop,"lit",2);
    assert.deepEqual(errors,[]);
    console.log("Aurora Reach Iroh UI passed: host, join at coordinates, peers visible and beacon shared");
  }
}

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
try {
  const {port}=await mf.ready;
  await mkdir(output,{recursive:true});
  browser=await chromium.launch({
    executablePath:process.env.CHROME_BIN,
    args:["--no-proxy-server","--host-resolver-rules=MAP id.test 127.0.0.1:"+port+(relay ? "" : ", MAP * ~NOTFOUND")],
  });
  await exercise();
} catch (err) {
  for (const [name,page] of pages) {
    await page.evaluate(()=>{ document.querySelector("#crew").open=false; }).catch(()=>{});
    console.error(name,errors,await page.locator("body").innerText().catch(()=>"Unavailable"));
    await page.screenshot({path:output+"/reach-"+name+"-failure.png",fullPage:true}).catch(()=>{});
  }
  throw err;
} finally {
  await browser?.close();
  await mf.dispose();
}
