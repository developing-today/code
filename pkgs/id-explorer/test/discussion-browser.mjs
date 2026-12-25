// Run with CHROME_BIN pointing to Chromium and playwright-core installed.
// An isolated public host exercises the real injected panel, session,
// SQLite, D1 and R2 without building the unrelated Roc catalog.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { build } from "esbuild";
import { chromium } from "playwright-core";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const { outputFiles } = await build({
  entryPoints: ["src/public.ts"], format: "esm", bundle: true,
  write: false, external: ["cloudflare:*", "node:*"],
});
const packModule=(await build({entryPoints:["graph/pack.mjs"],format:"esm",bundle:true,write:false})).outputFiles[0].text;
const origin = "https://id.test";
// Exercise the shipped CSP. A placeholder head misses policies that can
// block images even when the Worker returned a valid public raster.
const playerHead = (await readFile("player/index.html","utf8")).split("</head>")[0]
  .replace(/<link\b[^>]*>|<script\b[^>]*><\/script>/gi,"");
async function assets(req) {
  const path = new URL(req.url).pathname;
  if (path === "/try/graph/pack.mjs") return new Response(packModule,{headers:{"content-type":"text/javascript"}});
  if (path === "/try/signal/") return new Response("<!doctype html><body><header>Signal</header></body>",
    {headers:{"content-type":"text/html"}});
  if (path === "/try/player/") return new Response(playerHead + '</head><body><main><div id="status"></div><aside data-public-room></aside></main></body></html>',
    {headers:{"content-type":"text/html"}});
  if (!/^\/try\/community\/[a-z-]+\.(css|mjs)$/.test(path)) return new Response(null,{status:404});
  return new Response(await readFile("."+path.slice(4)),{headers:{"content-type":path.endsWith("css") ? "text/css" : "text/javascript"}});
}
const options = {
  host: "127.0.0.1", port: 0, https: true, cf: {},
  workers: [{
    name: "launchpad",
    modules: [{type: "ESModule", path: "public.mjs", contents: outputFiles[0].text}],
    compatibilityDate: "2026-10-01",
    compatibilityFlags: ["nodejs_compat"],
    bindings: { GOOGLE_CLIENT_ID:"123456789-demo.apps.googleusercontent.com" },
    durableObjects: {STORE: {className: "PublicLaunchpad", useSQLite: true}},
    serviceBindings: {STARTER: assets},
    d1Databases: {GRAPH:"demo-test"},
    r2Buckets: {GRAPH_BLOBS:"public-test", PACKAGES: "launchpad-test-packages"},
  }],
};

async function exercise(page) {
  page.setDefaultTimeout(9000);
  await page.setViewportSize({width:360,height:800});
  const errors = [], publicWrites = [];
  page.on("pageerror",e=>errors.push(e.message));
  page.on("request",r=>{
    if (r.method()==="POST" && r.url().startsWith(origin+"/try/graph/api")) publicWrites.push(r.postDataJSON());
  });
  const player = origin+"/try/player/?app=";
  await page.goto(player+"irc&dns=test");
  assert.equal(await page.locator("[data-primary]").count(),0);
  await page.evaluate(async () => {
    const auth = async cmd => {
      const response = await fetch("/try/store/auth",{method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify(cmd)});
      if (!response.ok) throw Error(await response.text());
      return response.json();
    };
    const hex = bytes => Array.from(new Uint8Array(bytes),x=>x.toString(16).padStart(2,"0")).join("");
    const {ticket,options} = await auth({op:"key"});
    const keys = await crypto.subtle.generateKey("Ed25519",false,["sign","verify"]);
    const id = hex(await crypto.subtle.exportKey("raw",keys.publicKey));
    const signature = hex(await crypto.subtle.sign("Ed25519",keys.privateKey,new TextEncoder().encode(options.challenge)));
    await auth({op:"finish",ticket,response:{id,signature}});
  });
  const panel = page.locator("[data-public-room]");
  const compose = panel.locator(".public-composer");
  const submit = async text => {
    await compose.locator("textarea").fill(text);
    await compose.locator("[type=submit]").click();
    await panel.getByText("Posted publicly.",{exact:true}).waitFor();
  };
  const follow = async anchor=>page.goto(new URL(await anchor.getAttribute("href"),origin).href);
  try {
    // Oracle: a cross-app switch preserves the original target and raster.
    const target = "https://example.invalid/maps?q=4#dock";
    await page.goto(player+"irc&room=links&target="+encodeURIComponent(target));
    await compose.locator("textarea").waitFor();
    assert.equal(await panel.locator(".room-options").isVisible(),false);
    assert.ok(await panel.locator(".chat-window").evaluate(feed=>{
      const box=feed.getBoundingClientRect();
      const input=feed.getRootNode().querySelector(".public-composer textarea").getBoundingClientRect();
      return box.height>=innerHeight*0.4 && box.bottom<=input.top && input.bottom<=innerHeight+1;
    }),"Chat should leave space to read above its composer");
    await compose.getByText("Add category or image").click();
    await compose.getByLabel("Post category").fill("maps");
    const pixel = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=","base64");
    // Pasting a picture creates a local preview and permits a picture-only
    // message. Removing it restores validation and leaves no public write.
    const message = compose.locator("textarea");
    assert.ok(await message.evaluate(node=>node.required));
    await message.evaluate((node,encoded)=>{
      const data = new DataTransfer();
      const bytes = Uint8Array.from(atob(encoded), c=>c.charCodeAt(0));
      data.items.add(new File([bytes],"pasted.png",{type:"image/png"}));
      node.dispatchEvent(new ClipboardEvent("paste",{clipboardData:data,cancelable:true,bubbles:true}));
    },pixel.toString("base64"));
    const thumbnail = compose.locator(".picture-preview canvas");
    await thumbnail.waitFor({state:"attached"});
    assert.equal(await message.evaluate(node=>node.required),false);
    await compose.getByText("Remove image",{exact:true}).click();
    assert.ok(await message.evaluate(node=>node.required));
    assert.equal(await thumbnail.count(),0);
    assert.equal(publicWrites.length,0);
    await compose.locator("[type=file]").setInputFiles({name:"local.png",mimeType:"image/png",buffer:pixel});
    await thumbnail.waitFor({state:"attached"});
    assert.equal(await message.evaluate(node=>node.required),false);
    const imageToggle=compose.locator(".reader-attachment > summary");
    await imageToggle.click();
    assert.ok(await imageToggle.evaluate(el=>parseFloat(getComputedStyle(el).fontSize)>0 &&
      el.textContent.includes("Image attached")),"Collapsed attachments must stay visible before posting");
    await submit("Maps from chat");
    assert.equal(await thumbnail.count(),0);
    assert.ok(await message.evaluate(node=>node.required));
    assert.equal(publicWrites[0].target,target);
    assert.equal(JSON.stringify(publicWrites).includes("local.png"),false);
    const raster = panel.locator("li img");
    await raster.scrollIntoViewIfNeeded();
    const src = await raster.evaluate(async img=>{ await img.decode(); return img.currentSrc; });
    assert.ok(src.startsWith(origin+"/try/graph/api?image="));
    // Simulate an intermittent failure on the first cross-app read. Retry
    // must load the same graph object without republishing the message.
    await page.route(url=>url.pathname==="/try/graph/api" && url.searchParams.has("image"),
      route=>route.fulfill({status:503,body:"Unavailable"}),{times:1});
    await follow(panel.getByText("Read as forum"));
    await panel.getByText("Maps from chat",{exact:true}).waitFor();
    const original = await panel.locator("li").getAttribute("id");
    await panel.getByRole("button",{name:"Retry picture"}).click();
    assert.equal(await raster.evaluate(async img=>{ await img.decode(); return img.currentSrc; }),src);
    assert.equal(publicWrites.length,1);
    const tools=panel.getByRole("button",{name:"Tools",exact:true});
    assert.equal(await tools.getAttribute("aria-expanded"),"false");
    await tools.click();
    await panel.getByText("Filter posts").click();
    await panel.getByLabel("Filter by category").fill("maps");
    await panel.getByLabel("With images").check();
    await panel.getByRole("button",{name:"Apply",exact:true}).click();
    await panel.getByText("Maps from chat",{exact:true}).waitFor();
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await panel.getByRole("button",{name:"Reply",exact:true}).click();
    // Oracle: the feed and selected reply remain visible simultaneously
    // when a phone-sized viewport shrinks for the software keyboard.
    await page.setViewportSize({width:360,height:426});
    await message.fill("Keep my draft");
    await page.waitForFunction(()=>{
      const root=document.querySelector("[data-public-room]").shadowRoot;
      const input=root.querySelector(".public-composer textarea");
      const feed=root.querySelector(".room-feed ol").getBoundingClientRect();
      const field=input.getBoundingClientRect();
      return root.activeElement===input && field.bottom<=innerHeight+1 &&
        feed.top>=0 && feed.height>=72 && feed.bottom<=field.top;
    });
    assert.equal(await tools.getAttribute("aria-expanded"),"false");
    assert.equal(await message.inputValue(),"Keep my draft");
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    assert.equal(publicWrites.length,1);
    await page.setViewportSize({width:360,height:800});
    await submit("At the dock");
    assert.equal(publicWrites[1].replyTo,original);
    const comment = panel.locator("li").filter({hasText:"At the dock"});
    await comment.waitFor();
    const source = await comment.getAttribute("id");
    await comment.locator(".chat-more > summary").click();
    await follow(comment.getByText("Quote in forum"));
    await compose.locator("blockquote").getByText("At the dock",{exact:true}).waitFor();
    await compose.getByLabel("Topic title").fill("Meet up");
    await submit("Who's coming?");
    assert.equal(publicWrites[2].quote,source);
    assert.equal(publicWrites[2].room,"forum");
    await follow(panel.locator("li blockquote a").first());
    await panel.getByText("At the dock",{exact:true}).waitFor();
    assert.equal(await panel.locator("li").first().getAttribute("id"),source);
    assert.equal(new URL(page.url()).searchParams.get("target"),target);

    await panel.getByText("Quoted in Forum",{exact:true}).click();
    await panel.locator("li details blockquote").filter({hasText:"Meet up"}).waitFor();

    // Oracle: group content never reaches the public endpoint or address bar.
    const groups = panel.locator("details.circles");
    await groups.locator("summary").first().click();
    await groups.getByLabel("Group name").fill("Orchard");
    await groups.getByText("Create group",{exact:true}).click();
    await groups.getByRole("textbox",{name:"Group message",exact:true}).fill("For our crew only");
    await groups.getByText("Add group image",{exact:true}).click();
    await groups.getByLabel("Group image file").setInputFiles({name:"crew.png",mimeType:"image/png",buffer:pixel});
    await groups.getByLabel("Describe the group image").fill("Private pear");
    await groups.getByText("Send to group",{exact:true}).click();
    await groups.getByText("Show image",{exact:true}).click();
    await groups.locator("figure canvas").first().waitFor();
    await groups.getByText("Image references",{exact:true}).click();
    await groups.getByText("Close references",{exact:true}).click();
    await groups.getByText("Reply & view thread",{exact:true}).click();
    await groups.getByRole("textbox",{name:"Group message",exact:true}).fill("See you at five");
    await groups.getByText("Reply to group",{exact:true}).click();
    await groups.getByText("See you at five",{exact:true}).waitFor();
    assert.equal(publicWrites.length,3);
    assert.ok(!page.url().includes("Orchard"));
    // Oracle: a one-shot or saved pull imports only the named public topic.
    await page.goto(player+"irc&room=links&target="+encodeURIComponent(target));
    await panel.locator("li details.chat-more > summary").first().click();
    const graph=panel.locator("li details.object-tools").first();
    await graph.locator("summary").click();
    await graph.getByText("Load references").click();
    await graph.locator(".object-list").waitFor();
    const [pack]=await Promise.all([page.waitForEvent("download"),graph.getByText("Download references").click()]);
    assert.match(pack.suggestedFilename(),/^discussion-.*\.idgraph$/);
    const saved=panel.locator("details.follow-tools");
    await tools.click();
    await saved.locator("summary").first().click();
    await saved.getByText("Pull once",{exact:true}).click();
    await saved.getByText("Preview only. No copy was saved.",{exact:true}).waitFor();
    await saved.locator(".follow-current").getByLabel("Save image files").check();
    await saved.getByText("Follow this discussion",{exact:true}).click();
    await saved.getByText("Saved for offline reading.",{exact:true}).waitFor();
    await saved.getByText("Show saved image",{exact:true}).click();
    await saved.locator(".saved-posts canvas").waitFor();
    assert.equal(await saved.locator(".saved-body").count(),2);
    console.log("Verified references, preview, following and opt-in picture caching");

    // Oracle: independent embeds own their drafts and never rewrite the host.
    const address=page.url();
    await page.evaluate(async target=>{
      const {mountDiscussion}=await import("/try/community/embed.mjs");
      const slot=document.createElement("div");
      slot.id="app-slot";
      const other=document.createElement("id-discussion");
      other.setAttribute("target","id:app/elsewhere");
      other.setAttribute("mode","forum");
      document.body.append(slot,other);
      window.stopPanel=mountDiscussion(slot,{target,mode:"chat"});
    },target);
    const slot=page.locator("#app-slot");
    // A reply preview also contains this text. Require the actual post.
    await slot.locator("li p").filter({hasText:/^Maps from chat$/}).waitFor();
    const other=page.locator("id-discussion");
    // Both embeds share the signed-in session but have different targets.
    await other.getByText(/^No posts yet\./).waitFor();
    const otherDraft=other.locator(".public-composer textarea");
    await otherDraft.fill("Unsent in the other discussion");
    assert.equal(await slot.locator(".public-composer textarea").inputValue(),"");
    await slot.locator(".public-composer textarea").fill("Synced from inside the app");
    await slot.locator(".public-composer [type=submit]").click();
    await slot.getByText("Posted publicly.",{exact:true}).waitFor();
    assert.equal(publicWrites.length,4);
    assert.equal(publicWrites[3].target,target);
    assert.equal(publicWrites[3].text,"Synced from inside the app");
    assert.equal(await otherDraft.inputValue(),"Unsent in the other discussion");
    assert.equal(await other.locator("li").count(),0);
    assert.equal(page.url(),address);
    await page.evaluate(()=>{ window.stopPanel(); document.querySelector("id-discussion").remove(); });
    assert.equal(await slot.locator("aside").count(),0);
    console.log("Verified two simultaneous embeds, scoped publication and teardown");

    // A fresh page restores its subscriptions. No manual refresh is needed.
    await page.reload();
    // Wait for the transaction itself. A Promise returned from an async
    // predicate can be truthy before the underlying read has resolved.
    const latest=await page.evaluate(async target=>{
      const {createReplica}=await import("/try/community/replica.mjs");
      const reader=createReplica();
      let snapshot;
      for(let attempt=0;attempt<120;attempt++) {
        snapshot=await reader.read({room:"links",target});
        if (snapshot?.items[0]?.text==="Synced from inside the app") break;
        await new Promise(resolve=>setTimeout(resolve,125));
      }
      return snapshot?.items.map(row=>row.text);
    },target);
    assert.deepEqual(latest,["Synced from inside the app","At the dock","Maps from chat"]);
    await page.context().setOffline(true);
    await tools.click();
    await saved.locator("summary").first().click();
    await saved.getByText("Read saved posts",{exact:true}).click();
    await saved.locator(".saved-body").filter({hasText:"Synced from inside the app"}).waitFor();
    assert.equal(await saved.locator(".saved-body").count(),3);
    await saved.getByText("Unfollow",{exact:true}).click();
    await saved.getByText("Remove saved posts",{exact:true}).click();
    await saved.locator(".follow-card").waitFor({state:"detached"});
    await page.context().setOffline(false);
    console.log("Verified automatic catch-up across reload, offline reads and removal");
    await page.goto(origin+"/try/signal/?invite=not-for-posts");
    await page.locator("a[data-discuss-app]").click();
    await page.locator("dialog .linked-object").getByText("id:app/signal",{exact:true}).waitFor();
    await page.getByText("Back to app",{exact:true}).click();
    await page.locator("dialog.id-discussion-dock").waitFor({state:"detached"});
    assert.deepEqual(errors,[]);
    console.log("Verified mobile image, chat → forum, category, reply, quote → source, and isolated group posts");
  } catch (error) {
    console.error(errors, await panel.locator(".saved-body").allTextContents(), await panel.locator("[role=status]").allTextContents(), await panel.locator("summary").allTextContents());
    throw error;
  }
}

// Native UI contract only. Rust independently tests real signed histories,
// Willow areas, portable packs and MATCH results. This fixture detects a
// browser accidentally posting a message when the user intended a read.
async function nativeView(page) {
  const group="ab".repeat(32), cursor="01".repeat(32);
  const html=(await readFile("../id/crates/id-web/src/routes/linked_discussions.html","utf8"))
    .replaceAll("__GROUP_HEX__",group);
  const base="https://native.test", calls=[];
  await page.route(base+"/**",async route=>{
    const req=route.request();
    const path=new URL(req.url()).pathname;
    if (path==="/test") return route.fulfill({contentType:"text/html",body:html});
    if (path!=="/api/talk/discussions") return route.abort();
    if (req.method()==="GET") return route.fulfill({json:{group,posts:[]}});
    const data=req.postDataJSON();
    calls.push(data);
    if (data.format==="pack") return route.fulfill({contentType:"application/octet-stream",body:"reference pack"});
    return route.fulfill({json:{group,selection:"selected graph",area:"test-area",
      before:data.before?null:cursor,rows:[{post:data.before?"older":"recent"}]}});
  });
  page.setDefaultTimeout(8000);
  await page.goto(base+"/test");
  await page.locator("#linked-discussions > summary").click();
  await page.getByText("No messages found on this node.").waitFor();
  await page.getByText("Query or download this discussion graph").click();
  await page.locator("#discussion-filter").fill("id:app/orchard");
  await page.locator("#discussion-category").fill("fruit");
  const query="MATCH (m)-[e:quotes]->(q) RETURN m.event AS post";
  await page.locator("#discussion-match").fill(query);
  await page.getByText("Read graph",{exact:true}).click();
  await page.locator("#discussion-result pre").filter({hasText:"recent"}).waitFor();
  await page.getByText("Older graph page").click();
  await page.locator("#discussion-result pre").filter({hasText:"older"}).waitFor();
  await page.locator("#discussion-match").fill("");
  const [download]=await Promise.all([page.waitForEvent("download"),page.locator("#discussion-pack").click()]);
  assert.equal(download.suggestedFilename(),"discussion.idgraph");
  assert.equal(calls.length,3);
  assert.equal(calls[0].query,query);
  assert.equal(calls[1].before,cursor);
  assert.equal(calls[1].area,"test-area");
  assert.equal(calls[2].format,"pack");
  for (const call of calls) {
    assert.equal(call.group,group);
    assert.equal(call.action,"graph");
    assert.equal(call.target,"id:app/orchard");
    assert.equal(call.category,"fruit");
    assert.ok(!("text" in call));
  }
  console.log("Verified native graph filters, query pagination and download UI with a fixture");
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
  const nativePage=await context.newPage();
  await nativeView(nativePage);
  await nativePage.close();
  await exercise(await context.newPage());
} finally {
  await browser?.close();
  await mf.dispose();
}
