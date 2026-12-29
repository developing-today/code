// Run after build-starter.sh in the Fleet browser environment. This process
// has its own workerd, temporary SQLite and R2 storage, and virtual passkey.
import assert from "node:assert/strict";
if (process.argv.length!==2) throw new Error("Usage: node test/haven-browser.mjs");
import { readFile, copyFile, mkdtemp, writeFile, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { pathToFileURL } from "node:url";
import { createRequire } from "node:module";
import { build } from "esbuild";
import { chromium } from "playwright-core";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const { outputFiles } = await build({
  entryPoints: ["src/public.ts"], format: "esm", bundle: true,
  write: false, external: ["cloudflare:*", "node:*"],
});
const origin = "https://id.test";
const home = origin + "/try/haven/";
const types = {
  html: "text/html", js: "text/javascript", mjs: "text/javascript",
  css: "text/css", wasm: "application/wasm", json: "application/json",
};
async function assets(req) {
  let path = new URL(req.url).pathname;
  if (path.endsWith("/")) path += "index.html";
  if (!path.startsWith("/try/")) return new Response(null, {status: 404});
  const type = types[path.split(".").pop()] ?? "application/octet-stream";
  try {
    return new Response(await readFile((process.env.HAVEN_STAGE || "built") + path), {headers: {"content-type": type}});
  } catch (error) {
    if (error.code === "ENOENT") return new Response(null, {status: 404});
    throw error;
  }
}
const options = {
  host: "127.0.0.1", port: 0, https: true, cf: {},
  workers: [{
    name: "launchpad",
    modules: [{type: "ESModule", path: "public.mjs", contents: outputFiles[0].text}],
    compatibilityDate: "2026-10-01",
    compatibilityFlags: ["nodejs_compat"],

    durableObjects: {STORE: {className: "PublicLaunchpad", useSQLite: true}},
    serviceBindings: {STARTER: assets},
    d1Databases: {GRAPH:"demo-test"},
    r2Buckets: {GRAPH_BLOBS:"public-test", PACKAGES: "launchpad-test-packages"},
  }],
};

// Oracle: the published first route, exact contract totals, then an edit
// after a reload. The game runs against the staged Roc module.
const shots=process.env.STORE_SCREENSHOTS;
async function picture(p,label) {
  if (shots) await p.screenshot({path:shots+"/"+label+".png",fullPage:true});
  assert.ok(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),label+" overflows");
}
async function voyage(page,width) {
  await page.goto(home);
  await page.locator("body[data-ready]").waitFor();
  await picture(page,"home-"+width);
  const move=async (command,n=1)=>{
    for (let i=0;i<n;i++) await page.tap('[data-command="'+command+'"]');
  };
  await move("pet 2");
  await move("buy 0",4);
  assert.equal(await page.innerText("#pack"),"Cargo 4/4");
  await move("fly 1");
  await page.reload();
  await page.locator("#station").filter({hasText:"Ember"}).waitFor();
  assert.equal(await page.innerText("#pack"),"Cargo 4/4");
  await move("sell 0",4);
  assert.equal(await page.innerText("#wallet b"),"48 cr");
  await move("buy 1",4);
  await move("fly 2");
  await move("sell 1",4);
  assert.equal(await page.innerText("#wallet b"),"76 cr");
  assert.match(await page.innerText("#pack"),/0\/5/);
  await picture(page,"halo-"+width);
  await move("buy 2",3);
  await move("fly 0");
  await move("sell 2",3);
  await page.locator("#next").waitFor();
  assert.match(await page.innerText("#coach"),/3500 points/);
  assert.equal(await page.innerText("#wallet b"),"97 cr");
  await page.click("#fly summary");
  const [dl]=await Promise.all([page.waitForEvent("download"),page.click("#download")]);
  await page.click("#next");
  assert.match(await page.innerText("#voyage"),/Voyage 2/i);
  await page.setInputFiles("#file",{name:"bad.json",mimeType:"application/json",buffer:Buffer.from("{}")});
  await page.locator("#storage").filter({hasText:"unchanged"}).waitFor();
  assert.match(await page.innerText("#voyage"),/Voyage 2/i);
  page.once("dialog",d=>d.accept());
  await page.setInputFiles("#file",await dl.path());
  await page.locator("#next").waitFor();
  await page.click("#next");
  await move("buy 0");
  page.once("dialog",d=>d.accept());
  await page.click("#reset");
  assert.match(await page.innerText("#pack"),/0\/4/);
  console.log("Verified first voyage, pet, cargo, recovery, replay and reset",width);
}
async function portable(browser,mf) {
  const files=await mkdtemp(join(tmpdir(),"haven-editions-"));
  const page=await browser.newPage({hasTouch:true,viewport:{width:360,height:840},serviceWorkers:"block"});
  page.setDefaultTimeout(8000);
  const problems=[];
  page.on("pageerror",e=>problems.push(e.message));
  page.on("request",req=>{if(/^https?:/.test(req.url())) problems.push("External request");});
  await page.context().setOffline(true);
  try {
    for(const [app,title] of [["haven","Sky-Courier"],["signal","Signal-Loom"],["crew","Crew-Calls"]]) {
      const res=await mf.dispatchFetch(origin+"/try/"+app+".download");
      const filename="ID-"+title+".html";
      assert.equal(res.status,200);
      assert.equal(res.headers.get("content-disposition"),'attachment; filename="'+filename+'"');
      const local=join(files,filename);
      await writeFile(local,await res.text());
      await page.goto(pathToFileURL(local).href);
      assert.equal(await page.locator("[data-copy]").count(),0);
      if (app==="haven") {
        await page.locator("body[data-ready]").waitFor();
        await page.tap('[data-command="buy 0"]');
        assert.equal(await page.innerText("#wallet b"),"21 cr");
        assert.match(await page.getAttribute("#social","href"),/^https:\/\/id-launchpad\..*\/try\/haven\/\?dock=1$/);
      } else if (app==="signal") {
        for(const i of [5,7,1]) await page.locator(".tile").nth(i).tap();
        await page.tap("#share");
        assert.match(await page.inputValue("#link"),/^https:\/\/id-launchpad\..*board=1$/);
        await page.tap("#next");
        assert.equal(await page.innerText("#number"),"2");
      } else {
        await page.waitForSelector("#times input");
        await page.fill("#title","Game night");
        await page.tap("#create");
        await page.waitForSelector("#invite");
        assert.match(await page.inputValue("#invite"),/^https:\/\/id-launchpad\..*\/try\/crew\/#crew1\./);
      }
      assert.deepEqual(problems,[]);
      if (shots) await copyFile(local,join(shots,filename));
      console.log("Verified offline",title);
    }
  } finally {
    await page.context().close();
    await rm(files,{recursive:true,force:true});
  }
}

async function register(page) {

  const cdp = await page.context().newCDPSession(page);
  await cdp.send("WebAuthn.enable");
  await cdp.send("WebAuthn.addVirtualAuthenticator", {
    options: {
      protocol: "ctap2", transport: "internal",
      hasResidentKey: true, hasUserVerification: true, isUserVerified: true,
      automaticPresenceSimulation: true,
    },
  });
  await page.goto(home+"?dock=7");
  await page.click("#login-dock");
  await page.click("#register");
  await page.locator("#join").waitFor();
  await page.selectOption("#pet","1");
  await page.click("#join");
  await page.locator("#gather0").waitFor();
}
async function change(page,id) {
  const [response]=await Promise.all([
    page.waitForResponse(r=>r.url().includes("/try/haven/api") && r.request().method()==="POST"),
    page.click("#"+id),
  ]);
  const data=await response.json();
  assert.equal(response.status(),200,JSON.stringify(data));
  await page.locator("#status").filter({hasText:"Dock updated."}).waitFor();
  await page.waitForFunction(()=>!document.querySelector("#community").inert);
  return data;
}
async function refresh(page) {
  const [response]=await Promise.all([page.waitForResponse(r=>r.url().includes("/try/haven/api")),page.click("#refresh")]);
  const data=await response.json();
  await page.waitForFunction(()=>!document.querySelector("#status").textContent);
  return data;
}
async function together(a,b,reader) {
  // Oracle: joining creates one berth per signed-in account. Barter
  // conserves units across accounts, escrow and the shared beacon.
  await register(a);
  await a.click("#relay-board");
  for (const i of [5,7,1]) await a.locator(".tile").nth(i).tap();
  await a.click("#post-relay");
  await a.locator("#round").filter({hasText:"Solution posted"}).waitFor();
  await a.click("#home");
  await a.locator("#community li").filter({hasText:"3 turns"}).first().waitFor();
  await change(a,"post");
  await register(b);
  const after=await change(b,"trade1");
  assert.deepEqual(after.me.stock,[2,0,1]);
  const mine=await refresh(a);
  assert.deepEqual(mine.me.stock,[0,2,1]);
  assert.equal(mine.me.offer,null);
  await a.click("#jump-crew");
  assert.match(await a.innerText(":focus"),/Neighbors/i);
  await a.click("#visit2");
  await change(a,"wave");
  await a.selectOption("#greeting","1");
  await change(a,"stamp");
  await refresh(b);
  assert.match(await b.innerText("#greetings"),/Thanks for trading/);
  await change(a,"retract");
  await a.selectOption("#greeting","0");
  await change(a,"stamp");
  await a.selectOption("#gift-good","1");
  await change(a,"gift");
  assert.deepEqual((await refresh(b)).me.stock,[2,1,1]);
  await a.click("#home");
  await change(a,"donate1");
  await change(a,"donate2");
  await a.selectOption("#decor","1");
  await change(a,"decorate");
  await refresh(b);
  await change(b,"donate0");
  await change(b,"donate0");
  await change(b,"donate1");
  const lit=await change(b,"donate2");
  assert.equal(lit.lit,1);
  assert.equal(lit.board,2);
  assert.equal(lit.members[0].turns,null);
  assert.deepEqual(lit.progress,[0,0,0]);
  assert.equal(lit.members[0].decor,1);
  // The signed-in route must preserve the validator. An unchanged refresh
  // must leave focus and all current controls intact.
  const [idle]=await Promise.all([
    b.waitForResponse(r=>r.url().includes("/try/haven/api")),b.click("#refresh"),
  ]);
  assert.equal(idle.status(),304);
  await b.waitForFunction(()=>!document.querySelector("#status").textContent);
  // Both residents can gather from old dock frames after unrelated actions.
  // Neither POST may be replayed and the second still uses its original view.
  const gathered=await change(a,"gather0");
  assert.equal(gathered.me.energy,5);
  assert.equal(gathered.version,lit.version+1);
  const second=await change(b,"gather2");
  assert.equal(second.me.energy,5);
  assert.equal(second.version,gathered.version+1);
  assert.ok(second.reuse && !second.members && !second.events);
  assert.equal(await b.locator("#visit1").count(),1);
  assert.match(await b.innerText("#community"),/Energy 5\/6/);
  const refreshed=await refresh(a);
  assert.ok(refreshed.reuse && !refreshed.members);
  assert.equal(refreshed.version,second.version);
  assert.deepEqual(refreshed.me.stock,gathered.me.stock);
  assert.equal(await a.locator("#visit2").count(),1);
  await picture(b,"dock-desktop");
  await a.reload();
  await a.locator("#community h2").filter({hasText:"Beacon 2"}).waitFor();
  await picture(a,"dock-phone");
  assert.match(await a.getAttribute("#chat","href"),/room=haven-7/);
  assert.match(await a.getAttribute("#planner","href"),/dock=7/);
  await a.selectOption("#number","64");
  await a.locator("#join").waitFor();
  assert.equal(await a.locator("#visit1").count(),0);
  assert.match(await a.getAttribute("#planner","href"),/dock=64/);
  assert.match(await a.getAttribute("#relay-board","href"),/dock=64/);
  const [visitor]=await Promise.all([
    reader.waitForResponse(r=>r.url().includes("/try/haven/api")),reader.goto(home+"?dock=7"),
  ]);
  await reader.locator("#login-dock").waitFor();
  const publicView=await visitor.json();
  assert.equal(publicView.me,null);
  assert.equal(publicView.members.length,2);
  assert.doesNotMatch(JSON.stringify(publicView),/owner|u-[a-f0-9]{64}|stock|energy|seatRevision/);
  await reader.click("#visit2");
  await reader.locator("figcaption strong").filter({hasText:"#2"}).waitFor();
  assert.match(await reader.innerText("#greetings"),/Beautiful cabin/);
  b.once("dialog",d=>d.accept());
  await change(b,"clear-book");
  await refresh(reader);
  assert.equal(await reader.locator("#greetings li").count(),0);
  b.once("dialog",d=>d.accept());
  await change(b,"leave");
  assert.equal((await refresh(reader)).members.length,1);
  console.log("Verified two public identities, visitor reads, trades, gifts, home, beacon, isolation and departure");
}
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
let browser;
try {
  // Real HTTPS requests preserve File bodies and Set-Cookie processing.
  // Trust the local Miniflare certificate only in this disposable context.
  const {port} = await mf.ready;

  browser = await chromium.launch({
    executablePath: process.env.CHROME_BIN,
    args: ["--no-proxy-server", "--host-resolver-rules=MAP id.test 127.0.0.1:" + port + ", MAP * ~NOTFOUND"],
  });

  const pages=[],errors=[];
  for(const width of [360,1200,390]){
    const p=await browser.newPage({ignoreHTTPSErrors:true,serviceWorkers:"block",hasTouch:true,viewport:{width,height:850}});
    p.setDefaultTimeout(15000);
    p.on("pageerror",e=>errors.push(e.message));
    pages.push(p);
  }
  const guest=await mf.dispatchFetch(home+"api?dock=7",{method:"POST",headers:{origin,"content-type":"application/json"},body:"{}"});
  assert.equal(guest.status,401);
  for(const name of ["crew","signal","haven"]) {
    const res=await mf.dispatchFetch(origin+"/try/"+name+"/");
    assert.equal(res.status,200);
    assert.doesNotMatch(await res.text(),/community\/panel/);
  }
  try {
    await voyage(pages[0],360);
    await voyage(pages[1],1200);
    await together(...pages);
    await portable(browser,mf);
    assert.deepEqual(errors,[]);
  } catch(error) {
    console.error(errors);
    for (const p of pages) console.error((await p.locator("body").innerText()).slice(0,900));
    throw error;
  }
} finally {
  await browser?.close();
  await mf.dispose();
}
