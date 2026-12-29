// Usage: node test/sprite-studio.mjs (no arguments). Serve the staged try/
// tree on port 4173 or set STUDIO_URL to its /try/sprites/ URL. CHROME_BIN
// optionally selects the runner's Chromium. All non-static requests stay in
// the fixture, including in the fresh recipient browser context.
import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";

if (process.argv.length !== 2) {
  console.error("Unexpected argument: " + process.argv[2]);
  process.exit(2);
}
const home = new URL(process.env.STUDIO_URL ?? "http://127.0.0.1:4173/try/sprites/");
if (!["http:", "https:"].includes(home.protocol) || home.username || home.password ||
    home.pathname !== "/try/sprites/" || home.search || home.hash) {
  throw new Error("Expected the staged /try/sprites/ URL");
}

const { chromium } = await import("playwright-core");
const { starterResponse } = await import("../src/starter.ts");
const { DatabaseSync } = await import("node:sqlite");
const { graphResponse } = await import("../src/graph.mjs");
const { kenneyThumbnail } = await import("../graph/kenney/worker.mjs");
const { descriptor, digest: blake3Id } = await import("../graph/pack.mjs");
const { art, palettes } = await import("../../id/packages/id-sprites/web/art.mjs");
const digest = bytes => createHash("sha256").update(bytes).digest("hex");
const kenneyName = "kenney/2d/1-bit-platformer-pack/tiles/transparent/tile_0001.png";
// The real staged search index is served below. Keep thumbnails offline with
// this 130-byte tile from the mirrored CC0 1-Bit Platformer Pack.
const sample = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQAQMAAAAlPW0iAAAABGdBTUEAALGPC/xhBQAAAAZQTFRFAAAA////pdmf3QAAAAF0Uk5TAEDm2GYAAAAaSURBVAjXY2BABcwHGFgUGFgXgBCQAeSiAgBI/AMZwP/FZAAAAABJRU5ErkJggg==",
  "base64",
);
assert.equal(createHash("sha1").update("blob 130\0").update(sample).digest("hex"),
  "a85eb10ebbf4ee0f01637c6e013c721118c3cb43");
const errors = [];
const importURL = "https://art.example.test/private.json";
const importData = JSON.stringify({ name:"user/import",slot:"icon",width:1,height:1,
  frames:[{ms:110,pixels:["#1acafe"]}] });
let checkedThumbnail = false;
async function serveThumbnail(route, dest) {
  const name = dest.searchParams.get("name");
  assert.match(name, /^kenney\//);
  // Off-screen cards can use a placeholder. For the searched tile, resolve
  // the real staged hash shard and exercise the Worker's byte checks.
  if (name !== kenneyName) return route.fulfill({ contentType:"image/png", body:sample });
  const env = { STARTER:{ fetch: request => {
    const path = new URL(request.url).pathname;
    assert.match(path, /^\/try\/sprites\/kenney\/hash\/[0-9a-f]{2}\.json$/);
    return fetch(new URL(path, home), {redirect:"error"});
  } } };
  const result = await kenneyThumbnail(new Request(dest), env, async (url, options) => {
    assert.equal(url, "https://raw.githubusercontent.com/shorepine/kenney/" +
      "3694c6879e487c108f55677be7dd2ca75b07cc3b/2d/1-Bit%20Platformer%20Pack/Tiles/Transparent/tile_0001.png");
    assert.equal(options.credentials, "omit");
    assert.equal(options.redirect, "manual");
    return new Response(sample);
  });
  assert.equal(result.status, 200);
  assert.equal(result.headers.get("etag"), '"a85eb10ebbf4ee0f01637c6e013c721118c3cb43"');
  checkedThumbnail = true;
  return route.fulfill({headers:Object.fromEntries(result.headers), body:Buffer.from(await result.arrayBuffer())});
}
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({
  executablePath: process.env.CHROME_BIN || undefined,
  headless: true,
});

// Exercise account.mjs's own dialog and reload path. The account service
// only answers a fixed test challenge in this context; no identity, private
// key, draft or network traffic is shared with any real account service.
const { publicKey, privateKey } = generateKeyPairSync("ed25519");
const testId = Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url").toString("hex");
const challenge = "Launchpad Sprite Studio fixture";
const proof = { id: testId, signature: sign(null, Buffer.from(challenge), privateKey).toString("hex") };

async function openPage(url, mobile, identity) {
  const context = await browser.newContext({
    viewport: mobile ? { width: 390, height: 844 } : { width: 1280, height: 850 },
    hasTouch: mobile, isMobile: mobile, serviceWorkers: "block", acceptDownloads: true,
  });
  await context.route("**/*", async route => {
    const req = route.request();
    const dest = new URL(req.url());
    try {
      if (dest.href === importURL) {
        const headers=await req.allHeaders();
        assert.equal(headers.cookie,undefined);
        assert.equal(headers.referer,undefined);
        return await route.fulfill({headers:{"access-control-allow-origin":home.origin},
          contentType:"application/json",body:importData});
      }
      assert.equal(dest.origin, home.origin);
      if (dest.pathname === "/try/store/auth") {
        assert.equal(req.method(), "POST");
        assert.equal((await req.allHeaders()).origin, home.origin);
        const command = req.postDataJSON();
        if (command.op === "methods") {
          assert.deepEqual(command, { op: "methods" });
          return await route.fulfill({ json: { google: false } });
        }
        if (command.op === "key") {
          assert.deepEqual(command, { op: "key" });
          return await route.fulfill({ json: { ticket: "studio", options: { challenge } } });
        }
        assert.deepEqual(command, { op: "finish", ticket: "studio", response: proof });
        identity = { id: "u-" + testId };
        return await route.fulfill({ json: identity });
      }
      if (dest.pathname === "/try/player/profile") {
        // Sign-in must observe the same actor in the active browser session
        // before it can reload and restore the unpublished draft.
        assert.equal(req.method(), "GET");
        assert.equal(identity?.id, "u-" + testId);
        return await route.fulfill({ json: identity });
      }
      if (await serveFixture(route, dest, identity)) return;
      assert.equal(req.method(), "GET");
      if (dest.pathname === "/favicon.ico") return await route.fulfill({ status: 204 });
      if (dest.pathname === "/try/sprites/kenney.png") return await serveThumbnail(route, dest);
      assert.ok(dest.pathname.startsWith(home.pathname) ||
        ["/try/store/device-id.mjs", "/try/community/target.mjs"].includes(dest.pathname), dest.pathname);
      // Exercise the release headers too. In particular a publication must
      // carry its same-origin envelope under Launchpad's default referrer policy.
      const response = await starterResponse(new Request(dest), {
        fetch: asset => fetch(asset, { redirect: "error" }),
      });
      assert.ok(response.ok, dest.pathname + " " + response.status);
      const headers = Object.fromEntries(response.headers);
      delete headers["content-encoding"];
      delete headers["content-length"];
      // Mirror public.ts's HTMLRewriter marker without modifying staged assets.
      const body = dest.pathname === home.pathname
        ? (await response.text()).replace("<body>", "<body data-launchpad>")
        : Buffer.from(await response.arrayBuffer());
      await route.fulfill({ status: response.status, headers, body });
    } catch (error) {
      errors.push(error.message);
      await route.abort();
    }
  });
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  page.on("pageerror", error => errors.push(error.message));
  page.on("dialog", dialog => dialog.type() === "prompt"
    ? dialog.accept("user/firefly") : dialog.accept());
  const [town] = await Promise.all([
    page.waitForResponse(r => r.url() === new URL("assets/tiny-town/town.png", home).href),
    page.goto(String(url)),
  ]);
  // Oracle: Kenney's original packed 192 x 176 Tiny Town 1.1 sheet.
  assert.equal(digest(await town.body()),
    "3a54d99ecde790d4fdea207a3644cf130fc56fa838f1beb1507c185a95b8e902");
  await ready(page);
  return page;
}

async function ready(page) {
  await page.locator('#group option[value="kenney"]').waitFor({ state: "attached" });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
    "Studio must fit the viewport");
  assert.deepEqual(errors, []);
}

async function download(page, selector) {
  const [file] = await Promise.all([page.waitForEvent("download"), page.click(selector)]);
  const chunks = [];
  for await (const chunk of await file.createReadStream()) chunks.push(chunk);
  assert.equal(await file.failure(), null);
  return Buffer.concat(chunks);
}

const pixel = page => page.locator("#draw").evaluate(canvas =>
  Array.from(canvas.getContext("2d").getImageData(0, 0, 1, 1).data));
const gold = [255, 201, 76, 255];

async function paintAndExport(page) {
  // Oracle: the scout's empty top-left pixel must receive the selected ink
  // from a real touch and survive undo, redo and animation edits.
  await page.selectOption("#group", "hero");
  await page.locator('button[title="hero/scout"]').tap();
  const canvas = page.locator("#draw");
  assert.deepEqual(await pixel(page), [0, 0, 0, 0]);
  await page.locator('#palette button[title="#ffc94c"]').tap();
  const rect = await canvas.boundingBox();
  await canvas.tap({ position: { x: rect.width / 48, y: rect.height / 48 } });
  assert.deepEqual(await pixel(page), gold);
  await page.tap("#undo");
  assert.deepEqual(await pixel(page), [0, 0, 0, 0]);
  await page.tap("#redo");
  assert.deepEqual(await pixel(page), gold);
  assert.equal(await page.locator('#swap option[value="hero/keeper"]').count(), 1);
  assert.equal(await page.locator('#swap option[value="creature/frog"]').count(), 0);

  // Oracle: the Nocturne transform applied independently to gold. A
  // preview must leave the editable data intact until explicitly baked.
  await page.selectOption("#effect", "nocturne");
  assert.deepEqual(await pixel(page), gold);
  await page.tap("#bake");
  const luma = .28 * 255 + .60 * 201 + .12 * 76;
  assert.deepEqual(await pixel(page), [Math.round(.52 * luma + 14), Math.round(.78 * luma + 14), 255, 255]);
  await page.tap("#undo");
  assert.deepEqual(await pixel(page), gold);

  // Oracle: eight original 110 ms frames plus one new 170 ms copy.
  await page.tap("#copy");
  await page.fill("#ms", "170");
  await page.locator("#ms").blur();
  assert.equal(await page.textContent("#length"), "1050 ms");
  await page.tap("#onion");
  assert.ok(await page.isVisible("#ghost"));
  await page.tap("#play");
  await page.waitForFunction(() => document.querySelector("#pos").textContent !== "2 / 9");
  await page.tap("#play");
  await page.locator("#film button").nth(1).tap();
  await page.tap("#del");
  await page.locator("#film button").first().tap();
  assert.equal(await page.textContent("#length"), "880 ms");
  assert.deepEqual(await pixel(page), gold);

  // Oracle: one edited pixel in the IDSP1 patch, SHA-256 over the exact
  // original base export, and the PNG file's IHDR dimensions and signature.
  await page.tap("#export");
  const original = await download(page, "#basefile");
  const patch = JSON.parse(await download(page, "#patch"));
  assert.equal(patch.v, "IDSP1");
  assert.equal(patch.base, "hero/scout");
  assert.equal(patch.hash, digest(original));
  assert.deepEqual(patch.frames, Array.from({ length: 8 }, (_, source) =>
    ({ source, ms: 110, edits: source ? [] : [[0, 13]] })));
  const sheet = await download(page, "#sheet");
  assert.equal(sheet.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
  assert.equal(sheet.readUInt32BE(16), 192);
  assert.equal(sheet.readUInt32BE(20), 24);
  await page.click("#send [data-close]");
  return patch;
}

async function checkKenney(page) {
  // Search the real staged catalog, but never request anything off-site.
  // A single page should have a fixed-size grid even for tens of thousands
  // of matches. Browsing, paging and searching must not write those matches.
  const before = references.length;
  await page.selectOption("#group", "external");
  const grid = page.locator("#grid button[title]");
  await grid.nth(23).waitFor({state:"attached"});
  assert.equal(await grid.count(), 24);
  const first = await grid.first().getAttribute("title");
  await page.tap("#catalogNext");
  await page.waitForFunction(title => document.querySelector("#grid button[title]")?.title !== title, first);
  await grid.nth(23).waitFor({state:"attached"});
  assert.notEqual(await grid.first().getAttribute("title"), first);
  await page.tap("#catalogPrev");
  await page.waitForFunction(title => document.querySelector("#grid button[title]")?.title === title, first);
  await page.fill("#search", kenneyName);
  await page.waitForFunction(() => document.querySelectorAll("#grid button").length === 1);
  const thumbnail = page.locator('#grid button[title="' + kenneyName + '"] img');
  await thumbnail.scrollIntoViewIfNeeded();
  assert.equal(await thumbnail.evaluate(async img => {
    await img.decode();
    return img.naturalWidth === 16 && img.naturalHeight === 16 &&
      new URL(img.src).searchParams.get("name");
  }), kenneyName);
  assert.ok(checkedThumbnail);
  assert.equal(await grid.count(), 1);
  assert.equal(references.length, before);

  await page.selectOption("#group", "packs");
  await page.fill("#search", "tiny town");
  await page.waitForFunction(() => document.querySelectorAll("#grid a").length === 1);
  assert.equal(await page.locator('#grid a[href="https://kenney.nl/assets/tiny-town"]').count(), 1);
  await page.selectOption("#group", "kenney");
  assert.equal(await page.locator("#grid button").count(), 132);
  await page.locator('button[title="kenney/tiny-town/tiles/tile_0037.png"]').tap();
  // Oracle: tile 37 starts at (16,48) on the original 12-column sheet.
  // Compare every RGBA component against a direct crop outside the editor.
  assert.ok(await page.locator("#draw").evaluate(async canvas => {
    const image = new Image();
    image.src = "assets/tiny-town/town.png";
    await image.decode();
    const crop = document.createElement("canvas");
    crop.width = crop.height = 16;
    const context = crop.getContext("2d");
    context.drawImage(image, -16, -48);
    const expected = context.getImageData(0, 0, 16, 16).data;
    const actual = canvas.getContext("2d").getImageData(0, 0, 16, 16).data;
    return canvas.width === 16 && canvas.height === 16 && expected.every((v, i) => v === actual[i]);
  }));
}

async function checkPackWorkflow() {
  const page = await openPage(home, true, null);
  const prior = references.length;
  const pack = page.locator('#grid [data-pack="cartography-pack"]');
  const cards = page.locator('#grid button[data-catalog]');
  // This pack and both retina and regular houseChimney.png are in the staged index.
  // Start in the compact phone layout, then exercise search in both directions.
  const search = await page.locator("#search").boundingBox();
  assert.ok(search && search.y >= 0 && search.y + search.height <= 844);
  await page.tap("#packMode");
  await page.fill("#search", "map cartography");
  await pack.tap();
  await page.locator("#packTools").waitFor();
  assert.equal(await page.inputValue("#packFilter"), "cartography-pack");
  await page.tap("#pinPack");
  assert.equal(await page.getAttribute("#pinPack", "aria-pressed"), "true");
  await page.tap("#clearPack");
  assert.equal(await page.inputValue("#packFilter"), "");
  await page.reload();
  await ready(page);
  await page.selectOption("#group", "pinned");
  await pack.tap();
  await page.locator("#packTools").waitFor();
  let attempts = 0;
  const chimney = "kenney/2d/cartography-pack/housechimney.png";
  await page.route(url => url.searchParams.get("name") === chimney, route => {
    if (++attempts <= 2) return route.fulfill({ status: 503 });
    return route.fulfill({ contentType:"image/png", body:sample });
  });
  await page.fill("#search", "chimney cartography house");
  await page.locator("#retry").waitFor();
  assert.equal(attempts, 2, "Each failed preview gets one automatic retry");
  assert.equal(await cards.count(), 2);
  await page.tap("#retry");
  await page.waitForFunction(() => [...document.querySelectorAll("#grid img")].every(img => img.naturalWidth > 0));
  assert.equal(attempts, 3);
  await page.tap("#selectMany");
  await cards.first().tap();
  assert.equal(await page.textContent("#copyPicks"), "Add 1");
  await page.tap("#pickPage");
  assert.equal(await page.textContent("#copyPicks"), "Add 2");
  await page.tap("#copyPicks");
  await page.locator("#viewSaved").waitFor();
  assert.match(await page.textContent("#batchStatus"), /2 of 2 added/);
  await page.tap("#viewSaved");
  assert.equal(await page.locator('#grid button[title^="user/cartography-pack/"]').count(), 2);
  assert.equal(references.length, prior, "Browsing and adding local copies must not post graph references");

  await page.tap("#import");
  const file = { name:"small.png", mimeType:"image/png", buffer:sample };
  await page.setInputFiles("#file", [file, file, { ...file, name:"broken.png", buffer:Buffer.from("broken") }]);
  await page.locator("#viewSaved").waitFor();
  assert.match(await page.textContent("#batchStatus"), /2 of 3 added.*1 failed/);
  assert.match(await page.textContent("#batchErrors"), /broken\.png/);
  await page.tap("#viewSaved");
  await page.reload();
  await ready(page);
  await page.selectOption("#group", "saved");
  assert.equal(await page.locator("#grid button").count(), 4);
  await page.locator('#grid button[title="user/small-2"]').tap();
  assert.match(await page.textContent("#hint"), /user\/small-2/);
  assert.equal(references.length, prior);
  assert.equal(published.length, 0);
  await page.route(url => url.pathname === "/try/player/", route =>
    route.fulfill({ contentType:"text/html", body:"<title>Player</title>" }));
  await page.tap("#playLocal");
  await page.waitForURL(new URL("/try/player/?app=pacifism#localSprite", home).href);
  assert.equal(await page.evaluate(() => sessionStorage.getItem("id.studio.pilot.v1")), "user/small-2");
  await page.context().close();
}

// The actual Launchpad graph handler processes publication, pagination and
// descriptor/blob reads. Only account identity, D1 and R2 are local fixtures.
const db = new DatabaseSync(":memory:");
const blobs = new Map();
const putAttempts = new Map();
const actor = { id: "u-" + "a".repeat(64) };
const remixer = { id: "u-" + "b".repeat(64) };
const graph = {
  GRAPH: {
    prepare(sql) {
      // Cloudflare's prepare is lazy, including when a batch creates its tables.
      let values = [];
      const query = () => db.prepare(sql).all(...values);
      return {
        bind(...args) {
          values = args.map(v => v instanceof ArrayBuffer ? new Uint8Array(v) : v);
          return this;
        },
        first() { return query()[0] ?? null; },
        all() { return { results: query() }; },
        run() { return this.all(); },
      };
    },
    batch(statements) {
      db.exec("BEGIN");
      try {
        const result = statements.map(s => s.run());
        db.exec("COMMIT");
        return result;
      } catch (e) {
        db.exec("ROLLBACK");
        throw e;
      }
    },
  },
  GRAPH_BLOBS: {
    async put(key, data, options) {
      putAttempts.set(key, (putAttempts.get(key) ?? 0) + 1);
      if (options?.onlyIf?.etagDoesNotMatch === "*" && blobs.has(key)) return null;
      blobs.set(key, Uint8Array.from(data));
      return {};
    },
    async get(key) {
      const value = blobs.get(key);
      return value && { arrayBuffer: async () => value.slice().buffer };
    },
  },
};
const published = [];
const guestReads = [];
const references = [];
const queries = [];
async function serveFixture(route, dest, identity) {
  if (dest.pathname !== "/try/graph/api") return false;
  const req = route.request();
  const headers = await req.allHeaders();
  const body = req.postDataBuffer();
  if (body) headers["content-length"] = String(body.length);
  const request = new Request(dest, { method: req.method(), headers, body });
  const writing = request.method === "POST";
  const reference = writing && dest.searchParams.get("reference") === "1";
  if (writing) {
    assert.equal(dest.searchParams.get("room"), "sprites");
    if (reference) {
      // A catalog request names a known entry. App-local pixels, usernames,
      // and session state must never travel as part of an anonymous lookup.
      const input = JSON.parse(body);
      assert.deepEqual(Object.keys(input), ["reference"]);
      assert.equal(typeof input.reference, "string");
      assert.ok(!input.reference.startsWith("user/"), input.reference);
    }
  } else {
    queries.push(Object.fromEntries(dest.searchParams));
    if (!identity) guestReads.push(queries.at(-1));
  }
  const res = await graphResponse(request, graph, reference ? null : identity, () => true);
  const bytes = Buffer.from(await res.arrayBuffer());
  if (writing && !reference && !identity) {
    assert.equal(res.status, 401);
  } else if (!res.ok) {
    errors.push([res.status, dest.pathname + dest.search, bytes.toString()]);
  } else if (reference) {
    references.push({ name: JSON.parse(body).reference, id: JSON.parse(bytes).id, guest: !identity });
  } else if (writing) {
    published.push(JSON.parse(body));
  }
  await route.fulfill({ status: res.status, headers: Object.fromEntries(res.headers), body: bytes });
  return true;
}

async function checkDeviceSave(page, patch) {
  // Oracle: a new document in the same browser profile restores the edit,
  // and neither local save nor restoring the file publishes it.
  await page.tap("#save");
  const saved = page.locator('button[title="user/firefly"]');
  await saved.waitFor();
  await page.reload();
  await ready(page);
  await page.selectOption("#group", "saved");
  await saved.tap();
  assert.deepEqual(await pixel(page), gold);

  const local=await page.evaluate(async()=>{
    const { savedPilots }=await import("./pilot.mjs");
    const [pilot]=await savedPilots();
    return { name:pilot.name,patch:JSON.parse(await pilot.patch()) };
  });
  assert.deepEqual(local,{name:"user/firefly",patch});
  assert.equal(published.length,0);

  await page.selectOption("#group", "hero");
  await page.locator('button[title="hero/scout"]').tap();
  await page.tap("#import");
  const importPatch = p => page.setInputFiles("#file", {
    name: "changes.idsp.json", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(p)),
  });
  await importPatch({ ...patch, hash: "0".repeat(64) });
  await page.locator("#loadmsg").filter({ hasText: /revision|mismatch|wrong base/i }).waitFor();
  assert.deepEqual(await pixel(page), [0, 0, 0, 0]);
  await importPatch(patch);
  await page.locator("#load").waitFor({ state: "hidden" });
  assert.deepEqual(await pixel(page), gold);
  assert.equal(published.length, 0);
}

async function publish(page, label, resume = false) {
  const before = published.length;
  if (resume) {
    await page.locator("#sharing").waitFor();
    assert.equal(await page.inputValue("#publicName"), label);
  } else {
    await page.click("#share");
    await page.fill("#publicName", label);
  }
  assert.equal(published.length, before, "opening Share alone must never publish");
  assert.equal(await page.isVisible("#receipt"), false);
  await page.click("#publish");
  await page.locator("#receipt").waitFor();
  const link = new URL(await page.inputValue("#shareUrl"));
  assert.equal(link.origin, home.origin);
  assert.equal(link.pathname, home.pathname);
  assert.equal(published.length, before + 1);
  const { name, slot, width, height, frames } = published[before].sprite;
  assert.equal(name, label);

  // Oracle: the link targets the canonical descriptor of the exact drawing.
  const bytes = new TextEncoder().encode(JSON.stringify({
    name, slot, width, height, frames: frames.map(({ ms, pixels }) => ({ ms, pixels })),
  }));
  const revision = descriptor({
    kind: "file", format: "json", hash: blake3Id(bytes), label: name, size: bytes.length,
    sources: ["id:sprite/v1"],
  });
  assert.equal(link.searchParams.get("sprite"), revision);
  assert.equal(await page.isVisible("#tryPilot"), frames.length === 8);
  if (frames.length === 8) {
    const game = new URL(await page.getAttribute("#tryPilot", "href"), home);
    assert.equal(game.origin, home.origin);
    assert.equal(game.pathname, "/try/player/");
    assert.equal(game.searchParams.get("app"), "pacifism");
    assert.equal(game.searchParams.get("sprite"), revision);
  }
  return { link, revision, frames, name };
}

async function openGalleryItem(page, name) {
  await page.click("#galleryBtn");
  const card=page.locator(`#community button[title="${name}"]:enabled`);
  await card.waitFor();
  assert.match(await card.textContent(),/By [A-Za-z ]+ \d+/);
  assert.doesNotMatch(await card.innerHTML(),/u-[a-f0-9]{8}/,"no actor ID in gallery credits or tooltip");
  await card.click();
  await page.locator("#gallery").waitFor({ state: "hidden" });
}

async function checkFrames(page, frames) {
  await page.click("#export");
  const exported = JSON.parse(await download(page, "#full"));
  assert.deepEqual(exported.frames, frames, "recipient must recover every frame, pixel and duration");
  await page.click("#send [data-close]");
}

async function checkCatalog() {
  const initial = await graphResponse(new Request(new URL("/try/graph/api?room=sprites", home)), graph);
  assert.equal(initial.status, 200);
  assert.deepEqual((await initial.json()).items, []);
  const name = "hero/ranger";
  const { width, height, slot, frames } = art.find(s => s.name === name);
  // Derive the expected descriptor from the original artwork independently
  // of the catalog endpoint, editor and graph reader.
  const bytes = Buffer.from(JSON.stringify({ name, slot, width, height, frames }));
  const id = descriptor({
    kind: "file", format: "json", hash: blake3Id(bytes), label: name,
    size: bytes.length, sources: ["id:sprite/v1", "id:sprite/v1/catalog"],
  });
  const existing = () => db.prepare("SELECT actor FROM events WHERE room='sprites' AND id=?")
    .all(id).map(row => row.actor);
  for (const visitor of [1, 2]) {
    const page = await openPage(home, visitor === 1, null);
    await page.selectOption("#group", "hero");
    await page.fill("#search", "ranger");
    await page.waitForFunction(() => document.querySelectorAll("#grid button").length === 1);
    const card = page.locator('#grid button[title="hero/ranger"]');
    await card.waitFor();
    assert.equal(await page.locator("#grid button").count(), 1);
    if (visitor === 1) assert.deepEqual(existing(), [], "browsing does not populate graph entries");
    await card.click();
    await page.waitForFunction(value => document.querySelector("#assetID")?.value === value, id);
    assert.equal(await page.isVisible("#copyID"), true);
    assert.deepEqual(existing(), ["id:catalog"], "one catalog event, even across unrelated sessions");
    const key = "public/v1/"+blake3Id(bytes);
    assert.deepEqual(Buffer.from(blobs.get(key)), bytes);
    assert.equal(putAttempts.get(key), 1, "a second client reuses the stored blob");
    await checkFrames(page, frames);
    await page.context().close();
  }
  assert.ok(references.some(r => r.name === name && r.guest && r.id === id));
  // A pasted revision is a lookup, even if the selected pack has no name
  // matches. Only the explicit action may contact the public graph.
  for (const touch of [true, false]) {
    const recipient = await openPage(home, touch, null);
    if (touch) await recipient.selectOption("#group", "external");
    const reads = () => guestReads.filter(read => read.blob === id).length;
    const beforeLookup = reads();
    await recipient.fill("#search", id);
    const open = recipient.getByRole("button", { name: "Open graph sprite", exact: true });
    await open.waitFor();
    assert.equal(reads(), beforeLookup, "typing alone does not fetch a graph object");
    assert.equal(await recipient.locator("#count").innerText(), "Graph ID");
    if (touch) await open.tap();
    else await recipient.press("#search", "Enter");
    await recipient.waitForFunction(value => document.querySelector("#assetID")?.value === value, id);
    assert.ok(reads() > beforeLookup, "the requested revision was read");
    await checkFrames(recipient, frames);
    await recipient.fill("#search", "sha256:" + digest(bytes));
    await recipient.getByRole("button", { name: "Look up SHA-256", exact: true }).waitFor();
    await recipient.fill("#search", "content/raw-blake3-256.short");
    await recipient.locator("#grid > small").waitFor();
    assert.equal(await open.count(), 0, "a malformed address offers no graph lookup");
    await recipient.context().close();
  }
  const url = new URL(home);
  url.searchParams.set("sprite", id);
  const reopened = await openPage(url, false, null);
  await reopened.waitForFunction(value => document.querySelector("#assetID")?.value === value, id);
  await checkFrames(reopened, frames);
  assert.ok(guestReads.some(read => read.blob === id));
  // An independent consuming app only imports the staged SDK. Verify name,
  // revision and SHA-256 give it the same artwork, including all eight cels.
  const sdk = await reopened.evaluate(async ({ name, id, sha256, tile }) => {
    const { createCatalog } = await import("./sdk.mjs");
    const catalog = createCatalog();
    const page = await catalog.search({ limit: 1 });
    const match = await catalog.search({ source:"kenney", q:tile, frames:1 });
    const byName = await catalog.resolve(name);
    const byId = await catalog.resolve(id);
    const byHash = await catalog.resolve("sha256:" + sha256);
    const reply = await catalog.bind({key:name, slot:"hero", width:24, height:24, frames:8});
    return {
      reply,
      total:page.total, next:page.next, selected:match.items.map(row => row.name),
      ids:[byName.id, byId.id, byHash.id, await catalog.reference(name)],
      same:[byId, byHash].every(item => JSON.stringify(item.sprite) === JSON.stringify(byName.sprite)),
      frames:byName.sprite.frames,
    };
  }, { name,id,sha256:digest(bytes),tile:kenneyName });
  assert.equal(sdk.total, art.length + 132 + 48192);
  assert.equal(sdk.next, 1);
  assert.deepEqual(sdk.selected, [kenneyName]);
  assert.deepEqual(sdk.ids, [id,id,id,id]);
  assert.equal(sdk.same,true);
  assert.deepEqual(sdk.frames, frames);
  const inks = ["", ...palettes.grove];
  assert.equal(sdk.reply.id, id);
  assert.equal(sdk.reply.sha256, digest(bytes));
  assert.deepEqual(sdk.reply.asset.frames.map(({ms,pixels}) => ({
    ms, pixels:pixels.map(ink => inks[ink]),
  })), frames, "Roc's indexed reply must reconstruct every source pixel");
  await reopened.context().close();
  assert.equal(published.length, 0, "a catalog reference is never published as a user drawing");
  return id;
}

// Oracle: the game must see a late private restore without being reopened,
// survive a failed first read, and refuse stale pixels after a name is reused.
async function checkLateDrawing(){
  const page=await openPage(home,true,null);
  const name="user/late-arrival";
  const before=[queries.length,published.length,references.length];
  await page.evaluate(async name=>{
    const { mountPicker,localPilot,pilotPatch }=await import("./pilot.mjs");
    const button=document.createElement("button");
    document.body.prepend(button);
    window.applied=[];
    window.idSaveSuffix="/picker-test";
    // The real IndexedDB open can fail transiently on a mobile device.
    const open=indexedDB.open;
    indexedDB.open=function(...args){
      if(args[0]==="id.sprite-studio/picker-test"){
        delete indexedDB.open;
        throw new DOMException("Temporary failure","UnknownError");
      }
      return open.apply(this,args);
    };
    window.picker=mountPicker(button,{
      label:"pilot",base:"hero/pilot",key:"pacifism/resume",
      prepare:pilotPatch,adaptDevice:localPilot,
      apply:(raw,choice)=>window.applied.push({choice,patch:JSON.parse(raw)}),
    });
    window.picker.open("device",name);
  },name);
  const modal=page.locator("dialog.id-skins");
  await modal.locator(".skin-retry").tap();
  await modal.locator(".skin-status").filter({hasText:"No matches"}).waitFor();
  const save=async (color,notify)=>page.evaluate(async ({color,notify,name})=>{
    const db=await new Promise((resolve,reject)=>{
      const req=indexedDB.open("id.sprite-studio/picker-test",1);
      req.onsuccess=()=>resolve(req.result);
      req.onerror=()=>reject(req.error);
    });
    await new Promise((resolve,reject)=>{
      const tx=db.transaction("drawings","readwrite");
      tx.objectStore("drawings").put({name,artwork:{name,slot:"icon",width:2,height:1,
        frames:[{ms:100,pixels:[color,""]}]}});
      tx.oncomplete=resolve;
      tx.onabort=()=>reject(tx.error);
    });
    db.close();
    if(notify)window.dispatchEvent(new CustomEvent("id-saves-restored",
      {detail:{kind:"sprite",names:[name]}}));
  },{color,notify,name});
  await save("#ffc94c",true);
  await modal.locator('.skin-card[aria-pressed="true"]').waitFor();
  assert.equal(await modal.locator(".skin-search").inputValue(),name);
  await save("#3388ff",false);
  await modal.locator(".skin-use").tap();
  await modal.locator(".skin-status").filter({hasText:"changed or is missing"}).waitFor();
  assert.equal(await page.evaluate(()=>window.applied.length),0);
  await modal.locator(".skin-retry").tap();
  await modal.locator('.skin-card[aria-pressed="true"]').waitFor();
  await modal.locator(".skin-use").tap();
  await modal.waitFor({state:"hidden"});
  const applied=await page.evaluate(()=>window.applied);
  assert.equal(applied.length,1);
  assert.equal(applied[0].choice.name,name);
  assert.equal(applied[0].choice.source,"device");
  assert.equal(applied[0].patch.v,"IDSP1");
  assert.deepEqual([queries.length,published.length,references.length],before,
    "a private restore and equip must make no graph requests");
  await page.context().close();
}

async function mountPicker(page) {
  // Exercise the shipped picker and the actual Pacifism patch adapter. Only
  // the game loop is replaced by a collector for the resulting IDSP1 events.
  await page.evaluate(async () => {
    const { mountPicker, pilotPatch, referenceSprite } = await import("./pilot.mjs");
    const open = document.createElement("button");
    open.textContent = "Customize pilot";
    open.id = "testChoose";
    document.body.prepend(open);
    window.installed = [];
    window.picker = mountPicker(open, {
      label: "pilot", base: "hero/pilot", key: "pacifism/test",
      reference: referenceSprite, prepare: pilotPatch,
      apply: (raw, choice) => window.installed.push({ choice, patch: JSON.parse(raw) }),
    });
  });
}

async function checkPicker(page, patch, stockId, sharedId) {
  const count = published.length;
  await page.click("#sharing [data-close]");
  await mountPicker(page);
  const modal = page.locator("dialog.id-skins");
  const open = () => page.tap("#testChoose");
  const select = async name => {
    await modal.locator('.skin-card[title^="' + name + '"]').tap();
    await modal.locator(".skin-use").tap();
    await modal.waitFor({state:"hidden"});
    return page.evaluate(() => window.installed.at(-1));
  };
  await open();
  await modal.locator(".skin-search").fill("rang");
  await modal.locator('.skin-card[title="hero/ranger"]').waitFor();
  assert.equal(await modal.locator(".skin-card").count(), 1);
  const stock = await select("hero/ranger");
  assert.equal(stock.choice.id, stockId);
  assert.equal(stock.patch.base, "hero/ranger");
  await open();
  await modal.locator('[data-source="device"]').tap();
  const local = await select("user/firefly");
  assert.equal(local.choice.source, "device");
  assert.ok(!local.choice.id);
  assert.deepEqual(local.patch, patch);

  // The public gallery also contains a nine-frame remix. It cannot be
  // installed into this eight-frame slot or appear among compatible results.
  await open();
  await modal.locator('[data-source="public"]').tap();
  await modal.locator('.skin-card[title^="user/moonrise"]:enabled').waitFor();
  assert.equal(await modal.locator('.skin-card[title^="user/twilight"]').count(), 0);
  assert.doesNotMatch(await modal.locator(".skin-grid").innerHTML(),/u-[a-f0-9]{8}/,
    "picker cards must not expose account IDs in captions, tooltips or accessible names");
  await modal.locator(".skin-search").fill("sunri");
  const shared = await select("user/sunrise");
  assert.deepEqual(shared.patch, patch);
  assert.equal(shared.choice.id, sharedId);
  assert.equal(shared.choice.source, "public");
  assert.ok(queries.some(q => q.q === "sunri" && q.origin === "user" && q.slot === "hero" &&
    q.width === "24" && q.height === "24" && q.frames === "8"));

  // A fresh document must restore the pinned revision, then forget it when
  // the player asks to return to the default pilot.
  await page.reload();
  await ready(page);
  await mountPicker(page);
  assert.equal(await page.evaluate(() => window.picker.restore()), true);
  assert.deepEqual(await page.evaluate(() => window.installed), [shared]);
  await open();
  await modal.locator(".skin-reset").tap();
  await modal.waitFor({state:"hidden"});
  assert.equal(await page.evaluate(() => window.installed.at(-1).choice.reset), true);
  assert.equal(await page.evaluate(() => window.picker.restore()), false);
  assert.equal(published.length, count, "equipping a public or private skin does not publish it");
}

async function checkSharing(page, patch) {
  const { link, revision, frames, name } = await publish(page, "user/sunrise");
  const { slot, width, height } = published[0].sprite;
  assert.deepEqual([slot, width, height, frames.length, frames[0].pixels[0]],
    ["hero", 24, 24, 8, "#ffc94c"]);

  // Oracle: a recipient with no account or prior browser state can follow
  // the link and recover the animation from descriptor and blob reads alone.
  const receiver = await openPage(link, false, null);
  await receiver.waitForFunction(() =>
    document.querySelector("#draw").getContext("2d").getImageData(0, 0, 1, 1).data[3] === 255);
  assert.deepEqual(await pixel(receiver), gold);
  assert.ok(guestReads.some(entry => entry.room === "sprites" && entry.sprite === revision));
  assert.ok(guestReads.some(entry => entry.blob === revision));
  // Oracle: Pacifism's staged importer should reproduce the very same
  // single-pixel Roc patch as the author's manual export.
  const pilot = await receiver.evaluate(async id => {
    const { sharedPilot } = await import("./pilot.mjs");
    return JSON.parse(await sharedPilot(id));
  }, revision);
  assert.deepEqual(pilot, patch);
  await checkFrames(receiver, frames);
  assert.equal(published.length, 1, "a read and local export must not publish");

  // Oracle: a second account discovers the artwork without the link,
  // erases one pixel, and publishes a distinct revision with its own credit.
  const editor = await openPage(home, false, remixer);
  await openGalleryItem(editor, name);
  assert.deepEqual(await pixel(editor), gold);
  await editor.click('button[data-tool="Erase"]');
  const canvas = editor.locator("#draw");
  const rect = await canvas.boundingBox();
  await canvas.click({ position: { x: rect.width / 48, y: rect.height / 48 } });
  assert.deepEqual(await pixel(editor), [0, 0, 0, 0]);
  const remix = await publish(editor, "user/moonrise");
  const edited = structuredClone(frames);
  edited[0].pixels[0] = "";
  assert.deepEqual(remix.frames, edited);
  assert.equal(published[1].parent, revision);
  assert.notEqual(remix.revision, revision);
  const edge = db.prepare("SELECT actor, body FROM objects WHERE src=? AND dst=?")
    .get(remix.revision, revision);
  assert.equal(edge.actor, remixer.id);
  assert.equal(JSON.parse(edge.body).relation, "remix-of");

  // Both versions must be independently accessible to a guest.
  await openGalleryItem(receiver, remix.name);
  await checkFrames(receiver, edited);
  await openGalleryItem(receiver, name);
  await checkFrames(receiver, frames);
  assert.ok(guestReads.some(entry => entry.room === "sprites" && !entry.sprite));

  // Oracle: an explicit anonymous publish reaches the same handler, which
  // returns 401. Keep the draft editable and offer sign-in without a receipt.
  await receiver.click("#blank");
  await receiver.click("#share");
  await receiver.fill("#publicName", "user/twilight");
  const [denied] = await Promise.all([
    receiver.waitForResponse(r => r.request().method() === "POST" &&
      new URL(r.url()).pathname === "/try/graph/api"),
    receiver.click("#publish"),
  ]);
  assert.equal(denied.status(), 401);
  await receiver.locator("#signIn").waitFor();
  assert.equal(await receiver.isVisible("#receipt"), false);
  assert.equal(published.length, 2);
  const credits = db.prepare("SELECT id, actor FROM events WHERE room='sprites' AND actor<>'id:catalog' ORDER BY seq").all();
  assert.deepEqual(credits.map(row => [row.id, row.actor]),
    [[revision, actor.id], [remix.revision, remixer.id]]);

  // Oracle: the live account module reloads the page. The public name,
  // ancestor and unsaved ninth frame survive, with no automatic publication.
  await receiver.click("#signIn");
  await receiver.locator("#modal #login").waitFor();
  await receiver.click("#form details summary");
  await receiver.click("#challenge");
  await receiver.locator("#proof textarea").waitFor();
  assert.equal(await receiver.inputValue("#proof textarea"), challenge);
  await receiver.fill("#pub", proof.id);
  await receiver.fill("#sig", proof.signature);
  await Promise.all([
    receiver.waitForEvent("domcontentloaded"),
    receiver.click("#confirm-key"),
  ]);
  await ready(receiver);
  await receiver.locator("#sharing").waitFor();
  assert.equal(await receiver.textContent("#pos"), "2 / 9");
  assert.equal(published.length, 2);
  const resumed = await publish(receiver, "user/twilight", true);
  const expected = structuredClone(frames);
  expected.splice(1, 0, { ms: 110, pixels: Array(24 * 24).fill("") });
  assert.deepEqual(resumed.frames, expected);
  assert.equal(published[2].parent, revision);
  assert.equal(db.prepare("SELECT actor FROM events WHERE id=?").get(resumed.revision).actor, "u-" + testId);
  return revision;
}

try {
  const importer = await openPage(home,false,null);
  await importer.click("#import");
  await importer.fill("#url",importURL);
  await importer.fill("#pin",digest(importData));
  await importer.click("#fetch");
  await importer.locator("#load").waitFor({state:"hidden"});
  assert.match(await importer.textContent("#hint"),/user\/import/);
  assert.equal(references.length,0);
  assert.equal(published.length,0);
  await importer.context().close();
  await checkPackWorkflow();
  await checkLateDrawing();
  const stockId = await checkCatalog();
  const page = await openPage(home, true, actor);
  await checkKenney(page);
  const patch = await paintAndExport(page);
  await checkDeviceSave(page, patch);
  const sharedId = await checkSharing(page, patch);
  await checkPicker(page, patch, stockId, sharedId);
  assert.deepEqual(errors, []);
  console.log("Verified pack search and pinning, preview retries, multi-file imports, private pilot handoff, catalog IDs and graph reuse, touch drawing, Nocturne, timing, PNG, Tiny Town, IDSP1, local reload, graph links, picker persistence, gallery remix, guest access and sign-in draft recovery.");
} catch (error) {
  for (const context of browser.contexts()) {
    for (const page of context.pages()) {
      console.error("Studio", page.url(), await page.locator("output").allTextContents().catch(() => []));
    }
  }
  console.error(errors);
  throw error;
} finally {
  await browser.close();
  db.close();
}
