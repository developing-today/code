// Native acceptance only. Load the actual built entry point, leave binary
// and control traffic entirely on the two browser WebSockets and bind each
// browser to exactly one local identity for the lifetime of the test.
import assert from "node:assert/strict";
import { graphFixture, helper } from "./collab-graph-fixture.mjs";
import { chromium, edit, mount, observe, surface, wait } from "./collab-graph-surface.mjs";

async function exercise(browsers, peer) {
  const requests = [];
  const { http, origin } = await surface(requests);
  // Optional Worker acceptance uses the authenticated front door for
  // both upgrades. The iroh run always remains independent of it.
  const hosted = !peer && process.env.ID_GRAPH_HOSTED === "1"
    ? await (await import("../../hosted-worker/smoke/graph-session.mjs")).hostedReplica(origin)
    : null;
  const native = helper(process.env.ID_GRAPH_AUTHORITY, ["--serve"]);
  const pages = [];
  const joins = [[], []], ranges = [[], []], errors = [];
  let stale = false, completed = false;
  let race = false;
  const presence = process.env.ID_GRAPH_PRESENCE === "1";
  const remote = ".ProseMirror .collab-cursor";
  let signatureCount = 0;
  const arrivals = new Set();
  const signed = Promise.withResolvers();
  try {
    const { saved, pm, opening, proof, authority } = await graphFixture();
    const init = await native.request({ action: "init", saved, pm, opening, authority, peer, origin });
    assert.deepEqual(init.opening, opening);
    assert.equal(new Set(init.authors).size, 2);
    for (const [sender, browser] of browsers.entries()) {
      const page = await browser.newPage();
      pages.push(page);
      page.setDefaultTimeout(15_000);
      observe(page, joins[sender], ranges[sender], errors);
      await page.exposeFunction("connectReplica", async () => {
        const pair = await native.request({ action: "connect", sender, stale });
        if (presence) assert.equal(pair.presence, true);
        return hosted ? hosted.issue(sender, pair) : pair;
      });
      await page.exposeFunction("signFrame", async frame => {
        signatureCount++;
        const reply = await native.request({ action: "sign", sender, frame });
        // Hold the signed proposals until both independent nodes have
        // prepared the same version. No client sees the winner in advance.
        if (race && !arrivals.has(sender)) {
          arrivals.add(sender);
          if (arrivals.size === 2) signed.resolve();
          await signed.promise;
        }
        return reply;
      });
      await page.exposeFunction("verifyFrame", (batch, frame, header) =>
        native.request({ action: "verify", sender, batch, frame, header }));
      await page.goto(origin);
      await page.waitForFunction(() => typeof window.openIdGraph === "function");
      await page.evaluate(mount, { saved, pm, opening, proof, author: init.authors[sender] });
    }
    const [a, b] = pages;
    const converge = async (sequence, expected) => {
      await Promise.all(pages.map(page => wait(page, sequence)));
      const states = await Promise.all(pages.map(page => page.evaluate(() => {
        // Compare visible document content without counting cursor UI as text.
        const content = window.original.cloneNode(true);
        content.querySelectorAll(".ProseMirror-widget").forEach(el => el.remove());
        return { ...window.client.read(), text: content.textContent };
      })));
      assert.deepEqual(states[0], states[1]);
      if (typeof expected === "string") assert.equal(states[0].text, expected);
      else assert.match(states[0].text, expected);
      // Decorations and stored marks can split a paragraph into multiple
      // text runs. Compare all runs and reject any extra structure.
      const blocks = states[0].pm.content;
      assert.equal(blocks.length, 1);
      assert.equal(blocks[0].type, "paragraph");
      const runs = blocks[0].content;
      assert.ok(runs.length && runs.every(run => run.type === "text" && typeof run.text === "string"));
      assert.equal(runs.map(run => run.text).join(""), states[0].text);
      return states[0];
    };
    if (presence) {
      // Selection changes alone must never call the signing bridge.
      for (const page of pages) {
        await page.locator(".ProseMirror").focus();
        await page.keyboard.press("Control+End");
        await page.keyboard.press("ArrowLeft");
      }
      await Promise.all(pages.map(p => p.locator(remote).first().waitFor({ state: "attached" })));
      await converge(0, "draft");
      assert.equal(signatureCount, 0);
    }
    await edit(a, "a");
    await converge(1, "drafta");
    await edit(b, "b");
    await converge(2, "draftab");
    await b.evaluate(() => window.client.disconnect());
    await wait(b, 2, "Offline");
    if (presence) assert.equal(await b.locator(remote).count(), 0);
    await edit(b, "!");
    await wait(b, 2, "Offline · Unsynced");
    await edit(a, "c");
    await wait(a, 3);
    await edit(a, "d");
    await wait(a, 4);
    const rejoin = page => page.getByRole("button", { name: "Rejoin" }).click();
    stale = true;
    await rejoin(b);
    await wait(b, 2, "Offline · Unsynced");
    assert.deepEqual(joins[1], [[0, 0]]);
    assert.deepEqual(ranges[1], []);
    stale = false;
    await rejoin(b);
    await converge(5, "draftabcd!");
    if (presence) {
      await a.locator(".ProseMirror").focus();
      await a.keyboard.press("ArrowLeft");
      await b.locator(remote).first().waitFor({ state: "attached" });
    }
    await a.evaluate(() => { window.loseEcho = true; });
    await edit(a, "e");
    await wait(b, 6);
    await wait(a, 5, "Offline");
    await rejoin(a);
    await converge(6, "draftabcd!e");
    race = true;
    await Promise.all([edit(a, "x"), edit(b, "y")]);
    const final = await converge(8, /^draftabcd!e(xy|yx)$/);
    assert.equal(arrivals.size, 2);
    assert.deepEqual(joins, [[[0, 0], [5, 6]], [[0, 0], [2, 4]]]);
    assert.deepEqual(ranges, [[5], [2, 3]]);
    if (hosted) {
      // The authority withdraws an admitted member while both halves are
      // live. The other editor stays connected until native host restart.
      await hosted.withdraw(1);
      await wait(b, 8, "Offline");
      await wait(a, 8);
    }
    const reopened = await native.request({ action: "restart" });
    await Promise.all(pages.map(page => wait(page, 8, "Offline")));
    assert.deepEqual(reopened.pm, final.pm);
    assert.deepEqual(reopened.through, final.through);
    assert.equal(reopened.version, final.version);
    for (const page of pages) {
      if (presence) assert.equal(await page.locator(remote).count(), 0);
      await page.evaluate(() => window.withdraw());
      assert.equal(await page.locator("main").textContent(), "");
    }
    assert.deepEqual(errors, []);
    assert.deepEqual(requests, []);
    await hosted?.check();
    completed = true;
    console.log("ID app editors converged", { carrier: peer ? "iroh" : "WS",
      joins, ranges, presence, staleRefused: true, concurrent: arrivals.size, reopened: reopened.version, revoked: true });
  } finally {
    for (const page of pages) await page.context().close();
    await hosted?.close();
    http.closeAllConnections();
    http.close();
    await native.close().catch(e => { if (completed) throw e; });
  }
}

assert.ok(process.env.ID_GRAPH_AUTHORITY, "set ID_GRAPH_AUTHORITY to the native example binary");
const browsers = [];
try {
  for (let i = 0; i < 2; i++) browsers.push(await chromium.launch({
    executablePath: process.env.CHROME_BIN || undefined, args: ["--no-proxy-server"],
  }));
  for (const peer of [false, true]) await exercise(browsers, peer);
} finally {
  await Promise.all(browsers.map(browser => browser.close()));
}
