// Unit conformance for the direct-read bulk consumer (#12592;
// design §3.3). The oracle is the prudence rules at the consumer
// seam, against an injected transport — the live server enforcement
// is direct-read-consumer-live.test.ts's subject:
//
//   - the consumer connects only on an inspector "ok", for its own
//     account: refused and foreign-binding tokens never reach the
//     transport at all;
//   - list/get serve only the token's tenancy, even if the server
//     answers with another tenancy's rows;
//   - the cross-tenancy seams (foreign list, listRepo) and the
//     write seam (insert) refuse with named codes;
//   - a server refusal surfaces with its HTTP status, not as an
//     empty result.

import assert from "node:assert/strict";
import { test } from "node:test";

import { configFromEnv, type HostedEnv } from "../src/config.ts";
import { mintDirectReadToken, type DirectReadConfig } from "../src/direct-read.ts";
import { DirectReadMetadataStore } from "../src/direct-read-consumer.ts";
import { FailClosed } from "../src/errors.ts";
import { extractKeys, type MetadataRecord } from "../src/stamping.ts";
import { BINDING_A, BINDING_B } from "./helpers.ts";

const METADATA_DB_ID = "metadata-db-1";
const QUEUE_DB_ID = "queue-db-1";
const KEY_ID = "dr-key-1";
const NOW = 1_800_000_000;
const ENDPOINT = "http://metadata-db.test";

function b64url(bytes: Uint8Array): string {
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

async function makeConfig(): Promise<DirectReadConfig> {
  const pair = await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"]);
  const pkcs8 = new Uint8Array(await crypto.subtle.exportKey("pkcs8", pair.privateKey));
  const rawPublic = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
  const env: HostedEnv = {
    METADATA_DB_ID,
    QUEUE_DB_ID,
    DIRECT_READ_SIGNING_KEY_PKCS8: b64url(pkcs8),
    DIRECT_READ_SIGNING_KEY_ID: KEY_ID,
    DIRECT_READ_VERIFY_KEYS_JSON: JSON.stringify({ [KEY_ID]: b64url(rawPublic) }),
  };
  const config = configFromEnv(env).directRead;
  assert.ok(config !== null, "fixture env must parse to a direct-read config");
  return config;
}

function record(bindingId: string, number: number, directParent: unknown = null): MetadataRecord {
  const metadata: Record<string, unknown> = {
    pm_meta: 1,
    direct_parent: directParent,
    links: [],
    lineage: { design: null, roadmap_item: null, priority: null },
    provenance: { auth_subject: bindingId, session_id: "sess-1", lane: "lane-a", host: "host-1", queue_id: null },
  };
  return {
    repo: "developing-today/code",
    kind: "issue",
    number,
    url: `https://github.com/developing-today/code/issues/${number}`,
    bindingId,
    metadata,
    extracted: extractKeys(metadata),
    insertedAt: "2026-11-29T00:00:00.000Z",
  };
}

interface CapturedCall {
  url: string;
  authorization: string | null;
  sql: string;
  args: unknown[];
}

/** A fake Hrana pipeline transport: records every call, answers
 *  from the given row set (record_json strings), or with a fixed
 *  HTTP refusal when `refuseWith` is set. */
function fakeTransport(rows: string[], refuseWith?: number) {
  const calls: CapturedCall[] = [];
  const fetchImpl = (async (url: unknown, init?: { headers?: Record<string, string>; body?: string }) => {
    const body = JSON.parse(init?.body ?? "{}") as { requests: { stmt: { sql: string; args: unknown[] } }[] };
    calls.push({
      url: String(url),
      authorization: init?.headers?.authorization ?? null,
      sql: body.requests[0].stmt.sql,
      args: body.requests[0].stmt.args,
    });
    if (refuseWith !== undefined) {
      return new Response("sqld says no", { status: refuseWith });
    }
    return new Response(
      JSON.stringify({
        baton: null,
        base_url: null,
        results: [
          {
            type: "ok",
            response: {
              type: "execute",
              result: {
                cols: [{ name: "record_json", decltype: "TEXT" }],
                rows: rows.map((r) => [{ type: "text", value: r }]),
                affected_row_count: 0,
                last_insert_rowid: null,
              },
            },
          },
        ],
      }),
      { status: 200, headers: { "content-type": "application/json" } },
    );
  }) as unknown as typeof fetch;
  return { calls, fetchImpl };
}

async function makeStore(
  rows: string[],
  overrides?: { bindingId?: string; tokenBinding?: string; ttlSeconds?: number; now?: number },
) {
  const config = await makeConfig();
  const token = await mintDirectReadToken(config, {
    bindingId: overrides?.tokenBinding ?? BINDING_A,
    ttlSeconds: overrides?.ttlSeconds ?? 600,
    now: overrides?.now ?? NOW,
  });
  const transport = fakeTransport(rows);
  const store = new DirectReadMetadataStore({
    config,
    token,
    bindingId: overrides?.bindingId ?? BINDING_A,
    endpoint: ENDPOINT,
    fetchImpl: transport.fetchImpl,
    now: () => NOW + 1,
  });
  return { store, transport, token };
}

function failClosedWith(code: string) {
  return (e: unknown) => e instanceof FailClosed && e.code === code;
}

test("consumer: list runs the collector's query load under the minted token, own tenancy only", async () => {
  const parent = { repo: "developing-today/code", number: 100 };
  const mine1 = record(BINDING_A, 101, parent);
  const mine2 = record(BINDING_A, 102, parent);
  const foreign = record(BINDING_B, 200, parent);
  // The transport answers with a foreign row mixed in (a misbehaving
  // server): the store must not serve it.
  const { store, transport, token } = await makeStore([
    JSON.stringify(mine1),
    JSON.stringify(foreign),
    JSON.stringify(mine2),
  ]);

  const all = await store.list(BINDING_A, {});
  assert.deepEqual(
    all.map((r) => r.number),
    [101, 102],
  );
  assert.equal(transport.calls.length, 1);
  assert.equal(transport.calls[0].url, `${ENDPOINT}/v2/pipeline`);
  assert.equal(transport.calls[0].authorization, `Bearer ${token}`);
  assert.match(transport.calls[0].sql, /WHERE binding_id = \?/);

  const children = await store.list(BINDING_A, { directParent: parent });
  assert.deepEqual(
    children.map((r) => r.number),
    [101, 102],
  );
  const none = await store.list(BINDING_A, { lane: "no-such-lane" });
  assert.deepEqual(none, []);
});

test("consumer: get is tenancy-scoped — another account's row reads as absent", async () => {
  const foreign = record(BINDING_B, 200);
  const { store } = await makeStore([JSON.stringify(foreign)]);
  assert.equal(await store.get("developing-today/code", "issue", 200), null);
});

test("consumer: a refused token never reaches the transport (expired)", async () => {
  const { store, transport } = await makeStore([], { ttlSeconds: 1, now: NOW - 10 });
  await assert.rejects(store.list(BINDING_A, {}), failClosedWith("direct_read_token_refused"));
  assert.equal(transport.calls.length, 0);
});

test("consumer: a token minted for another account is refused before any query", async () => {
  const { store, transport } = await makeStore([], { tokenBinding: BINDING_B, bindingId: BINDING_A });
  await assert.rejects(store.list(BINDING_A, {}), failClosedWith("direct_read_binding_mismatch"));
  assert.equal(transport.calls.length, 0);
});

test("consumer: cross-tenancy seams and the write seam refuse with named codes, no transport", async () => {
  const { store, transport } = await makeStore([]);
  await assert.rejects(store.list(BINDING_B, {}), failClosedWith("direct_read_cross_tenant_refused"));
  await assert.rejects(store.listRepo("developing-today/code"), failClosedWith("direct_read_cross_tenant_refused"));
  await assert.rejects(store.insert(record(BINDING_A, 300)), failClosedWith("direct_read_write_refused"));
  assert.equal(transport.calls.length, 0);
});

test("consumer: a server refusal surfaces with its status, never as an empty result", async () => {
  const config = await makeConfig();
  const token = await mintDirectReadToken(config, { bindingId: BINDING_A, ttlSeconds: 600, now: NOW });
  const transport = fakeTransport([], 401);
  const store = new DirectReadMetadataStore({
    config,
    token,
    bindingId: BINDING_A,
    endpoint: ENDPOINT,
    fetchImpl: transport.fetchImpl,
    now: () => NOW + 1,
  });
  await assert.rejects(store.list(BINDING_A, {}), (e: unknown) => {
    return e instanceof FailClosed && e.code === "direct_read_query_refused" && /HTTP 401/.test(e.message);
  });
});
