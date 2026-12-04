// Decisions door tests (#18224). Oracles are the issue's acceptance
// criteria and the aggregator's own submit contract
// (pm-stack/aggregator/src/decisions.ts):
//   1. a set submits laptop-free and answers {setId, pageUrl,
//      created}; a re-submit of the same setId is idempotent —
//      no duplicate set, no second created event (the one
//      push-equivalent per fresh set);
//   2. refresh replaces contents, preserves the set's token and
//      pageUrl, and carries resolutions over by qid;
//   3. the page at pageUrl renders the questions for the token
//      holder only, and answers submitted on it land as
//      resolutions, first resolution wins;
//   4. the feed read-back carries resolutions in the fleet feed's
//      decisionResolutions[] record shape;
//   5. token scoping holds both directions (a queue token is
//      refused here, a decisions token is refused at the queue
//      door).
// Plus the house fail-closed posture: no credential -> 401, no
// store wired -> 503, a malformed set -> 400 before anything is
// stored, and a retired set records no further answers.

import assert from "node:assert/strict";
import { test } from "node:test";
import { sha256Hex, type AuthDeps } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import { openD1DecisionsStore } from "../src/d1-decisions-store.ts";
import {
  DECISIONS_ROUTE_NAME,
  FixtureDecisionsStore,
  type DecisionResolutionRecord,
  type StoredDecisionSet,
} from "../src/decisions-door.ts";
import { dispatch } from "../src/router.ts";
import { withDb } from "./d1-double.ts";
import { bearerReq, BINDING_A } from "./helpers.ts";

const DECISIONS_TOKEN = "svc-token-for-decisions-door-a-0123456789abcdef";
const QUEUE_TOKEN = "svc-token-for-queue-door-a-0123456789abcdef";

async function makeDeps(store?: FixtureDecisionsStore): Promise<AuthDeps> {
  const fixture = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex(DECISIONS_TOKEN),
        binding_id: BINDING_A,
        routes: ["decisions"],
        active: true,
        label: "decisions-door-test",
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
  return store ? { config, decisionsStore: store } : { config };
}

function probeSet(setId = "probe-set-1") {
  return {
    setId,
    title: "Probe set",
    items: [
      {
        ledgerId: "probe-item",
        title: "Probe item",
        links: ["https://github.com/developing-today/code/issues/18224"],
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

function submitReq(token: string, body: unknown): Request {
  return bearerReq("/v1/decisions/sets", token, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

interface SubmitAnswer {
  setId: string;
  pageUrl: string;
  created: boolean;
  refreshed?: boolean;
  route: string;
}

async function submitOk(deps: AuthDeps, body: unknown, status = 201): Promise<SubmitAnswer> {
  const res = await dispatch(submitReq(DECISIONS_TOKEN, body), deps);
  assert.equal(res.status, status, `submit status ${res.status}`);
  return (await res.json()) as SubmitAnswer;
}

test("submit creates a set and answers the submit contract", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const answer = await submitOk(deps, { decisionSet: probeSet(), source: "decisions-ledger" });
  assert.equal(answer.setId, "probe-set-1");
  assert.equal(answer.created, true);
  assert.equal(answer.route, DECISIONS_ROUTE_NAME);
  assert.match(answer.pageUrl, /^https:\/\/fleet-hosted\.test\/decisions\/probe-set-1\?t=.+/);

  const stored = await store.getSet("probe-set-1");
  assert.ok(stored);
  assert.equal(stored.title, "Probe set");
  assert.equal(stored.source, "decisions-ledger");
  assert.equal(stored.items[0]?.questions[0]?.qid, "probe-item#1");
  assert.equal(stored.items[0]?.questions[0]?.versions?.length, 1);

  const created = (await store.listEvents("probe-set-1")).filter((e) => e.kind === "set.created");
  assert.equal(created.length, 1);
});

test("the bare set shape submits too, and a missing setId is generated", async () => {
  const deps = await makeDeps(new FixtureDecisionsStore());
  const bare = await submitOk(deps, probeSet("probe-bare"));
  assert.equal(bare.setId, "probe-bare");

  const noId = probeSet();
  delete (noId as Record<string, unknown>).setId;
  const generated = await submitOk(deps, { decisionSet: noId });
  assert.match(generated.setId, /^[0-9a-f-]{36}$/);
});

test("re-submit of the same setId is idempotent: no duplicate, no second created event", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const first = await submitOk(deps, { decisionSet: probeSet() });
  const second = await submitOk(deps, { decisionSet: probeSet() }, 200);
  assert.equal(second.created, false);
  assert.equal(second.pageUrl, first.pageUrl);
  assert.equal((await store.listSets()).length, 1);
  const created = (await store.listEvents("probe-set-1")).filter((e) => e.kind === "set.created");
  assert.equal(created.length, 1);
});

test("a malformed set is refused 400 before anything is stored", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const badId = await dispatch(submitReq(DECISIONS_TOKEN, { decisionSet: probeSet("not a slug!") }), deps);
  assert.equal(badId.status, 400);

  const dupOption = probeSet();
  dupOption.items[0]!.questions[0]!.options.push({ id: "yes", label: "Duplicate" });
  const dup = await dispatch(submitReq(DECISIONS_TOKEN, { decisionSet: dupOption }), deps);
  assert.equal(dup.status, 400);

  const twoRecommended = probeSet();
  twoRecommended.items[0]!.questions[0]!.recommendedOptionIds = ["yes", "no"];
  const rec = await dispatch(submitReq(DECISIONS_TOKEN, { decisionSet: twoRecommended }), deps);
  assert.equal(rec.status, 400);

  assert.equal((await store.listSets()).length, 0);
});

test("token scoping holds in both directions", async () => {
  const deps = await makeDeps(new FixtureDecisionsStore());
  const queueAtDecisions = await dispatch(submitReq(QUEUE_TOKEN, { decisionSet: probeSet() }), deps);
  assert.equal(queueAtDecisions.status, 403);
  assert.equal(((await queueAtDecisions.json()) as { error: string }).error, "service_token_route_scope");

  const decisionsAtQueue = await dispatch(
    bearerReq("/v1/queue/health", DECISIONS_TOKEN, { method: "POST", body: "{}" }),
    deps,
  );
  assert.equal(decisionsAtQueue.status, 403);
  assert.equal(((await decisionsAtQueue.json()) as { error: string }).error, "service_token_route_scope");
});

test("no store wired fails closed with 503", async () => {
  const deps = await makeDeps();
  const res = await dispatch(submitReq(DECISIONS_TOKEN, { decisionSet: probeSet() }), deps);
  assert.equal(res.status, 503);
  assert.equal(((await res.json()) as { error: string }).error, "decisions_store_not_configured");
});

async function answerOnPage(deps: AuthDeps, pageUrl: string, submissions: unknown): Promise<Response> {
  const url = new URL(pageUrl);
  url.pathname = `${url.pathname}/answers`;
  return dispatch(
    new Request(url, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ submissions }),
    }),
    deps,
  );
}

test("the page renders for the token holder only, and its answers land as resolutions", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const answer = await submitOk(deps, { decisionSet: probeSet() });

  const page = await dispatch(new Request(answer.pageUrl), deps);
  assert.equal(page.status, 200);
  const html = await page.text();
  assert.ok(html.includes("Ship the probe?"));
  assert.ok(html.includes("Yes, ship it"));

  const wrongToken = await dispatch(new Request(answer.pageUrl.replace(/t=.+$/, "t=wrong")), deps);
  assert.equal(wrongToken.status, 403);
  assert.ok(!(await wrongToken.text()).includes("Ship the probe?"));

  const posted = await answerOnPage(deps, answer.pageUrl, [
    { ledgerId: "probe-item", qid: "probe-item#1", kind: "answered", optionId: "yes" },
  ]);
  assert.equal(posted.status, 200);
  const outcomes = ((await posted.json()) as { outcomes: { qid: string; applied: boolean }[] }).outcomes;
  assert.deepEqual(outcomes, [{ qid: "probe-item#1", applied: true }]);

  // Read back through the door: the stored set carries the ruling.
  const readBack = await dispatch(bearerReq("/v1/decisions/sets/probe-set-1", DECISIONS_TOKEN), deps);
  assert.equal(readBack.status, 200);
  const readBody = (await readBack.json()) as { pageUrl: string; set: StoredDecisionSet };
  assert.equal(readBody.pageUrl, answer.pageUrl);
  const resolution = readBody.set.items[0]?.questions[0]?.resolution;
  assert.equal(resolution?.kind, "answered");
  assert.equal(resolution?.optionId, "yes");
  assert.equal(resolution?.optionLabel, "Yes, ship it");
  assert.equal(resolution?.via, "decisions-page");
  assert.ok(!("token" in readBody.set));

  // And through the feed, in the decisionResolutions[] record shape.
  const feed = await dispatch(bearerReq("/v1/decisions/feed", DECISIONS_TOKEN), deps);
  assert.equal(feed.status, 200);
  const feedBody = (await feed.json()) as { decisionResolutions: DecisionResolutionRecord[] };
  assert.equal(feedBody.decisionResolutions.length, 1);
  const record = feedBody.decisionResolutions[0]!;
  assert.equal(record.setId, "probe-set-1");
  assert.equal(record.ledgerId, "probe-item");
  assert.equal(record.qid, "probe-item#1");
  assert.equal(record.questionIndex, 1);
  assert.equal(record.kind, "answered");
  assert.equal(record.optionLabel, "Yes, ship it");
  assert.equal(record.via, "decisions-page");
});

test("first resolution wins: a second answer to a resolved question changes nothing", async () => {
  const deps = await makeDeps(new FixtureDecisionsStore());
  const answer = await submitOk(deps, { decisionSet: probeSet() });
  await answerOnPage(deps, answer.pageUrl, [
    { ledgerId: "probe-item", qid: "probe-item#1", kind: "answered", optionId: "yes" },
  ]);
  const second = await answerOnPage(deps, answer.pageUrl, [
    { ledgerId: "probe-item", qid: "probe-item#1", kind: "answered", optionId: "no" },
  ]);
  const outcomes = ((await second.json()) as { outcomes: { applied: boolean; reason?: string }[] }).outcomes;
  assert.deepEqual(outcomes, [{ qid: "probe-item#1", applied: false, reason: "already-resolved" }]);

  const feed = await dispatch(bearerReq("/v1/decisions/feed", DECISIONS_TOKEN), deps);
  const records = ((await feed.json()) as { decisionResolutions: DecisionResolutionRecord[] }).decisionResolutions;
  assert.equal(records.length, 1);
  assert.equal(records[0]?.optionId, "yes");
});

test("a single-mode question refuses two picked options; a defer records its lean and guide", async () => {
  const deps = await makeDeps(new FixtureDecisionsStore());
  const answer = await submitOk(deps, { decisionSet: probeSet() });
  const tooMany = await answerOnPage(deps, answer.pageUrl, [
    { ledgerId: "probe-item", qid: "probe-item#1", kind: "answered", optionIds: ["yes", "no"] },
  ]);
  const outcomes = ((await tooMany.json()) as { outcomes: { applied: boolean; reason?: string }[] }).outcomes;
  assert.deepEqual(outcomes, [{ qid: "probe-item#1", applied: false, reason: "too-many-options" }]);

  const deferred = await answerOnPage(deps, answer.pageUrl, [
    { ledgerId: "probe-item", qid: "probe-item#1", kind: "deferred", lean: "approve", optionId: "yes" },
  ]);
  assert.equal(((await deferred.json()) as { outcomes: { applied: boolean }[] }).outcomes[0]?.applied, true);
  const feed = await dispatch(bearerReq("/v1/decisions/feed", DECISIONS_TOKEN), deps);
  const record = ((await feed.json()) as { decisionResolutions: DecisionResolutionRecord[] }).decisionResolutions[0]!;
  assert.equal(record.kind, "deferred");
  assert.equal(record.lean, "approve");
  assert.equal(record.optionLabel, "Yes, ship it");
});

test("refresh replaces contents, preserves pageUrl, and carries resolutions by qid", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const first = await submitOk(deps, { decisionSet: probeSet() });
  await answerOnPage(deps, first.pageUrl, [
    { ledgerId: "probe-item", qid: "probe-item#1", kind: "answered", optionId: "no" },
  ]);

  const changed = probeSet();
  changed.title = "Probe set, refreshed";
  changed.items[0]!.questions.push({
    question: "A second question?",
    options: [{ id: "ok", label: "OK" }],
  });
  const refreshed = await submitOk(deps, { decisionSet: changed, refresh: true }, 200);
  assert.equal(refreshed.created, false);
  assert.equal(refreshed.refreshed, true);
  assert.equal(refreshed.pageUrl, first.pageUrl);

  const stored = await store.getSet("probe-set-1");
  assert.equal(stored?.title, "Probe set, refreshed");
  const questions = stored?.items[0]?.questions ?? [];
  assert.equal(questions.length, 2);
  assert.equal(questions[0]?.resolution?.optionId, "no");
  assert.equal(questions[0]?.versions?.length, 1);
  assert.equal(questions[1]?.resolution, undefined);

  // Refreshing an unknown setId is a normal create.
  const fresh = await submitOk(deps, { decisionSet: probeSet("probe-fresh"), refresh: true });
  assert.equal(fresh.created, true);
});

test("retire closes the set: the page records nothing more, the record stays", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const answer = await submitOk(deps, { decisionSet: probeSet() });

  const retire = await dispatch(
    bearerReq("/v1/decisions/sets/probe-set-1/retire", DECISIONS_TOKEN, { method: "POST", body: "{}" }),
    deps,
  );
  assert.equal(retire.status, 200);
  assert.equal(((await retire.json()) as { retired: boolean }).retired, true);

  const late = await answerOnPage(deps, answer.pageUrl, [
    { ledgerId: "probe-item", qid: "probe-item#1", kind: "answered", optionId: "yes" },
  ]);
  assert.equal(late.status, 410);

  const again = await dispatch(
    bearerReq("/v1/decisions/sets/probe-set-1/retire", DECISIONS_TOKEN, { method: "POST", body: "{}" }),
    deps,
  );
  assert.equal(again.status, 200);
  assert.ok((await store.getSet("probe-set-1"))?.retiredAt);
});

test("the D1 store carries the whole flow and survives a fresh instance", async () => {
  await withDb(async (d1) => {
    const deps = await makeDeps();
    deps.decisionsStore = openD1DecisionsStore(d1);
    const answer = await submitOk(deps, { decisionSet: probeSet() });
    const posted = await answerOnPage(deps, answer.pageUrl, [
      { ledgerId: "probe-item", qid: "probe-item#1", kind: "answered", optionId: "yes", freeText: "go" },
    ]);
    assert.equal(posted.status, 200);

    const reopened = openD1DecisionsStore(d1);
    const stored = await reopened.getSet("probe-set-1");
    assert.equal(stored?.items[0]?.questions[0]?.resolution?.freeText, "go");
    const created = (await reopened.listEvents("probe-set-1")).filter((e) => e.kind === "set.created");
    assert.equal(created.length, 1);
    assert.equal((await reopened.listSets()).length, 1);
  })();
});
