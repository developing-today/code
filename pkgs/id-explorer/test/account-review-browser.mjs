// Standalone Chromium suite. The only browser resources are the in-memory
// bundle, stylesheet and .test documents below. Device keys, session cookies
// and workerd stay in the test host. Nothing opens a live route or mailbox.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { peerDeliveryPath } from "../src/takedown-delivery.mjs";
import { chromium, request } from "playwright-core";
import { signOverridePolicy } from "../src/namespace-override-policy.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { verifyPublicPayment } from "../src/payments/public-verification.mjs";
import { recordingRequest, reviewedVisibility } from "../src/payments/recording-review.mjs";
import { sign, verifies } from "../src/payments/signing.mjs";
import { receiptFixture } from "./payments/receipt-fixture.mjs";
import { fixture, note, object, proof, submit } from "./takedown-fixture.mjs";

const app = `
  import { mountTakedownForm } from "./src/takedown-form.mjs";
  import { mountAccountReview } from "./src/account-review.mjs";
  import { installPrivateReview } from "./src/private-account-review.mjs";
  const config = await window.hostConfig();
  const root = document.querySelector("main");
  const life = new AbortController();
  window.exitReview = () => life.abort();
  const host = {
    principal: () => config.principal, mailEvidence: config.mailEvidence,
    topics: config.topics, circleFollows: config.circles,
    reportTargets: config.reportTargets,
    sign: event => window.signEvent(event),
    administration: config.administration, caseDispositions: config.administration, stageMetrics: config.stageMetrics,
    peerNotices: true, deliveryPeers: config.deliveryPeers,
    signPolicy: event => window.signPolicy(event),
    submit: (path, packet) => window.sendForm(path, packet),
    resolveClaim: (actor, claim) => window.resolveClaim(actor, claim),
    call: async (op, data) => {
      const result = await window.catalog(op, data);
      if (op === "contact") window.contactReturned = true;
      return result;
    },
    open: item => window.openRecord(item),
    readCircle: route => window.readCircle(route),
  };
  const { pathname, hostname } = location;
  if (config.accountTransport && pathname === "/account") {
    const origins = { pm: "https://pm.test", id: "https://id.test" };
    let allowed = true;
    window.withdrawReview = () => { allowed = false; };
    const options = { origins, host, signal: life.signal,
      current: (app, p) => allowed && origins[app] === location.origin && p.actor === config.principal.actor };
    window.reinstallReview = () => installPrivateReview(options);
    window.reinstallReview();
  } else if (pathname === "/account")
    await mountAccountReview(root, { app: hostname === "pm.test" ? "pm" : "id", host, signal: life.signal });
  else mountTakedownForm(root, pathname, host, life.signal);
`;

const button = (scope, name) => scope.getByRole("button", { name, exact: true });
const card = (page, text) => page.getByRole("article").filter({ hasText: text });
const field = (page, name) => page.locator('[name="' + name + '"]');
const ready = page => page.locator(".account-review:not([inert])").waitFor();
const status = (page, text) => page.getByRole("status").filter({ hasText: text }).waitFor();
const assertFits = async page => assert.equal(await page.evaluate(() =>
  document.documentElement.scrollWidth <= innerWidth &&
  [...document.querySelectorAll("button")].every(button => !button.offsetHeight || button.offsetHeight >= 44)), true);

test("Chromium and workerd: private filing, shared review, follows and revocation", { timeout: 150000 }, async t => {
  const { a, b, operator, send, form, login, signInFrom, people } = await fixture(t);
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: app },
    bundle: true, write: false, format: "esm", platform: "browser",
  });
  const css = await readFile(new URL("../src/account-review.css", import.meta.url), "utf8");
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined,
    args: ["--disable-dev-shm-usage", "--no-proxy-server", "--host-resolver-rules=MAP * ~NOTFOUND"] });
  t.after(() => browser.close());
  const errors = [], opened = [], signatures = [];
  const topics = [
    { kind: "user", subject: b.actor, label: "Example author" },
    { kind: "thread", subject: proof(20), label: "Thread one" },
    { kind: "chatroom", subject: proof(21), label: "Music room" },
  ];
  const reviewOps = new Set(["circle-choices", "circle-topics", "circle-open", "reportUser", "reviewUser", "accountReport", "notifications", "pending", "reports", "history", "notices",
    "deliverPeerNotice", "contact", "moderate", "decide", "review", "reviews", "administration", "logReview", "peerNotices"]);
  const example = "Example Creator", address = "One Example Street";
  const statement = "My original work <img src=x>";
  async function surface(user, app, path, mobile = false, beforeRead = async () => {}, activity = null, kit = null) {
    const page = await browser.newPage({ hasTouch: mobile, serviceWorkers: "block",
      viewport: mobile ? { width: 390, height: 844 } : { width: 1280, height: 900 } });
    page.setDefaultTimeout(8000);
    // The isolated workerd and browser advance together past the evidence
    // window. Each new window uses another real device sign-in.
    if (kit?.offset) await page.addInitScript(offset => {
      const wall = Date.now;
      Date.now = () => wall() + offset;
    }, kit.offset);
    page.on("pageerror", error => errors.push(error.message));
    const principal = { actor: user.actor, era: user.era, namespace: user.id };
    await page.exposeFunction("hostConfig", () => ({ principal, circles: !!activity,
      accountTransport: !!kit?.accountRequest, mailEvidence: kit?.mailEvidence === true,
      reportTargets: kit?.reportTargets, deliveryPeers: kit?.deliveryPeers, stageMetrics: kit?.stageMetrics,
      topics: activity?.topics ?? (user === a ? topics : []),
      administration: user === (kit?.operator ?? operator) }));
    await page.exposeFunction("signPolicy", event => signOverridePolicy(user.keys.privateKey, event));
    await page.exposeFunction("signEvent", event => {
      assert.equal(event.actor, user.actor);
      signatures.push(event.operation);
      return signControl(user.keys.privateKey, event);
    });
    await page.exposeFunction("sendForm", (url, packet) => {
      assert.equal(url, path);
      return (kit?.form ?? form)(user, path, packet);
    });
    await page.exposeFunction("resolveClaim", (actor, claim) => {
      assert.equal(actor, user.actor);
      assert.equal(claim, proof(71));
      return { scope: "name", id: proof(8), namespace: user.id };
    });
    await page.exposeFunction("catalog", async (op, data) => {
      assert.ok(!kit?.accountRequest, "Private clients must use the shared account handler");
      assert.ok(reviewOps.has(op));
      await beforeRead(op);
      return (kit?.send ?? activity?.send ?? send)(user, op, data);
    });
    await page.exposeFunction("openRecord", item => opened.push(item));
    await page.exposeFunction("readCircle", route => activity.readCircle(route));
    const site = "https://" + app + ".test";
    const responses = new Map([
      [site + path, ["text/html", '<!doctype html><html lang="en"><meta charset="utf-8">' +
        '<meta name="viewport" content="width=device-width,initial-scale=1">' +
        '<link rel="stylesheet" href="/review.css"><body>' +
        (app === "pm" ? '<header class="top"></header>' : '<header><div class="bar"></div></header>') +
        '<main data-account-ui></main>' +
        '<script type="module" src="/view.mjs"></script></html>']],
      [site + "/review.css", ["text/css", css]],
      [site + "/view.mjs", ["text/javascript", outputFiles[0].text]],
    ]);
    await page.route("**/*", async route => {
      const req = route.request();
      if (kit?.accountRequest && req.method() === "POST" && req.url() === site + "/private/takedowns") {
        const headers = await req.allHeaders();
        const result = await kit.accountRequest(user, req.url(), {
          method: req.method(), body: req.postData(), headers: {
            origin: headers.origin, "content-type": headers["content-type"],
          },
        });
        return route.fulfill({ status: result.status, body: Buffer.from(await result.arrayBuffer()),
          headers: Object.fromEntries(result.headers) });
      }
      const response = responses.get(req.url());
      if (!response || route.request().method() !== "GET") {
        errors.push("Unexpected network request");
        return route.abort();
      }
      const [contentType, body] = response;
      return route.fulfill({ contentType, body, headers: {
        "content-security-policy": "default-src 'self'; connect-src " +
          (kit?.accountRequest ? "'self'" : "'none'") + "; form-action 'none'; frame-ancestors 'none'",
        "cache-control": "no-store", "referrer-policy": "no-referrer",
      } });
    });
    await page.goto(site + path);
    if (kit?.accountRequest && path === "/account") {
      const entry = button(page, "Review");
      await entry.waitFor();
      assert.equal(await page.locator(".account-review").count(), 0);
      assert.equal(await entry.getAttribute("data-private-review"), app);
      if (app === "id") await entry.tap();
      else await entry.click();
      await page.getByRole("dialog", { name: app === "pm" ? "PM review" : "ID review" }).waitFor();
    }
    if (path === "/account") await ready(page);
    else await button(page, "Review report").waitFor();
    return page;
  }

  await t.test("both URLs resolve and confirm before filing, separate regular and official tracks", async () => {
    const dedicated = await surface(a, "id", "/dmca", true);
    await assertFits(dedicated);
    for (const [name, value] of Object.entries({ target: proof(5), evidence: proof(2),
      ownership: proof(70), realName: example, reason: statement })) await field(dedicated, name).fill(value);
    await button(dedicated, "Review report").tap();
    assert.equal(await dedicated.getByRole("dialog").count(), 0);
    assert.equal(await field(dedicated, "address").evaluate(input => input.validity.valueMissing), true);
    await field(dedicated, "address").fill(address);
    await button(dedicated, "Review report").tap();
    const modal = dedicated.getByRole("dialog");
    const inspected = await modal.innerText();
    for (const value of [proof(5), proof(2), proof(70), "Ownership", "Misattribution of my work"])
      assert.ok(inspected.includes(value));
    assert.equal(inspected.includes(example), false);
    assert.equal((await modal.innerText()).includes(address), false);
    await assertFits(dedicated);
    await button(modal, "Sign and file").evaluate(el => el.click());
    await button(modal, "Cancel").tap();
    await status(dedicated, "Nothing was signed");
    assert.deepEqual(signatures, []);
    assert.equal((await send(operator, "model")).count, 0);
    await button(dedicated, "Review report").tap();
    await button(modal, "Sign and file").tap();
    await status(dedicated, "submitted");
    assert.equal(await field(dedicated, "address").inputValue(), "");
    await dedicated.close();

    const regular = await surface(a, "id", "/takedown");
    assert.equal(await field(regular, "address").isVisible(), false);
    await field(regular, "track").selectOption("official");
    await field(regular, "type").selectOption("T2");
    for (const [name, value] of Object.entries({ claim: proof(71), evidence: proof(2),
      ownership: proof(70), realName: example, address, reason: "Separate name" }))
      await field(regular, name).fill(value);
    await button(regular, "Review report").click();
    assert.ok((await regular.getByRole("dialog").innerText()).includes(proof(8)));
    await button(regular, "Sign and file").click();
    await status(regular, "submitted");
    assert.equal(await field(regular, "address").isVisible(), false);
    await field(regular, "track").selectOption("regular");
    await field(regular, "type").selectOption("T2");
    await field(regular, "target").fill(proof(6));
    await field(regular, "reason").fill("Ordinary copyright");
    await field(regular, "evidence").fill(proof(2));
    await button(regular, "Review report").click();
    await button(regular, "Sign and file").click();
    await status(regular, "submitted");
    assert.equal(await field(regular, "target").inputValue(), "");
    assert.equal((await send(operator, "model")).count, 3);
    assert.deepEqual(signatures, Array(3).fill("request-takedown"));
    await regular.close();
  });

  await t.test("follow all topic kinds, deduplicate, page and mark across two surfaces", async () => {
    const reader = await surface(a, "id", "/account", true);
    const labels = page => page.getByLabel("Follow activity").locator("option").allTextContents();
    const following = topics.map(({ kind, label }) => "Following · " + kind + " · " + label);
    const inactive = topics.map(({ kind, label }) => "Not following · " + kind + " · " + label);
    assert.deepEqual(await labels(reader), inactive);
    assert.equal(await button(reader, "Unfollow").count(), 0);
    for (const [i] of topics.entries()) {
      await reader.getByLabel("Follow activity").selectOption(String(i));
      await button(reader, "Follow").tap();
      await ready(reader);
      await status(reader, "Following.");
      assert.equal(await reader.getByLabel("Follow activity").inputValue(), String(i));
      assert.equal(await button(reader, "Follow").count(), 0);
      assert.equal(await button(reader, "Unfollow").count(), 1);
    }
    await reader.reload();
    await ready(reader);
    assert.deepEqual(await labels(reader), following);
    await send(operator, "unfollowable", topics[1].subject);
    await button(reader, "Refresh").tap();
    await ready(reader);
    assert.deepEqual(await labels(reader), [following[0], following[2]]);
    assert.equal((await reader.locator("main").textContent()).includes(topics[1].label), false);
    await send(operator, "unfollowable", null);
    for (let n = 101; n < 118; n++) {
      const shared = n === 101;
      await send(operator, "source", { ref: proof(n), source: "community", actor: b.actor,
        kind: shared ? "comment" : "activity", thread: shared ? proof(20) : null,
        chatroom: shared ? proof(21) : null, classification: "public", at: Date.now() });
    }
    await button(reader, "Refresh").tap();
    await ready(reader);
    assert.equal(await reader.getByRole("article").count(), 16);
    await button(reader, "Older notifications").tap();
    await ready(reader);
    assert.equal(await reader.getByRole("article").count(), 1);
    await button(card(reader, "New comment"), "Open activity").tap();
    await ready(reader);
    assert.equal(opened.at(-1).ref, proof(101));
    await button(reader, "Mark read").tap();
    await ready(reader);
    const pm = await surface(a, "pm", "/account");
    assert.deepEqual(await labels(pm), following);
    assert.equal(await button(pm, "Follow").count(), 0);
    await button(pm, "Older notifications").click();
    await button(card(pm, "New comment"), "Mark unread").waitFor();
    await assertFits(reader);
    for (const [i] of topics.entries()) {
      await reader.getByLabel("Follow activity").selectOption(String(i));
      await button(reader, "Unfollow").tap();
      await ready(reader);
      assert.equal(await reader.getByRole("article").count(), i === 2 ? 0 : 1);
      assert.equal(await button(reader, "Unfollow").count(), 0);
    }
    await button(pm, "Refresh").click();
    await ready(pm);
    assert.deepEqual(await labels(pm), inactive);
    await button(pm, "Follow").click();
    await ready(pm);
    assert.equal(await button(pm, "Unfollow").count(), 1);
    await button(reader, "Refresh").tap();
    await ready(reader);
    assert.deepEqual(await labels(reader), [following[0], inactive[1], inactive[2]]);
    await button(pm, "Unfollow").click();
    await ready(pm);
    assert.deepEqual(await labels(pm), inactive);
    await reader.close();
    await pm.close();
  });

  await t.test("PM and ID share admin read state, signed screening, private decisions and owner notices", async () => {
    await send(operator, "owner", b.actor);
    const user = await login(await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]));
    const file = async n => send(user, "file", await submit(user, note(user, "T1", [{ ...object, id: proof(n) }])));
    for (const n of [12, 13]) {
      const filing = await file(n);
      const finding = await submit(operator, { filing: filing.id, item: 0, prior: null,
        state: "clear", rationale: "bad-faith", reason: "reviewed" }, { operation: "find-bad-faith" });
      assert.ok((await send(operator, "decide", finding)).id);
    }
    assert.ok((await file(77)).id);
    const multi = await submit(a, note(a, "T4", [{ ...object, id: proof(14) },
      { scope: "name", namespace: a.id, id: proof(15) }]));
    assert.ok((await send(a, "file", multi)).id);
    for (const [kind, source, ref] of [["dmca-email", "retained-delivery", proof(81)],
      ["user", "account-review", proof(82)]]) {
      assert.ok((await send(operator, "source", { kind, source, ref, classification: "private", at: Date.now() })).id);
    }
    const pm = await surface(operator, "pm", "/account");
    const id = await surface(operator, "id", "/account", true);
    for (const page of [pm, id]) {
      for (const title of ["Content report", "Namespace report", "Account report",
        "Copyright report", "Official DMCA claim", "Priority DMCA review"])
        assert.ok(await card(page, title).count());
      const visible = await page.locator("body").innerText();
      for (const hidden of [a.actor, user.actor, example, address, statement]) assert.equal(visible.includes(hidden), false);
      await assertFits(page);
    }
    const accent = page => page.locator(".account-review").evaluate(el =>
      getComputedStyle(el).getPropertyValue("--accent"));
    assert.notEqual(await accent(id), await accent(pm));
    await send(operator, "revoke", proof(81));
    const previous = opened.length;
    await button(pm, "Open priority review").click();
    await status(pm, "Could not confirm");
    assert.equal(opened.length, previous);
    await send(operator, "revoke", null);
    await button(pm, "Refresh").click();
    await button(pm, "Open priority review").click();
    await ready(pm);
    assert.equal(opened.at(-1).ref, proof(81));
    await button(card(pm, "Account report"), "Review report").click();
    await ready(pm);
    assert.equal(opened.at(-1).ref, proof(82));
    const exact = page => card(page, "Official DMCA claim").last();
    await button(exact(pm), "Mark read").click();
    await status(pm, "Marked read.");
    await button(id, "Refresh").tap();
    await button(exact(id), "Mark unread").waitFor();
    await button(id, "Screen filing").tap();
    await ready(id);
    await id.getByRole("combobox", { name: "Decision", exact: true }).selectOption("accept");
    await id.getByLabel("Private reason").fill("Verified evidence");
    await button(id, "Sign decision").tap();
    await status(id, "Screening decision recorded.");
    assert.equal((await send(operator, "pending")).length, 0);

    assert.ok((await file(78)).id);
    await button(pm, "Refresh").click();
    await button(pm, "Screen filing").click();
    await ready(pm);
    await pm.getByRole("combobox", { name: "Decision", exact: true }).selectOption("reject");
    await pm.getByLabel("Private reason").fill("No supporting evidence");
    await button(pm, "Sign decision").click();
    await status(pm, "Screening decision recorded.");
    assert.equal((await send(operator, "pending")).length, 0);
    assert.equal(await pm.getByText("Screening complete").count(), 1);

    await button(exact(pm), "Review report").click();
    await ready(pm);
    assert.equal(await pm.locator(".byline bdi").innerText(), a.actor);
    assert.equal(await pm.getByRole("list", { name: "Evidence checklist" }).getByRole("listitem").count(), 4);
    assert.equal(await pm.locator('li[aria-current="true"]').innerText(), "First publication · Recorded");
    assert.equal(await pm.locator(".report-text").innerText(), statement);
    assert.equal(await pm.locator("img").count(), 0);
    assert.equal(await pm.locator(".review-detail > form .hash").innerText(), proof(5));
    assert.equal((await pm.locator("body").innerText()).includes(address), false);
    await button(pm, "View restricted contact").click();
    await status(pm, "Contact access recorded.");
    assert.ok((await pm.locator(".contact").innerText()).includes(address));
    await button(pm, "Hide contact").click();
    await status(pm, "Contact hidden.");
    assert.equal(await pm.locator(".contact").innerText(), "");
    assert.equal((await send(operator, "contact-counts")).reads, 1);
    await pm.getByRole("combobox", { name: "Decision", exact: true }).selectOption("suspended");
    await pm.getByLabel("Rationale").selectOption("misattribution");
    await pm.getByLabel("Private reason").fill("reviewed");
    await assertFits(pm);
    const before = signatures.length;
    await button(pm, "Sign decision").evaluate(control => control.click());
    assert.equal(signatures.length, before);
    await button(pm, "Sign decision").click();
    await status(pm, "Decision recorded.");
    await pm.getByRole("combobox", { name: "Decision", exact: true }).selectOption("grant");
    await pm.getByLabel("Rationale").selectOption("misattribution");
    await pm.getByLabel("Private reason").fill("Grant after review");
    await button(pm, "Sign decision").click();
    await status(pm, "Decision recorded.");
    assert.deepEqual(await send(b, "notices"), []);
    await button(exact(id), "Review report").tap();
    await ready(id);
    await assertFits(id);
    assert.equal(await button(id, "Send owner notice").count(), 2);
    await button(card(id, "Suspension notice"), "Send owner notice").tap();
    await status(id, "owner’s private inbox");
    assert.equal((await send(b, "notices")).length, 1);
    await button(card(id, "Grant notice"), "Send owner notice").tap();
    await status(id, "owner’s private inbox");
    assert.equal(await button(id, "Send owner notice").count(), 0);
    const notes = await send(b, "notices");
    assert.equal(notes.length, 2);
    assert.notEqual(notes[0].decision, notes[1].decision);
    for (const notice of notes) assert.equal(notice.target.id, proof(5));
    assert.equal(JSON.stringify(notes).includes(a.actor), false);
    assert.deepEqual(signatures.slice(-6), ["screen-takedown", "screen-takedown",
      "decide-takedown", "grant-takedown", "review-takedown", "review-takedown"]);

    await send(operator, "demote", true);
    await button(pm, "View restricted contact").click();
    await status(pm, "Could not confirm");
    assert.equal(await pm.locator(".review-detail").innerText(), "");
    await button(id, "Refresh").tap();
    await ready(id);
    assert.equal(await id.getByRole("article").count(), 0);
    assert.equal((await send(operator, "contact-counts")).reads, 1);
    await send(operator, "demote", false);
    await pm.close();
    await id.close();
  });

  await t.test("leaving a view cancels confirmation and ignores late catalog responses", async () => {
    const page = await surface(a, "id", "/takedown");
    const count = signatures.length;
    await field(page, "target").fill(proof(19));
    await field(page, "reason").fill("Cancel this");
    await button(page, "Review report").click();
    await page.getByRole("dialog").waitFor();
    await page.evaluate(() => window.exitReview());
    assert.equal(await page.locator("main").innerText(), "");
    assert.equal(signatures.length, count);
    await page.close();

    let pause = false;
    const waiting = Promise.withResolvers(), resume = Promise.withResolvers();
    const admin = await surface(operator, "id", "/account", false, async op => {
      if (pause && op === "contact") {
        waiting.resolve();
        await resume.promise;
      }
    });
    await button(card(admin, "Official DMCA claim").last(), "Review report").click();
    await ready(admin);
    pause = true;
    await button(admin, "View restricted contact").click();
    await waiting.promise;
    await admin.evaluate(() => window.exitReview());
    resume.resolve();
    await admin.waitForFunction(() => window.contactReturned && !document.querySelector(".account-review"));
    assert.equal(await admin.locator("main").innerText(), "");
    await admin.close();
  });
  await t.test("oracle: ID and PM show identical aggregate costs and discard withdrawn reports", async () => {
    const before = signatures.length;
    await send(operator, "admin:access", { role: "metrics" });
    const plain = await surface(operator, "id", "/account");
    assert.equal(await button(plain, "Stage metrics").count(), 0);
    await plain.close();
    const open = (app, mobile) => surface(operator, app, "/account", mobile, undefined, null, { stageMetrics: true });
    const pm = await open("pm", false), id = await open("id", true);
    for (const page of [pm, id]) {
      await button(page, "Stage metrics").click();
      await ready(page);
      const panel = page.getByRole("region", { name: "Stage metrics", exact: true });
      await panel.getByText("checklist · cold cache", { exact: true }).waitFor();
      assert.match(await panel.innerText(), /One instance · Query pull/);
      assert.match(await panel.innerText(), /dropped or overwritten/);
      const costs = panel.getByRole("table", { name: "Stage costs", exact: true });
      assert.deepEqual(await costs.locator("tbody tr > *").allTextContents(),
        ["peer · sync", "3", "1", "5", "Too few", "Too few", "3", "170", "Missing", "Overflow"]);
      await panel.getByText("Transfer percentiles", { exact: true }).click();
      const transfer = panel.getByRole("table", { name: "Stage transfers · Transferred bytes", exact: true });
      assert.deepEqual(await transfer.locator("tbody tr > *").allTextContents(),
        ["peer · sync", "170", "3", "50", "Too few", "Too few"]);
      await assertFits(page);
    }
    await button(id, "Back to inbox").tap();
    await ready(id);
    assert.equal(await id.getByText("checklist · cold cache").count(), 0);
    await send(operator, "admin:access", { role: "runtime" });
    await button(pm, "Refresh").click();
    await status(pm, "Could not confirm");
    assert.equal(await pm.locator("table").count(), 0);
    assert.equal((await pm.locator("main").innerText()).includes("d3".padStart(64, "0")), false);
    await send(operator, "admin:access", {});
    assert.equal(signatures.length, before);
    await Promise.all([pm.close(), id.close()]);
  });
  await t.test("PM and ID sign shared catalog edits and switch the active float policy", async () => {
    const release = await send(a, "admin:publish", { kind: "app", name: "Atlas" });
    await send(a, "admin:publish", { kind: "cabinet", name: "Cove", version: 2 });
    const pm = await surface(operator, "pm", "/account");
    const id = await surface(operator, "id", "/account", true);
    const reader = await surface(a, "id", "/account");
    const select = (scope, name) => scope.getByRole("combobox", { name, exact: true });
    assert.equal(await button(reader, "Administration").count(), 0);
    await button(pm, "Administration").click();
    await button(id, "Administration").tap();
    for (const page of [pm, id]) {
      await ready(page);
      assert.equal(await select(page, "Publisher release").inputValue(), release.id);
      await assertFits(page);
    }
    await select(pm, "Catalog change").selectOption("featured");
    await button(pm, "Sign catalog change").click();
    await status(pm, "give a reason");
    await pm.getByLabel("Catalog reason").fill("Reviewed release");
    await button(pm, "Sign catalog change").click();
    await status(pm, "Catalog change recorded");
    assert.equal((await send(a, "admin:read")).find(item => item.id === release.id).featured, true);

    await select(id, "Catalog change").selectOption("hidden");
    await id.getByLabel("Catalog reason").fill("Outdated view");
    await button(id, "Sign catalog change").tap();
    await status(id, "Could not confirm");
    await button(id, "Refresh").tap();
    await ready(id);
    await id.getByText("Featured · Listed", { exact: true }).waitFor();
    await select(id, "Catalog change").selectOption("hidden");
    await id.getByLabel("Catalog reason").fill("Pause this release");
    await button(id, "Sign catalog change").tap();
    await status(id, "Catalog change recorded");
    assert.equal((await send(a, "admin:read")).some(row => row.id === release.id), false);
    await button(pm, "Refresh").click();
    await pm.getByText("Featured · Hidden", { exact: true }).waitFor();

    await button(pm, "Sign float policy").click();
    await status(pm, "Choose a rule");
    for (const [name, value] of [["Stable versions", "newest-within-branch"], ["Before 1.0", "newest-within-branch"],
      ["Other versions", "float-to-newest"], ["Break ties", "ascii"]])
      await select(pm, name).selectOption(value);
    await pm.getByLabel("Policy reason").fill("Use the release branch");
    await button(pm, "Sign float policy").click();
    await status(pm, "Float policy recorded");
    assert.equal((await send(a, "admin:resolve")).binding, proof(31));
    await button(id, "Refresh").tap();
    await ready(id);
    assert.equal(await select(id, "Before 1.0").inputValue(), "newest-within-branch");
    await select(id, "Before 1.0").selectOption("float-to-newest");
    await id.getByLabel("Policy reason").fill("Follow latest release");
    await button(id, "Sign float policy").tap();
    await status(id, "Float policy recorded");
    assert.equal((await send(a, "admin:resolve")).binding, proof(30));
    await assertFits(id);
    await send(operator, "admin:access", { role: "catalog" });
    await button(id, "Refresh").tap();
    await ready(id);
    assert.equal(await button(id, "Sign float policy").count(), 0);
    await button(id, "Back to inbox").tap();
    await id.getByRole("heading", { name: "Inbox" }).waitFor();
    await Promise.all([pm.close(), id.close(), reader.close()]);
  });
  await t.test("private IP timeouts and user sign-in blocks share PM and ID state", async () => {
    await send(operator, "admin:access", {});
    await send(a, "admin:person");
    const pm = await surface(operator, "pm", "/account");
    const id = await surface(operator, "id", "/account", true);
    await button(pm, "Administration").click();
    await pm.getByLabel("Access reason").fill("Reviewed connection");
    await button(pm, "Sign block").click();
    await status(pm, "Choose how long");
    await pm.getByRole("combobox", { name: "Block duration", exact: true }).selectOption("minutes");
    await pm.getByLabel("Timeout in minutes").fill("15");
    await button(pm, "Sign block").click();
    await status(pm, "Sign-in blocked.");
    assert.equal((await signInFrom("one", a)).status, 403);
    assert.equal((await signInFrom("two", a)).status, 200);

    await button(id, "Administration").tap();
    await id.getByText(/Blocked until /).waitFor();
    await id.getByLabel("Access reason").fill("Connection cleared");
    await button(id, "Sign restoration").tap();
    await status(id, "Sign-in restored.");
    assert.equal((await signInFrom("one", a)).status, 200);
    await id.getByRole("combobox", { name: "Sign-in subject", exact: true }).selectOption(a.actor);
    assert.equal(await id.getByLabel("Block duration").count(), 0);
    await people(a, { op: "profile", owner: a.actor, alias: "Moss", hue: 30 });
    const profile = async () => (await people(b, { op: "lookup", ids: [a.actor] })).people[0];
    assert.equal((await profile()).alias, "Moss");
    await id.getByLabel("Profile visibility reason").fill("Review submitted");
    await button(id, "Sign profile hide").tap();
    await status(id, "Profile hidden.");
    assert.equal((await profile()).alias, "");
    assert.equal((await signInFrom("two", a)).status, 200);
    await id.getByLabel("Access reason").fill("Account review");
    await button(id, "Sign block").tap();
    await status(id, "Sign-in blocked.");
    assert.equal((await signInFrom("two", a)).status, 403);
    await assertFits(id);
    await button(pm, "Refresh").click();
    await ready(pm);
    await pm.getByRole("combobox", { name: "Sign-in subject", exact: true }).selectOption(a.actor);
    await pm.getByLabel("Profile visibility reason").fill("Review complete");
    await button(pm, "Sign profile restoration").click();
    await status(pm, "Profile restored.");
    assert.equal((await profile()).alias, "Moss");
    assert.equal((await signInFrom("two", a)).status, 403);
    await pm.getByLabel("Access reason").fill("Review complete");
    await button(pm, "Sign restoration").click();
    await status(pm, "Sign-in restored.");
    assert.equal((await signInFrom("two", a)).status, 200);
    await Promise.all([pm.close(), id.close()]);
  });
  await t.test("private execution edits stay on the selected app and respect the host ceiling", async () => {
    await send(operator, "admin:access", { role: "runtime" });
    const pm = await surface(operator, "pm", "/account");
    const id = await surface(operator, "id", "/account", true);
    await button(pm, "Administration").click();
    await ready(pm);
    assert.equal(await button(pm, "Sign catalog change").count(), 0);
    const target = pm.getByRole("combobox", { name: "Managed release", exact: true });
    await target.selectOption({ label: "cabinet · Cove" });
    const cabinet = await target.inputValue();
    await pm.getByLabel("Timeout in milliseconds").fill("999999");
    await button(pm, "Sign execution settings").click();
    await status(pm, "Check the execution limits");
    await pm.getByLabel("Timeout in milliseconds").fill("2400");
    await pm.getByLabel("Fuel units").fill("12345");
    await pm.getByRole("combobox", { name: "Connected execution", exact: true }).selectOption("disabled");
    await pm.getByLabel("Execution reason").fill("Review on hold");
    await button(pm, "Sign execution settings").click();
    await status(pm, "Execution settings recorded");
    assert.equal((await send(a, "admin:run", { id: cabinet })).enabled, false);
    await button(id, "Administration").tap();
    await ready(id);
    assert.equal(await id.getByLabel("Timeout in milliseconds").inputValue(), "5000");
    await id.getByRole("combobox", { name: "Managed release", exact: true }).selectOption(cabinet);
    assert.equal(await id.getByLabel("Timeout in milliseconds").inputValue(), "2400");
    assert.equal(await id.getByLabel("Fuel units").inputValue(), "12345");
    await id.getByRole("combobox", { name: "Connected execution", exact: true }).selectOption("enabled");
    await id.getByLabel("Execution reason").fill("Ready with reviewed limits");
    await button(id, "Sign execution settings").tap();
    await status(id, "Execution settings recorded");
    const current = await send(a, "admin:run", { id: cabinet });
    assert.equal(current.enabled, true);
    assert.equal(current.budget.fuel, 12345);
    await assertFits(id);
    await Promise.all([pm.close(), id.close()]);
  });
  await t.test("private PM and ID reviews bind a transfer and preserve public graph amounts", async t => {
    const f = await receiptFixture(t);
    const { actors, unit, first, second, owner, currency } = f;
    const ledger = actors.get(unit);
    const requests = await Promise.all([first, second].map(tx => recordingRequest(ledger, tx)));
    await send(operator, "admin:access", { role: "recordings" });
    await send(operator, "admin:recordings", requests);
    const pm = await surface(operator, "pm", "/account");
    const id = await surface(operator, "id", "/account", true);
    const transfer = page => page.getByRole("combobox", { name: "Transfer to review", exact: true });
    const decision = page => page.getByRole("combobox", { name: "Withholding decision", exact: true });
    await button(pm, "Administration").click();
    await button(id, "Administration").tap();
    await transfer(pm).selectOption({ label: unit + " · 2" });
    await pm.getByText(second, { exact: true }).waitFor();
    await pm.getByText(requests[1].digest, { exact: true }).waitFor();
    await button(pm, "Sign recording review").click();
    await status(pm, "Choose a decision");
    await decision(pm).selectOption("approve");
    await pm.getByLabel("Withholding reason").fill("Private reason for the second request");
    await button(pm, "Sign recording review").click();
    await status(pm, "Amounts remain public");
    await button(id, "Refresh").tap();
    await transfer(id).selectOption({ label: unit + " · 2" });
    await id.getByText("Request approved. Amount remains public.").waitFor();
    assert.equal(await button(id, "Sign recording review").count(), 0);
    assert.equal((await id.locator("main").innerText()).includes("Private reason"), false);
    await assertFits(id);
    await transfer(id).selectOption({ label: unit + " · 1" });
    await id.getByText(first, { exact: true }).waitFor();
    await decision(id).selectOption("reject");
    await id.getByLabel("Withholding reason").fill("This transfer remains public");
    await button(id, "Sign recording review").tap();
    await status(id, "Amounts remain public");
    await button(pm, "Refresh").click();
    await transfer(pm).selectOption({ label: unit + " · 1" });
    await pm.getByText("Request rejected. Amount remains public.").waitFor();

    // The administration account and currency operator use separate keys.
    // Neither approval nor review data is passed to the journal publisher.
    const review = request => send(operator, "admin:recording-proof", request).then(row => row.id);
    const approvals = [];
    const approve = async (record, receipt) => {
      approvals.push({ tx: record.tx_id, receipt });
      return sign(owner.key, "recording-visibility", record);
    };
    await assert.rejects(reviewedVisibility(ledger, first, { review, approve }));
    const approved = await reviewedVisibility(ledger, second, { review, approve });
    assert.deepEqual(approvals, [{ tx: second, receipt: await review(requests[1]) }]);
    assert.equal(approved.record.digest, requests[1].digest);
    assert.ok(await verifies(owner.id, approved.signature, "recording-visibility", approved.record));
    // Publication while the independent operator is signing retires the
    // pending request. Even a late valid signature cannot reopen it.
    await assert.rejects(reviewedVisibility(ledger, second, { review, async approve(record, receipt) {
      await currency.checkpoint();
      return approve(record, receipt);
    } }), /Recording review unavailable/);
    assert.equal(approvals.length, 2);
    for (const { tx_id, digest } of requests) {
      await assert.rejects(recordingRequest(ledger, tx_id));
      const view = await currency.verify(tx_id);
      const { bytes } = await f.object(view.recording);
      const text = new TextDecoder().decode(bytes);
      const { record } = JSON.parse(text);
      assert.equal(record.digest, digest);
      assert.equal(record.visibility, "public");
      assert.equal(record.approval, null);
      assert.deepEqual(record.postings, view.record.outputs);
      for (const privateData of ["Private reason", "This transfer remains public", approvals[0].receipt, approved.signature])
        assert.ok(!text.includes(privateData));
      const report = await verifyPublicPayment({ unit, operator: owner.id, tx_id,
        lookup: (name, tx) => name === unit && currency.verify(tx),
        resolveName: async name => (await f.resolve(name)).binding,
        readBlob: async id => (await f.object(id)).bytes });
      assert.equal(report.verified, true);
      assert.equal(report.elements.amounts, "verified");
      assert.equal(report.elements.outputs, "verified");
    }
    await send(operator, "admin:access", { role: "catalog" });
    await button(pm, "Refresh").click();
    await ready(pm);
    assert.equal(await transfer(pm).count(), 0);
    await Promise.all([pm.close(), id.close()]);
  });

  await t.test("private email review downloads exact opaque bytes and abandons revoked reads", async t => {
    // Oracle: one retained notice on both origins. Display only the summary
    // and release only the exact requested bytes from the authorized handler.
    const kit = await fixture(t, { accountHost: true, sharedReview: true, mail: true, mailReview: true });
    const { operator, send } = kit;
    const reviewer = await kit.login(operator.keys, "https://pm.test");
    const receipt = { source: "retained-delivery", kind: "dmca-email", ref: proof(82),
      classification: "private", at: Date.now() - 1000 };
    assert.ok((await send(operator, "mail-deliver", receipt)).id);
    const id = await surface(operator, "id", "/account", true, undefined, null, { ...kit, mailEvidence: true });
    const pm = await surface(reviewer, "pm", "/account", false, undefined, null,
      { ...kit, operator: reviewer, mailEvidence: true });
    const downloads = [];
    id.on("download", file => downloads.push(file));
    await button(id, "Priority review").tap();
    await ready(id);
    assert.deepEqual(await send(operator, "mail-calls"), []);
    for (const page of [pm, id]) {
      await button(page, "Open priority review").click();
      await status(page, "Showing the retained delivery.");
      await page.getByText("2 bytes · 1 extracted part", { exact: true }).waitFor();
      const text = await page.getByRole("region", { name: "Review", exact: true }).innerText();
      for (const hidden of [operator.actor, receipt.ref, "dmca@", "private"]) assert.ok(!text.includes(hidden));
      assert.equal(await page.locator(".review-detail a, .review-detail img, .review-detail iframe").count(), 0);
    }
    await assertFits(id);
    assert.ok((await send(operator, "mail-calls")).every(row => row.part === "summary"));
    for (const [title, name, bytes] of [["Download original email", "original-email.bin", [41, 42]],
      ["Download part 1", "email-part-1.bin", [82]]]) {
      const [file] = await Promise.all([id.waitForEvent("download"), button(id, title).tap()]);
      assert.equal(file.suggestedFilename(), name);
      assert.deepEqual(await readFile(await file.path()), Buffer.from(bytes));
      await status(id, "Download requested.");
    }
    await send(operator, "mail-mode", "active");
    await button(id, "Download part 1").tap();
    await status(id, "Could not confirm");
    assert.equal(downloads.length, 2);
    assert.equal(await id.getByRole("heading", { name: "Retained email" }).count(), 0);
    await send(operator, "mail-mode", "normal");
    await send(operator, "revoke", receipt.ref);
    const prior = (await send(operator, "mail-calls")).length;
    await button(pm, "Download original email").click();
    await status(pm, "Could not confirm");
    assert.equal((await send(operator, "mail-calls")).length, prior);
    await Promise.all([id.close(), pm.close()]);
  });

  await t.test("priority review shares receipt state, pages independently and rechecks access", async () => {
    const add = async n => {
      const event = { ref: proof(n), source: "retained-delivery", kind: "dmca-email",
        at: Date.now(), classification: "private" };
      assert.ok((await send(operator, "source", event)).id);
    };
    // One prior receipt and 15 new ones fill a page exactly.
    for (let n = 180; n < 195; n++) await add(n);
    const pm = await surface(operator, "pm", "/account");
    const id = await surface(operator, "id", "/account", true);
    const reader = await surface(a, "id", "/account", true);
    assert.equal(await button(reader, "Priority review").count(), 0);
    assert.equal(await button(reader, "Open priority review").count(), 0);
    await button(pm, "Priority review").click();
    await ready(pm);
    assert.equal(await card(pm, "Priority DMCA review").count(), 16);
    assert.equal(await button(pm, "Older notifications").count(), 0);
    assert.equal(await card(pm, "Account report").count(), 0);
    await add(195);
    // The old page is stale, but its last receipt remains authorized.
    await button(pm, "Open priority review").last().click();
    await ready(pm);
    assert.equal(opened.at(-1).ref, proof(81));
    await button(id, "Priority review").tap();
    await ready(id);
    await button(id, "Older notifications").tap();
    await ready(id);
    assert.equal(await card(id, "Priority DMCA review").count(), 1);
    await button(id, "Mark read").tap();
    await status(id, "Marked read.");
    await button(pm, "Refresh").click();
    await button(pm, "Older notifications").click();
    await button(pm, "Mark unread").waitFor();
    await button(pm, "Mark unread").click();
    await status(pm, "Marked unread.");
    await assertFits(id);
    await send(operator, "revoke", proof(81));
    const count = opened.length;
    await button(id, "Open priority review").tap();
    await status(id, "Could not confirm");
    assert.equal(opened.length, count);
    assert.equal(await id.getByRole("article").count(), 0);
    await send(operator, "revoke", null);
    await button(id, "Refresh").tap();
    await button(id, "Older notifications").tap();
    await button(id, "Mark read").waitFor();
    await button(id, "Newest notifications").tap();
    await ready(id);
    assert.equal(await card(id, "Priority DMCA review").count(), 16);
    await button(id, "Back to inbox").tap();
    await id.getByRole("heading", { name: "Inbox" }).waitFor();
    await Promise.all([id.close(), pm.close(), reader.close()]);
  });

  await t.test("owner counters keep the suspension until a separate signed lift decision", async () => {
    const pm = await surface(operator, "pm", "/account");
    const owner = await surface(b, "id", "/account", true);
    const select = (scope, name) => scope.getByRole("combobox", { name, exact: true });
    const inspect = () => send(operator, "inspect", { target: proof(5) });
    await button(owner, "Owner notices").tap();
    await ready(owner);
    assert.equal(await button(owner, "Counter review").count(), 0);
    await button(card(owner, "Earlier ruling"), "View notice").tap();
    await owner.getByText("A later decision replaced this ruling.").waitFor();
    assert.equal(await button(owner, "Sign counter-notice").count(), 0);
    await button(card(owner, "suspended"), "View notice").tap();
    await owner.getByLabel("Counter evidence ID").fill(proof(12));
    await button(owner, "Sign counter-notice").tap();
    await status(owner, "Counter filed");
    assert.equal((await inspect()).withheld, true);
    await button(pm, "Counter review").click();
    await button(pm, "Review counter").click();
    await ready(pm);
    assert.ok((await pm.locator(".review-detail").innerText()).includes(a.actor));
    assert.ok((await pm.locator(".review-detail").innerText()).includes(proof(12)));
    await select(pm, "Counter screening").selectOption("accept");
    await pm.getByLabel("Public screening rationale").fill("reviewed");
    await button(pm, "Sign screening").click();
    await status(pm, "Screening recorded.");
    assert.equal((await inspect()).withheld, true);
    await button(owner, "Refresh").tap();
    await button(owner, "View notice").last().tap();
    await owner.getByLabel("Supporting evidence ID").fill(proof(13));
    await button(owner, "Sign evidence").tap();
    await status(owner, "Evidence recorded.");
    await owner.getByLabel("Lift reason").fill("Review the new material");
    await button(owner, "Request temporary lift").tap();
    await status(owner, "Lift requested.");
    assert.equal((await inspect()).withheld, true);
    await assertFits(owner);
    await button(pm, "Refresh").click();
    await button(pm, "Review counter").click();
    await select(pm, "Temporary lift").selectOption("approve");
    await pm.getByLabel("Private lift reason").fill("Operator note");
    await button(pm, "Sign lift decision").click();
    await status(pm, "Lift decision recorded.");
    assert.equal((await inspect()).withheld, false);
    await button(owner, "Refresh").tap();
    await button(owner, "View notice").last().tap();
    await owner.getByText("Current state · annotated").waitFor();
    const visible = await owner.locator("main").innerText();
    for (const hidden of [a.actor, "Operator note", statement, address, example])
      assert.equal(visible.includes(hidden), false);
    await send(operator, "demote", true);
    await button(pm, "Refresh").click();
    await status(pm, "Could not confirm");
    assert.equal(await pm.getByRole("article").count(), 0);
    await Promise.all([pm.close(), owner.close()]);
  });
  await t.test("PM delays an authorized owner notice, ID sends it once and a stale PM card fails closed", async () => {
    await send(operator, "demote", false);
    await send(operator, "fraud", true);
    await send(operator, "owner", a.actor);
    const filing = await send(b, "file", await submit(b, note(b, "T4", [{ ...object, id: proof(77) }])));
    const ruling = await submit(operator, { filing: filing.id, item: 0, prior: null, state: "suspended",
      rationale: "fraud-deception", reason: "Private operator judgment" }, { operation: "grant-takedown" });
    const { id: decision } = await send(operator, "decide", ruling);
    assert.ok(decision);
    const pm = await surface(operator, "pm", "/account");
    const id = await surface(operator, "id", "/account", true);
    const delayReason = "Protect an ongoing fraud review <img src=x>";
    await button(pm, "Notice outbox").click();
    await button(pm, "Review delivery").click();
    await ready(pm);
    assert.equal(await pm.locator(".byline").innerText(), "Original report by " + b.actor);
    assert.ok((await pm.locator(".review-detail").innerText()).includes(decision));
    const before = signatures.length;
    await button(pm, "Sign delay").evaluate(control => control.click());
    assert.equal(signatures.length, before);
    await pm.getByLabel("Delay until").fill(await pm.evaluate(() => {
      const when = new Date(Date.now() + 60_000);
      return new Date(+when - when.getTimezoneOffset() * 60_000).toISOString().slice(0, 19);
    }));
    await button(pm, "Sign delay").click();
    await status(pm, "Give a reason");
    assert.equal(signatures.length, before);
    await pm.getByLabel("Private delay reason").fill(delayReason);
    await button(pm, "Sign delay").click();
    await status(pm, "Delay recorded.");
    assert.equal(await button(pm, "Review delivery").count(), 0);
    await button(pm, "Show delayed").click();
    await button(pm, "Review delivery").click();
    await ready(pm);
    assert.equal(await pm.locator(".report-text").innerText(), delayReason);
    assert.equal(await pm.locator("img").count(), 0);
    assert.equal(await button(pm, "Sign delay").count(), 0);
    await button(id, "Notice outbox").tap();
    await button(id, "Show delayed").tap();
    await button(id, "Review delivery").tap();
    await ready(id);
    await assertFits(id);
    const owner = await surface(a, "id", "/account", true);
    assert.equal(await button(owner, "Notice outbox").count(), 0);
    assert.equal(await button(owner, "Open takedown notice").count(), 0);
    await button(owner, "Owner notices").tap();
    await ready(owner);
    assert.equal(await button(owner, "View notice").count(), 0);
    await button(id, "Send before deadline").tap();
    await status(id, "owner’s private inbox");
    assert.equal(await button(id, "Review delivery").count(), 0);
    await button(pm, "Send before deadline").click();
    await status(pm, "Could not confirm");
    assert.equal(await pm.locator(".review-detail").innerText(), "");
    await button(owner, "Refresh").tap();
    await button(owner, "View notice").tap();
    await ready(owner);
    const text = await owner.locator("main").innerText();
    assert.ok(text.includes(decision));
    for (const hidden of [b.actor, delayReason, "Private operator judgment", proof(38)])
      assert.equal(text.includes(hidden), false);
    assert.equal((await send(a, "notices")).length, 1);
    await Promise.all([pm.close(), id.close(), owner.close()]);
  });
  await t.test("merged case privacy and repeat-filer findings share signed PM and ID state", async () => {
    const filer = await login(await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]));
    const file = async (...ids) => send(filer, "file", await submit(filer,
      note(filer, "T4", ids.map(n => ({ ...object, id: proof(n) })))));
    const report = await surface(filer, "id", "/takedown", true);
    const before = signatures.length;
    await field(report, "type").selectOption("T4");
    await field(report, "reason").fill("Two items <img src=x>");
    await field(report, "target").fill(proof(77));
    await field(report, "evidence").fill(proof(2));
    const add = kind => button(report, "Add " + kind).tap();
    await add("target");
    await field(report, "target").last().fill(proof(77));
    await button(report, "Review report").tap();
    await status(report, "distinct targets");
    assert.equal(await report.getByRole("dialog").count(), 0);
    await add("target");
    await field(report, "target").last().fill(proof(161));
    await button(report, "Remove target 2").tap();
    await add("evidence");
    await field(report, "kind").last().selectOption("provenance");
    await field(report, "evidence").last().fill(proof(2));
    await button(report, "Review report").tap();
    await status(report, "distinct targets");
    assert.equal(await report.getByRole("dialog").count(), 0);
    await field(report, "evidence").last().fill(proof(1));
    await add("evidence");
    await button(report, "Remove record 3").tap();
    await button(report, "Review report").tap();
    const modal = report.getByRole("dialog");
    assert.equal(await modal.evaluate(el => el.scrollTop), 0);
    const exact = await modal.innerText();
    for (const value of ["Abuse I witnessed", "Two items <img src=x>", proof(77), proof(161), proof(1), proof(2)])
      assert.ok(exact.includes(value));
    assert.equal(await modal.locator("img").count(), 0);
    await assertFits(report);
    await button(modal, "Cancel").tap();
    await status(report, "Nothing was signed");
    assert.equal(signatures.length, before);
    await button(report, "Review report").tap();
    await button(modal, "Sign and file").tap();
    await status(report, "submitted");
    assert.deepEqual(signatures.slice(before), ["request-takedown"]);
    for (const name of ["target", "evidence"]) {
      assert.equal(await field(report, name).count(), 1);
      assert.equal(await field(report, name).inputValue(), "");
    }
    await report.close();
    const pm = await surface(operator, "pm", "/account");
    const id = await surface(operator, "id", "/account", true);
    const preview = page => page.getByRole("region", { name: "Public log preview" });
    async function open(page) {
      await button(card(page, "Content report").first(), "Review report").click();
      await ready(page);
      assert.ok((await page.locator(".byline").innerText()).includes(filer.actor));
    }
    async function find(page, rationale) {
      const decision = page.getByRole("combobox", { name: "Decision", exact: true });
      await decision.selectOption("finding");
      await page.getByLabel("Rationale").selectOption(rationale);
      await page.getByLabel("Private reason").fill("Private finding note");
      await button(page, "Sign filer finding").click();
      await status(page, "Filer finding recorded.");
      assert.equal(await decision.locator('option[value="finding"]').count(), 0);
    }
    await open(pm);
    await pm.getByText("Evidence references", { exact: true }).click();
    for (const label of ["first-publish · " + proof(2), "provenance · " + proof(1)])
      await pm.getByText(label, { exact: true }).waitFor();
    assert.equal(await pm.locator("img").count(), 0);
    await pm.getByRole("combobox", { name: "Target", exact: true }).selectOption("1");
    await find(pm, "bad-faith");
    assert.deepEqual((await send(operator, "inspect", { target: proof(161) })).takedowns, []);
    assert.ok((await send(operator, "inspect", { target: proof(77) })).takedowns.length);
    await open(id);
    for (const page of [pm, id]) {
      await button(page, "Review case log").click();
      await ready(page);
      const visible = await preview(page).innerText();
      assert.ok(visible.includes("target-account") && visible.includes(proof(77)) && visible.includes(proof(161)));
      for (const secret of [filer.actor, a.actor, b.actor, "Private finding note"]) assert.equal(visible.includes(secret), false);
      await page.getByText("Additional disclosure", { exact: true }).click();
      for (const option of ["Publish reporter identity", "Publish target spelling"])
        assert.equal(await button(page, option).isDisabled(), true);
      await assertFits(page);
    }
    const action = "Anonymize target usernames";
    const signed = signatures.length;
    await button(pm, action).click();
    await status(pm, "Give a reason");
    assert.equal(signatures.length, signed);
    await pm.getByLabel("Reason for privacy change").fill("Owner requested privacy");
    await button(pm, action).click();
    await status(pm, "Case privacy decision recorded.");
    assert.equal((await preview(pm).innerText()).includes("target-account"), false);
    await id.getByLabel("Reason for privacy change").fill("Outdated screen");
    await button(id, action).tap();
    await status(id, "Could not confirm");
    await button(id, "Refresh").tap();
    await ready(id);
    await open(id);
    await button(id, "Review case log").tap();
    await ready(id);
    const redacted = await preview(id).innerText();
    assert.ok(redacted.includes("anonymize") && redacted.includes(proof(161)));
    assert.equal(redacted.includes("target-account"), false);
    assert.equal(redacted.includes("Owner requested privacy"), false);
    await id.getByLabel("Reason for privacy change").fill("Authorized restoration");
    await button(id, "Restore target usernames").tap();
    await status(id, "Case privacy decision recorded.");
    assert.ok((await preview(id).innerText()).includes("target-account"));
    assert.ok((await file(162)).id);
    assert.deepEqual((await send(operator, "inspect", { target: proof(162) })).takedowns, []);
    await button(id, "Refresh").tap();
    await ready(id);
    await open(id);
    await find(id, "not-substantiated");
    assert.ok((await file(163)).id);
    await button(pm, "Refresh").click();
    await ready(pm);
    await button(pm, "Screen filing").first().click();
    await ready(pm);
    assert.equal(await button(pm, "Review case log").count(), 0);
    assert.ok((await pm.locator(".byline").innerText()).includes(filer.actor));
    await Promise.all([pm.close(), id.close()]);
  });
  await t.test("ID and PM choose Circle follows without any preselected host topics", async t => {
    const { a, b, send, circle, restart, client } = await fixture(t, { circles: true });
    await circle(a, { op: "list" });
    const room = await circle(b, { op: "create", name: "Photo walks" });
    await circle(b, { op: "create", name: "Other members only" });
    await circle(b, { op: "add", circle: room.id, member: a.actor });
    const post = (text, replyTo) => circle(b, { op: "post", circle: room.id, text, replyTo, nonce: crypto.randomUUID() });
    const original = await post("Private original");
    const activity = {
      send, topics: [],
      readCircle: client(a).readCircle,
    };
    async function chooseThread(page) {
      await button(page, "Circle follows").click();
      await ready(page);
      const rooms = await page.getByLabel("Choose a circle").locator("option").allTextContents();
      assert.deepEqual(rooms, ["Photo walks · " + room.id.slice(-6)]);
      await button(page, "Show discussions").click();
      await ready(page);
      const picker = page.getByLabel("Choose a discussion");
      const option = picker.locator("option").filter({ hasText: original.id.slice(-8) });
      await picker.selectOption(await option.getAttribute("value"));
      assert.equal(await page.getByLabel("Follow activity").count(), 0);
      await button(page, "Show follow options").click();
      await ready(page);
      assert.equal((await page.locator("main").textContent()).includes("Private original"), false);
      const choices = page.getByLabel("Follow activity");
      assert.equal(await choices.locator("option").count(), 3);
      await choices.selectOption("1");
      assert.match(await choices.locator("option:checked").textContent(), /thread · Replies to post/);
    }
    const id = await surface(a, "id", "/account", true, undefined, activity);
    await chooseThread(id);
    await button(id, "Follow").tap();
    await ready(id);
    await status(id, "Following.");
    await assertFits(id);
    await post("Unrelated activity");
    await post("Selected thread reply", original.id);
    await button(id, "Back to inbox").tap();
    await ready(id);
    assert.equal(await id.getByRole("article").count(), 1);
    await restart();
    const pm = await surface(a, "pm", "/account", false, undefined, activity);
    await button(pm, "Open activity").click();
    const selected = pm.getByRole("dialog", { name: "Selected circle post" });
    await selected.waitFor();
    assert.equal(await selected.locator("p").innerText(), "Selected thread reply");
    await button(selected, "Close post").click();
    await selected.waitFor({ state: "detached" });
    await chooseThread(pm);
    await button(pm, "Unfollow").click();
    await ready(pm);
    await status(pm, "Stopped following.");
    await button(id, "Refresh").tap();
    await ready(id);
    assert.equal(await id.getByRole("article").count(), 0);
    await circle(b, { op: "remove", circle: room.id, member: a.actor });
    await button(pm, "Refresh").click();
    await ready(pm);
    assert.equal((await pm.locator("main").textContent()).includes("Photo walks"), false);
    await pm.getByText("No available circles.", { exact: true }).waitFor();
    await Promise.all([pm.close(), id.close()]);
  });
  await t.test("real Circle activity crosses ID and PM once and closes on membership withdrawal", async t => {
    const { a, b, send, circle, restart, client } = await fixture(t, { circles: true });
    await circle(a, { op: "list" });
    const room = await circle(b, { op: "create", name: "Camera group" });
    await circle(b, { op: "add", circle: room.id, member: a.actor });
    const post = (text, replyTo) => circle(b, { op: "post", circle: room.id, text, replyTo, nonce: crypto.randomUUID() });
    const initial = await post("A question");
    const owner = a.actor;
    const activity = {
      send, topics: await send(a, "circle-topics", { owner, circle: room.id, post: initial.id }),
      readCircle: client(a).readCircle,
    };
    const id = await surface(a, "id", "/account", true, undefined, activity);
    for (const [i, topic] of activity.topics.entries()) {
      await id.getByLabel("Follow activity").selectOption(String(i));
      await button(id, "Follow").tap();
      await ready(id);
      await status(id, "Following.");
      assert.ok(["thread", "chatroom", "user"].includes(topic.kind));
    }
    assert.equal(activity.topics.length, 3);
    const text = "Only members can read this <img src=x>";
    await post(text, initial.id);
    await button(id, "Refresh").tap();
    await ready(id);
    assert.equal(await id.getByRole("article").count(), 1);
    assert.equal((await id.locator("body").innerText()).includes(text), false);
    await button(card(id, "New comment"), "Mark read").tap();
    await ready(id);
    await restart();
    const pm = await surface(a, "pm", "/account", false, undefined, activity);
    await button(card(pm, "New comment"), "Mark unread").waitFor();
    await button(pm, "Open activity").click();
    const selected = pm.getByRole("dialog", { name: "Selected circle post" });
    await selected.waitFor();
    assert.equal(await selected.locator("p").innerText(), text);
    assert.equal(await selected.locator("img").count(), 0);
    await button(selected, "Close post").click();
    await selected.waitFor({ state: "detached" });
    await assertFits(id);
    // Deliver a previously readable response after the reader lost membership.
    // Neither the stale response nor the generic opener may display the post.
    let delayed = false;
    const before = opened.length;
    activity.readCircle = async route => {
      const prior = await client(a).readCircle(route);
      await circle(b, { op: "remove", circle: room.id, member: owner });
      delayed = true;
      return prior;
    };
    await button(id, "Open activity").tap();
    await status(id, "Could not confirm");
    assert.equal(await id.getByRole("dialog").count(), 0);
    assert.equal(delayed, true);
    assert.equal(opened.length, before);
    assert.equal((await id.locator("main").textContent()).includes(text), false);
    await button(pm, "Refresh").click();
    await ready(pm);
    assert.equal(await pm.getByRole("article").count(), 0);
    for (const page of [id, pm]) {
      assert.equal(await page.getByLabel("Follow activity").count(), 0);
      assert.equal((await page.locator("main").textContent()).includes("Camera group"), false);
    }
    await pm.reload();
    await ready(pm);
    assert.equal(await pm.getByLabel("Follow activity").count(), 0);
    assert.equal((await pm.locator("main").textContent()).includes("Camera group"), false);
    await Promise.all([pm.close(), id.close()]);
  });
  await t.test("reviewers see scoped peer decisions without a local enforcement control", async t => {
    const channel = crypto.randomUUID(), peer = await fixture(t, { channel });
    const transport = await request.newContext({ ignoreHTTPSErrors: true });
    t.after(() => transport.dispose());
    let sent = 0;
    const source = await fixture(t, { outlet: async outgoing => {
      sent++;
      const response = await transport.post((await peer.endpoint()) + peerDeliveryPath, {
        data: await outgoing.text(), timeout: 5000, maxRedirects: 0,
        headers: { "content-type": "application/json", "x-fixture-channel": channel },
      });
      return new Response(await response.body(), { status: response.status(),
        headers: { "content-type": "application/json" } });
    } });
    const { a, operator, send } = source;
    await send(operator, "peer", peer.a.home);
    await peer.send(peer.operator, "peer", a.home);
    source.deliveryPeers = [{ home: peer.a.home, label: "Peer home" }];
    const target = { scope: "name", namespace: a.id, id: proof(8) };
    const filing = await send(a, "file", await submit(a, note(a, "T1", [target])));
    const signed = await submit(operator, { filing: filing.id, item: 0, prior: null, rationale: "impersonation",
      state: "suspended", reason: "Internal ruling" }, { operation: "decide-takedown" });
    const decision = await send(operator, "decide", signed);
    const pm = await surface(operator, "pm", "/account", false, undefined, null, source);
    await button(pm, "Review report").click();
    await button(pm, "Review case log").click();
    await ready(pm);
    const preview = pm.getByRole("region", { name: "Public log preview" });
    assert.ok((await preview.innerText()).includes("Namespace · " + a.id));
    await button(preview, "Send peer notice").click();
    await status(pm, "Choose a server first");
    assert.equal(sent, 0);
    await preview.getByLabel("Send notice to").selectOption(peer.a.home);
    await button(preview, "Send peer notice").click();
    await status(pm, "receiving server retained");
    assert.equal(sent, 1);
    assert.ok((await preview.innerText()).includes("Receipt verified"));
    await pm.close();
    const id = await surface(peer.operator, "id", "/account", true, undefined, null, peer);
    const user = await surface(peer.a, "pm", "/account", false, undefined, null, peer);
    assert.equal(await button(user, "Peer notices").count(), 0);
    await button(id, "Peer notices").tap();
    await ready(id);
    const entry = card(id, "suspended");
    const shown = await entry.innerText();
    assert.ok(shown.includes(a.id) && shown.includes(target.id) && shown.includes(decision.id));
    for (const hidden of [a.actor, operator.actor, "Internal ruling", "target-account", "statement"])
      assert.equal(shown.includes(hidden), false);
    assert.equal(await entry.getByRole("button").count(), 0);
    await assertFits(id);
    await peer.send(peer.operator, "peer", null);
    await button(id, "Refresh").tap();
    await ready(id);
    assert.equal(await id.getByRole("article").count(), 0);
    assert.deepEqual(await peer.send(peer.operator, "model"), { count: 0, freezes: 0 });
    await Promise.all([id.close(), user.close()]);
  });
  await t.test("a bystander report reaches the owner and one appeal restores the exact object", async t => {
    const kit = await fixture(t);
    const { a: reporter, send } = kit;
    const view = (user, app, path = "/account") =>
      surface(user, app, path, app === "id", undefined, null, kit);
    const select = (scope, name) => scope.getByRole("combobox", { name, exact: true });
    const inspect = () => send(kit.operator, "inspect", { target: object.id });
    const advance = async () => {
      kit.offset = (kit.offset ?? 0) + 15 * 86400000;
      await send(kit.operator, "clock", kit.offset);
      kit.operator = await kit.login(kit.operator.keys);
      kit.b = await kit.login(kit.b.keys);
    };
    await send(kit.operator, "owner", kit.b.actor);
    const report = await view(reporter, "id", "/takedown");
    await field(report, "type").selectOption("T4");
    await field(report, "target").fill(object.id);
    await field(report, "reason").fill("Private bystander report");
    await button(report, "Review report").tap();
    await button(report, "Sign and file").tap();
    await status(report, "submitted");
    await report.close();
    const initial = await inspect();
    assert.equal(initial.takedowns[0].state, "annotated");
    assert.equal(initial.eligible, true);
    assert.deepEqual((await send(null, "log")).cases, []);
    const original = await send(kit.operator, "bytes");
    assert.equal(original.packed, 4);

    const pm = await view(kit.operator, "pm");
    await button(pm, "Review report").click();
    await ready(pm);
    assert.equal(await pm.locator(".byline bdi").innerText(), reporter.actor);
    await select(pm, "Decision").selectOption("grant");
    await pm.getByLabel("Rationale").selectOption("abusive-content");
    await pm.getByLabel("Private reason").fill("Private operator assessment");
    await button(pm, "Sign decision").click();
    await status(pm, "Decision recorded.");
    await pm.close();
    assert.equal((await inspect()).withheld, true);
    assert.deepEqual(await send(kit.b, "notifications", { op: "inbox", owner: kit.b.actor }), []);
    assert.deepEqual(await send(kit.b, "notices"), []);
    const outbox = await view(kit.operator, "pm");
    await button(outbox, "Review due notices").click();
    await button(outbox, "Review delivery").click();
    await button(outbox, "Send owner notice").click();
    await status(outbox, "owner’s private inbox");
    await button(outbox, "Back to inbox").click();
    await ready(outbox);
    assert.equal(await button(outbox, "Review due notices").count(), 0);
    await outbox.close();
    const withheld = await send(kit.operator, "bytes");
    assert.equal(withheld.packed, 1);
    assert.equal(withheld.local.retracted, true);
    assert.equal(withheld.local.publishable, false);
    await kit.restart();
    const owner = await view(kit.b, "id");
    const [notice] = await send(kit.b, "notices");
    const decision = notice.decision;
    assert.equal(notice.grant, true);
    await button(card(owner, "Takedown notice"), "Mark read").tap();
    await status(owner, "Marked read.");
    const other = await view(kit.b, "pm");
    await button(card(other, "Takedown notice"), "Mark unread").waitFor();
    await other.close();
    await button(owner, "Open takedown notice").tap();
    await ready(owner);
    await owner.getByText("Grant · abusive-content · object").waitFor();
    const detail = await owner.locator(".review-detail").innerText();
    assert.ok(detail.includes(decision) && detail.includes(object.id));
    for (const hidden of [reporter.actor, "Private operator assessment", "Private bystander report"])
      assert.equal(detail.includes(hidden), false);
    await owner.getByLabel("Counter evidence ID").fill(proof(12));
    await button(owner, "Sign counter-notice").tap();
    await status(owner, "Counter filed");
    await assertFits(owner);
    await owner.close();

    async function review() {
      const page = await view(kit.operator, "pm");
      await button(page, "Counter review").click();
      await button(page, "Review counter").click();
      await ready(page);
      return page;
    }
    for (const outcome of ["dismiss", "restore"]) {
      const screen = await review();
      await select(screen, "Counter screening").selectOption("accept");
      await screen.getByLabel("Public screening rationale").fill("reviewed");
      await button(screen, "Sign screening").click();
      await status(screen, "Screening recorded.");
      assert.equal(await button(screen, "Sign outcome").count(), 0);
      await screen.close();
      assert.equal((await inspect()).withheld, true);
      assert.deepEqual(await send(kit.operator, "bytes"), withheld);
      await advance();
      const judge = await review();
      await select(judge, "Counter outcome").selectOption(outcome);
      await judge.getByLabel("Public outcome rationale").fill("reviewed");
      await button(judge, "Sign outcome").click();
      await status(judge, "Outcome recorded.");
      await judge.close();
      const recipient = await view(kit.b, "id");
      await button(card(recipient, "Dispute outcome").first(), "Open takedown notice").tap();
      await ready(recipient);
      if (outcome === "dismiss") {
        await recipient.getByText("Takedown upheld").waitFor();
        assert.equal((await inspect()).withheld, true);
        await recipient.getByLabel("New evidence ID").fill(proof(14));
        await button(recipient, "Sign appeal").tap();
        await status(recipient, "Appeal filed.");
      } else {
        await recipient.getByText("Restored · Final appeal decision").waitFor();
        assert.equal(await button(recipient, "Sign appeal").count(), 0);
        await assertFits(recipient);
      }
      await recipient.close();
    }
    assert.deepEqual((await inspect()).takedowns, []);
    assert.equal((await inspect()).eligible, true);
    assert.deepEqual(await send(kit.operator, "bytes"), original);
    const { reviews } = await send(kit.operator, "reviews", { id: decision, page: { limit: 16 } });
    assert.equal(reviews.at(-1).reconsidered, proof(42));
    assert.equal(reviews[0].signed.event.data.action, "send");
    assert.equal(reviews.at(-1).dispute, reviews[1].id);
    const log = (await send(null, "log")).cases[0].entries;
    assert.deepEqual(log.map(row => row.action), ["grant", "confirmed", "restored"]);
    assert.equal(log.at(-1).status, "reversed-on-appeal");
    assert.equal(log.at(-1).original, decision);
    for (const hidden of [reporter.actor, proof(12), proof(14), "Private operator assessment", "Private bystander report"])
      assert.equal(JSON.stringify(log).includes(hidden), false);
  });
  await t.test("signed T1 and T3 reports, one representative, a private apology and independent response access", async t => {
    const kit = await fixture(t);
    const { a, b, operator, send } = kit;
    const agent = await kit.login(await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]));
    const view = (user, app, path = "/account") => surface(user, app, path, app === "id", undefined, null, kit);
    const select = (scope, name) => scope.getByRole("combobox", { name, exact: true });
    await send(operator, "owner", b.actor);
    await send(b, "admin:person");
    const report = await view(a, "id", "/takedown");
    for (const type of ["T1", "T3"]) {
      await field(report, "type").selectOption(type);
      await field(report, "target").fill(type === "T3" ? proof(8) : object.id);
      await field(report, "reason").fill(type === "T3" ? "Abuse in my namespace" : "Impersonation");
      if (type === "T3") {
        await field(report, "scope").selectOption("name");
        await field(report, "namespace").fill(a.id);
      } else {
        await field(report, "kind").selectOption("provenance");
        await field(report, "evidence").fill(proof(1));
      }
      await button(report, "Review report").tap();
      await button(report, "Sign and file").tap();
      await status(report, "submitted");
    }
    await report.close();
    const pm = await view(operator, "pm");
    await button(card(pm, "Namespace report"), "Review report").click();
    await ready(pm);
    const tier = pm.locator('li[aria-current="true"]');
    assert.equal(await tier.innerText(), "Registry ownership for T3 · Recorded");
    await button(card(pm, "Content report"), "Review report").click();
    await ready(pm);
    assert.equal(await tier.innerText(), "Signature and provenance · Recorded");
    await select(pm, "Decision").selectOption("suspended");
    await pm.getByLabel("Rationale").selectOption("impersonation");
    await pm.getByLabel("Private reason").fill("Private ruling");
    await button(pm, "Sign decision").click();
    await status(pm, "Decision recorded.");
    await button(pm, "Send owner notice").click();
    await status(pm, "owner’s private inbox");

    const owner = await view(b, "id");
    await button(owner, "Open takedown notice").tap();
    await owner.getByLabel("Representative account ID").fill(agent.actor);
    await owner.getByLabel("Authorization reason").fill("Help me respond");
    await button(owner, "Authorize representative").tap();
    await status(owner, "Representative authorized.");
    const helper = await view(agent, "id");
    assert.equal(await button(helper, "Open takedown notice").count(), 0);
    await button(helper, "Owner notices").tap();
    await button(helper, "View notice").tap();
    await ready(helper);
    assert.equal(await button(helper, "Authorize representative").count(), 0);
    const visible = await helper.locator("main").innerText();
    assert.ok(visible.includes(b.actor));
    for (const value of [a.actor, "Help me respond", "Private ruling"]) assert.equal(visible.includes(value), false);
    const apology = "I apologize <img src=x>";
    await select(helper, "Response type").selectOption("apology");
    await helper.getByLabel("Private message").fill(apology);
    await button(helper, "Sign private response").tap();
    await status(helper, "Private response recorded.");
    await assertFits(helper);
    await button(pm, "Counter review").click();
    await button(pm, "Review counter").click();
    await ready(pm);
    assert.ok((await pm.locator(".review-detail").innerText()).includes(apology));
    assert.ok((await pm.locator(".review-detail").innerText()).includes(agent.actor));
    assert.equal(await pm.locator("img").count(), 0);
    assert.equal(await button(pm, "Sign screening").count(), 0);
    assert.equal((await send(b, "inspect", { target: object.id })).withheld, true);
    assert.equal(JSON.stringify(await send(null, "log")).includes(apology), false);

    await button(pm, "Administration").click();
    await select(pm, "Sign-in subject").selectOption(b.actor);
    await button(pm, "Sign response restriction").click();
    await status(pm, "Give a reason");
    await pm.getByLabel("Response restriction reason").fill("Reviewed submissions");
    await button(pm, "Sign response restriction").click();
    await status(pm, "Response access restricted.");
    await pm.getByText("Sign-in permitted", { exact: true }).waitFor();
    await helper.getByLabel("Private message").fill("Stale page");
    await button(helper, "Sign private response").tap();
    await status(helper, "Could not confirm");
    await button(owner, "Refresh").tap();
    await button(owner, "View notice").tap();
    await owner.getByText("Responses are restricted.", { exact: false }).waitFor();
    assert.equal(await button(owner, "Sign counter-notice").count(), 0);
    await owner.getByLabel("Revocation reason").fill("Help no longer needed");
    await button(owner, "Revoke representative").tap();
    await status(owner, "Representative revoked.");
    await button(helper, "Refresh").tap();
    await ready(helper);
    assert.equal(await button(helper, "View notice").count(), 0);
    await pm.getByLabel("Response restriction reason").fill("Review complete");
    await button(pm, "Sign response restoration").click();
    await status(pm, "Response access restored.");
    await button(owner, "Refresh").tap();
    await button(owner, "View notice").tap();
    await owner.getByLabel("Private message").fill("Owner plea");
    await button(owner, "Sign private response").tap();
    await status(owner, "Private response recorded.");
    await assertFits(owner);
    await Promise.all([owner.close(), helper.close(), pm.close()]);
  });
  await t.test("private account report goes from mobile ID to PM with a single signed decision", async t => {
    const kit = await fixture(t);
    const view = (user, app) => surface(user, app, "/account", app === "id", undefined, null, kit);
    kit.reportTargets = [{ id: kit.b.actor, label: "Example author" }];
    const reporter = await view(kit.a, "id"), before = signatures.length;
    await button(reporter, "Report an account").tap();
    await ready(reporter);
    await button(reporter, "Sign account report").tap();
    await status(reporter, "Give a reason");
    const reason = "Private report <img src=x>";
    await reporter.getByLabel("Why are you reporting this account?").fill(reason);
    await reporter.getByLabel("Supporting graph ID").fill("example");
    await button(reporter, "Sign account report").tap();
    await status(reporter, "Enter a complete graph ID");
    assert.equal(signatures.length, before);
    await reporter.getByLabel("Supporting graph ID").fill(proof(5));
    await assertFits(reporter);
    await button(reporter, "Sign account report").tap();
    await status(reporter, "submitted for review");
    assert.equal(await card(reporter, "Account report").count(), 0);
    const pm = await view(kit.operator, "pm"), id = await view(kit.operator, "id");
    for (const page of [pm, id]) {
      const text = await page.locator("main").innerText();
      for (const value of [kit.a.actor, kit.b.actor, reason, proof(5)]) assert.ok(!text.includes(value));
      await button(card(page, "Account report"), "Review report").click();
      await status(page, "verified private report");
      const review = page.getByRole("region", { name: "Review", exact: true });
      for (const value of [kit.a.actor, kit.b.actor, reason, proof(5)]) assert.ok((await review.innerText()).includes(value));
      assert.equal(await page.locator("img").count(), 0);
      await assertFits(page);
      await page.getByLabel("Account report decision").selectOption("refer");
      await page.getByLabel("Review reason").fill("Refer for operator action");
    }
    await button(pm, "Sign account review").click();
    await status(pm, "Account review recorded.");
    await button(id, "Sign account review").tap();
    await status(id, "Could not confirm");
    assert.deepEqual(signatures.slice(before), ["file-user-report", "review-user-report"]);
    await button(id, "Refresh").tap();
    await button(card(id, "Account report"), "Review report").tap();
    await id.getByRole("heading", { name: "Referred for account action" }).waitFor();
    assert.equal(await button(id, "Sign account review").count(), 0);
    await kit.send(kit.operator, "demote", true);
    await button(pm, "Refresh").click();
    await ready(pm);
    assert.ok(!(await pm.locator("main").innerText()).includes(kit.a.actor));
    const subject = await view(kit.b, "id");
    assert.equal(await card(subject, "Account report").count(), 0);
    assert.equal(await button(subject, "Report an account").count(), 0);
    await Promise.all([pm.close(), id.close(), reporter.close(), subject.close()]);
  });
  await t.test("two private origins share a read mark, signed referral and independently signed case disposition", async t => {
    // Oracle: both origins use their own direct account session and fetch
    // through the authenticated handler. Only the approved public log fields
    // may survive the independently signed PM disposition on mobile ID.
    const kit = await fixture(t, { sharedReview: true });
    const { a, b, operator, send, client } = kit;
    const reviewer = await kit.login(operator.keys, "https://pm.test");
    assert.equal(reviewer.actor, operator.actor);
    assert.notEqual(reviewer.cookie, operator.cookie);
    await send(b, "admin:person");
    await client(a).submit("/takedown", { contact: null, signed: await submit(a, note(a, "T4")) });
    const report = await client(a).call("reportUser", await submit(a, {
      target: b.actor, reason: "Private statement", evidence: [{ kind: "support", id: proof(5) }],
    }, { operation: "file-user-report" }));
    const pm = await surface(reviewer, "pm", "/account", false, undefined, null, { ...kit, operator: reviewer });
    const id = await surface(operator, "id", "/account", true, undefined, null, kit);
    const account = page => card(page, "Account report");
    await button(account(pm), "Mark read").click();
    await status(pm, "Marked read.");
    await button(id, "Refresh").tap();
    await button(account(id), "Mark unread").waitFor();
    await button(account(id), "Review report").tap();
    await id.getByLabel("Account report decision").selectOption("refer");
    await id.getByLabel("Review reason").fill("For review");
    await button(id, "Sign account review").tap();
    await status(id, "Account review recorded.");
    await button(account(pm), "Review report").click();
    await button(pm, "Review access for this case").click();
    await pm.getByLabel("Profile visibility reason").fill("Internal profile observation");
    await button(pm, "Sign profile hide").click();
    await status(pm, "Choose a case rationale");
    await pm.getByLabel("Case rationale").selectOption("impersonation");
    await button(pm, "Sign profile hide").click();
    await status(pm, "Profile hidden.");
    await button(id, "Refresh").tap();
    await button(card(id, "Content report"), "Review report").tap();
    await button(id, "Review case log").tap();
    const log = id.getByRole("region", { name: "Public log preview" });
    await log.getByText("profile-hide · stands", { exact: true }).waitFor();
    assert.ok((await log.innerText()).includes("target-user"));
    for (const hidden of [a.actor, b.actor, report.id, "Private statement", "Internal profile observation"])
      assert.ok(!(await log.innerText()).includes(hidden));
    await assertFits(id);
    await assert.rejects(pm.evaluate(() => window.reinstallReview()), /Private review unavailable/);
    await button(id, "Close review").tap();
    assert.equal(await id.locator(".account-review").count(), 0);
    await button(id, "Review").tap();
    await ready(id);
    await button(account(id), "Mark unread").waitFor();
    await id.evaluate(() => window.exitReview());
    assert.equal(await id.locator("dialog, [data-private-review]").count(), 0);
    await pm.keyboard.press("Escape");
    await pm.locator("dialog").waitFor({ state: "detached" });
    await pm.evaluate(() => window.withdrawReview());
    await button(pm, "Review").click();
    assert.equal(await pm.locator("dialog, [data-private-review]").count(), 0);
    await Promise.all([pm.close(), id.close()]);
  });
  await t.test("operators navigate the authorized reports of a private case in mobile ID", async t => {
    const kit = await fixture(t);
    const { a, b, operator, send } = kit;
    async function file(user, target, reason) {
      return send(user, "reportUser", await submit(user, {
        target: target.actor, reason, evidence: [{ kind: "support", id: proof(5) }],
      }, { operation: "file-user-report" }));
    }
    const first = await file(a, b, "Earlier statement");
    const second = await file(b, a, "Related private statement");
    const graph = await send(a, "file", await submit(a, note(a, "T4")));
    const id = await surface(operator, "id", "/account", true, undefined, null, kit);
    await button(card(id, "Account report").last(), "Review report").tap();
    await status(id, "verified private report");
    const related = id.getByRole("region", { name: "Related account reports" });
    assert.ok((await related.innerText()).includes(second.id));
    assert.equal((await id.locator("main").innerText()).includes("Related private statement"), false);
    await assertFits(id);
    await button(related, "Open related report").tap();
    await id.getByText("Related private statement", { exact: true }).waitFor();
    assert.ok((await related.innerText()).includes(first.id));
    await id.getByLabel("Account report decision").selectOption("dismiss");
    await id.getByLabel("Review reason").fill("Insufficient evidence on this account");
    await button(id, "Sign account review").tap();
    await status(id, "Account review recorded.");
    await button(related, "Open related report").tap();
    await related.getByText("Dismissed", { exact: true }).waitFor();
    await id.getByLabel("Account report decision").waitFor();
    await send(operator, "revoke", second.id);
    await button(related, "Open related report").tap();
    await status(id, "Could not confirm");
    assert.equal(await related.count(), 0);
    assert.equal((await send(operator, "accountReport", first)).ruling, null);
    await button(id, "Refresh").tap();
    await ready(id);
    await button(card(id, "Account report"), "Review report").tap();
    await button(id, "View graph reports in this case").tap();
    await button(id, "Open graph report").tap();
    await id.getByRole("heading", { name: "Content report" }).waitFor();
    await id.getByRole("list", { name: "Evidence checklist" }).waitFor();
    await button(id, "Review case log").tap();
    await id.getByText("1 graph report in this case.", { exact: true }).waitFor();
    const preview = id.getByRole("region", { name: "Public log preview" });
    assert.ok(!(await id.locator("main").innerText()).includes("Earlier statement"));
    for (const hidden of [first.id, second.id, a.actor, b.actor])
      assert.ok(!(await preview.innerText()).includes(hidden));
    await button(id, "View account reports in this case").tap();
    await id.getByText("Earlier statement", { exact: true }).waitFor();
    assert.equal(await related.count(), 0);
    await assertFits(id);
    // PM loses access to the graph filing while the separate personal
    // read is in flight. The stale link must not reveal either statement.
    const pm = await surface(operator, "pm", "/account", false, async op => {
      if (op === "accountReport") await send(operator, "revoke", graph.id);
    }, null, kit);
    await button(card(pm, "Content report"), "Review report").click();
    await button(pm, "View account reports in this case").click();
    await status(pm, "Could not confirm");
    assert.ok(!(await pm.locator("main").innerText()).includes("Earlier statement"));
    assert.ok(!(await pm.locator("main").innerText()).includes("Related private statement"));
    await Promise.all([id.close(), pm.close()]);
  });
  assert.deepEqual(errors, []);
});
