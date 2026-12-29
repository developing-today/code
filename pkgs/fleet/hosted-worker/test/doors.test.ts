// Door route-module tests (#12583). Oracle: design §3.1 — one Worker,
// route modules for the five component-C front doors over the shared
// plumbing. Every door route exists and refuses the unauthenticated
// (401); the doors still awaiting their filling issue stub 501 naming
// it for an authenticated caller; unknown paths are a plain 404. The
// stamping door left the stub table when #12585 landed it, the
// query door when #12587 landed it, and the queue door when #12589
// landed it (the queue door is a route per broker verb, so the
// table carries one representative verb route) — their behaviour is
// covered by test/stamping.test.ts, test/query.test.ts and
// test/queue.test.ts. The ingestion door left the stub table when
// #12590 landed it: its webhook route stays in DOOR_ROUTES (the
// unauthenticated probe is answered 401 by the receiver's own
// signature check — GitHub deliveries hold no fleet credential)
// and out of STUB_ROUTES; its behaviour is covered by
// test/ingestion.test.ts. The sync door left the stub table when
// #12591 landed it — the table is now EMPTY: every component-C
// door is live. The 501 test below iterates zero routes and
// stands as the invariant's guard for any future skeleton door;
// the sync door's behaviour is covered by test/sync.test.ts. The
// bridge door (#14373) joined DOOR_ROUTES live, never a stub; its
// behaviour is covered by test/bridge.test.ts. The secrets door
// (#17180) joined DOOR_ROUTES live, never a stub; its behaviour is
// covered by test/secrets-door.test.ts. The decisions door
// (#18224) joined DOOR_ROUTES live, never a stub; its API routes
// are in the table and its behaviour is covered by
// test/decisions-door.test.ts. Its set-page routes stay out of
// this table: they are public routes whose authority is the
// per-set page token, not a fleet credential — an unauthenticated
// probe there is a 403 from the handler, not a 401.
// The feed door (#18229) joined DOOR_ROUTES live, never a stub;
// its behaviour is covered by test/feed-door.test.ts.

import assert from "node:assert/strict";
import { test } from "node:test";
import { dispatch } from "../src/router.ts";
import { bearerReq, makeHarness } from "./helpers.ts";

const h = await makeHarness();
const token = await h.sign(h.rpPayload());

const DOOR_ROUTES: { method: string; path: string; fillingIssue: string }[] = [
  { method: "POST", path: "/v1/stamps", fillingIssue: "#12585" },
  { method: "GET", path: "/v1/query", fillingIssue: "#12587" },
  { method: "POST", path: "/v1/query", fillingIssue: "#12587" },
  { method: "POST", path: "/v1/queue/health", fillingIssue: "#12589" },
  { method: "POST", path: "/v1/ingestion/github", fillingIssue: "#12590" },
  { method: "POST", path: "/v1/sync/project", fillingIssue: "#12591" },
  { method: "POST", path: "/v1/sync/queue-github", fillingIssue: "#12591" },
  { method: "POST", path: "/v1/bridge/send", fillingIssue: "#14373" },
  { method: "GET", path: "/v1/bridge/agents", fillingIssue: "#14373" },
  { method: "GET", path: "/v1/bridge/messages", fillingIssue: "#14373" },
  { method: "GET", path: "/v1/secrets/lookup", fillingIssue: "#17180" },
  { method: "POST", path: "/v1/secrets/sync", fillingIssue: "#17180" },
  { method: "POST", path: "/v1/decisions/sets", fillingIssue: "#18224" },
  { method: "GET", path: "/v1/decisions/sets/:setId", fillingIssue: "#18224" },
  { method: "GET", path: "/v1/decisions/feed", fillingIssue: "#18224" },
  { method: "POST", path: "/v1/decisions/sets/:setId/retire", fillingIssue: "#18224" },
  { method: "POST", path: "/v1/feed/publish", fillingIssue: "#18229" },
  { method: "GET", path: "/v1/feed", fillingIssue: "#18229" },
  { method: "GET", path: "/v1/feed/health", fillingIssue: "#18229" },
  { method: "GET", path: "/v1/mcp/tools", fillingIssue: "#32235" },
  { method: "POST", path: "/v1/mcp/tools/call", fillingIssue: "#32235" },
];

const STUB_ROUTES = DOOR_ROUTES.filter(
  (r) =>
    r.path !== "/v1/stamps" &&
    r.path !== "/v1/query" &&
    r.path !== "/v1/queue/health" &&
    r.path !== "/v1/ingestion/github" &&
    r.path !== "/v1/sync/project" &&
    r.path !== "/v1/sync/queue-github" &&
    r.path !== "/v1/bridge/send" &&
    r.path !== "/v1/bridge/agents" &&
    r.path !== "/v1/bridge/messages" &&
    r.path !== "/v1/secrets/lookup" &&
    r.path !== "/v1/secrets/sync" &&
    r.path !== "/v1/decisions/sets" &&
    r.path !== "/v1/decisions/sets/:setId" &&
    r.path !== "/v1/decisions/feed" &&
    r.path !== "/v1/decisions/sets/:setId/retire" &&
    r.path !== "/v1/feed/publish" &&
    r.path !== "/v1/feed" &&
    r.path !== "/v1/feed/health" &&
    r.path !== "/v1/mcp/tools" &&
    r.path !== "/v1/mcp/tools/call",
);

test("every door route refuses an unauthenticated request", async () => {
  for (const r of DOOR_ROUTES) {
    const res = await dispatch(new Request(`https://fleet-hosted.test${r.path}`, { method: r.method }), h.deps);
    assert.equal(res.status, 401, `${r.method} ${r.path} without a token`);
  }
});

test("every unfilled door route stubs 501 naming its filling issue for an authenticated caller", async () => {
  for (const r of STUB_ROUTES) {
    const res = await dispatch(bearerReq(r.path, token, { method: r.method }), h.deps);
    assert.equal(res.status, 501, `${r.method} ${r.path} with a valid token`);
    const body = (await res.json()) as { error: string; message: string };
    assert.equal(body.error, "not_implemented");
    assert.ok(body.message.includes(r.fillingIssue), `${r.method} ${r.path} stub must name ${r.fillingIssue}`);
  }
});

test("unknown paths are 404, including a wrong method on a door path", async () => {
  const unknown = await dispatch(bearerReq("/v1/nope", token), h.deps);
  assert.equal(unknown.status, 404);
  const wrongMethod = await dispatch(bearerReq("/v1/stamps", token, { method: "GET" }), h.deps);
  assert.equal(wrongMethod.status, 404);
});
