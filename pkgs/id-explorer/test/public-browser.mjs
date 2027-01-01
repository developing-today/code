// Usage: node test/public-browser.mjs [--google] after build-starter.sh.
// The focused option runs the Android and Google journeys. This process
// has its own workerd, temporary SQLite and R2 storage, and virtual passkey.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { build } from "esbuild";
import { chromium } from "playwright-core";

const googleOnly=process.argv.length===3 && process.argv[2]==="--google";
if (process.argv.length!==2 && !googleOnly) throw Error("Usage: node test/public-browser.mjs [--google]");
const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const { outputFiles } = await build({
  entryPoints: ["src/public.ts"], format: "esm", bundle: true,
  write: false, external: ["cloudflare:*", "node:*"],
});
const origin = "https://id.test";
const home = origin + "/try/store/";
const types = {
  html: "text/html", js: "text/javascript", mjs: "text/javascript",
  css: "text/css", wasm: "application/wasm", json: "application/json",
};
async function assets(req) {
  let path = new URL(req.url).pathname;
  if (path.endsWith("/")) path += "index.html";
  if (!path.startsWith("/try/")) return new Response(null, {status: 404});
  const type = types[path.split(".").pop()] ?? "application/octet-stream";
  try {
    return new Response(await readFile("built" + path), {headers: {"content-type": type}});
  } catch (error) {
    if (error.code === "ENOENT") return new Response(null, {status: 404});
    throw error;
  }
}
// Keys and credentials exist only in this isolated workerd fixture.
const googleKeys=await crypto.subtle.generateKey({name:"RSASSA-PKCS1-v1_5",hash:"SHA-256",
  modulusLength:2048,publicExponent:new Uint8Array([1,0,1])},true,["sign","verify"]);
const jwk={...await crypto.subtle.exportKey("jwk",googleKeys.publicKey),kid:"demo",use:"sig"};
async function signedCredential(nonce,azp) {
  const now=Math.floor(Date.now()/1000);
  const json=data=>Buffer.from(JSON.stringify(data)).toString("base64url");
  const input=json({alg:"RS256",kid:jwk.kid})+"."+json({iss:"https://accounts.google.com",
    aud:options.workers[0].bindings.GOOGLE_CLIENT_ID,sub:"fixture-android-user",azp,iat:now-1,exp:now+120,nonce});
  const sig=await crypto.subtle.sign("RSASSA-PKCS1-v1_5",googleKeys.privateKey,Buffer.from(input));
  return input+"."+Buffer.from(sig).toString("base64url");
}

// Browser scenarios share the same real catalog and independent signed
// sessions, but do not all happen in one admission window. Only the test
// driver advances this clock, after a complete scenario (never mid-challenge).
let elapsedMs = 0;
function nextScenario() { elapsedMs += 181000; }
const clock = `
  import worker from "./public.mjs";
  export * from "./public.mjs";
  const wall = Date.now.bind(Date);
  let elapsed = 0;
  Date.now = () => wall() + elapsed;
  export default {
    ...worker,
    async fetch(request, env, ctx) {
      if (new URL(request.url).pathname === "/try/store/auth") {
        elapsed = await (await env.TEST_CLOCK.fetch("https://clock.invalid/")).json();
      }
      return worker.fetch(request, env, ctx);
    },
  };
`;

const options = {
  host: "127.0.0.1", port: 0, https: true, cf: {},
  workers: [{
    name: "launchpad",
    modules: [
      {type: "ESModule", path: "clock.mjs", contents: clock},
      {type: "ESModule", path: "public.mjs", contents: outputFiles[0].text},
    ],
    compatibilityDate: "2026-10-01",
    compatibilityFlags: ["nodejs_compat"],
    bindings: { GOOGLE_CLIENT_ID:"123456789-demo.apps.googleusercontent.com",
      GOOGLE_ANDROID_CLIENT_ID:"123456789-android.apps.googleusercontent.com" },
    durableObjects: {STORE: {className: "PublicLaunchpad", useSQLite: true}},
    serviceBindings: {STARTER: assets, TEST_CLOCK: () => Response.json(elapsedMs)},
    outboundService(req) {
      if (req.url!=="https://www.googleapis.com/oauth2/v3/certs") return new Response(null,{status:403});
      return Response.json({keys:[jwk]},{headers:{"Cache-Control":"public, max-age=300"}});
    },
    d1Databases: {GRAPH:"demo-test"},
    r2Buckets: {GRAPH_BLOBS:"public-test", PACKAGES: "launchpad-test-packages"},
  }],
};

// Cut one browser delivery before it reaches workerd or after workerd has
// committed the reply. The page never receives a successful response in
// either case. Read the database independently through the guest API.
async function interruptReply(page, panel, phase, disconnect = false) {
  const message = "Test interruption " + phase;
  // A committed post immediately wakes the room's live reader. Keep the
  // browser disconnected until the queued copy has been inspected.
  if (disconnect) await page.exposeFunction("dropReplyConnection",()=>page.context().setOffline(true));
  await page.evaluate(({phase,message,disconnect}) => {
    const send = window.fetch.bind(window);
    window.fetch = async (url, init) => {
      if (init?.method !== "POST" || new URL(url, location.href).pathname !== "/try/graph/api")
        return send(url, init);
      window.fetch = send;
      window.interruptedReply = JSON.parse(init.body);
      if (phase === "after commit") {
        const response = await send(url, init);
        if (!response.ok) return response;
        await response.json();
      }
      // Gateway errors retain a retryable draft. A transport failure
      // instead moves this text reply into the account-scoped outbox.
      if (disconnect) {
        await window.dropReplyConnection();
        throw new TypeError(message);
      }
      return Response.json({error:message}, {status:503});
    };
  }, {phase,message,disconnect});
  await panel.getByText("Reply publicly").click();
  const notice = disconnect ? "Offline — queued post to retry automatically when online." : message;
  await panel.getByText(notice, {exact:true}).waitFor();
  assert.equal(await panel.locator(".public-composer textarea").inputValue(), disconnect ? "" : "See you there");
  return page.evaluate(() => window.interruptedReply);
}

async function graphPage(mf, params) {
  const response = await mf.dispatchFetch(origin + "/try/graph/api?" + new URLSearchParams(params));
  assert.equal(response.status, 200);
  return response.json();
}

// Local GIS stand-in. Only tests can invoke the callback. The browser
// and Worker use local fixtures for the provider script and signing keys.
const provider = "https://accounts.google.com/gsi/";
async function fakeGoogle(page) {
  await page.route(provider+"client", route=>route.fulfill({
    contentType:"text/javascript",
    body:`window.google = {accounts:{id:{
      initialize(options) { window.mockGoogle = options; },
      renderButton(container) {
        const frame = document.createElement("iframe");
        frame.src = "${provider}button";
        container.append(frame);
      }
    }}};`,
  }));
  await page.route(provider+"button",route=>route.fulfill({contentType:"text/html",body:"Continue with Google"}));
}

async function androidBrowser(browser) {
  const context = await browser.newContext({ignoreHTTPSErrors:true, viewport:{width:360,height:800}});
  try {
    const tab = await context.newPage();
    await tab.clock.install();
    await fakeGoogle(tab);
    const ticket = "c".repeat(64);
    await tab.goto(home+"?android="+ticket);
    await tab.locator("#google iframe").waitFor();
    const first = await tab.evaluate(()=>window.mockGoogle.nonce);
    await tab.clock.fastForward(181000);
    await tab.locator("#google").getByText(/expired/).waitFor();
    assert.equal(await tab.locator("#google iframe").count(),0);
    await tab.getByRole("button",{name:"Retry Google sign-in"}).click();
    await tab.locator("#google iframe").waitFor();
    assert.notEqual(await tab.evaluate(()=>window.mockGoogle.nonce),first);
    assert.equal(new URL(tab.url()).search,"?android="+ticket);
    assert.ok(await tab.locator("#modal").evaluate(el=>el.scrollWidth <= el.clientWidth));
    console.log("Verified expired browser challenge is replaced without losing the Android request");
  } finally { await context.close(); }
}

// Oracle: a verified signed Google response can install the same account
// in the WebView as in the browser. A callback URL alone cannot do that.
async function nativeReturn(browser) {
  const app=await browser.newPage({ignoreHTTPSErrors:true,userAgent:"Android IDLaunchpadAndroid/1.0 IDGoogle/1",
    viewport:{width:342,height:680},hasTouch:true,isMobile:true});
  const callback=home+"?account=1&connected=1";
  const external=[];
  app.on("request",r=>{if(r.url().startsWith(provider))external.push(r.url())});
  try {
    await app.goto(callback);
    await app.locator("#form-error").filter({hasText:"couldn’t confirm"}).waitFor();
    assert.ok(await app.locator("#android-google").isVisible());
    const exchange=command=>app.evaluate(async body=>{
      const r=await fetch("/try/store/auth",{method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify(body)});
      if(!r.ok)throw Error("Google fixture HTTP "+r.status);
      return r.json();
    },command);
    const challenge=await exchange({op:"google"});
    assert.equal(challenge.options.androidReady,true);
    const token=await signedCredential(challenge.options.nonce,options.workers[0].bindings.GOOGLE_ANDROID_CLIENT_ID);
    const {id}=await exchange({op:"finish",ticket:challenge.ticket,response:{id:token}});
    assert.match(id,/^u-[a-f0-9]{64}$/);
    await app.goto(callback);
    const notice=app.locator("#notice").filter({hasText:"Signed in to this app"});
    await notice.waitFor();
    assert.equal(await app.locator("dialog[open]").count(),0);
    assert.ok(await notice.evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight));
    await app.locator("#manage-ids").tap();
    await app.locator("#link-device").waitFor();
    assert.deepEqual(external,[]);
    console.log("Verified native presenter, rejected empty callback and completed account return without extra modal");
    return id;
  } finally {await app.close()}
}

async function androidGoogle(browser,nativeId) {
  const app=await browser.newPage({ignoreHTTPSErrors:true,userAgent:"Android IDLaunchpadAndroid/1.0 IDGoogle/1"});
  const tab=await browser.newPage({ignoreHTTPSErrors:true,viewport:{width:360,height:760}});
  try {
    await fakeGoogle(tab);
    await app.goto(home+"?account=1&pair=1");
    const href=await app.getAttribute("#android-open","href");
    const code=await app.textContent("#android-code");
    // The Android host intercepts this real tap and keeps the WebView
    // alive while a system tab opens. Split screens may never lose focus.
    await app.locator("#android-open").evaluate(a=>a.addEventListener("click",e=>e.preventDefault()));
    const poll=app.waitForRequest(r=>r.url()===home+"auth" && r.postDataJSON()?.op==="android-finish");
    await app.bringToFront();
    await app.locator("#android-open").click();
    await poll;
    assert.equal(await app.locator("#android-code").textContent(),code);
    await tab.goto(new URL(href,origin).href);
    await tab.locator("#google iframe").waitFor();
    const nonce=await tab.evaluate(()=>window.mockGoogle.nonce);
    // Even a history rewrite during a successful popup must not lose consent.
    await tab.evaluate(()=>history.replaceState(null,"","?id=irc"));
    await tab.evaluate(credential=>{void window.mockGoogle.callback({credential});},await signedCredential(nonce));
    await tab.locator("#android-pin").waitFor();
    const profile=page=>page.evaluate(async()=>(await (await fetch("/try/player/profile")).json()).id);
    const id=await profile(tab);
    assert.match(id,/^u-[a-f0-9]{64}$/);
    assert.equal(id,nativeId);
    assert.equal(await profile(app),null);
    await tab.fill("#android-pin",code);
    await tab.press("#android-pin","Enter");
    await tab.getByText("Android connected").waitFor();
    await app.bringToFront();
    await app.locator("#notice").filter({hasText:"Signed in to this app"}).waitFor();
    assert.equal(await profile(app),id);
    const session=async page=>(await page.context().cookies(origin)).find(c=>c.name==="__Host-launchpad");
    assert.notEqual((await session(app)).value,(await session(tab)).value);
    await app.goto(origin+"/try/player/?app=chat");
    await app.locator("[data-public-room] .public-composer textarea:enabled").waitFor();
    console.log("Verified signed Google fixture through approval, independent app cookie and writable Chat");
  } finally {
    await app.close();
    await tab.close();
  }
}

async function exercise(page, mf) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("WebAuthn.enable");
  await cdp.send("WebAuthn.addVirtualAuthenticator", {
    options: {
      protocol: "ctap2", transport: "internal",
      hasResidentKey: true, hasUserVerification: true, isUserVerified: true,
      automaticPresenceSimulation: true,
    },
  });
  const errors = [];
  page.setDefaultTimeout(20000);
  page.on("pageerror", err => errors.push(err.message));
  page.on("response", response => {
    if (response.status() >= 400) errors.push(new URL(response.url()).pathname + " " + response.status());
  });
  const catalog = () => page.evaluate(async () => (await fetch("/try/store/api")).json());
  const signedIn = active => page.waitForFunction(expected => {
    const button = document.getElementById("account");
    return button && !button.hidden && !button.disabled &&
      (button.textContent.trim() === "Sign out") === expected;
  }, active);

  try {
    // Oracle: an anonymous visitor can browse. Only an authenticated
    // account has a namespace. Client-supplied actor fields confer no rights.
    const clientHeaders = {"x-publisher": "u-" + "a".repeat(64), "x-curator": "1"};
    const guest = await (await mf.dispatchFetch(home + "api", {headers: clientHeaders})).json();
    assert.equal(guest.actor.guest, true);
    assert.equal(guest.actor.admin, false);
    assert.deepEqual(guest.namespaces, []);
    const listing = {namespace: clientHeaders["x-publisher"], name: "Visitor", version: "1",
      kind: "app", description: "demo", platforms: ["Web"], topology: "local", primaryGenre: "utility"};
    const denied = await mf.dispatchFetch(home + "api", {
      method: "POST", headers: {...clientHeaders, origin, "content-type": "application/json"},
      body: JSON.stringify({op: "publish", listing, filename: "visitor.dat", base64: "YWJj"}),
    });
    assert.ok([401,403].includes(denied.status), "Guest publication must be refused");
    await denied.text();

    await fakeGoogle(page);
    await page.goto(home);
    await page.locator("#title").waitFor();
    // A fresh public profile starts with an authenticated device session.
    // Exercise explicit sign-out before checking the anonymous experience.
    await signedIn(true);
    await page.click("#account");
    await signedIn(false);
    assert.equal(await page.locator('script[src*="accounts.google.com"]').count(),0);
    // The local table tool has no public composer or injected room client.
    const workshop = await mf.dispatchFetch(origin+"/try/tables/");
    assert.equal(workshop.status,200);
    const html = await workshop.text();
    assert.match(html,/Table Workshop/);
    assert.doesNotMatch(html,/community\/(?:panel|dock)|data-graph-room|data-public-activity/);
    assert.match(html,/data-discuss-app[^>]+target=id%3Aapp%2Ftables/);
    assert.match(html,/connect-src 'self'/);
    // Device-only guest bookmarks stay out of the new account.
    await page.click("#bookmark");
    assert.deepEqual((await catalog()).library,[]);
    // The room's link must expose sign-in choices without an extra hunt
    // through the catalog. No sign-in starts before a user chooses a method.
    const playerResponse = await page.goto(origin+"/try/player/?app=irc");
    assert.equal(await playerResponse.headerValue("referrer-policy"), "no-referrer");
    assert.doesNotMatch(await playerResponse.headerValue("content-security-policy"), /accounts[.]google[.]com/);
    const loginLink = page.getByText("Sign in at Launchpad to post");
    await loginLink.waitFor();
    const signIn = new URL(await loginLink.getAttribute("href"),origin);
    assert.equal(signIn.pathname,"/try/store/");
    // A requested sign-in dialog shows the provider's real button directly.
    // Its iframe receives only the authorized origin, never a Launchpad path.
    const buttonLoad = page.waitForResponse(provider+"button");
    const signInResponse = await page.goto(signIn.href);
    assert.match(await signInResponse.headerValue("content-security-policy"), /img-src [^;]*data:/);
    const buttonRequest = (await buttonLoad).request();
    assert.equal(await buttonRequest.headerValue("referer"),origin+"/");
    await page.locator("#google iframe").waitFor();
    assert.equal(await page.locator("#google > button").count(),0);
    const nonce = await page.evaluate(()=>window.mockGoogle.nonce);
    assert.match(nonce,/^[0-9a-f]{64}$/);
    // The real Worker rejects the malformed credential. A retry must get a
    // new nonce. A passkey must still work in the same dialog.
    await page.evaluate(()=>window.mockGoogle.callback({credential:"not-a-token"}));
    const retry = page.getByRole("button",{name:"Retry Google sign-in"});
    await retry.waitFor();
    assert.deepEqual(errors.splice(0),["/try/store/auth 401"]);
    assert.equal((await catalog()).actor.guest,true);
    await retry.click();
    await page.locator("#google iframe").waitFor();
    assert.notEqual(await page.evaluate(()=>window.mockGoogle.nonce),nonce);
    console.log("Verified on-demand Google button, origin and fresh retry after failure");
    await page.click("#register");
    await signedIn(true);
    const {actor, namespaces, maxPackageBytes} = await catalog();
    // Separate browser stores. The app can redeem only the code approved
    // in the existing, authenticated browser and receives its own cookie.
    const androidContext=await page.context().browser().newContext({
      ignoreHTTPSErrors:true, userAgent:"Mozilla/5.0 Android IDLaunchpadAndroid/1.0",
    });
    try {
      const app=await androidContext.newPage();
      // Account opens the automatically signed-in device profile. Use the
      // public Sign in route to pair an unsigned WebView with this browser.
      await app.goto(home+"?signin=1");
      await app.click("#android-begin");
      const code=await app.textContent("#android-code");
      const href=await app.getAttribute("#android-open","href");
      assert.match(href,/^\/try\/store\/\?android=[0-9a-f]{64}$/);
      assert.equal(await app.locator("#google").count(),0);
      assert.equal(await app.evaluate(async()=>(await (await fetch("/try/player/profile")).json()).id),null);
      const tab=await page.context().newPage();
      await tab.goto(new URL(href,origin).href);
      await tab.fill("#android-pin",code);
      await tab.click("#android-approve");
      await tab.getByText("Android connected").waitFor();
      await tab.close();
      await app.click("#android-finish");
      // The cookie is set before the app confirms the profile and navigates.
      // Closing Chromium's context mid-navigation can hang its shutdown.
      await app.locator("#notice").filter({hasText:"Signed in to this app"}).waitFor();
      assert.equal(await app.evaluate(async()=>(await (await fetch("/try/store/api")).json()).actor.id),actor.id);
      const appCookie=(await androidContext.cookies(origin)).find(c=>c.name==="__Host-launchpad");
      const browserCookie=(await page.context().cookies(origin)).find(c=>c.name==="__Host-launchpad");
      assert.ok(appCookie.httpOnly && appCookie.secure && appCookie.value!==browserCookie.value);
      console.log("Verified Android sign-in with browser approval and independent app session");
    } finally { await androidContext.close(); }

    assert.match(actor.id, /^u-[a-f0-9]{64}$/);
    assert.equal(actor.admin, false);
    assert.deepEqual(namespaces, [actor.id]);
    assert.deepEqual((await catalog()).library,[]);
    assert.equal(await page.locator("#bookmark").getAttribute("aria-pressed"),"false");
    const hasSession = async () => (await page.context().cookies(origin))
      .some(c => c.name === "__Host-launchpad" && c.secure && c.httpOnly && c.sameSite === "Strict");
    assert.ok(await hasSession(), "Expected a Secure HttpOnly session cookie");
    await page.reload();
    await signedIn(true);
    assert.equal((await catalog()).actor.id, actor.id);

    // The same signed-in browser automatically backs up a local edit. Observe the
    // actual Worker responses so IndexedDB alone cannot satisfy this test.
    await page.goto(origin+"/try/player/?app=sheets");
    await page.waitForSelector('body[data-state="ready"]');
    const autosave = page.locator("#autosave");
    if (!await autosave.evaluate(el=>el.open)) await autosave.locator("summary").click();
    await page.waitForSelector("#auto-cloud:enabled");
    assert.equal(await page.isChecked("#auto-cloud"),true);
    const sheet = async ()=>JSON.parse(await page.textContent("#records")).values.A2;
    const editSheet = async value=>{
      await page.fill('#surface form[data-form="set_cell"] [name="cell"], #surface input[name="cell"]',"A2");
      await page.fill('#surface form[data-form="set_cell"] [name="expr"], #surface input[name="expr"]',String(value));
      await page.click('#surface button:has-text("Set Cell")');
      assert.equal(await sheet(),value);
    };
    const progress = async (op,action)=>{
      const [res] = await Promise.all([
        page.waitForResponse(r=>r.url()===origin+"/try/player/progress" && r.request().postDataJSON().op===op),
        action(),
      ]);
      const cmd = res.request().postDataJSON();
      assert.equal(cmd.owner,actor.id);
      assert.equal(cmd.app,"sheets");
      assert.equal(res.status(),200,op);
      assert.match(await res.headerValue("cache-control"),/no-store/);
      return res.json();
    };
    const first = await progress("write",()=>editSheet(86));
    await page.waitForSelector("#auto-resume:enabled");
    assert.deepEqual(first.history.map(item=>item.id),[first.head]);
    await page.waitForSelector("#auto-history button:enabled");
    // The second automatic write may wait for the ten-second upload window.
    const secondBackup = await progress("write",()=>editSheet(137));
    assert.notEqual(secondBackup.head,first.head);
    assert.deepEqual(secondBackup.history.map(item=>item.id),[secondBackup.head,first.head]);

    page.once("dialog",dialog=>dialog.accept());
    const older = await progress("read",()=>page.locator("#auto-history button").nth(1).click());
    assert.equal(older.id,first.head);
    await page.waitForFunction(()=>JSON.parse(document.getElementById("records").textContent).values.A2===86);
    // Inspecting an older version must leave the newest remote copy intact.
    const freshList = ()=>progress("list",()=>page.click("#auto-refresh"));
    assert.deepEqual(await freshList(),secondBackup);
    page.once("dialog",dialog=>dialog.accept());
    await progress("clear",()=>page.click("#auto-clear"));
    await page.waitForSelector("#auto-clear",{state:"hidden"});
    assert.deepEqual(await freshList(),{head:null,history:[]});
    assert.equal(await page.isChecked("#auto-cloud"),false);
    assert.equal(await page.locator("#auto-history button").count(),0);
    assert.equal(await sheet(),86);
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    if (!await autosave.evaluate(el=>el.open)) await autosave.locator("summary").click();
    await page.waitForSelector("#auto-cloud:enabled");
    assert.equal(await page.isChecked("#auto-cloud"),false,"Deleting backups opts out across reloads");
    assert.equal(await sheet(),86);
    console.log("Verified automatic private Sheets backups, version recovery, opt-out and cloud deletion without losing local work");

    // Oracle: the account used for publication follows the player across
    // game types. Switching games must preserve a confirmed public profile.
    for (const game of ["chess","fleet-five","honey-run","garden","midway"]) {
      await page.goto(origin+"/try/player/?app="+game);
      const card=page.locator(".player-card");
      // Direct play hides the profile until the user opens Options.
      // The immutable profile link identifies the signed-in viewer even
      // when the account ID is hidden by the default display preference.
      await page.locator('.player-card[data-account="launchpad"]').waitFor({state:"attached"});
      const summary = card.locator("summary");
      if (!await summary.isVisible()) await page.click("#cabinet-tools");
      await summary.click();
      const link = card.getByRole("link", {name:"Profile & linked accounts", exact:true});
      const profileUrl = new URL(await link.getAttribute("href"), origin);
      assert.equal(profileUrl.origin,origin);
      assert.equal(profileUrl.pathname,"/try/community/");
      assert.equal(profileUrl.searchParams.get("id"),actor.id,game+" sign-in");
      assert.ok(!(await summary.innerText()).includes("#"+actor.id.slice(-8)),game+" hides IDs by default");
      assert.ok((await summary.innerText()).includes(await card.locator("input").inputValue()),game+" shows profile name");
      if(game==="chess"){
        await page.waitForSelector('body[data-state="ready"]');
        const metrics = await page.locator("#vm-diagnostics-mount").evaluate(el =>
          Object.fromEntries(Array.from(el.querySelectorAll("dt"), dt =>
            [dt.textContent, dt.nextElementSibling.textContent])));
        assert.match(metrics.Runtime, /^roc-web-wasm /);
        assert.match(metrics["Guest Hash"], /^[a-f0-9]{64}$/);
        assert.match(metrics.Memory, /^[1-9]\d* B \/ /);
        for (const field of ["Cold Launch", "Frame Time", "Guest Time", "ABI Time", "Render Time"]) {
          assert.match(metrics[field], /^\d+(?:\.\d+)? ms$/, field);
        }
        await card.locator("input").fill("Otter 32");
        const receipt=page.waitForResponse(r=>r.url()===origin+"/try/community/profiles" &&
          r.request().method()==="POST" && r.request().postDataJSON().op==="profile",{timeout:7000});
        await card.locator("button").click();
        const saved=await receipt.catch(async error=>{
          console.error("Player save status",await card.innerText());
          throw error;
        });
        assert.equal(saved.status(),200);
        const record=await saved.json();
        assert.equal(record.viewer,actor.id);
        assert.equal(record.people[0].alias,"Otter 32");
        await card.getByText("Public profile saved.",{exact:true}).waitFor();
      } else {
        assert.equal(await card.locator("input").inputValue(),"Otter 32",game+" alias");
        const saved=await page.evaluate(async id=>{
          const res=await fetch("/try/community/profiles",{method:"POST",headers:{"content-type":"application/json"},
            body:JSON.stringify({op:"lookup",ids:[id]})});
          return (await res.json()).people[0].alias;
        },actor.id);
        assert.equal(saved,"Otter 32",game+" server-confirmed alias");
      }
    }
    await page.goto(home);
    await signedIn(true);
    console.log("Verified Launchpad account and player name across chess, dice, arcade, garden and gallery");

    // Oracle: the release is larger than the inline limit, is stored
    // once in R2, and round-trips byte-for-byte under the current ID.
    const bytes = Buffer.alloc(1024 * 1024 + 37);
    for (let i = 0; i < bytes.length; i++) bytes[i] = (i * 43 + 5) & 255;
    assert.ok(maxPackageBytes >= bytes.length);
    const name = "Large / launchpad test";
    await page.click("#publish");
    const form = page.locator(".pub-form");
    const field = key => form.locator("[name=" + key + "]");
    assert.equal(await field("namespace").inputValue(), actor.id);
    await field("name").fill(name);
    await field("description").fill("Round-trip a binary package");
    await field("version").fill("1.0");
    await field("primaryGenre").selectOption("utility");
    await field("platforms").fill("Web");
    await field("release").setInputFiles({
      name: "large.bin", mimeType: "application/octet-stream", buffer: bytes,
    });
    assert.deepEqual(await form.locator(":invalid").evaluateAll(fields=>fields.map(el=>el.name)),[]);
    await form.locator('button[type="submit"]').click();
    await page.locator("#title").filter({hasText: name}).waitFor();
    const item = (await catalog()).listings.find(x => x.name === name);
    assert.equal(item.namespace, actor.id);
    assert.equal(item.primaryGenre,"utility");
    assert.equal(item.sha256, createHash("sha256").update(bytes).digest("hex"));
    const bucket = await mf.getR2Bucket("PACKAGES");
    const { objects } = await bucket.list();
    assert.deepEqual(objects.map(o => o.size), [bytes.length]);
    const [download] = await Promise.all([page.waitForEvent("download"), page.click("#download")]);
    assert.ok((await readFile(await download.path())).equals(bytes), "Downloaded bytes differ");

    // Oracle: saved releases and publisher tools refer to the account,
    // even after all browser-local bookmark data is gone.
    await page.click("#bookmark");
    await page.locator('#bookmark[aria-pressed=true]').waitFor();
    assert.equal((await catalog()).library[0].id,item.id);
    await page.evaluate(()=>localStorage.clear());
    await page.reload();
    // The static tabs precede the async catalog and its event handlers.
    // A restored listing title alone cannot prove the Saved tab opened.
    await signedIn(true);
    await page.locator("#title").waitFor();
    await page.click('[data-tab=saved]');
    await page.locator('[data-tab=saved][aria-pressed=true]').waitFor();
    await page.locator("#title").filter({hasText:name}).waitFor();
    await page.click('[data-shelf=published]');
    assert.equal(await page.locator("#cards button").count(),1);
    await page.click('[data-shelf=updates]');
    await page.getByText("No saved releases have changed.").waitFor();

    nextScenario();
    // Oracle: signing out clears the session and the same passkey brings
    // back exactly the original namespace, release and write access.
    await page.click("#account");
    await signedIn(false);
    assert.equal((await catalog()).actor.guest, true);
    assert.equal((await page.context().cookies(origin)).some(c => c.name === "__Host-launchpad"), false);
    await page.click("#account");
    await page.click("#login");
    await signedIn(true);
    const restored = await catalog();
    assert.equal(restored.actor.id, actor.id);
    assert.deepEqual(restored.namespaces, [actor.id]);
    assert.equal(restored.listings.find(x => x.id === item.id).namespace, actor.id);
    assert.deepEqual(restored.library.map(row=>row.id),[item.id]);

    // A named room survives launch and sharing. No post is made by navigating.
    await page.setViewportSize({width:360,height:800});
    await page.goto(home+"?id=irc&room=book-club");
    assert.equal(await page.inputValue("#room"),"book-club");
    assert.equal(new URL(await page.getByText("Publisher link",{exact:true}).getAttribute("href"),home).searchParams.get("room"),"book-club");
    await page.click("#launch");
    const embedded = page.frameLocator("#session");
    await embedded.getByLabel("Message to everyone in #book-club").waitFor();
    await page.click("#stop");
    await page.waitForLoadState("networkidle");
    await page.fill("#room","new_room");
    await page.click(".room button");
    await embedded.getByLabel("Message to everyone in #new_room").waitFor();
    assert.equal(new URL(page.url()).searchParams.get("room"),"new_room");
    await page.click("#stop");
    await page.goto(home+"?id=phpbb&room=bad%20name");
    await page.click("#launch");
    await embedded.locator("body[data-state=ready]").waitFor();
    assert.equal(await embedded.locator("[data-public-room][data-primary]").count(),0);
    await page.click("#stop");
    console.log("Verified account library, publisher tools and named room routing");
    // Exercise both composers with a real passkey session, D1 and R2.
    // A local form must never write to the public room.
    const social = origin+"/try/player/?app=";
    const panel = page.locator("[data-public-room][data-primary]");
    const publicPosts = [], publicViewers = [];
    page.on("request", req => {
      if (req.url().startsWith(origin+"/try/graph/api") && req.method()==="POST") {
        publicPosts.push(req.postDataJSON());
        publicViewers.push(req.headers()["x-id-viewer"]);
      }
    });
    await page.setViewportSize({width:360,height:800});
    for (const [id,room] of [["irc","chat"],["phpbb","forum"]]) {
      await page.goto(social+id);
      if (room==="forum") await panel.locator(".write-topic").click();
      await panel.locator(".public-composer textarea").waitFor();
      const workspace = page.locator("details#local-workspace");
      assert.equal(await workspace.evaluate(node=>node.open),false);
      assert.equal(await workspace.locator("#status, #surface, #controls").count(),3);
      await workspace.getByText("On this device",{exact:true}).click();
      const formId = room === "forum" ? "create_topic" : "send_chat";
      const local = workspace.locator('#surface form[data-form-id="' + formId + '"]');
      if (room==="forum") await local.locator("[name=title]").fill("Local heading");
      await local.locator(room==="forum" ? "[name=body]" : "[name=text]").fill("Local only");
      // The semantic player keeps the form submitter and removes duplicate
      // toolbar actions. Its first remaining shortcut can open Channels.
      await local.locator('button[type="submit"]').click();
      assert.match(await page.textContent("#records"),/Local only/);
      assert.ok(!publicPosts.some(post=>post.text.includes("Local only")));
      const body = room==="forum" ? "Long message ".repeat(400) : "Public hello";
      if (room==="forum") await panel.locator('input[aria-label="Topic title"]').fill("Weekend project");
      await panel.locator(".public-composer textarea").fill(body);
      // Restoring text is local, including title and long messages. Changing
      // the public destination cannot carry a draft to the wrong room.
      const initialCount = publicPosts.length;
      await panel.getByText("Draft saved on this device",{exact:true}).waitFor();
      await page.reload();
      await panel.locator(".public-composer textarea:enabled").waitFor();
      assert.equal(await panel.locator(".public-composer textarea").inputValue(),body);
      if (room==="forum") assert.equal(await panel.locator('input[aria-label="Topic title"]').inputValue(),"Weekend project");
      if (room==="forum") {
        const compose = panel.locator(".public-composer");
        await compose.getByText("Add category or image").click();
        await compose.getByLabel("Post category").fill("weekend");
        await compose.locator("[type=file]").setInputFiles({
          name:"private.png",mimeType:"image/png",buffer:Buffer.from("private bytes"),
        });
        await page.reload();
        await compose.getByText(/Image missing/).waitFor();
        assert.equal(await compose.getByLabel("Post category").inputValue(),"weekend");
        assert.equal(await compose.locator("[type=file]").inputValue(),"");
        await compose.locator("button[type=submit]").click();
        await panel.getByText("Reattach the missing image or choose Remove image.",{exact:true}).waitFor();
        assert.equal(publicPosts.length,initialCount);
        await compose.getByText("Remove image",{exact:true}).click();
        await compose.getByLabel("Post category").fill("");
      }
      await panel.getByRole("button",{name:"Change room"}).click();
      const dialog = panel.getByRole("dialog");
      await dialog.getByLabel("Room name").fill("other-room");
      await Promise.all([
        page.waitForURL(url=>url.searchParams.get("room")==="other-room"),
        dialog.getByRole("button",{name:"Open room"}).click(),
      ]);
      if (room==="forum") await panel.locator(".write-topic").click();
      await panel.getByLabel("Message to everyone in #other-room").waitFor();
      assert.equal(await panel.locator(".public-composer textarea").inputValue(),"");
      if (room==="forum") assert.equal(await panel.locator('input[aria-label="Topic title"]').inputValue(),"");
      const alias = room==="forum" ? "forums" : "chat";
      await page.goto(social+alias);
      await panel.locator(".public-composer textarea:enabled").waitFor();
      assert.equal(await panel.locator(".public-composer textarea").inputValue(),body);
      if (room==="forum") assert.equal(await panel.locator('input[aria-label="Topic title"]').inputValue(),"Weekend project");
      assert.equal(publicPosts.length,initialCount);
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
      await panel.locator(".public-composer button[type=submit]").click();
      await panel.getByText("Posted publicly.").waitFor();
      if (room==="forum") {
        await panel.getByText("Read full message").click();
        await panel.getByText("Weekend project").waitFor();
      }
      assert.equal(await panel.locator("li p").textContent(),body);
      const parentId = await panel.locator("li").getAttribute("id");
      const permalink = await panel.getByText("Post link").getAttribute("href");
      assert.equal(new URL(permalink,origin).searchParams.get("thread"),parentId);
      if(room==="forum" && !await panel.locator(".public-composer").isVisible())await panel.locator(".write-topic").click();
      await panel.locator(".public-composer textarea").fill("Unfinished room draft");
      await panel.getByText("Reply",{exact:true}).click();
      assert.equal(await panel.locator(".public-composer textarea").inputValue(),"");
      await panel.locator(".public-composer textarea").fill("Unfinished reply");
      await page.reload();
      await panel.getByText("Reply publicly",{exact:true}).waitFor();
      assert.equal(await panel.locator(".public-composer textarea").inputValue(),"Unfinished reply");
      assert.equal(publicPosts.length,initialCount+1);
      await panel.getByText("Cancel reply").click();
      assert.equal(await panel.locator(".public-composer textarea").inputValue(),"Unfinished room draft");
      await panel.getByText("Reply",{exact:true}).click();
      assert.equal(await panel.locator(".public-composer textarea").inputValue(),"Unfinished reply");
      assert.equal(await panel.locator('input[aria-label="Topic title"]').isVisible(),false);
      await panel.locator(".public-composer textarea").fill("See you there");
      // Oracle: the same draft must keep one delivery identity through
      // both kinds of interruption. Refresh must never submit the draft.
      const count = publicPosts.length;
      const before = await interruptReply(page, panel, "before send");
      assert.equal(before.room, room);
      assert.equal(before.replyTo, parentId);
      assert.equal(before.text, "See you there");
      assert.equal(publicPosts.length, count);
      const replies = () => graphPage(mf, {room, thread:parentId});
      assert.deepEqual((await replies()).items, []);
      await panel.getByText("Refresh",{exact:true}).click();
      await panel.locator(".public-composer textarea:enabled").waitFor();
      assert.equal(await panel.locator(".public-composer textarea").inputValue(), before.text);
      assert.equal(publicPosts.length, count);
      await page.reload();
      await panel.getByText("Delivery unconfirmed. Send again to retry.",{exact:true}).waitFor();
      assert.equal(await panel.locator(".public-composer textarea").inputValue(),before.text);
      assert.equal(publicPosts.length,count);
      const after = await interruptReply(page, panel, "after commit");
      assert.deepEqual(after, before);
      const committed = await replies();
      assert.equal(committed.items.length, 1);
      assert.equal(committed.items[0].replyTo, parentId);
      assert.equal(committed.items[0].text, before.text);
      assert.equal(publicPosts.length, count + 1);
      await page.reload();
      await panel.getByText("Delivery unconfirmed. Send again to retry.",{exact:true}).waitFor();
      assert.equal(await panel.locator(".public-composer textarea").inputValue(),before.text);
      assert.equal(publicPosts.length,count+1);
      await panel.getByText("Reply publicly").click();
      await panel.getByText("Posted publicly.", {exact:true}).waitFor();
      assert.deepEqual(publicPosts.slice(count), [before,before]);
      assert.deepEqual((await replies()).items, committed.items);
      const newest = await graphPage(mf, {room, limit:1});
      assert.deepEqual(newest.items.map(row => row.id), [committed.items[0].id]);
      assert.equal(newest.next, committed.items[0].seq);
      const previous = await graphPage(mf, {room, before:newest.next, limit:1});
      assert.deepEqual(previous.items.map(row => row.id), [parentId]);
      assert.equal(previous.next, null);
      await panel.locator("li p").filter({hasText:"See you there"}).waitFor();
      assert.equal(publicPosts.at(-1).room,room);
      assert.equal(publicPosts.at(-1).replyTo,parentId);
      if (room==="forum") {
        await panel.getByRole("button",{name:"Topics",exact:true}).click();
        await panel.getByRole("button",{name:"View replies",exact:true}).waitFor();
        assert.equal(await panel.locator("li").count(),1);
        assert.equal(await panel.locator(".public-composer textarea").inputValue(),"Unfinished room draft");
        await panel.getByText("All posts").click();
        await panel.getByText("See you there").waitFor();
        assert.equal(await panel.locator("li").count(),2);
      }
      // Oracle: a clean tab opening the link needs no previously loaded pages.
      await page.goto(origin+permalink);
      await panel.getByText("See you there").waitFor();
      assert.equal(await panel.locator("li").first().getAttribute("id"),parentId);
      assert.equal(await panel.locator(".public-composer textarea").inputValue(),"");
      assert.equal(await panel.locator("li").count(),2);
      const loadedParent = panel.getByRole("button",{name:/^Go to original message by you/});
      await loadedParent.waitFor();
      if (room==="chat") assert.match(await loadedParent.textContent(),/Public hello/);
      await loadedParent.click();
      assert.ok(await panel.locator("li").first().evaluate(el=>el.matches(":focus")));
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));

      // Simulate a page where the parent is not loaded. Do not change the
      // fixture store or the thread request the fallback button will make.
      const graphRoute = origin+"/try/graph/api**";
      const omitParent = async route => {
        const request = route.request();
        const url = new URL(request.url());
        if (request.method()!=="GET" || url.searchParams.get("room")!==room ||
            url.searchParams.has("thread") || url.searchParams.get("details")!=="1")
          return route.continue();
        const response = await mf.dispatchFetch(request.url(),{headers:await request.allHeaders()});
        if (!response.ok) return route.continue();
        const data = await response.json();
        assert.ok(Array.isArray(data.items));
        await route.fulfill({json:{...data,items:data.items.filter(item=>item.id!==parentId)}});
      };
      await page.route(graphRoute,omitParent);
      try {
        await page.goto(social+id);
        if (room==="forum") await panel.getByRole("button",{name:"All posts",exact:true}).click();
        await panel.getByText("See you there").waitFor();
        assert.equal(await panel.locator("li").count(),1);
        await panel.getByRole("button",{name:"Go to original message",exact:true}).click();
        await loadedParent.waitFor();
        assert.equal(await panel.locator("li").first().getAttribute("id"),parentId);
      } finally {
        await page.unroute(graphRoute,omitParent);
      }
      await page.goto(social+id+"&dns=target.example");
      await page.locator("body[data-state=ready]").waitFor();
      assert.equal(await panel.count(),0);
      console.log("Verified public and local",room);
    }
    assert.equal(publicPosts.length, 6);
    assert.deepEqual(publicViewers,Array(6).fill(actor.id));
    for (const app of ["vault","obsidian"]) {
      await page.goto(social+app+"&room=weekly");
      await page.locator("body[data-state=ready]").waitFor();
      assert.equal(await page.locator("[data-public-room] .public-composer textarea").count(),0);
    }

    // Oracle: inserting an opening deal never publishes the game, moves or
    // room settings. Both social surfaces replay the same first roll.
    const deal = social+"shutter-nine&seed=2718";
    await page.goto(deal+"&room=weekly&extra=omit");
    await page.locator('body[data-state="ready"]').waitFor();
    const opening = await page.textContent("#records");
    await page.click('#keys [data-key="x"]');
    const roll = await page.textContent("#records");
    assert.notEqual(roll,opening,"the sender made a move before sharing");
    const discussion = page.locator("[data-public-room]");
    await page.getByRole("button",{name:"Options",exact:true}).click();
    await page.locator('#cabinet-tools[aria-expanded="true"]').waitFor();
    await discussion.locator("summary").first().click();
    await discussion.locator(".public-composer textarea").fill("Try this roll");
    const insert = discussion.getByRole("button",{name:"Insert starting deal"});
    await insert.click();
    const text = "Try this roll\n"+deal;
    await page.waitForFunction(expected =>
      document.querySelector("[data-public-room]").shadowRoot.querySelector(".public-composer textarea").value===expected,text);
    assert.equal(publicPosts.length,6);
    await discussion.locator(".public-composer button[type=submit]").click();
    await discussion.getByText("Posted publicly.").waitFor();
    assert.equal(publicPosts.at(-1).room,"weekly");
    assert.equal(publicPosts.at(-1).text,text);
    for (const app of ["irc","phpbb"]) {
      await page.goto(social+app+"&room=weekly");
      const play = panel.getByRole("link",{name:"Play Shutter Nine · same deal"});
      await play.waitFor();
      assert.equal(await play.getAttribute("href"),deal);
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    }
    // The publisher autosaves under the deal seed. A recipient has an
    // independent session and must see the opening, never the saved move.
    const recipient = await page.context().browser().newPage({
      ignoreHTTPSErrors:true, serviceWorkers:"block",
    });
    try {
      recipient.on("pageerror", err => errors.push(err.message));
      await recipient.goto(deal);
      await recipient.locator('body[data-state="ready"]').waitFor();
      assert.equal(await recipient.textContent("#records"),opening);
      await recipient.click('#keys [data-key="x"]');
      assert.equal(await recipient.textContent("#records"),roll);
    } finally {
      await recipient.close();
    }
    assert.equal(publicPosts.length,7);
    console.log("Verified explicit public challenge and reproducible first roll");

    // Oracle: another tab signs out while both a topic and a reply
    // are unsent. Refresh must clear the visible and stashed drafts.
    const draftTab = await page.context().newPage();
    try {
      await draftTab.goto(social+"phpbb");
      const room = draftTab.locator("[data-public-room][data-primary]");
      // The room draft parked above reopens the composer automatically.
      // The New topic button is hidden while the saved draft is visible.
      const topic = room.locator(".public-composer textarea");
      await topic.waitFor();
      assert.equal(await topic.inputValue(),"Unfinished room draft");
      await room.locator('input[aria-label="Topic title"]').fill("Private draft title");
      await room.locator(".public-composer textarea").fill("Unfinished topic");
      await room.getByText("Reply", {exact:true}).click();
      await room.locator(".public-composer textarea").fill("Unfinished reply");
      await page.goto(home);
      await page.bringToFront();
      await signedIn(true);
      await page.click("#account");
      await signedIn(false);
      await room.getByText("Refresh", {exact:true}).click();
      await room.getByText("Sign in at Launchpad to post").waitFor();
      await room.getByText("Account changed. Unsent drafts were cleared.").waitFor();
      assert.equal(await room.locator(".public-composer textarea").isVisible(),false);
      assert.equal(await room.getByRole("button",{name:"Reply",exact:true}).count(),0);
      await room.getByText("Read full message").click();
      await room.getByText("Weekend project").waitFor();
      assert.equal(await room.locator(".public-composer textarea").inputValue(), "");
      assert.equal(await room.locator('input[aria-label="Topic title"]').inputValue(), "");
      await page.bringToFront();
      await page.click("#account");
      await page.click("#login");
      await signedIn(true);
      await room.getByText("Refresh", {exact:true}).click();
      // Returning to an empty room draft requires reopening the editor.
      await room.locator(".write-topic").click();
      await room.locator('input[aria-label="Topic title"]:visible').waitFor();
      assert.equal(await room.locator(".public-composer textarea").inputValue(), "");
      assert.equal(await room.locator('input[aria-label="Topic title"]').inputValue(), "");
      await room.getByText("Reply", {exact:true}).click();
      assert.equal(await room.locator(".public-composer textarea").inputValue(), "");
      const records = await graphPage(mf, {room:"forum"});
      assert.equal(records.items.length, 2);
      console.log("Verified interrupted replies, exact paging and draft reset on account change");
    } finally {
      await draftTab.close();
    }
    // Oracle: an empty poll need not replace the existing message. The
    // same card follows sign-out and sign-in, with no parked reply restored.
    const chatTab = await page.context().newPage();
    try {
      chatTab.on("pageerror", err => errors.push(err.message));
      await chatTab.clock.install();
      await chatTab.goto(social+"irc&room=weekly");
      const room = chatTab.locator("[data-public-room][data-primary]");
      const reply = room.getByRole("button",{name:"Reply",exact:true});
      const author = room.locator("li .stamp strong");
      await reply.waitFor();
      const original = await author.elementHandle();
      assert.equal(await author.textContent(),"You");
      await reply.click();
      await room.locator(".public-composer textarea").fill("Parked reply");
      await room.getByText("Cancel reply").click();
      const poll = async () => {
        await chatTab.bringToFront();
        await room.locator("ol").evaluate(list => {
          list.getRootNode().activeElement?.blur();
          list.scrollTop = 0;
        });
        const [response] = await Promise.all([
          chatTab.waitForResponse(res => {
            const url = new URL(res.url());
            return url.pathname==="/try/graph/api" && url.searchParams.has("after");
          }, {timeout:8000}),
          chatTab.clock.fastForward(31000),
        ]);
        const update = await response.json();
        assert.deepEqual(update.items,[]);
        return update.viewer;
      };
      await page.bringToFront();
      await page.click("#account");
      await signedIn(false);
      assert.equal(await poll(),null);
      await room.getByText("Account changed. Unsent drafts were cleared.").waitFor();
      assert.equal(await reply.count(),0);
      assert.notEqual(await author.textContent(),"You");
      // The public alias replaces "You" for guests. Verify its actual
      // account binding without requiring an ID disclosure in the tooltip.
      const badge = room.locator("li .stamp .id-person");
      await badge.getByText("Otter 32",{exact:true}).waitFor();
      assert.equal(await badge.evaluate(async node=>{
        const people = await import("/try/community/people.mjs");
        return people.badgeOwner(node);
      }),actor.id);
      assert.equal(await badge.getAttribute("title"),"Otter 32");
      assert.ok(!(await badge.innerText()).includes(actor.id.slice(-8)));
      assert.equal(await author.getAttribute("title"),null);
      await page.bringToFront();
      await page.click("#account");
      await page.click("#login");
      await signedIn(true);
      assert.equal(await poll(),actor.id);
      await reply.click();
      assert.ok(await original.evaluate(node => node.isConnected));
      assert.equal(await author.textContent(),"You");
      assert.equal(await room.locator(".public-composer textarea").inputValue(),"");
      assert.equal((await graphPage(mf,{room:"weekly"})).items.length,1);
      console.log("Verified empty chat polls refresh authors, reply controls and parked drafts");
    } finally {
      await chatTab.close();
    }
    // Drop the connection after a real commit. The automatic retry must
    // keep the exact delivery identity, even when the reply already exists.
    await page.goto(social+"irc&room=weekly");
    await panel.getByRole("button",{name:"Reply",exact:true}).click();
    await panel.locator(".public-composer textarea").fill("See you there");
    const sent = publicPosts.length;
    const interrupted = await interruptReply(page,panel,"after commit",true);
    assert.equal(await page.evaluate(()=>navigator.onLine),false);
    const outbox = () => page.evaluate(()=>JSON.parse(localStorage.getItem("id.launchpad.outbox.v1") || "[]"));
    const queued = await outbox();
    assert.equal(queued.length,1);
    assert.equal(queued[0].kind,"public");
    assert.equal(queued[0].room,"weekly");
    assert.equal(queued[0].viewer,actor.id);
    assert.deepEqual(queued[0].payload,interrupted);
    assert.deepEqual(publicPosts.slice(sent),[interrupted]);
    const replies = () => graphPage(mf,{room:"weekly",thread:interrupted.replyTo});
    const saved = (await replies()).items;
    assert.equal(saved.length,1);
    assert.equal(saved[0].text,"See you there");
    await page.context().setOffline(false);
    await panel.getByText("Posted publicly.",{exact:true}).waitFor();
    assert.deepEqual(publicPosts.slice(sent),[interrupted,interrupted]);
    assert.deepEqual(publicViewers.slice(sent),[actor.id,actor.id]);
    assert.deepEqual(await outbox(),[]);
    assert.deepEqual((await replies()).items.map(row=>row.id),[saved[0].id]);
    console.log("Verified an interrupted public reply drains from the outbox without a duplicate");
    nextScenario();
    // Create a second resident credential last. Chromium's virtual
    // authenticator automatically picks a credential, while the earlier
    // chat checks need the original author on every returning sign-in.
    // Oracle: two verified passkeys keep separate libraries and can be
    // switched only after an explicit linking confirmation.
    await page.goto(home+"?account=1&manage=1");
    await page.click("#link-id");
    await page.click("#login");
    await page.getByText("2 · Prove your other ID").waitFor();
    await page.locator("#google > button").waitFor(); // Do not consume the linking approval.
    await page.click("#register");
    await page.locator("#confirm-link").waitFor();
    assert.equal((await catalog()).actor.id,actor.id);
    await page.click("#confirm-link");
    await page.locator("#switch-1").waitFor();
    assert.ok(await page.locator("#modal").evaluate(el=>el.scrollWidth<=el.clientWidth));
    await Promise.all([page.waitForEvent("load"),page.click("#switch-1")]);
    await signedIn(true);
    const second=await catalog();
    assert.notEqual(second.actor.id,actor.id);
    assert.deepEqual(second.library,[]);
    await page.click("#manage-ids");
    await Promise.all([page.waitForEvent("load"),page.click("#switch-0")]);
    await signedIn(true);
    assert.deepEqual((await catalog()).library,restored.library);
    await page.click("#manage-ids");
    page.once("dialog",d=>d.accept());
    await page.click("#unlink-1");
    await page.locator("#unlink-1").waitFor({state:"detached"});
    await page.locator("#link-id").waitFor();
    assert.equal(await page.locator("#switch-1").count(),0);
    await page.click("#close");
    console.log("Verified passkey linking, separate libraries, switching and disconnect");

    assert.deepEqual(errors, []);
    console.log("Verified guest access, passkey registration, R2 publication, download and returning publisher");
  } catch (error) {
    console.error("Public Launchpad test", errors, await page.locator("#notice,.pub-error,[role=alert],.room-footer > [role=status]").allTextContents());
    throw error;
  }
}

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
let browser;
try {
  // Real HTTPS requests preserve File bodies and Set-Cookie processing.
  // Trust the local Miniflare certificate only in this disposable context.
  const {port} = await mf.ready;
  browser = await chromium.launch({
    executablePath: process.env.CHROME_BIN,
    args: ["--no-proxy-server", "--host-resolver-rules=MAP id.test 127.0.0.1:" + port + ", MAP * ~NOTFOUND"],
  });
  const context = await browser.newContext({ignoreHTTPSErrors: true, serviceWorkers: "block"});
  await androidBrowser(browser);
  await androidGoogle(browser,await nativeReturn(browser));
  if (!googleOnly) {
    nextScenario();
    await exercise(await context.newPage(), mf);
  }
} finally {
  await browser?.close();
  await mf.dispose();
}
