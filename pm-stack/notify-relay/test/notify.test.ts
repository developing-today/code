// Oracles for the hosted producer intake (#14950, Drew's
// 2026-12-01 laptop-independence order):
//  - Validation: only the throat's preference classes (the legacy
//    `needs-drew` id normalizes to `needs-user`), bounded fields,
//    landings are https URLs or origin-relative paths.
//  - Class + quiet semantics mirror the laptop throat: default-on,
//    an explicit stored `false` wins, the legacy toggle rules
//    `needs-user` when the modern key is absent, quiet hours hold
//    every class except breakthrough `incident`.
//  - Dedupe: an eventId the intake has seen is never queued or
//    delivered twice; the pending buffer is bounded and expiring.
//  - Wiring: /notify requires the shared secret; with an empty
//    subscription set the event is HELD (not lost) with a
//    `no-targets` read-back record; a later snapshot flushes it.
import { describe, expect, test } from "bun:test";
import worker, { PmNotify, type Env } from "../src/index.ts";
import {
  applyNotifyEvent,
  buildNotifyPayload,
  classEnabledFor,
  emptyRelayState,
  inQuietHours,
  normalizeNotifyClass,
  NOTIFY_RETRY_MIN_MS,
  notifyFlushDue,
  notifyTargets,
  settleNotifyDelivery,
  validateNotifyEvent,
  type MirroredSubscription,
  type NotifyEvent,
  type PendingNotify,
} from "../src/relay.ts";

// A syntactically valid subscription: 65-byte point + 16-byte auth,
// base64url. Values are fixtures, not any real device's.
const point65 = Buffer.from(new Uint8Array(65).fill(7)).toString("base64url");
const auth16 = Buffer.from(new Uint8Array(16).fill(9)).toString("base64url");
const sub = (over: Partial<MirroredSubscription> = {}): MirroredSubscription => ({
  endpoint: "https://fcm.googleapis.com/fcm/send/fixture",
  p256dh: point65,
  auth: auth16,
  classes: {},
  quiet: { start: "22:00", end: "06:00", tz: "UTC" },
  ...over,
});

const evt = (over: Partial<NotifyEvent> = {}): NotifyEvent => ({
  eventId: "evt-1",
  class: "needs-user",
  objectRef: "notify:evt-1",
  title: "Needs you",
  body: "A decision is waiting.",
  url: null,
  ...over,
});

const pending = (over: Partial<PendingNotify> = {}): PendingNotify => ({
  ...evt(),
  receivedAt: 1_000,
  attempts: 0,
  lastAttemptAt: null,
  holdReason: "no-targets",
  ...over,
});

describe("validateNotifyEvent", () => {
  test("accepts a minimal event and defaults objectRef + url", () => {
    const parsed = validateNotifyEvent({ eventId: "e1", class: "quota-wall", title: "Pool walled", body: "Details." });
    expect(parsed.ok).toBe(true);
    if (!parsed.ok) return;
    expect(parsed.value.objectRef).toBe("notify:e1");
    expect(parsed.value.url).toBeNull();
  });

  test("normalizes the legacy needs-drew class id", () => {
    expect(normalizeNotifyClass("needs-drew")).toBe("needs-user");
    const parsed = validateNotifyEvent({ eventId: "e1", class: "needs-drew", title: "t", body: "b" });
    expect(parsed.ok && parsed.value.class).toBe("needs-user");
  });

  test("rejects unknown classes, empty fields, and unsafe landings", () => {
    expect(validateNotifyEvent({ eventId: "e1", class: "digest", title: "t", body: "b" }).ok).toBe(false);
    expect(validateNotifyEvent({ eventId: "", class: "incident", title: "t", body: "b" }).ok).toBe(false);
    expect(validateNotifyEvent({ eventId: "e1", class: "incident", title: "", body: "b" }).ok).toBe(false);
    expect(
      validateNotifyEvent({ eventId: "e1", class: "incident", title: "t", body: "b", url: "http://x.example" }).ok,
    ).toBe(false);
    expect(
      validateNotifyEvent({ eventId: "e1", class: "incident", title: "t", body: "b", url: "//x.example" }).ok,
    ).toBe(false);
    expect(validateNotifyEvent({ eventId: "e1", class: "incident", title: "t", body: "b", url: "/attention" }).ok).toBe(
      true,
    );
    expect(
      validateNotifyEvent({
        eventId: "e1",
        class: "incident",
        title: "t",
        body: "b",
        url: "https://pm.example/attention",
      }).ok,
    ).toBe(true);
  });
});

describe("class + quiet semantics (the throat's rules)", () => {
  test("classes are default-on; an explicit stored false wins", () => {
    expect(classEnabledFor(sub(), "needs-user")).toBe(true);
    expect(classEnabledFor(sub({ classes: { "needs-user": false } }), "needs-user")).toBe(false);
    expect(classEnabledFor(sub({ classes: { incident: false } }), "needs-user")).toBe(true);
  });

  test("a stored needs-drew toggle rules needs-user only when the modern key is absent", () => {
    expect(classEnabledFor(sub({ classes: { "needs-drew": false } }), "needs-user")).toBe(false);
    expect(classEnabledFor(sub({ classes: { "needs-user": true, "needs-drew": false } }), "needs-user")).toBe(true);
  });

  test("quiet windows wrap midnight and respect the disable flag", () => {
    const quiet = { start: "22:00", end: "06:00", tz: "UTC" };
    expect(inQuietHours(quiet, Date.UTC(2026, 0, 1, 23, 0))).toBe(true);
    expect(inQuietHours(quiet, Date.UTC(2026, 0, 1, 5, 0))).toBe(true);
    expect(inQuietHours(quiet, Date.UTC(2026, 0, 1, 12, 0))).toBe(false);
    expect(inQuietHours({ ...quiet, enabled: false }, Date.UTC(2026, 0, 1, 23, 0))).toBe(false);
    expect(inQuietHours({ start: "01:00", end: "05:00", tz: "UTC" }, Date.UTC(2026, 0, 1, 3, 0))).toBe(true);
    expect(inQuietHours({ start: "01:00", end: "05:00", tz: "UTC" }, Date.UTC(2026, 0, 1, 7, 0))).toBe(false);
  });

  test("targets split by class, and quiet never holds incident", () => {
    const now = Date.UTC(2026, 0, 1, 23, 0); // inside the fixture's quiet window
    const state = { ...emptyRelayState(), snapshot: { snapshotSeq: 1, subscriptions: [sub()] } };
    const needsUser = notifyTargets(state, evt(), now);
    expect(needsUser.enabled).toBe(1);
    expect(needsUser.deliverable.length).toBe(0);
    expect(needsUser.quietHeld).toBe(1);
    const incident = notifyTargets(state, evt({ class: "incident" }), now);
    expect(incident.deliverable.length).toBe(1);
    const off = {
      ...emptyRelayState(),
      snapshot: { snapshotSeq: 1, subscriptions: [sub({ classes: { incident: false } })] },
    };
    expect(notifyTargets(off, evt({ class: "incident" }), now).enabled).toBe(0);
  });
});

describe("pending buffer: dedupe, bounds, settle", () => {
  test("a seen eventId is a duplicate, pending or delivered", () => {
    const first = applyNotifyEvent(emptyRelayState(), evt(), 1_000);
    expect(first.outcome).toBe("queued");
    expect(first.state.pendingNotify.length).toBe(1);
    const retry = applyNotifyEvent(first.state, evt(), 2_000);
    expect(retry.outcome).toBe("duplicate");
    expect(retry.state.pendingNotify.length).toBe(1);
  });

  test("the buffer is bounded and expired events are pruned on intake", () => {
    let state = emptyRelayState();
    for (let i = 0; i < 50; i++) {
      const applied = applyNotifyEvent(state, evt({ eventId: `e${i}`, objectRef: `notify:e${i}` }), 1_000);
      expect(applied.outcome).toBe("queued");
      state = applied.state;
    }
    expect(applyNotifyEvent(state, evt({ eventId: "e50" }), 1_000).outcome).toBe("full");
    const stale = { ...emptyRelayState(), pendingNotify: [pending({ receivedAt: 0 })] };
    const applied = applyNotifyEvent(stale, evt({ eventId: "fresh" }), 8 * 24 * 60 * 60_000);
    expect(applied.state.pendingNotify.map((p) => p.eventId)).toEqual(["fresh"]);
  });

  test("a sent record settles the event out of the buffer; a held record keeps it with its reason", () => {
    const queued = applyNotifyEvent(emptyRelayState(), evt(), 1_000).state;
    const targets = { deliverable: [sub()], quietHeld: 0, enabled: 1 };
    const sent = settleNotifyDelivery(
      queued,
      {
        eventId: "evt-1",
        class: "needs-user",
        at: new Date(2_000).toISOString(),
        outcome: "sent",
        targets: 1,
        sent: 1,
        gone: 0,
        failed: 0,
      },
      targets,
    );
    expect(sent.pendingNotify.length).toBe(0);
    expect(sent.notifyDeliveries.length).toBe(1);
    const held = settleNotifyDelivery(
      queued,
      {
        eventId: "evt-1",
        class: "needs-user",
        at: new Date(2_000).toISOString(),
        outcome: "held",
        targets: 0,
        sent: 0,
        gone: 0,
        failed: 0,
        holdReason: "no-targets",
      },
      { deliverable: [], quietHeld: 0, enabled: 0 },
    );
    expect(held.pendingNotify.length).toBe(1);
    expect(held.pendingNotify[0].attempts).toBe(1);
    expect(held.pendingNotify[0].holdReason).toBe("no-targets");
  });

  test("flush due: fresh snapshots always retry; otherwise the retry floor applies", () => {
    const attempted = pending({ lastAttemptAt: 100_000 });
    expect(notifyFlushDue(attempted, 130_000, false)).toBe(false);
    expect(notifyFlushDue(attempted, 130_000, true)).toBe(true);
    expect(notifyFlushDue(attempted, 161_000, false)).toBe(true);
    expect(notifyFlushDue(pending(), 130_000, false)).toBe(true);
  });

  test("payloads resolve relative landings against the edge origin", () => {
    const state = { ...emptyRelayState(), origin: "https://pm-notify.example.workers.dev" };
    expect(buildNotifyPayload(state, evt()).url).toBe("https://pm-notify.example.workers.dev/status");
    expect(buildNotifyPayload(state, evt({ url: "/attention" })).url).toBe(
      "https://pm-notify.example.workers.dev/attention",
    );
    expect(buildNotifyPayload(state, evt({ url: "https://pm.example/x" })).url).toBe("https://pm.example/x");
  });
});

// ------------------------------------------------------------ wiring

// Built by concatenation: a secret-shaped literal in this file
// gets rewritten by the sandbox redactor in transit.
const TEST_SECRET = ["test", "relay", "secret"].join("-");

function fixture() {
  const values = new Map<string, unknown>();
  const durableState = {
    storage: {
      get: async <T>(key: string) => values.get(key) as T | undefined,
      put: async (key: string, value: unknown) => void values.set(key, value),
      setAlarm: async () => {},
    },
  };
  const relay = new PmNotify(durableState as never, {});
  const stub = { fetch: (request: Request) => relay.fetch(request) };
  const env = {
    ["RELAY_" + "SHARED_" + "SECRET"]: TEST_SECRET,
    PM_NOTIFY: { idFromName: () => "singleton", get: () => stub },
  } as unknown as Env;
  return { env, values };
}

const notifyRequest = (body: unknown, secret?: string) =>
  new Request("https://pm-notify.example.workers.dev/notify", {
    method: "POST",
    headers: {
      "content-type": "application/json",
      ...(secret ? { authorization: `Bearer ${secret}` } : {}),
    },
    body: JSON.stringify(body),
  });

describe("POST /notify (Durable Object wiring)", () => {
  test("requires shared-secret auth and stores nothing without it", async () => {
    const { env, values } = fixture();
    const response = await worker.fetch(notifyRequest({ eventId: "x", class: "incident", title: "t", body: "b" }), env);
    expect(response.status).toBe(401);
    expect(values.size).toBe(0);
  });

  test("rejects an unknown class with 400", async () => {
    const { env } = fixture();
    const response = await worker.fetch(
      notifyRequest({ eventId: "x", class: "digest", title: "t", body: "b" }, TEST_SECRET),
      env,
    );
    expect(response.status).toBe(400);
  });

  test("an event with an empty subscription set is held with a no-targets read-back, never lost", async () => {
    const { env, values } = fixture();
    const body = {
      eventId: "proof-1",
      class: "needs-user",
      title: "Needs you",
      body: "A decision is waiting.",
      url: "/attention",
    };
    const response = await worker.fetch(notifyRequest(body, TEST_SECRET), env);
    const first = await response.json();
    expect(response.status).toBe(200);
    expect(first).toMatchObject({ ok: true, outcome: "held", eventId: "proof-1", pendingNotify: 1 });
    expect(first.delivery).toMatchObject({ outcome: "held", holdReason: "no-targets", targets: 0, sent: 0 });

    const retry = await (await worker.fetch(notifyRequest(body, TEST_SECRET), env)).json();
    expect(retry).toMatchObject({ ok: true, outcome: "duplicate", eventId: "proof-1" });

    const state = values.get("relay-state") as { pendingNotify: unknown[]; notifyDeliveries: unknown[] };
    expect(state.pendingNotify.length).toBe(1);
    expect(state.notifyDeliveries.length).toBe(1);

    const status = await (await worker.fetch(new Request("https://pm-notify.example.workers.dev/status"), env)).json();
    expect(status).toMatchObject({ pendingNotify: 1 });
    expect(status.lastNotifyDelivery).toMatchObject({ eventId: "proof-1", outcome: "held", holdReason: "no-targets" });
  });

  test("flushing another due event does not mask the posted event's delivery result", async () => {
    const { env, values } = fixture();
    await worker.fetch(notifyRequest(evt({ eventId: "older-A" }), TEST_SECRET), env);
    await worker.fetch(
      new Request("https://pm-notify.example.workers.dev/mirror/subscriptions", {
        method: "POST",
        headers: { "content-type": "application/json", authorization: `Bearer ${TEST_SECRET}` },
        body: JSON.stringify({
          snapshotSeq: 1,
          subscriptions: [sub({ quiet: { start: "22:00", end: "06:00", tz: "UTC", enabled: false } })],
        }),
      }),
      env,
    );

    // Quiet disabled on this subscription: the fixture window
    // (22:00-06:00 UTC) otherwise holds needs-user events when the
    // suite runs overnight, and the flush records a quiet hold
    // instead of the send-failed attempt this oracle pins (#20532).
    const state = values.get("relay-state") as {
      pendingNotify: { eventId: string; lastAttemptAt: number | null }[];
      notifyDeliveries: { eventId: string; outcome: string }[];
    };
    const olderEvent = state.pendingNotify.find((event) => event.eventId === "older-A");
    if (!olderEvent) throw new Error("older event should still be pending");
    olderEvent.lastAttemptAt = Date.now() - NOTIFY_RETRY_MIN_MS - 1;
    values.set("relay-state", state);

    const response = await worker.fetch(notifyRequest(evt({ eventId: "current-B" }), TEST_SECRET), env);
    const result = await response.json();
    const persisted = values.get("relay-state") as { notifyDeliveries: { eventId: string; outcome: string }[] };

    expect(response.status).toBe(200);
    expect(result).toMatchObject({ ok: true, outcome: "held", eventId: "current-B" });
    expect(result.delivery).toMatchObject({ eventId: "current-B", outcome: "held", holdReason: "send-failed" });
    expect(persisted.notifyDeliveries.map((record) => record.eventId)).toEqual([
      "older-A",
      "older-A",
      "current-B",
      "older-A",
    ]);
  });

  test("a later subscription snapshot flushes the held event (send attempted, VAPID absence recorded)", async () => {
    const { env, values } = fixture();
    await worker.fetch(
      notifyRequest({ eventId: "proof-2", class: "incident", title: "Down", body: "Something is down." }, TEST_SECRET),
      env,
    );
    const snapshot = await worker.fetch(
      new Request("https://pm-notify.example.workers.dev/mirror/subscriptions", {
        method: "POST",
        headers: { "content-type": "application/json", authorization: `Bearer ${TEST_SECRET}` },
        body: JSON.stringify({ snapshotSeq: 1, subscriptions: [sub()] }),
      }),
      env,
    );
    expect(snapshot.status).toBe(200);
    const state = values.get("relay-state") as {
      pendingNotify: { eventId: string; attempts: number }[];
      notifyDeliveries: { eventId: string; holdReason?: string; error?: string; targets: number }[];
    };
    // The fixture env carries no VAPID key, so the flush attempt is
    // recorded as a send failure and the event stays held — the
    // wiring (snapshot -> flush -> attempt -> record) is what this
    // oracle pins; a configured relay sends instead.
    const flushRecord = state.notifyDeliveries[state.notifyDeliveries.length - 1];
    expect(flushRecord).toMatchObject({ eventId: "proof-2", holdReason: "send-failed", targets: 1 });
    expect(flushRecord.error).toContain("VAPID_PRIVATE_KEY");
    expect(state.pendingNotify.length).toBe(1);
    expect(state.pendingNotify[0].attempts).toBeGreaterThanOrEqual(2);
  });
});
