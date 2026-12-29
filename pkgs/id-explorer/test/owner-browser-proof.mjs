// The private reader and the authenticated owner transport are independent.
// Playwright supplies the latter only for this isolated SQLite fixture.
import assert from "node:assert/strict";
import { descriptor, digest } from "../graph/pack.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { NamespaceFederation } from "../src/namespace-federation.mjs";
import { privateGraphBrowser } from "../src/private-graph-browser.mjs";

export async function exerciseOwner(browser, files, storage, f, { alice, bob, query }) {
  const origin = "https://explorer.test", url = origin + "/private/graph-browser";
  const accounts = new PublisherAccounts(storage), authority = accounts.namespaces;
  const federation = new NamespaceFederation(authority, {
    normalize: f.trust.normalize, pin: () => false,
    registry: { recognize: () => assert.fail("local only"), current: () => false },
  });
  await f.bind(alice, "root", f.base.id);
  const anchor = f.bindings.at(-1), rootQuery = { name: "root", kind: "text" };
  const trust = {
    ...f.trust, federation,
    canRead: target => f.trust.canRead(target) || authority.sql(
      "SELECT 1 FROM graph_forks WHERE target=? AND operation='update' AND actor=?", target, alice).length === 1,
    index: lookup => f.bindings.filter(b => b.path === lookup.name),
    evidence: scope => scope.id === f.base.id && scope.binding === anchor.binding ? {
      ...scope, status: "verified", retained: true, complete: true, classification: "public",
      expires: Date.now() + 60000, authority: f.base.proof, provenance: f.base.proof, custody: f.base.proof,
      verifier: f.base.proof, file: f.base.file, bytes: f.base.bytes, executable: false, kind: "text",
      signature: null, dependencies: [], dynamic: [], effects: [],
    } : null,
  };
  const cookies = new Map();
  function request(actor, body = "{}", site = origin) {
    return new Request(url, { method: "POST", body, headers: {
      origin: site, cookie: cookies.get(actor), "content-type": "application/json",
    } });
  }
  for (const actor of [alice, bob]) {
    cookies.set(actor, "__Host-launchpad=" + crypto.randomUUID().replaceAll("-", "").repeat(2));
    authority.sql("INSERT INTO web_sessions VALUES(?,?,?)", await accounts.session(request(actor)), actor, Date.now() + 60000);
  }
  const reader = privateGraphBrowser({ accounts, origin, trust });
  const writes = () => authority.sql("SELECT record FROM graph_forks WHERE operation='update'")
    .map(row => JSON.parse(row.record));
  let approved = true, signatures = 0, signing = "normal";
  const active = privateGraphBrowser({ accounts, origin, trust,
    allowOwner: (actor, scope) => f.state.active && scope.binding === anchor.binding,
    ownerActions: {
      query: () => query,
      authorize(scope, operation, value) {
        assert.equal(scope.actor, alice);
        assert.equal(scope.binding, anchor.binding);
        assert.equal(scope.target, f.base.id);
        assert.deepEqual(scope.query, rootQuery);
        return approved && (operation !== "commit" ||
          (value.operation === "update" && value.data.classification === "public" && !value.data.nominated));
      },
      async sign(scope, event) {
        signatures++;
        const signed = await f.sign(signing === "replace" ? { ...event, operation: "fork" } : event);
        if (signing === "withdraw") approved = false;
        return signed;
      },
    } });
  const open = (server, actor, pin = null) => server.fetch(request(actor, JSON.stringify({
    method: "open", reference: anchor.namespace, query: rootQuery, pin,
  }))).then(async r => { assert.equal(r.status, 200); return r.json(); });
  assert.equal(reader.ownerScope, undefined);
  assert.equal(reader.ownerAction, undefined);
  assert.equal((await open(reader, alice)).owner, undefined);
  const visitor = await open(active, bob), owner = await open(active, alice);
  assert.equal(visitor.owner, undefined);
  assert.ok(owner.owner.era);
  assert.equal((await open(active, alice, { binding: anchor.binding, target: f.base.id })).owner, undefined);
  assert.equal((await active.fetch(request(alice, JSON.stringify({ method: "commit", view: owner.view })))).status, 403);
  await assert.rejects(active.ownerScope(request(alice), visitor.view));
  await assert.rejects(active.ownerScope(request(bob), owner.view));
  await assert.rejects(active.ownerScope(request(alice, "{}", "https://other.test"), owner.view));

  const invoke = (packet, actor = alice, site = origin) =>
    active.ownerAction(request(actor, JSON.stringify(packet), site));
  const packet = { view: owner.view, operation: "currentChoices", value: f.base.id };
  const denied = promise => assert.rejects(promise, /revision-unavailable/);
  await denied(invoke(packet, bob));
  await denied(invoke(packet, alice, "https://other.test"));
  await denied(invoke({ ...packet, actor: bob }));
  await denied(invoke({ ...packet, value: f.left.id })); // not disclosed by a read yet
  for (const operation of ["replay", "sign", "constructor", "view"])
    await denied(invoke({ ...packet, operation }));
  approved = false;
  await denied(invoke(packet));
  approved = true;
  const bytes = new TextEncoder().encode("Unpublished edit");
  const file = { ...f.base.file, hash: digest(bytes), size: bytes.length };
  const output = { id: descriptor(file), file, bytes: [...bytes] };
  const data = { base: f.base.id, parents: [f.base.id], classification: "public", nominated: false, target: output.id };
  const publish = value => invoke({ ...packet, operation: "commit", value: { operation: "update", data, output, ...value } });
  await denied(publish({ actor: bob }));
  await denied(publish({ data: { ...data, nominated: true } }));
  await denied(publish({ output: { ...output, bytes: [256] } }));
  await denied(publish({ output: { ...output, bytes: [1] } }));
  await denied(publish({ data: { ...data, target: f.similar.id },
    output: { id: f.similar.id, file: f.similar.file, bytes: [...f.similar.bytes] } }));
  assert.equal(signatures, 0);
  signing = "replace";
  await denied(publish({}));
  signing = "withdraw";
  await denied(publish({}));
  assert.equal(signatures, 2);
  assert.equal(writes().length, 0);
  approved = true;
  signing = "normal";

  // Revoke approval during receipt creation, after the signer has returned.
  const attest = authority.attestAction.bind(authority);
  authority.attestAction = async (...args) => {
    const receipt = await attest(...args);
    approved = false;
    return receipt;
  };
  await denied(publish({}));
  assert.equal(approved, false);
  assert.equal(writes().length, 0);
  authority.attestAction = attest;
  approved = true;
  const rootRead = await active.fetch(request(alice, JSON.stringify({ method: "read", view: owner.view, id: f.base.id })));
  assert.equal(rootRead.status, 200);
  const plan = await invoke({ ...packet, operation: "preview", value: {
    base: f.base.id, left: f.left.id, right: f.right.id, resolutions: [],
  } });
  assert.equal(plan.conflicts.length, 2);
  assert.equal(plan.output, null);

  const page = await browser.newPage(), errors = [];
  page.setDefaultTimeout(10000);
  page.on("pageerror", error => errors.push(String(error)));
  await page.route("**/*", async route => {
    const req = route.request();
    if (req.url() === url) {
      const response = await active.fetch(request(alice, req.postData()));
      return route.fulfill({ status: response.status, headers: Object.fromEntries(response.headers),
        body: Buffer.from(await response.arrayBuffer()) });
    }
    const { origin: site, pathname } = new URL(req.url());
    if (site !== origin) return route.abort();
    if (pathname === "/") return route.fulfill({ contentType: "text/html", body: "<!doctype html><main></main>" });
    if (files.has(pathname)) return route.fulfill({ contentType: "text/javascript", body: files.get(pathname) });
    return route.abort();
  });
  await page.exposeFunction("ownerCall", packet => invoke(packet));
  try {
    await page.goto(origin);
    const opened = await page.evaluate(async ({ namespace, rootQuery, query }) => {
      const { mountGraphBrowser, privateOwnerBridge } = await import("./src/graph-browser.mjs");
      const session = window.session = new AbortController();
      const explorer = mountGraphBrowser(document.querySelector("main"), {
        signal: session.signal,
        owner: privateOwnerBridge({ query, publish: true, call: packet => ownerCall(packet) }),
      });
      return explorer.open(namespace, rootQuery);
    }, { namespace: anchor.namespace, rootQuery, query });
    assert.equal(opened, true);
    const button = name => page.getByRole("button", { name, exact: true });
    const click = name => button(name).click();
    const wait = text => page.getByText(text, { exact: true }).first().waitFor();
    await wait("Owner review");
    await click("Pin " + f.left.id.split(".").at(-1).slice(0, 10));
    await button("Open pinned").waitFor();
    f.state.preferred = f.right.id;
    await click("Follow ranked");
    await button("Open ranked").waitFor();
    const choices = await f.selection().currentChoices(f.base.id);
    assert.equal(choices.pin.target, f.left.id);
    assert.equal(choices.ranked.target, f.right.id);
    const rankings = f.state.rankings;
    await click("Review decisions");
    await page.getByLabel("Recent decision").selectOption(choices.pin.ledger);
    await click("Replay decision");
    await wait("Recorded pin");
    await click("Open recorded child");
    await button("Back").waitFor();
    await click("Back");
    await button("Open ranked").waitFor();
    assert.deepEqual(await f.selection().currentChoices(f.base.id), choices);
    assert.equal(f.state.rankings, rankings);
    async function review(text) {
      await click("Create update");
      await page.getByLabel("Revision text").fill(text);
      await click("Review update");
      await button("Publish update").waitFor();
    }
    await review("Owner update\n");
    await button("Publish update").evaluate(node => node.click());
    assert.equal(writes().length, 0);
    await click("Publish update");
    await wait("text · public · Personal edit");
    assert.equal(writes().length, 1);
    const { data, actor } = writes()[0].signed.event;
    assert.equal(actor, alice);
    assert.equal(data.nominated, false);
    assert.deepEqual(data.parents, [f.base.id]);
    assert.equal(anchor.current, true);
    assert.equal(anchor.target, f.base.id);
    await review("After permission withdrawal\n");
    f.state.active = false;
    await click("Publish update");
    await wait("Revision unavailable. Check the name and your access, then reopen it.");
    await assert.rejects(active.ownerScope(request(alice), owner.view));
    assert.equal(writes().length, 1);
    await page.evaluate(() => session.abort());
    assert.equal(await page.getByRole("region", { name: "Revision explorer" }).count(), 0);
    assert.deepEqual(errors, []);
    console.log("PASS private owner mount, independent pin and follow, signed update, rejected synthetic click and withdrawal");
  } finally { await page.close(); }
}
