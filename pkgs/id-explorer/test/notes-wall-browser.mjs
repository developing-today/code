import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
const origin = "https://id.test";
const mime={html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json",svg:"image/svg+xml"};
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page = await browser.newPage({acceptDownloads:true,viewport:{width:390,height:800},hasTouch:true,serviceWorkers:"block"});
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
  const start=async()=>{
    await page.goto(origin+"/try/player/?app=notes-wall");
    await page.waitForSelector('body[data-state="ready"]');
  };
  const submit=async value=>{
    const command=page.locator("#command");
    if(!await command.isVisible() && await page.locator("#cabinet-tools").isVisible())await page.locator("#cabinet-tools").click();
    await command.fill(value);
    await page.locator("#line").getByRole("button",{name:"Send",exact:true}).click();
  };
  const exportNotes = page.getByRole("button", {name:"Export notes", exact:true});
  const download = page.getByRole("button", {name:"Download notes.json", exact:true});
  const notes = async () => JSON.parse(await page.locator("#records").textContent()).notes;
  const expected = ['Synthetic café "test"', "Synthetic 雪"];
  await start();
  await exportNotes.click();
  await page.getByText(/No notes to export/).first().waitFor();
  assert.equal(await download.count(), 0);
  for (const note of expected) await submit("add " + note);
  await start();
  assert.deepEqual(await notes(), expected);
  await exportNotes.click();
  const [file] = await Promise.all([page.waitForEvent("download"), download.click()]);
  assert.equal(file.suggestedFilename(), "notes.json");
  assert.deepEqual(await readFile(await file.path()), Buffer.from(JSON.stringify(expected)));
  await page.getByRole("button", {name:"Clear notes", exact:true}).click();
  assert.equal(await download.count(), 0);
  await start();
  assert.deepEqual(await notes(), []);
  console.log("NOTES_WALL_BROWSER_OK");
} finally { await browser.close(); }
