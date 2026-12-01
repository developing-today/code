// Decisions door tests (#18224). Oracles are the issue's
// acceptance criteria and the aggregator's submit contract
// (pm-stack/aggregator/src/decisions.ts):
//   1. a submit from the seat (door route only) returns
//      {setId, pageUrl, created:true}; the pageUrl opens a working
//      page; a probe answer submitted on the page reads back as a
//      resolution through GET /v1/decisions/feed;
//   2. a re-submit of the same setId returns created:false and
//      records no second created event;
//   3. a refresh replaces contents, preserves pageUrl/token, and
//      carries the probe resolution over by qid;
//   4. retire closes the page and flags read-back; no hard
//      deletes.
// Plus the house posture: token scoping both directions, no
// credential -> 401, no store wired -> 503, a malformed submit ->
// 400 with the aggregator's own error text before anything is
// written, first-resolution-wins on the page, and the D1 store
// behind the same interface answering the same flow.

import assert from "node:assert/strict";
import { test } from "node:test";
import { sha256Hex, type AuthDeps } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import { openD1DecisionsStore } from "../src/d1-decisions-store.ts";
import {
  buildSubmitEnvelope,
  DecisionsDoorClient,
  parseDecisionsSetArgs,
  parseDecisionsSubmitArgs,
  resolveDecisionsDoorUrl,
  runDecisionsCli,
  submitWithRouteFallback,
  type DecisionsSubmitAnswer,
} from "../src/decisions-cli.ts";
import {
  DECISIONS_ROUTE_NAME,
  FixtureDecisionsStore,
  type DecisionsStore,
  type StoredDecisionSet,
} from "../src/decisions-door.ts";
import { dispatch } from "../src/router.ts";
import { bearerReq, BINDING_A } from "./helpers.ts";
import { withDb } from "./d1-double.ts";

const DECISIONS_TOKEN = "decisions-door-token-0123456789abcdef0123456789abcdef";
const QUEUE_TOKEN = "queue-door-token-fedcba9876543210fedcba9876543210";

async function makeDeps(store?: DecisionsStore): Promise<AuthDeps> {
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

function probeSet(setId = "probe-set-1"): Record<string, unknown> {
  return {
    decisionSet: {
      setId,
      title: "Probe set",
      items: [
        {
          ledgerId: "probe-item",
          title: "Probe item",
          links: ["https://example.test/item"],
          questions: [
            {
              question: "Ship the probe?",
              options: [
                { id: "yes", label: "Yes" },
                { id: "no", label: "No" },
              ],
            },
            { question: "Anything else?", options: [] },
          ],
        },
      ],
    },
    source: "decisions-door-test",
  };
}

function submitReq(body: unknown, token: string = DECISIONS_TOKEN): Request {
  return bearerReq("/v1/decisions/sets", token, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

async function submitOk(deps: AuthDeps, body: unknown = probeSet()): Promise<Record<string, unknown>> {
  const res = await dispatch(submitReq(body), deps);
  assert.equal(res.status, 200);
  return (await res.json()) as Record<string, unknown>;
}

test("submit creates the set and returns its page URL on this door", async () => {
  const deps = await makeDeps(new FixtureDecisionsStore());
  const answer = await submitOk(deps);
  assert.equal(answer.setId, "probe-set-1");
  assert.equal(answer.created, true);
  assert.equal(answer.route, DECISIONS_ROUTE_NAME);
  const pageUrl = new URL(answer.pageUrl as string);
  assert.equal(pageUrl.pathname, "/decisions/probe-set-1");
  assert.ok(pageUrl.searchParams.get("t"), "page URL carries the per-set token");

  // Read-back: the stored set, token withheld, pageUrl present.
  const read = await dispatch(bearerReq("/v1/decisions/sets/probe-set-1", DECISIONS_TOKEN), deps);
  assert.equal(read.status, 200);
  const doc = (await read.json()) as Record<string, unknown>;
  assert.equal(doc.setId, "probe-set-1");
  assert.equal(doc.title, "Probe set");
  assert.equal(doc.source, "decisions-door-test");
  assert.equal(doc.retired, false);
  assert.ok(!("token" in doc), "read-back never carries the page token");
  const items = doc.items as { questions: { qid: string }[] }[];
  assert.equal(items[0]?.questions[0]?.qid, "probe-item#1");
  assert.equal(items[0]?.questions[1]?.qid, "probe-item#2");
});

test("the page opens with the set token and refuses without it", async () => {
  const deps = await makeDeps(new FixtureDecisionsStore());
  const answer = await submitOk(deps);
  const pageUrl = answer.pageUrl as string;

  const page = await dispatch(new Request(pageUrl), deps);
  assert.equal(page.status, 200);
  const html = await page.text();
  assert.ok(html.includes("Probe set"));
  assert.ok(html.includes("Ship the probe?"));
  assert.ok(html.includes('name="opt:probe-item#1"'));

  const noToken = await dispatch(new Request("https://fleet-hosted.test/decisions/probe-set-1"), deps);
  assert.equal(noToken.status, 404);
  const wrongToken = await dispatch(
    new Request("https://fleet-hosted.test/decisions/probe-set-1?t=wrong"),
    deps,
  );
  assert.equal(wrongToken.status, 404);
  const unknownSet = await dispatch(
    new Request("https://fleet-hosted.test/decisions/no-such-set?t=whatever"),
    deps,
  );
  assert.equal(unknownSet.status, 404);
});

test("a page answer reads back as a resolution through the feed; first resolution wins", async () => {
  const deps = await makeDeps(new FixtureDecisionsStore());
  const answer = await submitOk(deps);
  const pageUrl = answer.pageUrl as string;
  const answersUrl = pageUrl.replace("/decisions/", "/decisions/").replace("?", "/answers?");

  const form = new URLSearchParams();
  form.set("kind:probe-item#1", "answered");
  form.set("opt:probe-item#1", "yes");
  form.set("kind:probe-item#2", "deferred");
  form.set("lean:probe-item#2", "skeptical");
  const posted = await dispatch(
    new Request(answersUrl, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: form.toString(),
    }),
    deps,
  );
  assert.equal(posted.status, 200);

  const feed = await dispatch(bearerReq("/v1/decisions/feed", DECISIONS_TOKEN), deps);
  assert.equal(feed.status, 200);
  const feedDoc = (await feed.json()) as {
    decisionResolutions: Record<string, unknown>[];
    route: string;
  };
  assert.equal(feedDoc.route, DECISIONS_ROUTE_NAME);
  assert.equal(feedDoc.decisionResolutions.length, 2);
  const [first, second] = feedDoc.decisionResolutions;
  assert.equal(first?.setId, "probe-set-1");
  assert.equal(first?.ledgerId, "probe-item");
  assert.equal(first?.qid, "probe-item#1");
  assert.equal(first?.questionIndex, 1);
  assert.equal(first?.kind, "answered");
  assert.equal(first?.optionId, "yes");
  assert.equal(first?.optionLabel, "Yes");
  assert.equal(first?.via, "decisions-door-page");
  assert.equal(second?.qid, "probe-item#2");
  assert.equal(second?.questionIndex, 2);
  assert.equal(second?.kind, "deferred");
  assert.equal(second?.lean, "skeptical");

  // First resolution wins: a second answer to the same question
  // records nothing new.
  const again = new URLSearchParams();
  again.set("kind:probe-item#1", "answered");
  again.set("opt:probe-item#1", "no");
  const reposted = await dispatch(
    new Request(answersUrl, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        submissions: [{ ledgerId: "probe-item", qid: "probe-item#1", kind: "answered", optionId: "no" }],
      }),
    }),
    deps,
  );
  assert.equal(reposted.status, 200);
  const repostDoc = (await reposted.json()) as { outcomes: { applied: boolean; reason?: string }[] };
  assert.equal(repostDoc.outcomes[0]?.applied, false);
  assert.equal(repostDoc.outcomes[0]?.reason, "already-resolved");
  const feed2 = await dispatch(bearerReq("/v1/decisions/feed", DECISIONS_TOKEN), deps);
  const feed2Doc = (await feed2.json()) as { decisionResolutions: Record<string, unknown>[] };
  assert.equal(feed2Doc.decisionResolutions.length, 2);
  assert.equal(feed2Doc.decisionResolutions[0]?.optionId, "yes");
});

test("re-submit is idempotent: created:false and no second created event", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const first = await submitOk(deps);
  assert.equal(first.created, true);
  const second = await submitOk(deps);
  assert.equal(second.created, false);
  assert.equal(second.pageUrl, first.pageUrl);
  const events = await store.listEvents("probe-set-1");
  assert.equal(events.filter((e) => e.kind === "created").length, 1);
});

test("refresh replaces contents, preserves token and createdAt, carries resolutions by qid", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const first = await submitOk(deps);
  const before = await store.getSet("probe-set-1");
  assert.ok(before);

  // Resolve one question, then refresh with changed wording on
  // the other question and a new title.
  const answersUrl = (first.pageUrl as string).replace("?", "/answers?");
  await dispatch(
    new Request(answersUrl, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        submissions: [{ ledgerId: "probe-item", qid: "probe-item#1", kind: "answered", optionId: "no" }],
      }),
    }),
    deps,
  );
  const refreshedBody = probeSet() as { decisionSet: Record<string, unknown>; source: string };
  refreshedBody.decisionSet.title = "Probe set, refreshed";
  const items = refreshedBody.decisionSet.items as { questions: { question: string }[] }[];
  items[0]!.questions[1]!.question = "Anything else, reworded?";
  const refreshed = await submitOk(deps, { ...refreshedBody, refresh: true });
  assert.equal(refreshed.created, false);
  assert.equal(refreshed.refreshed, true);
  assert.equal(refreshed.pageUrl, first.pageUrl);

  const after = await store.getSet("probe-set-1");
  assert.ok(after);
  assert.equal(after.title, "Probe set, refreshed");
  assert.equal(after.token, before.token);
  assert.equal(after.createdAt, before.createdAt);
  assert.equal(after.source, before.source);
  assert.equal(after.items[0]?.questions[0]?.resolution?.optionId, "no");
  assert.equal(after.items[0]?.questions[1]?.question, "Anything else, reworded?");
  const events = await store.listEvents("probe-set-1");
  assert.equal(events.filter((e) => e.kind === "created").length, 1);
  assert.equal(events.filter((e) => e.kind === "refreshed").length, 1);
});

test("retire closes the page, flags read-back, and refuses further submits", async () => {
  const deps = await makeDeps(new FixtureDecisionsStore());
  const answer = await submitOk(deps);
  const pageUrl = answer.pageUrl as string;

  const retire = await dispatch(
    bearerReq("/v1/decisions/sets/probe-set-1/retire", DECISIONS_TOKEN, { method: "POST" }),
    deps,
  );
  assert.equal(retire.status, 200);
  assert.equal(((await retire.json()) as Record<string, unknown>).retired, true);

  const read = await dispatch(bearerReq("/v1/decisions/sets/probe-set-1", DECISIONS_TOKEN), deps);
  assert.equal(((await read.json()) as Record<string, unknown>).retired, true);

  const page = await dispatch(new Request(pageUrl), deps);
  assert.equal(page.status, 200);
  assert.ok((await page.text()).includes("retired"));

  const answers = await dispatch(
    new Request(pageUrl.replace("?", "/answers?"), {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        submissions: [{ ledgerId: "probe-item", qid: "probe-item#1", kind: "answered", optionId: "yes" }],
      }),
    }),
    deps,
  );
  assert.equal(answers.status, 410);

  const resubmit = await dispatch(submitReq(probeSet()), deps);
  assert.equal(resubmit.status, 409);

  // Retiring twice is a no-op answer, not an error.
  const retireAgain = await dispatch(
    bearerReq("/v1/decisions/sets/probe-set-1/retire", DECISIONS_TOKEN, { method: "POST" }),
    deps,
  );
  assert.equal(retireAgain.status, 200);
});

test("validation mirrors the aggregator: a malformed set refuses 400 before any write", async () => {
  const store = new FixtureDecisionsStore();
  const deps = await makeDeps(store);
  const res = await dispatch(submitReq({ decisionSet: { setId: "bad set!", title: "x", items: [] } }), deps);
  assert.equal(res.status, 400);
  const body = (await res.json()) as { error: string; message: string };
  assert.equal(body.error, "decisions_submit_invalid");
  assert.equal(body.message, "decisionSet.setId required (slug, <= 80 chars)");
  assert.equal(await store.getSet("bad set!"), null);
  assert.deepEqual(await store.listSets(), []);
});

test("token scoping holds both directions, and the door fails closed", async () => {
  const deps = await makeDeps(new FixtureDecisionsStore());
  // A queue-scoped token is refused by the decisions door.
  const wrongDoor = await dispatch(submitReq(probeSet(), QUEUE_TOKEN), deps);
  assert.equal(wrongDoor.status, 403);
  // A decisions-scoped token is refused by the queue door.
  const queueDoor = await dispatch(
    bearerReq("/v1/queue/health", DECISIONS_TOKEN, { method: "POST" }),
    deps,
  );
  assert.equal(queueDoor.status, 403);
  // No credential -> 401; no store wired -> 503.
  const anon = await dispatch(
    new Request("https://fleet-hosted.test/v1/decisions/feed", { method: "GET" }),
    deps,
  );
  assert.equal(anon.status, 401);
  const bare = await makeDeps();
  const noStore = await dispatch(bearerReq("/v1/decisions/feed", DECISIONS_TOKEN), bare);
  assert.equal(noStore.status, 503);
  // Unknown set -> 404.
  const unknown = await dispatch(bearerReq("/v1/decisions/sets/never-raised", DECISIONS_TOKEN), deps);
  assert.equal(unknown.status, 404);
});

test(
  "the D1 store answers the same submit -> answer -> feed flow",
  withDb(async (d1) => {
    const deps = await makeDeps(openD1DecisionsStore(d1));
    const answer = await submitOk(deps);
    assert.equal(answer.created, true);
    const answersUrl = (answer.pageUrl as string).replace("?", "/answers?");
    const posted = await dispatch(
      new Request(answersUrl, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          submissions: [
            { ledgerId: "probe-item", qid: "probe-item#2", kind: "request-info", note: "need the numbers" },
          ],
        }),
      }),
      deps,
    );
    assert.equal(posted.status, 200);
    const feed = await dispatch(bearerReq("/v1/decisions/feed", DECISIONS_TOKEN), deps);
    const feedDoc = (await feed.json()) as { decisionResolutions: Record<string, unknown>[] };
    assert.equal(feedDoc.decisionResolutions.length, 1);
    assert.equal(feedDoc.decisionResolutions[0]?.kind, "request-info");
    assert.equal(feedDoc.decisionResolutions[0]?.note, "need the numbers");

    // A fresh store instance over the same database sees the set:
    // the record outlives the isolate seam that wrote it.
    const reopened = openD1DecisionsStore(d1);
    const stored: StoredDecisionSet | null = await reopened.getSet("probe-set-1");
    assert.equal(stored?.title, "Probe set");
    const events = await reopened.listEvents("probe-set-1");
    assert.deepEqual(
      events.map((e) => e.kind),
      ["created", "resolution"],
    );
  }),
);

test("the client parses its command line strictly and builds the envelope", () => {
  const args = parseDecisionsSubmitArgs(["--json", JSON.stringify({ setId: "s1", title: "t", items: [] }), "--refresh"], () => {
    throw new Error("no file reads expected");
  });
  assert.equal(args.refresh, true);
  const envelope = buildSubmitEnvelope(args);
  assert.equal(envelope.refresh, true);
  assert.deepEqual(envelope.decisionSet, { setId: "s1", title: "t", items: [] });

  const fromFile = parseDecisionsSubmitArgs(["--file", "set.json"], (path) => {
    assert.equal(path, "set.json");
    return JSON.stringify({ decisionSet: { setId: "s2" }, source: "kept" });
  });
  const fileEnvelope = buildSubmitEnvelope(fromFile);
  assert.deepEqual(fileEnvelope.decisionSet, { setId: "s2" });
  assert.equal(fileEnvelope.source, "kept");

  assert.throws(() => parseDecisionsSubmitArgs(["--bogus"], () => ""), /unknown decisions submit flag/);
  assert.throws(() => parseDecisionsSubmitArgs([], () => ""), /requires a payload/);
  assert.equal(parseDecisionsSetArgs(["--set", "probe-set-1"], "get"), "probe-set-1");
  assert.throws(() => parseDecisionsSetArgs([], "retire"), /requires --set/);
});

test("the client resolves the door URL env-first, then the caller's file", () => {
  const url = resolveDecisionsDoorUrl({
    env: (name) => (name === "DECISIONS_DOOR_URL" ? "https://door.test/" : null),
    readFile: () => {
      throw new Error("env wins; the file is not read");
    },
    home: "/home/tester",
  });
  assert.equal(url, "https://door.test");
  const fromFile = resolveDecisionsDoorUrl({
    env: () => null,
    readFile: (path) => {
      assert.equal(path, "/home/tester/.config/fleet/decisions-door-url");
      return "https://door2.test\n";
    },
    home: "/home/tester",
  });
  assert.equal(fromFile, "https://door2.test");
  const none = resolveDecisionsDoorUrl({ env: () => null, readFile: () => null, home: "/home/tester" });
  assert.equal(none, null);
});

test("the submit chain falls through in order and names the answering route", async () => {
  const envelope = { decisionSet: { setId: "s1" } };
  const answer: DecisionsSubmitAnswer = { setId: "s1", pageUrl: "https://door.test/decisions/s1?t=x", created: true };
  const calls: string[] = [];
  const result = await submitWithRouteFallback(
    [
      {
        name: "local-aggregator",
        submit: async () => {
          calls.push("local-aggregator");
          throw new Error("connection refused");
        },
      },
      {
        name: "cloudflare-door",
        submit: async () => {
          calls.push("cloudflare-door");
          return answer;
        },
      },
      {
        name: "laptop",
        submit: async () => {
          calls.push("laptop");
          return answer;
        },
      },
    ],
    envelope,
  );
  assert.equal(result.route, "cloudflare-door");
  assert.deepEqual(calls, ["local-aggregator", "cloudflare-door"]);
  await assert.rejects(
    submitWithRouteFallback(
      [
        {
          name: "local-aggregator",
          submit: async () => {
            throw new Error("down");
          },
        },
      ],
      envelope,
    ),
    /tried in order: local-aggregator/,
  );
});

test("the client runs a full submit against the in-process door", async () => {
  const deps = await makeDeps(new FixtureDecisionsStore());
  const client = new DecisionsDoorClient("https://fleet-hosted.test", DECISIONS_TOKEN, (req) => dispatch(req, deps));
  const outcome = await runDecisionsCli(
    ["submit", "--json", JSON.stringify(probeSet().decisionSet)],
    { client, readFile: () => "" },
  );
  assert.equal(outcome.exitCode, 0);
  const doc = JSON.parse(outcome.stdout) as Record<string, unknown>;
  assert.equal(doc.setId, "probe-set-1");
  assert.equal(doc.created, true);

  const feedOutcome = await runDecisionsCli(["feed"], { client, readFile: () => "" });
  assert.equal(feedOutcome.exitCode, 0);
  assert.deepEqual((JSON.parse(feedOutcome.stdout) as { decisionResolutions: unknown[] }).decisionResolutions, []);

  const bad = await runDecisionsCli(["submit", "--json", "{not json"], { client, readFile: () => "" });
  assert.equal(bad.exitCode, 1);
  assert.equal((JSON.parse(bad.stderr) as { error: string }).error, "invalid_cli");
});
