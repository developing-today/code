// Queue-scoped service-token round-trip (#14942 CF-2). Oracle: the
// cutover's recorded auth route — a queue-scoped service token over
// the tenancy directory alone, no RP issuer — must serve the whole
// broker write lifecycle through the HTTP door (enqueue, claim,
// heartbeat, park, wake, re-claim, complete), with the
// credential-resolved binding stamped into the timeline. The
// in-process round-trip pins that contract against the fixture
// store; the deploy-gated round-trip replays it against the live
// door when FLEET_HOSTED_BASE_URL + FLEET_HOSTED_QUEUE_TOKEN are
// set, and skips otherwise (never a failure). The live run works
// in its own queue (door-roundtrip-smoke) with a run-unique
// synthetic issue and always leaves the task terminal, so a run
// is a record, not residue.

import assert from "node:assert/strict";
import { test } from "node:test";
import { dispatch } from "../src/router.ts";
import { FixtureQueueStore, type QueueStore } from "../src/queue-store.ts";
import { StoreQueueRecordSource } from "../src/queue-records.ts";
import { FixtureGitHubWriter } from "../src/github.ts";
import { FixtureSessionRegistry } from "../src/sessions.ts";
import { FixtureMetadataStore } from "../src/stamping.ts";
import type { JsonObject } from "../src/queue-validate.ts";
import { bearerReq, makeHarness, BINDING_A, SERVICE_TOKEN, QUEUE_SERVICE_TOKEN } from "./helpers.ts";

const QUEUE = "door-roundtrip-smoke";
const WORKER = "roundtrip-probe";

const h = await makeHarness();

function fixPacket(issue: number): JsonObject {
  return {
    title: `round-trip probe issue ${issue}`,
    priority: 30,
    dedupe_key: `repo-health:v1:fix:developing-today/code:issue:${issue}`,
    payload: {
      schema: "repo-task/v1",
      kind: "small_fix",
      repo: "developing-today/code",
      issue: { number: issue },
      problem: "the probe task is synthetic",
      priority_reason: "it proves the cutover auth route",
      evidence: ["https://example.test/evidence"],
      acceptance: ["the round-trip completes"],
      tests: ["npm test"],
      context_refs: [],
      scope: { include: ["pkgs/fleet"], exclude: ["docs"] },
      risk: { level: "low", flags: [] },
      timebox_minutes: 45,
      dedupe: { checked_at: "2026-01-01T00:00:00Z", basis: "test fixture" },
    },
  };
}

function post(path: string, token: string, body: unknown): Request {
  const req = bearerReq(path, token, { method: "POST" });
  return new Request(req, {
    body: JSON.stringify(body ?? {}),
    headers: { ...Object.fromEntries(req.headers), "content-type": "application/json" },
  });
}

async function call(
  deps: Parameters<typeof dispatch>[1],
  path: string,
  token: string,
  body: unknown,
): Promise<{ status: number; body: JsonObject }> {
  const res = await dispatch(post(path, token, body), deps);
  return { status: res.status, body: (await res.json()) as JsonObject };
}

async function routerDeps(store: QueueStore) {
  const sessions = new FixtureSessionRegistry();
  return {
    ...h.deps,
    sessions,
    metadataStore: new FixtureMetadataStore(),
    queueStore: store,
    queueRecords: new StoreQueueRecordSource(store, sessions),
    githubComments: new FixtureGitHubWriter(),
    now: () => 1767225600000,
  };
}

function disposition(issue: number): JsonObject {
  return {
    evidence: "round-trip probe run (#14942)",
    disposition: {
      checked_at: "2026-01-01T00:00:00Z",
      source: "test",
      issue: { number: issue, state: "closed" },
      pulls: [],
      verdict: "closed_verified",
    },
  };
}

test("the queue-scoped service token runs the full lifecycle through the HTTP door", async () => {
  const deps = await routerDeps(new FixtureQueueStore());
  const issue = 900101;

  const enq = await call(deps, "/v1/queue/enqueue", QUEUE_SERVICE_TOKEN, { queue: QUEUE, packet: fixPacket(issue) });
  assert.equal(enq.status, 200);
  assert.equal(enq.body["ok"], true);
  const id = (enq.body["row"] as JsonObject)["id"] as number;
  assert.equal(typeof id, "number");

  const claimed = await call(deps, "/v1/queue/claim", QUEUE_SERVICE_TOKEN, { queue: QUEUE, worker: WORKER });
  assert.equal(claimed.status, 200);
  assert.equal(claimed.body["ok"], true);
  assert.equal((claimed.body["row"] as JsonObject)["id"], id);
  assert.equal((claimed.body["row"] as JsonObject)["worker_id"], WORKER);

  const hb = await call(deps, "/v1/queue/heartbeat", QUEUE_SERVICE_TOKEN, { task_id: id, worker: WORKER });
  assert.equal(hb.status, 200);
  assert.equal(hb.body["ok"], true);

  const parked = await call(deps, "/v1/queue/park", QUEUE_SERVICE_TOKEN, {
    task_id: id,
    worker: WORKER,
    delay_seconds: 600,
    reason: "probe park",
  });
  assert.equal(parked.status, 200);
  assert.equal(parked.body["ok"], true);
  assert.equal((parked.body["row"] as JsonObject)["status"], "parked");

  const woken = await call(deps, "/v1/queue/wake", QUEUE_SERVICE_TOKEN, {
    task_id: id,
    worker: WORKER,
    reason: "probe wake",
  });
  assert.equal(woken.status, 200);
  assert.equal((woken.body["row"] as JsonObject)["status"], "queued");

  const reclaimed = await call(deps, "/v1/queue/claim", QUEUE_SERVICE_TOKEN, { queue: QUEUE, worker: WORKER });
  assert.equal(reclaimed.body["ok"], true);
  assert.equal((reclaimed.body["row"] as JsonObject)["id"], id);

  const done = await call(deps, "/v1/queue/complete", QUEUE_SERVICE_TOKEN, {
    task_id: id,
    worker: WORKER,
    result: disposition(issue),
  });
  assert.equal(done.status, 200);
  assert.equal(done.body["ok"], true);

  // One shared timeline: the service caller's claimed event carries
  // the credential-resolved binding, never a client assertion.
  const timeline = await call(deps, "/v1/queue/timeline", QUEUE_SERVICE_TOKEN, { task_id: id });
  assert.equal(timeline.body["ok"], true);
  const rows = (timeline.body["row"] as JsonObject)["rows"] as JsonObject[];
  const kinds = rows.map((r) => r["kind"]);
  assert.ok(kinds.includes("claimed"), `timeline carries the claim, got ${JSON.stringify(kinds)}`);
  assert.ok(kinds.includes("completed"), `timeline carries the completion, got ${JSON.stringify(kinds)}`);
  const claimedEvent = rows.find((r) => r["kind"] === "claimed");
  assert.equal((claimedEvent?.["detail"] as JsonObject)?.["binding_id"], BINDING_A);

  // #18245: the broker's own verb name for the same read —
  // /v1/queue/events-list — serves the identical rows, so the native
  // client's show/timeline/history path works at the door.
  const eventsList = await call(deps, "/v1/queue/events-list", QUEUE_SERVICE_TOKEN, { task_id: id });
  assert.equal(eventsList.status, 200);
  assert.equal(eventsList.body["ok"], true);
  const eventsRows = (eventsList.body["row"] as JsonObject)["rows"] as JsonObject[];
  assert.deepEqual(
    eventsRows.map((r) => r["kind"]),
    kinds,
  );


  // #18256: notes + links through the door — add/list/edit/remove a
  // note (author-only) and add/list/remove a link, read back
  // identically via the door, entirely off the native broker.
  const noteAdd = await call(deps, "/v1/queue/note-add", QUEUE_SERVICE_TOKEN, {
    task_id: id,
    worker: WORKER,
    body: "round-trip note",
  });
  assert.equal(noteAdd.status, 200);
  assert.equal(noteAdd.body["ok"], true);
  const noteRow = noteAdd.body["row"] as JsonObject;
  assert.equal(noteRow["body"], "round-trip note");
  assert.equal(noteRow["author"], WORKER);
  const noteId = noteRow["id"] as number;

  const noteList = await call(deps, "/v1/queue/note-list", QUEUE_SERVICE_TOKEN, { task_id: id });
  assert.equal(noteList.body["ok"], true);
  const noteListRow = noteList.body["row"] as JsonObject;
  assert.equal(noteListRow["count"], 1);
  assert.equal((noteListRow["rows"] as JsonObject[])[0]?.["body"], "round-trip note");

  const noteEditRefused = await call(deps, "/v1/queue/note-edit", QUEUE_SERVICE_TOKEN, {
    note_id: noteId,
    worker: "another-worker",
    body: "hijack attempt",
  });
  assert.equal(noteEditRefused.body["ok"], false);

  const noteEdit = await call(deps, "/v1/queue/note-edit", QUEUE_SERVICE_TOKEN, {
    note_id: noteId,
    worker: WORKER,
    body: "round-trip note, edited",
  });
  assert.equal(noteEdit.body["ok"], true);
  assert.equal((noteEdit.body["row"] as JsonObject)["body"], "round-trip note, edited");

  const linkAdd = await call(deps, "/v1/queue/link-add", QUEUE_SERVICE_TOKEN, {
    task_id: id,
    worker: WORKER,
    link_kind: "related",
    other_issue: { repo: "developing-today/code", number: 18256 },
  });
  assert.equal(linkAdd.body["ok"], true);
  assert.equal(linkAdd.body["changed"], true);
  assert.equal((linkAdd.body["row"] as JsonObject)["link_key"], "issue:developing-today/code#18256");

  const linkAddDup = await call(deps, "/v1/queue/link-add", QUEUE_SERVICE_TOKEN, {
    task_id: id,
    worker: WORKER,
    link_kind: "related",
    other_issue: { repo: "developing-today/code", number: 18256 },
  });
  assert.equal(linkAddDup.body["ok"], true);
  assert.equal(linkAddDup.body["changed"], false);

  const linkList = await call(deps, "/v1/queue/link-list", QUEUE_SERVICE_TOKEN, { task_id: id });
  assert.equal(linkList.body["ok"], true);
  assert.equal((linkList.body["links"] as JsonObject[]).length, 1);

  const linkRemove = await call(deps, "/v1/queue/link-remove", QUEUE_SERVICE_TOKEN, {
    task_id: id,
    worker: WORKER,
    link_kind: "related",
    other_issue: { repo: "developing-today/code", number: 18256 },
  });
  assert.equal(linkRemove.body["ok"], true);
  assert.equal(linkRemove.body["changed"], true);

  const linkListAfter = await call(deps, "/v1/queue/link-list", QUEUE_SERVICE_TOKEN, { task_id: id });
  assert.equal((linkListAfter.body["links"] as JsonObject[]).length, 0);

  const noteRemove = await call(deps, "/v1/queue/note-remove", QUEUE_SERVICE_TOKEN, {
    note_id: noteId,
    worker: WORKER,
  });
  assert.equal(noteRemove.body["ok"], true);
  const noteListAfter = await call(deps, "/v1/queue/note-list", QUEUE_SERVICE_TOKEN, { task_id: id });
  assert.equal((noteListAfter.body["row"] as JsonObject)["count"], 0);

  const health = await call(deps, "/v1/queue/health", QUEUE_SERVICE_TOKEN, {});
  assert.equal(health.status, 200);
  assert.equal(health.body["ok"], true);
});

test("a token scoped to other doors is refused on queue writes", async () => {
  const deps = await routerDeps(new FixtureQueueStore());
  const res = await call(deps, "/v1/queue/enqueue", SERVICE_TOKEN, { queue: QUEUE, packet: fixPacket(900102) });
  assert.equal(res.status, 403);
  assert.equal((res.body as { error: string }).error, "service_token_route_scope");
});

// ---------------------------------------------------------------------------
// Deploy-gated live round-trip (the CF-2 cutover verification): the
// same lifecycle against the deployed door over HTTPS with the
// queue-scoped service token. With FLEET_HOSTED_BASE_URL +
// FLEET_HOSTED_QUEUE_TOKEN unset this is a skip, never a failure.
// ---------------------------------------------------------------------------

interface LiveConfig {
  baseUrl: string;
  token: string;
}

function liveConfig(): LiveConfig | null {
  const baseUrl = process.env["FLEET_HOSTED_BASE_URL"];
  const token = process.env["FLEET_HOSTED_QUEUE_TOKEN"];
  if (!baseUrl || !token) return null;
  return { baseUrl: baseUrl.replace(/\/$/, ""), token };
}

async function liveCall(
  cfg: LiveConfig,
  path: string,
  body: unknown,
  transport: typeof fetch = fetch,
): Promise<JsonObject> {
  const res = await transport(`${cfg.baseUrl}${path}`, {
    method: "POST",
    headers: { authorization: `Bearer ${cfg.token}`, "content-type": "application/json" },
    body: JSON.stringify(body ?? {}),
  });
  if (res.status !== 200) {
    assert.equal(res.status, 200, `${path} answers 200, got ${res.status}: ${await res.text()}`);
  }
  return (await res.json()) as JsonObject;
}

// Oracle: native Response enforces single-use bodies; the request and parsed
// result must match these credential-free golden fixtures without any network.
test("liveCall parses a native 200 response and sends the authenticated JSON POST", async () => {
  const cfg = { baseUrl: "https://door.example.test", token: "fixture-only-token" };
  const body = { queue: QUEUE, worker: WORKER };
  const expected = { ok: true, row: { id: 900103 } };
  let calls = 0;
  const transport: typeof fetch = async (input, init) => {
    calls += 1;
    assert.equal(input, "https://door.example.test/v1/queue/claim");
    assert.equal(init?.method, "POST");
    const headers = new Headers(init?.headers);
    assert.equal(headers.get("authorization"), "Bearer fixture-only-token");
    assert.equal(headers.get("content-type"), "application/json");
    assert.equal(init?.body, JSON.stringify(body));
    return new Response(JSON.stringify(expected), { status: 200 });
  };

  assert.deepEqual(await liveCall(cfg, "/v1/queue/claim", body, transport), expected);
  assert.equal(calls, 1);
});

// Oracle: a native non-200 response must retain the path, status and body in
// the assertion diagnostic, even when its body is not JSON.
test("liveCall retains the path, status and response body in a 503 diagnostic", async () => {
  const transport: typeof fetch = async () => new Response("temporarily unavailable", { status: 503 });

  await assert.rejects(
    liveCall({ baseUrl: "https://door.example.test", token: "fixture-only-token" }, "/v1/queue/claim", {}, transport),
    { name: "AssertionError", message: /\/v1\/queue\/claim answers 200, got 503: temporarily unavailable/ },
  );
});

test("live door: the queue-scoped token round-trips enqueue/claim/park/complete", async (t) => {
  const cfg = liveConfig();
  if (!cfg) {
    t.skip("no live door configured: FLEET_HOSTED_BASE_URL / FLEET_HOSTED_QUEUE_TOKEN unset");
    return;
  }
  const issue = 800000 + (Date.now() % 100000);
  let id = 0;
  let done = false;
  try {
    const enq = await liveCall(cfg, "/v1/queue/enqueue", { queue: QUEUE, packet: fixPacket(issue) });
    assert.equal(enq["ok"], true);
    id = ((enq["row"] as JsonObject)["id"] as number) ?? 0;
    assert.ok(id > 0);

    const claimed = await liveCall(cfg, "/v1/queue/claim", { queue: QUEUE, worker: WORKER });
    assert.equal(claimed["ok"], true);
    assert.equal((claimed["row"] as JsonObject)["id"] as number, id);

    const parked = await liveCall(cfg, "/v1/queue/park", {
      task_id: id,
      worker: WORKER,
      delay_seconds: 60,
      reason: "live probe park",
    });
    assert.equal(parked["ok"], true);
    assert.equal((parked["row"] as JsonObject)["status"] as string, "parked");

    const woken = await liveCall(cfg, "/v1/queue/wake", { task_id: id, worker: WORKER, reason: "live probe wake" });
    assert.equal((woken["row"] as JsonObject)["status"] as string, "queued");

    const reclaimed = await liveCall(cfg, "/v1/queue/claim", { queue: QUEUE, worker: WORKER });
    assert.equal(reclaimed["ok"], true);

    const completed = await liveCall(cfg, "/v1/queue/complete", {
      task_id: id,
      worker: WORKER,
      result: disposition(issue),
    });
    assert.equal(completed["ok"], true);
    done = true;

    const timeline = await liveCall(cfg, "/v1/queue/timeline", { task_id: id });
    const rows = ((timeline["row"] as JsonObject)["rows"] as JsonObject[]).map((r) => r["kind"]);
    assert.ok(
      rows.includes("claimed") && rows.includes("completed"),
      `live timeline is shared, got ${JSON.stringify(rows)}`,
    );
  } finally {
    // A run is a record, not residue: never leave the probe task
    // hanging in a live queue.
    if (id > 0 && !done) {
      await liveCall(cfg, "/v1/queue/cancel", { task_id: id, worker: WORKER, reason: "probe cleanup" });
    }
  }
});
