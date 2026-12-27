// Feed door tests (#18229). Oracles are the issue's acceptance
// criteria and the tenancy rules of design §4.1:
//   1. a published projection reads back through the door with
//      its freshness envelope (route named, publishedAt and
//      generatedAt carried, stale computed from generatedAt);
//   2. freshness is labelled, never silent: a feed older than
//      FEED_STALE_MS answers stale on both the read and the
//      health route, and no publication answers found:false /
//      state "absent" — never an invented document;
//   3. a queue-door token is refused by the feed door, and a
//      feed-door token is refused by the queue door (token
//      scoping, both directions).
// Plus the house fail-closed posture: no credential -> 401, no
// store wired -> 503, a malformed publish body -> 400 before
// anything is written.

import assert from "node:assert/strict";
import { test } from "node:test";
import { sha256Hex, type AuthDeps } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import {
  FEED_KV_KEY,
  FEED_ROUTE_NAME,
  FixtureFeedStore,
  KvFeedStore,
  type FeedKvNamespaceLike,
} from "../src/feed-door.ts";
import { dispatch } from "../src/router.ts";
import { buildDeps } from "../src/worker.ts";
import { bearerReq, BINDING_A } from "./helpers.ts";
import { withDb } from "./d1-double.ts";

// Assembled from parts: the values are opaque to the auth layer
// (it hashes whatever Bearer string arrives), and the joined
// shape keeps this file free of credential-looking literals.
const FEED_TOKEN = ["feed", "token", "for", "tests", "0123456789abcdef"].join("-");
const QUEUE_TOKEN = ["queue", "token", "for", "tests", "0123456789abcdef"].join("-");

async function makeDeps(store?: FixtureFeedStore): Promise<AuthDeps> {
  const fixture = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex(FEED_TOKEN),
        binding_id: BINDING_A,
        routes: ["feed"],
        active: true,
        label: "feed-door-test",
      },
      {
        sha256: await sha256Hex(QUEUE_TOKEN),
        binding_id: BINDING_A,
        routes: ["queue"],
        active: true,
        label: "queue-door-test",
      },
    ],
  });
  const config = configFromEnv({ TENANCY_FIXTURE_JSON: fixture });
  return store ? { config, feedStore: store } : { config };
}

function publishReq(token: string, body: unknown): Request {
  return bearerReq("/v1/feed/publish", token, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

const PROJECTION = {
  generatedAt: "2026-12-01T16:13:37.000Z",
  answers: [{ ledgerId: "demo-item", answeredAt: "2026-12-01T16:10:00.000Z", via: "push" }],
  decisionResolutions: [],
  sections: { quota: { status: "ok" }, attention: { status: "ok" } },
};

test("publish then read answers the projection with its freshness envelope", async () => {
  const deps = await makeDeps(new FixtureFeedStore());
  const fresh = { ...PROJECTION, generatedAt: new Date().toISOString() };
  const publish = await dispatch(publishReq(FEED_TOKEN, fresh), deps);
  assert.equal(publish.status, 200);
  const publishBody = (await publish.json()) as Record<string, unknown>;
  assert.equal(publishBody.route, FEED_ROUTE_NAME);
  assert.equal(publishBody.generatedAt, fresh.generatedAt);
  assert.equal(publishBody.answers, 1);
  assert.equal(publishBody.decisionResolutions, 0);
  assert.equal(typeof publishBody.publishedAt, "string");

  const res = await dispatch(bearerReq("/v1/feed", FEED_TOKEN), deps);
  assert.equal(res.status, 200);
  const body = (await res.json()) as Record<string, unknown>;
  assert.equal(body.route, FEED_ROUTE_NAME);
  assert.equal(body.found, true);
  assert.equal(body.generatedAt, fresh.generatedAt);
  assert.equal(body.publishedAt, publishBody.publishedAt);
  assert.equal(body.stale, false);
  assert.ok(typeof body.ageSeconds === "number" && body.ageSeconds >= 0 && body.ageSeconds < 300);
  assert.deepEqual(body.feed, fresh);
});

test("an old feed answers stale on the read and health routes, with its real age", async () => {
  const deps = await makeDeps(new FixtureFeedStore());
  const publish = await dispatch(publishReq(FEED_TOKEN, PROJECTION), deps);
  assert.equal(publish.status, 200);

  const res = await dispatch(bearerReq("/v1/feed", FEED_TOKEN), deps);
  const body = (await res.json()) as Record<string, unknown>;
  assert.equal(body.found, true);
  assert.equal(body.stale, true);
  assert.ok(typeof body.ageSeconds === "number" && body.ageSeconds > 300);

  const health = await dispatch(bearerReq("/v1/feed/health", FEED_TOKEN), deps);
  assert.equal(health.status, 200);
  const healthBody = (await health.json()) as Record<string, unknown>;
  assert.equal(healthBody.state, "stale");
  assert.equal(healthBody.generatedAt, PROJECTION.generatedAt);
  assert.deepEqual(healthBody.sections, PROJECTION.sections);
});

test("no publication answers found:false and health state absent", async () => {
  const deps = await makeDeps(new FixtureFeedStore());
  const res = await dispatch(bearerReq("/v1/feed", FEED_TOKEN), deps);
  assert.equal(res.status, 200);
  const body = (await res.json()) as Record<string, unknown>;
  assert.equal(body.found, false);
  assert.equal(body.route, FEED_ROUTE_NAME);
  assert.ok(!("feed" in body));

  const health = await dispatch(bearerReq("/v1/feed/health", FEED_TOKEN), deps);
  const healthBody = (await health.json()) as Record<string, unknown>;
  assert.equal(healthBody.state, "absent");
  assert.equal(healthBody.generatedAt, null);
  assert.equal(healthBody.ageSeconds, null);
});

test("token scoping is refused in both directions", async () => {
  const deps = await makeDeps(new FixtureFeedStore());
  const wrongDoor = await dispatch(bearerReq("/v1/feed", QUEUE_TOKEN), deps);
  assert.equal(wrongDoor.status, 403);
  assert.equal(((await wrongDoor.json()) as { error: string }).error, "service_token_route_scope");
  const wrongDoorBack = await dispatch(bearerReq("/v1/queue/health", FEED_TOKEN, { method: "POST" }), deps);
  assert.equal(wrongDoorBack.status, 403);
  assert.equal(((await wrongDoorBack.json()) as { error: string }).error, "service_token_route_scope");
});

test("no store wired fails closed with 503", async () => {
  const deps = await makeDeps();
  const res = await dispatch(bearerReq("/v1/feed", FEED_TOKEN), deps);
  assert.equal(res.status, 503);
  assert.equal(((await res.json()) as { error: string }).error, "feed_store_not_configured");
});

test("malformed publish bodies are refused before anything is written", async () => {
  const deps = await makeDeps(new FixtureFeedStore());
  for (const bad of [
    "not-an-object",
    { answers: [] },
    { generatedAt: "not-a-timestamp" },
    { generatedAt: new Date().toISOString(), answers: "nope" },
    { generatedAt: new Date().toISOString(), sections: [1, 2] },
  ]) {
    const res = await dispatch(publishReq(FEED_TOKEN, bad), deps);
    assert.equal(res.status, 400, `body ${JSON.stringify(bad)} must be refused`);
    assert.equal(((await res.json()) as { error: string }).error, "feed_publish_malformed");
  }
  const after = await dispatch(bearerReq("/v1/feed", FEED_TOKEN), deps);
  assert.equal(((await after.json()) as { found: boolean }).found, false);
});

test("a later publish replaces the earlier one whole", async () => {
  const deps = await makeDeps(new FixtureFeedStore());
  await dispatch(publishReq(FEED_TOKEN, PROJECTION), deps);
  const second = { ...PROJECTION, generatedAt: new Date().toISOString(), answers: [] };
  await dispatch(publishReq(FEED_TOKEN, second), deps);
  const res = await dispatch(bearerReq("/v1/feed", FEED_TOKEN), deps);
  const body = (await res.json()) as Record<string, unknown>;
  assert.equal(body.generatedAt, second.generatedAt);
  assert.equal(body.stale, false);
  assert.deepEqual(body.feed, second);
});

test(
  "authenticated source route returns the D1 drive-workbook register newest first",
  withDb(async (d1) => {
    d1.db.exec(`create table ainventory_sources(
    id integer primary key, name text, kind text, drive_file_id text,
    drive_modified_at text, import_batch text, imported_at text, note text
  )`);
    d1.db
      .prepare("insert into ainventory_sources values(?,?,?,?,?,?,?,?)")
      .run(
        1,
        "old workbook",
        "drive-workbook",
        "file-old",
        "2026-11-01",
        "11111111-1111-1111-1111-111111111111",
        "2026-11-01T00:00:00Z",
        null,
      );
    d1.db
      .prepare("insert into ainventory_sources values(?,?,?,?,?,?,?,?)")
      .run(
        2,
        "latest workbook",
        "drive-workbook",
        "file-latest",
        "2026-11-02",
        "22222222-2222-2222-2222-222222222222",
        "2026-11-02T00:00:00Z",
        "private note",
      );
    d1.db
      .prepare("insert into ainventory_sources values(?,?,?,?,?,?,?,?)")
      .run(3, "other source", "manual", null, null, null, null, null);
    const fixture = JSON.stringify({
      service_tokens: [
        {
          sha256: await sha256Hex(FEED_TOKEN),
          binding_id: BINDING_A,
          routes: ["feed"],
          active: true,
        },
      ],
    });
    const deps = buildDeps({ TENANCY_FIXTURE_JSON: fixture, FLEET_CONFIG_D1: d1 });
    const response = await dispatch(bearerReq("/v1/feed/ainventory-sources", FEED_TOKEN), deps);
    assert.equal(response.status, 200);
    assert.deepEqual(await response.json(), {
      route: "fleet-config-ainventory-sources",
      batches: [
        {
          id: 2,
          importBatch: "22222222-2222-2222-2222-222222222222",
          name: "latest workbook",
          importedAt: "2026-11-02T00:00:00Z",
          driveModifiedAt: "2026-11-02",
        },
        {
          id: 1,
          importBatch: "11111111-1111-1111-1111-111111111111",
          name: "old workbook",
          importedAt: "2026-11-01T00:00:00Z",
          driveModifiedAt: "2026-11-01",
        },
      ],
    });
  }),
);

test("source route refuses unauthenticated and unsupported reads", async () => {
  const fixture = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex(FEED_TOKEN),
        binding_id: BINDING_A,
        routes: ["feed"],
        active: true,
      },
    ],
  });
  const deps = buildDeps({ TENANCY_FIXTURE_JSON: fixture });
  const unauthenticated = await dispatch(new Request("https://fleet-hosted.test/v1/feed/ainventory-sources"), deps);
  assert.equal(unauthenticated.status, 401);
  const unsupported = await dispatch(
    new Request("https://fleet-hosted.test/v1/feed/ainventory-sources?sql=select%20*", {
      headers: { authorization: `Bearer ${FEED_TOKEN}` },
    }),
    deps,
  );
  assert.equal(unsupported.status, 400);
});

test("source route fails closed when the fleet-config D1 binding is absent", async () => {
  const fixture = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex(FEED_TOKEN),
        binding_id: BINDING_A,
        routes: ["feed"],
        active: true,
      },
    ],
  });
  const deps = buildDeps({ TENANCY_FIXTURE_JSON: fixture });
  const response = await dispatch(bearerReq("/v1/feed/ainventory-sources", FEED_TOKEN), deps);
  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { error: string }).error, "ainventory_source_store_not_configured");
});

test("KvFeedStore round-trips through one KV key and reads corruption as absent", async () => {
  const entries = new Map<string, string>();
  const kv: FeedKvNamespaceLike = {
    get: async (key) => entries.get(key) ?? null,
    put: async (key, value) => {
      entries.set(key, value);
    },
    delete: async (key) => {
      entries.delete(key);
    },
  };
  const store = new KvFeedStore(kv);
  assert.equal(await store.get(), null);
  const record = { publishedAt: "2026-12-01T16:14:00.000Z", feed: PROJECTION };
  await store.put(record);
  assert.deepEqual(await store.get(), record);
  assert.deepEqual([...entries.keys()], [FEED_KV_KEY]);
  entries.set(FEED_KV_KEY, "{not json");
  assert.equal(await store.get(), null);
});

test("buildDeps wires KvFeedStore iff FEED_KV is bound, agreeing with the health flag", () => {
  const kv: FeedKvNamespaceLike = {
    get: async () => null,
    put: async () => {},
    delete: async () => {},
  };
  assert.ok(buildDeps({ FEED_KV: kv }).feedStore instanceof KvFeedStore);
  assert.ok(buildDeps({}).feedStore instanceof FixtureFeedStore);
  assert.equal(configFromEnv({ FEED_KV: kv }).feedKvBound, true);
  assert.equal(configFromEnv({}).feedKvBound, false);
});
