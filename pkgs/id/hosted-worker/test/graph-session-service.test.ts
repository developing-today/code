import { test } from "node:test";
import assert from "node:assert/strict";
import { GraphSessionService, type GraphSocketGrant } from "../src/graph-session-service.ts";
import { mintWorldCallerContext, WORLD_CALLER_CONTEXT_HEADER } from "../src/world-caller-context.ts";

const config = { issuer: "id-hosted", audience: "private-graph", secret: crypto.getRandomValues(new Uint8Array(32)) };
const principal = { bindingId: "a".repeat(32), jurisdiction: "us" as const };
const upgrade = () => ({ status: 101, webSocket: {} }) as unknown as Response;

async function setup() {
  const service = new GraphSessionService(config);
  const host = new AbortController();
  const opens: [string, AbortSignal][] = [];
  const grant: GraphSocketGrant = {
    ...principal,
    signal: host.signal,
    current: () => true,
    async open(channel, signal) {
      opens.push([channel, signal]);
      return upgrade();
    },
  };
  const now = Math.floor(Date.now() / 1000);
  const token = await mintWorldCallerContext(principal, config, now);
  const pair = service.issue(grant);
  const request = (channel: string, proof = token, extra = {}) =>
    new Request("https://graph-session.internal/ws/graph/" + channel, {
      headers: { upgrade: "websocket", [WORLD_CALLER_CONTEXT_HEADER]: proof, "x-id-graph-pair": pair, ...extra },
    });
  return { service, host, opens, grant, request, token, now };
}

test("both graph channels bind the caller, accept either order and reject replay", async () => {
  for (const first of ["data", "control"]) {
    const { service, host, opens, request } = await setup();
    const second = first === "data" ? "control" : "data";
    const race = await Promise.all([service.fetch(request(first)), service.fetch(request(first))]);
    assert.deepEqual(race.map((r) => r.status).sort(), [101, 409]);
    assert.equal((await service.fetch(request(second))).status, 101);
    assert.equal(service.pending, 0);
    assert.equal((await service.fetch(request(second))).status, 403);
    assert.deepEqual(
      opens.map(([channel]) => channel),
      [first, second],
    );
    assert.ok(opens.every(([, signal]) => !signal.aborted));
    host.abort();
    assert.ok(opens.every(([, signal]) => signal.aborted));
  }
});

test("untrusted requests do not consume a legitimate pair", async () => {
  const { service, host, opens, request, token, now } = await setup();
  try {
    const other = await mintWorldCallerContext({ ...principal, bindingId: "b".repeat(32) }, config, now);
    const moved = await mintWorldCallerContext({ ...principal, jurisdiction: "eu" }, config, now);
    const world = await mintWorldCallerContext(principal, { ...config, audience: "world" }, now);
    const expired = await mintWorldCallerContext(principal, config, now - 60);
    for (const req of [
      request("data", other),
      request("control", moved),
      request("data", world),
      request("data", expired),
      request("data", ""),
      request("data", "x".repeat(5000)),
      request("other"),
      request("data?target=client"),
      request("data", token, { cookie: "session=x" }),
      request("control", token, { authorization: "Bearer x" }),
      request("data", token, { "x-id-graph-pair": "z" }),
    ]) {
      assert.equal((await service.fetch(req)).status, 403);
    }
    assert.deepEqual(opens, []);
    assert.equal((await service.fetch(request("data"))).status, 101);
    assert.equal(service.pending, 1);
  } finally {
    host.abort();
  }
  assert.equal(service.pending, 0);
  assert.equal(opens[0][1].aborted, true);
});

test("denial during the second dial aborts both halves before handoff", async () => {
  const { service, opens, grant, request } = await setup();
  assert.equal((await service.fetch(request("control"))).status, 101);
  grant.open = async (channel, signal) => {
    opens.push([channel, signal]);
    grant.current = () => false;
    return upgrade();
  };
  assert.equal((await service.fetch(request("data"))).status, 403);
  assert.ok(opens.every(([, signal]) => signal.aborted));
  assert.equal(service.pending, 0);
});

test("a non-upgrade or failed authority cannot leave a usable paired socket", async () => {
  for (const fail of [
    async () => new Response(null, { status: 302 }),
    async (): Promise<Response> => {
      throw new Error("dial unavailable");
    },
  ]) {
    const { service, opens, grant, request } = await setup();
    assert.equal((await service.fetch(request("data"))).status, 101);
    grant.open = fail;
    assert.equal((await service.fetch(request("control"))).status, 503);
    assert.equal(service.pending, 0);
    assert.equal(opens[0][1].aborted, true);
  }
});

test("expiration frees abandoned halves and a retired grant cannot be reissued", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1_800_000_000_000 });
  const { service, opens, host, grant, request } = await setup();
  assert.equal((await service.fetch(request("data"))).status, 101);
  t.mock.timers.tick(30_000);
  assert.equal(service.pending, 0);
  assert.equal(opens[0][1].aborted, true);
  assert.equal((await service.fetch(request("control"))).status, 403);
  host.abort();
  assert.throws(() => service.issue(grant));
});

test("proxy-authorization, whitespace tokens, and all-zero secrets fail closed", async () => {
  assert.throws(
    () => new GraphSessionService({ ...config, secret: new Uint8Array(32) }),
    /missing graph service identity/,
  );
  const { service, host, opens, request, token } = await setup();
  try {
    // Fetch strips leading and trailing HTTP whitespace before the Worker
    // sees the value. Exercise a tab that survives that normalization.
    const embedded = request("control", `${token.slice(0, 1)}\t${token.slice(1)}`);
    assert.equal(request("control", `\t${token}`).headers.get(WORLD_CALLER_CONTEXT_HEADER), token);
    assert.ok(embedded.headers.get(WORLD_CALLER_CONTEXT_HEADER)?.includes("\t"));
    for (const req of [
      request("data", token, { "proxy-authorization": "Basic eDp5" }),
      request("data", `${token} extra`),
      embedded,
    ]) {
      assert.equal((await service.fetch(req)).status, 403);
    }
    assert.deepEqual(opens, []);
    assert.equal(service.pending, 1);
  } finally {
    host.abort();
  }
});

test("revoked pair returns 403 and expires before slot-replay 409", async () => {
  const { service, opens, grant, request } = await setup();
  assert.equal((await service.fetch(request("data"))).status, 101);
  assert.equal(service.pending, 1);
  grant.current = () => false;
  assert.equal((await service.fetch(request("data"))).status, 403);
  assert.equal(service.pending, 0);
  assert.equal(opens[0][1].aborted, true);
});
