// Real staged Player and Chromium; League responses are synthetic and private to the fixture.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({hasTouch:true,serviceWorkers:"block",viewport:{width:360,height:756}});
  page.setDefaultTimeout(10000);
  const requests=[], errors=[];
  page.on("pageerror",error=>errors.push(error.message));
  await page.route("**/*",async route=>{
    const request=route.request(), url=new URL(request.url());
    if (url.origin!=="https://id.test" || !url.pathname.startsWith("/try/")) return route.abort();
    if (url.pathname==="/try/league/api") {
      const params=url.searchParams;
      const scope=params.get("scope"), ruleset=params.get("ruleset");
      requests.push([request.method(),scope,ruleset,params.get("cohort")]);
      if (request.method()!=="GET" || !scope) return route.fulfill({status:400,json:{}});
      const safe=ruleset==="22";
      return route.fulfill({json:{
        format:"id.leaderboard/v1",scope,...(ruleset ? {ruleset:Number(ruleset)} : {}),
        viewer:null,rows:[],
        selfReportedRows:[{playerId:"u-"+"5".repeat(64),displayName:safe?"Safe pilot":"Classic pilot",
          score:safe?42:17,rank:1,trust:"self_reported",source:"legacy-do"}],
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
    await host.locator(":scope > summary").tap();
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
  assert.deepEqual(requests,[["GET","pacifism","22","all"],["GET","pacifism","21","all"]]);
  for (const id of ["asteroids","space-invaders","trio-drop","bricks","yacht"]) {
    await page.goto("https://id.test/try/player/?app="+id);
    await page.waitForSelector('body[data-state="ready"]');
    await host.locator(":scope > summary").tap();
    console.log("Checking solo scorebook:",id);
    await host.getByText(/^My scores ·/).waitFor();
    assert.equal(await host.getByRole("combobox",{name:/^Seat [1-4] player$/}).count(),0,id);
    const before=requests.length;
    if (id==="trio-drop") {
      // Drive the actual game to a loss. Consecutive drops in one column
      // eventually block the spawn area, regardless of the seed.
      for (let i=0;i<24;i++) {
        await page.locator('#keys [data-key="x"]').tap();
        if (JSON.parse(await page.textContent("#records")).phase==="over") break;
      }
      assert.equal(JSON.parse(await page.textContent("#records")).phase,"over");
      await host.getByText(/^My scores ·/).tap();
      const history=host.getByRole("combobox",{name:"Personal score history"});
      const historyPanel=host.locator("details").filter({has:page.getByRole("combobox",{name:"Personal score history"})});
      await history.waitFor();
      const rows=historyPanel.locator("strong");
      await rows.first().waitFor();
      assert.equal(await rows.count(),1);
      await history.selectOption("top");
      assert.equal(await rows.count(),1);
      await host.getByText(/^My scores ·/).tap();
    }
    assert.equal(requests.length,before);
    await host.getByRole("button",{name:"Public standings",exact:true}).tap();
    await host.getByText("Classic pilot",{exact:true}).waitFor();
    assert.deepEqual(requests.slice(before),[["GET",id,null,"all"]]);
    for (const [name,app] of [["Live chat","irc"],["Forum","phpbb"]]) {
      assert.equal(await host.getByRole("link",{name,exact:true}).getAttribute("href"),
        "/try/player/?app="+app+"&room="+id);
    }
    if (id==="trio-drop") {
      // Oracle: restarting a finished guest keeps its exact prior position,
      // even when the new game stays on the start screen without input.
      const finished=JSON.parse(await page.textContent("#records"));
      assert.equal(finished.phase,"over");
      await page.tap("#restart");
      await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).phase==="play");
      assert.equal(JSON.parse(await page.textContent("#records")).score,0);
      const panel=page.locator("#autosave");
      if (!await panel.evaluate(el=>el.open)) await panel.locator("summary").tap();
      page.once("dialog",dialog=>dialog.accept());
      await page.tap("#auto-previous");
      await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).phase==="over");
      assert.deepEqual(JSON.parse(await page.textContent("#records")),finished);
    }
    await page.goto("https://id.test/try/player/?app="+id+"&private=1");
    await page.waitForSelector('body[data-state="ready"]');
    await host.locator(":scope > summary").tap();
    assert.equal(await host.locator("a").count(),0);
    assert.equal(await host.getByRole("button",{name:"Public standings",exact:true}).count(),0);
  }
  assert.deepEqual(errors,[]);
  console.log("Verified solo game services, Pacifism phone board picker, separate public queries, opt-in publishing and offline personal bests");
} finally { await browser.close(); }
