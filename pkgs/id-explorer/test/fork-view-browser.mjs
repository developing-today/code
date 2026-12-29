// #32464. Chromium loads only the private Explorer modules below. Actual
// SQLite catalog operations and signing run on the trusted side of the
// Playwright bridge. No HTTP route or guest capability is installed.
import assert from "node:assert/strict";
import { readFile, writeFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { descriptor, digest } from "../graph/pack.mjs";
import { forkSelection } from "../src/fork-selection.mjs";
import { GraphForks, verifyFork } from "../src/graph-forks.mjs";
import { mergeRevisions } from "../src/graph-compare.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { rankNamespaces, RANK_SIGNALS } from "../src/namespace-ranking.mjs";
import { NamespaceSignals } from "../src/namespace-signals.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { exerciseOwner } from "./owner-browser-proof.mjs";
import { catalogDb } from "./catalog-db.mjs";

const [alice, bob] = ["a", "b"].map(c => "u-" + c.repeat(64));
const id = n => digest(Uint8Array.of(n));
const short = target => target.split(".").at(-1).slice(0, 10);
const encode = value => JSON.stringify(value, (_, part) => part instanceof Uint8Array ? [...part] : part);
const query = { name: "essay", kind: "text" };

function revision(text, format = "text", classification = "public") {
  const bytes = new TextEncoder().encode(text);
  const file = { kind: "file", format, label: "Field notes", sources: [], size: bytes.length, hash: digest(bytes) };
  return { id: descriptor(file), bytes, file, classification, proof: id(9), document: null };
}

async function fixture(storage) {
  const authority = new NamespaceAuthority(storage), keys = new Map(), roots = new Map();
  for (const actor of [alice, bob]) {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const publicKey = Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex");
    keys.set(actor, { publicKey, secret: pair.privateKey });
    const { genesis, proof } = await authority.primary(actor);
    roots.set(actor, { namespace: genesis.id, era: proof.id });
  }
  const home = (await authority.primary(alice)).claim.event.home;
  const heading = "<img src=x onerror=alert(1)>\n";
  const base = revision(heading + "Before\nMiddle\nOriginal\nEnd\n");
  const left = revision(heading + "Mine\nMiddle\nA\nEnd\n");
  const right = revision(heading + "Yours\nMiddle\nB\nEnd\n");
  const similar = revision(heading + "Similar\nMiddle\nOriginal\nEnd\n");
  const binary = revision("\0opaque", "bytes");
  const hidden = revision("Working notes\n", "text", "private");
  const originals = new Map([base, similar, binary, hidden].map(value => [value.id, value]));
  const known = new Set(originals.keys()), bindings = [], commits = [];
  const state = { preferred: left.id, previews: 0, active: true, rankings: 0 };
  const trust = {
    active: actor => actor === alice && state.active,
    key: actor => keys.get(actor).publicKey, ceiling: () => "private",
    object: target => originals.get(target), canRead: target => known.has(target) && target !== state.hidden,
    authorize: () => id(5), bindings: target => bindings.filter(row => row.target === target),
    merge: mergeRevisions, policy: () => id(6), eligible: () => true, exists: target => known.has(target),
    normalize: raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase() }),
  };
  const forks = new GraphForks(authority, trust), delegates = new NamespaceDelegates(authority, trust);
  const signals = new NamespaceSignals(authority, trust);
  const commit = async (actor, operation, data, output) => {
    const signed = await signControl(keys.get(actor).secret, {
      schema: "id.namespace.control/v1", actor, ...roots.get(actor), operation, data,
      nonce: crypto.randomUUID(), at: Date.now(),
    });
    const result = await forks.commit(signed, output);
    assert.ok(await verifyFork(result, home));
    known.add(data.target);
    return result;
  };
  for (const [actor, child] of [[alice, left], [bob, right]]) {
    await commit(actor, "fork", { target: child.id, base: base.id, parents: [base.id],
      classification: "public", nominated: true }, child);
  }
  await commit(alice, "related", { source: base.id, target: binary.id, classification: "public" });

  async function bind(actor, path, target) {
    const { namespace, era } = roots.get(actor);
    const row = await delegates.commit(await signNamespaceAction(keys.get(actor).secret, {
      schema: "id.namespace.action/v1", namespace, era, actor, owner: actor, grant: null,
      nonce: crypto.randomUUID(), at: Date.now(), operation: "publish", path, version: "1", target,
    }));
    for (const prior of bindings) if (prior.namespace === namespace && prior.path === path) prior.current = false;
    bindings.push({ namespace, path, binding: row.id, version: "1", target, current: true, created: row.receipt.event.timestamp });
  }
  await bind(alice, "draft", left.id);
  await bind(alice, "draft", right.id);
  await bind(alice, query.name, left.id);
  await bind(bob, query.name, right.id);

  trust.rank = async (request, reader, eligible) => {
    state.rankings++;
    const ids = new Set(eligible.map(r => r.signed.event.data.target));
    const rows = [];
    for (const binding of bindings.filter(b => b.current && b.path === request.name && ids.has(b.target))) {
      const facts = await signals.read(binding.namespace, reader);
      rows.push({ ...binding, ...request, era: facts.era, signals: facts, social: { own: state.preferred === binding.target } });
    }
    const values = Object.fromEntries(RANK_SIGNALS.map(k => [k, k === "own" ? 2 : 0]));
    const result = rankNamespaces(request, rows, { weights: { version: id(7), values },
      mode: "live", asOf: Date.now(), admit: row => known.has(row.target) });
    return { ...result, trace: { ...result.trace, policy: trust.policy(reader) } };
  };

  let documents;
  if (process.env.ID_GRAPH_DOCUMENT_FORK === "1") {
    const { documentFork } = await import("../../id/web/dist/graph-fork-fixture.mjs");
    const input = process.env.ID_GRAPH_DOCUMENT_INPUT;
    documents = documentFork(alice, input ? JSON.parse(await readFile(input, "utf8")) : undefined);
    documents.authority = { home, actor: alice, ...roots.get(alice),
      signer: keys.get(alice).publicKey, classification: "private", authorization: id(5) };
    trust.documentMerge = documents.documentMerge;
    trust.documentRevision = documents.documentRevision;
    const { base, left, right } = documents;
    originals.set(base.id, { ...base, proof: id(21) });
    known.add(base.id);
    for (const child of [left, right]) {
      await commit(alice, "fork", { target: child.id, base: base.id, parents: [base.id],
        classification: "private", nominated: false }, child);
    }
  }

  const selection = () => forkSelection(authority, forks, trust, alice, query);
  const journal = selection();
  async function host(operation, value) {
    if (operation === "view") return encode(await forks.view(value, alice));
    if (operation === "decision") {
      const record = await forks.documentDecision(value.target, value.expected, alice);
      if (process.env.ID_GRAPH_DOCUMENT_OUTPUT) {
        await writeFile(process.env.ID_GRAPH_DOCUMENT_OUTPUT,
          JSON.stringify({ record, decision: JSON.stringify(record), authority: documents.authority }), { flag: "wx", mode: 0o600 });
      }
      state.prepared = record.id;
      return record.id;
    }
    if (operation === "similar") return value === base.id ? [similar.id, binary.id] : [];
    if (operation === "preview") {
      state.previews++;
      return encode(await forks.preview(value, alice));
    }
    if (operation === "commit") {
      value.output.bytes = Uint8Array.from(value.output.bytes);
      const result = await commit(alice, value.operation, value.data, value.output);
      commits.push(result);
      return result;
    }
    if (operation === "resolve") return journal.resolve(value.parent, value.options);
    if (operation === "choices") return journal.choices(value);
    if (operation === "replayChoice") return journal.replayChoice(value.parent, value.ledger);
    if (operation === "currentChoices") return journal.currentChoices(value);
    if (operation === "remember") return journal.remember(value);
    throw Error("Unknown host call");
  }
  const sign = event => signControl(keys.get(alice).secret, event);
  return { host, state, bind, trust, documents, base, left, right, similar, binary, hidden, selection, commits, forks, bindings, sign };
}

const storage = catalogDb(process.env.ID_GRAPH_DOCUMENT_CATALOG);
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const f = await fixture(storage);
  const page = await browser.newPage({ viewport: { width: 1160, height: 840 }, hasTouch: true });
  page.setDefaultTimeout(6000);
  const errors = [];
  page.on("pageerror", e => errors.push(String(e)));
  const modules = ["src/graph-browser", "src/graph-fork-view", "src/graph-compare", "src/namespace-registry",
    "src/namespace-state", "src/linked-ids", "graph/pack", "graph/blake3"];
  const files = new Map(await Promise.all(modules.map(async module => ["/" + module + ".mjs",
    await readFile(new URL("../" + module + ".mjs", import.meta.url), "utf8")])));
  await page.route("**/*", route => {
    const { origin, pathname } = new URL(route.request().url());
    if (origin !== "https://explorer.test") return route.abort();
    if (pathname === "/") return route.fulfill({ contentType: "text/html", body:
      '<!doctype html><meta name="viewport" content="width=device-width"><main></main>' });
    if (files.has(pathname)) return route.fulfill({ contentType: "text/javascript", body: files.get(pathname) });
    return route.abort();
  });
  await page.exposeFunction("catalog", f.host);
  await page.goto("https://explorer.test/");
  await page.evaluate(async ({ base, query }) => {
    const { mountForkView } = await import("./src/graph-fork-view.mjs");
    const decode = json => JSON.parse(json, (key, data) => key === "bytes" ? Uint8Array.from(data) : data);
    window.session = new AbortController();
    window.ui = mountForkView(document.querySelector("main"), {
      signal: session.signal, query, view: async id => {
        const view = decode(await catalog("view", id));
        if (window.hold === id) await new Promise(resolve => { window.resume = resolve; });
        return view;
      },
      preview: async input => decode(await catalog("preview", input)),
      commit: ({ operation, data, output }) => catalog("commit", { operation, data, output: { ...output, bytes: [...output.bytes] } }),
      resolve: (parent, options) => catalog("resolve", { parent, options }),
      remember: record => catalog("remember", record), currentChoices: parent => catalog("currentChoices", parent),
      choices: parent => catalog("choices", parent),
      replayChoice: (parent, ledger) => catalog("replayChoice", { parent, ledger }),
      prepareDocument: (target, expected) => catalog("decision", { target, expected }),
      similar: parent => catalog("similar", parent),
    });
    await ui.open(base);
  }, { base: f.base.id, query });
  const button = name => page.getByRole("button", { name, exact: true });
  const click = name => button(name).click();
  const heading = name => page.getByRole("heading", { name, exact: true });
  const wait = text => page.getByText(text, { exact: true }).first().waitFor();
  const open = id => page.evaluate(target => ui.open(target), id);
  const { base, left, right, similar, binary, hidden } = f;
  await heading("Lineage").waitFor();
  assert.equal(await page.locator("img").count(), 0);
  await click("Find similar");
  await wait("80% shared · " + short(similar.id));
  assert.equal(await button("Pin " + short(similar.id)).count(), 0);
  await heading("Related posts").waitFor();
  await click("Compare " + short(binary.id));
  await page.getByText(/^Line comparison unavailable/).waitFor();
  assert.equal(await page.locator(".gf-similarity").count(), 0);
  assert.equal(await page.locator("pre.gf-add").count(), 0);
  await click("Compare " + short(left.id));
  await wait("60% shared lines");
  await page.locator("pre.gf-add").first().waitFor();
  assert.ok((await page.locator("pre.gf-remove").allTextContents()).join("").includes("Before"));
  await click("Open " + short(left.id));
  await page.getByText("Provenance and bindings", { exact: true }).click();
  await wait("Historical · draft @ 1");
  await wait("Current · essay @ 1");
  await wait("Authorization");
  await click("Back");
  await button("Review merge").waitFor();

  f.state.active = false;
  await click("Pin " + short(left.id));
  await page.getByText(/^Action unavailable/).waitFor();
  assert.equal(await button("Open pinned").count(), 0);
  f.state.active = true;
  await click("Pin " + short(left.id));
  await button("Open pinned").waitFor();
  await click("Follow ranked");
  await button("Open ranked").waitFor();
  f.state.preferred = right.id;
  await click("Follow ranked");
  await wait(short(left.id) + " → " + short(right.id));
  const rankings = f.state.rankings;
  const reopened = f.selection();
  const saved = await reopened.choices(base.id);
  assert.deepEqual(saved.map(r => r.target), [left.id, left.id, right.id]);
  assert.deepEqual(saved.map(r => r.rule), ["pin-exact", "float-ranked", "float-ranked"]);
  assert.equal(saved[2].trace.policy, id(6));
  assert.notEqual(saved[1].trace.winner, saved[2].trace.winner);
  assert.deepEqual(await reopened.replay(saved[1].ledger), saved[1]);
  await click("Review decisions");
  const receipts = page.getByRole("region", { name: "Decision history" });
  await receipts.getByLabel("Recent decision").selectOption(saved[1].ledger);
  await click("Replay decision");
  await heading("Recorded ranked choice").waitFor();
  for (const expected of [saved[1].ledger, left.id, saved[1].trace.winner, id(6), id(7), "live"])
    await receipts.getByText(expected, { exact: true }).waitFor();
  await click("Open recorded child");
  await wait(left.id);
  await click("Back");
  await button("Open ranked").waitFor();
  assert.deepEqual(await reopened.choices(base.id), saved);
  assert.equal(f.state.rankings, rankings);
  f.state.active = false;
  await assert.rejects(reopened.replay(saved[1].ledger), /Fork selection unavailable/);
  f.state.active = true;
  await click("Refresh");
  await wait(short(left.id) + " → " + short(right.id));
  await click("Open pinned");
  await wait(left.id);
  await open(base.id);

  // After withdrawal, both former choices remain readable but neither is current.
  await click("Pin " + short(right.id));
  await wait("Saved exact pin · " + short(right.id));
  f.state.hidden = right.id;
  assert.ok(await open(base.id));
  assert.equal(await button("Open pinned").count(), 0);
  assert.equal(await button("Open ranked").count(), 0);
  f.state.hidden = null;
  assert.ok(await open(base.id));
  await click("Pin " + short(left.id));
  await wait("Saved exact pin · " + short(left.id));
  for (let i = 0; i < 32; i++) {
    const { target, rule, trace } = await reopened.resolve(base.id, { query });
    await reopened.remember({ parent: base.id, target, rule, trace });
  }
  const afterFollows = f.state.rankings;
  await click("Review decisions");
  await receipts.getByLabel("Decision ledger ID").waitFor();
  assert.equal(await receipts.locator("option").count(), 32);
  await receipts.getByLabel("Decision ledger ID").fill(saved[0].ledger);
  await click("Replay decision");
  await heading("Recorded pin").waitFor();
  // Visibility can be withdrawn between inspecting the receipt and opening the child.
  f.state.hidden = left.id;
  await click("Open recorded child");
  await wait("Decision unavailable. Reopen the history to try again.");
  assert.equal(await receipts.locator("code").count(), 0);
  assert.equal(await button("Open recorded child").count(), 0);
  f.state.hidden = null;
  await click("Refresh");
  await click("Open pinned");
  await wait(left.id);
  assert.equal(f.state.rankings, afterFollows);
  await open(base.id);
  await click("Open ranked");
  await wait(right.id);
  await open(base.id);
  console.log("PASS current pin survives 32 ranked choices and withdrawn choices do not restore older children");

  await click("Review merge");
  await heading("Three-way merge").waitFor();
  await heading("2 unresolved conflicts").waitFor();
  assert.equal(await button("Publish merge").count(), 0);
  assert.equal(await button("Preview resolved merge").isDisabled(), true);
  for (const expected of ["Base · " + short(base.id), "Left · " + short(left.id), "Right · " + short(right.id)])
    await wait(expected);
  await page.getByLabel("Resolve conflict 1").selectOption("left");
  assert.equal(await button("Preview resolved merge").isDisabled(), true);
  await page.getByLabel("Resolve conflict 2").selectOption("edit");
  await page.getByLabel("Custom text 2").fill("A and B\n");
  await click("Preview resolved merge");
  await heading("Resolved preview").waitFor();
  assert.equal(f.state.previews, 2);
  assert.equal(f.commits.length, 0);
  assert.equal(await page.getByRole("checkbox").isChecked(), false);
  await click("Publish merge");
  await wait("text · public · Personal edit");
  const merged = f.commits[0].signed.event;
  assert.equal(merged.operation, "merge");
  assert.equal(merged.data.base, base.id);
  assert.deepEqual(merged.data.parents, [left.id, right.id]);
  assert.deepEqual(merged.data.resolutions.map(r => r.choice), ["left", "edit"]);
  assert.equal(merged.data.nominated, false);
  const result = await f.forks.view(merged.data.target, alice);
  const text = new TextDecoder().decode(result.object.bytes);
  assert.ok(text.includes("Mine\nMiddle\nA and B\nEnd\n"));
  assert.equal((await f.forks.view(left.id, alice)).bindings.length, 2);
  assert.equal(f.bindings.length, 4);
  await page.getByText("Provenance and bindings", { exact: true }).click();
  await wait("Merge proof");
  assert.equal(await page.locator("img").count(), 0);

  await page.setViewportSize({ width: 360, height: 760 });
  await button("Create update").tap();
  const textInput = page.getByLabel("Revision text");
  await textInput.fill("An explicitly nominated edit\n");
  await click("Review update");
  await button("Publish update").waitFor();
  await textInput.fill("Revised after the preview\n");
  assert.equal(await button("Publish update").count(), 0);
  await click("Review update");
  await page.getByRole("checkbox", { name: "Nominate as a public candidate" }).check();
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await button("Publish update").tap();
  await wait("text · public · Public candidate");
  assert.equal(f.commits[1].signed.event.data.nominated, true);
  assert.equal(f.commits[1].signed.event.data.base, merged.data.target);
  await open(hidden.id);
  await click("Create fork");
  await textInput.fill("Still private\n");
  await click("Review fork");
  assert.equal(await page.getByRole("checkbox").isDisabled(), true);
  await click("Publish fork");
  await wait("text · private · Personal edit");
  assert.equal(f.commits[2].signed.event.data.classification, "private");
  assert.equal(f.commits[2].signed.event.data.nominated, false);

  // The same original bytes reached through different parents or
  // operations must retain three distinct signed histories.
  const restored = new Set([base.id]);
  for (const [parent, operation] of [[left.id, "update"], [right.id, "update"], [left.id, "fork"]]) {
    assert.ok(await open(parent));
    await click("Create " + operation);
    await textInput.fill(new TextDecoder().decode(base.bytes));
    await click("Review " + operation);
    const input = graphRecord({ schema: "id.fork.edit/v1", parent, operation }).id;
    const target = descriptor({ ...base.file, sources: [input] });
    await wait(target);
    await click("Publish " + operation);
    await wait("text · public · Personal edit");
    const revision = await f.forks.view(target, alice);
    assert.equal(revision.revision.signed.event.operation, operation);
    assert.deepEqual(revision.parents, [parent]);
    assert.deepEqual(revision.object.bytes, base.bytes);
    assert.equal(revision.bindings.length, 0);
    restored.add(target);
  }
  assert.equal(restored.size, 4);
  const ancestor = await f.forks.view(base.id, alice);
  assert.equal(ancestor.revision, null);
  assert.deepEqual(ancestor.object.file, base.file);
  assert.deepEqual(ancestor.object.bytes, base.bytes);
  assert.equal(f.bindings.length, 4);
  console.log("PASS reverts and convergent edits keep their own signed parents and leave the ancestor untouched");

  // An update on each fork should be selectable without turning
  // the sibling, earlier merge or a related post into a new base.
  async function advance(parent, text) {
    const child = revision(text);
    await f.host("commit", { operation: "update", data: {
      target: child.id, base: parent, parents: [parent], classification: "public", nominated: false,
    }, output: { file: child.file, bytes: [...child.bytes] } });
    return child.id;
  }
  const original = new TextDecoder().decode(base.bytes);
  const a = await advance(left.id, original.replace("Before", "Edited left"));
  const b = await advance(right.id, original.replace("Original", "Edited right"));
  const choose = async (side, target) => {
    await click("Advance " + side.toLowerCase());
    await page.getByLabel(side + " revision").selectOption(target);
  };
  const review = async () => {
    await choose("Left", a);
    await choose("Right", b);
    assert.equal(await button("Pin " + short(a)).count(), 0);
    await click("Review merge");
    await heading("Resolved preview").waitFor();
    for (const expected of ["Base · " + short(base.id), "Left · " + short(a), "Right · " + short(b)])
      await wait(expected);
  };
  await open(base.id);
  await review();
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await click("Undo left");
  await button("Undo left").waitFor({ state: "detached" });
  assert.equal(await button("Publish merge").count(), 0);
  assert.equal(await page.getByLabel("Left revision").inputValue(), left.id);
  assert.equal(await page.getByLabel("Right revision").inputValue(), b);
  await click("Undo right");
  await button("Undo right").waitFor({ state: "detached" });
  assert.equal(await page.getByLabel("Right revision").inputValue(), right.id);
  await review();
  const count = f.commits.length;
  f.state.hidden = left.id;
  await click("Publish merge");
  await button("Reload branches").waitFor();
  assert.equal(f.commits.length, count);
  assert.equal(await page.locator("pre, select").count(), 0);
  assert.equal(await button("Publish merge").count(), 0);
  f.state.hidden = null;
  await click("Reload branches");
  await review();
  await click("Publish merge");
  await wait("text · public · Personal edit");
  const joined = f.commits.at(-1).signed.event.data;
  assert.equal(joined.base, base.id);
  assert.deepEqual(joined.parents, [a, b]);
  assert.equal(new TextDecoder().decode((await f.forks.view(joined.target, alice)).object.bytes),
    original.replace("Before", "Edited left").replace("Original", "Edited right"));

  const chain = [a];
  for (let depth = 3; depth <= 8; depth++)
    chain.push(await advance(chain.at(-1), "Depth " + depth + "\n"));
  await open(base.id);
  for (const tip of chain) await choose("Left", tip);
  await wait("Depth limit reached");
  assert.equal(await button("Advance left").count(), 0);
  assert.equal(await button("Undo left").count(), 1);
  await click("Undo left");
  await button("Advance left").waitFor();
  assert.equal(await page.getByLabel("Left revision").inputValue(), chain.at(-2));

  // A delayed selection must not repaint the newer revision or clear
  // its controls after a navigation.
  await open(base.id);
  await page.evaluate(id => { window.hold = id; }, left.id);
  await click("Advance left");
  await page.waitForFunction(() => typeof window.resume === "function");
  assert.ok(await open(similar.id));
  await page.evaluate(() => {
    delete window.hold;
    window.resume();
    return new Promise(requestAnimationFrame);
  });
  await wait(similar.id);
  assert.equal(await button("Undo left").count(), 0);
  assert.equal(await button("Reload branches").count(), 0);
  console.log("PASS scoped descendant merge, independent undo, depth bound, stale navigation and access withdrawal");

  await open(binary.id);
  assert.equal(await button("Create update").count(), 0);
  await wait("Preview unavailable for this format or size.");
  assert.equal(await open(id(99)), false);
  await wait("Revision unavailable for this reader.");
  if (f.documents) {
    const { base, left, right } = f.documents;
    await open(base.id);
    assert.equal(await button("Create update").count(), 0);
    await click("Review merge");
    await heading("Document steps").waitFor();
    await heading("1 unresolved conflict").waitFor();
    assert.equal(await page.getByText("replace · base range [3, 8)", { exact: true }).count(), 2);
    await wait("brown");
    const choice = page.getByLabel("Resolve conflict 1");
    assert.deepEqual(await choice.locator("option").allTextContents(), ["Choose a resolution", "Keep left", "Keep right"]);
    assert.equal(await button("Publish merge").count(), 0);
    await choice.selectOption("left");
    await click("Preview resolved merge");
    await heading("Resolved preview").waitFor();
    assert.equal(await page.getByRole("checkbox").isDisabled(), true);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await button("Publish merge").tap();
    await wait("Document · private · Personal edit");
    const record = f.commits.at(-1);
    assert.equal(record.evidence.document, base.document);
    assert.deepEqual(record.signed.event.data.parents, [left.id, right.id]);
    assert.equal(record.signed.event.data.resolutions[0].choice, "left");
    const saved = await f.forks.view(record.signed.event.data.target, alice);
    assert.deepEqual(saved.parents, [left.id, right.id]);
    const pm = JSON.parse(new TextDecoder().decode(saved.object.bytes));
    assert.equal(pm.content[0].content[0].text, "a blue cat!");
    const prepare = button("Prepare signed decision");
    await prepare.evaluate(node => node.click());
    assert.equal(f.state.prepared, undefined);
    await prepare.tap();
    await heading("Decision ready for owner review").waitFor();
    assert.equal(f.state.prepared, record.id);
    const decision = () => f.forks.documentDecision(saved.object.id, record.id, alice);
    await assert.rejects(f.forks.documentDecision(saved.object.id, record.id, bob));
    await assert.rejects(f.forks.documentDecision(saved.object.id, id(88), alice));
    f.state.active = false;
    await assert.rejects(decision());
    f.state.active = true;
    assert.deepEqual(await decision(), record);
    f.documents.revoke();
    await assert.rejects(decision());
    await assert.rejects(f.forks.preview({ base: base.id, left: left.id, right: right.id }, alice));
    console.log("PASS signed private document fork, explicit step choice and independent edit");
  }
  if (!f.documents) {
    const { intakeFor } = await import("./takedown-accounts.mjs");
    const binding = f.bindings.find(b => b.target === left.id && b.current);
    const report = await intakeFor({ db: storage, query: binding });
    const bytes = await report(left.file.hash);
    const rule = await report(binding.binding, "binding");
    const name = await report(digest(new TextEncoder().encode(query.name)), "name");
    const show = () => page.getByText("Provenance and bindings", { exact: true }).click();
    await open(left.id);
    await show();
    for (const scope of ["object", "binding", "name"]) await wait(scope + " · under takedown review · abusive-content");
    const marks = page.locator(".gf-review");
    assert.equal(await marks.count(), 3);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.equal((await page.locator("main").textContent()).includes("Private report"), false);
    f.state.preferred = left.id;
    const follow = () => f.forks.resolve(base.id, alice, { query });
    assert.equal((await follow()).target, left.id);
    await rule.suspend();
    await click("Refresh");
    await show();
    await wait("binding · suspended · abusive-content");
    assert.equal((await follow()).target, right.id);
    assert.equal((await f.forks.resolve(base.id, alice, { pin: left.id })).target, left.id);
    await name.suspend();
    await rule.clear();
    assert.equal((await follow()).target, right.id);
    await name.clear();
    assert.equal((await follow()).target, left.id);
    await bytes.suspend();
    await click("Refresh");
    await wait("Revision unavailable for this reader.");
    assert.equal(await marks.count(), 0);
    assert.equal(await f.forks.view(left.id, alice), null);
    assert.equal(await f.forks.resolve(base.id, alice, { pin: left.id }), null);
    assert.equal((await follow()).target, right.id);
    const renamed = { ...left.file, label: "Another title" };
    const republish = () => f.host("commit", { operation: "fork", data: {
      target: descriptor(renamed), base: base.id, parents: [base.id], classification: "public", nominated: true,
    }, output: { file: renamed, bytes: [...left.bytes] } });
    await assert.rejects(republish());
    await bytes.clear();
    await republish();
    assert.ok(await open(left.id));
    await show();
    assert.equal(await marks.count(), 0);
    assert.equal((await follow()).target, left.id);
    console.log("PASS current signed object and binding review, scoped withdrawal, exact pin and restoration");
  }
  await page.evaluate(() => session.abort());
  assert.equal(await page.getByRole("region", { name: "Revision explorer" }).count(), 0);
  if (!f.documents) {
    const privateStore = catalogDb();
    try {
      await exerciseOwner(browser, files, privateStore, await fixture(privateStore), { alice, bob, query });
    } finally { privateStore.close(); }
  }
  assert.deepEqual(errors, []);
  console.log("PASS signed siblings, provenance, binding history, similarity vs links, binary diff refusal, pin vs changing rank, signed journal replay, two conflicts, private fork and nominated update");
} finally {
  await browser.close();
  storage.close();
}
