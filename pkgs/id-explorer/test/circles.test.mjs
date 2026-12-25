// Exercise the actual Launchpad Worker and isolated local Durable Object,
// D1 and R2 bindings. There are no special authentication paths for tests.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";
import { build } from "esbuild";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const origin = "https://id.test";
const api = origin + "/try/community/circles";

async function worker(t) {
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"], format: "esm", bundle: true,
    write: false, external: ["cloudflare:*", "node:*"],
  });
  const options = {
    cf: {},
    workers: [{
      name: "launchpad",
      modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
      compatibilityDate: "2026-10-01",
      compatibilityFlags: ["nodejs_compat"],
      durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
      d1Databases: { GRAPH: "graph-test" }, r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
    }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  return mf;
}

async function signIn(mf) {
  const auth = body => mf.dispatchFetch(origin + "/try/store/auth", {
    method: "POST", body: JSON.stringify(body), headers: { origin, "content-type": "application/json" },
  });
  const { ticket, options } = await (await auth({ op: "key" })).json();
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const id = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
  const signature = Buffer.from(await crypto.subtle.sign(
    "Ed25519", keys.privateKey, Buffer.from(options.challenge),
  )).toString("hex");
  const session = await auth({ op: "finish", ticket, response: { id, signature } });
  assert.equal(session.status, 200);
  return { actor: "u-" + id, cookie: session.headers.get("set-cookie").split(";")[0] };
}

function client(mf) {
  return async function call(account, data = "", status = 200, extra = {}) {
    const headers = { cookie: account?.cookie ?? "", ...extra };
    const result = typeof data === "string"
      ? await mf.dispatchFetch(api + data, { headers })
      : await mf.dispatchFetch(api, { method: "POST", body: JSON.stringify({ viewer: account?.actor, ...data }),
        headers: { origin, "content-type": "application/json", ...headers } });
    assert.equal(result.headers.get("access-control-allow-origin"), null);
    assert.match(result.headers.get("cache-control"), /no-store/);
    const body = await result.json();
    assert.equal(result.status, status, JSON.stringify(body));
    if (status >= 400) assert.deepEqual(Object.keys(body), ["error"]);
    return body;
  };
}

test("Circles authorizes membership at each operation and keeps history outside the public graph", async t => {
  const mf = await worker(t), call = client(mf);

  // Oracle: only the active session at the right origin can act as a viewer.
  const owner = await signIn(mf), friend = await signIn(mf), stranger = await signIn(mf);
  const create = { op: "create", name: "Greenhouse" };
  await call(null, "", 401, { "x-explorer-curator": owner.actor });
  await call(null, { ...create, viewer: owner.actor }, 401);
  await call(owner, create, 403, { origin: "https://elsewhere.test" });
  await call(friend, { ...create, viewer: owner.actor }, 409);
  assert.deepEqual(await call(owner), { viewer: owner.actor, circles: [] });
  const { id: circle } = await call(owner, create);
  const { id: other } = await call(owner, { ...create, name: "Other" });
  const page = "?circle=" + circle;
  const add = { op: "add", circle, member: friend.actor };
  const note = { op: "post", circle, text: "First leaves", target: "id:app/irc",
    category: "plants", nonce: crypto.randomUUID() };
  const { id: first } = await call(owner, note);
  assert.deepEqual(await call(owner, note), { id: first });
  await call(owner, { ...note, text: "New text" }, 409);
  await call(owner, { ...note, actor: stranger.actor }, 400);
  await call(owner, { ...note, target: "javascript:alert(1)" }, 400);
  await call(owner, { ...note, category: "two words" }, 400);
  await call(owner, { ...note, text: "🌱".repeat(2049) }, 413);

  // Oracle: knowing a valid UUID, reply ID or another ID never grants access.
  await call(owner, add, 400);
  assert.deepEqual((await call(friend)).circles, []);
  assert.deepEqual(await call(friend, page, 404), await call(friend, "?circle=" + crypto.randomUUID(), 404));
  await call(friend, note, 404);
  await call(friend, add, 404);
  await call(owner, add);
  await call(owner, add);
  assert.deepEqual((await call(friend)).circles, [{ id: circle, owner: owner.actor, name: create.name }]);
  await call(friend, { ...add, member: stranger.actor }, 403);
  await call(friend, { op: "remove", circle, member: owner.actor }, 403);
  await call(owner, { op: "remove", circle, member: owner.actor }, 400);
  await call(stranger, page + "&thread=" + first, 404);
  await call(friend, page + "&circle=" + other, 400);
  await call(friend, page + "&target=id:app/irc", 400);

  // Oracle: only this circle's history is visible. Replies inherit the
  // original link and category, and cursors count only this circle's posts.
  const reply = { op: "post", circle, text: "Looks healthy", replyTo: first, nonce: crypto.randomUUID() };
  await call(owner, { ...reply, circle: other }, 404);
  await call(friend, { ...reply, category: "different" }, 400);
  await call(friend, { ...reply, target: "id:app/phpbb" }, 400);
  await call(owner, { ...note, circle: other });
  const { id: second } = await call(friend, reply);
  await call(owner, { ...note, target: null, category: null, nonce: crypto.randomUUID() });
  const read = { op: "read", circle, target: note.target, category: note.category, limit: 1 };
  const latest = await call(friend, read);
  assert.deepEqual(latest.members.sort(), [owner.actor, friend.actor].sort());
  assert.deepEqual(latest.items.map(m => [m.id, m.replyTo, m.actor, m.category, m.target]),
    [[second, first, friend.actor, note.category, note.target]]);
  assert.equal(latest.next, 2);
  const previous = await call(friend, { ...read, before: latest.next });
  assert.equal(previous.next, null);
  assert.deepEqual(previous.items.map(m => m.id), [first]);
  const thread = await call(friend, page + "&thread=" + first);
  assert.equal(thread.parent.id, first);
  assert.deepEqual(thread.items.map(m => m.id), [second]);
  await call(friend, { ...read, thread: first, category: "different" }, 404);

  // Oracle: an in-memory set predicts authorized reads and writes after
  // each change, including self-removal, a new grant, and owner revocation.
  const members = new Set([owner.actor, friend.actor]);
  for (const [by, op] of [[friend, "remove"], [owner, "add"], [owner, "remove"]]) {
    await call(by, { ...add, op });
    if (op === "add") members.add(friend.actor);
    else members.delete(friend.actor);
    for (const user of [owner, friend, stranger]) {
      const expected = members.has(user.actor) ? 200 : 404;
      await call(user, page, expected);
      await call(user, read, expected);
      await call(user, { ...reply, nonce: crypto.randomUUID() }, expected);
    }
  }
  assert.deepEqual((await call(friend)).circles, []);
  await call(friend, reply, 404);
  const graph = await mf.dispatchFetch(origin + "/try/graph/api?room=chat");
  assert.equal(graph.status, 200);
  assert.deepEqual((await graph.json()).items, []);
  const db = await mf.getD1Database("GRAPH");
  for (const table of ["objects", "blobs", "events"]) {
    assert.equal((await db.prepare(`SELECT count(*) AS n FROM ${table}`).first()).n, 0);
  }
});

test("Circle graph edges, media, and quotes stay scoped to current membership", async t => {
  const mf = await worker(t), call = client(mf);
  const owner = await signIn(mf), friend = await signIn(mf), outsider = await signIn(mf);
  const { id: circle } = await call(owner, { op: "create", name: "Studio" });
  const { id: other } = await call(owner, { op: "create", name: "Lab" });
  await call(friend);
  await call(owner, { op: "add", circle, member: friend.actor });
  const post = (text, extra) => ({ op: "post", circle, nonce: crypto.randomUUID(), text, ...extra });
  const object = (id, extra) => ({ op: "object", circle, id, ...extra });
  const image = {
    data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
    alt: "A single pixel",
  };
  const { id: first } = await call(owner, post("Original", { target: "id:app/irc", category: "design" }));
  const draft = post("One pixel", { image, quote: first, replyTo: first });
  const { id: second } = await call(friend, draft);
  assert.deepEqual(await call(friend, draft), { id: second });
  await call(friend, { ...draft, image: { ...image, alt: "different" } }, 409);
  await call(friend, { ...draft, quote: null }, 409);

  // Oracle: edges and metadata omit bytes until a member explicitly pulls
  // that one file. The same-circle object ID survives replay and reuse.
  const feed = await call(owner, { op: "read", circle });
  assert.deepEqual(feed.items.map(m => m.id), [second, first]);
  const picture = feed.items[0].image, id = picture.id;
  assert.deepEqual(picture, { id, mime: "image/png", width: 1, height: 1,
    size: Buffer.from(image.data, "base64").length, alt: image.alt });
  assert.equal(feed.items[0].quote, first);
  assert.equal(feed.items[0].category, "design");
  assert.equal(feed.items[1].image, null);
  assert.equal(feed.items[1].quote, null);
  const pull = { op: "media", circle, id };
  const media = await call(owner, pull);
  assert.equal(media.data, image.data);
  assert.equal(media.actor, friend.actor);
  assert.equal(media.viewer, owner.actor);
  const { id: third } = await call(owner, post("Reusing it", { image: id, quote: second }));
  const info = await call(friend, object(id));
  assert.deepEqual(info.object, { kind: "image", ...picture, actor: friend.actor, created: media.created });
  assert.deepEqual(info.edges, [
    { from: third, to: id, relation: "image" }, { from: second, to: id, relation: "image" },
  ]);
  assert.equal(info.next, null);
  assert.deepEqual((await call(friend, object(first))).edges, [
    { from: second, to: first, relation: "quote" }, { from: second, to: first, relation: "reply" },
  ]);

  // Oracle: filter a hand-authored incident edge list and compare every
  // direction, relation and one-edge page, including edges sharing a post.
  const expected = [
    { from: third, to: second, relation: "quote" },
    { from: second, to: id, relation: "image" },
    { from: second, to: first, relation: "quote" },
    { from: second, to: first, relation: "reply" },
  ];
  for (const direction of ["in", "out", "both"]) {
    for (const relation of [undefined, "quote", "reply", "image"]) {
      const edges = [];
      let before;
      do {
        const page = await call(owner, object(second, { direction, relation, limit: 1, before }));
        assert.deepEqual(page.object, { kind: "post", ...feed.items[0] });
        assert.ok(page.edges.length <= 1 && (!page.next || page.next < (before ?? Infinity)));
        edges.push(...page.edges);
        before = page.next;
      } while (before);
      assert.deepEqual(edges, expected.filter(e =>
        (!relation || e.relation === relation) && (direction === "both" ||
          (direction === "in" ? e.to === second : e.from === second))));
    }
  }

  // Oracle: invalid encodings, animation, unexpected fields, excessive
  // dimensions and large payloads leave no extra posts or private objects.
  const changed = edit => {
    const data = Buffer.from(image.data, "base64");
    edit(data);
    return { data: data.toString("base64") };
  };
  for (const [invalid, status] of [
    [{ data: "<svg/>" }, 415], [{ data: image.data + " " }, 415],
    [changed(bytes => bytes.write("acTL", 37)), 415],
    [changed(bytes => bytes.writeUInt32BE(1281, 16)), 413],
    [{ data: "A".repeat(262148) }, 413], [{ ...image, alt: "x".repeat(161) }, 400],
    [{ ...image, url: "https://elsewhere.test/" }, 400],
  ]) await call(friend, post("Rejected", { image: invalid }), status);
  assert.equal((await call(owner, { op: "read", circle })).items.length, 3);

  // Oracle: UUIDs are not capabilities, even when one viewer belongs to
  // both circles. Revocation takes effect on every object and media read.
  for (const req of [pull, object(id), object(second)]) {
    await call(owner, { ...req, circle: other }, 404);
    await call(outsider, req, 404);
    await call(null, req, 401);
    await call(friend, { ...req, viewer: owner.actor }, 409);
    await call(owner, req, 403, { origin: "https://elsewhere.test" });
  }
  await call(owner, { ...pull, id: second }, 404);
  await call(owner, object(id, { relation: "bad" }), 400);
  await call(owner, post("No forwarding", { circle: other, image: id }), 404);
  await call(owner, post("No forwarding", { circle: other, quote: second }), 404);
  await call(owner, post("Wrong type", { image: first }), 404);
  await call(owner, post("Wrong type", { quote: id }), 404);
  await call(owner, { op: "remove", circle, member: friend.actor });
  for (const req of [pull, object(id), object(second), draft]) await call(friend, req, 404);
  assert.equal((await call(owner, pull)).data, image.data);
  const publicGraph = await mf.dispatchFetch(origin + "/try/graph/api?room=chat");
  assert.equal(publicGraph.status, 200);
  assert.deepEqual((await publicGraph.json()).items, []);
  const db = await mf.getD1Database("GRAPH");
  for (const table of ["objects", "blobs", "events"]) {
    assert.equal((await db.prepare(`SELECT count(*) AS n FROM ${table}`).first()).n, 0);
  }
});
