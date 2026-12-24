// Usage: node --experimental-transform-types tables/test/browser.mjs (no arguments).
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {chromium} from "playwright-core";
import {starterResponse} from "../../src/starter.ts";

if (process.argv.length !== 2) throw new Error("Usage: node --experimental-transform-types tables/test/browser.mjs");
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
const base = "https://id.test/try/tables/";
const types = new Map([["","text/html"],["app.mjs","text/javascript"],["table.mjs","text/javascript"],["workshop.css","text/css"]]);
try {
  for (const width of [360,1200]) {
    const page = await browser.newPage({viewport:{width,height:820},hasTouch:true});
    page.setDefaultTimeout(8000);
    const errors = [];
    page.on("pageerror",e=>errors.push(e.message));
    await page.route("**/*", async route=>{
      const req = route.request();
      const file = req.url().slice(base.length);
      if (!req.url().startsWith(base) || req.method() !== "GET" || !types.has(file)) {
        errors.push("Unexpected network access");
        return route.abort();
      }
      const res = await starterResponse(new Request(req.url()),{fetch:async()=>{
        const data = await readFile(new URL("../"+(file || "index.html"),import.meta.url));
        return new Response(data,{headers:{"content-type":types.get(file)}});
      }});
      await route.fulfill({status:res.status,headers:Object.fromEntries(res.headers),body:Buffer.from(await res.arrayBuffer())});
    });
    const save = async type=>{
      const [file] = await Promise.all([page.waitForEvent("download"),page.tap("#"+type)]);
      assert.equal(file.suggestedFilename(),"table."+type);
      return readFile(await file.path(),"utf8");
    };
    const fit = async()=>assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    const upload = async buffer=>{
      await page.setInputFiles("#file",{name:"entries.tsv",mimeType:"text/tab-separated-values",buffer});
      await page.tap("#apply");
    };
    await page.goto(base);
    await page.waitForSelector("#workshop table tbody tr");
    await fit();
    // Oracle: the pantry sample has three results including one exact duplicate.
    await page.fill("#find","PANTRY");
    await page.tap("#dedup");
    assert.equal(await page.locator("tbody tr").count(),2);
    assert.match(await page.innerText("#summary"),/1 duplicate/);
    await page.tap("#chooser summary");
    await page.tap("#none");
    assert.ok(await page.isDisabled("#csv") && await page.isDisabled("#json"));
    await page.locator("#columns input").first().tap();
    assert.equal(await page.locator("tbody tr").count(),0); // Pantry is in a hidden column.
    await page.fill("#find","");
    assert.deepEqual(JSON.parse(await save("json")).map(row=>Object.keys(row)),Array(5).fill(["Item"]));
    await fit();

    // Oracle: remove the third column, so the first two records become identical.
    const body = 'Item\tCode\tShelf\n"Rice,\nred"\t007\tL\n"Rice,\nred"\t007\tM\n<img src=x>\t=1+2\tA';
    await upload(Buffer.from(body));
    await page.locator("#workshop").waitFor();
    assert.equal(await page.locator("tbody img").count(),0);
    await page.tap("#chooser summary");
    await page.locator("#columns input").last().tap();
    await page.tap("#dedup");
    assert.deepEqual(JSON.parse(await save("json")),[
      {Item:"Rice,\nred",Code:"007"},{Item:"<img src=x>",Code:"=1+2"},
    ]);
    assert.equal(await save("csv"),'\uFEFF"Item","Code"\r\n"Rice,\nred","007"\r\n"<img src=x>","\'=1+2"\r\n');
    await fit();

    // Invalid files cannot silently replace the previous successful selection.
    for (const bad of [Buffer.from([255]),Buffer.alloc(2*1024*1024+1),Buffer.from('a,b\n"x')]) {
      await upload(bad);
      await page.locator("#error").waitFor();
      assert.equal(await page.isVisible("#workshop"),false);
      await page.tap("#cancel");
      assert.equal(await page.locator("tbody tr").count(),2);
    }
    // Formula-safe export must never collapse distinct original headings.
    await upload(Buffer.from("=name,'=name\nleft,right"));
    await page.locator("#csv-note").waitFor();
    assert.match(await page.innerText("#csv-note"),/Download JSON/);
    assert.ok(await page.isDisabled("#csv"));
    assert.deepEqual(JSON.parse(await save("json")),[{"=name":"left","'=name":"right"}]);
    await page.tap("#chooser summary");
    await page.locator("#columns input").last().tap();
    assert.equal(await page.isDisabled("#csv"),false);
    assert.equal(await page.isVisible("#csv-note"),false);
    await upload(Buffer.from("="+"x".repeat(79)+"\nval"));
    await page.locator("#csv-note").waitFor();
    assert.match(await page.innerText("#csv-note"),/80 characters/);
    assert.ok(await page.isDisabled("#csv"));
    assert.equal(await page.isDisabled("#json"),false);
    await page.tap("#paste");
    await page.fill("#text",Array.from({length:27},(_,i)=>"row "+i+";🍊").join("\n"));
    await page.uncheck("#headings");
    await page.tap("#apply");
    await page.tap("#next");
    assert.equal(await page.locator("tbody tr").count(),2);
    assert.equal(JSON.parse(await save("json")).length,27); // Exports include other pages.
    await page.tap("#previous");
    assert.equal(await page.locator("tbody tr").count(),25);
    await fit();
    await page.tap("#clear");
    assert.ok(await page.isVisible("#empty"));
    assert.equal(await page.locator("tbody tr").count(),0);
    await page.tap("#sample");
    assert.equal(await page.locator("tbody tr").count(),6);
    assert.deepEqual(errors,[]);
    console.log("Verified Table Workshop import, filtering, selected exports and recovery at",width);
    await page.close();
  }
} finally {
  await browser.close();
}
