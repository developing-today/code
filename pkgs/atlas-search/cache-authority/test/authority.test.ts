import { env } from "cloudflare:test";
import { beforeAll, describe, expect, it } from "vitest";
import {
  authorizeSearch,
  authorizedSearch,
  gateQueryKey,
  GATE_SCOPE,
  type Caller,
} from "../../cache-authority/authority";
import { EMBED_DIMS, EMBED_MODEL } from "../../worker/src/space";
import { fetchMock } from "../../worker/test/fetch-mock";
import baseline from "./0001_tenancy_baseline.sql?raw";

const { HOT_CACHE: db, QUERY_CACHE } = env as unknown as { HOT_CACHE: D1Database; QUERY_CACHE: DurableObjectNamespace };
const tenant = "abcd".repeat(8);
const authority = { tenant, registry: db };
const gate: Caller = { kind: "gate" };
const agent: Caller = { kind: "agent", id: "hosted-per-user" };
const run = (sql: string, ...args: (number | string)[]) =>
  db
    .prepare(sql)
    .bind(...args)
    .run();
const grant = (kind: string, id: string, ceiling: string, corpora: string, epoch = 17) =>
  run("INSERT INTO atlas_search_grant VALUES (?, ?, ?, ?, ?, ?, NULL)", tenant, kind, id, ceiling, corpora, epoch);
let reads = 0;
beforeAll(async () => {
  // Exercise the real registry. Only the epoch/grant projection is synthetic.
  for (const stmt of baseline
    .replace(/--.*$/gm, "")
    .split(";")
    .map((s) => s.trim())
    .filter(Boolean)) {
    await db.prepare(stmt).run();
  }
  await run("INSERT INTO account(account_id, sub, created_at, state, tier) VALUES ('a','s','now','active','demo')");
  await run(
    "INSERT INTO binding(binding_id, account_id, iroh_id, status, bound_at) VALUES (?, 'a','i','active','now')",
    tenant,
  );
  await run(
    `INSERT INTO tenant_db(tenant_id, participant_kind, jurisdiction, backend, state, schema_version, created_at)
    VALUES (?, 'user_hosted', 'us', 'turso', 'active', 108, 'now')`,
    tenant,
  );
  await run("CREATE TABLE atlas_search_epoch(tenant_id TEXT PRIMARY KEY, policy_epoch INTEGER NOT NULL)");
  await run(
    "CREATE TABLE atlas_search_grant(tenant_id TEXT, caller_kind TEXT, caller_id TEXT, ceiling TEXT, corpora TEXT, policy_epoch INTEGER, revoked_at TEXT)",
  );
  await run("INSERT INTO atlas_search_epoch VALUES (?,17)", tenant);
  await grant("gate", "", "personal", "[]");
  await grant("agent", agent.id, "shareable", '["a","b"]');
  fetchMock.activate();
  fetchMock.disableNetConnect();
  const origin = fetchMock.get("https://service.test");
  const json = (body: object) => ({
    statusCode: 200,
    data: JSON.stringify(body),
    responseOptions: { headers: { "Content-Type": "application/json" } },
  });
  origin
    .intercept({ path: "/v1/embed", method: "POST" })
    .reply(() => json({ model: EMBED_MODEL, dims: EMBED_DIMS, vector: new Array(EMBED_DIMS).fill(0) }))
    .persist();
  origin
    .intercept({ path: "/v1/search", method: "POST" })
    .reply(({ body }) => {
      reads++;
      const { ceiling, corpora } = JSON.parse(body);
      return json({
        effective_ceiling: ceiling,
        effective_corpora: corpora,
        versions: { corpus_watermark: 77 },
        results: [],
      });
    })
    .persist();
});

describe("Atlas authority / #20637", () => {
  // Oracle: equality with one live grant under the current generation.
  it("distinguishes the shared gate from a same-named agent and matches canonical scope exactly", async () => {
    const scope = { ceiling: "shareable", corpora: ["b", "a", "b"] } as const;
    expect(await authorizeSearch(authority, agent, scope)).toMatchObject({
      tenant,
      authorizedEpoch: 17,
      corpora: ["a", "b"],
    });
    expect(await authorizeSearch(authority, agent, GATE_SCOPE)).toBeNull();
    expect(await authorizeSearch(authority, gate, scope)).toBeNull();
    for (const corpora of [undefined, [], ["a"], ["a", "b", "c"], ["?"]]) {
      expect(await authorizeSearch(authority, agent, { ...scope, corpora })).toBeNull();
    }
    const result = await authorizedSearch({ QUERY_CACHE }, authority, agent, scope, "scoped", 4);
    expect(result.payload).toMatchObject({
      meta: { cache_policy: { decision: "no_control_record" } },
      result: { effective_ceiling: "shareable", effective_corpora: ["a", "b"] },
    });
  });

  it("preserves the no-cache and realtime decisions without admitting an answer", async () => {
    for (const [flags, decision] of [
      [{ noCache: true }, "cache_disabled"],
      [{ realtime: true }, "realtime"],
    ] as const) {
      const before = reads;
      const result = await authorizedSearch({ QUERY_CACHE }, authority, gate, GATE_SCOPE, "bypass", 5, flags);
      expect(result.payload).toMatchObject({ cache: "miss", meta: { cache_policy: { decision, stored: false } } });
      expect(reads).toBe(before + 1);
    }
  });

  it("refuses unavailable, inconsistent, ambiguous and stale authority data", async () => {
    const row = { tenant_id: tenant, policy_epoch: 17 };
    for (const results of [
      [],
      [row, row],
      [{ ...row, tenant_id: "a".repeat(32) }],
      ...[null, -1, 1.5, 2 ** 53, "17"].map((policy_epoch) => [{ ...row, policy_epoch }]),
    ]) {
      const registry = {
        withSession: () => ({
          prepare: () => ({
            bind: () => ({
              all: async () => ({ success: true, results }),
            }),
          }),
        }),
      } as unknown as D1Database;
      expect(await authorizeSearch({ tenant, registry }, gate, GATE_SCOPE)).toBeNull();
    }
    const registry = {
      withSession(): never {
        throw new Error("unavailable");
      },
    };
    expect(await authorizeSearch({ tenant, registry }, gate, GATE_SCOPE)).toBeNull();
    for (const [table, field, inactive] of [
      ["account", "state", "suspended"],
      ["binding", "status", "rebind_pending"],
      ["tenant_db", "state", "export_only"],
    ]) {
      await run(`UPDATE ${table} SET ${field} = ?`, inactive);
      expect(await authorizeSearch(authority, gate, GATE_SCOPE)).toBeNull();
      await run(`UPDATE ${table} SET ${field} = 'active'`);
    }
    await run("UPDATE atlas_search_grant SET revoked_at = 'now' WHERE caller_kind = 'gate'");
    expect(await gateQueryKey(authority, "q", 5)).toBeNull();
    await run("UPDATE atlas_search_grant SET revoked_at = NULL WHERE caller_kind = 'gate'");
  });

  it("keeps a warm entry unreachable immediately after epoch advance without any search-service read", async () => {
    const query = "epoch test";
    const before = reads;
    const search = () => authorizedSearch({ QUERY_CACHE }, authority, gate, GATE_SCOPE, query, 5);
    const key = await gateQueryKey(authority, query, 5);
    expect(key).toMatch(/^[0-9a-f]{64}$/);
    for (const decision of ["no_control_record", "miss", "serve"]) {
      expect((await search()).payload).toMatchObject({ key, meta: { cache_policy: { decision } } });
    }
    expect(reads).toBe(before + 2);
    await run("UPDATE atlas_search_epoch SET policy_epoch = 18");
    expect((await search()).status).toBe(403);
    expect(reads).toBe(before + 2);
    await grant("gate", "", "personal", "[]", 18);
    const next = await search();
    expect(next.payload.key).not.toBe(key);
    expect(next.payload.key).toBe(await gateQueryKey(authority, query, 5));
    expect(next.payload).toMatchObject({ cache: "miss", meta: { cache_policy: { decision: "no_control_record" } } });
    expect(reads).toBe(before + 3);
  });
});
