// Playwright's page bindings connect this isolated test page to the
// private session only. No production bridge, storage or network route.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { chromium } from "playwright-core";
import { playerFixture } from "./namespace-play-fixture.mjs";
import { scoreRoutes } from "./namespace-score-fixture.mjs";

test("private Chromium player confirms an altered play, replays exact held data and rejects a withdrawn score", async t => {
  const fixture = await playerFixture(t);
  const { a, b, open, select, drive, counts, withdraw, state, built } = fixture;
  const board = scoreRoutes(t, fixture);
  const runs = new Map(), submitted = new Map(), failures = [], external = [];
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 740 } });
  page.setDefaultTimeout(6000);
  page.on("pageerror", error => failures.push(error));
  const origin = "https://resolution.test";
  const source = await readFile(new URL("../player/resolution-play.mjs", import.meta.url), "utf8");
  const script = `
    import { mountResolutionPlay, drivePrivateTrio } from "./player.mjs";
    const ctrl = new AbortController();
    document.querySelector("#close").addEventListener("click", () => ctrl.abort());
    window.driveFixture = () => drivePrivateTrio(document.querySelector("main"), {
      signal: ctrl.signal, allowed: () => !ctrl.signal.aborted, view: window.boardFixture, input: window.inputFixture,
    });
    mountResolutionPlay(document.querySelector("main"), {
      signal: ctrl.signal, allowed: () => !ctrl.signal.aborted,
      play(confirm) {
        window.reviewFixture = confirm;
        return window.freshFixture().finally(() => { delete window.reviewFixture; });
      },
      replay: window.exactFixture, score: window.scoreFixture,
    });
  `;
  await page.route("**/*", async route => {
    const url = route.request().url();
    if (url === origin + "/") return route.fulfill({
      contentType: "text/html", headers: { "Content-Security-Policy": "default-src 'none'; script-src 'self'" },
      body: '<!doctype html><html lang="en"><title>Private play</title><button id="close">Close</button><main></main><script type="module" src="/start.mjs"></script>',
    });
    if ([origin + "/player.mjs", origin + "/start.mjs"].includes(url))
      return route.fulfill({ contentType: "text/javascript", body: url.endsWith("/player.mjs") ? source : script });
    external.push(url);
    return route.abort();
  });
  let active;
  const host = open().controls({
    async drive(session) {
      assert.equal(typeof session.view(), "string");
      if (built) {
        active = session;
        try { await page.evaluate(() => window.driveFixture()); }
        finally { active = undefined; }
        assert.match(session.view(), /GAME OVER/);
        return;
      }
      await page.evaluate(() => new Promise(resolve => {
        const button = document.createElement("button");
        button.textContent = "Play turn";
        button.addEventListener("click", event => {
          if (!event.isTrusted) return;
          button.remove();
          resolve();
        });
        document.body.append(button);
      }));
      drive(session);
    },
    save: (_owner, id, bundle) => runs.set(id, bundle),
    load: (_owner, id) => runs.get(id),
    async verify(_owner, id, bundle) {
      const result = submitted.has(id) ? await board.verify(id) : await board.submit(bundle);
      submitted.set(id, result);
      return result;
    },
  });
  const expose = (name, call) => page.exposeFunction(name, async (...args) => {
    try { return await call(...args); }
    catch (error) { failures.push(error); throw error; }
  });
  await expose("freshFixture", () => host.play(change => page.evaluate(proposal => window.reviewFixture(proposal), change)));
  await expose("boardFixture", () => active.view());
  await expose("inputFixture", key => {
    assert.equal(key, "x");
    state.now += 200;
    active.input(key);
  });
  await expose("exactFixture", host.replay);
  await expose("scoreFixture", host.score);

  await page.goto(origin);
  const button = name => page.getByRole("button", { name, exact: true });
  const fresh = button("Start new play"), exact = button("Replay recorded run");
  const score = button("Check private score"), dialog = page.getByRole("dialog");
  const status = async text => {
    await page.locator("section[aria-busy=false]").waitFor();
    assert.deepEqual(failures, []);
    assert.match(await page.getByRole("status").innerText(), text);
  };
  const finish = async offset => {
    if (!built) return button("Play turn").click();
    const drop = button("Drop");
    await drop.waitFor();
    await page.locator("pre").filter({ hasText: "[Drop]" }).waitFor();
    const screen = await page.locator("pre").innerText();
    assert.equal(screen.split("\n")[1].indexOf("@"), offset + 1);
    for (let i = 0; i < 20; i++) {
      await drop.click();
      await page.waitForFunction(() => !document.querySelector("pre") ||
        [...document.querySelectorAll("button")].some(node => node.textContent === "Drop" && !node.disabled));
      if (!await drop.count()) return;
    }
    assert.fail("Trio Drop did not reach game over");
  };
  await fresh.click();
  await finish(2);
  await status(/^Run saved/);
  const [original] = runs.keys();
  await score.click();
  await status(/score verified\. \d+ points/);
  assert.equal((await board.league()).rows.length, 1);
  select();
  const baseline = state.reads;
  await fresh.click();
  await dialog.waitFor();
  assert.equal(await button("Cancel").evaluate(node => node.matches(":focus")), true);
  const proposed = await dialog.innerText();
  for (const value of [a.target, b.target, "rules/block", "user", "Try <b>other</b> rules"]) assert.ok(proposed.includes(value));
  assert.equal(await dialog.locator("b").count(), 0);
  assert.equal(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth), true);
  assert.equal(await button(built ? "Drop" : "Play turn").count(), 0);
  await button("Use changed target").evaluate(node => node.click());
  assert.equal(await dialog.isVisible(), true);
  await page.keyboard.press("Escape");
  await status(/Change declined/);
  assert.deepEqual(counts(), [1, 1]);
  assert.equal(state.reads, baseline);
  await fresh.click();
  await button("Use changed target").click();
  await finish(1);
  await status(/Altered run saved/);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), true);
  const changed = [...runs.keys()][1];
  assert.deepEqual(counts(), [2, 2]);
  await score.click();
  await status(/score verified\. \d+ points/);
  if (built) {
    for (const id of [original, changed]) {
      const receipt = submitted.get(id).receipt;
      assert.ok(receipt.score > 0);
      assert.ok(runs.get(id).frames.filter(f => f.kind === "input").length >= 7);
    }
  }
  const alteredBoard = submitted.get(changed).receipt.board.id;
  assert.equal((await board.league(alteredBoard)).rows[0].runId, changed);
  assert.equal((await board.league()).rows[0].runId, original);

  await page.getByRole("combobox").selectOption(original);
  state.rank = false;
  withdraw(a);
  assert.deepEqual((await board.league()).rows, []);
  await exact.click();
  await status(/Retracted.*Score ineligible.*Replayed exact/);
  assert.ok((await page.locator("dl").innerText()).includes(a.target));
  await score.click();
  await status(/Retracted.*Score ineligible/);
  assert.equal(submitted.get(original).status, "ineligible_or_withdrawn");
  state.held = false;
  await exact.click();
  await status(/Retracted.*Inspect only.*missing/);
  state.held = true;
  state.safe = false;
  await exact.click();
  await status(/Retracted.*Inspect only.*unavailable/);
  state.safe = true;
  await page.getByRole("combobox").selectOption(changed);
  await exact.click();
  await status(/^Replayed exact/);
  assert.ok((await page.locator("dl").innerText()).includes(b.target));
  assert.equal((await board.league(alteredBoard)).rows[0].runId, changed);

  withdraw(a, "restore");
  state.rank = true;
  select(fixture.same);
  await fixture.configure({ strategies: ["ranking-led"] });
  await fresh.click();
  await button("Use changed target").click();
  await finish(2);
  await status(/^Altered run saved/);
  await fixture.configure({ strategies: ["ladder"] });
  select();
  state.rank = false;
  await exact.click();
  await status(/^Replayed exact/);
  assert.ok((await page.locator("dl").innerText()).includes(a.target));
  await score.click();
  await status(/^Score ineligible/);
  assert.deepEqual((await board.league()).rows.map(row => row.runId), [original]);

  state.rank = true;
  await fresh.click();
  await dialog.waitFor();
  await page.evaluate(() => document.querySelector("#close").click());
  await page.locator("section").waitFor({ state: "detached" });
  await page.waitForFunction(() => !("reviewFixture" in window));
  assert.deepEqual(counts(), [3, 3]);
  assert.deepEqual(external, []);
  assert.deepEqual(failures, []);
});
