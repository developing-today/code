import assert from "node:assert/strict";
import { test } from "node:test";
import { graphSessionFetch } from "../src/graph-session.ts";
import { tenantGraphReceiver, type TenantGraphGrant } from "../src/graph-session-tenant.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";

const member = { bindingId: "7".repeat(32), jurisdiction: "us" as const, irohId: "4".repeat(64) };
const live = {
  binding_id: member.bindingId,
  iroh_id: member.irohId,
  account_state: "active",
  binding_status: "active",
  tenant_state: "active",
  tenant_jurisdiction: member.jurisdiction,
};

function fixture() {
  const secret = crypto.randomUUID();
  const config = { issuer: "front", audience: "private-graph", secret: new TextEncoder().encode(secret) };
  const session = new AbortController();
  const roster = new AbortController();
  let reads = 0;
  const state = {
    resolve: async (_step: number): Promise<Record<string, unknown> | null> => live,
    admitted: true,
  };
  const database = {
    prepare: () => ({
      bind(id: string) {
        assert.equal(id, member.bindingId);
        return this;
      },
      first: () => state.resolve(++reads),
    }),
  } as unknown as TenancyDatabase;
  const receiver = tenantGraphReceiver(config, database);
  const host = receiver.authority({ signal: session.signal, current: () => true });
  const channels: { signal: AbortSignal; retire(): void }[] = [];
  const grant: TenantGraphGrant = {
    ...member,
    signal: roster.signal,
    current: () => state.admitted,
    async open(_channel, signal, retire) {
      channels.push({ signal, retire });
      return { status: 101, webSocket: {} } as unknown as Response;
    },
  };
  const join = (pair: string, channel: string) =>
    graphSessionFetch(
      new Request("https://front.invalid/ws/graph/" + channel, {
        headers: { upgrade: "websocket", "x-id-graph-pair": pair },
      }),
      {
        GRAPH_SESSION_SERVICE: receiver,
        GRAPH_CALLER_CONTEXT_ISSUER: config.issuer,
        GRAPH_CALLER_CONTEXT_AUDIENCE: config.audience,
        GRAPH_CALLER_CONTEXT_SECRET: secret,
      },
      member,
    );
  return { config, receiver, host, channels, grant, join, state, session, roster, reads: () => reads };
}

test("a hosted issuer requires the registry and pins the roster identity across both handoffs", async (t) => {
  const f = fixture();
  t.after(() => f.session.abort());
  assert.throws(() => tenantGraphReceiver(f.config, undefined as unknown as TenancyDatabase));
  assert.throws(() => f.host.issue({ ...f.grant, irohId: "" }));
  const record = { ...f.grant };
  const pair = f.host.issue(record);
  record.irohId = "5".repeat(64);
  assert.equal((await f.join(pair, "data")).status, 101);
  assert.equal((await f.join(pair, "control")).status, 101);
  assert.equal(f.reads(), 4);
  assert.equal(f.receiver.pending, 0);
  f.channels[1].retire();
  assert.ok(f.channels.every(({ signal }) => signal.aborted));
  assert.equal(f.roster.signal.aborted, false);
});

test("each registry decision can veto either upgrade and retires every previously opened stream", async () => {
  const denied = [
    null,
    { ...live, binding_status: "rebind_pending" },
    { ...live, tenant_state: null },
    { ...live, tenant_state: "export_only" },
    { ...live, tenant_jurisdiction: "eu" },
    { ...live, account_state: "suspended" },
    { ...live, iroh_id: "6".repeat(64) },
    { ...live, iroh_id: undefined },
  ];
  for (const row of denied) {
    for (const veto of [1, 2, 3, 4]) {
      const f = fixture();
      try {
        const pair = f.host.issue(f.grant);
        f.state.resolve = async (step) => (step === veto ? row : live);
        if (veto > 2) assert.equal((await f.join(pair, "control")).status, 101);
        await assert.rejects(f.join(pair, veto > 2 ? "data" : "control"), { status: 403 });
        assert.equal(f.channels.length, Math.floor(veto / 2));
        assert.equal(f.reads(), veto);
        assert.ok(f.channels.every(({ signal }) => signal.aborted));
        assert.equal(f.receiver.pending, 0);
        await assert.rejects(f.join(pair, "data"), { status: 403 });
        assert.equal(f.reads(), veto);
      } finally {
        f.session.abort();
      }
    }
  }
});

test("registry outages, member loss and a half-close during an in-flight lookup never complete the pair", async () => {
  for (const change of ["unavailable", "withdrawn", "stale", "closed"]) {
    const f = fixture();
    try {
      const pair = f.host.issue(f.grant);
      await f.join(pair, "data");
      const started = Promise.withResolvers<void>();
      const release = Promise.withResolvers<void>();
      f.state.resolve = async () => {
        started.resolve();
        await release.promise;
        if (change === "unavailable") throw new Error("unavailable");
        return live;
      };
      const second = f.join(pair, "control");
      await started.promise;
      await assert.rejects(f.join(pair, "control"), { status: 409 });
      assert.equal(f.reads(), 3);
      if (change === "withdrawn") f.roster.abort();
      if (change === "stale") f.state.admitted = false;
      if (change === "closed") f.channels[0].retire();
      release.resolve();
      await assert.rejects(second, { status: change === "unavailable" ? 503 : 403 });
      assert.equal(f.receiver.pending, 0);
      assert.equal(f.channels.length, 1);
      assert.ok(f.channels[0].signal.aborted);
    } finally {
      f.session.abort();
    }
  }
});
