import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { contactsVCard } from "../player/saves.mjs";

const origin = "https://id.test";
const a = "k7x9m2p4q8r3s6t1";
const b = "z1y2x3w4v5u6t7s8";
const expected = [
  "BEGIN:VCARD","VERSION:4.0","FN:alice","EMAIL:alice@example.invalid",
  "NOTE:café\\, west\\; a\\\\b","X-ID-KEY:"+a,"X-ID-VERIFIED:true","END:VCARD",
  "BEGIN:VCARD","VERSION:4.0","FN:bob","X-ID-KEY:"+b,"X-ID-VERIFIED:false","END:VCARD",
];
assert.equal(contactsVCard([]),null);
assert.equal(contactsVCard(expected.slice(0,-1)),null);
assert.equal(contactsVCard(expected.map(line=>line.startsWith("NOTE:")?"NOTE:x\r\nFN:y":line)),null);
const full = expected.join("\r\n")+"\r\n";
assert.equal(contactsVCard(expected),full);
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
    await page.goto(origin+"/try/player/?app=contacts");
    await page.waitForSelector('body[data-state="ready"]');
  };
  const submit=async value=>{
    const command=page.locator("#command");
    if(!await command.isVisible() && await page.locator("#cabinet-tools").isVisible())await page.locator("#cabinet-tools").click();
    await command.fill(value);
    await page.locator("#line").getByRole("button",{name:"Send",exact:true}).click();
  };
  const exportAll=page.getByRole("button",{name:"Export all as vCard",exact:true});
  const download=page.getByRole("button",{name:"Download .vcf",exact:true});
  const getCards=async () => JSON.parse(await page.locator("#records").textContent()).contacts;
  const save= async expectedBytes =>{
    const [file]=await Promise.all([page.waitForEvent("download"),download.click()]);
    assert.equal(file.suggestedFilename(),"contacts.vcf");
    assert.deepEqual(await readFile(await file.path()),Buffer.from(expectedBytes));
  };
  let fileCount=0;
  page.on("download",()=>fileCount++);
  await start();
  await exportAll.click();
  await page.getByText(/the book is empty/i).first().waitFor();
  assert.equal(await download.count(),0);
  for(const line of ["add "+a+" alice","email alice alice@example.invalid","note alice café, west; a\\b","verify alice k7x9m2p4","add "+b+" bob"])await submit(line);
  await exportAll.click();
  await download.waitFor();
  assert.equal(fileCount,0);
  assert.equal(await page.locator("#surface .sem-card pre").textContent(),full);
  await save(full);
  await page.getByRole("button",{name:"Export selected contact as vCard",exact:true}).click();
  await save(expected.slice(8).join("\r\n")+"\r\n");
  assert.equal(fileCount,2);
  await page.reload();
  await page.waitForSelector('body[data-state="ready"]');
  assert.equal(await download.count(),0);
  assert.deepEqual((await getCards()).map(x=>[x.petname,x.verified]),[["alice",true],["bob",false]]);
  for (const name of ["alice","bob"]) await submit("remove "+name);
  assert.deepEqual(await getCards(),[]);
  for (const line of expected) {
    if(line==="BEGIN:VCARD") await submit("import");
    await submit(line);
  }
  assert.deepEqual((await getCards()).map(x=>[x.petname,x.verified]),[["alice",false],["bob",false]]);
  await submit("show alice");
  await page.getByText(/café, west; a\\b/).first().waitFor();
  for (const name of ["alice","bob"]) await submit("remove "+name);
  assert.deepEqual(await getCards(),[]);
  console.log("CONTACTS_VCARD_BROWSER_OK");
} finally { await browser.close(); }
