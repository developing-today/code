// Decision-events push tests (#18231 item 3). Oracles are the
// issue's item-3 requirement — a fresh door set records exactly one
// set.created event (the push-equivalent); wire the actual phone
// push to that event so a door-raised batch notifies like an
// aggregator-raised one — and the aggregator's own contracts:
//   - the event log's set.created type and one-push-per-set
//     candidation (pm-stack/aggregator/src/decision-events.ts,
//     src/notifications.ts #8766);
//   - the sync leg's webhook wire contract: POST {events:[event]}
//     to the configured webhook URL with the Bearer shared secret,
//     a 200 answer of {inserted, errors?}, per-event rejections
//     named by index (pm-stack/aggregator/src/
//     decision-events-sync.ts postDecisionEventsWebhook).
//   1. the projection is a set.created wire event carrying title,
//      source and item/question counts — never the set's page
//      token, never question text;
//   2. a fresh submit ships exactly one push; an idempotent
//      re-submit and a refresh ship none (no second set.created
//      exists to push);
//   3. the push is fail-soft: a notifier failure never fails the
//      submit, and the outcome is a door event either way
//      (push.published / push.publish_failed);
//   4. with no notifier wired, the door behaves exactly as before
//      (no push events);
//   5. the HTTP notifier POSTs the projected event to the webhook
//      URL as-is with the Bearer secret, returns the inserted
//      count, and throws on a non-200, a malformed answer, or a
//      per-event rejection.

import assert from "node:assert/strict";
import { test } from "node:test";
import { sha256Hex, type AuthDeps } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import {
  httpDecisionEventsPushNotifier,
  toSetCreatedEvent,
  type DecisionEventsPushNotifier,
  type DecisionSetWireEvent,
  type PublishableSet,
  type PushSetCreatedResult,
} from "../src/decision-events-publish.ts";
import { FixtureDecisionsStore, type StoredDecisionSet } from "../src/decisions-door.ts";
import { dispatch } from "../src/router.ts";
import { bearerReq, BINDING_A } from "./helpers.ts";

const DECISIONS_TOKEN = "<redacted>";

class FakeNotifier implements DecisionEventsPushNotifier {
  readonly sets: (PublishableSet & { source?: string })[] = [];
  fail = false;
  async notifySetCreated(set: PublishableSet & { source?: string }): Promise<PushSetCreatedResult> {
    if (this.fail) throw new Error("decision-events worker unreachable");
    this.sets.push(JSON.parse(JSON.stringify(set)) as PublishableSet & { source?: string });
    return { setId: set.setId, inserted: 1 };
  }
}

async function makeDeps(store: FixtureDecisionsStore, notifier?: DecisionEventsPushNotifier): Promise<AuthDeps> {
  const fixture = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex(DECISIONS_TOKEN),
        binding_id: BINDING_A,
        routes: ["decisions"],
        active: true,
        label: "decisions-door-push-test",
      },
    ],
  });
  const config = configFromEnv({ TENANCY_FIXTURE_JSON: fixture });
  return notifier
    ? { config, decisionsStore: store, decisionEventsPush: notifier }
    : { config, decisionsStore: store };
}

function probeSet(setId = "probe-set-1") {
  return {
    setId,
    title: "Probe set",
    items: [
      {
        ledgerId: "probe-item",
        title: "Probe item",
        links: ["https://github.com/developing-today/code/issues/18231"],
        questions: [
          {
            question: "Ship the probe?",
            options: [
              { id: "yes", label: "Yes, ship it" },
              { id: "no", label: "No" },
            ],
            recommendedOptionIds: ["yes"],
          },
        ],
      },
    ],
  };
}

function submitReq(body: unknown): Request {
  return bearerReq("/v1/decisions/sets", DECISIONS_TOKEN, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

test("the projection is a set.created wire event with counts only — no token, no question text", () => {
  const set: StoredDecisionSet = {
    setId: "s1",
    title: "T",
    token: "<MASKED_SECRET_001>",
    createdAt: "2026-12-01T00:00:00.000Z",
    source: "decisions-ledger",
    items: [
      {
        ledgerId: "item-1",
        title: "Item",
        group: "g",
        links: [],
        questions: [
          { qid: "item-1#1", question: "The owner's question wording?", options: [{ id: "a", label: "A" }] },
          { qid: "item-1#2", question: "Second question?", options: [{ id: "b", label: "B" }] },
        ],
      },
    ],
  };
  const event = toSetCreatedEvent(set, "evt-1", "2026-12-01T00:00:01.000Z");
  assert.equal(event.type, "set.created");
  assert.equal(event.setId, "s1");
  assert.equal(event.questionRef, null);
  assert.equal(event.eventId, "evt-1");
  assert.equal(event.ts, "2026-12-01T00:00:01.000Z");
  assert.deepEqual(event.payload, { title: "T", source: "decisions-ledger", items: 1, questions: 2 });
  const serialized = JSON.stringify(event);
  assert.ok(!serialized.includes("page-secret-token"));
  assert.ok(!serialized.includes("The owner's question wording?"));
  assert.ok(!serialized.includes("Second question?"));
});

test("a fresh submit ships exactly one push; an idempotent re-submit and a refresh ship none", async () => {
  const store = new FixtureDecisionsStore();
  const notifier = new FakeNotifier();
  const deps = await makeDeps(store, notifier);

  const created = await dispatch(submitReq({ decisionSet: probeSet() }), deps);
  assert.equal(created.status, 201);
  assert.equal(notifier.sets.length, 1);
  assert.equal(notifier.sets[0]?.setId, "probe-set-1");

  const again = await dispatch(submitReq({ decisionSet: probeSet() }), deps);
  assert.equal(again.status, 200);
  assert.equal(notifier.sets.length, 1);

  const refreshed = await dispatch(submitReq({ decisionSet: probeSet(), refresh: true }), deps);
  assert.equal(refreshed.status, 200);
  assert.equal(notifier.sets.length, 1);

  const kinds = (await store.listEvents("probe-set-1")).map((e) => e.kind);
  assert.deepEqual(kinds, ["set.created", "push.published", "set.refreshed"]);
});

test("a notifier failure never fails the submit and is recorded as push.publish_failed", async () => {
  const store = new FixtureDecisionsStore();
  const notifier = new FakeNotifier();
  notifier.fail = true;
  const deps = await makeDeps(store, notifier);

  const created = await dispatch(submitReq({ decisionSet: probeSet() }), deps);
  assert.equal(created.status, 201);
  const kinds = (await store.listEvents("probe-set-1")).map((e) => e.kind);
  assert.deepEqual(kinds, ["set.created", "push.publish_failed"]);
});

test("with no notifier wired the door records no push events", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const created = await dispatch(submitReq({ decisionSet: probeSet() }), deps);
  assert.equal(created.status, 201);
  const kinds = (await store.listEvents("probe-set-1")).map((e) => e.kind);
  assert.deepEqual(kinds, ["set.created"]);
});

test("the HTTP notifier POSTs {events:[set.created]} to the webhook URL as-is with the Bearer secret", async () => {
  const calls: { url: string; init?: RequestInit }[] = [];
  const notifier = httpDecisionEventsPushNotifier({
    webhookUrl: "https://decision-events.example/events",
    webhookSecret: "shared-secret",
    eventIdFn: () => "evt-fixed",
    nowFn: () => "2026-12-01T02:00:00.000Z",
    fetchFn: async (url, init) => {
      calls.push({ url, init });
      return new Response(JSON.stringify({ accepted: 1, inserted: 1, duplicates: 0 }), { status: 200 });
    },
  });
  const set: PublishableSet & { source?: string } = {
    setId: "s9",
    title: "Nine",
    token: "tok-never-sent",
    createdAt: "2026-12-01T01:00:00.000Z",
    source: "decisions-ledger",
    items: [],
  };
  const r = await notifier.notifySetCreated(set);
  assert.equal(r.inserted, 1);
  assert.equal(calls.length, 1);
  assert.equal(calls[0]?.url, "https://decision-events.example/events");
  const init = calls[0]?.init as RequestInit;
  assert.equal(init.method, "POST");
  assert.equal((init.headers as Record<string, string>).Authorization, "Bearer shared-secret");
  const body = JSON.parse(init.body as string) as { events: DecisionSetWireEvent[] };
  assert.equal(body.events.length, 1);
  assert.equal(body.events[0]?.type, "set.created");
  assert.equal(body.events[0]?.eventId, "evt-fixed");
  assert.equal(body.events[0]?.ts, "2026-12-01T02:00:00.000Z");
  assert.ok(!(init.body as string).includes("tok-never-sent"));
});

test("the HTTP notifier throws on a non-200, a malformed answer, and a per-event rejection", async () => {
  const set: PublishableSet = { setId: "s9", title: "Nine", createdAt: "2026-12-01T01:00:00.000Z", items: [] };
  const base = { webhookUrl: "https://decision-events.example/events", webhookSecret: "shared-secret" };
  await assert.rejects(
    httpDecisionEventsPushNotifier({
      ...base,
      fetchFn: async () => new Response("down", { status: 503 }),
    }).notifySetCreated(set),
    /HTTP 503/,
  );
  await assert.rejects(
    httpDecisionEventsPushNotifier({
      ...base,
      fetchFn: async () => new Response(JSON.stringify({ accepted: 1 }), { status: 200 }),
    }).notifySetCreated(set),
    /malformed response/,
  );
  await assert.rejects(
    httpDecisionEventsPushNotifier({
      ...base,
      fetchFn: async () =>
        new Response(JSON.stringify({ inserted: 0, errors: [{ index: 0, error: "bad event" }] }), { status: 200 }),
    }).notifySetCreated(set),
    /rejected: bad event/,
  );
});
