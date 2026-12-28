// Run on Fleet after build-starter.sh using the same Chromium and
// Playwright as test/browser.mjs. No production writes or live users.
import assert from "node:assert/strict";
import { mkdir, readFile, readdir } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";
import { storeResponse } from "../src/store.mjs";
import { catalogDb } from "./catalog-db.mjs";

// --navigation needs only the store and its imports, plus launchpad.wasm.
const navigation = process.argv[2] === "--navigation";
if (process.argv.length !== (navigation ? 3 : 2)) throw Error("usage: node test/store-browser.mjs [--navigation]");
const origin = "https://id.test";
const home = origin + "/try/store/";
const api = home + "api";
const actor = { id: "u-" + "a".repeat(64), admin: true };
const group = "g-artists";
const name = "Ink / 墨 🎨";
const packageBytes = Buffer.from([0, 255, 10, 9, 8, 0, 212]);
const assets = {
  async fetch(request) {
    let path = new URL(request.url).pathname;
    assert.ok(path.startsWith("/try/"));
    if (path.endsWith("/")) path += "index.html";
    const mime = {
      html: "text/html", js: "text/javascript", mjs: "text/javascript", css: "text/css",
      wasm: "application/wasm", svg: "image/svg+xml", png: "image/png",
    }[path.split(".").pop()];
    return new Response(await readFile("built" + path), {
      headers: { "content-type": mime ?? "application/octet-stream" },
    });
  },
};

async function exercise(browser, width) {
  const storage = catalogDb();
  const read = async () => (await storeResponse(new Request(api), storage, actor, assets)).json();
  const errors = [];
  let publicStore = false;
  const topic = "content/raw-blake3-256."+"b".repeat(64);
  const topicReads = [];
  const page = await browser.newPage({ viewport: { width, height: 860 } });
  page.setDefaultTimeout(10000);
  page.on("pageerror", err => errors.push(err.message));
  page.on("console", message => {
    if (message.type() === "error") console.warn(message.text());
  });
  await page.route("**/*", async route => {
    const req = route.request();
    const url = new URL(req.url());
    try {
      assert.equal(url.origin, origin);
      if (publicStore && url.pathname === "/try/graph/api") {
        assert.equal(req.method(),"GET");
        topicReads.push(Object.fromEntries(url.searchParams));
        await route.fulfill({json:{items:[{id:topic,actor:actor.id,text:"<b>Play?</b>\n\nDetails"}]}});
        return;
      }
      if (url.pathname === "/try/store/api/semantic" || url.pathname === "/try/store/api/atlas") {
        await route.fulfill({ json: { results: [] } });
        return;
      }
      const request = new Request(url, {
        method: req.method(), headers: await req.allHeaders(), body: req.postDataBuffer(),
      });
      const response = url.pathname === "/try/store/api"
        ? await storeResponse(request, storage, actor, assets)
        : await starterResponse(request, assets);
      if (publicStore && url.pathname === "/try/store/api") response.headers.set("X-Launchpad-Accounts","passkeys");
      const body = Buffer.from(await response.arrayBuffer());
      if (!response.ok) errors.push(url.pathname + " " + response.status + " " + body.toString());
      await route.fulfill({ status: response.status, headers: Object.fromEntries(response.headers), body });
    } catch (error) {
      errors.push(String(error));
      await route.abort();
    }
  });

  // Wait for the actual command to commit. Automatic presence refreshes
  // and background catalog reads cannot satisfy a different action.
  let lastVisit;
  async function command(op, selector) {
    const [res] = await Promise.all([
      page.waitForResponse(r => r.url().startsWith(api) && r.request().method() === "POST" &&
        r.request().postDataJSON()?.op === op),
      page.click(selector),
    ]);
    assert.ok(res.ok(), op + " returned " + res.status());
    await res.finished();
    const {lease}=res.request().postDataJSON();
    if (op==="ping") {
      assert.equal(lease.revision,1);
      assert.notEqual(lease.session,lastVisit?.session);
      lastVisit=lease;
    } else if (op==="leave") {
      assert.equal(lease.session,lastVisit.session);
      assert.equal(lease.started,lastVisit.started);
      assert.ok(lease.revision>lastVisit.revision);
    }
  }

  async function checkView(label) {
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
      "Horizontal overflow at " + width + " in " + label);
    const dir = process.env.STORE_SCREENSHOTS;
    if (dir) {
      await mkdir(dir, { recursive: true });
      await page.screenshot({ path: dir + "/launchpad-" + label + "-" + width + ".png", fullPage: true });
    }
  }

  try {
    // All releases remain reachable even from an empty personal library.
    await page.goto(home+"?dns=target.example");
    await page.locator("#title").waitFor();
    assert.equal(await page.innerText("#title"),"Chat");
    for (const [query,id,title] of [["irc chat","irc","Chat"],["phpbb","phpbb","Forums"],["obsidian vault","obsidian","Vault"]]) {
      await page.fill("#search",query);
      const card = page.locator('#cards button[data-id="'+id+'"]');
      await card.click();
      assert.equal(await card.locator("strong").innerText(),title);
      assert.equal(await page.innerText("#title"),title);
      assert.equal(new URL(page.url()).searchParams.get("id"),id);
      assert.doesNotMatch(await page.innerText("main"),/\b(phpbb|irc|obsidian)\b/i);
      assert.ok(await page.locator("#detail .specs:not([open])").count());
    }
    await page.fill("#search","");
    // Direction follows the scrolling axis, even after rotating a phone.
    for (const w of [width, width > 740 ? 540 : 1000, width]) {
      await page.setViewportSize({width:w, height:860});
      assert.equal(await page.isVisible("#step-listing"),true);
      assert.ok(await page.locator(".tools nav button").evaluateAll(buttons=>buttons.every(button=>{
        const range=document.createRange();
        range.selectNodeContents(button);
        return range.getClientRects().length===1 && button.scrollWidth<=button.clientWidth;
      })),"Browse labels should stay whole at "+w);
      const arrows=await page.locator("#step-listing button").evaluateAll(buttons=>
        buttons.map(b=>getComputedStyle(b,"::before").content.replace(/["']/g,"")).join(""));
      assert.equal(arrows,w>740 ? "↑↓" : "←→");
    }
    // Oracle: a single tab stop follows the visible release at both widths.
    await page.press("#search","ArrowDown");
    assert.equal(await page.locator("#cards button:focus").count(),1);
    await page.keyboard.press("End");
    assert.equal(await page.locator("#cards button:last-child:focus").count(),1);
    await page.keyboard.press("Home");
    await page.keyboard.press("ArrowRight");
    assert.equal(await page.locator('#cards button:nth-child(2)[aria-current=true]:focus').count(),1);
    assert.equal(await page.locator('#cards button[tabindex="0"]').count(),1);
    await page.fill("#search","missing-app-8451379");
    await page.click("#clear-filters");
    assert.equal(await page.inputValue("#search"),"");
    // Drive the browse filter buttons using the keyboard, not click().
    const all = page.locator('[data-tab="all"]');
    const platforms = page.locator('[data-tab="platform"]');
    await page.locator('[data-tab="featured"]').focus();
    await page.keyboard.press("Tab");
    assert.equal(await platforms.evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("Enter");
    assert.equal(await platforms.getAttribute("aria-pressed"), "true");
    assert.equal(await all.getAttribute("aria-pressed"), "false");
    assert.equal(await platforms.evaluate(button => document.activeElement === button), true);
    assert.equal(await page.locator('[data-tab][aria-pressed="true"]').count(), 1);
    await all.press("Space");
    assert.equal(await all.getAttribute("aria-pressed"), "true");
    assert.equal(await platforms.getAttribute("aria-pressed"), "false");
    const library = page.locator('[data-tab="saved"]');
    await page.keyboard.press("ArrowLeft");
    assert.equal(await library.evaluate(button => document.activeElement === button), true);
    assert.equal(await library.getAttribute("aria-pressed"), "false");
    assert.equal(await all.getAttribute("aria-pressed"), "true");
    const ring = await library.evaluate(button => {
      const style = getComputedStyle(button);
      return { visible: button.matches(":focus-visible"), width: parseFloat(style.outlineWidth), style: style.outlineStyle };
    });
    assert.equal(ring.visible, true);
    assert.ok(ring.width >= 2 && ring.style !== "none");
    await page.keyboard.press("ArrowRight");
    assert.equal(await all.evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("End");
    assert.equal(await library.evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("Home");
    assert.equal(await all.evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("ArrowDown");
    assert.equal(await page.locator('[data-tab="featured"]').evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("ArrowUp");
    assert.equal(await all.evaluate(button => document.activeElement === button), true);
    assert.ok(await page.locator('[data-tab]').evaluateAll(buttons => buttons.every(b => b.type === "button")));
    // Keyboard navigation and toggling on #mood-chips.
    const moodQuick = page.locator("#mood-quick");
    const moodPuzzle = page.locator("#mood-puzzle");
    const moodCozy = page.locator("#mood-cozy");
    assert.ok(await page.locator('#mood-chips button[data-mood]').evaluateAll(buttons => buttons.every(b => b.type === "button")));
    await moodQuick.focus();
    assert.equal(await moodQuick.getAttribute("aria-pressed"), "false");
    await page.keyboard.press("ArrowRight");
    assert.equal(await moodPuzzle.evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("Space");
    assert.equal(await moodPuzzle.getAttribute("aria-pressed"), "true");
    assert.equal(await moodPuzzle.evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("End");
    assert.equal(await moodCozy.evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("ArrowRight");
    assert.equal(await moodQuick.evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("Enter");
    assert.equal(await moodQuick.getAttribute("aria-pressed"), "true");
    assert.equal(await moodPuzzle.getAttribute("aria-pressed"), "false");
    await page.keyboard.press("Enter");
    assert.equal(await moodQuick.getAttribute("aria-pressed"), "false");
    // Keyboard navigation and toggling on #shelf filters.
    await library.focus();
    await page.keyboard.press("Enter");
    await page.locator("#shelf").waitFor({ state: "visible" });
    const shelfSaved = page.locator('[data-shelf="saved"]');
    const shelfDevice = page.locator('[data-shelf="device"]');
    const shelfPublished = page.locator('[data-shelf="published"]');
    assert.ok(await page.locator('#shelf button[data-shelf]').evaluateAll(buttons => buttons.every(b => b.type === "button")));
    await shelfSaved.focus();
    assert.equal(await shelfSaved.getAttribute("aria-pressed"), "true");
    await page.keyboard.press("ArrowRight");
    assert.equal(await shelfDevice.evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("Space");
    assert.equal(await shelfDevice.getAttribute("aria-pressed"), "true");
    assert.equal(await shelfSaved.getAttribute("aria-pressed"), "false");
    await page.keyboard.press("End");
    assert.equal(await shelfPublished.evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("Home");
    assert.equal(await shelfSaved.evaluate(button => document.activeElement === button), true);
    await page.keyboard.press("Enter");
    assert.equal(await shelfSaved.getAttribute("aria-pressed"), "true");
    await all.focus();
    await page.keyboard.press("Enter");
    assert.equal(await all.getAttribute("aria-pressed"), "true");
    // Oracle: the directory spans the catalog, even when the underlying
    // listing rail is narrowed to a mood that excludes the chosen game.
    await moodPuzzle.click();
    assert.equal(await page.locator('#cards [data-id="chess"]').count(),0);
    await page.getByRole("button",{name:"Remove mood filter Puzzle",exact:true}).click();
    assert.equal(await moodPuzzle.getAttribute("aria-pressed"),"false");
    assert.equal(await page.locator("#search:focus").count(),1);
    await moodPuzzle.click();
    await page.click("#games");
    await page.fill("#directory-search","chess");
    await page.getByRole("link",{name:"Preview Chess",exact:true}).click();
    assert.equal(await page.innerText("#title"),"Chess");
    assert.equal(await page.locator("#title:focus").count(),1);
    assert.equal(await moodPuzzle.getAttribute("aria-pressed"),"false");
    await page.click('#detail [data-genre="board"]');
    await page.click("#directory-close");
    await page.getByRole("button",{name:"Clear genre filter: Board",exact:true}).click();
    assert.equal(new URL(page.url()).searchParams.has("genre"),false);
    console.log("STORE_KEYBOARD_FILTERS_OK", width);
    const releases = (await read()).listings;
    const cardIds = () => page.locator("#cards button").evaluateAll(nodes=>nodes.map(x=>x.dataset.id).sort());
    await page.selectOption("#platform","@browser");
    assert.deepEqual(
      await cardIds(),
      releases
        .filter(x=>x.namespace==="id" && x.launch && !["platform","cartridge-machine","fixture-subset"].includes(x.kind))
        .map(x=>x.id)
        .sort()
    );
    await checkView("browser-apps");
    await page.selectOption("#platform","@example");
    assert.deepEqual(await cardIds(),releases.filter(x=>x.namespace==="id" && x.kind==="platform").map(x=>x.id).sort());
    assert.ok(!(await cardIds()).includes("notebook"));
    assert.ok(!(await cardIds()).includes("chip-8"));
    assert.ok(!(await cardIds()).includes("wasm-4"));
    assert.ok(!(await cardIds()).includes("roc-egui"));
    assert.ok(!(await cardIds()).includes("roc-iced"));
    await page.selectOption("#platform","@machine");
    assert.deepEqual(await cardIds(),releases.filter(x=>x.namespace==="id" && x.kind==="cartridge-machine").map(x=>x.id).sort());
    await page.selectOption("#platform","@offline");
    assert.ok((await cardIds()).includes("shutter-nine"));
    assert.ok(!(await cardIds()).includes("notebook"));
    const host = releases.find(x=>x.id==="notebook").platforms[0];
    await page.selectOption("#platform","host:"+host);
    assert.deepEqual(await cardIds(),releases.filter(x=>x.platforms.includes(host)).map(x=>x.id).sort());
    await page.selectOption("#platform","@browser");
    await page.fill("#search","notebook");
    await page.press("#search","Enter");
    assert.equal(await page.locator("#launch:focus").count(),1);
    assert.equal(await page.isVisible("#step-listing"),false);
    assert.match(await page.innerText("#detail .desc"),/Mix notes and calculations/);
    assert.doesNotMatch(await page.innerText("#detail"),/exec\.python/);
    if (navigation) {
      await page.fill("#search","");
      await page.selectOption("#platform","@mesh");
      assert.deepEqual(await cardIds(),["aurora-reach"]);
      const guide=page.locator("#detail .session-modes[open]");
      assert.match(await guide.locator(".matched-mode").innerText(),/Iroh/);
      assert.match(await guide.innerText(),/240 Hz/);
      await page.selectOption("#platform","@replay");
      assert.ok((await cardIds()).includes("driftline"));
      assert.ok(!(await cardIds()).includes("garden"));
      await page.goto(home+"?apps=1&mode=mesh");
      const mesh=page.locator('#directory-list button[data-id="aurora-reach"]');
      await mesh.waitFor();
      assert.equal(await page.inputValue("#directory-mode"),"@mesh");
      assert.equal(await page.locator("#directory-list button").count(),1);
      assert.ok(await page.locator("#directory").evaluate(el=>el.scrollWidth<=el.clientWidth));
      await page.locator("#directory-list .directory-preview").click();
      assert.equal(await page.inputValue("#platform"),"@mesh");
      assert.match(await guide.locator(".matched-mode").innerText(),/Iroh/);
      console.log("Verified session filters, authority detail and mesh link at",width);
      assert.deepEqual(errors,[]);
      console.log("Verified store navigation, availability and platform filters at",width);
      return;
    }
    await page.click('[data-tab="saved"]');
    await moodPuzzle.click();
    await page.click("#all-apps");
    const rows = page.locator("#directory-list button");
    const catalog = (await read()).listings.filter(x=>!x.hidden);
    // Oracle: the complete set of release IDs and displayed titles must
    // agree with the API. Counts alone cannot detect a duplicate row.
    const displayed = await rows.evaluateAll(nodes=>nodes.map(row=>[row.dataset.id,row.querySelector("strong").textContent]));
    assert.deepEqual(displayed.sort(),catalog.map(x=>[x.id,x.title]).sort());
    assert.ok(await page.locator("#directory").evaluate(el=>el.scrollWidth<=el.clientWidth));
    await checkView("directory");
    await page.selectOption("#directory-category","Social");
    await page.fill("#directory-search","discussion forum");
    await page.locator('#directory-list button[data-id="phpbb"]').waitFor();
    await page.fill("#directory-search","messaging");
    await command("ping",'#directory-list button[data-id="irc"]');
    assert.equal(await page.locator("#directory").isVisible(),false);
    const launched = new URL(await page.locator("#session").getAttribute("src"),home);
    assert.equal(launched.searchParams.get("dns"),"target.example");
    assert.equal(launched.searchParams.get("app"),"irc");
    await page.frameLocator("#session").locator("body[data-state=ready]").waitFor();
    const room = page.frameLocator("#session");
    await room.locator("#copies summary").click();
    await room.locator("#copy-save").click();
    await room.locator("#copy-load:enabled").waitFor();
    await command("leave","#stop");
    await page.locator("#directory").waitFor();
    // Closing a direct launch restores the user's library and mood.
    assert.equal(await moodPuzzle.getAttribute("aria-pressed"), "true");
    assert.equal(await page.inputValue("#directory-search"),"messaging");
    assert.equal(await page.inputValue("#directory-category"),"Social");
    assert.equal(await page.locator('[data-tab=saved]').getAttribute("aria-pressed"),"true");
    await page.selectOption("#directory-category","Games");
    await page.fill("#directory-search","cloud cobbler");
    await page.locator('#directory-list button[data-id="cloud-cobbler"]').waitFor();
    // Regression (#25678): Slipstream Sleds is a game, so the Games filter
    // must keep it; it used to fall back to Tools and show 0 results here.
    await page.fill("#directory-search","slipstream");
    await page.locator('#directory-list button[data-id="slipstream-sleds"]').waitFor();
    // Escape in a focused search input clears the query first. Exercise
    // the touch close action, then keyboard dismissal from the dialog.
    await page.click("#directory-close");
    await moodPuzzle.click();
    await page.click("#all-apps");
    await page.selectOption("#directory-category","copies");
    assert.equal(await rows.count(),1);
    assert.equal(await rows.first().getAttribute("data-id"),"irc");
    // Oracle: two slots for one game give one local entry. A superseded
    // version and a stray seed sidecar must never appear as saved games.
    const version = catalog.find(x=>x.id==="shutter-nine").version;
    await page.evaluate(v=>{
      localStorage.setItem("id-midway/v2/shutter-nine/"+v+"/A","a");
      localStorage.setItem("id-midway/v2/shutter-nine/"+v+"/C","c");
      localStorage.setItem("id-midway/v2/faultline/obsolete/A","old");
      localStorage.setItem("id-midway/v1/cairn/deal","seed");
    },version);
    await page.click("#directory-close");
    await page.click("#all-apps");
    await page.selectOption("#directory-category","copies");
    assert.equal(await rows.count(),2);
    assert.equal(await page.locator('#directory-list [data-id="shutter-nine"]').count(),1);
    await page.keyboard.press("Escape");
    await page.locator("#directory").waitFor({state:"hidden"});

    // Oracle: a shared directory URL restores search and category without
    // launching, and survives edits without losing an empty destination.
    await page.goto(home+"?category=games&q=cloud&iroh_id=");
    await page.locator('#directory-list button[data-id="cloud-cobbler"]').waitFor();
    assert.equal(await page.inputValue("#directory-category"),"Games");
    assert.equal(await page.inputValue("#directory-search"),"cloud");
    assert.equal(await page.locator("#player").isVisible(),false);
    await page.fill("#directory-search","drift salvage");
    await page.waitForURL(url=>url.searchParams.get("q")==="drift salvage");
    assert.equal(new URL(page.url()).searchParams.get("iroh_id"),"");
    await page.reload();
    await page.locator('#directory-list button[data-id="drift-salvage"]').waitFor();
    await page.click("#directory-reset");
    assert.equal(await rows.count(),catalog.length);
    await page.click("#directory-close");
    await page.waitForURL(url=>!["q","category","apps"].some(key=>url.searchParams.has(key)));
    assert.equal(new URL(page.url()).searchParams.get("iroh_id"),"");
    await page.click("#games");
    // Oracle: every listed package with its own game directory belongs
    // in Games, including newly staged guests omitted by a stale ID list.
    const games = await rows.evaluateAll(nodes=>nodes.map(node=>node.dataset.id));
    const packages = new Set(await readdir("../id/apps"));
    for (const x of catalog) {
      if (x.namespace === "id" && packages.has(x.id) && (await readdir("../id/apps/"+x.id)).includes("game"))
        assert.ok(games.includes(x.id),"Missing from Games: "+x.id);
    }
    assert.ok(games.includes("garden"));
    assert.ok(games.includes("aurora-reach"));
    assert.equal(await page.locator(".directory-preview").count(),games.length);
    await checkView("games");
    // Oracle: phone rotation leaves every game row reachable. The short
    // viewport scrolls the sheet as one unit, including its last result.
    for (const [w,h] of [[320,568],[740,320]]) {
      await page.setViewportSize({width:w,height:h});
      await rows.last().scrollIntoViewIfNeeded();
      assert.ok(await page.locator("#directory-list").evaluate(list=>
        list.clientHeight > 0 && list.scrollWidth <= list.clientWidth + 1));
      assert.ok(await rows.last().evaluate(row=>{
        const rect=row.getBoundingClientRect();
        return rect.bottom > 0 && rect.top < innerHeight;
      }));
    }
    await page.setViewportSize({width,height:860});
    // Oracle: Preview opens the listing and its sample, never a live
    // session or a guest module. Each position comes from a separate
    // render. The game rules and the display can be used independently.
    const browserAppRequests = [];
    page.on("request",req=>{
      if (req.url().includes("/try/player/apps/")) browserAppRequests.push(req.url());
    });
    await page.getByRole("link",{name:"Preview Cloud Cobbler"}).click();
    await page.locator('.game-reel[data-game="cloud-cobbler"] canvas').waitFor();
    assert.equal(new URL(page.url()).searchParams.get("id"),"cloud-cobbler");
    assert.equal(new URL(page.url()).searchParams.get("iroh_id"),"");
    await page.locator(".game-guide summary").click();
    assert.match(await page.locator(".game-guide p").innerText(),/stitch/i);
    await page.getByRole("button",{name:"Next screenshot"}).click();
    assert.match(await page.locator(".scene-current").innerText(),/2 \/ 3/);
    await page.keyboard.press("ArrowLeft");
    assert.match(await page.locator(".scene-current").innerText(),/1 \/ 3/);
    await checkView("screenshots");
    for (const id of games) {
      const entry = catalog.find(x=>x.id===id);
      assert.ok(entry.title && entry.description.length >= 20,id+" store copy");
      const routes = {"driftline":"/try/live/", "sprite-studio":"/try/sprites/", "aurora-reach":"/try/reach/", "sky-courier":"/try/haven/", "signal-loom":"/try/signal/"};
      assert.equal(entry.launch,routes[id] ?? "/try/player/?app="+id);
      if (id==="aurora-reach") {
        assert.equal(entry.topology,"global");
        assert.equal(entry.shards,1);
        assert.equal(entry.filename,"aurora-reach-web.wasm");
      }
      await page.locator('#cards button[data-id="'+id+'"]').click();
      const reel = page.locator('.game-reel[data-game="'+id+'"]');
      await reel.waitFor();
      assert.equal(await page.innerText("#title"),entry.title);
      assert.match(await page.innerText("#launch"),/Play/);
      assert.equal(await page.locator(".game-download").count(),id==="garden" || routes[id] ? 0 : 1);
      const samples = await reel.evaluate(node=>{
        const next = node.querySelector('[aria-label="Next screenshot"]');
        const sample = document.createElement("canvas");
        sample.width = 80;
        sample.height = 48;
        const ctx = sample.getContext("2d",{willReadFrequently:true});
        return Array.from({length:3},()=>{
          const canvas = node.querySelector("canvas");
          ctx.clearRect(0,0,80,48);
          ctx.drawImage(canvas,0,0,80,48);
          const pixels = new Uint32Array(ctx.getImageData(0,0,80,48).data.buffer);
          const result = {
            width:canvas.width,height:canvas.height,label:canvas.getAttribute("aria-label"),
            colors:new Set(pixels).size,
            digest:pixels.reduce((a,b)=>Math.imul(a^b,16777619),2166136261),
          };
          next.click();
          return result;
        });
      });
      assert.equal(new Set(samples.map(s=>s.label)).size,3,id+" needs three scenes");
      assert.ok(samples.every(s=>s.width>=480 && s.height>=200),id+" full size preview");
      assert.ok(samples.every(s=>s.colors>5),id+" blank screenshots");
      assert.ok(new Set(samples.map(s=>s.digest)).size>1,id+" no visible progress");
    }
    assert.deepEqual(browserAppRequests,[]);
    assert.equal(await page.locator("#player").isVisible(),false);
    console.log("Verified three store scenes and launch metadata for",games.length,"games at",width);
    await page.goto(home+"?apps=1");
    await page.locator("#directory[open]").waitFor();
    assert.equal(await rows.count(),catalog.length);

    // Catalog shortcuts must open in the real frame, including its CSP.
    for (const [id,selector] of [
      ["sale-price","#sale-price .primary"],["trip-cost","#trip-cost .primary"],
      ["shift-hours","#shift-hours .primary"],["paint-plan","#paint-plan .primary"],
      ["table-workshop","#sample"],["sky-courier","[data-command=\"buy 0\"]"],
      ["signal-loom","#board .tile:first-child"],["crew-calls","#title"],
      ["floor-pack","#floor-pack .primary"],
      ["drive-time","#drive-time .primary"],
      ["power-cost","#power-cost .primary"],
      ["focus-blocks","#focus-blocks .primary"],
      ["reading-pace","#reading-pace .primary"],
      ["print-fit","#print-fit .primary"],
      ["aurora-reach","#surfBoard"],
    ]) {
      await page.locator("#directory[open]").waitFor();
      await command("ping",'#directory-list button[data-id="'+id+'"]');
      const frame = page.frameLocator("#session");
      await frame.locator(selector).waitFor();
      if (id==="aurora-reach") {
        // The dedicated shell must finish loading its guest inside the
        // store's iframe without joining either multiplayer transport.
        await frame.locator('#surf[data-mode="ready"]').waitFor();
        assert.equal(await frame.locator("#surfName").innerText(),"Sunbreak Bay");
      }
      await command("leave","#stop");
    }

    // Oracle: edition labels distinguish the browser route from other
    // manifest targets and the artwork uses actual opening positions.
    const guide = page.locator("#detail .launch-guide");
    for (const [id,copy] of [
      ["roc-ssh","Browser platform"],
      ["checklist","Automatic recovery"],
      ["garden","Online only"],
      ["aurora-reach","Cloudflare ocean"],
      ["chess","Tap the board"],
      ["cloud-cobbler","12 skies"],
      ["shutter-nine","three local save slots"],
    ]) {
      await page.goto(home+"?id="+id);
      await guide.waitFor();
      assert.ok((await guide.innerText()).includes(copy),id);
      if (["aurora-reach","roc-ssh","shutter-nine"].includes(id)) {
        assert.equal(await page.locator("#detail .specs[open]").count(),0);
        await page.click("#detail .specs summary");
      }
      if (id==="aurora-reach") {
        assert.match(await guide.innerText(),/Iroh/);
        assert.equal(await page.locator("#detail .offline-file").count(),0);
        assert.match(await page.locator("#download").innerText(),/WASM module/);
      }
      if (id==="garden") {
        assert.doesNotMatch(await guide.innerText(),/Save here|Offline/);
        assert.equal(await page.locator("#detail .offline-file").count(),0);
      }
      if (id==="roc-ssh") {
        assert.match(await guide.innerText(),/No network listener/);
        assert.equal(await page.locator(".runtimes").innerText(),"SSH");
      }
      if (["cloud-cobbler","chess","shutter-nine"].includes(id)) {
        const scene = page.locator('#detail .game-reel[data-game="'+id+'"] canvas');
        await scene.waitFor();
        assert.match(await scene.getAttribute("aria-label"),/Opening position/);
        assert.match(await guide.innerText(),/ID-Midway\.html/);
        const offline = page.locator("#detail .offline-file");
        assert.equal(await offline.count(),1);
        assert.equal(await offline.getAttribute("href"),"/try/midway.download");
        assert.equal(await offline.getAttribute("download"),"ID-Midway.html");
      }
      if (id==="chess") assert.match(await guide.innerText(),/computer opponent/);
      if (id==="shutter-nine") {
        assert.match(await page.locator("#download").innerText(),/WASM module/);
        await guide.locator("summary").press("Enter");
        await guide.locator("kbd").first().waitFor();
        assert.ok((await guide.locator("kbd").count())>1);
        assert.equal(await page.locator("#player").isVisible(),false);
      }
      await checkView("guide-"+id);
    }
    console.log("Verified browser targets, opening boards, controls and offline files",width);

    // Direct links keep their destination. Discover opens the everyday apps first.
    await page.goto(home+"?id=flight");
    await page.locator("#title").filter({hasText:"Flight Simulator"}).waitFor();
    await page.goto(home);
    await page.locator("#title").filter({hasText:"Chat"}).waitFor();
    await checkView("home");
    await page.click("#next");
    assert.equal(await page.innerText("#title"),"Forums");
    await page.click("#next");
    assert.equal(await page.innerText("#title"),"Vault");
    await page.click("#prev");
    assert.equal(await page.innerText("#title"),"Forums");
    await page.click('[data-tab="platform"]');
    await page.locator("#title").filter({ hasText: "Roc Web Platform" }).waitFor();
    await page.click('[data-tab="all"]');
    await page.fill("#search", "Bill Split");
    await page.locator("#cards button").filter({ hasText: "Bill Split" }).first().click();
    await page.locator("#title").filter({ hasText: "Bill Split" }).waitFor();
    await command("ping", "#launch");
    const billApp = page.frameLocator("iframe#session");
    await billApp.locator("#result").getByText("2 people pay $16.72").waitFor();
    // Oracle: a real edit and calculation inside the catalog-launched app
    // produces the same visible result as the standalone starter check.
    await billApp.locator("[name=bill]").fill("10");
    await billApp.locator("#bill-split .primary").click();
    await billApp.locator("#result").getByText("Total: $11.80").waitFor();
    await command("leave", "#stop");
    await page.locator("iframe#session").waitFor({ state: "hidden" });
    // Progress must survive a full reload without a bookmark or manual save.
    await page.reload();
    await page.click('[data-tab="saved"]');
    await page.click('[data-shelf="device"]');
    await page.click('#cards button[data-id="bill-split"]');
    assert.match(await page.innerText("#launch"),/Resume/);
    assert.equal(await page.locator("#bookmark").getAttribute("aria-pressed"),"false");
    await page.click("#all-apps");
    await page.selectOption("#directory-category","copies");
    assert.equal(await page.locator('#directory-list [data-id="bill-split"] .directory-action').innerText(),"Resume");
    await page.click("#directory-close");
    await command("ping", "#launch");
    const relaunchedBill = page.frameLocator("iframe#session");
    await relaunchedBill.locator("#result").getByText("Total: $11.80").waitFor();
    await command("leave", "#stop");
    await page.locator("iframe#session").waitFor({ state: "hidden" });
    const bill = (await read()).listings.find(item => item.id === "bill-split");
    assert.deepEqual([bill.active, bill.users, bill.peak, bill.shardPeak], [0, 1, 1, 1]);

    // Oracle: group membership persists across navigation and confers
    // publication rights. The published artifact must round-trip exactly.
    await page.click("#manage");
    await page.fill("#group", group);
    await page.fill("#member", actor.id);
    await command("grant", "#grant");
    assert.ok((await read()).namespaces.includes(group));
    await page.goto("about:blank");
    await page.goto(home);
    await page.click("#publish");
    const form = page.locator(".pub-form");
    const field = key => form.locator("[name=" + key + "]");
    await field("namespace").selectOption(group);
    await field("kind").selectOption("platform");
    await field("name").fill(name);
    await field("version").fill("1.0");
    await field("primaryGenre").selectOption("platform");
    await field("genres").fill("dev-tool, sandbox");
    await field("description").fill("An art platform for drawing together.");
    await field("platforms").fill("Web, Terminal");
    await field("optional").fill("Audio");
    await field("degraded").fill("Silent drawing");
    await field("release").setInputFiles({
      name: "ink.bin", buffer: packageBytes, mimeType: "application/octet-stream",
    });
    await form.locator("summary").first().click();
    await field("topology").selectOption("sharded");
    await field("shards").fill("5");
    await field("minFps").fill("30");
    await field("recommendedFps").fill("60");
    await form.locator("summary").last().click();
    await form.locator(".pub-add").click();
    await field("pageTitle").fill("Guide");
    await field("markdown").fill("## Getting started\nDraw a line.");
    await command("publish", ".pub-form button[type=submit]");
    await page.locator("#title").filter({ hasText: name }).waitFor();
    assert.match(await guide.innerText(),/Download only/);
    assert.equal(await page.locator("#detail .offline-file").count(),0);
    assert.deepEqual(await page.locator(".runtimes span").allTextContents(),["Web","Terminal"]);
    await checkView("published");
    const [download] = await Promise.all([
      page.waitForEvent("download"), page.click("#download"),
    ]);
    assert.deepEqual(await readFile(await download.path()), packageBytes);
    const item = (await read()).listings.find(entry => entry.namespace === group && entry.name === name);
    assert.deepEqual([item.downloads, item.kind, item.shards, item.minFps, item.recommendedFps],
      [1, "platform", 5, 30, 60]);
    assert.equal(item.primaryGenre, "platform");
    assert.deepEqual(item.genres, ["platform", "dev-tool", "sandbox"]);
    assert.equal(item.pages[0].title, "Guide");
    assert.deepEqual(item.platforms, ["Web", "Terminal"]);

    // Community releases open their details for review and shard selection.
    await page.click("#all-apps");
    await page.selectOption("#directory-category","Community");
    const communityRow = rows.filter({hasText:name});
    assert.match(await communityRow.innerText(),/Details/);
    await communityRow.click();
    assert.equal(await page.locator("#player").isVisible(),false);
    await page.locator("#title").filter({hasText:name}).waitFor();

    // Checking in to a download never redirects to a publisher site.
    await command("ping","#launch");
    assert.match(await page.locator("#external").innerText(),/Run the downloaded app/);
    await command("leave","#stop");
    await page.locator("#player").waitFor({state:"hidden"});

    // Oracle: both curation controls persist against the selected opaque ID.
    await command("feature", "#feature");
    assert.equal((await read()).listings.find(entry => entry.id === item.id).featured, true);
    await page.fill("#alias", "daily");
    await page.locator("#feature").filter({hasText:"Unfeature"}).waitFor();
    assert.equal(await page.inputValue("#alias"),"daily");
    await command("alias", "#assign");
    assert.equal((await read()).aliases.daily, item.id);
    for (const query of ["alias=daily", new URLSearchParams({ namespace:group, name }).toString()]) {
      await page.goto(home+"?"+query);
      await page.locator("#title").filter({ hasText: name }).waitFor();
    }
    await page.click('[data-tab="featured"]');
    await page.locator("#cards button").filter({ hasText: name }).first().waitFor();
    // An artifact can change without a new version string. The user
    // reviews the current package by digest, independently of aliases.
    await command("bookmark","#bookmark");
    await page.locator('#bookmark[aria-pressed=true]').waitFor();
    const replacement = await storeResponse(new Request(api, {
      method:"POST", headers:{origin,"content-type":"application/json"},
      body:JSON.stringify({op:"publish",listing:item,filename:item.filename,base64:"YWJj"}),
    }),storage,actor,assets);
    assert.equal(replacement.status,200);
    await page.reload();
    await page.click('[data-tab="saved"]');
    await page.click('[data-shelf="updates"]');
    await page.locator("#review").waitFor();
    assert.equal(await page.locator("#cards button").count(),1);
    assert.match(await page.locator(".update").innerText(),/1\.0/);
    await checkView("updates");
    await command("bookmark","#review");
    await page.getByText("No saved releases have changed.").waitFor();
    await page.click('[data-shelf="saved"]');
    await command("bookmark","#bookmark");
    assert.deepEqual((await read()).library,[]);
    // Oracle: publisher pages filter by exact namespace, a follow survives
    // reload while a private workspace never offers a public discussion.
    await page.goto(home+"?id="+item.id);
    await page.locator("#follow").waitFor();
    assert.equal(await page.locator(".discussion").count(),0);
    assert.equal(await page.locator(".sharing").count(),0);
    await command("follow","#follow");
    await page.locator('#follow[aria-pressed="true"]').waitFor();
    await page.click("#view-publisher");
    assert.equal(new URL(page.url()).searchParams.get("publisher"),group);
    await page.reload();
    await page.locator("#clear-publisher").waitFor();
    assert.equal(await page.locator("#cards button").count(),1);
    await page.click('[data-tab="saved"]');
    await page.click('[data-shelf="following"]');
    assert.equal(await page.locator("#cards button").count(),1);
    await command("follow","#follow");
    await page.getByText(/Choose Follow publisher/).waitFor();
    assert.deepEqual((await read()).following,[]);

    // Oracle: outgoing links include only opaque listing or publisher IDs
    // and an explicitly chosen room. Reading a preview is opt-in and read-only.
    publicStore = true;
    await page.addInitScript(()=>{
      Object.defineProperty(navigator,"share",{value:async payload=>{window.shared=payload;}});
      Object.defineProperty(navigator,"clipboard",{value:{writeText:async text=>{window.copied=text;}}});
    });
    await page.goto(home+"?alias=daily&extra=omit#draft");
    await page.click("#send-listing");
    assert.deepEqual(await page.evaluate(()=>window.shared),{title:item.title,url:home+"?id="+item.id});
    await page.click("#share-listing");
    assert.equal(await page.evaluate(()=>window.copied),home+"?id="+item.id);
    assert.deepEqual(topicReads,[]);
    await page.click("#recent-topics");
    const post = page.locator("#topics a");
    await post.waitFor();
    assert.equal(await post.innerText(),"<b>Play?</b>");
    assert.deepEqual(topicReads,[{room:"app-"+item.id,topics:"1",limit:"3"}]);
    const target = new URL(await post.getAttribute("href"),home);
    assert.deepEqual(Object.fromEntries(target.searchParams),{app:"phpbb",room:"app-"+item.id,thread:topic});
    await checkView("discussion");
    await page.click("#view-publisher");
    await page.click("#share-publisher");
    assert.equal(await page.evaluate(()=>window.copied),home+"?publisher="+group);
    await page.goto(home+"?id=irc&room=weekend&unknown=omit#draft");
    await page.click("#share-room");
    assert.equal(await page.evaluate(()=>window.copied),home+"?id=irc&room=weekend");
    const activity = page.locator(".room a");
    assert.equal(await activity.getAttribute("href"),"/try/store/#activity/room/weekend");
    await page.fill("#room","bad room");
    assert.equal(await activity.isVisible(),false);
    assert.equal(await activity.getAttribute("href"),null);
    await page.fill("#room","book-club");
    assert.equal(await activity.getAttribute("href"),"/try/store/#activity/room/book-club");
    assert.ok(await page.locator("#launch").isEnabled());
    await checkView("room");
    await page.goto(home+"?id=chess");
    const chat = page.locator(".conversation a").first();
    await chat.waitFor();
    assert.equal(new URL(await chat.getAttribute("href"),home).searchParams.get("room"),"chess");
    await page.goto(home+"?id=chess&iroh_id=");
    await page.locator("#title").waitFor();
    assert.equal(await page.locator(".sharing,.discussion").count(),0);
    assert.equal(topicReads.length,1);
    assert.deepEqual(errors, []);
    console.log("Verified Launchpad at width", width);
  } catch (error) {
    console.error("Launchpad browser failed", width, errors, (await page.locator("body").innerText()).slice(-1800));
    throw error;
  } finally {
    await page.close();
    storage.close();
  }
}

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  for (const width of (navigation ? [320, 360, 768, 1200] : [360, 1200])) await exercise(browser, width);
} finally {
  await browser.close();
}
