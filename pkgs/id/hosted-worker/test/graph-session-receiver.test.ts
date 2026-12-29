import assert from "node:assert/strict";
import { test } from "node:test";
import { graphSessionFetch } from "../src/graph-session.ts";
import { GraphSessionReceiver, type GraphSocketGrant } from "../src/graph-session-service.ts";

const caller = { bindingId: "a".repeat(32), jurisdiction: "us" as const };

function fixture() {
  const audience = "graph-private";
  const issuer = "https://front.invalid";
  const secret = crypto.randomUUID();
  const receiver = new GraphSessionReceiver({ issuer, audience, secret: new TextEncoder().encode(secret) });
  const env = {
    GRAPH_SESSION_SERVICE: receiver,
    GRAPH_CALLER_CONTEXT_ISSUER: issuer,
    GRAPH_CALLER_CONTEXT_AUDIENCE: audience,
    GRAPH_CALLER_CONTEXT_SECRET: secret,
  };
  function join(pair: string, channel: string, principal = caller) {
    const request = new Request("https://front.invalid/ws/graph/" + channel, {
      headers: { upgrade: "websocket", "x-id-graph-pair": pair },
    });
    return graphSessionFetch(request, env, principal);
  }
  function session() {
    const host = new AbortController();
    const member = new AbortController();
    const state = { current: true, admitted: true };
    const authority = receiver.authority({ signal: host.signal, current: () => state.current });
    const calls: { channel: string; signal: AbortSignal }[] = [];
    const grant: GraphSocketGrant = {
      ...caller,
      signal: member.signal,
      current: () => state.admitted,
      async open(channel, signal) {
        calls.push({ channel, signal });
        return { status: 101, webSocket: {} } as unknown as Response;
      },
    };
    return { host, member, grant, state, calls, issue: () => authority.issue(grant) };
  }
  return { receiver, join, session };
}

test("one principal can join two authorities without crossing streams or exposing a grant endpoint", async () => {
  const { receiver, join, session } = fixture();
  const first = session();
  const second = session();
  try {
    const a = first.issue();
    const b = second.issue();
    assert.notEqual(a, b);
    const issue = await receiver.fetch(new Request("https://graph-session.internal/grants", { method: "POST" }));
    assert.equal(issue.status, 403);
    await assert.rejects(join(a, "data", { ...caller, bindingId: "b".repeat(32) }), { status: 403 });
    await assert.rejects(join("0".repeat(64), "control"), { status: 403 });
    assert.equal(receiver.pending, 2);
    assert.deepEqual(first.calls, []);
    assert.deepEqual(second.calls, []);

    assert.equal((await join(a, "control")).status, 101);
    assert.equal((await join(b, "data")).status, 101);
    await assert.rejects(join(b, "data"), { status: 409 });
    assert.equal((await join(b, "control")).status, 101);
    assert.equal(receiver.pending, 1);
    assert.equal((await join(a, "data")).status, 101);
    assert.equal(receiver.pending, 0);
    await assert.rejects(join(b, "control"), { status: 403 });
    assert.deepEqual(
      first.calls.map((call) => call.channel),
      ["control", "data"],
    );
    assert.deepEqual(
      second.calls.map((call) => call.channel),
      ["data", "control"],
    );

    first.host.abort();
    assert.throws(first.issue);
    assert.ok(first.calls.every((call) => call.signal.aborted));
    assert.ok(second.calls.every((call) => !call.signal.aborted));
    second.member.abort();
    assert.ok(second.calls.every((call) => call.signal.aborted));
  } finally {
    first.host.abort();
    second.host.abort();
  }
});

test("retiring an incomplete authority or its member removes only that route and aborts the first half", async () => {
  const { receiver, join, session } = fixture();
  const first = session();
  const second = session();
  try {
    const a = first.issue();
    const b = second.issue();
    await join(a, "data");
    await join(b, "control");
    first.member.abort();
    assert.equal(receiver.pending, 1);
    assert.ok(first.calls[0].signal.aborted);
    assert.ok(!second.calls[0].signal.aborted);
    await assert.rejects(join(a, "control"), { status: 403 });
    second.host.abort();
    assert.equal(receiver.pending, 0);
    assert.ok(second.calls[0].signal.aborted);
    await assert.rejects(join(b, "data"), { status: 403 });
  } finally {
    first.host.abort();
    second.host.abort();
  }
});

test("host and membership decisions must still hold when the second channel returns", async () => {
  const { receiver, join, session } = fixture();
  for (const field of ["current", "admitted"] as const) {
    const target = session();
    try {
      const pair = target.issue();
      await join(pair, "data");
      const open = target.grant.open;
      target.grant.open = async (channel, signal, retirePair) => {
        const result = await open(channel, signal, retirePair);
        target.state[field] = false;
        return result;
      };
      await assert.rejects(join(pair, "control"), { status: 403 });
      assert.equal(target.calls.length, 2);
      assert.ok(target.calls.every((call) => call.signal.aborted));
      assert.equal(receiver.pending, 0);
      assert.throws(target.issue);
    } finally {
      target.host.abort();
    }
  }
});

test("one pending limit covers every authority and abandoned routes expire with their grants", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1_800_000_000_000 });
  const { receiver, join, session } = fixture();
  const first = session();
  const second = session();
  try {
    const abandoned = first.issue();
    await join(abandoned, "data");
    for (let i = 1; i < 1024; i++) (i % 2 ? first : second).issue();
    assert.throws(second.issue);
    assert.equal(receiver.pending, 1024);
    t.mock.timers.tick(30_000);
    assert.equal(receiver.pending, 0);
    assert.ok(first.calls[0].signal.aborted);
    await assert.rejects(join(abandoned, "control"), { status: 403 });
    second.issue();
    assert.equal(receiver.pending, 1);
  } finally {
    first.host.abort();
    second.host.abort();
  }
  assert.equal(receiver.pending, 0);
});

test("a failed second dial cannot keep a route alive or dispatch its grant to another host", async () => {
  const { receiver, join, session } = fixture();
  const lost = session();
  const other = session();
  try {
    const failed = lost.issue();
    const active = other.issue();
    await join(failed, "control");
    lost.grant.open = async () => {
      throw new Error("authority unavailable");
    };
    await assert.rejects(join(failed, "data"), { status: 503 });
    assert.equal(receiver.pending, 1);
    assert.ok(lost.calls[0].signal.aborted);
    await assert.rejects(join(failed, "data"), { status: 403 });
    assert.deepEqual(other.calls, []);
    await join(active, "control");
    await join(active, "data");
    assert.equal(receiver.pending, 0);
  } finally {
    lost.host.abort();
    other.host.abort();
  }
});
