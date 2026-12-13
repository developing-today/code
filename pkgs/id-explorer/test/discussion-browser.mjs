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
const origin = "https://id.test";
async function assets(req) {
  const path = new URL(req.url).pathname;
  if (path === "/try/player/") return new Response('<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"></head><body><main><div id="status"></div><aside data-public-room></aside></main></body></html>',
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
    await compose.getByText("Add category or image").click();
    await compose.getByLabel("Post category").fill("maps");
    const pixel = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=","base64");
    await compose.locator("[type=file]").setInputFiles({name:"local.png",mimeType:"image/png",buffer:pixel});
    await submit("Maps from chat");
    assert.equal(publicWrites[0].target,target);
    assert.equal(JSON.stringify(publicWrites).includes("local.png"),false);
    await follow(panel.getByText("Read as forum"));
    await panel.getByText("Maps from chat",{exact:true}).waitFor();
    const original = await panel.locator("li").getAttribute("id");
    await panel.locator("li img").evaluate(img=>img.decode());
    await panel.getByText("Filter posts").click();
    await panel.getByLabel("Filter by category").fill("maps");
    await panel.getByLabel("With images").check();
    await panel.getByRole("button",{name:"Apply",exact:true}).click();
    await panel.getByText("Maps from chat",{exact:true}).waitFor();
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await panel.getByRole("button",{name:"Reply",exact:true}).click();
    await submit("At the dock");
    assert.equal(publicWrites[1].replyTo,original);
    const comment = panel.locator("li").filter({hasText:"At the dock"});
    await comment.waitFor();
    const source = await comment.getAttribute("id");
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
    await groups.getByText("Send to group",{exact:true}).click();
    await groups.getByText("Reply & view thread",{exact:true}).click();
    await groups.getByRole("textbox",{name:"Group message",exact:true}).fill("See you at five");
    await groups.getByText("Reply to group",{exact:true}).click();
    await groups.getByText("See you at five",{exact:true}).waitFor();
    assert.equal(publicWrites.length,3);
    assert.ok(!page.url().includes("Orchard"));
    assert.deepEqual(errors,[]);
    console.log("Verified mobile image, chat → forum, category, reply, quote → source, and isolated group posts");
  } catch (error) {
    console.error(errors, await panel.locator("[role=status]").allTextContents(), await panel.locator("summary").allTextContents());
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
  await exercise(await context.newPage());
} finally {
  await browser?.close();
  await mf.dispose();
}
