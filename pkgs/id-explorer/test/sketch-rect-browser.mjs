import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

const origin="https://id.test";
const mime={html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json",svg:"image/svg+xml"};
const expected='<rect id="offset-box" x="50" y="70" width="40" height="30"/>';
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const width of [1200,360]) {
    const page=await browser.newPage({viewport:{width,height:800},hasTouch:width<500,serviceWorkers:"block"});
    page.setDefaultTimeout(12000);
    await page.route("**/*",async route=>{
      const req=route.request(),u=new URL(req.url());
      if(req.method()!=="GET"||u.origin!==origin||!u.pathname.startsWith("/try/"))return route.abort();
      const file="built"+u.pathname+(u.pathname.endsWith("/")?"index.html":"");
      const type=mime[file.split(".").at(-1)];
      if(!type)return route.abort();
      try{await route.fulfill({body:await readFile(file),contentType:type});}
      catch(error){if(error.code!=="ENOENT")throw error;await route.abort();}
    });
    await page.goto(origin+"/try/player/?app=sketch");
    await page.waitForSelector('body[data-state="ready"]');
    const labels=page.locator(".tool-form");
    await labels.waitFor();
    assert.equal(await labels.getByLabel("Width",{exact:true}).count(),0);
    assert.equal(await labels.getByLabel("Height",{exact:true}).count(),0);
    await labels.getByLabel("Name",{exact:true}).fill("offset-box");
    await labels.getByLabel("X position",{exact:true}).fill("50");
    await labels.getByLabel("Y position",{exact:true}).fill("70");
    const submit=labels.locator("form button[type=submit]");
    if(width<500)await submit.tap();
    else await submit.click();
    const preview=page.getByText(expected,{exact:false}).first();
    await preview.waitFor();
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    await preview.waitFor();
    assert.ok((await preview.textContent()).includes(expected));
    console.log("SKETCH_RECT_COORDINATE_FORM_OK",width);
    await page.close();
  }
} finally { await browser.close(); }
