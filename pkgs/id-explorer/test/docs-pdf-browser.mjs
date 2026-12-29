import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { readLocalPdf } from "../player/saves.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

const origin="https://id.test";
const mime={html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json",svg:"image/svg+xml"};
const fixture=await WebWasmApp.instantiate(await readFile("built/try/player/apps/docs-viewer-web.wasm"),1n);
for(const action of ["page 3","search xref","export_pdf"])fixture.update(1,action);
const snapshot=fixture.snapshot();
fixture.restore(snapshot);
assert.equal(fixture.snapshot(),snapshot,"the real guest reopens an exact copy for export");
fixture.update(1,"download_pdf_artifact");
const artifact=fixture.records();
assert.equal(artifact?.format,"id.local-pdf/v1","the real guest produced an explicit artifact response");
assert.equal(typeof artifact.pdf,"string");
assert.ok(readLocalPdf(artifact),"guest PDF satisfies byte count and exact trailer checks");
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({viewport:{width:390,height:800},hasTouch:true,acceptDownloads:true,serviceWorkers:"block"});
  page.setDefaultTimeout(14000);
  await page.route("**/*",async route=>{
    const req=route.request(),u=new URL(req.url());
    if(req.method()!=="GET"||u.origin!==origin||!u.pathname.startsWith("/try/"))return route.abort();
    const file="built"+u.pathname+(u.pathname.endsWith("/")?"index.html":"");
    const type=mime[file.split(".").at(-1)];
    if(!type)return route.abort();
    try{await route.fulfill({body:await readFile(file),contentType:type});}
    catch(error){if(error.code!=="ENOENT")throw error;await route.abort();}
  });
  await page.goto(origin+"/try/player/?app=docs-viewer");
  await page.waitForSelector('body[data-state="ready"]');
  const records=async()=>JSON.parse(await page.locator("#records").textContent());
  const download=page.getByRole("button",{name:"Download PDF",exact:true});
  assert.equal(await download.count(),0);
  const submit=async value=>{
    const command=page.locator("#command");
    if(!await command.isVisible() && await page.locator("#cabinet-tools").isVisible())await page.locator("#cabinet-tools").click();
    await command.fill(value);
    await page.locator("#line").getByRole("button",{name:"Send",exact:true}).click();
  };
  const received=async state=>{
    const event=page.waitForEvent("download",{timeout:5000}).catch(()=>null);
    await download.click();
    const file=await event;
    const feedback=await page.locator("[data-pdf-download] + [role=status]").textContent();
    assert.ok(file,feedback || "No download event or visible failure");
    assert.equal(file.suggestedFilename(),"document.pdf");
    const bytes=await readFile(await file.path());
    assert.equal(bytes.length,state.pdf_bytes);
    const text=new TextDecoder("utf-8",{fatal:true}).decode(bytes);
    assert.equal(readLocalPdf({app_id:"docs-viewer",format:"id.local-pdf/v1",pdf_bytes:bytes.length,pdf:text}),text);
    const start=Number(text.match(/\nstartxref\n(\d+)\n%%EOF/)?.[1]);
    const xref=bytes.subarray(start).toString("utf8").split("\n");
    assert.equal(xref[0],"xref");
    assert.match(xref[1],/^0 [1-9]\d*$/);
    const count=Number(xref[1].split(" ")[1]);
    for(let i=1;i<count;i++){
      assert.match(xref[2+i],/^\d{10} 00000 n $/);
      const offset=Number(xref[2+i].slice(0,10));
      assert.equal(bytes.subarray(offset,offset+String(i).length+6).toString("ascii"),i+" 0 obj");
    }
    assert.deepEqual(await records(),state,"download does not mutate the open guest");
    return text;
  };
  let count=0;
  page.on("download",()=>count++);
  await submit("page 3");
  await submit("search xref");
  await page.getByRole("button",{name:"Export PDF 1.4",exact:true}).click();
  await download.waitFor();
  assert.equal(count,0);
  const state=await records();
  assert.equal(state.page,3);
  assert.equal(state.search_query,"xref");
  assert.equal(Object.hasOwn(state,"pdf"),false);
  const original=await received(state);
  assert.match(original,/ID Multiplatform Architecture Guide/);
  assert.equal(await received(state),original);
  await page.reload();
  await page.waitForSelector('body[data-state="ready"]');
  assert.deepEqual(await records(),state);
  assert.equal(await received(state),original);
  await submit("load # Synthetic Report");
  assert.equal(await download.count(),0);
  await page.getByRole("button",{name:"Export PDF 1.4",exact:true}).click();
  assert.match(await received(await records()),/Synthetic Report/);
  console.log("DOCS_PDF_DOWNLOAD_BROWSER_OK");
} finally { await browser.close(); }
