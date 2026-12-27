// Usage after staging a release and running surf-pilot: node test/wake-league-browser.mjs
// Oracle: a real pilot route, isolated League SQL, a throwaway issuer and
// the archived validator. No account or public network participates.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {chromium} from "playwright-core";
import {catalogDb} from "./catalog-db.mjs";
import {leagueResponse} from "../src/league.mjs";
import {runServices} from "../src/run-evidence.mjs";
import {collect} from "../archive-validators.mjs";
import {validatorResponse,validatorsPath} from "../src/validator-archive.mjs";
if(process.argv.length!==2)throw Error("Usage: node test/wake-league-browser.mjs");
const {file,row}=JSON.parse(readFileSync("../../fleet-output/surf-proof.json"));
const actor={id:"u-"+"a".repeat(64)},origin="https://wake.test",revision="2".repeat(40);
const {descriptor,objects}=collect(revision);
objects.set("release/"+revision+".json",Buffer.from(JSON.stringify(descriptor)));
const bucket={get(key) {
  const bytes=objects.get(key.slice("validators-v1-".length).replace("-","/"));
  return bytes && new Response(bytes);
}};
const storage={get:()=>null,transaction:callback=>callback(storage),put(){}};
const module=await WebAssembly.compile(readFileSync("built/try/player/apps/aurora-reach-web.wasm"));
const env={...runServices(storage,null,origin),WAKE_VALIDATOR:{module,revision,buildSha256:file.build}};
const db=catalogDb();
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({viewport:{width:390,height:844}});
  const errors=[],posts=[];
  page.on("pageerror",error=>errors.push(error.message));
  page.setDefaultTimeout(8000);
  page.on("pageerror",e=>console.error("Page error",e.message));
  await page.route("**/*",async route=>{
    const req=route.request(),url=new URL(req.url()),path=url.pathname;
    const send=async response=>route.fulfill({status:response.status,headers:Object.fromEntries(response.headers),
      body:Buffer.from(await response.arrayBuffer())});
    if(url.origin!==origin){errors.push(url.origin);return route.abort();}
    if(path==="/try/league/api") {
      const body=req.postData();
      const headers=await req.allHeaders();
      if(body) {
        posts.push(JSON.parse(body));
        headers["content-length"]=String(Buffer.byteLength(body));
      }
      const response=await leagueResponse(new Request(req.url(),{method:req.method(),body,headers}),db,actor,()=>true,env);
      if(!response.ok)console.error(path,response.status,await response.clone().text());
      return send(response);
    }
    if(path==="/.well-known/id-run-keys.json")return route.fulfill({json:{issuer:origin,keys:[await env.runKey()]}});
    if(path.startsWith(validatorsPath))return send(await validatorResponse(new Request(req.url()),bucket));
    if(path==="/try/reach/")return route.fulfill({contentType:"text/html",
      body:readFileSync("built/try/reach/index.html","utf8").replace("<body ",'<body data-league="1" ')});
    if(/^\/try\/[a-zA-Z0-9._/-]+\.(mjs|css|wasm)$/.test(path) && !path.includes("..")) {
      const contentType=path.endsWith(".mjs")?"text/javascript":path.endsWith(".wasm")?"application/wasm":"text/css";
      return route.fulfill({contentType,body:readFileSync("built"+path)});
    }
    return route.abort();
  });
  // The browser opens a local result made by the steering-only pilot.
  await page.addInitScript(({file,row})=>{
    localStorage.setItem("aurora.wake.records.v1",JSON.stringify([{...row,id:"own/run",posted:1234,control:"keyboard"}]));
    localStorage.setItem("aurora.wake.replays.v1",JSON.stringify([{id:"own",file}]));
  },{file,row});
  await page.goto(origin+"/try/reach/");
  await page.locator('#surf[data-mode="ready"]').waitFor();
  await page.locator('[data-surf-level="'+row.level+'"]').click();
  await page.locator("#surfBoards").click();
  const button=name=>page.getByRole("button",{name,exact:true});
  await button("Review & share replay").click();
  await page.getByLabel("Public League name").fill("Pilot");
  await page.getByRole("checkbox").check();
  assert.deepEqual(posts,[]);
  await button("Publish replay").click();
  await button("Verify & replay").click();
  await page.locator("#surfReplay canvas").waitFor();
  assert.match(await page.locator("#surfReplay").innerText(),/Signature and replay checked/);
  const receipt=JSON.parse(await page.locator("#surfReplay details code").last().textContent());
  assert.deepEqual([receipt.playerId,receipt.score,receipt.frames],[actor.id,row.score,row.frames]);
  assert.deepEqual(posts.map(m=>m.action),["profile","replay"]);
  assert.deepEqual(posts[1],{action:"replay",file,control:"keyboard",consent:true});
  await page.keyboard.press("Escape");
  page.once("dialog",dialog=>dialog.accept());
  await button("Remove League profile and all scores").click();
  await page.getByText(/No published scores/).waitFor();
  assert.deepEqual(posts.map(m=>m.action),["profile","replay","withdraw"]);
  assert.deepEqual(errors,[]);
  console.log("Wake full client and League passed profile, opt-in, signed replay, archived worker and withdrawal",row.score);
} catch(error) {
  console.error(await browser.contexts()[0]?.pages()[0]?.locator("body").innerText());
  throw error;
} finally {db.close();await browser.close();}
