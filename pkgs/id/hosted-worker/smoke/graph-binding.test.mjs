// Oracle: each admitted channel returns an actual upgraded socket. A
// refused admission must leave the service or its accepted streams intact
// as appropriate. Assertions deliberately exclude credentials and URLs.
import assert from "node:assert/strict";
import test from "node:test";
import { graphBinding } from "./graph-binding.mjs";
import "./graph-replica.mjs";

function next(socket, type) {
  return new Promise((resolve, reject) => {
    const receive = event => { clearTimeout(timer); resolve(event); };
    const timer = setTimeout(() => {
      socket.removeEventListener(type, receive);
      reject(Error("Timed out waiting for " + type));
    }, 5000);
    socket.addEventListener(type, receive, { once: true });
  });
}

async function channel(response) {
  const result = await response;
  assert.equal(result.status, 101);
  const socket = result.webSocket;
  assert.ok(socket);
  socket.accept();
  return socket;
}

async function echo(socket, value) {
  const incoming = next(socket, "message");
  socket.send(value);
  const { data } = await incoming;
  if (typeof value === "string") assert.equal(data, value);
  else assert.deepEqual(new Uint8Array(data), value);
}

async function refused(response, status, code) {
  const result = await response;
  assert.equal(result.status, status);
  assert.ok(!result.webSocket);
  if (code) assert.equal((await result.json()).error, code);
}

test("workerd authenticates each graph upgrade against the migrated D1 registry", async t => {
  const host = await graphBinding();
  t.after(host.close);
  await refused(host.requestGrantOverService(), 403);
  assert.equal((await host.counts()).pending, 0);
  const key = await host.issue(0);
  for (const name of ["data", "control"]) {
    await refused(host.upgrade(null, key, name, "unconfigured"), 503, "front_door_auth_unconfigured");
    await refused(host.upgrade(null, key, name), 401);
  }
  assert.equal((await host.counts()).received, 0);
  for (const worker of ["other-audience", "other-key"]) {
    await refused(host.upgrade(0, key, "data", worker), 403, "graph_session_denied");
  }
  await refused(host.upgrade(1, key, "control"), 403, "graph_session_denied");
  assert.deepEqual((await host.counts()).opened, [0, 0]);
  const data = await channel(host.upgrade(0, key, "data"));
  await refused(host.upgrade(0, key, "data"), 409, "graph_session_stale");
  const admissions = (await host.counts()).received;
  await host.setTenant(0, "suspended");
  await refused(host.upgrade(0, key, "control"), 403, "tenant_suspended");
  await host.setTenant(0, "export_only");
  await refused(host.upgrade(0, key, "control"), 403, "tenant_export_only");
  await host.setTenant(0, "active");
  await host.setAccount(0, "suspended");
  await refused(host.upgrade(0, key, "control"), 403, "registry_account_inactive");
  await host.setAccount(0, "active");
  await host.setBinding(0, "rebind_pending");
  await refused(host.upgrade(0, key, "control"), 403, "registry_binding_inactive");
  await host.setBinding(0, "active");
  assert.equal((await host.counts()).received, admissions);
  const control = await channel(host.upgrade(0, key, "control"));
  await refused(host.upgrade(0, key, "control"), 403, "graph_session_denied");
  await echo(data, Uint8Array.of(0, 1, 127, 128, 255));
  await echo(control, "ready");
  const closed = Promise.all([next(data, "close"), next(control, "close")]);
  await host.withdraw(0);
  await closed;
  assert.deepEqual((await host.counts()).active, [0, 0]);
  assert.equal((await host.counts()).pending, 0);
  await assert.rejects(host.issue(0), /refused/);
});

test("a stale half-pair closes, and withdrawing one member spares the other", async t => {
  const host = await graphBinding();
  t.after(host.close);
  const stale = await host.issue(0);
  const early = await channel(host.upgrade(0, stale, "control"));
  const disconnected = next(early, "close");
  await host.advance(0);
  await refused(host.upgrade(0, stale, "data"), 403, "graph_session_denied");
  await disconnected;
  assert.equal((await host.counts()).pending, 0);

  const key = await host.issue(1);
  const [data, control] = await Promise.all(["data", "control"].map(name => channel(host.upgrade(1, key, name))));
  const paused = await host.issue(0);
  const first = await channel(host.upgrade(0, paused, "data"));
  const terminated = next(first, "close");
  await host.withdraw(0);
  await terminated;
  await refused(host.upgrade(0, paused, "control"), 403, "graph_session_denied");
  assert.deepEqual((await host.counts()).active, [0, 2]);
  assert.equal((await host.counts()).pending, 0);
  await echo(data, Uint8Array.of(2, 4, 6));
  await echo(control, "still present");
  await host.withdraw(1);
  assert.deepEqual((await host.counts()).active, [0, 0]);
});

test("the receiver refuses a stale roster key after a live D1 rebind even when the front admits the caller", async t => {
  const host = await graphBinding();
  t.after(host.close);
  const pair = await host.issue(0);
  const data = await channel(host.upgrade(0, pair, "data"));
  const closed = next(data, "close");
  const before = await host.counts();
  await host.rebind(0);
  await refused(host.upgrade(0, pair, "control"), 403, "graph_session_denied");
  await closed;
  const after = await host.counts();
  assert.equal(after.received, before.received + 1);
  assert.deepEqual(after.opened, [1, 0]);
  assert.deepEqual(after.active, [0, 0]);
  assert.equal(after.pending, 0);
});

test("a lost channel closes only its own pair and the member can join again", async t => {
  const host = await graphBinding();
  t.after(host.close);
  const pair = await host.issue(0);
  const first = await channel(host.upgrade(0, pair, "control"));
  const second = await channel(host.upgrade(0, pair, "data"));
  const retained = await host.issue(0);
  const live = await channel(host.upgrade(0, retained, "data"));
  const closed = next(second, "close");
  first.close(1000, "Disconnected");
  await closed;
  await echo(live, Uint8Array.of(4, 8));
  assert.deepEqual((await host.counts()).active, [1, 0]);
  const reconnect = await channel(host.upgrade(0, retained, "control"));
  await echo(reconnect, "rejoined");
  assert.deepEqual((await host.counts()).active, [2, 0]);
  await host.withdraw(0);
  assert.deepEqual((await host.counts()).active, [0, 0]);
});

test("rechecking a live binding retires its sockets after a D1 change and requires fresh admission", async t => {
  const host = await graphBinding();
  t.after(host.close);
  const open = async (index, pair) =>
    Promise.all(["data", "control"].map(name => channel(host.upgrade(index, pair, name))));
  const [other] = await open(1, await host.issue(1));
  const key = await host.issue(0);
  const first = await open(0, key);
  assert.equal(await host.revalidate(0), 0);
  await echo(first[0], "still active");
  const closed = Promise.all(first.map(socket => next(socket, "close")));
  await host.setAccount(0, "suspended");
  assert.equal(await host.revalidate(0), 1);
  await closed;
  assert.deepEqual((await host.counts()).active, [0, 2]);
  await host.setAccount(0, "active");
  await refused(host.upgrade(0, key, "control"), 403, "graph_session_denied");
  const fresh = await open(0, await host.issue(0));
  await echo(fresh[1], "rejoined");
  const rebound = Promise.all(fresh.map(socket => next(socket, "close")));
  await host.rebind(0);
  assert.equal(await host.revalidate(0), 1);
  await rebound;
  await echo(other, "unaffected");
  assert.deepEqual((await host.counts()).active, [0, 2]);
  await host.end();
});
