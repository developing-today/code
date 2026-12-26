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
    if(path==="/try/player/profile")return route.fulfill({json:{id:actor.id,name:"Pilot"}});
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
  await page.goto(origin+"/try/reach/");
  await page.locator('#surf[data-mode="ready"]').waitFor();
  await page.locator('[data-surf-level="'+row.level+'"]').click();
  await page.evaluate(({file,row})=>{
    window.syncEvents=[];
    window.addEventListener("id-sync-state",e=>window.syncEvents.push(e.detail));
    window.dispatchEvent(new CustomEvent("wake-result",{detail:{
      runId:"own",attempt:1,level:row.level,stage:row.stage||3,lap:row.lap,
      status:row.stage===0||row.stage===3?"won":"upgrade",
      stageScore:row.score,stageFrames:row.frames,score:row.score,runFrames:row.frames,
      control:"keyboard",practice:false,replay:file,
    }}));
  },{file,row});
  await page.waitForFunction(()=>window.syncEvents.some(e=>e.state==="synced"));
  await page.locator("#surfBoards").click();
  const button=name=>page.getByRole("button",{name,exact:true});
  await button("Verify & replay").click();
  await page.locator("#surfReplay canvas").waitFor();
  assert.match(await page.locator("#surfReplay").innerText(),/Signature and replay checked/);
  const receipt=JSON.parse(await page.locator("#surfReplay details code").last().textContent());
  assert.deepEqual([receipt.playerId,receipt.score,receipt.frames],[actor.id,row.score,row.frames]);
  assert.equal(posts[0].action,"profile");
  assert.equal(posts[0].name,"Pilot");
  assert.equal("avatar" in posts[0],false);
  assert.equal(posts[1].action,"replay");
  assert.deepEqual(posts[1],{action:"replay",file,control:"keyboard",consent:true});
  await page.keyboard.press("Escape");
  page.once("dialog",dialog=>dialog.accept());
  await button("Remove League profile and all scores").click();
  await page.getByText(/No ranked runs in this category yet/).waitFor();
  assert.equal(posts.at(-1).action,"withdraw");
  const actions=posts.map(p=>p.action);
  assert.equal(actions[0],"profile");
  assert.equal(actions.at(-1),"withdraw");
  assert.ok(actions.slice(1,-1).length>=1 && actions.slice(1,-1).every(a=>a==="replay"));
  assert.deepEqual(errors,[]);
  console.log("Wake full client and League passed auto-profile, auto-upload, signed replay, archived worker and withdrawal",row.score);
} catch(error) {
  console.error(await browser.contexts()[0]?.pages()[0]?.locator("body").innerText());
  throw error;
} finally {db.close();await browser.close();}
