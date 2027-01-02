// Run after the eight listed WASM modules are built in
// starter-tools.nix with browser=true. This stages the real player sources.
// Oracle: the staged player restores the committed tool command and result
// together after a cold reload, while reset/invalid edits do not replace it.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

const args = process.argv.slice(2);
const aquariumOnly = args[0] === "--aquarium-only";
const sizesAndRoof = args[0] === "--sizes-and-roof";
if (aquariumOnly || sizesAndRoof) args.shift();
const published = args[1];
if (args.length && (args.length !== 2 || args[0] !== "--published" || !/^[a-f0-9]{40}$/.test(published)))
  throw Error("Usage: node test/tool-restore-browser.mjs [--aquarium-only|--sizes-and-roof] [--published FULL_RELEASE_SHA]");
const origin = published ? "https://id-launchpad.developing-today.workers.dev" : "https://id.test";
const base = origin + "/try/player/";
const ids = sizesAndRoof ? ["shoe-size-convert", "roof-pitch-calc"] : aquariumOnly ? ["aquarium-stocking"] : ["subnet-cidr", "resistor-code", "ohms-led-divider", "decks", "graph-explorer",
  "gemini-viewer", "gopher-viewer", "html-viewer"];
async function stagePlayer() {
  await mkdir("built", { recursive: true });
  const stage = await mkdtemp("built/tool-restore-");
  const player = join(stage, "try/player");
  await mkdir(join(player, "apps"), { recursive: true });
  await cp("player", player, { recursive: true });
  await cp("community", join(stage, "try/community"), { recursive: true });
  await mkdir(join(stage, "try/platforms"), { recursive: true });
  for (const file of ["diagnostics-panel.mjs", "notices-panel.mjs", "system-registry.mjs", "first-load-notice.mjs"]) {
    await cp(join("platforms", file), join(stage, "try/platforms", file));
  }
  await cp("platforms/notices", join(stage, "try/platforms/notices"), { recursive: true });
  const web = "../id/examples/roc-web-wasm/web";
  for (const file of ["renderer.mjs", "runtime.mjs", "live-session.mjs", "run-replay.mjs", "midway.mjs", "styles.css"]) {
    await cp(join(web, file), join(player, file));
  }
  await cp(join(web, "runtime.mjs"), join(stage, "try/runtime.mjs"));
  await mkdir(join(stage, "try/store"), { recursive: true });
  await cp("store/icon.svg", join(stage, "try/store/icon.svg"));
  const packaged = JSON.parse(await readFile("src/packaged.json", "utf8"));
  const catalog = [];
  for (const id of ids) {
    const source = `../id/examples/roc-web-wasm/web/apps/${id}-web.wasm`;
    const wasm = await readFile(source);
    await writeFile(join(player, "apps", `${id}-web.wasm`), wasm);
    const entry = packaged.find(app => app.id === id);
    assert.ok(entry, `packaged app ${id}`);
    catalog.push({
      ...entry,
      wasmSha256: createHash("sha256").update(wasm).digest("hex"),
    });
  }
  await writeFile(join(player, "catalog.json"), JSON.stringify(catalog));
  return stage;
}
// Explicit public mode makes anonymous static GETs only. No retained
// sessions, service workers, graph writes or score submissions.
async function checkedRevision() {
  const response = await fetch(origin + "/version", { credentials: "omit", cache: "no-store",
    redirect: "error", signal: AbortSignal.timeout(20000) });
  assert.equal(response.status, 200);
  assert.equal((await response.json()).version, published, "Published revision changed");
}
const seen = new Set(), pins = new Map();
if (published) {
  await checkedRevision();
  const response = await fetch(base + "catalog.json", { credentials: "omit", cache: "no-store",
    redirect: "error", signal: AbortSignal.timeout(20000) });
  assert.equal(response.status, 200);
  const entries = await response.json();
  for (const id of ids) {
    const matches = entries.filter(row => row.id === id && row.service === false);
    assert.equal(matches.length, 1);
    assert.match(matches[0].wasmSha256, /^[0-9a-f]{64}$/);
    pins.set("/try/player/apps/" + id + "-web.wasm", matches[0].wasmSha256);
  }
}
const root = published ? null : await stagePlayer();
const mime = { html: "text/html", mjs: "text/javascript", css: "text/css", wasm: "application/wasm", json: "application/json" };
const assets = {
  async fetch(req) {
    const path = new URL(req.url).pathname;
    assert.ok(path.startsWith("/try/player/") || path.startsWith("/try/community/") ||
      path.startsWith("/try/platforms/") || path.startsWith("/try/store/") || path === "/try/runtime.mjs", req.url);
    const file = root + (path.endsWith("/") ? path + "index.html" : path);
    return new Response(await readFile(file), { headers: { "content-type": mime[file.split(".").pop()] } });
  },
};
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || "chromium" });

async function exercise(width = 1363) {
  // A separate context has a clean local activity store and no starter-list
  // cleanup script, so reload exercises the actual committed recovery path.
  const page = await browser.newPage({ viewport: { width, height: 900 },
    ...(published && { serviceWorkers: "block" }) });
  if (published) await page.context().routeWebSocket("**/*", socket => socket.close());
  page.setDefaultTimeout(15000);
  const errors = [];
  // Keep the published test anonymous and local. Chromium reports a console
  // error for each fetch intentionally taken offline by the route below.
  // Match that exact diagnostic against an actual, earlier intervention.
  const offline = new Set(["GET /try/player/profile", "GET /try/runs",
    "POST /try/store/save-session", "POST /try/player/progress"]);
  const blocked = new Map();
  let isolated = 0;
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", message => {
    if (message.type() !== "error") return;
    const url = message.location().url;
    if (published && message.text() === "Failed to load resource: net::ERR_INTERNET_DISCONNECTED" &&
        blocked.get(url) > 0) {
      blocked.set(url, blocked.get(url) - 1);
      return;
    }
    errors.push("console · " + message.text());
  });
  await page.context().route("**/*", async route => {
    const url = new URL(route.request().url());
    try {
      if (published) {
        const path = url.pathname, request = route.request();
        if (url.origin === origin && request.resourceType() === "fetch" &&
            offline.has(request.method() + " " + path)) {
          blocked.set(url.href, (blocked.get(url.href) ?? 0) + 1);
          isolated++;
          return route.abort("internetdisconnected");
        }
        // Fail closed on anything but the selected page and static assets.
        if (url.origin !== origin || route.request().method() !== "GET" ||
            !(path === "/try/player/" || (path.startsWith("/try/") &&
              /[.](?:mjs|js|css|json|svg|webmanifest|webp|jpg|png|woff2|ico|ftl|wasm)$/.test(path))) ||
            (path.endsWith(".wasm") && !pins.has(path))) {
          errors.push("Unexpected request · " + request.method() + " " + path);
          return route.abort();
        }
        const response = await route.fetch({ maxRedirects: 0, timeout: 20000 });
        assert.equal(response.status(), 200, path);
        if (pins.has(path)) {
          assert.equal(createHash("sha256").update(await response.body()).digest("hex"), pins.get(path), path);
          seen.add(path);
        }
        return route.fulfill({ response });
      }
      const response = await starterResponse(new Request(url), assets);
      await route.fulfill({
        status: response.status,
        headers: Object.fromEntries(response.headers),
        body: Buffer.from(await response.arrayBuffer()),
      });
    } catch (error) {
      errors.push(url.pathname + " · " + error.message);
      if (published) console.error(url.pathname, error.message);
      await route.abort();
    }
  });
  const open = async id => {
    await page.goto(base + "?app=" + encodeURIComponent(id));
    await page.waitForFunction(
      () => ["ready", "error"].includes(document.body.dataset.state),
      null,
      { timeout: 15000 },
    ).catch(() => {});
    const state = await page.getAttribute("body", "data-state");
    const status = await page.locator("#status").textContent().catch(() => "");
    assert.equal(state, "ready", `${id} · state=${state} · ${status} · ${errors.join("; ")}`);
    assert.ok(await page.locator(".tool-form").count(), id + " form");
  };
  const records = async () => JSON.parse(await page.textContent("#records"));
  const activeJob = async () => page.locator(".tool-jobs button[aria-pressed=true]").textContent();
  const submit = () => page.locator(".tool-form form button[type=submit]").click();
  const waitForToolCommand = async (id, command) => {
    try {
      await page.waitForFunction(
        ({ id, command }) => Object.entries(localStorage).some(([key, text]) => {
          if (!key.startsWith("id-activity/v1/" + id)) return false;
          try { return JSON.parse(text).toolCommand === command; }
          catch { return false; }
        }),
        { id, command },
      );
    } catch (error) {
      // Inspect the actual restored form without dumping local storage.
      if (published && id === "subnet-cidr" && command === "cidr 192.0.2.129/26") {
        await page.reload();
        await page.waitForSelector('body[data-state="ready"]');
        await checkedRevision();
        const field = await page.getByLabel("Address and prefix").inputValue();
        const sameNetwork = (await records()).lines.includes("Network: 192.0.2.128/26");
        assert.deepEqual({ field, sameNetwork }, { field: "192.0.2.129/26", sameNetwork: true },
          "Published subnet form and restored result disagree on " + published);
      }
      throw new Error(id + " did not save its submitted tool command", { cause: error });
    }
  };

  try {
    // Oracle: guest records and visible controls agree after each navigation.
    const reload = async () => {
      await page.reload();
      await page.waitForSelector('body[data-state="ready"]');
    };
    const toolbar = name => page.getByRole("button", { name, exact: true }).first().click();
    if (aquariumOnly || sizesAndRoof) {
      const field = label => ["For", "Letter"].includes(label) ? page.locator(".tool-form select") : page.getByLabel(label, { exact: true });
      const cases = sizesAndRoof ? [
        ["Shoes", ["For", "US size"], ["women", "10"], "US women's 10.0", ids[0], "shoe women 10"],
        ["Shoes", ["For", "US size"], ["men", "10.5"], "US men's 10.5", ids[0], "shoe men 10.5"],
        ["Clothing", ["Letter"], ["XXL"], "US XXL", ids[0], "clothing XXL"],
        ["Pitch", ["Rise", "Run"], ["9", "12"], "Pitch: 9:12", ids[1], "pitch 9 12"],
        ["Rafter", ["Rise", "Run", "Overhang"], ["3", "4", "4"], "Rafter length: 10.00", ids[1], "rafter 3 4 4"],
        ["Area", ["Slope length", "Building length", "Waste, %"], ["12.25", "8", "5"], "Roof area: 98.00", ids[1], "area 12.25 8 5"],
      ] : [
        ["Water change", ["Tank, litres", "Nitrate now, ppm", "Nitrate wanted, ppm"], ["100", "40", "20"], "Water change: 50.00 L"],
        ["With tap nitrate", ["Tank, litres", "Nitrate now, ppm", "Nitrate wanted, ppm", "In tap water, ppm"], ["80", "40", "20", "5"], "Water change: 45.71 L"],
        ["Repeated changes", ["Tank, litres", "Nitrate now, ppm", "Water changed, %", "How many changes"], ["120", "50", "25", "3"], "Each change (25%): 30.00 L"],
        ["How many fish", ["Tank, litres", "Total fish length, cm"], ["90", "30"], "Tank: 90.00 L | Fish length: 30 cm"],
      ];
      let currentApp;
      for (const [job, labels, values, result, id = ids[0], command = "change 100 40 20"] of cases) {
        if (currentApp !== id) await open(id);
        currentApp = id;
        await page.locator(".tool-jobs").getByRole("button", { name: job, exact: true }).click();
        for (let i = 0; i < labels.length; i++) {
          const control = field(labels[i]);
          if (await control.evaluate(el => el.tagName === "SELECT")) await control.selectOption(values[i]);
          else await control.fill(values[i]);
        }
        await submit();
        await page.waitForFunction(line => JSON.parse(document.querySelector("#records").textContent).lines.includes(line), result);
        const lines = (await records()).lines;
        await page.waitForFunction(({id, command}) => Object.entries(localStorage).some(([key, text]) => {
          if (!key.startsWith("id-activity/v1/" + id)) return false;
          const state = JSON.parse(text).state;
          return id === "aquarium-stocking" ? state.includes(document.querySelector(".tool-form input").value) : state.startsWith(command);
        }), {id, command});
        const check = async () => {
          assert.equal(await activeJob(), job);
          for (let i = 0; i < labels.length; i++) {
            const actual = await field(labels[i]).inputValue();
            if (aquariumOnly) assert.equal(Number(actual), Number(values[i]), labels[i]);
            else assert.equal(actual, values[i], labels[i]);
          }
          assert.deepEqual((await records()).lines, lines, result);
          assert.equal(await page.locator(".tool-result-status").isVisible(), false);
        };
        await reload();
        await check();
        if (["Water change", "Pitch", "Clothing"].includes(job)) {
          // Simulate an older plain guest save in the isolated test profile.
          // No actual user checkpoint or network request is touched.
          const legacy = await page.evaluate(({id, command}) => {
            const key = Object.keys(localStorage).find(key => key.startsWith("id-activity/v1/" + id));
            const original = localStorage.getItem(key);
            const envelope = JSON.parse(original);
            envelope.state = command;
            const bytes = JSON.stringify(envelope);
            localStorage.setItem(key, bytes);
            return { key, original, bytes };
          }, {id, command});
          await reload();
          // A pre-status body that does not round-trip exactly through the
          // current guest must remain recoverable, not be silently migrated.
          await page.waitForFunction(() => !document.querySelector("#activity-original").hidden);
          assert.equal(await page.evaluate(key => localStorage.getItem(key), legacy.key), legacy.bytes);
          await page.evaluate(({ key, original }) => localStorage.setItem(key, original), legacy);
          await reload();
          await check();
        }
        if (job === "Shoes") await field("US size").fill("7");
        else if (job === "Clothing") await field("Letter").selectOption("S");
        else await field(labels[0]).fill("999");
        assert.ok(await page.locator(".tool-result-status").isVisible());
        assert.match(await page.locator(".tool-result-status").innerText(), /last submitted result/);
        assert.deepEqual((await records()).lines, lines);
        await page.locator(".tool-reset").click();
        await check();
        if (sizesAndRoof) {
          await reload();
          await check();
        }
      }
      if (published) {
        assert.deepEqual(seen, new Set(pins.keys()));
        await checkedRevision();
      }
      assert.deepEqual(errors, []);
      console.log(sizesAndRoof ? "SIZE_ROOF_FORM_RESTORE_OK 6 " + width : "AQUARIUM_FORM_RESTORE_OK 4");
      return;
    }

    for (const [id, key, home, next, action] of [
      ["gemini-viewer", "url", "gemini://capsule.local:1965/", "gemini://capsule.local:1965/about", "follow 1"],
      ["gopher-viewer", "selector", "/", "/doc/1", "Open /doc/1"],
      ["html-viewer", "path", "/sample", "/apps/docs-viewer", "follow 1"],
    ]) {
      await open(id);
      const field = page.locator(".tool-form input");
      const check = async location => {
        assert.equal((await records())[key], location, id);
        assert.equal(await field.inputValue(), location, id);
      };
      await check(home);
      await toolbar(action);
      await check(next);
      await toolbar(id === "gopher-viewer" ? "Back" : "back");
      await check(home);
      const target = id === "gopher-viewer" ? home : next;
      await field.fill(target);
      await submit();
      await check(target);
      await field.fill("unsent");
      await reload();
      await check(target);
      await field.fill("edit");
      await page.locator(".tool-reset").click();
      await check(target);
      await field.fill(target + "?private=example");
      await submit();
      await check(target);
      assert.ok(await page.locator(".tool-form-error").isVisible());
      console.log("NAVIGATION_RESTORE_OK", id);
    }
    await open("decks");
    const slide = page.getByLabel("Slide, from 0");
    const checkSlide = async index => {
      assert.equal((await records()).clamped_index, index);
      assert.equal(await slide.inputValue(), String(index));
    };
    await checkSlide(0);
    await toolbar("Next Slide");
    await checkSlide(1);
    await toolbar("Hide Notes");
    await slide.fill("3");
    await submit();
    await checkSlide(3);
    await reload();
    await checkSlide(3);
    assert.equal((await records()).show_notes, false);
    await slide.fill("oops");
    await submit();
    await checkSlide(3);
    await slide.fill("0");
    await page.locator(".tool-reset").click();
    await checkSlide(3);

    await open("graph-explorer");
    const level = page.locator(".tool-form select");
    const checkRadius = async radius => {
      const state = await records();
      assert.equal(state.radius, radius);
      assert.equal(state.frame.radius, radius);
      if (radius === 4) assert.equal(state.frame.nodes.length, 6);
      assert.equal(await level.inputValue(), String(radius));
      assert.equal(await page.locator("#surface").getByText("Horizon Node", { exact: false }).first().isVisible(), radius === 4);
    };
    await toolbar("Zoom Radius 4");
    await checkRadius(4);
    await reload();
    await checkRadius(4);
    await level.selectOption("1");
    await submit();
    await checkRadius(1);
    await reload();
    await checkRadius(1);
    console.log("VIEWER_RESTORE_OK decks/graph-explorer");

    await open("subnet-cidr");
    await page.getByLabel("Address and prefix").fill("192.0.2.129/26");
    await submit();
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent)
      .lines.includes("Network: 192.0.2.128/26"));
    await waitForToolCommand("subnet-cidr", "cidr 192.0.2.129/26");
    const subnetResult = (await records()).lines;
    assert.ok(subnetResult.includes("Broadcast: 192.0.2.191"));

    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await activeJob(), "Network");
    assert.equal(await page.getByLabel("Address and prefix").inputValue(), "192.0.2.129/26");
    assert.deepEqual((await records()).lines, subnetResult);
    await submit();
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent)
      .lines.includes("Network: 192.0.2.128/26"));

    await page.getByLabel("Address and prefix").fill("not-a-network");
    await submit();
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent).ok === false);
    assert.deepEqual((await records()).lines, subnetResult, "invalid CIDR keeps the previous result");
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await page.getByLabel("Address and prefix").inputValue(), "192.0.2.129/26");

    await open("resistor-code");
    await page.getByRole("button", { name: "Value to colours", exact: true }).click();
    await page.getByLabel("Ohms").fill("2200");
    await submit();
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent)
      .lines.includes("Resistance: 2200 Ω"));
    await waitForToolCommand("resistor-code", "encode 2200");
    const resistorResult = (await records()).lines;
    assert.ok(resistorResult.includes("Tolerance: ±5%"));

    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await activeJob(), "Value to colours");
    assert.equal(await page.getByLabel("Ohms").inputValue(), "2200");
    assert.deepEqual((await records()).lines, resistorResult);

    await open("ohms-led-divider");
    await page.getByRole("button", { name: "Voltage divider", exact: true }).click();
    await page.getByLabel("Volts in").fill("9");
    await page.getByLabel("Top resistor").fill("10k");
    await page.getByLabel("Bottom resistor").fill("10k");
    await submit();
    await page.waitForFunction(() => {
      const result = JSON.parse(document.querySelector("#records").textContent || "{}");
      return typeof result.result === "string" && result.result.includes("Vout=4.5 V") && result.result.includes("450 uA");
    });
    await waitForToolCommand("ohms-led-divider", "divider vin=9 r1=10k r2=10k");
    const dividerResult = (await records()).result;

    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await activeJob(), "Voltage divider");
    assert.equal(await page.getByLabel("Volts in").inputValue(), "9");
    assert.equal(await page.getByLabel("Top resistor").inputValue(), "10k");
    assert.equal(await page.getByLabel("Bottom resistor").inputValue(), "10k");
    assert.equal((await records()).result, dividerResult);

    await page.getByRole("button", { name: "LED resistor", exact: true }).click();
    await page.getByLabel("Supply, volts").fill("5");
    await page.getByLabel("LED drop, volts").fill("2");
    await page.getByLabel("Current, mA").fill("20");
    await page.getByLabel("LEDs in a row").fill("1");
    await submit();
    await page.waitForFunction(() => {
      const result = JSON.parse(document.querySelector("#records").textContent || "{}");
      return typeof result.result === "string" && result.result.includes("R=150 ohm") && result.result.includes("P=60 mW") && result.result.includes("0.125 W");
    });
    await waitForToolCommand("ohms-led-divider", "led supply=5 vf=2 i=20mA count=1");
    const ledResult = (await records()).result;

    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await activeJob(), "LED resistor");
    assert.equal(await page.getByLabel("Supply, volts").inputValue(), "5");
    assert.equal(await page.getByLabel("LED drop, volts").inputValue(), "2");
    assert.equal(await page.getByLabel("Current, mA").inputValue(), "20");
    assert.equal(await page.getByLabel("LEDs in a row").inputValue(), "1");
    assert.equal((await records()).result, ledResult);

    // Older activity envelopes lack toolCommand; recover the actual stored
    // LED calculation from OHMS1, where count was optional and defaulted to 1.
    const legacyLed = await page.evaluate(async () => {
      const { WebWasmApp } = await import(new URL("runtime.mjs", location.href).href);
      const response = await fetch(new URL("apps/ohms-led-divider-web.wasm", location.href));
      if (!response.ok) throw new Error("Could not load the Ohm calculator fixture.");
      const guest = await WebWasmApp.instantiate(await response.arrayBuffer(), 1n);
      guest.update(1, "led supply=5 vf=2 i=20mA");
      const key = Object.keys(localStorage).find(key => key.startsWith("id-activity/v1/ohms-led-divider"));
      const prior = JSON.parse(localStorage.getItem(key));
      delete prior.toolCommand;
      prior.state = guest.snapshot();
      const bytes = JSON.stringify(prior);
      localStorage.setItem(key, bytes);
      return { key, bytes, records: guest.records() };
    });
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await activeJob(), "LED resistor");
    assert.equal(await page.getByLabel("Supply, volts").inputValue(), "5");
    assert.equal(await page.getByLabel("LED drop, volts").inputValue(), "2");
    assert.equal(await page.getByLabel("Current, mA").inputValue(), "20");
    assert.equal(await page.getByLabel("LEDs in a row").inputValue(), "1");
    assert.deepEqual(await records(), legacyLed.records, "restoration does not run the command a second time");
    assert.equal(await page.evaluate(key => localStorage.getItem(key), legacyLed.key), legacyLed.bytes);
    console.log("OHMS_LEGACY_LED_FORM_OK");

    await open("resistor-code");
    // Reset returns to the example without overwriting the saved result or
    // turning an unsubmitted starter value into a new recovery input.
    await page.locator(".tool-form .tool-reset").click();
    assert.equal(await page.getByLabel("Ohms").inputValue(), "4700");
    assert.deepEqual((await records()).lines, resistorResult);
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await page.getByLabel("Ohms").inputValue(), "2200");

    await page.getByLabel("Ohms").fill("473");
    await submit();
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent).ok === false);
    assert.deepEqual((await records()).lines, resistorResult, "invalid resistance keeps the previous result");
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await activeJob(), "Value to colours");
    assert.equal(await page.getByLabel("Ohms").inputValue(), "2200");
    assert.deepEqual((await records()).lines, resistorResult);
    // These bytes were generated by the older 7d4ac713 guest, not
    // authored using the current restore implementation (Fleet 52427083023).
    const legacyResistor = async state => page.evaluate(state => {
      const key = Object.keys(localStorage).find(key => key.startsWith("id-activity/v1/resistor-code"));
      const prior = JSON.parse(localStorage.getItem(key));
      delete prior.toolCommand;
      prior.state = state;
      const bytes = JSON.stringify(prior);
      localStorage.setItem(key, bytes);
      return { key, bytes };
    }, state);
    const sameLegacyBytes = async value => assert.equal(
      await page.evaluate(key => localStorage.getItem(key), value.key), value.bytes);
    const legacyBands = await legacyResistor("bands4 red red red gold");
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await activeJob(), "4 bands");
    const bandsFields = await page.locator(".tool-form form select").evaluateAll(
      fields => fields.map(field => field.value));
    assert.deepEqual(bandsFields, ["red","red","red","gold"]);
    assert.ok((await records()).lines.includes("Resistance: 2200 Ω"));
    await sameLegacyBytes(legacyBands);
    const legacyChallenge = await legacyResistor("challenge-state 3 1 0 3 0 1 1 bands4 red red red gold");
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.ok((await records()).lines.includes("Decode: 4-band violet brown orange gold"));
    assert.ok((await records()).lines.some(line=>line.includes("Round: 1/9  Lives: 3")));
    assert.ok(!(await records()).lines.includes("Resistance: 2200 Ω"), "live round must not leak decode answer");
    await sameLegacyBytes(legacyChallenge);
    console.log("RESISTOR_LEGACY_ACTIVITY_OK");
    for (const [id,label,value,cmd] of [
      ["resistor-code","Ohms","2200","encode 2200"],
      ["ohms-led-divider","Supply, volts","5","led supply=5 vf=2 i=20mA count=1"],
    ]) {
      await open(id);
      const damaged=await page.evaluate(id=>{
        const key=Object.keys(localStorage).find(k=>k.startsWith("id-activity/v1/"+id) && !k.includes("-recovery-"));
        const save=JSON.parse(localStorage.getItem(key));
        save.state="incompatible-old-state";
        const bytes=JSON.stringify(save);
        localStorage.setItem(key,bytes);
        return {key,bytes};
      },id);
      await page.reload();
      await page.waitForSelector('body[data-state="ready"]');
      await page.waitForFunction(()=>!document.querySelector("#activity-original").hidden);
      const showSaves = async () => {
        const summary=page.locator("#recovery summary");
        if(!await summary.isVisible()){
          const options=page.locator("#cabinet-tools[aria-expanded=false]");
          if(await options.isVisible())await options.click();
          const saves=page.locator("#session-tabs [data-session-tab=saves]");
          if(await saves.isVisible())await saves.click();
        }
        if(!await page.locator("#recovery").evaluate(el=>el.open))await summary.click();
      };
      await showSaves();
      await Promise.all([
        page.waitForURL(url=>url.searchParams.get("local")?.startsWith(id+"-recovery-")),
        page.getByRole("button",{name:"Start separate local session",exact:true}).click(),
      ]);
      await page.waitForSelector('body[data-state="ready"]');
      await page.getByRole("button",{name:id==="resistor-code"?"Value to colours":"LED resistor",exact:true}).click();
      await page.getByLabel(label).fill(value);
      await submit();
      await waitForToolCommand(id,cmd);
      await sameLegacyBytes(damaged);
      await page.reload();
      await page.waitForSelector('body[data-state="ready"]');
      assert.equal(await page.getByLabel(label).inputValue(),value);
      await showSaves();
      await Promise.all([
        page.waitForURL(url=>!url.searchParams.has("local")),
        page.getByRole("link",{name:"Return to the original session",exact:true}).click(),
      ]);
      await page.waitForFunction(()=>!document.querySelector("#activity-original").hidden);
      await sameLegacyBytes(damaged);
      console.log("CALCULATOR_SEPARATE_SESSION_OK",id);
    }
    if (published) {
      // Let the final platform notices and request diagnostics settle
      // before checking errors or disposing the browser request context.
      await page.waitForLoadState("networkidle");
      assert.deepEqual(seen, new Set(pins.keys()));
      await checkedRevision();
    }
    assert.deepEqual(errors, []);
    if (published) console.log("Verified player, forms and all eight published modules on", published,
      "with local-only requests blocked", isolated);
    console.log("TOOL_RESTORE_OK subnet-cidr/resistor-code/ohms-led-divider · inputs, modes, results, reset and invalid input");
  } finally {
    await page.close();
  }
}

try {
  await exercise();
  if (sizesAndRoof) await exercise(390);
} finally {
  await browser.close();
  if (root) await rm(root, { recursive: true, force: true });
}
