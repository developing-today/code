// Chromium uses the authenticated wallet panel against real Ed25519
// signatures and the SQLite contract journal. No external requests.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { ContractBook, contractTerms, unboundedWarning } from "../src/payments/contract-terms.mjs";
import { sign } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const view = (await build({ entryPoints: ["src/payments/contract-view.mjs"], bundle: true,
  write: false, platform: "browser", format: "esm" })).outputFiles[0].text;
const origin = "https://contracts.test/";
const db = catalogDb();
const [a, b] = await Promise.all([signer(), signer()]);
const confirmed = new Set(), calls = [], errors = [], creations = [];
const book = new ContractBook(db, {
  confirmUnbounded: (prompt, principal) => principal === a.id && confirmed.delete(prompt.contract),
});
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const context = await browser.newContext({ viewport: { width: 390, height: 820 }, hasTouch: true });
  const page = await context.newPage();
  page.setDefaultTimeout(12_000);
  page.on("pageerror", e => errors.push(String(e)));
  await context.route("**/*", route => {
    const url = route.request().url();
    if (url === origin) return route.fulfill({ contentType: "text/html",
      headers: { "content-security-policy": "default-src 'self'; connect-src 'none'" },
      body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><main></main>' });
    if (url === origin + "view.mjs") return route.fulfill({ contentType: "text/javascript", body: view });
    errors.push("unexpected request");
    return route.abort();
  });

  let swapped = false, stop, resume;
  await page.exposeBinding("wallet", async ({ frame }, action, ...args) => {
    assert.equal(frame.url(), origin);
    calls.push(action === "sign" ? args[0] : action);
    if (action === "sign") {
      const [domain, record] = args;
      assert.ok(["contract-arm", "contract-order", "contract-create", "contract-unbounded"].includes(domain));
      if (domain === "contract-unbounded") {
        assert.equal(record.warning, unboundedWarning);
        confirmed.add(record.contract);
      }
      if (domain === "contract-order") assert.equal(record.action, "cancel");
      if (stop) await new Promise(resolve => { resume = resolve; stop(); });
      return sign(a.key, domain, record);
    }
    if (action === "list") {
      assert.equal(args[0], a.id);
      return book.list(...args);
    }
    if (action === "view") {
      assert.equal(args[1], a.id);
      return book.view(...args);
    }
    if (action === "create") {
      assert.equal(args[0].record.creator, a.id);
      const created = await book.create(...args);
      creations.push(created.id);
      return created;
    }
    if (action === "arm") {
      assert.equal(args[1].signer, a.id);
      return book.arm(...args);
    }
    if (action === "command") {
      assert.equal(args[1].actor.signer, a.id);
      const command = book.command(...args);
      return swapped ? { ...command, action: "execute" } : command;
    }
    assert.equal(action, "submit");
    assert.equal(args[0].record.actor.signer, a.id);
    return book.submit(...args);
  });

  async function mount(advanced = true) {
    await page.evaluate(async ({ principal, advanced }) => {
      const { mountContracts } = await import("./view.mjs");
      const session = new AbortController();
      const book = Object.fromEntries(["list", "view", "command", "create", "arm", "submit"]
        .map(method => [method, (...args) => window.wallet(method, ...args)]));
      const view = mountContracts(document.querySelector("main"), {
        principal, advanced, signal: session.signal, pageSize: 1, book,
        current: id => id === principal && !session.signal.aborted,
        sign: (...args) => window.wallet("sign", ...args),
      });
      window.retire = () => session.abort();
      await view?.ready;
    }, { principal: a.id, advanced });
  }

  const button = name => page.getByRole("button", { name, exact: true });
  const tap = name => button(name).tap();
  const text = () => page.locator("main").innerText();
  const field = label => page.getByLabel(label, { exact: true });
  async function compose(unlimited) {
    await tap("New contract");
    await field("Currency unit").fill("credits");
    await field("Recipient public key").fill(b.id);
    await field("Amount in base units").fill("9007199254740993");
    if (unlimited) await field("Remove all limits and expiry").check();
    await tap("Review contract");
    await button("Sign contract").waitFor();
    assert.ok((await text()).includes("9007199254740993 credits"));
    assert.equal((await text()).includes(unboundedWarning), unlimited);
  }
  await page.goto(origin);
  await mount(false);
  await mount("true");
  assert.equal(await text(), "");
  assert.deepEqual(calls, []);
  await mount();
  await compose(false);
  await button("Sign contract").evaluate(node => node.click());
  assert.equal(calls.includes("contract-create"), false);
  await page.locator("h4").evaluate(node => { node.textContent = "Altered amount"; });
  await tap("Sign contract");
  await page.getByText(/Could not complete/).waitFor();
  assert.equal(calls.includes("contract-create"), false);

  await mount();
  await compose(false);
  await tap("Sign contract");
  await tap("Review approval");
  await tap("Sign approval");
  await page.getByText("credits · draft", { exact: true }).waitFor();
  const first = creations[0], draft = book.head(first);
  assert.deepEqual(draft.approvals.map(p => p.signer), [a.id]);
  await book.arm(first, { signer: b.id, signature: await sign(b.key, "contract-arm", draft.terms) });
  await tap("Live contracts");
  await button("Review cancellation").waitFor();
  for (const label of ["Attempts", "Successes", "Leg failures", "Condition failures", a.id, "Personal only"])
    assert.ok((await text()).includes(label));
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  await tap("Review cancellation");
  swapped = true;
  await tap("Sign cancellation");
  await page.getByText(/Could not complete/).waitFor();
  assert.equal(calls.includes("contract-order"), false);
  assert.equal(book.head(first).status, "armed");
  swapped = false;
  await tap("Sign cancellation");
  await page.getByText("credits · cancelled", { exact: true }).waitFor();
  assert.equal(book.head(first).status, "cancelled");

  await mount();
  await compose(true);
  await tap("Sign contract");
  await button("Confirm unlimited execution").waitFor();
  assert.equal(creations.length, 1);
  assert.equal(calls.includes("contract-unbounded"), false);
  await button("Confirm unlimited execution").evaluate(node => node.click());
  assert.equal(calls.includes("contract-unbounded"), false);
  await tap("Confirm unlimited execution");
  await button("Review approval").waitFor();
  assert.ok((await text()).includes(unboundedWarning));
  const unlimited = book.head(creations[1]);
  assert.equal(unlimited.terms.unbounded, true);
  for (const p of [a, b]) await book.arm(unlimited.id, {
    signer: p.id, signature: await sign(p.key, "contract-arm", unlimited.terms),
  });

  // A second live contract exercises the stable graph-ID cursor.
  const record = contractTerms({ ...draft.terms, nonce: "second" });
  const other = await book.create({ record, signature: await sign(a.key, "contract-create", record) });
  for (const p of [a, b]) await book.arm(other.id, { signer: p.id, signature: await sign(p.key, "contract-arm", record) });
  const ids = [other.id, unlimited.id].sort();
  await mount();
  assert.ok((await text()).includes(ids[0]));
  await tap("Next page");
  await button("First page").waitFor();
  assert.ok((await text()).includes(ids[1]));
  assert.equal((await text()).includes(unboundedWarning), ids[1] === unlimited.id);

  // A response from a retired wallet cannot create the draft.
  await compose(false);
  const signing = new Promise(resolve => { stop = resolve; });
  await tap("Sign contract");
  await signing;
  await page.evaluate(() => window.retire());
  stop = null;
  resume();
  await mount(false);
  assert.equal(creations.length, 2);
  assert.equal(await text(), "");
  assert.deepEqual(errors, []);
  console.log("PASS private contract creation, bounded and unbounded signatures, pagination, cancellation and retirement");
} finally {
  await browser.close();
  db.close();
}
