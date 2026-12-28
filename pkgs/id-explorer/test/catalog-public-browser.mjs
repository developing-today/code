// Fleet only. Run after building apps/launchpad/web in the sibling ID
// checkout. The public Worker and Chromium use only isolated test bindings.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { origin, signIn, worker } from "./launchpad-fixture.mjs";

const home = origin + "/try/store/";
const launchpad = await readFile("../id/apps/launchpad/web/launchpad-web.wasm");
const mf = await worker();
let browser;
try {
  const { actor, cookie } = await signIn(mf);
  const publish = async i => {
    const result = await mf.dispatchFetch(home + "api", {
      method:"POST", headers:{ origin, cookie, "content-type":"application/json" },
      body:JSON.stringify({
        op:"publish", filename:"fixture.bin", base64:"YWJj",
        listing:{ namespace:actor, name:"Leaflet " + i, title:"Leaflet " + i,
          kind:"app", description:"Public test", primaryGenre:"creative",
          platforms:["Web"], version:"1", topology:"local", shards:1 },
      }),
    });
    assert.equal(result.status,200);
    return (await result.json()).id;
  };
  const ids = [];
  for (let i=0; i<43; i++) ids.push(await publish(i));
  ids.sort();
  // The public ingress must discard a purported curator identity and
  // the community selector cannot grant moderation or private controls.
  const headers = { "x-explorer-curator":actor };
  const guest = await mf.dispatchFetch(home + "api?community=1&q=leaflet",{headers});
  assert.equal(guest.status,200);
  assert.ok(!guest.headers.has("x-private-publication-allowances"));
  const visible = await guest.json();
  assert.equal(visible.actor.guest,true);
  assert.equal(visible.actor.admin,false);
  assert.equal(visible.window.counts.atLeast.apps,43);
  assert.equal((await mf.dispatchFetch(home+"api?community=1&mode=moderate",{headers})).status,403);
  const update = await mf.dispatchFetch(home+"api",{
    method:"POST", headers:{...headers,origin,cookie,"content-type":"application/json"},
    body:JSON.stringify({op:"set_allowance",namespace:actor,limits:null}),
  });
  assert.equal(update.status,403);

  browser = await chromium.launch({ executablePath:process.env.CHROME_BIN || undefined });
  const page = await browser.newPage({ serviceWorkers:"block", viewport:{width:1140,height:820} });
  page.setDefaultTimeout(12000);
  const errors = [];
  page.on("pageerror", () => errors.push("page error"));
  await page.route("**/*", async route => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.origin !== origin) return route.abort();
    const send = (contentType,body) => route.fulfill({contentType,body});
    if (url.pathname === "/try/store/") return send("text/html",await readFile("store/index.html"));
    if (url.pathname === "/try/store/api") {
      const method = request.method();
      const res = await mf.dispatchFetch(url.href,{
        method, headers:{origin,cookie,"content-type":"application/json"},
        ...(method === "POST" ? {body:request.postData()} : {}),
      });
      return route.fulfill({status:res.status,body:await res.text(),headers:{
        "content-type":"application/json",
        "x-launchpad-accounts":res.headers.get("x-launchpad-accounts") || "",
        "x-launchpad-publication-allowances":res.headers.get("x-launchpad-publication-allowances") || "",
      }});
    }
    if (url.pathname === "/try/store/launchpad.wasm") return send("application/wasm",launchpad);
    if (url.pathname === "/try/player/club/openings.mjs") return send("text/javascript","export const scenes={};export default {};");
    if (url.pathname === "/try/store/runtime.mjs" || ["midway","runtime","renderer","live-session","run-replay"]
      .some(name=>url.pathname === "/try/player/"+name+".mjs"))
      return send("text/javascript",await readFile("../id/examples/roc-web-wasm/web/"+url.pathname.split("/").at(-1)));
    const asset = /^\/try\/((?:store|community|platforms|player|super|services)\/[a-z0-9./-]+\.(mjs|css|svg|png))$/.exec(url.pathname);
    if (asset) {
      const contents = await readFile(asset[1]).catch(()=>null);
      if (contents) return send({mjs:"text/javascript",css:"text/css",svg:"image/svg+xml",png:"image/png"}[asset[2]],contents);
    }
    return route.fulfill({status:404,body:""});
  });
  await page.goto(home);
  const bar = page.locator(".catalog-window");
  await bar.getByLabel("Search all published listings").fill("leaflet");
  await bar.getByLabel("Genre",{exact:true}).fill("creative");
  await bar.getByRole("button",{name:"Search server"}).click();
  const cards = page.locator("#cards button[data-id]");
  const expect = async wanted => {
    await page.waitForFunction(n => document.querySelectorAll("#cards button[data-id]").length === n,wanted.length);
    assert.deepEqual(await cards.evaluateAll(rows=>rows.map(row=>row.dataset.id).sort()),wanted);
  };
  await expect(ids.slice(0,40));
  assert.match(await bar.locator("small").textContent(),/This server.*at least 43 published apps, 43 versions, 43 variants as of .*Z/);
  await bar.getByRole("button",{name:"Next page"}).click();
  await expect(ids.slice(40));
  await bar.getByRole("button",{name:"Previous page"}).click();
  await expect(ids.slice(0,40));
  await page.goto(home+"?id="+ids.at(-1));
  await page.locator('#cards button[aria-current="true"][data-id="'+ids.at(-1)+'"]').waitFor();
  await page.click("#publish");
  await page.getByText(/43 of 64 listings/).waitFor();
  assert.deepEqual(errors,[]);
  console.log("Public workerd + Chromium",browser.version(),"43 releases, 40/3/back, deep link, usage, curator refused");
} finally {
  await browser?.close();
  await mf.dispose();
}
