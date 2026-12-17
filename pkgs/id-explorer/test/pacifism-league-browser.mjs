// Real staged Player and Chromium; League responses are synthetic and private to the fixture.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({hasTouch:true,viewport:{width:360,height:756}});
  const requests=[], errors=[];
  page.on("pageerror",error=>errors.push(error.message));
  await page.route("**/*",async route=>{
    const request=route.request(), url=new URL(request.url());
    if (url.origin!=="https://id.test" || !url.pathname.startsWith("/try/")) return route.abort();
    if (url.pathname==="/try/league/api") {
      const params=url.searchParams;
      requests.push([request.method(),params.get("game"),params.get("difficulty")]);
      const safe=params.get("difficulty")==="22";
      return route.fulfill({json:{
        viewer:null,following:[],profile:null,best:null,selfReported:true,
        rows:[{id:"u-"+"5".repeat(64),name:safe?"Safe pilot":"Classic pilot",score:safe?42:17,rank:1,avatar:"owl"}],
      }});
    }
    const path="built"+url.pathname+(url.pathname.endsWith("/")?"index.html":"");
    const formats={html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json"};
    try {
      let body=await readFile(path);
      if (url.pathname==="/try/player/" && !url.searchParams.has("offline"))
        body=body.toString().replace("<body",'<body data-league="1"');
      await route.fulfill({body,contentType:formats[path.split(".").pop()]});
    } catch { await route.abort(); }
  });
  const host=page.locator("#scorebook");
  const open=async query=>{
    await page.goto("https://id.test/try/player/?app=pacifism"+query);
    await page.waitForSelector('body[data-state="ready"] #surface canvas');
    await host.locator("summary").tap();
  };
  await open("");
  const select=host.getByRole("combobox",{name:"Pacifism leaderboard"});
  assert.equal(await select.inputValue(),"21");
  await host.getByText("Complete a game to save a score.",{exact:true}).waitFor();
  await select.selectOption("22");
  await host.getByRole("button",{name:"Public standings",exact:true}).tap();
  await host.getByText("Safe pilot",{exact:true}).waitFor();
  await host.getByText(/Self-reported scores/).waitFor();
  assert.equal(await host.getByText("Classic pilot",{exact:true}).count(),0);
  await select.selectOption("21");
  await host.getByRole("button",{name:"Public standings",exact:true}).tap();
  await host.getByText("Classic pilot",{exact:true}).waitFor();
  assert.equal(await host.getByText("Safe pilot",{exact:true}).count(),0);
  await open("&offline=1");
  await host.getByText("Complete a game to save a score.",{exact:true}).waitFor();
  assert.equal(await host.getByRole("button",{name:"Public standings",exact:true}).count(),0);
  assert.deepEqual(requests,[["GET","pacifism","22"],["GET","pacifism","21"]]);
  assert.deepEqual(errors,[]);
  console.log("Verified Pacifism phone board picker, separate public queries, opt-in publishing and offline personal bests");
} finally { await browser.close(); }
