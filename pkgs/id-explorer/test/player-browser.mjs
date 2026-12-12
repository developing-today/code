// Run on Fleet after build-starter.sh, using starter-tools.nix with browser=true.
// Oracle: all packaged Roc apps have one staged module and a real browser view.
// Interactions are checked against the apps' own documented fixture results.
import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

const base = "https://id.test/try/player/";
const dir = "built/try/player";
const catalog = JSON.parse(await readFile(dir+"/catalog.json","utf8"));
const expected = JSON.parse(await readFile("src/packaged.json","utf8")).filter(x=>!x.service);
assert.ok(expected.length);
assert.deepEqual(catalog.map(x=>x.id).sort(), expected.map(x=>x.id).sort());
assert.deepEqual((await readdir(dir+"/apps")).filter(x=>x.endsWith(".wasm")).sort(),
  expected.map(x=>x.id+"-web.wasm").sort());
const assets = {
  async fetch(req) {
    assert.ok(req.url.startsWith(base),req.url);
    const path = new URL(req.url).pathname;
    const file = "built" + (path.endsWith("/") ? path+"index.html" : path);
    const mime = {html:"text/html",mjs:"text/javascript",css:"text/css",wasm:"application/wasm",json:"application/json"};
    return new Response(await readFile(file),{headers:{"content-type":mime[file.split(".").pop()]}});
  },
};

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page = await browser.newPage({viewport:{width:360,height:820}});
  page.setDefaultTimeout(8000);
  const requests = [], errors = [];
  page.on("pageerror",err=>errors.push(err.message));
  await page.route("**/*",async route=>{
    const url = route.request().url();
    try {
      if (url.endsWith(".wasm")) requests.push(url);
      const res = await starterResponse(new Request(url),assets);
      await route.fulfill({status:res.status,headers:Object.fromEntries(res.headers),body:Buffer.from(await res.arrayBuffer())});
    } catch(error) {
      errors.push(url+" · "+error.message);
      await route.abort();
    }
  });
  const records = async()=>JSON.parse(await page.textContent("#records"));
  const command = async text=>{
    await page.fill("#command",text);
    await page.press("#command","Enter");
  };
  async function open(id) {
    requests.length = 0;
    await page.goto(base+"?app="+encodeURIComponent(id));
    await page.waitForSelector("body[data-state]");
    const state = await page.getAttribute("body","data-state");
    assert.equal(state,"ready",id+" · "+await page.textContent("#status"));
    assert.deepEqual(requests,[base+"apps/"+id+"-web.wasm"]);
    assert.equal(await page.textContent("#title"),expected.find(x=>x.id===id).title,id);
    assert.ok(await page.locator("#surface > *").count(),id+" empty surface");
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth),id+" viewport overflow");
    assert.deepEqual(errors,[],id+" browser errors: "+errors.join(", "));
  }
  for (const {id} of expected) {
    await open(id);
    console.log("Ready",id,await page.getAttribute("#surface","data-kind"));
  }
  // Unknown IDs must not trigger any module fetch, including valid-looking names.
  for (const bad of ["unknown-package", "../store/launchpad"]) {
    requests.length = 0;
    await page.goto(base+"?app="+encodeURIComponent(bad));
    await page.waitForSelector('body[data-state="error"]');
    assert.deepEqual(requests,[]);
  }
  await open("tic-tac-toe");
  for (const cell of [0,3,1,4,2]) await page.locator(".ttt-cell").nth(cell).click();
  assert.equal((await records()).winner,"X");
  await open("connect-four");
  await page.click('[data-key="3"]');
  assert.equal((await records()).board[38],"X");
  await page.press("#surface","2");
  assert.equal((await records()).plays,2);

  await open("calc-basic");
  await command("0.1 + 0.2");
  assert.match(await page.textContent("#surface"),/0\.1 \+ 0\.2 = 0\.3/);
  await page.click('[data-action="m+"]');
  assert.match(await page.textContent("#surface"),/Memory: 0\.3/);

  await open("checklist");
  const add = page.locator('form[data-form-id="add_task"]');
  await add.locator('[name="id"]').fill("one");
  await add.locator('[name="text"]').fill("Return library books");
  await add.locator("button").click();
  assert.match(await page.textContent("#surface"),/Return library books/);

  await open("timers");
  await command("start tea 1s");
  await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).rang===1);
  await page.setViewportSize({width:1200,height:900});
  await open("chess");
  await page.selectOption("#seat","2");
  assert.match(await page.textContent("#records"),/"p2"/);
  await open("bricks");
  await page.click("#pause");
  const before = Number((await page.textContent("#surface")).match(/T=(\d+)/)[1]);
  await page.click("#step");
  const after = Number((await page.textContent("#surface")).match(/T=(\d+)/)[1]);
  assert.equal(after,before+1);
  assert.deepEqual(errors,[]);
  console.log("Verified",expected.length,"Roc launches plus touch, keyboard, seat, clock and form input");
} finally {
  await browser.close();
}
