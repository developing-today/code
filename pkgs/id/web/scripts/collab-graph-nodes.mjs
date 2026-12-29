// Opt-in #34280 proof. Each runner owns one Chromium process, one native
// replica and one fresh editor key. Exchange only the public introductions
// over a trusted channel. Browser grants never leave their owning process.
import assert from "node:assert/strict";
import { createPrivateKey, createPublicKey, randomBytes, sign } from "node:crypto";
import { mkdir, readFile, unlink, writeFile } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import { graphFixture, helper } from "./collab-graph-fixture.mjs";

const [op, role, introduction, ...extra] = process.argv.slice(2);
const host = role === "host";
const privateWorker = process.env.ID_GRAPH_HOSTED === "1";
const dir = process.env.ID_GRAPH_NODE_DIR;
if (!dir || !isAbsolute(dir) || (!host && role !== "guest") || extra.length ||
    !(op === "prepare" && !introduction || op === "run" && introduction)) {
  throw Error("Set an absolute ID_GRAPH_NODE_DIR and pass prepare host|guest or run host|guest PEER_INTRODUCTION");
}
const state = join(dir, "identity");
const key = seed => createPrivateKey({
  key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]),
  type: "pkcs8", format: "der",
});
const pub = seed => createPublicKey(key(seed)).export({ type: "spki", format: "der" }).subarray(-32).toString("hex");
const fixture = await graphFixture();

async function prepare() {
  await mkdir(dir, { mode: 0o700 });
  const signer = randomBytes(32);
  const authority = host && randomBytes(32);
  const summary = { role, member: pub(signer) };
  if (host) {
    summary.host = pub(authority);
    summary.session = fixture.opening.session;
    summary.proof = sign(null, Buffer.from(JSON.stringify(fixture.saved)), key(authority)).toString("hex");
  }
  // Store only on this throwaway machine. Never put seeds, browser URLs
  // or a bearer capability in an introduction, a command or the console.
  await writeFile(state, JSON.stringify({ summary, signer: [...signer],
    authority: host ? [...authority] : null }), { mode: 0o600, flag: "wx" });
  console.log("INTRO " + Buffer.from(JSON.stringify(summary)).toString("base64url"));
}

async function run() {
  assert.ok(introduction.length < 1024 && /^[A-Za-z0-9_-]+$/.test(introduction));
  const remote = JSON.parse(Buffer.from(introduction, "base64url"));
  const { summary, signer, authority } = JSON.parse(await readFile(state, "utf8"));
  await unlink(state);
  const anchor = host ? summary : remote;
  const isKey = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
  assert.ok(summary.role === role && remote.role === (host ? "guest" : "host") &&
    [summary.member, remote.member, anchor.host].every(isKey) &&
    new Set([summary.member, remote.member, anchor.host]).size === 3 &&
    /^[0-9a-f-]{36}$/.test(anchor.session) && /^[0-9a-f]{128}$/.test(anchor.proof),
    "invalid public introduction");
  const { chromium, edit, mount, observe, surface, wait } = await import("./collab-graph-surface.mjs");
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined,
    args: ["--no-proxy-server", "--disable-background-networking"] });
  const errors = [];
  const { http, origin } = await surface(errors);
  const native = helper(process.env.ID_GRAPH_AUTHORITY, ["--relay-proof"]);
  let complete = false, hosted;
  const stage = async sync => {
    const result = await native.request({ sync });
    assert.equal(result.stage, sync);
    console.log("barrier", role, sync);
  };
  try {
    const sender = host ? 0 : 1;
    const { saved, pm } = fixture;
    const opening = { ...fixture.opening, host: anchor.host, session: anchor.session };
    const init = await native.request({ action: "init", saved, pm, opening, authority: fixture.authority,
      origin, peer: true, distinct: { signer, authority, remote: [...Buffer.from(remote.member, "hex")],
        host: [...Buffer.from(anchor.host, "hex")] } });
    assert.deepEqual(init.opening, opening);
    assert.equal(init.authors[sender], summary.member);
    if (privateWorker) {
      const { hostedReplica } = await import("../../hosted-worker/smoke/graph-session.mjs");
      const roster = host ? [summary.member, remote.member] : [remote.member, summary.member];
      assert.deepEqual(init.authors, roster);
      hosted = await hostedReplica(origin, roster);
    }
    const page = await browser.newPage();
    const starts = [], missed = [];
    page.setDefaultTimeout(45_000);
    observe(page, starts, missed, errors);
    await page.exposeFunction("connectReplica", async () => {
      const pair = await native.request({ action: "connect", sender });
      return hosted ? hosted.issue(sender, pair) : pair;
    });
    await page.exposeFunction("signFrame", frame => native.request({ action: "sign", sender, frame }));
    await page.exposeFunction("verifyFrame", (batch, frame, header) =>
      native.request({ action: "verify", sender, batch, frame, header }));
    await page.goto(origin);
    await page.waitForFunction(() => typeof window.openIdGraph === "function");
    if (!host) await stage(0);
    await page.evaluate(mount, { saved, pm, opening, proof: anchor.proof, author: summary.member });
    await wait(page, 0);
    if (host) await stage(0);
    else await edit(page, "a");
    await wait(page, 1);
    if (!host) {
      if (hosted) await hosted.suspend(sender);
      else await page.evaluate(() => window.client.disconnect());
      await wait(page, 1, "Offline");
      await edit(page, "!");
      await wait(page, 1, "Offline · Unsynced");
    }
    await stage(1);
    if (host) {
      await edit(page, "b");
      await wait(page, 2);
      await edit(page, "c");
      await wait(page, 3);
    }
    await stage(2);
    if (!host) {
      await hosted?.resume(sender);
      await page.getByRole("button", { name: "Rejoin" }).click();
    }
    await wait(page, 4);
    const final = await page.evaluate(() => ({ ...window.client.read(), text: window.original.textContent }));
    assert.equal(final.text, "draftabc!");
    assert.equal(final.pm.content[0].content[0].text, final.text);
    assert.deepEqual(starts, host ? [[0, 0]] : [[0, 0], [1, 3]]);
    assert.deepEqual(missed, host ? [] : [1, 2]);
    const upgrades = await hosted?.checkNode(sender, starts.length);
    await stage(3);
    if (!host) await wait(page, 4, "Offline");
    const reopened = await native.request({ action: "restart" });
    await wait(page, 4, "Offline");
    assert.deepEqual(reopened.pm, final.pm);
    assert.deepEqual(reopened.through, final.through);
    assert.equal(reopened.version, final.version);
    await page.evaluate(() => window.withdraw());
    assert.equal(await page.locator("main").textContent(), "");
    assert.deepEqual(errors, []);
    complete = true;
    console.log(JSON.stringify({ role, carrier: "owned-relay", starts, missed, version: final.version,
      head: final.through.operation, replayed: true, revoked: true,
      upgrades, registryWithdrawal: hosted ? !host : undefined }));
  } finally {
    await browser.close();
    await hosted?.close();
    http.closeAllConnections();
    http.close();
    await native.close().catch(e => { if (complete) throw e; });
  }
}

if (op === "prepare") await prepare();
else await run();
