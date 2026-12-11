// The actions-exec door (#18230): the hosted port of the native
// broker's Actions exec engine (#13774,
// pkgs/fleet/crates/fleet-queue/src/turso_queue/actions_exec.rs).
// The lifecycle suite runs against BOTH store implementations —
// the in-memory fixture and the D1 store over the node:sqlite
// double — the door's parity posture: same verbs, same envelopes,
// same tier outcomes, whichever store is bound. The JWT fixture
// is the native engine's own test token/key (kid test-kid-1,
// repository dezren39/fleet, run 123456789 attempt 1), so the OIDC
// verification here is byte-identical to the native test's.
//
// Oracles: the tier ladder's table (evaluateExtensionTier is the
// named pure oracle of the #13774 amendment); the signed-envelope
// canonical message (signedDecideMessage) round-tripped through a
// real HMAC; the native engine's verb envelopes, asserted field by
// field at each lifecycle step.

import { test } from "node:test";
import assert from "node:assert/strict";

import {
  buildExtensionAlertBody,
  evaluateExtensionTier,
  executeActionsExecVerb,
  signedDecideMessage,
  type ActionsExecEnv,
} from "../src/actions-exec.ts";
import { MemoryActionsExecStore, type ActionsExecStore } from "../src/actions-exec-store.ts";
import { openD1ActionsExecStore } from "../src/d1-actions-exec-store.ts";
import { executeQueueVerb, type QueueEnv } from "../src/queue.ts";
import { FixtureQueueStore } from "../src/queue-store.ts";
import { NO_DEP_PROBE } from "../src/queue-store.ts";
import { iso, type JsonObject } from "../src/queue-validate.ts";
import { withDb } from "./d1-double.ts";

const TEST_JWT =
  "eyJhbGciOiJSUzI1NiIsImtpZCI6InRlc3Qta2lkLTEiLCJ0eXAiOiJKV1QifQ.eyJpc3MiOiJodHRwczovL3Rva2VuLmFjdGlvbnMuZ2l0aHVidXNlcmNvbnRlbnQuY29tIiwic3ViIjoicmVwbzpkZXpyZW4zOS9mbGVldDpyZWY6cmVmcy9oZWFkcy9tYWluIiwiYXVkIjoiaHR0cHM6Ly9naXRodWIuY29tL2RlenJlbjM5IiwiaWF0IjoxNzAwMDAwMDAwLCJleHAiOjQxMDI0NDQ4MDAsInJlcG9zaXRvcnkiOiJkZXpyZW4zOS9mbGVldCIsInJlcG9zaXRvcnlfb3duZXIiOiJkZXpyZW4zOSIsIndvcmtmbG93IjoiZmxlZXQtZXhlYyIsIndvcmtmbG93X3JlZiI6ImRlenJlbjM5L2ZsZWV0Ly5naXRodWIvd29ya2Zsb3dzL2ZsZWV0LWV4ZWMueW1sQHJlZnMvaGVhZHMvbWFpbiIsImpvYl93b3JrZmxvd19yZWYiOiJkZXpyZW4zOS9mbGVldC8uZ2l0aHViL3dvcmtmbG93cy9mbGVldC1leGVjLnltbEByZWZzL2hlYWRzL21haW4iLCJydW5faWQiOiIxMjM0NTY3ODkiLCJydW5fYXR0ZW1wdCI6IjEiLCJldmVudF9uYW1lIjoid29ya2Zsb3dfZGlzcGF0Y2giLCJyZWYiOiJyZWZzL2hlYWRzL21haW4iLCJzaGEiOiI1ZDI4ZjAzZGY0MiJ9.dGPmPh4__6ksSCFlT0I7IClcTiGwKoeLexHGEkCkOjjrmSQzkDPQqLT_Sn2dZbZ_5TIt97FhJszmO7B2J9u707iGs8ts1D6H1ZTtpt17IkD68580MlA37IeRM5svsHTCOD56xvnPggJSJ7NkUTLpYQFPDePBjyUI-GG7N_o12OSMuNj7DBP1Uw7fUwi7ZytRLeNANxNN31T-bKsoXNKZ2Y36pr7hk9p3zo9C18iosVNwAARdrK5CPyG0_x499X7x1_qiXJwuMkfIXys9PfeHrH5GgjnPUVo9IZSC_AvdPdC0aWMpwLwr5gZNTisRRWqAfzgNbB3skeync8brxTCalg";
const TEST_JWK_N =
  "v-HGaXBUMPAM-kNMOETfcHvPUX-Rx0-mXHqK_KV6-1HuhDeCc2Tg2iD0z136S19t1-CIGvMvQyiKGIV5vUlrs1b7SIgh-YEbLNtESJr6soNpONOtIL_eH1ZI4WrL8RKmkK0OZpa4BRKyBooA2qIMDmcwa4Gl9Ae0wIgrRyHk0DnxLf2uTC3t8UtHvFPiM82pOv9DC3RpvMCtOay4-97P3T1Ir5mCMwRKex5KNApSGXmvTCfx6ALM7A7EAzi9-nRW_AlUPdiNDIh1qXLX8FG0Mw6OGOAyBFsbQ5tEc159dP74NB15AJeCTCW9gObJCc4jgXTWO5z9uQ3b81fnYLHX9Q";
const TEST_JWK_E = "AQAB";
const TEST_JWKS_URI = "https://jwks.test.invalid/jwks";

const T0 = 1_700_000_000;

function testEnv(nowRef: { now: number }, applyKey: string | null = null): ActionsExecEnv {
  return {
    nowEpoch: () => nowRef.now,
    jwksUri: TEST_JWKS_URI,
    jwksFetcher: async () => ({
      keys: [{ kty: "RSA", kid: "test-kid-1", alg: "RS256", n: TEST_JWK_N, e: TEST_JWK_E }],
    }),
    applyKey,
  };
}

type Verb = (verb: string, req: JsonObject) => Promise<JsonObject>;

function verbFor(store: ActionsExecStore, env: ActionsExecEnv): Verb {
  return (verb, req) => executeActionsExecVerb(store, env, verb, req);
}

async function openLive(v: Verb): Promise<string> {
  const opened = await v("actions-exec-open", {
    host_repo: "dezren39/fleet",
    seat: "test-seat",
    lease_s: 1800,
    max_s: 3600,
  });
  assert.equal(opened["ok"], true, JSON.stringify(opened));
  const handle = opened["handle"] as string;
  const bound = await v("actions-exec-bind", { handle, run_id: 123456789, run_attempt: 1 });
  assert.equal(bound["bound"], true);
  const registered = await v("actions-exec-register", { handle, _oidc_jwt: TEST_JWT });
  assert.equal(registered["registered"], true, JSON.stringify(registered));
  return handle;
}

// ---------------------------------------------------------------------------
// The tier ladder (named oracle: evaluateExtensionTier)
// ---------------------------------------------------------------------------

test("extension tier ladder matches the #13774 table", () => {
  // First extension within caps: tier 1 (auto).
  assert.equal(evaluateExtensionTier(0, 0, 900, 900), 1);
  assert.equal(evaluateExtensionTier(0, 0, 1800, 1800), 1);
  // Second extension: tier 2 (deny window).
  assert.equal(evaluateExtensionTier(1, 900, 900, 900), 2);
  // Cumulative exactly at the cap still tiers 2; over it, tier 3.
  assert.equal(evaluateExtensionTier(1, 2700, 900, 900), 2);
  assert.equal(evaluateExtensionTier(1, 2701, 900, 900), 3);
  // Third extension: tier 3 (manual) regardless of size.
  assert.equal(evaluateExtensionTier(2, 1800, 900, 900), 3);
  // An oversized RAW ask is manual even though the grant clamps.
  assert.equal(evaluateExtensionTier(0, 0, 1801, 1800), 3);
  assert.equal(evaluateExtensionTier(1, 0, 7200, 1800), 3);
});

// ---------------------------------------------------------------------------
// The signed decide envelope (#14043 S1)
// ---------------------------------------------------------------------------

async function hmacHex(key: string, message: string): Promise<string> {
  const k = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(key),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const sig = await crypto.subtle.sign("HMAC", k, new TextEncoder().encode(message));
  return [...new Uint8Array(sig)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

test("signed decide: canonical message, roundtrip, replay + forgery refusals", async () => {
  const nowRef = { now: T0 };
  const store = new MemoryActionsExecStore();
  const env = testEnv(nowRef, "test-apply-key");
  const v = verbFor(store, env);
  const handle = await openLive(v);
  // Tier 1 auto-approves; the second request pends at tier 2.
  const first = await v("actions-exec-extend-request", { handle, extend_s: 600 });
  assert.equal(first["tier"], 1);
  assert.equal(first["outcome"], "auto-approved");
  const second = await v("actions-exec-extend-request", { handle, extend_s: 600 });
  assert.equal(second["tier"], 2);
  assert.equal(second["outcome"], "pending-deny-window");

  const answeredAt = iso(nowRef.now);
  const message = signedDecideMessage(handle, true, "ans-1", answeredAt);
  assert.equal(message, `${handle}|true|ans-1|${answeredAt}`);
  const sig = await hmacHex("test-apply-key", message);
  const decided = await v("actions-exec-extend-decide", {
    handle,
    sig,
    answer_id: "ans-1",
    answered_at: answeredAt,
    approve: true,
  });
  assert.equal(decided["decided"], true, JSON.stringify(decided));
  assert.equal(decided["approved"], true);
  assert.equal(decided["via"], "signed-apply");

  // A second session for the refusal shapes.
  const h2 = await openLive(v);
  await v("actions-exec-extend-request", { handle: h2, extend_s: 600 });
  await v("actions-exec-extend-request", { handle: h2, extend_s: 600 });
  // Stale envelope: signed an hour ago — replay refusal, exit 4.
  const staleAt = iso(nowRef.now - 3600);
  const staleSig = await hmacHex("test-apply-key", signedDecideMessage(h2, true, "ans-2", staleAt));
  const stale = await v("actions-exec-extend-decide", {
    handle: h2,
    sig: staleSig,
    answer_id: "ans-2",
    answered_at: staleAt,
    approve: true,
  });
  assert.equal(stale["ok"], false);
  assert.equal(stale["exit"], 4);
  // Forged signature over a fresh envelope.
  const forged = await v("actions-exec-extend-decide", {
    handle: h2,
    sig: "00".repeat(32),
    answer_id: "ans-3",
    answered_at: iso(nowRef.now),
    approve: true,
  });
  assert.equal(forged["ok"], false);
  assert.equal(forged["exit"], 4);
  // No apply key configured: the signed form is unavailable.
  const noKey = verbFor(store, testEnv(nowRef, null));
  const unavailable = await noKey("actions-exec-extend-decide", {
    handle: h2,
    sig,
    answer_id: "ans-1",
    answered_at: answeredAt,
    approve: true,
  });
  assert.equal(unavailable["ok"], false);
  assert.equal(unavailable["exit"], 4);
  assert.match(String(unavailable["error"]), /signed decide unavailable/);
});

// ---------------------------------------------------------------------------
// The extension alert body (needs_user.rs port)
// ---------------------------------------------------------------------------

test("extension alert body: tier shapes and option order", () => {
  const base = {
    requested: true,
    alert_key: "actions-exec-ext:fx-abc:2",
    handle: "fx-abc",
    host_repo: "dezren39/fleet",
    workflow: "fleet-exec.yml",
    seat: "test-seat",
    context: null,
    run_id: 123456789,
    run_attempt: 1,
    created_at: "2023-11-14T22:13:20Z",
    granted_s: 3600,
    elapsed_s: 600,
    extend_s: 900,
    ext_count: 1,
    ext_total_s: 600,
    reason: "tests still running",
    lease_until: "2023-11-14T23:13:20Z",
    max_until: "2023-11-14T23:43:20Z",
    decide_after: "2023-11-14T22:33:20Z",
    grace_until: "2023-11-14T22:38:20Z",
  } as JsonObject;
  const tier2 = buildExtensionAlertBody({ ...base, tier: 2 });
  assert.ok(tier2);
  assert.equal(tier2["severity"], "warning");
  const nd2 = tier2["needsDrew"] as { options: { id: string }[]; ledgerId: string };
  assert.equal(nd2.ledgerId, "actions-exec-ext:fx-abc:2");
  assert.deepEqual(
    nd2.options.map((o) => o.id),
    ["deny", "approve"],
  );
  const tier3 = buildExtensionAlertBody({ ...base, tier: 3 });
  const nd3 = (tier3 as { needsDrew: { options: { id: string }[] } }).needsDrew;
  assert.deepEqual(
    nd3.options.map((o) => o.id),
    ["approve", "deny"],
  );
  const tier1 = buildExtensionAlertBody({ ...base, tier: 1 });
  assert.equal(tier1?.["severity"], "info");
  assert.equal(tier1?.["needsDrew"], undefined);
  assert.equal(buildExtensionAlertBody({ requested: false } as JsonObject), null);
});

// ---------------------------------------------------------------------------
// The lifecycle, over both stores
// ---------------------------------------------------------------------------

async function lifecycle(store: ActionsExecStore): Promise<void> {
  const nowRef = { now: T0 };
  const env = testEnv(nowRef);
  const v = verbFor(store, env);

  // Open refusals (usage, exit 2).
  for (const bad of [
    { lease_s: 600 },
    { host_repo: "noslash", lease_s: 600 },
    { host_repo: "dezren39/fleet", lease_s: 10 },
    { host_repo: "dezren39/fleet", lease_s: 900, max_s: 600 },
    { host_repo: "dezren39/fleet", lease_s: 600, max_s: 7201 },
  ]) {
    const refused = await v("actions-exec-open", bad as JsonObject);
    assert.equal(refused["ok"], false, JSON.stringify(bad));
    assert.equal(refused["exit"], 2, JSON.stringify(bad));
  }

  // Unknown handle (exit 5).
  const unknown = await v("actions-exec-stream", { handle: "fx-00000000000000000000" });
  assert.equal(unknown["ok"], false);
  assert.equal(unknown["exit"], 5);

  // Open + the pre-bind command refusal.
  const opened = await v("actions-exec-open", {
    host_repo: "dezren39/fleet",
    seat: "test-seat",
    lease_s: 1800,
    max_s: 3600,
    context: "https://example.invalid/ctx",
  });
  assert.equal(opened["ok"], true);
  const handle = opened["handle"] as string;
  assert.match(handle, /^fx-[0-9a-f]{20}$/);
  assert.equal(opened["lease_until"], iso(T0 + 1800));
  assert.equal(opened["max_until"], iso(T0 + 3600));
  const early = await v("actions-exec-command", { handle, text: "echo too-early" });
  assert.equal(early["exit"], 5);

  // Bind, then agent auth: missing JWT and tampered JWT refuse
  // (exit 4); the fixture JWT registers the session live.
  const bound = await v("actions-exec-bind", { handle, run_id: 123456789, run_attempt: 1 });
  assert.deepEqual(
    { bound: bound["bound"], run_id: bound["run_id"], run_attempt: bound["run_attempt"] },
    { bound: true, run_id: 123456789, run_attempt: 1 },
  );
  const noJwt = await v("actions-exec-register", { handle });
  assert.equal(noJwt["ok"], false);
  assert.equal(noJwt["exit"], 4);
  const tampered = TEST_JWT.slice(0, -2) + (TEST_JWT.endsWith("AA") ? "BB" : "AA");
  const badJwt = await v("actions-exec-register", { handle, _oidc_jwt: tampered });
  assert.equal(badJwt["ok"], false);
  assert.equal(badJwt["exit"], 4);
  const registered = await v("actions-exec-register", { handle, _oidc_jwt: TEST_JWT });
  assert.equal(registered["registered"], true, JSON.stringify(registered));
  assert.equal(registered["state"], "live");

  // Command -> poll delivers -> io streams -> result records.
  const cmd = await v("actions-exec-command", { handle, text: "echo hello" });
  assert.equal(cmd["ok"], true);
  const cmdId = cmd["cmd_id"] as string;
  assert.equal(cmd["seq"], 1);
  const polled = await v("actions-exec-poll", { handle, _oidc_jwt: TEST_JWT, wait_s: 0 });
  const commands = polled["commands"] as { cmd_id: string; seq: number; text: string }[];
  assert.equal(commands.length, 1);
  assert.equal(commands[0].cmd_id, cmdId);
  const session1 = polled["session"] as { state: string; deadline_unix: number };
  assert.equal(session1.state, "live");
  assert.equal(session1.deadline_unix, T0 + 1800);
  const appended = await v("actions-exec-io", {
    handle,
    _oidc_jwt: TEST_JWT,
    cmd_id: cmdId,
    seq: 1,
    stream: "stdout",
    data: "hello\n",
  });
  assert.equal(appended["appended"], true);
  const badStream = await v("actions-exec-io", {
    handle,
    _oidc_jwt: TEST_JWT,
    cmd_id: cmdId,
    seq: 1,
    stream: "stdin",
    data: "x",
  });
  assert.equal(badStream["exit"], 2);
  const streamed = await v("actions-exec-stream", { handle });
  const chunks = streamed["chunks"] as { data: string; stream: string }[];
  assert.equal(chunks.length, 1);
  assert.equal(chunks[0].data, "hello\n");
  const cmds1 = streamed["commands"] as { state: string; exit_code: number | null }[];
  assert.equal(cmds1[0].state, "running");
  const recorded = await v("actions-exec-result", { handle, _oidc_jwt: TEST_JWT, cmd_id: cmdId, exit_code: 3 });
  assert.equal(recorded["recorded"], true);
  const streamed2 = await v("actions-exec-stream", { handle });
  const cmds2 = streamed2["commands"] as { state: string; exit_code: number | null }[];
  assert.equal(cmds2[0].state, "done");
  assert.equal(cmds2[0].exit_code, 3);

  // Renew clamps at the max and flags the extension requirement.
  // At the max itself (clock at max_until, lease == max), renew
  // refuses (exit 5) — extension is the only way forward.
  const renewed = await v("actions-exec-renew", { handle, lease_s: 99999 });
  assert.equal(renewed["extension_required"], true);
  assert.equal(renewed["lease_until"], iso(T0 + 3600));
  nowRef.now = T0 + 3600;
  const atMax = await v("actions-exec-renew", { handle, lease_s: 60 });
  assert.equal(atMax["ok"], false);
  assert.equal(atMax["exit"], 5);
  nowRef.now = T0;

  // Extension ladder end to end: tier 1 auto, tier 2 decided,
  // tier 3 denied.
  const ext1 = await v("actions-exec-extend-request", { handle, extend_s: 900, reason: "more time" });
  assert.equal(ext1["tier"], 1, JSON.stringify(ext1));
  assert.equal(ext1["outcome"], "auto-approved");
  assert.equal(ext1["max_until"], iso(T0 + 4500));
  const ext2 = await v("actions-exec-extend-request", { handle, extend_s: 900 });
  assert.equal(ext2["tier"], 2);
  assert.equal(ext2["outcome"], "pending-deny-window");
  assert.equal(ext2["decide_after"], iso(T0 + 600));
  const decided = await v("actions-exec-extend-decide", { handle, approve: true });
  assert.equal(decided["decided"], true);
  assert.equal(decided["outcome"], "approved");
  assert.equal(decided["via"], "seat");
  assert.equal(decided["max_until"], iso(T0 + 5400));
  const ext3 = await v("actions-exec-extend-request", { handle, extend_s: 900 });
  assert.equal(ext3["tier"], 3);
  assert.equal(ext3["outcome"], "pending-manual");
  const denied = await v("actions-exec-extend-decide", { handle, approve: false });
  assert.equal(denied["decided"], true);
  assert.equal(denied["approved"], false);

  // Agent close (JWT-carrying) closes the session and errors the
  // still-queued command.
  const cmd2 = await v("actions-exec-command", { handle, text: "echo never-runs" });
  assert.equal(cmd2["ok"], true);
  const closed = await v("actions-exec-close", { handle, _oidc_jwt: TEST_JWT });
  assert.equal(closed["closed"], true);
  const after = await v("actions-exec-stream", { handle });
  const finalSession = after["session"] as { state: string };
  assert.equal(finalSession.state, "closed");
  const finalCmds = after["commands"] as { state: string }[];
  assert.equal(finalCmds[1].state, "error");
}

test("actions-exec lifecycle over the in-memory store", async () => {
  await lifecycle(new MemoryActionsExecStore());
});

test(
  "actions-exec lifecycle over the D1 store",
  withDb(async (d1) => {
    await lifecycle(openD1ActionsExecStore(d1));
  }),
);

// ---------------------------------------------------------------------------
// Tier-2 silence: the deny window lapsing grants the extension
// ---------------------------------------------------------------------------

test("tier-2 silence approves when the deny window lapses", async () => {
  const nowRef = { now: T0 };
  const store = new MemoryActionsExecStore();
  const v = verbFor(store, testEnv(nowRef));
  const handle = await openLive(v);
  const ext1 = await v("actions-exec-extend-request", { handle, extend_s: 600 });
  assert.equal(ext1["tier"], 1);
  const ext2 = await v("actions-exec-extend-request", { handle, extend_s: 600 });
  assert.equal(ext2["tier"], 2);
  // Before the window lapses the row is still pending.
  const before = await v("actions-exec-stream", { handle });
  assert.equal((before["session"] as { ext_state: string }).ext_state, "pending");
  // Past decide_after, the next read settles it: silence approved.
  nowRef.now = T0 + 601;
  const after = await v("actions-exec-stream", { handle });
  const session = after["session"] as { ext_state: string; state: string };
  assert.equal(session.ext_state, "silence-approved");
  assert.equal(session.state, "live");
  // A late deny learns the outcome instead of deciding.
  const late = await v("actions-exec-extend-decide", { handle, approve: false });
  assert.equal(late["decided"], false);
  assert.equal(late["approved"], true);
  assert.equal(late["outcome"], "silence-approved");
});

// ---------------------------------------------------------------------------
// OIDC binding negatives
// ---------------------------------------------------------------------------

test("oidc claims bind to the session row: repo and run mismatches refuse", async () => {
  const nowRef = { now: T0 };
  const store = new MemoryActionsExecStore();
  const v = verbFor(store, testEnv(nowRef));
  // A session opened for another repository: the fixture JWT
  // (dezren39/fleet) must not register it.
  const other = await v("actions-exec-open", { host_repo: "someone/else", lease_s: 600, max_s: 1800 });
  const wrongRepo = await v("actions-exec-register", {
    handle: other["handle"] as string,
    _oidc_jwt: TEST_JWT,
  });
  assert.equal(wrongRepo["ok"], false);
  assert.equal(wrongRepo["exit"], 4);
  // A session bound to a different run: register refuses.
  const opened = await v("actions-exec-open", { host_repo: "dezren39/fleet", lease_s: 600, max_s: 1800 });
  const handle = opened["handle"] as string;
  await v("actions-exec-bind", { handle, run_id: 999, run_attempt: 1 });
  const wrongRun = await v("actions-exec-register", { handle, _oidc_jwt: TEST_JWT });
  assert.equal(wrongRun["ok"], false);
  assert.equal(wrongRun["exit"], 4);
});

// ---------------------------------------------------------------------------
// The queue-door surface: seat verbs through executeQueueVerb
// ---------------------------------------------------------------------------

test("seat verbs ride the queue door; a body _oidc_jwt is stripped", async () => {
  const nowRef = { now: T0 };
  const aeStore = new MemoryActionsExecStore();
  const env: QueueEnv = {
    nowEpoch: () => nowRef.now,
    depProbe: NO_DEP_PROBE,
    bindingId: "test-binding",
    actionsExec: { store: aeStore, env: testEnv(nowRef) },
  };
  const queue = new FixtureQueueStore();
  const opened = await executeQueueVerb(
    queue,
    "actions-exec-open",
    { host_repo: "dezren39/fleet", lease_s: 600, max_s: 1800 } as JsonObject,
    env,
  );
  assert.equal(opened["ok"], true, JSON.stringify(opened));
  const handle = opened["handle"] as string;
  // A smuggled body JWT must not turn the seat close into an
  // agent close: the door strips it, the close succeeds as a seat
  // close even though the token is garbage.
  const closed = await executeQueueVerb(
    queue,
    "actions-exec-close",
    { handle, _oidc_jwt: "not-a-jwt" } as JsonObject,
    env,
  );
  assert.equal(closed["closed"], true, JSON.stringify(closed));
  // Without the wiring, the verb refuses with the named envelope.
  const bareEnv: QueueEnv = { nowEpoch: () => nowRef.now, depProbe: NO_DEP_PROBE, bindingId: null };
  const refused = await executeQueueVerb(
    queue,
    "actions-exec-open",
    { host_repo: "dezren39/fleet", lease_s: 600 } as JsonObject,
    bareEnv,
  );
  assert.equal(refused["ok"], false);
  assert.equal(refused["exit"], 4);
});
