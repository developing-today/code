// Decision-events publishing tests (#18231 item 2). Oracles are the
// issue's item-2 requirement — door-created sets publish the same
// way aggregator-synced sets do, so they appear on the console
// Questions surface — and the decision-events Worker's definitions
// contract (pm-stack/decision-events-worker/src/definitions.ts):
//   1. the projection carries items/questions/options and a
//      resolution's kind + chosen labels, and NEVER the set's page
//      token or a resolution's free text (freeText / customAnswer /
//      note / comment);
//   2. a fresh submit publishes exactly once; an idempotent
//      re-submit publishes nothing more; a refresh re-publishes;
//   3. an answer recorded on the set page re-publishes, so the
//      edge's copy gains the resolution summary;
//   4. publishing is fail-soft: a publisher failure never fails the
//      submit, and the outcome is a door event either way
//      (definitions.published / definitions.publish_failed);
//   5. with no publisher wired, the door behaves exactly as before
//      (no publish events);
//   6. the HTTP publisher PUTs the projected document to
//      <base>/sets/<setId>/definitions with the Bearer secret, and
//      derives the base from a webhook URL the way the aggregator's
//      push does.

import assert from "node:assert/strict";
import { test } from "node:test";
import { sha256Hex, type AuthDeps } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import {
  definitionsPublishedAt,
  httpDecisionEventsPublisher,
  toSetDefinitions,
  workerBaseFromWebhookUrl,
  type DecisionEventsPublisher,
  type PublishableSet,
  type PushDefinitionsResult,
} from "../src/decision-events-publish.ts";
import { FixtureDecisionsStore, type StoredDecisionSet } from "../src/decisions-door.ts";
import { dispatch } from "../src/router.ts";
import { bearerReq, BINDING_A } from "./helpers.ts";

const DECISIONS_TOKEN = "decisions-test-" + "token";

class FakePublisher implements DecisionEventsPublisher {
  readonly sets: PublishableSet[] = [];
  fail = false;
  async publishDefinitions(set: PublishableSet): Promise<PushDefinitionsResult> {
    if (this.fail) throw new Error("definitions worker unreachable");
    this.sets.push(JSON.parse(JSON.stringify(set)) as PublishableSet);
    const questions = set.items.reduce((n, i) => n + i.questions.length, 0);
    return { setId: set.setId, unchanged: false, questions };
  }
}

async function makeDeps(store: FixtureDecisionsStore, publisher?: DecisionEventsPublisher): Promise<AuthDeps> {
  const fixture = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex(DECISIONS_TOKEN),
        binding_id: BINDING_A,
        routes: ["decisions"],
        active: true,
        label: "decisions-door-publish-test",
      },
    ],
  });
  const config = configFromEnv({ TENANCY_FIXTURE_JSON: fixture });
  return publisher ? { config, decisionsStore: store, decisionEvents: publisher } : { config, decisionsStore: store };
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

test("the projection drops the page token and every resolution free-text field", async () => {
  const store = new FixtureDecisionsStore();
  const set: StoredDecisionSet = {
    setId: "s1",
    title: "T",
    token: "<MASKED_SECRET_001>",
    createdAt: "2026-12-01T00:00:00.000Z",
    source: "test",
    items: [
      {
        ledgerId: "item-1",
        title: "Item",
        group: "g",
        links: [],
        questions: [
          {
            qid: "item-1#1",
            question: "Q?",
            options: [{ id: "a", label: "A" }],
            resolution: {
              kind: "answered",
              optionId: "a",
              optionLabel: "A",
              freeText: "the owner's own words",
              customAnswer: "a custom answer",
              note: "a private note",
              comment: "a private comment",
              at: "2026-12-01T01:00:00.000Z",
              via: "decisions-page",
            },
          },
        ],
      },
    ],
  };
  await store.putSet(set);
  const doc = toSetDefinitions(set, definitionsPublishedAt(set));
  const serialized = JSON.stringify(doc);
  assert.ok(!serialized.includes("page-secret-token"));
  assert.ok(!serialized.includes("the owner's own words"));
  assert.ok(!serialized.includes("a custom answer"));
  assert.ok(!serialized.includes("a private note"));
  assert.ok(!serialized.includes("a private comment"));
  assert.equal(doc.publishedAt, "2026-12-01T01:00:00.000Z");
  assert.equal(doc.items[0]?.questions[0]?.resolution?.kind, "answered");
  assert.equal(doc.items[0]?.questions[0]?.resolution?.optionLabel, "A");
});

test("a fresh submit publishes once; an idempotent re-submit does not publish again; a refresh re-publishes", async () => {
  const store = new FixtureDecisionsStore();
  const publisher = new FakePublisher();
  const deps = await makeDeps(store, publisher);

  const created = await dispatch(submitReq({ decisionSet: probeSet() }), deps);
  assert.equal(created.status, 201);
  assert.equal(publisher.sets.length, 1);
  assert.equal(publisher.sets[0]?.setId, "probe-set-1");

  const again = await dispatch(submitReq({ decisionSet: probeSet() }), deps);
  assert.equal(again.status, 200);
  assert.equal(publisher.sets.length, 1);

  const refreshed = await dispatch(submitReq({ decisionSet: probeSet(), refresh: true }), deps);
  assert.equal(refreshed.status, 200);
  assert.equal(publisher.sets.length, 2);

  const kinds = (await store.listEvents("probe-set-1")).map((e) => e.kind);
  assert.deepEqual(kinds, ["set.created", "definitions.published", "set.refreshed", "definitions.published"]);
});

test("an answer on the set page re-publishes with the resolution summary", async () => {
  const store = new FixtureDecisionsStore();
  const publisher = new FakePublisher();
  const deps = await makeDeps(store, publisher);

  const created = await dispatch(submitReq({ decisionSet: probeSet() }), deps);
  const { pageUrl } = (await created.json()) as { pageUrl: string };
  assert.equal(publisher.sets.length, 1);

  const url = new URL(pageUrl);
  url.pathname = `${url.pathname}/answers`;
  const posted = await dispatch(
    new Request(url, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        submissions: [{ ledgerId: "probe-item", qid: "probe-item#1", kind: "answered", optionId: "yes" }],
      }),
    }),
    deps,
  );
  assert.equal(posted.status, 200);
  assert.equal(publisher.sets.length, 2);
  const republished = toSetDefinitions(publisher.sets[1]!, definitionsPublishedAt(publisher.sets[1]!));
  assert.equal(republished.items[0]?.questions[0]?.resolution?.optionId, "yes");
  assert.equal(republished.items[0]?.questions[0]?.resolution?.optionLabel, "Yes, ship it");
});

test("a publisher failure never fails the submit and is recorded as a door event", async () => {
  const store = new FixtureDecisionsStore();
  const publisher = new FakePublisher();
  publisher.fail = true;
  const deps = await makeDeps(store, publisher);

  const created = await dispatch(submitReq({ decisionSet: probeSet() }), deps);
  assert.equal(created.status, 201);
  const kinds = (await store.listEvents("probe-set-1")).map((e) => e.kind);
  assert.deepEqual(kinds, ["set.created", "definitions.publish_failed"]);
});

test("with no publisher wired the door records no publish events", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const created = await dispatch(submitReq({ decisionSet: probeSet() }), deps);
  assert.equal(created.status, 201);
  const kinds = (await store.listEvents("probe-set-1")).map((e) => e.kind);
  assert.deepEqual(kinds, ["set.created"]);
});

test("the HTTP publisher PUTs the projected document with the Bearer secret", async () => {
  const calls: { url: string; init?: RequestInit }[] = [];
  const publisher = httpDecisionEventsPublisher({
    webhookUrl: "https://decision-events.example/events",
    webhookSecret: "test-webhook-" + "secret",
    fetchFn: async (url, init) => {
      calls.push({ url, init });
      return new Response(JSON.stringify({ unchanged: false, questions: 1 }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    },
  });
  assert.equal(workerBaseFromWebhookUrl("https://decision-events.example/events"), "https://decision-events.example");
  assert.equal(workerBaseFromWebhookUrl("https://decision-events.example/"), "https://decision-events.example");

  const set: PublishableSet = {
    setId: "s9",
    title: "T",
    token: "<MASKED_SECRET_003>",
    createdAt: "2026-12-01T00:00:00.000Z",
    items: [
      {
        ledgerId: "i1",
        title: "Item",
        group: "g",
        links: [],
        questions: [{ qid: "i1#1", question: "Q?", options: [{ id: "a", label: "A" }] }],
      },
    ],
  };
  const result = await publisher.publishDefinitions(set);
  assert.deepEqual(result, { setId: "s9", unchanged: false, questions: 1 });
  assert.equal(calls.length, 1);
  assert.equal(calls[0]?.url, "https://decision-events.example/sets/s9/definitions");
  assert.equal(calls[0]?.init?.method, "PUT");
  const headers = calls[0]?.init?.headers as Record<string, string>;
  assert.equal(headers.Authorization, "Bearer " + "test-webhook-" + "secret");
  const body = JSON.parse(String(calls[0]?.init?.body)) as PublishableSet & { token?: string };
  assert.equal(body.setId, "s9");
  assert.ok(!("token" in body));
});
