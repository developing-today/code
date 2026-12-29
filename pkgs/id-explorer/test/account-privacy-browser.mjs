// Stage store/, community/ and player/club/identity.mjs in built/try/ as
// for test/social-browser.mjs. Uses an isolated signed-in Worker, no APK.
import assert from "node:assert/strict";
import {chromium} from "playwright-core";
import {origin,signIn} from "./launchpad-fixture.mjs";
import {mf} from "./save-browser-worker.mjs";

let browser;
try {
  const {port}=await mf.ready;
  const {actor,cookie}=await signIn(mf);
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN,args:[
    "--no-sandbox","--no-proxy-server","--ignore-certificate-errors",
    "--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND",
  ]});
  const page=await browser.newPage({ignoreHTTPSErrors:true,viewport:{width:360,height:760},
    hasTouch:true,isMobile:true,userAgent:"Mozilla/5.0 Android IDLaunchpadAndroid/1.0"});
  const errors=[];
  page.on("pageerror",e=>errors.push(e.message));
  page.setDefaultTimeout(12000);
  const cut=cookie.indexOf("=");
  await page.context().addCookies([{name:cookie.slice(0,cut),value:cookie.slice(cut+1),url:origin,secure:true,httpOnly:true}]);
  const home=origin+"/try/store/";
  // Mount just the production dialog. No store WASM, external browser or
  // real approval is needed to verify the WebView's identity display.
  await page.route(home,r=>r.fulfill({contentType:"text/html",body:
    '<body data-people><dialog id="modal"><div id="form"></div></dialog></body>'}));
  await page.goto(home);
  const device=await page.evaluate(async owner=>{
    const {manageIDs}=await import("./account.mjs");
    await manageIDs(owner);
    return "u-"+await (await import("./device-id.mjs")).ensureDeviceID();
  },actor);
  assert.notEqual(device,actor);
  const dialog=page.locator("#modal[open]");
  const setStreaming=async value=>page.evaluate(on=>{
    localStorage.setItem("id.streamerMode",on?"1":"0");
    window.dispatchEvent(new StorageEvent("storage",{key:"id.streamerMode"}));
  },value);
  const masked=async id=>{
    assert.ok(!(await dialog.innerText()).includes(id.slice(-8)));
    assert.ok(!(await dialog.innerHTML()).includes(id));
  };
  await dialog.locator("summary").tap();
  await masked(actor);
  await dialog.getByLabel("Show account IDs").check();
  assert.equal(await dialog.locator(".account-details > code").textContent(),actor);
  await dialog.locator("#link-device").tap();
  const pin=dialog.locator("#android-code");
  const challenge=await pin.innerText();
  assert.match(challenge,/^\d{6}$/);
  const name=await dialog.locator(".id-person bdi").innerText();
  assert.ok(name && !name.includes(device.slice(-8)));
  assert.equal(await dialog.locator("code").textContent(),device);
  // Oracle: a preference change hides the account, never the challenge.
  await setStreaming(true);
  await masked(device);
  assert.equal(await pin.innerText(),challenge);
  assert.equal(await dialog.locator(".id-person bdi").innerText(),name);
  await setStreaming(false);
  assert.equal(await dialog.locator("code").textContent(),device);
  await page.evaluate(async()=>{(await import("./account.mjs")).accountDialog();});
  const signInButton=dialog.locator("#device-id");
  await page.waitForFunction(()=>document.querySelector("#device-id")?.disabled===false);
  assert.ok((await signInButton.innerText()).includes(device.slice(-8)));
  await setStreaming(true);
  await masked(device);
  assert.equal(await signInButton.isEnabled(),true);
  assert.deepEqual(errors,[]);
  console.log("Verified Android device ID privacy, pairing challenge and live sign-in label.");
} finally {
  await browser?.close();
  await mf.dispose();
}
