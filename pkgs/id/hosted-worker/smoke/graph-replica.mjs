import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import test from "node:test";
import { WebSocket } from "ws";
import { hostedGraphReplica } from "../scripts/graph-replica.mjs";
import { graphGateway } from "./graph-gateway.mjs";

const editorOrigin = "http://127.0.0.1:3412";
const target = { doc: "doc", host: "native", session: "current", head: "revision" };
const random = () => randomBytes(32).toString("hex");

async function gateway(t) {
  const site = await graphGateway(editorOrigin);
  t.after(site.close);
  return { ...site, bearer: site.callers[0] };
}

async function open(url, origin = editorOrigin) {
  const socket = new WebSocket(url, { origin });
  socket.on("error", () => {});
  await once(socket, "open");
  return socket;
}

test("native replica exposes only one-use local paths and tears down both hosted streams", { timeout: 20000 }, async t => {
  const site = await gateway(t);
  const { host, paths, origin, bearer, ca } = site;
  const membership = new AbortController(), page = new AbortController();
  t.after(() => page.abort());
  const pair = await host.issue(0);
  const issue = () => ({ bearer, pair, target: { ...target, ignored: pair }, presence: true,
    current: () => true, signal: membership.signal });
  const connect = hostedGraphReplica({ origin, editorOrigin, issue, ca });
  const local = await connect(page.signal);
  assert.deepEqual(Object.keys(local).sort(), ["control", "data", "presence", "target"]);
  assert.deepEqual(local.target, target);
  assert.equal(local.presence, true);
  assert.ok(!JSON.stringify(local).includes(pair) && !JSON.stringify(local).includes(bearer));
  assert.deepEqual(paths.sort(), ["/ws/graph/control", "/ws/graph/data"]);
  await assert.rejects(open(local.data, "https://other.invalid"));
  const data = await open(local.data);
  await assert.rejects(open(local.data));
  const control = await open(local.control);
  for (const [socket, value] of [[data, Buffer.from([1, 0, 255])], [control, '{"type":"join"}']]) {
    const reply = once(socket, "message");
    socket.send(value);
    const [bytes, binary] = await reply;
    assert.equal(binary, typeof value !== "string");
    assert.deepEqual(bytes, Buffer.from(value));
  }
  const closed = Promise.all([once(data, "close"), once(control, "close")]);
  membership.abort();
  await closed;
  await assert.rejects(connect(page.signal), /connection unavailable/);
  const retry = hostedGraphReplica({ origin, editorOrigin, ca,
    issue: () => ({ ...issue(), signal: page.signal }) });
  await assert.rejects(retry(page.signal), /connection unavailable/);
  site.redirect();
  const interrupted = hostedGraphReplica({ origin, editorOrigin, ca,
    issue: async () => ({ ...issue(), pair: await host.issue(0), signal: page.signal }) });
  await assert.rejects(interrupted(page.signal), /connection unavailable/);
  assert.ok(!paths.includes("/redirected"));
  page.abort();
  await assert.rejects(interrupted(page.signal), /connection unavailable/);
});

test("native replica refuses unpinned origins and stale grants", async () => {
  const origin = "https://example.invalid";
  const controller = new AbortController();
  const issue = () => ({ target, bearer: random(), pair: random(), signal: controller.signal, current: () => false });
  for (const bad of ["http://example.invalid", "https://example.invalid/", origin + "/ws", origin + "?a",
    origin + "#x", "https://test@example.invalid"]) {
    assert.throws(() => hostedGraphReplica({ origin: bad, editorOrigin, issue }), /connection unavailable/);
  }
  const connect = hostedGraphReplica({ origin, editorOrigin, issue });
  await assert.rejects(connect(controller.signal), /connection unavailable/);
});

test("closing the editor stops an outstanding grant request", { timeout: 2000 }, async () => {
  const start = Promise.withResolvers(), controller = new AbortController();
  const connect = hostedGraphReplica({ origin: "https://example.invalid", editorOrigin,
    issue: () => { start.resolve(); return new Promise(() => {}); } });
  const attempt = connect(controller.signal);
  await start.promise;
  controller.abort();
  await assert.rejects(attempt, /connection unavailable/);
});

test("ending the authority closes the editor and retires unused grants", { timeout: 20000 }, async t => {
  const { host, origin, bearer, ca } = await gateway(t);
  const page = new AbortController();
  t.after(() => page.abort());
  const issue = async () => ({ bearer, pair: await host.issue(0), target,
    current: () => true, signal: page.signal });
  const connect = hostedGraphReplica({ origin, editorOrigin, issue, ca });
  const local = await connect(page.signal);
  const sockets = await Promise.all([open(local.data), open(local.control)]);
  const ended = Promise.all(sockets.map(socket => once(socket, "close")));
  const unused = await host.issue(1);
  const during = await host.counts();
  assert.deepEqual(during.active, [2, 0]);
  assert.equal(during.pending, 1);
  await host.end();
  await ended;
  const after = await host.counts();
  assert.deepEqual(after.active, [0, 0]);
  assert.equal(after.pending, 0);
  assert.equal((await host.upgrade(1, unused, "data")).status, 403);
  await assert.rejects(connect(page.signal), /connection unavailable/);
  assert.equal(page.signal.aborted, false);
});
