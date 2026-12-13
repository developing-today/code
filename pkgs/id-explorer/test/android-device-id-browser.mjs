// Usage: node test/android-device-id-browser.mjs in pkgs/id-explorer after
// staging the public assets. All sessions belong to a disposable local Worker.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { origin } from "./launchpad-fixture.mjs";

if (process.argv.length!==2) throw Error("usage: node test/android-device-id-browser.mjs");
const require=createRequire(import.meta.url);
const {Miniflare,convertV4MiniflareOptions}=createRequire(require.resolve("wrangler"))("miniflare");
const {outputFiles}=await build({
  entryPoints:["src/public.ts"],bundle:true,format:"esm",write:false,external:["cloudflare:*","node:*"],
});
const types={html:"text/html",js:"text/javascript",mjs:"text/javascript",css:"text/css",
  wasm:"application/wasm",json:"application/json"};
async function assets(req) {
  const path=new URL(req.url).pathname;
  if (!path.startsWith("/try/")) return new Response(null,{status:404});
  const file="built"+path+(path.endsWith("/") ? "index.html" : "");
  try {
    return new Response(await readFile(file),{
      headers:{"content-type":types[file.split(".").pop()] || "application/octet-stream"},
    });
  } catch (error) {
    if (error.code==="ENOENT") return new Response(null,{status:404});
    throw error;
  }
}
const options={
  host:"127.0.0.1",port:0,https:true,cf:{},
  workers:[{
    name:"launchpad",modules:[{type:"ESModule",path:"public.mjs",contents:outputFiles[0].text}],
    compatibilityDate:"2026-10-01",compatibilityFlags:["nodejs_compat"],
    durableObjects:{STORE:{className:"PublicLaunchpad",useSQLite:true}},
    serviceBindings:{STARTER:assets},d1Databases:{GRAPH:"android-test"},
    r2Buckets:["GRAPH_BLOBS","PACKAGES"],
  }],
};
const mf=new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
const home=origin+"/try/store/";
const userAgent="Mozilla/5.0 Android IDLaunchpadAndroid/1.0";
let browser;
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;

try {
  const {port}=await mf.ready;
  browser=await chromium.launch({
    executablePath:process.env.CHROME_BIN,
    args:["--no-proxy-server","--ignore-certificate-errors",
      "--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND"],
  });
  const ctx=await browser.newContext({userAgent,ignoreHTTPSErrors:true,serviceWorkers:"block",
    viewport:{width:360,height:760},isMobile:true,hasTouch:true});
  await ctx.addInitScript(()=>Object.defineProperty(navigator,"onLine",{value:false}));
  const page=await ctx.newPage();
  page.setDefaultTimeout(15000);
  const commands=[],errors=[],external=[];
  page.on("pageerror",e=>errors.push(e.message));
  page.on("request",r=>{
    const url=new URL(r.url());
    if (url.hostname==="accounts.google.com" || url.pathname.endsWith("/google.mjs")) external.push(url.host);
  });
  let interrupt=true;
  await page.route(home+"auth",route=>{
    const command=route.request().postDataJSON();
    commands.push(command);
    if (command.op==="key" && interrupt) {
      interrupt=false;
      return route.abort("internetdisconnected");
    }
    return route.continue();
  });
  const account=page.locator("#account");
  const device=page.locator("#device-id:enabled");
  const actor=()=>page.evaluate(async()=>(await (await fetch("/try/store/api")).json()).actor);
  const signedIn=()=>account.filter({hasText:"Sign out"}).waitFor();
  const signedOut=()=>account.filter({hasText:"Sign in"}).waitFor();
  await page.goto(home+"?account=1");
  await device.waitFor();
  assert.equal(await device.innerText(),"Create a device ID");
  assert.ok(await page.locator("#android-begin").isVisible());
  assert.match(await page.innerText("#device-info"),/permanently remove access/);
  assert.deepEqual(commands,[]);

  // Oracle: only an explicit action creates a key. A transient failure
  // after persistence never replaces the selected key or signs in a guest.
  await device.tap();
  await page.getByText(/Check your connection and try again/).waitFor();
  assert.equal((await actor()).guest,true);
  const button=await device.innerText();
  assert.match(button,/Sign in with device ID/);
  await device.tap();
  await signedIn();
  const first=await actor();
  // The public catalog marks guests only. Check the actual issued identity below.
  assert.match(first.id,/^u-[0-9a-f]{64}$/);
  assert.ok(button.endsWith(first.id.slice(-8)));
  assert.deepEqual(commands.map(c=>c.op),["key","key","finish"]);
  assert.deepEqual(Object.keys(commands[2].response).sort(),["id","signature"]);
  assert.deepEqual(first,{id:"u-"+commands[2].response.id,admin:false});
  assert.match(commands[2].response.signature,/^[a-f0-9]{128}$/);
  assert.equal(await page.evaluate(()=>navigator.onLine),false);
  assert.equal(ctx.pages().length,1);

  // Oracle: IndexedDB holds a non-exportable private CryptoKey. Refuse
  // signing a challenge for another origin or for a different operation.
  const result=await page.evaluate(async()=>{
    const db=await new Promise((yes,no)=>{
      const open=indexedDB.open("id-launchpad-device");
      open.onsuccess=()=>yes(open.result);
      open.onerror=()=>no(open.error);
    });
    const record=await new Promise((yes,no)=>{
      const req=db.transaction("identities").objectStore("identities").get("primary");
      req.onsuccess=()=>yes(req.result);
      req.onerror=()=>no(req.error);
    });
    db.close();
    const {deviceResponse}=await import("/try/store/device-id.mjs");
    const rejects=fn=>fn().then(()=>false,()=>true);
    return [
      record.privateKey.extractable,
      await rejects(()=>crypto.subtle.exportKey("pkcs8",record.privateKey)),
      await rejects(()=>deviceResponse(record.id,"ID Launchpad sign-in\nhttps://other.test\n"+"0".repeat(64))),
      await rejects(()=>deviceResponse(record.id,"Confirm ID linking for u-"+record.id+"\n"+location.origin+"\n"+"0".repeat(64))),
    ];
  });
  assert.deepEqual(result,[false,true,true,true]);
  await account.tap();
  await signedOut();
  assert.equal((await actor()).guest,true);
  await page.close();

  // Oracle: reopening the app after logout recovers the same ID via a
  // fresh signed challenge. The Chat composer recognizes its own session.
  const reopened=await ctx.newPage();
  reopened.on("pageerror",e=>errors.push(e.message));
  reopened.setDefaultTimeout(15000);
  await reopened.goto(home+"?signin=1");
  assert.equal(await reopened.locator("#device-id:enabled").innerText(),button);
  await reopened.locator("#device-id").tap();
  await reopened.locator("#account").filter({hasText:"Sign out"}).waitFor();
  assert.equal(await reopened.evaluate(async()=>(await (await fetch("/try/store/api")).json()).actor.id),first.id);
  await reopened.goto(origin+"/try/player/?app=chat");
  await reopened.locator("[data-public-room] .public-composer textarea:enabled").waitFor();
  assert.deepEqual(external,[]);
  assert.deepEqual(errors,[]);
  console.log("Verified in-app device ID creation, retry, non-exportable key, logout, sign-in and Chat session");

  // A different app storage partition cannot silently reuse this identity.
  const other=await browser.newPage({userAgent,ignoreHTTPSErrors:true});
  other.setDefaultTimeout(15000);
  await other.goto(home+"?account=1");
  assert.equal(await other.locator("#device-id:enabled").innerText(),"Create a device ID");
  await other.click("#android-begin");
  await other.waitForSelector("#android-open");
  assert.match(await other.getAttribute("#android-open","href"),/^\/try\/store\/\?android=[a-f0-9]{64}$/);
  assert.equal(await other.locator("#google").count(),0);
  await other.click("#android-back");
  assert.equal(await other.locator("#device-id:enabled").innerText(),"Create a device ID");
  assert.equal(await other.locator("#android-code").count(),0);
  console.log("Verified independent Android profiles and explicit browser approval option");
} finally {
  await browser?.close();
  await mf.dispose();
}
