// Test-only transport: real presenter -> loopback HTTP -> fixture mailbox ->
// real WorldService session. Not a test of the production transport.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rename, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium, webkit } from "@playwright/test";

const [bundlePath, executable, engine = "chromium"] = process.argv.slice(2);
assert.ok(bundlePath && executable && ["chromium", "webkit"].includes(engine));
const browser = engine === "chromium" ? chromium : webkit;
const bundle = await readFile(bundlePath);
const dir = await mkdtemp(join(tmpdir(), "id-form-browser-receiver-"));
const profile = join(dir, "browser");
const children = [];
const contexts = [];
const captures = new Map();
const html = `<!doctype html><html lang="en"><meta charset="utf-8"><title>Form receiver fixture</title>
<main></main><script type="module">
  import { createFormPresenter } from "/presenter.mjs";
  const phase = new URLSearchParams(location.search).get("phase");
  const form = await (await fetch("/form")).json();
  const presenter = createFormPresenter(document.querySelector("main"), {
    send(frame) {
      window.pendingFixturePost = fetch("/" + phase, {
        method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(frame),
      }).then(r => r.status, () => "network-unavailable");
      return true; // Transport acceptance is not the form result or acknowledgment.
    }
  });
  window.fixtureShown = presenter.present(form);
</script></html>`;

const server = createServer(async (request, response) => {
  try {
    if (request.url === "/presenter.mjs") {
      return response.writeHead(200, { "content-type": "text/javascript" }).end(bundle);
    }
    if (request.url === "/form") {
      return response.writeHead(200, { "content-type": "application/json" }).end(await readFile(join(dir, "view.json")));
    }
    if (request.url?.startsWith("/?phase=")) {
      return response.writeHead(200, { "content-type": "text/html; charset=utf-8" }).end(html);
    }
    const phase = ({ "/submit": "submit", "/retry": "retry" })[request.url];
    if (request.method === "POST" && phase && !captures.has(phase)) {
      let body = "";
      for await (const chunk of request) {
        body += chunk;
        if (Buffer.byteLength(body) > 4096) throw new Error("fixture frame too large");
      }
      captures.set(phase, JSON.parse(body));
      await writeFile(join(dir, phase + ".tmp"), body);
      await rename(join(dir, phase + ".tmp"), join(dir, phase + ".json"));
      return response.writeHead(202).end();
    }
    response.writeHead(404).end();
  } catch {
    if (!response.headersSent) response.writeHead(500);
    response.end();
  }
});

function child(phase) {
  const processHandle = spawn(resolve(executable), [
    "--exact", "world_session::tests::tests::form_restart_child_phase", "--ignored", "--nocapture",
  ], { env: { ...process.env, ID_FORM_RESTART_FIXTURE_DIR: dir, ID_FORM_RESTART_FIXTURE_PHASE: phase } });
  const state = { processHandle, output: "", exited: false };
  children.push(state);
  for (const stream of [processHandle.stdout, processHandle.stderr]) {
    stream.setEncoding("utf8");
    stream.on("data", chunk => { state.output = (state.output + chunk).slice(-12000); });
  }
  state.exit = new Promise(resolveExit => {
    processHandle.once("error", error => {
      state.exited = true;
      resolveExit({ error });
    });
    processHandle.once("close", (code, signal) => {
      state.exited = true;
      resolveExit({ code, signal });
    });
  });
  return state;
}

async function until(label, ready, running) {
  for (let count = 0; count < 450; count += 1) {
    if (await ready()) return;
    assert.ok(!running.exited, label + ": receiver exited early\n" + running.output);
    await delay(50);
  }
  assert.fail(label + " timed out\n" + running.output);
}

async function show(origin, phase) {
  const context = await browser.launchPersistentContext(profile, { headless: true });
  contexts.push(context);
  const page = context.pages()[0] ?? await context.newPage();
  await page.goto(origin + "/?phase=" + phase);
  await page.waitForFunction(() => window.fixtureShown === true);
  return { context, page };
}

try {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const origin = "http://127.0.0.1:" + server.address().port;
  const first = child("browser-submit");
  await until("receiving host form", async () => {
    try { await readFile(join(dir, "view.json")); return true; }
    catch (error) { if (error.code !== "ENOENT") throw error; return false; }
  }, first);
  const original = await show(origin, "submit");
  await original.page.getByLabel("Name").fill("Ada");
  await original.page.getByRole("button", { name: "Save", exact: true }).click();
  assert.equal(await original.page.evaluate(() => window.pendingFixturePost), 202);
  await until("durable receipt", () => first.output.includes("ID_FORM_COMMITTED_BEFORE_KILL"), first);
  assert.ok(first.processHandle.kill("SIGKILL"));
  assert.equal((await first.exit).signal, "SIGKILL");
  await original.context.close();

  const disconnected = await show(origin, "retry");
  await disconnected.context.setOffline(true);
  await disconnected.page.getByRole("button", { name: "Retry submission" }).click();
  assert.equal(await disconnected.page.evaluate(() => window.pendingFixturePost), "network-unavailable");
  assert.equal(captures.has("retry"), false);
  assert.equal(await disconnected.page.getByLabel("Name").inputValue(), "Ada");
  assert.equal(await disconnected.page.getByLabel("Name").isDisabled(), true);
  await disconnected.context.close();

  const restored = await show(origin, "retry");
  const field = restored.page.getByLabel("Name");
  assert.equal(await field.inputValue(), "Ada");
  assert.equal(await field.isDisabled(), true);
  await restored.page.getByRole("button", { name: "Retry submission" }).click();
  assert.equal(await restored.page.evaluate(() => window.pendingFixturePost), 202);
  assert.deepEqual(captures.get("retry"), captures.get("submit"));
  const receiver = child("browser-retry");
  await until("restored durable receipt", () => receiver.output.includes("ID_FORM_PROCESS_browser-retry="), receiver);
  assert.equal((await receiver.exit).code, 0, receiver.output);
  assert.match(receiver.output, /1 passed; 0 failed/);
  console.log("ID_FORM_BROWSER_OFFLINE_RETRY_OK=" + engine);
  console.log("ID_FORM_BROWSER_RECEIVER_OK=" + engine);
} finally {
  await Promise.allSettled(contexts.map(context => context.close()));
  await Promise.allSettled(children.map(async running => {
    if (!running.exited) running.processHandle.kill("SIGKILL");
    await running.exit;
  }));
  if (server.listening) {
    const closed = once(server, "close");
    server.close();
    await closed;
  }
  await rm(dir, { recursive: true, force: true });
}
