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
  canonicalJson,
  contentHashHex,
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

// ---------------------------------------------------------------------
// The decisions-store Cloudflare migration (2026-12-10): import,
// drafts and the set index. Oracles are DESIGN decision 2 as
// refined against the live stores: a fresh setId imports verbatim
// (token, createdAt, source, resolutions); a dual-held setId is a
// resolution merge into the door's live record, never a
// replacement; drafts round-trip verbatim; the index never
// carries a token.

const IMPORT_TOKEN = "fixture-page-token-for-imported-set-0001";
const DOOR_COPY_TOKEN = "fixture-page-token-for-door-copy-0002";

function importRecord(setId = "imported-set-1") {
  return {
    setId,
    title: "Imported set",
    token: IMPORT_TOKEN,
    createdAt: "2026-11-13T09:00:00.000Z",
    source: "pm-aggregator",
    items: [
      {
        ledgerId: "imported-item",
        title: "Imported item",
        group: "Decisions",
        links: ["https://github.com/developing-today/code/issues/18231"],
        questions: [
          {
            qid: "imported-item#1",
            question: "Was this decided on the laptop?",
            options: [
              { id: "yes", label: "Yes" },
              { id: "no", label: "No" },
            ],
            resolution: {
              kind: "answered",
              optionId: "yes",
              optionLabel: "Yes",
              optionIds: ["yes"],
              optionLabels: ["Yes"],
              at: "2026-11-13T10:00:00.000Z",
              via: "decisions-page",
            },
          },
          {
            qid: "imported-item#2",
            question: "Still open?",
            options: [{ id: "ok", label: "OK" }],
          },
        ],
      },
    ],
  };
}

type ImportRecord = ReturnType<typeof importRecord>;

function importReq(body: unknown): Request {
  return bearerReq("/v1/decisions/import", DECISIONS_TOKEN, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

interface ImportAnswer {
  setId: string;
  result: string;
  resolutionsCopied?: number;
  conflicts?: { ledgerId: string; qid: string }[];
  items: number;
  questions: number;
  resolved: number;
}

/** Deps with a recording decision-events publisher, so a test can
 * prove the import attempted the same publish a raise performs. */
async function makeImportDeps(store: FixtureDecisionsStore): Promise<{ deps: AuthDeps; published: string[] }> {
  const deps = await makeDeps(store);
  const published: string[] = [];
  deps.decisionEvents = {
    publishDefinitions: async (set) => {
      published.push(set.setId);
      return { setId: set.setId, unchanged: false, questions: 2 };
    },
  };
  return { deps, published };
}

test("import stores a full record verbatim: token, createdAt, source and resolutions", async () => {
  const store = new FixtureDecisionsStore();
  const { deps, published } = await makeImportDeps(store);
  const record = importRecord();
  const res = await dispatch(importReq(record), deps);
  assert.equal(res.status, 201);
  const answer = (await res.json()) as ImportAnswer;
  assert.equal(answer.result, "imported");
  assert.deepEqual(
    { items: answer.items, questions: answer.questions, resolved: answer.resolved },
    { items: 1, questions: 2, resolved: 1 },
  );

  // Verbatim: the stored record is the record that was sent.
  const stored = await store.getSet("imported-set-1");
  assert.deepEqual(JSON.parse(JSON.stringify(stored)), record);
  assert.equal(stored?.token, IMPORT_TOKEN);

  // The imported token is the page authority: existing links work.
  const page = await dispatch(
    new Request(`https://fleet-hosted.test/decisions/imported-set-1?t=${IMPORT_TOKEN}`),
    deps,
  );
  assert.equal(page.status, 200);
  assert.ok((await page.text()).includes("Was this decided on the laptop?"));

  // The imported resolution joins the feed read-back.
  const feed = await dispatch(bearerReq("/v1/decisions/feed", DECISIONS_TOKEN), deps);
  const records = ((await feed.json()) as { decisionResolutions: DecisionResolutionRecord[] }).decisionResolutions;
  assert.equal(records.length, 1);
  assert.equal(records[0]?.setId, "imported-set-1");
  assert.equal(records[0]?.optionId, "yes");

  // One set.imported event: content hash + counts, never the token.
  const events = (await store.listEvents("imported-set-1")).filter((e) => e.kind === "set.imported");
  assert.equal(events.length, 1);
  assert.match(events[0]!.record.contentHash as string, /^[0-9a-f]{64}$/);
  assert.equal(events[0]!.record.resolved, 1);
  assert.ok(!JSON.stringify(events[0]).includes(IMPORT_TOKEN));

  // Definitions publishing was attempted through the raise seam.
  assert.deepEqual(published, ["imported-set-1"]);
});

test("import is idempotent: identical content answers exists, with no second event or publish", async () => {
  const store = new FixtureDecisionsStore();
  const { deps, published } = await makeImportDeps(store);
  const first = await dispatch(importReq(importRecord()), deps);
  assert.equal(first.status, 201);
  const second = await dispatch(importReq({ decisionSet: importRecord() }), deps);
  assert.equal(second.status, 200);
  assert.equal(((await second.json()) as ImportAnswer).result, "exists");
  assert.equal((await store.listSets()).length, 1);
  assert.equal((await store.listEvents("imported-set-1")).filter((e) => e.kind === "set.imported").length, 1);
  assert.deepEqual(published, ["imported-set-1"]);
});

test("canonical content comparison ignores key order", async () => {
  const a = { b: 1, a: { d: [1, 2], c: "x" } };
  const b = { a: { c: "x", d: [1, 2] }, b: 1 };
  assert.equal(canonicalJson(a), canonicalJson(b));
  assert.equal(await contentHashHex(a), await contentHashHex(b));
});

test("a malformed import record is refused 400 before anything is stored", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);

  const noToken = importRecord("bad-no-token") as unknown as Record<string, unknown>;
  delete noToken.token;
  const res1 = await dispatch(importReq(noToken), deps);
  assert.equal(res1.status, 400);
  assert.equal(((await res1.json()) as { error: string }).error, "decision_set_import_invalid");

  const badResolution = importRecord("bad-resolution");
  (badResolution.items[0]!.questions[0]!.resolution as { kind: string }).kind = "shrugged";
  const res2 = await dispatch(importReq(badResolution), deps);
  assert.equal(res2.status, 400);

  const noQid = importRecord("bad-no-qid");
  delete (noQid.items[0]!.questions[0] as Record<string, unknown>).qid;
  const res3 = await dispatch(importReq(noQid), deps);
  assert.equal(res3.status, 400);

  assert.equal((await store.listSets()).length, 0);
});

/** A dual-held pair: the door's live copy (its own token and
 * createdAt, no resolutions) and the laptop's copy of the same
 * setId (older token/createdAt, one resolution). */
function dualHeld(): { door: StoredDecisionSet; laptop: StoredDecisionSet } {
  const laptop = importRecord("dual-held-set") as unknown as StoredDecisionSet;
  const door = JSON.parse(JSON.stringify(laptop)) as StoredDecisionSet;
  door.token = DOOR_COPY_TOKEN;
  door.createdAt = "2026-12-02T09:00:00.000Z";
  delete door.items[0]!.questions[0]!.resolution;
  return { door, laptop };
}

test("dual-held merge: a laptop-only resolution is copied; the door token and createdAt stand", async () => {
  const store = new FixtureDecisionsStore();
  const { deps, published } = await makeImportDeps(store);
  const { door, laptop } = dualHeld();
  await store.putSet(door);

  const res = await dispatch(importReq(laptop), deps);
  assert.equal(res.status, 200);
  const answer = (await res.json()) as ImportAnswer;
  assert.equal(answer.result, "merged");
  assert.equal(answer.resolutionsCopied, 1);
  assert.deepEqual(answer.conflicts, []);

  const stored = await store.getSet("dual-held-set");
  assert.equal(stored?.token, DOOR_COPY_TOKEN);
  assert.equal(stored?.createdAt, "2026-12-02T09:00:00.000Z");
  assert.equal(stored?.title, "Imported set");
  assert.deepEqual(stored?.items[0]?.questions[0]?.resolution, laptop.items[0]!.questions[0]!.resolution);
  assert.equal(stored?.items[0]?.questions[1]?.resolution, undefined);

  const events = (await store.listEvents("dual-held-set")).filter((e) => e.kind === "set.imported");
  assert.equal(events.length, 1);
  assert.equal(events[0]!.record.merged, true);
  assert.equal(events[0]!.record.resolutionsCopied, 1);
  assert.equal(events[0]!.record.conflicts, 0);
  assert.ok(!JSON.stringify(events[0]).includes(DOOR_COPY_TOKEN));
  assert.deepEqual(published, ["dual-held-set"]);
});

test("dual-held merge: a differing door resolution is kept and reported; the rest still copy", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const { door, laptop } = dualHeld();
  const doorResolution = {
    kind: "answered" as const,
    optionId: "no",
    optionLabel: "No",
    optionIds: ["no"],
    optionLabels: ["No"],
    at: "2026-12-03T10:00:00.000Z",
    via: "decisions-page",
  };
  door.items[0]!.questions[0]!.resolution = doorResolution;
  await store.putSet(door);
  // The laptop also resolved the second question, which the door
  // has not: that copy is not in conflict and must land.
  const laptopQ2 = {
    kind: "answered" as const,
    optionId: "ok",
    optionLabel: "OK",
    at: "2026-11-13T11:00:00.000Z",
    via: "decisions-page",
  };
  laptop.items[0]!.questions[1]!.resolution = laptopQ2;

  const res = await dispatch(importReq(laptop), deps);
  assert.equal(res.status, 200);
  const answer = (await res.json()) as ImportAnswer;
  assert.equal(answer.result, "merged");
  assert.equal(answer.resolutionsCopied, 1);
  assert.deepEqual(answer.conflicts, [{ ledgerId: "imported-item", qid: "imported-item#1" }]);

  const stored = await store.getSet("dual-held-set");
  assert.deepEqual(stored?.items[0]?.questions[0]?.resolution, doorResolution);
  assert.deepEqual(stored?.items[0]?.questions[1]?.resolution, laptopQ2);
  assert.equal(stored?.token, DOOR_COPY_TOKEN);
});

test("dual-held with only non-resolution differences answers exists and changes nothing", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const { door, laptop } = dualHeld();
  delete laptop.items[0]!.questions[0]!.resolution;
  await store.putSet(door);

  const res = await dispatch(importReq(laptop), deps);
  assert.equal(res.status, 200);
  assert.equal(((await res.json()) as ImportAnswer).result, "exists");
  const stored = await store.getSet("dual-held-set");
  assert.deepEqual(JSON.parse(JSON.stringify(stored)), JSON.parse(JSON.stringify(door)));
  assert.equal((await store.listEvents("dual-held-set")).filter((e) => e.kind === "set.imported").length, 0);
});

const CHUNK_TOKEN = "fixture-page-token-for-chunked-set-0003";

function chunkedRecord(setId = "chunked-set-1") {
  const item = (n: number, resolved: boolean) => ({
    ledgerId: `chunk-item-${n}`,
    title: `Chunk item ${n}`,
    group: "Decisions",
    links: [] as string[],
    questions: [
      {
        qid: `chunk-item-${n}#1`,
        question: `Chunk question ${n}?`,
        options: [{ id: "yes", label: "Yes" }],
        ...(resolved
          ? {
              resolution: {
                kind: "answered",
                optionId: "yes",
                optionLabel: "Yes",
                at: "2026-11-13T10:00:00.000Z",
                via: "decisions-page",
              },
            }
          : {}),
      },
    ],
  });
  return {
    setId,
    title: "Chunked set",
    token: CHUNK_TOKEN,
    createdAt: "2026-11-13T09:00:00.000Z",
    source: "pm-aggregator",
    items: [item(1, true), item(2, true), item(3, false)],
  };
}

type ChunkedRecord = ReturnType<typeof chunkedRecord>;

function partReq(record: ChunkedRecord, itemIndexes: number[], index: number, of: number, final: boolean): Request {
  const slice = { ...record, items: itemIndexes.map((i) => record.items[i]!) };
  return importReq({ record: slice, part: { index, of, final } });
}

test("a set split across 3 parts lands complete and deep-equal, with the event and publish only on final", async () => {
  const store = new FixtureDecisionsStore();
  const { deps, published } = await makeImportDeps(store);
  const record = chunkedRecord();

  const p0 = await dispatch(partReq(record, [0], 0, 3, false), deps);
  assert.equal(p0.status, 200);
  const a0 = (await p0.json()) as ImportAnswer & { created?: boolean };
  assert.equal(a0.result, "part");
  assert.equal(a0.created, true);
  // No event, no publish before the final part.
  assert.equal((await store.listEvents("chunked-set-1")).filter((e) => e.kind === "set.imported").length, 0);
  assert.deepEqual(published, []);
  assert.deepEqual(
    (await store.getSet("chunked-set-1"))?.items.map((i) => i.ledgerId),
    ["chunk-item-1"],
  );

  const p1 = await dispatch(partReq(record, [1], 1, 3, false), deps);
  assert.equal(p1.status, 200);
  assert.equal(((await p1.json()) as ImportAnswer).result, "part");
  assert.equal((await store.listEvents("chunked-set-1")).filter((e) => e.kind === "set.imported").length, 0);
  assert.deepEqual(published, []);

  const p2 = await dispatch(partReq(record, [2], 2, 3, true), deps);
  assert.equal(p2.status, 200);
  const a2 = (await p2.json()) as ImportAnswer;
  assert.equal(a2.result, "merged");
  // The final part reports whole-set totals as stored.
  assert.deepEqual(
    { items: a2.items, questions: a2.questions, resolved: a2.resolved },
    { items: 3, questions: 3, resolved: 2 },
  );

  // Complete and verbatim: the stored record is the source record.
  const stored = await store.getSet("chunked-set-1");
  assert.deepEqual(JSON.parse(JSON.stringify(stored)), record);

  // Exactly one set.imported event, and one publish attempt.
  const events = (await store.listEvents("chunked-set-1")).filter((e) => e.kind === "set.imported");
  assert.equal(events.length, 1);
  assert.equal(events[0]!.record.parted, true);
  assert.ok(!JSON.stringify(events[0]).includes(CHUNK_TOKEN));
  assert.deepEqual(published, ["chunked-set-1"]);
});

test("parts are order-independent: part 2 before part 1 lands the same end state", async () => {
  const store = new FixtureDecisionsStore();
  const { deps } = await makeImportDeps(store);
  const record = chunkedRecord("chunked-set-reordered");
  assert.equal((await dispatch(partReq(record, [0], 0, 3, false), deps)).status, 200);
  assert.equal((await dispatch(partReq(record, [2], 2, 3, true), deps)).status, 200);
  assert.equal((await dispatch(partReq(record, [1], 1, 3, false), deps)).status, 200);
  const stored = await store.getSet("chunked-set-reordered");
  // Same items, questions and resolutions as the source (item
  // order follows arrival, so compare as a ledgerId-keyed set).
  assert.equal(stored?.items.length, 3);
  const byLedger = new Map((stored?.items ?? []).map((i) => [i.ledgerId, i]));
  for (const item of record.items) assert.deepEqual(byLedger.get(item.ledgerId), item);
  assert.equal(stored?.token, CHUNK_TOKEN);
  assert.equal(stored?.title, "Chunked set");
  // The final part still fired the only set.imported event.
  assert.equal((await store.listEvents("chunked-set-reordered")).filter((e) => e.kind === "set.imported").length, 1);
});

test("a part for an existing door set appends only missing items and never rewrites the header", async () => {
  const store = new FixtureDecisionsStore();
  const { deps } = await makeImportDeps(store);
  const record = chunkedRecord("chunked-set-existing");
  // The door already holds item 1 (unresolved) and item 3, under
  // its own token/createdAt.
  const doorSet = JSON.parse(JSON.stringify(record)) as unknown as StoredDecisionSet;
  doorSet.token = DOOR_COPY_TOKEN;
  doorSet.createdAt = "2026-12-02T09:00:00.000Z";
  delete doorSet.items[0]!.questions[0]!.resolution;
  doorSet.items = [doorSet.items[0]!, doorSet.items[2]!];
  await store.putSet(doorSet);

  const res = await dispatch(partReq(record, [0, 1, 2], 0, 1, true), deps);
  assert.equal(res.status, 200);
  const answer = (await res.json()) as ImportAnswer & { itemsAppended?: number };
  assert.equal(answer.result, "merged");
  assert.equal(answer.itemsAppended, 1);
  assert.equal(answer.resolutionsCopied, 1);
  assert.deepEqual(answer.conflicts, []);
  assert.deepEqual(
    { items: answer.items, questions: answer.questions, resolved: answer.resolved },
    { items: 3, questions: 3, resolved: 2 },
  );

  const stored = await store.getSet("chunked-set-existing");
  assert.equal(stored?.token, DOOR_COPY_TOKEN);
  assert.equal(stored?.createdAt, "2026-12-02T09:00:00.000Z");
  // Item 2 appended after the held items; item 1 kept its place
  // and gained the part's resolution; item 3 untouched.
  assert.deepEqual(
    stored?.items.map((i) => i.ledgerId),
    ["chunk-item-1", "chunk-item-3", "chunk-item-2"],
  );
  assert.deepEqual(stored?.items[0]?.questions[0]?.resolution, record.items[0]!.questions[0]!.resolution);
});

test("a malformed part descriptor or part slice is refused 400 before anything is stored", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const record = chunkedRecord("chunked-set-bad");

  const badIndex = await dispatch(
    importReq({ record: { ...record, items: [record.items[0]] }, part: { index: 2, of: 2, final: false } }),
    deps,
  );
  assert.equal(badIndex.status, 400);
  assert.equal(((await badIndex.json()) as { error: string }).error, "decision_set_import_invalid");

  const noFinal = await dispatch(
    importReq({ record: { ...record, items: [record.items[0]] }, part: { index: 0, of: 2 } }),
    deps,
  );
  assert.equal(noFinal.status, 400);

  const badSlice = JSON.parse(JSON.stringify(record)) as Record<string, unknown>;
  badSlice.items = [{ ...(record.items[0] as unknown as Record<string, unknown>), title: "" }];
  const badRecord = await dispatch(importReq({ record: badSlice, part: { index: 0, of: 2, final: false } }), deps);
  assert.equal(badRecord.status, 400);

  assert.equal((await store.listSets()).length, 0);
});

test("drafts round-trip verbatim through the routes, and the index reports content", async () => {
  const deps = await makeDeps(new FixtureDecisionsStore());
  const draft = {
    questions: { "imported-item#1": { optionId: "yes", freeText: "ship it" } },
    bulk: [{ qid: "imported-item#2", kind: "deferred", lean: "approve" }],
    updatedAt: "2026-12-10T20:00:00.000Z",
  };
  const put = await dispatch(
    bearerReq("/v1/decisions/sets/draft-set-1/draft", DECISIONS_TOKEN, {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(draft),
    }),
    deps,
  );
  assert.equal(put.status, 200);
  assert.equal(((await put.json()) as { hasContent: boolean }).hasContent, true);

  const got = await dispatch(bearerReq("/v1/decisions/sets/draft-set-1/draft", DECISIONS_TOKEN), deps);
  assert.equal(got.status, 200);
  assert.deepEqual(((await got.json()) as { draft: unknown }).draft, draft);

  const empty = { questions: {}, bulk: [], updatedAt: "2026-12-10T21:00:00.000Z" };
  const putEmpty = await dispatch(
    bearerReq("/v1/decisions/sets/draft-set-2/draft", DECISIONS_TOKEN, {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(empty),
    }),
    deps,
  );
  assert.equal(((await putEmpty.json()) as { hasContent: boolean }).hasContent, false);

  const index = await dispatch(bearerReq("/v1/decisions/drafts", DECISIONS_TOKEN), deps);
  assert.equal(index.status, 200);
  const entries = ((await index.json()) as { drafts: { setId: string; updatedAt: string; hasContent: boolean }[] })
    .drafts;
  assert.deepEqual(entries, [
    { setId: "draft-set-1", updatedAt: "2026-12-10T20:00:00.000Z", hasContent: true },
    { setId: "draft-set-2", updatedAt: "2026-12-10T21:00:00.000Z", hasContent: false },
  ]);

  const missing = await dispatch(bearerReq("/v1/decisions/sets/no-such-set/draft", DECISIONS_TOKEN), deps);
  assert.equal(missing.status, 404);
  assert.equal(((await missing.json()) as { error: string }).error, "decision_draft_not_found");
});

test("a malformed draft is refused 400 and nothing is stored", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const putDraft = (body: unknown) =>
    dispatch(
      bearerReq("/v1/decisions/sets/draft-set-1/draft", DECISIONS_TOKEN, {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      }),
      deps,
    );
  assert.equal((await putDraft({ questions: [], bulk: [], updatedAt: "2026-12-10T20:00:00.000Z" })).status, 400);
  assert.equal((await putDraft({ questions: {}, bulk: "all", updatedAt: "2026-12-10T20:00:00.000Z" })).status, 400);
  assert.equal((await putDraft({ questions: {}, bulk: [] })).status, 400);
  assert.equal(await store.getDraft("draft-set-1"), null);
  assert.deepEqual(await store.listDrafts(), []);
});

test("the set index reports identity and counts, and never a token", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  await submitOk(deps, { decisionSet: probeSet() });
  await dispatch(importReq(importRecord()), deps);
  const doorToken = (await store.getSet("probe-set-1"))!.token;

  const res = await dispatch(bearerReq("/v1/decisions/sets", DECISIONS_TOKEN), deps);
  assert.equal(res.status, 200);
  const body = (await res.json()) as {
    sets: {
      setId: string;
      title: string;
      createdAt: string;
      source: string;
      items: number;
      questions: number;
      resolved: number;
    }[];
  };
  assert.equal(body.sets.length, 2);
  const imported = body.sets.find((s) => s.setId === "imported-set-1")!;
  assert.deepEqual(
    {
      title: imported.title,
      createdAt: imported.createdAt,
      source: imported.source,
      items: imported.items,
      questions: imported.questions,
      resolved: imported.resolved,
    },
    {
      title: "Imported set",
      createdAt: "2026-11-13T09:00:00.000Z",
      source: "pm-aggregator",
      items: 1,
      questions: 2,
      resolved: 1,
    },
  );
  const probe = body.sets.find((s) => s.setId === "probe-set-1")!;
  assert.deepEqual(
    { items: probe.items, questions: probe.questions, resolved: probe.resolved },
    { items: 1, questions: 1, resolved: 0 },
  );
  const text = JSON.stringify(body);
  assert.ok(!text.includes(IMPORT_TOKEN), "index must not carry the imported set's token");
  assert.ok(!text.includes(doorToken), "index must not carry the door set's token");
  assert.ok(!text.includes('"token"'), "index entries carry no token field");
});

test("the D1 store carries drafts and imports across a fresh instance", async () => {
  await withDb(async (d1) => {
    const deps = await makeDeps();
    deps.decisionsStore = openD1DecisionsStore(d1);
    const draft = {
      questions: { "imported-item#1": { optionId: "no" } },
      bulk: [],
      updatedAt: "2026-12-10T22:00:00.000Z",
    };
    const put = await dispatch(
      bearerReq("/v1/decisions/sets/imported-set-1/draft", DECISIONS_TOKEN, {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(draft),
      }),
      deps,
    );
    assert.equal(put.status, 200);
    const imported = await dispatch(importReq(importRecord()), deps);
    assert.equal(imported.status, 201);

    const reopened = openD1DecisionsStore(d1);
    assert.deepEqual(await reopened.getDraft("imported-set-1"), draft);
    assert.deepEqual(
      (await reopened.listDrafts()).map((d) => d.setId),
      ["imported-set-1"],
    );
    assert.equal((await reopened.getSet("imported-set-1"))?.token, IMPORT_TOKEN);
    assert.equal((await reopened.listEvents("imported-set-1")).filter((e) => e.kind === "set.imported").length, 1);
    // A second put replaces the draft row in place.
    const newer = { ...draft, updatedAt: "2026-12-10T23:00:00.000Z" };
    await reopened.putDraft("imported-set-1", newer);
    assert.deepEqual(await reopened.getDraft("imported-set-1"), newer);
    assert.equal((await reopened.listDrafts()).length, 1);
  })();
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
