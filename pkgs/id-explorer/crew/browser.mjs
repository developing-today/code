// Usage: node --experimental-transform-types crew/browser.mjs (no arguments).
// Oracle: two browser profiles in different time zones must vote on the
// same instants. Only the copied codes and links travel between profiles.
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {chromium} from "playwright-core";
import {starterResponse} from "../src/starter.ts";
import {openInvite} from "./model.mjs";

if (process.argv.length!==2) throw new Error("usage: node --experimental-transform-types crew/browser.mjs");
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
const base="https://id.test/try/crew/";
const types=new Map([
  ["","text/html"],["style.css","text/css"],["app.mjs","text/javascript"],["model.mjs","text/javascript"],
]);
const errors=[];
async function device(width,timezoneId) {
  const p=await browser.newPage({viewport:{width,height:810},timezoneId,hasTouch:true});
  p.setDefaultTimeout(9000);
  p.on("pageerror",err=>errors.push(err.message));
  p.on("dialog",dialog=>dialog.accept());
  await p.route("**/*",async route=>{
    const req=route.request();
    const url=new URL(req.url());
    if (req.method()==="GET" && url.href===new URL("../haven/address.mjs",base).href)
      return route.fulfill({contentType:"text/javascript",body:await readFile(new URL("../haven/address.mjs",import.meta.url))});
    const file=url.pathname.slice(new URL(base).pathname.length);
    if (!url.href.startsWith(base)||req.method()!=="GET"||!types.has(file)||req.url().includes("#crew1.")) {
      errors.push("Unexpected request");
      return route.abort();
    }
    const res=await starterResponse(new Request(req.url()),{fetch:async()=>{
      const data=await readFile(new URL("./"+(file || "index.html"),import.meta.url));
      return new Response(data,{headers:{"content-type":types.get(file)}});
    }});
    await route.fulfill({status:res.status,headers:Object.fromEntries(res.headers),body:Buffer.from(await res.arrayBuffer())});
  });
  return p;
}
async function fits(p) {
  assert.ok(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
}
try {
  for (const width of [360,1200]) {
    const host=await device(width,"America/Chicago");
    const guest=await device(width,"Asia/Tokyo");
    await host.goto(base+"?dock=7");
    await host.waitForSelector("#times input");
    assert.equal(await host.inputValue("#dock"),"7");
    await fits(host);
    await host.tap("#add");
    assert.equal(await host.locator("#times input").count(),3);
    await host.tap("#times .slot:last-child button");
    await host.fill("#title","Lantern crew <3");
    await host.tap("#create");
    await host.waitForSelector("#invite");
    const link=await host.inputValue("#invite");
    assert.ok(link.startsWith(base+"#crew1."));
    const call=openInvite(new URL(link).hash);
    assert.equal(call.times.length,2);
    assert.equal(await host.evaluate(()=>localStorage.length),0);
    await guest.goto(link);
    await guest.waitForSelector("#ballot legend");
    assert.equal(await guest.textContent("#event"),"Lantern crew <3");
    assert.equal(await guest.getAttribute("#visit","href"),"/try/haven/?dock=7");
    assert.ok(await guest.isHidden("#organizer"));
    assert.notEqual(await guest.locator("legend").first().textContent(),await host.locator("legend").first().textContent());
    assert.equal(await guest.locator("legend").first().textContent(),await guest.evaluate(time=>
      new Intl.DateTimeFormat(undefined,{weekday:"short",day:"numeric",month:"short",year:"numeric",
        hour:"numeric",minute:"2-digit",timeZoneName:"short",timeZone:"Asia/Tokyo"}).format(new Date(time)),call.times[0]));
    await guest.fill("#name","Orin");
    await guest.tap('input[name="answer0"][value="1"]');
    await guest.tap('input[name="answer1"][value="2"]');
    await guest.tap("#send");
    await guest.waitForSelector("#reply");
    const reply=await guest.inputValue("#reply");
    assert.match(reply,/^rsvp1\./);
    assert.equal(await guest.evaluate(()=>localStorage.length),0);
    await fits(guest);
    await host.fill("#codes",reply+"\ninvalid");
    await host.tap("#merge");
    assert.match(await host.textContent("#count"),/^0 replies/);
    await host.fill("#codes",reply);
    await host.tap("#merge");
    assert.match(await host.textContent("#count"),/^1 reply/);
    assert.match(await host.textContent("#results .best"),/Orin \(Yes\)/);
    const [file]=await Promise.all([
      host.waitForEvent("download"),host.tap("#results .best button"),
    ]);
    const ics=await readFile(await file.path(),"utf8");
    const t=new Date(call.times[1]).toISOString().slice(0,19).replace(/[-:]/g,"")+"Z";
    assert.ok(ics.includes("DTSTART:"+t));
    assert.ok(ics.includes("URL:https://id.test/try/haven/?dock=7"));
    assert.ok(!ics.includes("Orin"));
    await fits(host);
    await host.tap("#save");
    await host.reload();
    await host.tap("#load");
    assert.equal(await host.inputValue("#invite"),link);
    assert.match(await host.textContent("#results .best"),/Orin/);
    await host.tap("#people button");
    assert.equal(await host.locator("#results .best").count(),0);
    await host.tap("#new");
    await host.tap("#forget");
    assert.equal(await host.evaluate(()=>localStorage.length),0);
    await host.tap("#example");
    assert.match(await host.textContent("#count"),/^3 replies/);
    assert.match(await host.textContent("#results .best"),/3 yes/);
    await guest.goto(base+"#crew1.bad!");
    await guest.locator("#builder").waitFor();
    assert.ok(await guest.isHidden("#room"));
    await guest.close();
    await host.close();
    console.log("Verified Crew Calls across Chicago and Tokyo at",width);
  }
  assert.deepEqual(errors,[]);
} finally { await browser.close(); }
