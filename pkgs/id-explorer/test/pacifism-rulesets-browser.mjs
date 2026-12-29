// Real staged Pacifism guest, real league logic, isolated SQLite and Chromium.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { catalogDb } from "./catalog-db.mjs";
import { leagueResponse } from "../src/league.mjs";

const origin="https://id.test";
const path="/try/league/api";
const classic={id:"u-"+"1".repeat(64)};
const safe={id:"u-"+"2".repeat(64)};
const storage=catalogDb();
const requests=[];
const errors=[];
const mime={html:"text/html",css:"text/css",mjs:"text/javascript",json:"application/json",wasm:"application/wasm",svg:"image/svg+xml"};
async function seed(actor,name,ruleset,score) {
  for (const data of [{action:"profile",name,avatar:"owl"},{action:"score",score}]) {
    const body = JSON.stringify(data);
    const response=await leagueResponse(new Request(origin+path+"?game=pacifism&difficulty="+ruleset,{
      method:"POST", headers:{origin,"content-type":"application/json","content-length":String(Buffer.byteLength(body))}, body,
    }),storage,actor,()=>true,{});
    assert.equal(response.status,200,await response.clone().text());
  }
}
await seed(classic,"Classic pilot",21,17);
await seed(safe,"Safe pilot",22,42);
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({hasTouch:true,viewport:{width:390,height:780},serviceWorkers:"block"});
  page.setDefaultTimeout(9000);
  page.on("pageerror",error=>errors.push(error.message));
  await page.route("**/*",async route=>{
    const request=route.request(), url=new URL(request.url());
    if(url.origin!==origin || request.method()!=="GET") return route.abort();
    if(url.pathname===path) {
      requests.push([request.method(),url.searchParams.get("scope"),url.searchParams.get("ruleset")]);
      const response=await leagueResponse(new Request(request.url()),storage,null,()=>true,{});
      return route.fulfill({status:response.status,headers:Object.fromEntries(response.headers),
        body:Buffer.from(await response.arrayBuffer())});
    }
    if(url.pathname==="/try/player/profile") return route.fulfill({json:{id:null}});
    if(!url.pathname.startsWith("/try/") || url.pathname.split("/").includes("..")) return route.abort();
    const file="built"+url.pathname+(url.pathname.endsWith("/")?"index.html":"");
    const type=mime[file.split(".").at(-1)];
    if(!type) return route.abort();
    try {
      let body=await readFile(file);
      if(url.pathname==="/try/player/" && !url.searchParams.has("offline")) {
        body=body.toString().replace("<body",'<body data-league="1"');
      }
      return route.fulfill({body,contentType:type});
    } catch(error) {
      if(error.code!=="ENOENT") throw error;
      return route.abort();
    }
  });
  const host=page.locator("#scorebook");
  const open=async query=>{
    await page.goto(origin+"/try/player/?app=pacifism"+query);
    await page.waitForSelector('body[data-state="ready"] #surface canvas');
    await host.locator(":scope > summary").tap();
  };
  await open("");
  const select=host.getByRole("combobox",{name:"Pacifism leaderboard"});
  assert.equal(await select.inputValue(),"21");
  await host.getByText("Complete a game to save a score.",{exact:true}).waitFor();
  const standings=host.getByRole("button",{name:"Public standings",exact:true});
  await standings.tap();
  await host.getByText("Classic pilot",{exact:true}).waitFor();
  assert.equal(await host.getByText("Safe pilot",{exact:true}).count(),0);
  await host.getByText("Self-reported scores",{exact:true}).waitFor();
  await select.selectOption("22");
  await standings.tap();
  await host.getByText("Safe pilot",{exact:true}).waitFor();
  assert.equal(await host.getByText("Classic pilot",{exact:true}).count(),0);
  await open("&offline=1");
  await host.getByText("Complete a game to save a score.",{exact:true}).waitFor();
  assert.equal(await standings.count(),0);
  assert.deepEqual(requests,[["GET","pacifism","21"],["GET","pacifism","22"]]);
  assert.deepEqual(errors,[]);
  console.log("PACIFISM_PUBLIC_RULESETS_BROWSER_OK");
} finally {
  await browser.close();
  storage.close();
}
