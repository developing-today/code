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
const { descriptor, digest: blake3Id } = await import("../graph/pack.mjs");
const digest = bytes => createHash("sha256").update(bytes).digest("hex");
const errors = [];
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
        return await route.fulfill({ json: {} });
      }
      if (await serveFixture(route, dest, identity)) return;
      assert.equal(req.method(), "GET");
      if (dest.pathname === "/favicon.ico") return await route.fulfill({ status: 204 });
      assert.ok(dest.pathname.startsWith(home.pathname), dest.pathname);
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
  await page.selectOption("#group", "packs");
  await page.fill("#search", "tiny town");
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

// The actual Launchpad graph handler processes publication, pagination and
// descriptor/blob reads. Only account identity, D1 and R2 are local fixtures.
const db = new DatabaseSync(":memory:");
const blobs = new Map();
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
async function serveFixture(route, dest, identity) {
  if (dest.pathname !== "/try/graph/api") return false;
  const req = route.request();
  const headers = await req.allHeaders();
  const body = req.postDataBuffer();
  if (body) headers["content-length"] = String(body.length);
  const request = new Request(dest, { method: req.method(), headers, body });
  const writing = request.method === "POST";
  if (writing) {
    assert.equal(dest.searchParams.get("room"), "sprites");
  } else if (!identity) {
    guestReads.push(Object.fromEntries(dest.searchParams));
  }
  const res = await graphResponse(request, graph, identity, () => true);
  const bytes = Buffer.from(await res.arrayBuffer());
  if (writing && !identity) {
    assert.equal(res.status, 401);
  } else if (!res.ok) {
    errors.push([res.status, dest.pathname, bytes.toString()]);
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
  await page.locator(`#community button[title="${name}"]`).click();
  await page.locator("#gallery").waitFor({ state: "hidden" });
}

async function checkFrames(page, frames) {
  await page.click("#export");
  const exported = JSON.parse(await download(page, "#full"));
  assert.deepEqual(exported.frames, frames, "recipient must recover every frame, pixel and duration");
  await page.click("#send [data-close]");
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
  const credits = db.prepare("SELECT id, actor FROM events WHERE room='sprites' ORDER BY seq").all();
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
}

try {
  const page = await openPage(home, true, actor);
  await checkKenney(page);
  const patch = await paintAndExport(page);
  await checkDeviceSave(page, patch);
  await checkSharing(page, patch);
  assert.deepEqual(errors, []);
  console.log("Verified touch drawing, Nocturne, timing, PNG, Tiny Town, IDSP1, local reload, graph links, pilot import, gallery remix, guest access and sign-in draft recovery.");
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
