// Real service-compiled Checklist in Chromium. The player is a separate
// account, has no membership and never sees the publisher's session.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { shareRocEntry } from "../scripts/roc-submission.mjs";
import { previewPage } from "./roc-author-browser.mjs";
import { setup } from "./roc-submission-fixture.mjs";
import { signIn } from "./roc-supervisor-connected.mjs";

export async function verifyGroupPreview({ entry, key, runner, service }) {
  const cleanup = [];
  const f = await setup({ after: fn => cleanup.push(fn) }, { first: true, group: true });
  const { accounts, host, publisher, draft, catalog, ledger, actor } = f;
  const { origin } = host;
  const { reader, request } = await signIn(accounts);
  const post = () => new Request(origin, { method: "POST",
    headers: { origin, cookie: request.headers.get("cookie") } });
  const publicKey = Array.from(new Uint8Array(await crypto.subtle.exportKey("raw", key)));
  host.profile = service(draft.id, publisher);
  delete host.profile.archive;
  host.profile.authorizeEntry = grant => {
    assert.equal(grant.actor, actor.id);
    assert.equal(grant.id, entry.source);
    assert.deepEqual(grant.file, entry.file);
    return entry.decision;
  };
  let browser;
  try {
    assert.deepEqual(catalog.rows("SELECT * FROM publishers WHERE member=?", reader), []);
    const invitation = await shareRocEntry(f.upload({}, entry.bytes), host, runner, reader);
    const info = await invitation.describe(post());
    assert.equal(info.group, ledger.account);
    assert.equal(info.trusted, false);
    await assert.rejects(invitation.read(post()));
    browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
    const { page, stats } = await previewPage(browser, origin);
    let reads = 0, accepted = 0;
    await page.exposeBinding("privateHost", async ({ frame }, op, id) => {
      assert.equal(frame.url(), origin + "/");
      if (op === "read") {
        const packet = await invitation.read(post());
        ++reads;
        return { bytes: Buffer.from(packet.bytes).toString("base64"), record: packet.record,
          signature: Array.from(packet.signature) };
      }
      assert.ok(["describe", "trust", "revoke", "current"].includes(op));
      if (op === "trust") ++accepted;
      return invitation[op](post(), id);
    });
    await page.goto(origin + "/");
    await page.evaluate(async ({ reader, publicKey }) => {
      const { mountGroupPreview } = await import("/author-preview.mjs");
      const authority = await crypto.subtle.importKey("raw", new Uint8Array(publicKey), "Ed25519", false, ["verify"]);
      const invitation = {
        describe: () => window.privateHost("describe"), current: () => window.privateHost("current"),
        trust: id => window.privateHost("trust", id), revoke: id => window.privateHost("revoke", id),
        async read() {
          const packet = await window.privateHost("read");
          const bytes = Uint8Array.from(atob(packet.bytes), ch => ch.charCodeAt(0));
          return { bytes, signature: new Uint8Array(packet.signature), record: packet.record };
        },
      };
      await mountGroupPreview(document.querySelector("main"), {
        invitation, authority, reader, signal: new AbortController().signal, budget: { source: "test-group", timeMs: 10000 },
      });
    }, { reader, publicKey });
    const main = page.locator("main");
    assert.ok((await main.innerText()).includes(info.group));
    assert.ok((await main.innerText()).includes(info.build));
    const button = name => page.getByRole("button", { name, exact: true });
    const trust = button("Trust this group for this draft");
    await trust.evaluate(el => el.click());
    assert.equal(accepted + reads + stats.workers, 0);
    await trust.tap();
    await button("Start app").tap();
    await page.getByText("Ready", { exact: true }).waitFor();
    assert.equal(accepted, 1);
    assert.equal(reads, 1);
    await page.getByRole("textbox", { name: "App command" }).fill("add one Milk");
    await button("Send command").tap();
    await page.getByText("Ready", { exact: true }).waitFor();
    assert.match(await main.locator("pre").textContent(), /Milk/);
    await button("Revoke preview trust").tap();
    await page.getByText("Trust revoked.").waitFor();
    assert.doesNotMatch(await main.innerText(), /Milk/);
    assert.equal(await invitation.current(post()), false);
    await assert.rejects(invitation.read(post()));
    assert.equal(ledger.report().rate.uploads, 1);
    assert.equal(catalog.one("SELECT count(*) AS n FROM releases").n, 0);
    assert.equal(catalog.one("SELECT count(*) AS n FROM release_history").n, 0);
    assert.equal(catalog.one("SELECT count(*) AS n FROM namespace_actions WHERE path IS NOT NULL").n, 0);
    assert.deepEqual(stats, { workers: 2, failures: 0 });
    console.log("Group preview passed", { workers: stats.workers, accepted, reads, revoked: true, publications: 0 });
  } finally {
    await browser?.close();
    for (const close of cleanup) close();
  }
}
