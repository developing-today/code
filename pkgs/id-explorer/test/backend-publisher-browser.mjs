// Standalone Chromium test. All pages are served from memory and only
// the test process can call the real, private admission and Wasm services.
import assert from "node:assert/strict";
import test from "node:test";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { publisher } from "./backend/publisher-fixture.mjs";
import { player } from "./backend/world-fixture.mjs";

const moduleSource = `
  import { mountBackendSubmission, mountBackendDecision, mountBackendJoin } from "./ui.mjs";
  const config = await window.config();
  const lifetime = new AbortController();
  window.addEventListener("pagehide", () => lifetime.abort());
  window.addEventListener("switch-account", () => { config.actor = null; });
  const host = {
    account: () => config.actor,
    approvedLicense: name => name === "MIT",
    call: (op, args) => window.invoke(op, op === "upload" ? [Array.from(args[0])] : args),
  };
  const mount = config.player ? mountBackendJoin : config.version ? mountBackendDecision : mountBackendSubmission;
  await mount(document.querySelector("main"), { ...config, host, signal: lifetime.signal });
`;
const read = file => readFile(new URL("../src/backend/" + file, import.meta.url), "utf8");
const field = (page, label) => page.getByLabel(label, { exact: true });
const button = (page, name) => page.getByRole("button", { name, exact: true });
const status = (page, text) => page.getByRole("status").filter({ hasText: text }).waitFor();
const fits = async page => assert.ok(await page.evaluate(() =>
  document.documentElement.scrollWidth <= innerWidth &&
  [...document.querySelectorAll("button")].every(row => row.offsetHeight >= 44)));

test("Chromium: separate publisher, reviewer and player decisions bind to the reviewed server version", async t => {
  const { identity, form, server, operator, world, pool } = await publisher(t, { clock: true });
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined,
    args: ["--disable-dev-shm-usage", "--no-proxy-server", "--host-resolver-rules=MAP * ~NOTFOUND"] });
  t.after(() => browser.close());
  const ui = await read("publisher-form.mjs"), css = await read("publisher-form.css");
  const errors = [], opened = [], joins = [];
  let version;
  const open = async (mobile, review = false, context = { identity, form, server }) => {
    const { identity, form, server } = context;
    const page = await browser.newPage({ hasTouch: mobile, serviceWorkers: "block",
      viewport: mobile ? { width: 390, height: 844 } : { width: 1280, height: 900 } });
    page.setDefaultTimeout(6000);
    const actor = context.player ? player(17).id : identity.actor;
    page.on("pageerror", error => errors.push(error.message));
    await page.exposeFunction("config", () => context.player ? { actor, player: true } :
      { actor, project: form, version: review ? version : null });
    await page.exposeFunction("invoke", async (op, args) => {
      if (context.player) {
        if (op === "reviewJoin") {
          assert.deepEqual(args, []);
          return world.reviewJoin();
        }
        assert.equal(op, "join");
        assert.equal(args.length, 1);
        joins.push(args[0]);
        const { status } = await world.turn("join", { ack: args[0] });
        return { status };
      }
      assert.equal(identity.actor, actor);
      if (review) {
        if (op === "inspect") {
          opened.push(server.evidence(...args));
          return true;
        }
        assert.equal(op, "review");
        return server.review(...args);
      }
      if (op === "upload") return server.upload(Uint8Array.from(args[0]));
      if (op === "describe") return server.describe(...args);
      assert.equal(op, "submit");
      const result = await server.submit(...args);
      version = result.version;
      return result;
    });
    const origin = "https://backend.test";
    const files = new Map([
      [origin + "/", ["text/html", '<!doctype html><html lang="en"><meta charset="utf-8">' +
        '<meta name="viewport" content="width=device-width,initial-scale=1">' +
        '<link rel="stylesheet" href="/ui.css"><main></main><script type="module" src="/host.mjs"></script></html>']],
      [origin + "/ui.css", ["text/css", css]], [origin + "/ui.mjs", ["text/javascript", ui]],
      [origin + "/host.mjs", ["text/javascript", moduleSource]],
    ]);
    await page.route("**/*", route => {
      const item = files.get(route.request().url());
      if (!item || route.request().method() !== "GET") {
        errors.push("Unexpected request");
        return route.abort();
      }
      return route.fulfill({ contentType: item[0], body: item[1], headers: {
        "content-security-policy": "default-src 'self'; connect-src 'none'; frame-ancestors 'none'; form-action 'none'",
        "cache-control": "no-store", "referrer-policy": "no-referrer",
      } });
    });
    await page.goto(origin);
    return page;
  };
  const mobile = await open(true);
  const submit = button(mobile, "Submit for admission");
  await submit.waitFor();
  const disclosed = await mobile.locator("main").textContent();
  assert.ok(disclosed.includes("Maximum steps " + form.maxSteps));
  assert.ok(disclosed.includes("Step duration " + form.stepMs + " ms"));
  await submit.tap();
  await status(mobile, "Complete the required");
  assert.equal(identity.started, 0);
  await field(mobile, "Why is this access needed?").fill("Show reviewed clock updates");
  await field(mobile, "I reviewed the requested access").check();
  await field(mobile, "Why submit Wasm directly?").fill("Custom build toolchain");
  await field(mobile, "Wasm license").fill("Custom terms");
  await field(mobile, "Source license").fill("MIT");
  await mobile.getByRole("combobox", { name: "Rights to publish", exact: true }).selectOption("licensed");
  await field(mobile, "Why should this license be allowed?").fill("Author provided a redistribution grant");
  await field(mobile, "Why is distribution safe?").fill("The author approved <img src=x>");
  await field(mobile, "I affirm that I have the rights to submit this work").check();
  const attach = buffer => field(mobile, "Supporting files").setInputFiles({
    name: "proof.txt", mimeType: "text/plain", buffer,
  });
  await attach(Buffer.alloc(512 * 1024 + 1));
  await submit.tap();
  await status(mobile, "Choose up to 16");
  assert.equal(version, undefined);
  const evidence = Buffer.from("Synthetic evidence");
  await attach(evidence);
  await fits(mobile);
  await submit.tap();
  await status(mobile, "independent review");
  assert.equal(identity.started, 0);
  await mobile.close();

  const scheduled = { ...form, intervalMs: 5000, justification: "Scheduled clock updates" };
  const next = await server.submit({ ...scheduled, acknowledged: (await server.describe(scheduled)).id });
  assert.notEqual(next.version, version);
  operator();
  const desktop = await open(false, true);
  await desktop.getByText("The author approved <img src=x>", { exact: true }).waitFor();
  assert.equal(await desktop.locator("img").count(), 0);
  await button(desktop, "Inspect evidence").click();
  await status(desktop, "private viewer");
  assert.deepEqual(opened, [new Uint8Array(evidence)]);
  await button(desktop, "Record decision").click();
  await status(desktop, "give a reason");
  await desktop.getByRole("combobox", { name: "Decision", exact: true }).selectOption("accepted");
  await field(desktop, "Review reason").fill("License, source, effects and scope checked");
  await fits(desktop);
  await button(desktop, "Record decision").click();
  await status(desktop, "Request accepted.");
  assert.equal(identity.started, 0);
  await desktop.close();
  const again = await open(true, true);
  await status(again, "Request accepted.");
  assert.equal(await button(again, "Record decision").count(), 0);
  await fits(again);
  await again.close();
  assert.deepEqual(errors, []);
  await server.prepare(version, "a1");
  world.install(version, null);
  // Oracle: the installed version and actual roster in the custody store.
  // Viewing or declining a disclosure cannot run the guest or join a player.
  const play = () => open(true, false, { player: true });
  const confirm = page => field(page, "I reviewed this version’s server access");
  const join = page => button(page, "Join this version");
  const decline = await play();
  await decline.getByText(version, { exact: true }).waitFor();
  await decline.getByText("The server uses simulated time supplied by the host.").waitFor();
  await fits(decline);
  await join(decline).tap();
  await status(decline, "Confirm you reviewed");
  await confirm(decline).check();
  await join(decline).evaluate(control => control.click());
  await button(decline, "Decline").tap();
  await status(decline, "did not join");
  assert.equal(await join(decline).count(), 0);
  await decline.close();

  const switched = await play();
  await confirm(switched).check();
  await switched.evaluate(() => window.dispatchEvent(new Event("switch-account")));
  await join(switched).tap();
  await switched.locator("main section").waitFor({ state: "detached" });
  await switched.close();
  const cancelled = await play();
  await join(cancelled).waitFor();
  await cancelled.evaluate(() => window.dispatchEvent(new Event("pagehide")));
  assert.equal(await cancelled.locator("main section").count(), 0);
  await cancelled.close();
  assert.deepEqual(joins, []);
  assert.equal(identity.started, 2);
  assert.equal(world.inspect().online, 0);

  const playing = await play();
  await confirm(playing).check();
  server.review(next.version, "accepted", "Scheduled world reviewed");
  await server.prepare(next.version, "a1", world.inspect().checkpoint);
  world.install(next.version, 1);
  await join(playing).tap();
  await status(playing, "version changed");
  await playing.getByText(next.version, { exact: true }).waitFor();
  await playing.getByText("5000 ms", { exact: true }).waitFor();
  assert.equal(await confirm(playing).isChecked(), false);
  assert.deepEqual(joins, [version]);
  assert.equal(world.inspect().online, 0);
  assert.equal(identity.started, 4);
  await fits(playing);
  await confirm(playing).check();
  // Four steps, with a three-step chunk limit. Each batch needs a real tap.
  identity.at = 400;
  const pending = pool.reservation("a1").sequence + 1;
  assert.ok(pool.reserve("a1", pending, server.admitted(form.backend, next.version).budget).ok);
  await join(playing).tap();
  await status(playing, "server is busy");
  assert.equal(world.inspect().through, 0);
  assert.equal(world.inspect().online, 0);
  pool.settle("a1", pending);
  await button(playing, "Retry joining").tap();
  await status(playing, "catching up");
  assert.equal(world.inspect().through, 300);
  assert.equal(world.inspect().online, 0);
  await button(playing, "Continue joining").tap();
  await status(playing, "You joined this world.");
  assert.deepEqual(joins, [version, next.version, next.version, next.version]);
  assert.equal(world.inspect().through, 400);
  assert.equal(world.inspect().online, 1);
  await playing.close();
  await world.turn("leave");

  const withdrawn = await play();
  await confirm(withdrawn).check();
  world.control("revoke", 2);
  await join(withdrawn).tap();
  await status(withdrawn, "Unable to confirm");
  assert.equal(await join(withdrawn).count(), 0);
  assert.equal(world.inspect().online, 0);
  assert.throws(() => world.reviewJoin());
  await withdrawn.close();

  const roc = await publisher(t, { roc: true });
  roc.form.idle = "freeze";
  roc.form.protocol = { name: "id.roc.command/v1", commands: ["check", "add"] };
  roc.host.commands = ({ protocol }) => protocol.commands.join() === "add,check";
  version = null;
  const commands = await open(true, false, roc);
  await commands.getByText("add, check", { exact: true }).waitFor();
  await commands.getByText("Joined clients share", { exact: false }).waitFor();
  await field(commands, "Build license").fill("MIT");
  await field(commands, "Source license").fill("MIT");
  await commands.getByRole("combobox", { name: "Rights to publish", exact: true }).selectOption("owned");
  await fits(commands);
  await button(commands, "Submit for admission").tap();
  await status(commands, "Admission accepted");
  await commands.close();
  roc.operator();
  assert.deepEqual(roc.server.review(version).manifest.protocol.commands, ["add", "check"]);
  assert.equal(roc.identity.started, 0);
  assert.deepEqual(errors, []);
});
