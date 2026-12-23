// Usage: node test/android-device-id-browser.mjs in pkgs/id-explorer after
// staging the public assets. All sessions belong to a disposable local Worker.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { origin } from "./launchpad-fixture.mjs";
import { mf } from "./save-browser-worker.mjs";

if (process.argv.length!==2) throw Error("usage: node test/android-device-id-browser.mjs");
const home=origin+"/try/store/";
const userAgent="Mozilla/5.0 Android IDLaunchpadAndroid/1.0";
let browser, secondBrowser, independent;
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
  assert.match(await device.innerText(),/^Sign in with device ID · [0-9a-f]{8}$/);
  assert.ok(await page.locator("#android-begin").isVisible());
  assert.match(await page.innerText("#android-begin"),/Google/);
  assert.equal(await page.locator("#android-google").count(),0);
  assert.match(await page.innerText("#device-info"),/permanently remove access/);
  assert.deepEqual(commands,[]);
  assert.equal((await actor()).guest,true);
  // Oracle: a guest owns a backup key before any login. Only an
  // explicit action signs in, and retry uses the same private key.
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
    const {deviceResponse,ensureDeviceID}=await import("/try/store/device-id.mjs");
    const nonce="0".repeat(64);
    const backup="ID Launchpad private saves\n"+location.origin+"\n"+nonce;
    const signed=await deviceResponse(record.id,backup,"backup");
    const rejects=fn=>fn().then(()=>false,()=>true);
    return [
      record.privateKey.extractable,
      /^[0-9a-f]{128}$/.test(signed.signature) && signed.id===record.id,
      await rejects(()=>deviceResponse(record.id,backup)),
      await rejects(()=>deviceResponse(record.id,"ID Launchpad sign-in\n"+location.origin+"\n"+nonce,"backup")),
      await rejects(()=>deviceResponse(record.id,backup,"other")),
      await rejects(()=>deviceResponse(record.id,backup+"\n","backup")),
      (await ensureDeviceID())===record.id,
      await rejects(()=>crypto.subtle.exportKey("pkcs8",record.privateKey)),
      await rejects(()=>deviceResponse(record.id,"ID Launchpad sign-in\nhttps://other.test\n"+"0".repeat(64))),
      await rejects(()=>deviceResponse(record.id,"Confirm ID linking for u-"+record.id+"\n"+location.origin+"\n"+"0".repeat(64))),
    ];
  });
  assert.deepEqual(result,[false,true,true,true,true,true,true,true,true,true]);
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

  // The new Android client intercepts only a direct tap on this exact
  // fixed link. Never ask the WebView to load GIS or to hold a Google ID token.
  const native=await browser.newPage({userAgent:userAgent+" IDGoogle/1",ignoreHTTPSErrors:true,
    viewport:{width:320,height:640},isMobile:true,hasTouch:true});
  native.setDefaultTimeout(12000);
  native.on("request",r=>{
    if (/accounts\.google\.com|google\.mjs/.test(r.url())) external.push(r.url());
  });
  await native.goto(home+"?account=1");
  // With no registered presenter even a picker-capable APK uses pairing.
  await native.locator("#android-begin.primary").waitFor();
  assert.equal(await native.locator("#android-google").count(),0);
  await native.addInitScript(()=>{
    new MutationObserver((_,observer)=>{
      if (!document.documentElement) return;
      document.documentElement.dataset.androidGoogle="ready";
      observer.disconnect();
    }).observe(document,{childList:true});
  });
  // The home UI replaces the route when it selects a listing. Reopen Account explicitly.
  await native.goto(home+"?account=1");
  const google=native.locator("#android-google");
  await google.waitFor();
  assert.equal(await google.getAttribute("href"),"/try/store/?native-google=1");
  assert.equal(await google.locator("img").getAttribute("alt"),"Sign in with Google");
  await native.waitForFunction(()=>document.querySelector("#android-google img")?.naturalWidth===540);
  assert.ok(await google.evaluate(a=>a.getBoundingClientRect().height>=48 && a.getBoundingClientRect().bottom<=innerHeight));
  assert.ok(await native.locator("#modal").evaluate(el=>el.scrollWidth<=el.clientWidth));
  await native.locator("#device-id:enabled").waitFor();
  await native.goto(home+"?account=1&pair=1");
  await native.locator("#android-code").waitFor();
  const destination=await native.getAttribute("#android-open","href");
  assert.match(destination,/^\/try\/store\/\?android=[a-f0-9]{64}$/);
  assert.deepEqual(external,[]);
  await native.tap("#android-back");
  await google.waitFor();
  await native.close();
  console.log("Verified native account entry, recovery, and WebView provider isolation");

  // A different app storage partition cannot silently reuse this identity.
  // This unrelated profile should not consume the same eight login
  // challenges per minute as the app + browser link and recovery scenario.
  ({mf:independent}=await import("./save-browser-worker.mjs?independent"));
  const {port:otherPort}=await independent.ready;
  secondBrowser=await chromium.launch({
    executablePath:process.env.CHROME_BIN,
    args:["--no-proxy-server","--ignore-certificate-errors",
      "--host-resolver-rules=MAP id.test 127.0.0.1:"+otherPort+", MAP * ~NOTFOUND"],
  });
  const other=await secondBrowser.newPage({userAgent,ignoreHTTPSErrors:true});
  other.setDefaultTimeout(15000);
  await other.goto(home+"?account=1");
  const secondButton=await other.locator("#device-id:enabled").innerText();
  assert.notEqual(secondButton,button);
  await other.click("#android-begin");
  await other.waitForSelector("#android-open");
  assert.match(await other.getAttribute("#android-open","href"),/^\/try\/store\/\?android=[a-f0-9]{64}$/);
  assert.equal(await other.locator("#google").count(),0);
  await other.click("#android-back");
  assert.equal(await other.locator("#device-id:enabled").innerText(),secondButton);
  assert.equal(await other.locator("#android-code").count(),0);
  console.log("Verified independent Android profiles and explicit browser approval option");

  // Oracle: a browser account and the Android device start independent.
  // Only a reviewed double proof adds a switch. Recovery and logout keep
  // the original keys available in both storage partitions.
  await reopened.goto(home+"?account=1");
  await reopened.click("#link-device");
  const ticket=await reopened.getAttribute("#android-open","href");
  const code=await reopened.textContent("#android-code");
  const web=await browser.newPage({ignoreHTTPSErrors:true});
  web.setDefaultTimeout(15000);
  web.on("pageerror",e=>errors.push(e.message));
  await web.goto(new URL(ticket,origin).href);
  await web.locator("#device-id:enabled").waitFor();
  // A background bookmark restore used to lose the ticket during reload.
  await web.evaluate(()=>history.replaceState(null,"","?id=irc"));
  await web.click("#device-id:enabled");
  await web.fill("#android-pin",code);
  await web.click("#android-change");
  await web.locator("#device-id:enabled").waitFor();
  await web.click("#device-id:enabled");
  await web.fill("#android-pin",code);
  const webId=await web.evaluate(async()=>(await (await fetch("/try/store/api")).json()).actor.id);
  assert.notEqual(webId,first.id);
  await web.click("#android-approve");
  await web.locator("#verify-link").waitFor();
  assert.deepEqual(await web.locator("#form code").allTextContents(),[first.id,webId]);
  await web.click("#verify-link");
  await web.click("#device-id:enabled");
  await web.getByText("Account verified").waitFor();
  if (await reopened.locator("#android-finish").isVisible()) await reopened.click("#android-finish");
  await reopened.locator("#confirm-link").waitFor();
  assert.deepEqual(await reopened.locator("#form code").allTextContents(),[first.id,webId]);
  const linked=async tab=>tab.evaluate(async()=>{
    const {actor}=await (await fetch("/try/store/api")).json();
    return (await fetch("/try/store/auth",{method:"POST",headers:{"content-type":"application/json"},
      body:JSON.stringify({op:"ids",owner:actor.id}),referrerPolicy:"same-origin"})).json();
  });
  assert.deepEqual((await linked(web)).peers,[]);
  await reopened.click("#confirm-link");
  await reopened.locator("#switch-1").waitFor();
  assert.deepEqual((await linked(web)).peers,[first.id]);
  assert.deepEqual((await linked(reopened)).peers,[webId]);
  assert.equal((await linked(reopened)).id,first.id);
  // A signed-in app can choose a different browser login. A dropped
  // profile read must retry the confirmation, never the consumed grant.
  await reopened.click("#other-signin");
  await reopened.locator("#android-code").waitFor().catch(async err=>{
    console.error("Could not start account switch",await reopened.locator("#form-error").textContent());
    throw err;
  });
  const request=await reopened.getAttribute("#android-open","href");
  const pin=await reopened.textContent("#android-code");
  assert.equal((await linked(reopened)).id,first.id);
  await web.goto(new URL(request,origin).href);
  await web.fill("#android-pin",pin);
  await web.click("#android-approve");
  await web.getByText("Android connected").waitFor();
  let finishes=0;
  reopened.on("request",r=>{
    if (r.url()===home+"auth" && r.postDataJSON()?.op==="android-finish") finishes++;
  });
  await reopened.route(origin+"/try/player/profile",route=>route.abort("internetdisconnected"),{times:1});
  await reopened.click("#android-finish");
  await reopened.getByRole("button",{name:"Check signed-in account"}).click();
  await reopened.locator("#notice").filter({hasText:"Signed in to this app"}).waitFor();
  assert.equal(finishes,1);
  assert.equal((await linked(reopened)).id,webId);
  assert.equal(await reopened.evaluate(async()=>"u-"+await (await import("/try/store/device-id.mjs")).deviceID()),first.id);
  console.log("Verified non-destructive Android account replacement and confirmation retry");
  await web.goto(home+"?account=1");
  await Promise.all([web.waitForEvent("load"),web.click("#switch-1")]);
  assert.equal((await linked(web)).id,first.id);
  await web.goto(new URL(destination,origin).href);
  await web.locator("#android-change").waitFor();
  await web.click("#android-change");
  await web.locator("#device-id:enabled").waitFor();
  assert.equal((await linked(web)).id,first.id);
  await web.click("#close");
  await web.click("#account");
  await web.locator("#account").filter({hasText:"Sign in"}).waitFor();
  assert.equal(await web.evaluate(async()=>"u-"+await (await import("/try/store/device-id.mjs")).deviceID()),webId);
  assert.equal(await reopened.evaluate(async()=>"u-"+await (await import("/try/store/device-id.mjs")).deviceID()),first.id);
  assert.deepEqual(errors,[]);
  console.log("Verified reviewed Android link, browser access, switching and identity preservation");
} finally {
  await secondBrowser?.close();
  await independent?.dispose();
  await browser?.close();
  await mf.dispose();
}
