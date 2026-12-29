// The private reader and the authenticated owner transport are independent.
// Playwright supplies the latter only for this isolated SQLite fixture.
import assert from "node:assert/strict";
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
    ...f.trust, federation, index: lookup => f.bindings.filter(b => b.path === lookup.name),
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
  const active = privateGraphBrowser({ accounts, origin, trust,
    allowOwner: (actor, scope) => f.state.active && scope.binding === anchor.binding });
  const open = (server, actor, pin = null) => server.fetch(request(actor, JSON.stringify({
    method: "open", reference: anchor.namespace, query: rootQuery, pin,
  }))).then(async r => { assert.equal(r.status, 200); return r.json(); });
  assert.equal(reader.ownerScope, undefined);
  assert.equal((await open(reader, alice)).owner, undefined);
  const visitor = await open(active, bob), owner = await open(active, alice);
  assert.equal(visitor.owner, undefined);
  assert.ok(owner.owner.era);
  assert.equal((await open(active, alice, { binding: anchor.binding, target: f.base.id })).owner, undefined);
  assert.equal((await active.fetch(request(alice, JSON.stringify({ method: "commit", view: owner.view })))).status, 403);
  await assert.rejects(active.ownerScope(request(alice), visitor.view));
  await assert.rejects(active.ownerScope(request(bob), owner.view));
  await assert.rejects(active.ownerScope(request(alice, "{}", "https://other.test"), owner.view));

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
  await page.exposeFunction("ownerCall", async (token, operation, args) => {
    const scope = await active.ownerScope(request(alice), token);
    assert.equal(scope.actor, alice);
    assert.equal(scope.binding, anchor.binding);
    assert.equal(scope.target, f.base.id);
    assert.deepEqual(scope.query, rootQuery);
    return f.host(operation, args);
  });
  try {
    await page.goto(origin);
    const opened = await page.evaluate(async ({ namespace, rootQuery, query }) => {
      const { mountGraphBrowser } = await import("./src/graph-browser.mjs");
      const session = window.session = new AbortController();
      const explorer = mountGraphBrowser(document.querySelector("main"), {
        signal: session.signal,
        owner({ view, signal }) {
          const call = (method, value) => { signal.throwIfAborted(); return ownerCall(view, method, value); };
          return {
            query, resolve: (parent, options) => call("resolve", { parent, options }),
            remember: record => call("remember", record), currentChoices: parent => call("currentChoices", parent),
            choices: parent => call("choices", parent),
            replayChoice: (parent, ledger) => call("replayChoice", { parent, ledger }),
            commit: ({ operation, data, output }) => call("commit", { operation, data,
              output: { ...output, bytes: [...output.bytes] } }),
            view: () => { throw Error("owner must never replace the authenticated reader"); },
          };
        },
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
    assert.equal(f.commits.length, 0);
    await click("Publish update");
    await wait("text · public · Personal edit");
    assert.equal(f.commits.length, 1);
    const { data, actor } = f.commits[0].signed.event;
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
    assert.equal(f.commits.length, 1);
    await page.evaluate(() => session.abort());
    assert.equal(await page.getByRole("region", { name: "Revision explorer" }).count(), 0);
    assert.deepEqual(errors, []);
    console.log("PASS private owner mount, independent pin and follow, signed update, rejected synthetic click and withdrawal");
  } finally { await page.close(); }
}
