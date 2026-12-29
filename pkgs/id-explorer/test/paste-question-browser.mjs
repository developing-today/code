import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
const origin="https://id.test";
const mime={html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json",svg:"image/svg+xml"};
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({viewport:{width:390,height:800},hasTouch:true,serviceWorkers:"block"});
  page.setDefaultTimeout(16000);
  await page.route("**/*",async route=>{
    const req=route.request(),u=new URL(req.url());
    if(req.method()!=="GET"||u.origin!==origin||!u.pathname.startsWith("/try/"))return route.abort();
    const file="built"+u.pathname+(u.pathname.endsWith("/")?"index.html":"");
    const type=mime[file.split(".").at(-1)];
    if(!type)return route.abort();
    try{await route.fulfill({body:await readFile(file),contentType:type});}
    catch(error){if(error.code!=="ENOENT")throw error;await route.abort();}
  });
  await page.goto(origin+"/try/player/?app=pastebin");
  await page.waitForSelector('body[data-state="ready"]');
  const rec=async()=>JSON.parse(await page.locator("#records").textContent()).challenge;
  const submit=async value=>{
    const command=page.locator("#command");
    if(!await command.isVisible() && await page.locator("#cabinet-tools").isVisible())await page.locator("#cabinet-tools").click();
    await command.fill(value);
    await page.locator("#line").getByRole("button",{name:"Send",exact:true}).click();
  };
  const question=page.locator(".sem-card").filter({has:page.getByRole("heading",{name:"Current question",exact:true})});
  await submit("challenge");
  await question.waitFor();
  assert.match(await question.textContent(),/Round 1\/6:.*How many bits is that/);
  await submit("hint");
  assert.match(await question.textContent(),/Round 1\/6/);
  await submit("help");
  assert.match(await question.textContent(),/Round 1\/6/);
  await submit("answer 12");
  assert.match(await question.textContent(),/Round 1\/6/);
  assert.equal((await rec()).tries,2);
  await submit("answer 16");
  assert.equal(await question.count(),0);
  await submit("next");
  await question.waitFor();
  assert.match(await question.textContent(),/Round 2\/6:.*How many hex digits/);
  const before=await rec();
  assert.deepEqual([before.round,before.score,before.lives,before.tries],[2,150,3,3]);
  await page.waitForFunction(()=>Object.entries(localStorage).some(([key,value])=>{
    if(!key.startsWith("id-activity/v1/pastebin"))return false;
    try { return JSON.parse(JSON.parse(value).state).challenge?.round===2; } catch { return false; }
  }));
  await page.reload();
  await page.waitForSelector('body[data-state="ready"]');
  await question.waitFor();
  assert.match(await question.textContent(),/Round 2\/6:.*How many hex digits/);
  assert.deepEqual(await rec(),before);
  await submit("answer 64");
  assert.ok((await rec()).score>before.score);
  assert.equal(await question.count(),0);
  console.log("PASTEBIN_QUESTION_RESTORE_OK");
} finally { await browser.close(); }
