// Usage: node test/live-chat-browser.mjs after staging the browser apps.
// Exercise the real player, CSP, WebSockets, session cookies, D1 and R2 on
// an isolated HTTPS origin. Only the local test host resolves in Chromium.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { origin, signIn } from "./launchpad-fixture.mjs";

if (process.argv.length !== 2) throw Error("usage: node test/live-chat-browser.mjs");
const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const { outputFiles } = await build({
  entryPoints:["src/public.ts"], format:"esm", bundle:true,
  write:false, external:["cloudflare:*","node:*"],
});
const mime = {html:"text/html",js:"text/javascript",mjs:"text/javascript",css:"text/css",
  wasm:"application/wasm",json:"application/json"};
async function assets(req) {
  const path = new URL(req.url).pathname;
  if (!path.startsWith("/try/")) return new Response(null,{status:404});
  const file = "built" + path + (path.endsWith("/") ? "index.html" : "");
  try {
    return new Response(await readFile(file),{
      headers:{"content-type":mime[file.split(".").pop()] || "application/octet-stream"},
    });
  } catch (error) {
    if (error.code === "ENOENT") return new Response(null,{status:404});
    throw error;
  }
}
const options = {
  host:"127.0.0.1", port:0, https:true, cf:{},
  workers:[{
    name:"launchpad", modules:[{type:"ESModule",path:"public.mjs",contents:outputFiles[0].text}],
    compatibilityDate:"2026-10-01", compatibilityFlags:["nodejs_compat"],
    durableObjects:{STORE:{className:"PublicLaunchpad",useSQLite:true}},
    serviceBindings:{STARTER:assets}, d1Databases:{GRAPH:"chat-test"},
    r2Buckets:["GRAPH_BLOBS","PACKAGES"],
  }],
};
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
const player = origin + "/try/player/?app=";
const errors = [];
let browser;
async function client(app, {fallback=false}={}) {
  const context = await browser.newContext({
    ignoreHTTPSErrors:true, serviceWorkers:"block", isMobile:true, hasTouch:true,
    viewport:{width:360,height:800},
  });
  const {cookie,actor} = await signIn(mf);
  const i = cookie.indexOf("=");
  await context.addCookies([{name:cookie.slice(0,i),value:cookie.slice(i+1),
    url:origin+"/",secure:true,httpOnly:true,sameSite:"Strict"}]);
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  const frames = [], writes = [];
  page.on("pageerror",e=>errors.push(e.message));
  page.on("console",msg=>{ if (msg.type()==="error") console.warn(msg.text().slice(0,180)); });
  page.on("websocket",socket=>{
    const url = new URL(socket.url());
    if (url.pathname !== "/try/graph/live") return;
    const room = url.searchParams.get("room");
    socket.on("framereceived",({payload})=>frames.push({room,data:String(payload)}));
  });
  page.on("request",req=>{
    if (req.url()===origin+"/try/graph/api" && req.method()==="POST") writes.push(req.postDataJSON());
  });
  if (fallback) await page.addInitScript(()=>Object.defineProperty(window,"WebSocket",{value:undefined}));
  await page.goto(player+app);
  const panel = page.locator("[data-public-room][data-primary]");
  const form = panel.locator(".public-composer");
  const input = form.locator("textarea:enabled");
  const rows = panel.locator("li[data-seq]");
  const ready = async()=>{
    await input.waitFor();
    if (!fallback && app.startsWith("chat"))
      await panel.locator(".chat-connection[data-state=live]").waitFor();
  };
  await ready();
  return {page,panel,form,input,rows,frames,writes,actor,ready};
}

async function photo(client) {
  const img = client.rows.locator("img");
  await img.waitFor();
  await img.scrollIntoViewIfNeeded();
  const result = await img.evaluate(async image=>{
    await image.decode();
    return [image.naturalWidth,image.naturalHeight,image.currentSrc];
  });
  assert.deepEqual(result.slice(0,2),[1600,1067]);
  assert.ok(await img.evaluate(image=>{
    const {width,height,left,right} = image.getBoundingClientRect();
    return width>100 && height>60 && left>=0 && right<=innerWidth+1;
  }),"The photo must be visible and fit the mobile screen");
  assert.ok(await client.page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth+1));
  return result[2];
}

// Oracle: editing an existing picture stays local until Send. The original
// download, the on-screen markup and the new graph object are checked separately.
async function editPhoto(reader,sender,src) {
  const {page,rows,form,writes} = reader;
  const viewer = page.locator("dialog.picture-viewer[open]");
  const stage = viewer.locator(".picture-stage[data-zoom][data-x][data-y]");
  const control = name=>viewer.getByRole("button",{name,exact:true});
  const tap = name=>control(name).tap();
  const pose = ()=>stage.evaluate(async node=>{
    await new Promise(resolve=>requestAnimationFrame(resolve));
    return [node.dataset.zoom,node.dataset.x,node.dataset.y].map(Number);
  });
  const open = async()=>{
    await rows.locator("img").first().tap();
    await stage.locator("canvas").first().waitFor();
    assert.deepEqual(await pose(),[1,0,0]);
  };
  // Use coordinates relative to the fitted canvas area on a phone screen.
  const drag = async(x1,y1,x2,y2)=>{
    await stage.scrollIntoViewIfNeeded();
    const {x,y,width,height} = await stage.boundingBox();
    await page.mouse.move(x+width*x1,y+height*y1);
    await page.mouse.down();
    await page.mouse.move(x+width*x2,y+height*y2,{steps:12});
    await page.mouse.up();
  };
  await open();
  await tap("Zoom in");
  const [zoom] = await pose();
  assert.ok(zoom>1);
  await drag(.45,.45,.65,.55);
  const [,dx,dy] = await pose();
  assert.ok(Math.hypot(dx,dy)>1,"Zoomed picture did not move");
  await tap("Zoom out");
  assert.ok((await pose())[0]<zoom);
  await tap("Zoom in");
  await tap("Fit");
  assert.deepEqual(await pose(),[1,0,0]);
  await tap("Close");
  await viewer.waitFor({state:"hidden"});

  await open();
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    control("Download").or(viewer.getByRole("link",{name:"Download",exact:true})).tap(),
  ]);
  assert.equal(await download.failure(),null);
  const bytes = await readFile(await download.path());
  const dimensions = await page.evaluate(async data=>{
    const image = await createImageBitmap(new Blob([Uint8Array.from(atob(data),c=>c.charCodeAt(0))]));
    try { return [image.width,image.height]; }
    finally { image.close(); }
  },bytes.toString("base64"));
  assert.deepEqual(dimensions,[1600,1067]);
  await tap("Crop");
  await drag(.26,.40,.74,.60);
  await tap("Apply crop");
  await tap("Draw");
  const pixels = ()=>stage.evaluate(async node=>{
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
    const sample = document.createElement("canvas");
    sample.width = sample.height = 100;
    for (const layer of node.querySelectorAll("canvas"))
      sample.getContext("2d").drawImage(layer,0,0,100,100);
    return sample.toDataURL();
  });
  const before = await pixels();
  await drag(.32,.45,.68,.55);
  assert.ok(await pixels()!==before,"Pen stroke did not appear");
  await tap("Undo");
  assert.ok(await pixels()===before,"Undo did not remove the pen stroke");
  await drag(.33,.54,.67,.46);
  assert.ok(await pixels()!==before,"Pen stroke after Undo did not appear");
  await tap("Add to message");
  await viewer.waitFor({state:"hidden"});
  await form.locator(".picture-preview canvas").waitFor({state:"attached"});
  assert.equal(writes.length,1,"Editing must not publish a picture automatically");
  await form.locator("button[type=submit]").tap();
  const photos = sender.rows.locator("img");
  const copy = photos.nth(1);
  await copy.waitFor();
  await copy.scrollIntoViewIfNeeded();
  const edited = await copy.evaluate(async img=>{
    await img.decode();
    return [img.currentSrc,img.naturalWidth,img.naturalHeight];
  });
  assert.equal(writes.length,2);
  assert.notEqual(edited[0],src);
  assert.ok(edited[1]>0 && edited[1]<1600 && edited[2]>0 && edited[2]<1067,"Expected a smaller crop");
  assert.equal(await photos.first().evaluate(img=>img.currentSrc),src);
  console.log("Verified tap to open, zoom, pan, fit, download, crop, markup, undo and explicit repost");
}

// Oracle: an unreachable room never gains a composer, even with a valid
// session. A real read can override a false network hint only in the hosted
// Android room. Reconnecting never sends a message or publishes a draft.
async function androidRoom() {
  const context = await browser.newContext({
    userAgent:"Mozilla/5.0 Android IDLaunchpadAndroid/1.0",
    ignoreHTTPSErrors:true, serviceWorkers:"block", isMobile:true, hasTouch:true,
    viewport:{width:360,height:760},
  });
  try {
    await context.addInitScript(()=>Object.defineProperty(navigator,"onLine",{value:false}));
    const page = await context.newPage();
    page.setDefaultTimeout(12000);
    page.on("pageerror",e=>errors.push(e.message));
    let blocked=true, reads=0, writes=0;
    await page.route(/\/try\/graph\/api(?:\?|$)/,route=>{
      const request=route.request();
      if (request.method()==="POST") writes++;
      else reads++;
      return blocked ? route.abort("internetdisconnected") : route.continue();
    });
    const panel=page.locator("[data-public-room][data-primary]");
    const input=panel.locator(".public-composer textarea:enabled");
    const refresh=panel.getByRole("button",{name:"Refresh",exact:true});
    await page.goto(player+"irc&room=android");
    await panel.getByText(/Check your connection and tap Refresh/).waitFor();
    assert.equal(await input.isVisible(),false);
    assert.equal(reads,1);
    blocked=false;
    await refresh.tap();
    const link=panel.locator(".login");
    await link.waitFor();
    assert.match(await link.innerText(),/Sign in to this app to post/);
    assert.equal(await link.getAttribute("href"),"/try/store/?signin=1");
    assert.equal(await link.getAttribute("target"),"_self");
    assert.equal(await input.isVisible(),false);
    const {cookie}=await signIn(mf);
    const i=cookie.indexOf("=");
    await context.addCookies([{name:cookie.slice(0,i),value:cookie.slice(i+1),
      url:origin+"/",secure:true,httpOnly:true,sameSite:"Strict"}]);
    await refresh.tap();
    await input.waitFor();
    await panel.locator(".chat-connection[data-state=live]").waitFor();
    assert.equal(await page.evaluate(()=>navigator.onLine),false);
    assert.equal(writes,0);
    await input.fill("From the Android room");
    await panel.getByRole("button",{name:"Send",exact:true}).tap();
    await panel.locator("li[data-seq]").filter({hasText:"From the Android room"}).waitFor();
    assert.equal(writes,1);
    await page.reload();
    await input.waitFor();
    await panel.locator("li[data-seq]").filter({hasText:"From the Android room"}).waitFor();
    assert.equal(writes,1);
    await page.goto(player+"forums&room=android");
    await input.waitFor();
    const before=reads;
    for (const query of ["offline=1","peer=other"]) {
      await page.goto(player+"chat&"+query);
      assert.equal(await panel.count(),0);
      assert.equal(reads,before);
      assert.equal(writes,1);
    }
    console.log("Verified Android room retry, sign-in, one explicit post, reload and private target isolation");
  } finally {
    await context.close();
  }
}

async function exercise() {
  await androidRoom();
  const sender = await client("chat");
  const reader = await client("chat");
  const other = await client("chat&room=elsewhere");
  assert.notEqual(reader.actor,sender.actor);
  // Oracle: the second browser can keep composing while a real message
  // arrives via a room-scoped hint, without a click or a full reload.
  await reader.input.fill("A draft in progress");
  await reader.input.evaluate(el=>el.setSelectionRange(2,7));
  await sender.input.fill("Hello");
  await sender.input.press("Shift+Enter");
  await sender.input.pressSequentially("there");
  assert.equal(await sender.input.inputValue(),"Hello\nthere");
  assert.equal(sender.writes.length,0);
  await sender.input.press("Enter");
  await reader.rows.filter({hasText:"Hello there"}).waitFor({timeout:5500});
  assert.equal(await reader.input.inputValue(),"A draft in progress");
  assert.deepEqual(await reader.input.evaluate(el=>[el.selectionStart,el.selectionEnd]),[2,7]);
  assert.equal(sender.writes.length,1);
  assert.equal(sender.writes[0].text,"Hello\nthere");
  assert.equal(reader.writes.length,0);
  assert.ok(reader.frames.some(f=>f.room==="chat" && JSON.parse(f.data).type==="changed"));
  await reader.input.fill("Welcome");
  await reader.input.press("Enter");
  await sender.rows.filter({hasText:"Welcome"}).waitFor({timeout:5500});
  for (const client of [sender,reader]) {
    await client.rows.nth(1).waitFor();
    const ids = await client.rows.evaluateAll(nodes=>nodes.map(node=>Number(node.dataset.seq)));
    assert.ok(ids.length===2 && ids[0]<ids[1],JSON.stringify(ids));
  }
  assert.equal(await other.rows.count(),0);
  for (const {room,data} of other.frames) {
    assert.equal(room,"elsewhere");
    assert.deepEqual(JSON.parse(data),{type:"ready"});
  }
  for (const {data} of reader.frames) {
    const notice = JSON.parse(data);
    assert.ok(["ready","changed"].includes(notice.type));
    assert.deepEqual(Object.keys(notice),["type"]);
  }
  console.log("Verified live bidirectional chat while typing, chronological messages and isolated notifications");

  // Oracle: a captionless upload decodes into real pixels in another
  // account. The image still loads in both Chat and Forums after reload.
  const jpeg = await sender.page.evaluate(()=>{
    const photo = document.createElement("canvas");
    photo.width=2160;
    photo.height=1440;
    const ctx = photo.getContext("2d");
    const sky = ctx.createLinearGradient(0,0,0,1440);
    sky.addColorStop(0,"#205883");
    sky.addColorStop(1,"#e6ac81");
    ctx.fillStyle=sky;
    ctx.fillRect(0,0,2160,1440);
    ctx.fillStyle="#ffdb7a";
    ctx.beginPath();
    ctx.arc(1650,910,250,0,Math.PI*2);
    ctx.fill();
    return photo.toDataURL("image/jpeg").split(",")[1];
  });
  await sender.input.waitFor();
  assert.equal(await sender.input.inputValue(),"");
  await sender.form.locator("input[type=file]").setInputFiles({
    name:"private-name.jpg",mimeType:"image/jpeg",buffer:Buffer.from(jpeg,"base64"),
  });
  await sender.form.locator("button[type=submit]").tap();
  const src = await photo(reader);
  assert.equal(await photo(sender),src);
  assert.equal(sender.writes.length,2);
  assert.ok(!JSON.stringify(sender.writes).includes("private-name.jpg"));
  for (const client of [sender,reader]) {
    await client.page.reload();
    await client.ready();
    assert.equal(await photo(client),src);
  }
  await other.page.goto(player+"forums&room=chat");
  await other.panel.getByRole("button",{name:"All posts",exact:true}).tap();
  assert.equal(await photo(other),src);
  await other.page.reload();
  await other.panel.getByRole("button",{name:"All posts",exact:true}).tap();
  assert.equal(await photo(other),src);
  console.log("Verified captionless picture upload, decoding and persistence in Chat and Forums");

  // Oracle: a client without WebSocket support catches up via graph
  // reads and does not resend or discard its unfinished reply.
  const fallback = await client("chat",{fallback:true});
  await fallback.input.fill("Keep me");
  await sender.input.fill("Fallback message");
  await sender.input.press("Enter");
  await fallback.rows.filter({hasText:"Fallback message"}).waitFor({timeout:12000});
  assert.equal(await fallback.input.inputValue(),"Keep me");
  assert.deepEqual(fallback.frames,[]);
  assert.deepEqual(fallback.writes,[]);
  assert.deepEqual(errors,[]);
  console.log("Verified HTTP fallback while composing");

  // A room can advance by more than one D1 page during a disconnect.
  // The foreground catches up without disrupting a reader in the middle.
  const {cookie} = await signIn(mf);
  async function emit(n) {
    const response=await mf.dispatchFetch(origin+"/try/graph/api",{
      method:"POST",headers:{origin,cookie,"content-type":"application/json"},
      body:JSON.stringify({room:"scroll",text:"Update "+n,nonce:crypto.randomUUID()}),
    });
    assert.ok(response.ok,String(response.status));
  }
  await emit(0);
  const archive=await client("chat&room=scroll");
  await archive.rows.nth(0).waitFor();
  await archive.input.fill("Still drafting");
  const first=await archive.rows.first().elementHandle();
  const ctx=archive.page.context();
  await ctx.setOffline(true);
  await archive.panel.locator(".chat-connection[data-state=paused]").waitFor();
  for (let n=1;n<=26;n++) await emit(n);
  await ctx.setOffline(false);
  await archive.ready();
  await archive.rows.nth(26).waitFor();
  assert.ok(await first.evaluate(el=>el.isConnected),"reconnect preserves the original row");
  assert.equal(await archive.input.inputValue(),"Still drafting");
  assert.deepEqual(archive.writes,[]);
  await archive.input.fill("");
  assert.deepEqual(await archive.rows.locator("p").allTextContents(),
    Array.from({length:27},(_,n)=>"Update "+n));
  const log=archive.panel.getByRole("log");
  await log.evaluate(el=>{el.scrollTop=75;el.dispatchEvent(new Event("scroll"));});
  await emit(27);
  const jump=archive.panel.locator(".chat-jump");
  await jump.waitFor();
  assert.equal(await log.evaluate(el=>el.scrollTop),75);
  await jump.tap();
  assert.ok(await log.evaluate(el=>el.scrollHeight-el.scrollTop-el.clientHeight<3));
  await archive.page.reload();
  await archive.ready();
  await archive.panel.getByText("Earlier messages",{exact:true}).tap();
  await archive.rows.nth(27).waitFor();
  assert.deepEqual(await archive.rows.locator("p").allTextContents(),
    Array.from({length:28},(_,n)=>"Update "+n));
  console.log("Verified gap-free 26-message catch-up, scroll anchoring, jump to latest and history paging");
  await editPhoto(reader,sender,src);
  assert.deepEqual(errors,[]);
}

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
try {
  const {port} = await mf.ready;
  browser = await chromium.launch({
    executablePath:process.env.CHROME_BIN,
    args:["--no-proxy-server","--ignore-certificate-errors",
      "--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND"],
  });
  await exercise();
} catch (error) {
  console.error("Chat browser errors",errors);
  throw error;
} finally {
  await browser?.close();
  await mf.dispose();
}
