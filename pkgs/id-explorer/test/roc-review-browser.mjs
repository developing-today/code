// Fleet-only update through the signed-in private publisher and independent
// reviewer. Neither browser receives credentials, raw artifacts or a key.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { chromium } from "playwright-core";
import { captureDemo } from "../player/isolation/release-demo.mjs";
import { decideRocReview, readRocReviews } from "../scripts/roc-review-ledger.mjs";
import { reviewRocEntry } from "../scripts/roc-submission.mjs";
import { previewPage } from "./roc-author-browser.mjs";
import { graph, listing, runtime } from "./roc-review-fixture.mjs";
import { signIn } from "./roc-supervisor-connected.mjs";

export async function verifyReviewedUpdate({ host, upload, packet, key }) {
  const { origin, accounts, catalog, profile: { publisher, app } } = host;
  const reviewer = await signIn(accounts);
  assert.notEqual(reviewer.reader, publisher);
  host.reviewer = who => who === reviewer.reader;
  host.runtime = runtime(key, host.profile.pins ?? new Map());
  const { object } = await captureDemo(packet, host.runtime, { seed: "13", actions: [
    { op: "input", participant: 1, text: "add checked Milk" },
    { op: "touch", participant: 1, text: "check checked" },
  ] });
  host.readDemo = id => id === object.id ? object.bytes : undefined;
  host.review = { demos: [object.id], services: [graph("undeployed service")], listing: listing(publisher, "1") };
  host.bucket = {
    async put(_path, stream, { sha256 }) {
      const bytes = new Uint8Array(await new Response(stream).arrayBuffer());
      assert.deepEqual(bytes, packet.bytes);
      assert.equal(createHash("sha256").update(bytes).digest("hex"), Buffer.from(sha256).toString("hex"));
      return { size: bytes.length };
    },
  };
  const post = request => new Request(origin, { method: "POST",
    headers: { origin, cookie: request.headers.get("cookie") } });
  const original = catalog.one("SELECT sha256 FROM releases WHERE id=?", app).sha256;
  const active = () => catalog.published(app, publisher, original);
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  const pages = [];
  const sessions = new Map();
  let result;
  try {
    async function open(request, independent) {
      const { page, stats } = await previewPage(browser, origin, ["store/release-review.mjs"]);
      pages.push(stats);
      await page.exposeBinding("queue", async ({ frame }, id, op, reason) => {
        assert.equal(frame.url(), origin + "/");
        const draft = sessions.get(id);
        assert.ok(draft);
        const auth = post(request);
        if (op === "read") return (await readRocReviews(auth, host)).find(row => row.id === id);
        if (independent) return decideRocReview(auth, host, id, op, reason);
        if (op === "submit") return draft.submit(auth, id);
        assert.equal(op, "publish");
        result = await draft.publish(auth, id);
        return { id };
      });
      await page.goto(origin + "/");
      return {
        page,
        show: id => page.evaluate(async ({ id, independent }) => {
          window.closeReview?.();
          const { mountReleaseReview } = await import("/release-review.mjs");
          window.closeReview = await mountReleaseReview(document.querySelector("main"), {
            id, signal: new AbortController().signal, reviewer: independent,
            read: target => window.queue(target, "read"),
            act: (target, op, reason) => window.queue(target, op, reason),
          });
        }, { id, independent }),
        button: name => page.getByRole("button", { name, exact: true }),
        state: text => page.getByRole("status").filter({ hasText: text }).waitFor(),
        async decide(id, action, text) {
          await this.show(id);
          await this.button(action).tap();
          await this.state("Explain your decision first.");
          await page.getByRole("textbox", { name: "Decision reason" }).fill(text);
          await this.button(action).tap();
          await this.state(text);
        },
      };
    }
    const author = await open(upload(), false);
    const inspector = await open(reviewer.request, true);
    const stage = async () => {
      const draft = await reviewRocEntry(upload(), host);
      sessions.set(draft.id, draft);
      await author.show(draft.id);
      await author.state("draft");
      const submit = author.button("Submit for checks");
      await submit.evaluate(node => node.click());
      assert.equal((await readRocReviews(post(upload()), host))[0].state, "draft");
      await submit.tap();
      return draft;
    };
    const hosted = await stage();
    await author.state("review required");
    assert.equal(await author.button("Publish package").count(), 0);
    const reason = "Remove <strong>undeployed service</strong>.";
    await inspector.decide(hosted.id, "Reject", reason);
    await author.show(hosted.id);
    await author.state(reason);
    assert.equal(await author.page.locator("strong").count(), 0);
    assert.ok(active());
    host.review = { ...host.review, services: [] };
    const update = await stage();
    assert.notEqual(update.id, hosted.id);
    const row = (await readRocReviews(post(upload()), host))[0];
    if (!row.record.ordinary) {
      // A combined host may sign additional effect declarations.
      await author.state("review required");
      await inspector.decide(update.id, "Approve", "Checked the declared effects.");
      await author.show(update.id);
    }
    await author.state("approved");
    assert.ok(active());
    assert.ok((await author.page.locator("main").innerText()).includes(update.manifest));
    assert.ok(await author.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    const button = author.button("Publish package");
    await button.evaluate(node => node.click());
    assert.ok(active());
    await button.tap();
    await author.state("published");
    assert.ok(!active());
    assert.equal(result.id, app);
    assert.equal(result.manifest, update.manifest);
    assert.deepEqual((await readRocReviews(post(upload()), host)).map(item => item.state), ["published", "rejected"]);
    assert.ok(pages.every(stats => stats.failures === 0 && stats.workers === 0));
    console.log("Release review passed", { ordinary: row.record.ordinary, rejected: 1, published: 1, publicRequests: 0 });
    return result;
  } finally {
    await browser.close();
  }
}
