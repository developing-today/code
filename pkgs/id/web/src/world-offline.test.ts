import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import {
  loadWorldSnapshot,
  parseStoredWorldSnapshot,
  saveWorldSnapshot,
  worldSnapshotStoreKey,
  type StoredWorldSnapshot,
} from "./world-snapshot-store";
import {
  forgetOfflineWorkingSet,
  loadOfflineWorkingSet,
  offlineWorkingSetStoreKey,
  observationsFromSelectedResponse,
  parseStoredOfflineWorkingSet,
  planOfflineWorkingSet,
  saveOfflineWorkingSet,
} from "./offline-working-set";
import { clickWorldJoin } from "./world-test-connect";

/**
 * #10927 (shells v1 slice 1) behavioral tests: the browser shell's
 * offline read model. Oracle: the design record
 * (doc/2026-11-10T20-40-00Z_design_more_shells_v1) — the shell keeps
 * a local snapshot (last applied journal sequence + rendered state)
 * sufficient to READ the world fully offline; offline the shell is a
 * reader, not a writer; on reconnect it presents its last applied
 * sequence. A snapshot store entry that fails the same shape
 * discipline as the frame validators (safe non-negative integer
 * sequences/ids, string fields) is ignored, never rendered.
 */

const here = dirname(fileURLToPath(import.meta.url));

/** The world page markup, read from the Rust template so the test cannot drift from it. */
function worldPageMarkup(): string {
  const source = readFileSync(resolve(here, "../../crates/id-web/src/templates.rs"), "utf8");
  const start = source.indexOf("pub fn render_world_page");
  const open = source.indexOf('r#"', start);
  const close = source.indexOf('"#;', open);
  if (start < 0 || open < 0 || close < 0) throw new Error("world page template not found in templates.rs");
  return source.slice(open + 3, close);
}

class FakeSocket extends EventTarget {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;
  static readonly all: FakeSocket[] = [];

  readyState = FakeSocket.CONNECTING;
  bufferedAmount = 0;
  onclose: ((event: Event) => void) | null = null;
  readonly sentFrames: Array<Record<string, unknown>> = [];

  constructor(readonly url: string) {
    super();
    FakeSocket.all.push(this);
  }

  send(data: string): void {
    if (this.readyState !== FakeSocket.OPEN) throw new Error(`send on a socket in state ${this.readyState}`);
    this.sentFrames.push(JSON.parse(data) as Record<string, unknown>);
  }

  close(): void {
    if (this.readyState === FakeSocket.CLOSED) return;
    this.readyState = FakeSocket.CLOSED;
    setTimeout(() => this.dispatchEvent(new Event("close")), 0);
  }

  open(): void {
    this.readyState = FakeSocket.OPEN;
    this.dispatchEvent(new Event("open"));
  }

  deliver(frame: Record<string, unknown>): void {
    this.dispatchEvent(new MessageEvent("message", { data: JSON.stringify(frame) }));
  }

  sent(type: string): Array<Record<string, unknown>> {
    return this.sentFrames.filter((frame) => frame.type === type);
  }
}

class FakeResizeObserver {
  constructor(readonly callback: ResizeObserverCallback) {}
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}

class FakeServiceWorkerContainer extends EventTarget {
  notify(data: unknown): void {
    this.dispatchEvent(new MessageEvent("message", { data }));
  }
}

class MemoryStorage {
  private readonly map = new Map<string, string>();
  getItem(key: string): string | null {
    return this.map.get(key) ?? null;
  }
  setItem(key: string, value: string): void {
    this.map.set(key, value);
  }
  removeItem(key: string): void {
    this.map.delete(key);
  }
}

describe("offline working-set storage (#21852)", () => {
  it("derives readiness from the shared selected response and rejects malformed or leaking outcomes", () => {
    // Oracle: native and web consume the same selected transcript and yield
    // exactly the fixture plan; nulls, unrequested/denied values fail closed.
    const fixture = JSON.parse(readFileSync(resolve(here, "../../fixtures/offline-working-set.json"), "utf8"));
    const selected = fixture.selectedResponse;
    const local = Object.fromEntries(selected.locallySaved.map((id: string) => [id, selected.records[id] ?? null]));
    const observe = (selection: unknown, records: unknown) =>
      observationsFromSelectedResponse(fixture.request, selection, records, local);
    const inventory = observe(selected.selection, selected.records);
    expect(planOfflineWorkingSet(fixture.request, inventory)).toEqual(selected.expectedPlan);
    expect(() => observe([null, ...selected.selection.slice(1)], selected.records)).toThrow();
    expect(() => observe(selected.selection, { ...selected.records, "private-note": "secret" })).toThrow();
    expect(() => observe(selected.selection, { ...selected.records, unrequested: "secret" })).toThrow();
    expect(() => observe(selected.selection, {})).toThrow();
    const stale = observationsFromSelectedResponse(fixture.request, selected.selection, selected.records, {
      "public-note": "old",
    });
    expect(planOfflineWorkingSet(fixture.request, stale).readyObjects).toBe(0);
  });

  it("keeps lost local readback distinct from a budget refusal after filling the budget", () => {
    const plan = planOfflineWorkingSet({ ids: ["ready", "evicted", "refused", "local"], maxObjects: 1, maxBytes: 6 }, [
      { id: "ready", authorization: "granted", locallyAvailable: true, bytes: 6 },
      { id: "evicted", authorization: "granted", locallyAvailable: false, bytes: 4 },
      { id: "refused", authorization: "over_budget", locallyAvailable: false, bytes: 0 },
      { id: "local", authorization: "granted", locallyAvailable: true, bytes: 1 },
    ]);
    expect(plan.items).toEqual([
      { id: "ready", status: "ready" },
      { id: "evicted", status: "missing" },
      { id: "refused", status: "over_budget" },
      { id: "local", status: "over_budget" },
    ]);
    expect([plan.readyObjects, plan.readyBytes]).toEqual([1, 6]);
  });

  it("matches native readiness through eviction and two reconnect snapshots", () => {
    // These snapshots exercise only the shared planner, not the host transport.
    const fixture = JSON.parse(
      readFileSync(resolve(here, "../../fixtures/offline-working-set-reconnect.json"), "utf8"),
    ) as {
      request: Parameters<typeof planOfflineWorkingSet>[0];
      snapshots: {
        label: string;
        offline: boolean;
        inventory: Parameters<typeof planOfflineWorkingSet>[1];
        expected: ReturnType<typeof planOfflineWorkingSet>;
      }[];
    };
    for (const snapshot of fixture.snapshots) {
      expect(
        planOfflineWorkingSet(fixture.request, snapshot.inventory, snapshot.offline ? "offline" : "live"),
        snapshot.label,
      ).toEqual(snapshot.expected);
    }
    console.log("ID_OFFLINE_WORKING_SET_WEB_RECONNECT_OK");
  });

  it("matches the shared web and native-shell readiness fixture", () => {
    // Oracle: the shared fixture is the cross-presenter status/count contract;
    // presenters expose requested IDs and statuses only, never denied values.
    const fixture = JSON.parse(readFileSync(resolve(here, "../../fixtures/offline-working-set.json"), "utf8")) as {
      request: { ids: string[]; maxObjects: number; maxBytes: number };
      inventory: Array<{
        id: string;
        authorization: "granted" | "denied" | "missing" | "unverified";
        locallyAvailable: boolean;
        bytes: number;
      }>;
      expectedLive: unknown;
      expectedOffline: unknown;
    };
    const live = planOfflineWorkingSet(fixture.request, fixture.inventory);
    const offline = planOfflineWorkingSet(fixture.request, fixture.inventory, "offline");
    expect(live).toEqual(fixture.expectedLive);
    expect(offline).toEqual(fixture.expectedOffline);
    expect(JSON.stringify({ live, offline })).not.toContain("private metadata");
    expect(JSON.stringify({ live, offline })).not.toContain("1000");
  });

  it("stores only authorized, fitting local values under the requested caps", () => {
    // Oracle: persisted keys are a subset of planner-ready selections and
    // stored value count and UTF-8 JSON bytes never exceed request limits.
    const storage = new MemoryStorage() as unknown as Storage;
    const request = { ids: ["small", "private"], maxObjects: 1, maxBytes: 6 };
    const plan = planOfflineWorkingSet(request, [
      { id: "small", authorization: "granted", locallyAvailable: true, bytes: 4 },
      { id: "private", authorization: "denied", locallyAvailable: true, bytes: 20 },
    ]);
    expect(plan.items).toEqual([
      { id: "small", status: "ready" },
      { id: "private", status: "denied" },
    ]);
    expect(
      saveOfflineWorkingSet(storage, "example.test", "lobby", request, plan, {
        small: "ok",
        private: "secret",
      }),
    ).toBe(true);
    expect(offlineWorkingSetStoreKey("example.test", "lobby")).toBe("id-world-working-set:example.test:lobby");
    expect(loadOfflineWorkingSet(storage, "example.test", "lobby")).toEqual({
      version: 1,
      ids: ["small", "private"],
      maxObjects: 1,
      maxBytes: 6,
      savedRecords: { small: "ok" },
    });
    expect(loadOfflineWorkingSet(storage, "other.test", "lobby")).toBeNull();
    expect(
      parseStoredOfflineWorkingSet(
        JSON.stringify({
          version: 1,
          ids: ["small"],
          maxObjects: 0,
          maxBytes: 2,
          savedRecords: { small: "too large" },
        }),
      ),
    ).toBeNull();
  });

  it.each([
    ["missing", null],
    [
      "unchanged",
      JSON.stringify({
        version: 1,
        ids: ["small"],
        maxObjects: 1,
        maxBytes: 20,
        savedRecords: { small: "previous" },
      }),
    ],
  ] as const)("refuses a working-set save with %s readback", (_case, retained) => {
    const request = { ids: ["small"], maxObjects: 1, maxBytes: 20 };
    const key = offlineWorkingSetStoreKey("example.test", "arena");
    const plan = planOfflineWorkingSet(request, [
      { id: "small", authorization: "granted", locallyAvailable: true, bytes: 5 },
    ]);
    expect(plan.items).toEqual([{ id: "small", status: "ready" }]);
    const getItem = vi.fn(() => retained);
    const setItem = vi.fn();
    const storage = { getItem, setItem } as unknown as Storage;

    expect(saveOfflineWorkingSet(storage, "example.test", "arena", request, plan, { small: "new" })).toBe(false);
    expect(setItem).toHaveBeenCalledExactlyOnceWith(
      key,
      JSON.stringify({
        version: 1,
        ...request,
        savedRecords: { small: "new" },
      }),
    );
    expect(getItem).toHaveBeenCalledExactlyOnceWith(key);
  });

  it("does not report a successful save when storage writes fail", () => {
    // Oracle: a failed localStorage write cannot produce a saved-readiness claim.
    const storage = {
      getItem: () => null,
      setItem: () => {
        throw new Error("quota");
      },
      removeItem: () => {},
    } as unknown as Storage;
    const request = { ids: ["small"], maxObjects: 1, maxBytes: 8 };
    const plan = planOfflineWorkingSet(request, [
      { id: "small", authorization: "granted", locallyAvailable: true, bytes: 4 },
    ]);
    expect(saveOfflineWorkingSet(storage, "example.test", null, request, plan, { small: "ok" })).toBe(false);
  });
});

const sampleSnapshot: StoredWorldSnapshot = {
  world_id: "lobby",
  sequence: 5,
  participants: [{ id: 1, display_name: "ada" }],
  view: { kind: "text", text: "arena view" },
  view_revision: null,
  records: { note: "hello" },
};

describe("world snapshot store (#10927)", () => {
  it("keys entries per host and world, with the default world distinct", () => {
    expect(worldSnapshotStoreKey("example.test", null)).toBe("id-world-snapshot:example.test:");
    expect(worldSnapshotStoreKey("example.test", "arena")).toBe("id-world-snapshot:example.test:arena");
  });

  it("round-trips a stored snapshot", () => {
    const storage = new MemoryStorage() as unknown as Storage;
    saveWorldSnapshot(storage, "example.test", null, sampleSnapshot);
    expect(loadWorldSnapshot(storage, "example.test", null)).toEqual(sampleSnapshot);
    expect(loadWorldSnapshot(storage, "example.test", "arena")).toBeNull();
    expect(loadWorldSnapshot(storage, "other.test", null)).toBeNull();
  });

  it("rejects entries that fail the frame shape discipline", () => {
    expect(parseStoredWorldSnapshot(null)).toBeNull();
    expect(parseStoredWorldSnapshot("not json")).toBeNull();
    expect(parseStoredWorldSnapshot(JSON.stringify({ ...sampleSnapshot, sequence: -1 }))).toBeNull();
    expect(parseStoredWorldSnapshot(JSON.stringify({ ...sampleSnapshot, sequence: 1.5 }))).toBeNull();
    expect(
      parseStoredWorldSnapshot(JSON.stringify({ ...sampleSnapshot, participants: [{ id: "1", display_name: "ada" }] })),
    ).toBeNull();
    expect(
      parseStoredWorldSnapshot(JSON.stringify({ ...sampleSnapshot, view: { kind: "text", text: 42 } })),
    ).toBeNull();
    expect(parseStoredWorldSnapshot(JSON.stringify({ ...sampleSnapshot, records: [1, 2] }))).toBeNull();
  });
});

describe("world page offline read model (#10927)", () => {
  const realWebSocket = globalThis.WebSocket;
  const realResizeObserver = globalThis.ResizeObserver;
  const realServiceWorker = Object.getOwnPropertyDescriptor(navigator, "serviceWorker");
  let serviceWorker = new FakeServiceWorkerContainer();
  let root: HTMLElement;
  const q = <T extends HTMLElement>(selector: string): T => {
    const found = root.querySelector<T>(selector);
    if (!found) throw new Error(`missing ${selector}`);
    return found;
  };
  const status = () => q("[data-world-status]").textContent;

  beforeAll(async () => {
    vi.stubGlobal("WebSocket", FakeSocket);
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);
    Object.defineProperty(navigator, "serviceWorker", { configurable: true, value: serviceWorker });
    sessionStorage.clear();
    localStorage.clear();
    document.body.innerHTML = worldPageMarkup();
    await import("./world");
    root = document.querySelector<HTMLElement>("[data-world-app]") as HTMLElement;
    expect(root.dataset.initialized).toBe("true");
  });

  afterAll(() => {
    vi.stubGlobal("WebSocket", realWebSocket);
    vi.stubGlobal("ResizeObserver", realResizeObserver);
    if (realServiceWorker) Object.defineProperty(navigator, "serviceWorker", realServiceWorker);
    else Reflect.deleteProperty(navigator, "serviceWorker");
    document.body.innerHTML = "";
  });

  it("offers explicit ID and byte/object limits for an offline working-set plan", () => {
    // Oracle: a reader must be able to name a bounded request before the
    // page reports which currently authorized records are available offline.
    const section = root.querySelector<HTMLElement>("[data-world-working-set]");
    expect(section).not.toBeNull();
    expect(section?.querySelector("[data-world-working-set-ids]")).not.toBeNull();
    expect(section?.querySelector("[data-world-working-set-max-objects]")).not.toBeNull();
    expect(section?.querySelector("[data-world-working-set-max-bytes]")).not.toBeNull();
    expect(section?.querySelector("[data-world-working-set-plan]")).not.toBeNull();
    expect(section?.querySelector("[data-world-working-set-forget]")).not.toBeNull();
    expect(section?.querySelector("[data-world-working-set-results]")).not.toBeNull();
  });

  it("persists the snapshot store as frames arrive", async () => {
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    await clickWorldJoin(root);
    expect(FakeSocket.all).toHaveLength(1);
    const socket = FakeSocket.all[0];
    socket.open();
    expect(socket.sent("join")[0]?.after).toBeNull();

    socket.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 4, participants: [{ id: 1, display_name: "ada" }] },
    });
    expect(status()).toBe("Connected");
    socket.deliver({ type: "view", data: "arena view" });
    expect(socket.sent("records")).toHaveLength(1);
    socket.deliver({ type: "records", records: { note: "hello" }, next_after: null });
    socket.deliver({
      type: "event",
      event: { sequence: 5, participant_id: 1, kind: { kind: "chat", data: "hi" } },
    });

    const raw = localStorage.getItem(worldSnapshotStoreKey(window.location.host, null));
    expect(raw).not.toBeNull();
    const stored = parseStoredWorldSnapshot(raw);
    expect(stored?.world_id).toBe("lobby");
    expect(stored?.sequence).toBe(5);
    expect(stored?.participants).toEqual([{ id: 1, display_name: "ada" }]);
    expect(stored?.view).toEqual({ kind: "text", text: "arena view" });
    expect(stored?.records).toEqual({ note: "hello" });
  });

  it("after a reload, renders the stored snapshot offline and resumes from its sequence", async () => {
    // Reload: fresh module + fresh DOM, same localStorage. No
    // capability in session storage, so nothing auto-connects: the
    // page is offline and must read from the store alone.
    vi.resetModules();
    FakeSocket.all.length = 0;
    serviceWorker = new FakeServiceWorkerContainer();
    Object.defineProperty(navigator, "serviceWorker", { configurable: true, value: serviceWorker });
    sessionStorage.clear();
    document.body.innerHTML = worldPageMarkup();
    await import("./world");
    root = document.querySelector<HTMLElement>("[data-world-app]") as HTMLElement;
    expect(root.dataset.initialized).toBe("true");

    expect(FakeSocket.all).toHaveLength(0);
    expect(status()).toContain("Offline");
    expect(q("[data-world-participants]").textContent).toContain("ada");
    // Oracle: cached presence is stale until a fresh host snapshot; it is
    // visibly muted and explicitly labeled offline, then the live snapshot
    // restores the ordinary online presentation below.
    const offlineAda = q<HTMLElement>('[data-world-participants] [data-participant="1"]');
    expect(offlineAda.textContent).toContain("offline");
    expect(offlineAda.classList).toContain("opacity-60");
    expect(q("[data-world-view]").textContent).toContain("arena view");
    expect(q("[data-world-records]").textContent).toContain("hello");

    // Offline is a reader, not a writer: a chat submit is refused.
    q<HTMLInputElement>("[data-world-chat]").value = "anyone there?";
    q<HTMLFormElement>("[data-world-chat-form]").dispatchEvent(
      new Event("submit", { bubbles: true, cancelable: true }),
    );
    expect(status()).toBe("Join the world before chatting");
    expect(FakeSocket.all).toHaveLength(0);

    // The persisted sequence has no durable journal identity. Reconnect
    // must ask for an authoritative snapshot rather than replay from it.
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    await clickWorldJoin(root);
    expect(FakeSocket.all).toHaveLength(1);
    const socket = FakeSocket.all[0];
    socket.open();
    expect(socket.sent("join")).toHaveLength(1);
    expect(socket.sent("join")[0]).toMatchObject({ after: null });
    expect(socket.sent("join")[0]?.resume_token).toBeUndefined();

    // The journal was rebuilt with overlapping sequence numbers. The
    // host snapshot must replace the offline projection before live events
    // continue from the new history.
    socket.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 3, participants: [{ id: 2, display_name: "grace" }] },
    });
    socket.deliver({ type: "view", data: "rebuilt history view" });
    socket.deliver({ type: "records", records: { note: "rebuilt projection" }, next_after: null });
    socket.deliver({
      type: "event",
      event: { sequence: 4, participant_id: 2, kind: { kind: "chat", data: "continuous" } },
    });

    expect(q("[data-world-participants]").textContent).toContain("grace");
    expect(q("[data-world-participants]").textContent).not.toContain("ada");
    const onlineGrace = q<HTMLElement>('[data-world-participants] [data-participant="2"]');
    expect(onlineGrace.textContent).toBe("grace");
    expect(onlineGrace.classList).not.toContain("opacity-60");
    expect(q("[data-world-view]").textContent).toContain("rebuilt history view");
    expect(q("[data-world-records]").textContent).toContain("rebuilt projection");
    expect(q("[data-world-records]").textContent).not.toContain("hello");
    expect(loadWorldSnapshot(localStorage, window.location.host, null)?.sequence).toBe(4);
  });

  it("treats a notification as a hint and rebuilds from a fresh catch-up snapshot", async () => {
    // Oracle: the #10930 binding constraint says a sequence alone cannot
    // prove journal continuity. Even a hint at the same head can refer to
    // a rewritten journal, so clicking it must discard the resume unit and
    // accept the host's fresh projection/view rather than trust local data.
    const previous = FakeSocket.all.at(-1) as FakeSocket;
    previous.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 5, participants: [{ id: 1, display_name: "old ada" }] },
    });
    previous.deliver({ type: "view", data: "old host view" });
    previous.deliver({ type: "records", records: { note: "old projection" }, next_after: null });

    serviceWorker.notify({ type: "client.notify", head: 5, content: "must not be trusted or rendered" });
    await vi.waitFor(() => expect(FakeSocket.all.length).toBeGreaterThan(1));
    // The resync reuses this live session's one-time choice rather than
    // asking again: the notice stays hidden.
    expect(q("[data-world-connect-notice]").hidden).toBe(true);
    const resumed = FakeSocket.all.at(-1) as FakeSocket;
    resumed.open();
    expect(resumed.sent("join")[0]).toMatchObject({ after: null });
    expect(resumed.sent("join")[0]?.resume_token).toBeUndefined();

    // Same sequence, different projection and host-rendered view models a
    // rewritten journal. Fresh host state replaces the local read model.
    resumed.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 5, participants: [{ id: 2, display_name: "new grace" }] },
    });
    resumed.deliver({ type: "view", data: "new host view" });
    resumed.deliver({ type: "records", records: { note: "new projection" }, next_after: null });

    expect(q("[data-world-participants]").textContent).toContain("new grace");
    expect(q("[data-world-participants]").textContent).not.toContain("old ada");
    expect(q("[data-world-view]").textContent).toContain("new host view");
    expect(q("[data-world-records]").textContent).toContain("new projection");
    expect(q("[data-world-records]").textContent).not.toContain("old projection");
    expect(document.body.textContent).not.toContain("must not be trusted or rendered");
  });

  it("shows a bounded live plan from authorized, locally saved records and clears it on disconnect", async () => {
    // Oracle: only records received in the live authorized session and
    // read back from this host/world snapshot can be ready. The projection
    // reports IDs/status/counts only and is invalidated when the socket closes.
    vi.resetModules();
    FakeSocket.all.length = 0;
    serviceWorker = new FakeServiceWorkerContainer();
    Object.defineProperty(navigator, "serviceWorker", { configurable: true, value: serviceWorker });
    sessionStorage.clear();
    localStorage.clear();
    document.body.innerHTML = worldPageMarkup();
    await import("./world");
    root = document.querySelector<HTMLElement>("[data-world-app]") as HTMLElement;
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    await clickWorldJoin(root);

    const socket = FakeSocket.all.at(-1) as FakeSocket;
    socket.open();
    socket.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 1, participants: [{ id: 1, display_name: "ada" }] },
    });
    socket.deliver({
      type: "records",
      records: { small: "ok", private: "private-payload" },
      next_after: null,
    });

    q<HTMLInputElement>("[data-world-working-set-ids]").value = "small, private, missing";
    const maxObjects = q<HTMLInputElement>("[data-world-working-set-max-objects]");
    const maxBytes = q<HTMLInputElement>("[data-world-working-set-max-bytes]");
    const planButton = q<HTMLButtonElement>("[data-world-working-set-plan]");
    for (const [objects, bytes] of [
      ["", "6"],
      ["1", ""],
    ] as const) {
      maxObjects.value = objects;
      maxBytes.value = bytes;
      planButton.click();
      expect(socket.sent("selected_records")).toHaveLength(0);
      expect(planButton.disabled).toBe(false);
      expect(q("[data-world-working-set-status]").textContent).toContain("safe non-negative integer limits");
    }
    maxObjects.value = "1";
    maxBytes.value = "6";
    planButton.click();
    // Planning asks the world for the explicit IDs; the reply is the only
    // source of granted/denied/missing/over_budget outcomes.
    expect(socket.sent("selected_records")).toEqual([
      {
        type: "selected_records",
        capability: "guest-capability",
        requestId: 1,
        ids: ["small", "private", "missing"],
        maxObjects: 1,
        maxBytes: 6,
      },
    ]);
    // Ordinary full-record refreshes must coalesce, not lose the explicit
    // selection or its save intent while the selected request is in flight.
    q<HTMLButtonElement>("[data-world-records-refresh]").click();
    socket.deliver({ type: "records", records: { small: "ok" }, next_after: null });
    expect(socket.sent("selected_records")).toHaveLength(1);
    socket.deliver({
      type: "selected_records",
      requestId: 1,
      sequence: 1,
      selection: [
        { id: "small", status: "granted" },
        { id: "private", status: "over_budget" },
        { id: "missing", status: "missing" },
      ],
      records: { small: "ok" },
    });

    const results = q<HTMLOListElement>("[data-world-working-set-results]");
    expect(results.textContent).toContain("small: ready");
    expect(results.textContent).toContain("private: over_budget");
    expect(results.textContent).toContain("missing: missing");
    expect(results.textContent).not.toContain("private-payload");
    expect(q<HTMLOutputElement>("[data-world-working-set-status]").textContent).toContain("1 ready");
    expect(loadOfflineWorkingSet(localStorage, window.location.host, null)?.savedRecords).toEqual({ small: "ok" });

    q<HTMLInputElement>("[data-world-capability]").value = "";
    socket.close();
    await vi.waitFor(() => {
      expect(results.textContent).toContain("small: saved, authorization unverified");
      expect(q<HTMLOutputElement>("[data-world-working-set-status]").textContent).toContain("Saved but unverified");
    });

    // A complete response on reconnect is the only transition from
    // unverified to ready. The live inventory is reduced to model a grant change.
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    await clickWorldJoin(root);
    const reconnected = FakeSocket.all.at(-1) as FakeSocket;
    reconnected.open();
    reconnected.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 2, participants: [{ id: 1, display_name: "ada" }] },
    });
    reconnected.deliver({ type: "records", records: { small: "ok" }, next_after: null });
    // Revalidation is a request-scoped selected read, not a general
    // records inference: absent IDs stay missing even if the full map lacks them.
    expect(reconnected.sent("selected_records")).toEqual([
      {
        type: "selected_records",
        capability: "guest-capability",
        requestId: 2,
        ids: ["small", "private", "missing"],
        maxObjects: 1,
        maxBytes: 6,
      },
    ]);
    reconnected.deliver({
      type: "selected_records",
      requestId: 2,
      sequence: 2,
      selection: [
        { id: "small", status: "granted" },
        { id: "private", status: "missing" },
        { id: "missing", status: "missing" },
      ],
      records: { small: "ok" },
    });
    expect(results.textContent).toContain("small: ready");
    expect(results.textContent).toContain("private: missing");
    expect(q<HTMLOutputElement>("[data-world-working-set-status]").textContent).toContain("1 ready");

    // A later local eviction is detected by working-set readback even when
    // the host still returns the object; it cannot regain ready status.
    q<HTMLInputElement>("[data-world-capability]").value = "";
    reconnected.close();
    await vi.waitFor(() => expect(results.textContent).toContain("small: saved, authorization unverified"));
    const key = offlineWorkingSetStoreKey(window.location.host, null);
    const stored = JSON.parse(localStorage.getItem(key) ?? "{}") as Record<string, unknown>;
    localStorage.setItem(key, JSON.stringify({ ...stored, savedRecords: {} }));
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    await clickWorldJoin(root);
    const secondReconnect = FakeSocket.all.at(-1) as FakeSocket;
    secondReconnect.open();
    secondReconnect.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 3, participants: [{ id: 1, display_name: "ada" }] },
    });
    secondReconnect.deliver({ type: "records", records: { small: "ok" }, next_after: null });
    // A stale response must not consume the current request.
    secondReconnect.deliver({ type: "selected_records", requestId: 2, sequence: 2, selection: null, records: {} });
    secondReconnect.deliver({
      type: "selected_records",
      requestId: 3,
      sequence: 3,
      selection: [
        { id: "small", status: "granted" },
        { id: "private", status: "denied" },
        { id: "missing", status: "missing" },
      ],
      records: { small: "ok" },
    });
    expect(results.textContent).toContain("private: denied");
    expect(results.textContent).toContain("small: missing");
    expect(q<HTMLOutputElement>("[data-world-working-set-status]").textContent).toContain("0 ready");

    // Oracle: matching but malformed, stale, leaking or over-budget replies
    // fail closed without throwing, and leave an explicit retry available.
    for (const patch of [
      { selection: [null, null, null] },
      { sequence: 2 },
      { records: { small: "ok", unrequested: "secret" } },
      { records: { small: "this value exceeds the requested byte limit" } },
    ]) {
      q<HTMLButtonElement>("[data-world-working-set-plan]").click();
      const requestId = secondReconnect.sent("selected_records").at(-1)?.requestId;
      secondReconnect.deliver({
        type: "selected_records",
        requestId,
        sequence: 3,
        selection: [
          { id: "small", status: "granted" },
          { id: "private", status: "denied" },
          { id: "missing", status: "missing" },
        ],
        records: { small: "ok" },
        ...patch,
      });
      expect(results.textContent).toBe("");
      expect(q<HTMLOutputElement>("[data-world-working-set-status]").textContent).toContain("could not be verified");
      expect(q<HTMLButtonElement>("[data-world-working-set-plan]").disabled).toBe(false);
    }

    q<HTMLButtonElement>("[data-world-working-set-plan]").click();
    const pendingId = secondReconnect.sent("selected_records").at(-1)?.requestId;
    secondReconnect.deliver({
      type: "event",
      event: { sequence: 4, participant_id: 1, kind: { kind: "input", data: [] } },
    });
    secondReconnect.deliver({ type: "records", records: { small: "ok" }, next_after: null });
    expect(secondReconnect.sent("selected_records").at(-1)?.requestId).toBe(pendingId);
    secondReconnect.deliver({ type: "selected_records", requestId: pendingId, sequence: 3 });
    const retried = secondReconnect.sent("selected_records").at(-1)!;
    expect(retried.requestId).not.toBe(pendingId);
    expect(retried.ids).toEqual(["small", "private", "missing"]);
    secondReconnect.deliver({
      type: "selected_records",
      requestId: retried.requestId,
      sequence: 4,
      selection: [
        { id: "small", status: "granted" },
        { id: "private", status: "denied" },
        { id: "missing", status: "missing" },
      ],
      records: { small: "ok" },
    });
    expect(results.textContent).toContain("small: ready");
    expect(loadOfflineWorkingSet(localStorage, window.location.host, null)?.savedRecords).toEqual({ small: "ok" });
  });

  it("keeps a previously ready record unready after an authorization refusal until a fresh authorized reconnect", async () => {
    vi.resetModules();
    FakeSocket.all.length = 0;
    serviceWorker = new FakeServiceWorkerContainer();
    Object.defineProperty(navigator, "serviceWorker", { configurable: true, value: serviceWorker });
    sessionStorage.clear();
    localStorage.clear();
    document.body.innerHTML = worldPageMarkup();
    await import("./world");
    root = document.querySelector<HTMLElement>("[data-world-app]") as HTMLElement;
    const input = q<HTMLInputElement>("[data-world-capability]");
    const plan = q<HTMLButtonElement>("[data-world-working-set-plan]");
    const results = q<HTMLOListElement>("[data-world-working-set-results]");
    const status = q<HTMLOutputElement>("[data-world-working-set-status]");
    const contents = "fixture-content-not-listed";
    const key = offlineWorkingSetStoreKey(window.location.host, null);
    localStorage.setItem(
      key,
      JSON.stringify({
        version: 1,
        ids: ["small"],
        maxObjects: 1,
        maxBytes: 64,
        savedRecords: { small: contents },
      }),
    );

    const join = async (sequence: number) => {
      input.value = "guest-capability";
      await clickWorldJoin(root);
      const joined = FakeSocket.all.at(-1)!;
      joined.open();
      joined.deliver({
        type: "snapshot",
        snapshot: { world_id: "lobby", current_sequence: sequence, participants: [{ id: 1, display_name: "ada" }] },
      });
      joined.deliver({ type: "records", records: {}, next_after: null });
      return joined;
    };
    const granted = (requestId: unknown, sequence: number) => ({
      type: "selected_records",
      requestId,
      sequence,
      selection: [{ id: "small", status: "granted" }],
      records: { small: contents },
    });
    const expectSmall = (state: "ready" | "denied" | "missing") => {
      const ready = state === "ready";
      const label = ready ? "Available offline" : "Not available offline";
      expect(Array.from(results.children, (row) => row.textContent)).toEqual([label, `small: ${state}`]);
      const indicator = results.firstElementChild;
      expect(indicator?.getAttribute("data-offline-readiness")).toBe(ready ? "ready" : "not-cached");
      expect(indicator?.getAttribute("aria-label")).toBe(`Offline readiness: ${label}`);
    };
    const first = await join(1);
    const allowed = first.sent("selected_records").at(-1)!;
    first.deliver(granted(allowed.requestId, 1));
    expectSmall("ready");

    q<HTMLInputElement>("[data-world-working-set-ids]").value = "small";
    q<HTMLInputElement>("[data-world-working-set-max-objects]").value = "1";
    q<HTMLInputElement>("[data-world-working-set-max-bytes]").value = "64";
    plan.click();
    const current = first.sent("selected_records").at(-1)!;
    expect(current.requestId).not.toBe(allowed.requestId);
    first.deliver({
      type: "selected_records",
      requestId: current.requestId,
      selection: [{ id: "small", status: "denied" }],
      records: {},
    });
    expectSmall("denied");
    expect(status.textContent).toContain("0 ready");
    first.deliver(granted(allowed.requestId, 1));
    expectSmall("denied");
    expect(status.textContent).not.toContain(contents);

    input.value = "";
    first.close();
    const next = await join(2);
    expect(next).not.toBe(first);
    const retry = next.sent("selected_records").at(-1)!;
    expect(retry.ids).toEqual(["small"]);
    // The explicit denied save replaces cached values with the empty plan.
    // A fresh read may grant access, but it cannot recreate local readiness.
    next.deliver(granted(retry.requestId, 2));
    expectSmall("missing");
    expect(status.textContent).toContain("0 ready");
    plan.click();
    const save = next.sent("selected_records").at(-1)!;
    next.deliver(granted(save.requestId, 2));
    expectSmall("ready");
    expect(results.textContent).not.toContain(contents);
  });

  it("saves the first selected record with the unmodified form limits", async () => {
    vi.resetModules();
    FakeSocket.all.length = 0;
    serviceWorker = new FakeServiceWorkerContainer();
    Object.defineProperty(navigator, "serviceWorker", { configurable: true, value: serviceWorker });
    sessionStorage.clear();
    localStorage.clear();
    document.body.innerHTML = worldPageMarkup();
    await import("./world");
    root = document.querySelector<HTMLElement>("[data-world-app]") as HTMLElement;
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    await clickWorldJoin(root);
    const socket = FakeSocket.all.at(-1) as FakeSocket;
    socket.open();
    socket.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 1, participants: [{ id: 1, display_name: "ada" }] },
    });
    socket.deliver({ type: "records", records: { small: "ok" }, next_after: null });

    q<HTMLInputElement>("[data-world-working-set-ids]").value = "small";
    q<HTMLButtonElement>("[data-world-working-set-plan]").click();
    expect(socket.sent("selected_records")).toEqual([
      {
        type: "selected_records",
        capability: "guest-capability",
        requestId: 1,
        ids: ["small"],
        maxObjects: 20,
        maxBytes: 786432,
      },
    ]);
    socket.deliver({
      type: "selected_records",
      requestId: 1,
      sequence: 1,
      selection: [{ id: "small", status: "granted" }],
      records: { small: "ok" },
    });
    expect(loadOfflineWorkingSet(localStorage, window.location.host, null)?.savedRecords).toEqual({ small: "ok" });
    expect(q<HTMLOutputElement>("[data-world-working-set-status]").textContent).toContain("1 ready");
  });

  it("forgets only the selected world's working set and fences a late save", async () => {
    vi.resetModules();
    FakeSocket.all.length = 0;
    serviceWorker = new FakeServiceWorkerContainer();
    Object.defineProperty(navigator, "serviceWorker", { configurable: true, value: serviceWorker });
    sessionStorage.clear();
    localStorage.clear();
    document.body.innerHTML = worldPageMarkup();
    await import("./world");
    root = document.querySelector<HTMLElement>("[data-world-app]") as HTMLElement;
    const host = window.location.host;
    const key = offlineWorkingSetStoreKey(host, null);
    const otherKey = offlineWorkingSetStoreKey(host, "other");
    const snapshotKey = worldSnapshotStoreKey(host, null);
    const cached = JSON.stringify({
      version: 1,
      ids: ["small"],
      maxObjects: 1,
      maxBytes: 20,
      savedRecords: { small: "ok" },
    });
    localStorage.setItem(key, cached);
    localStorage.setItem(otherKey, cached);
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    await clickWorldJoin(root);
    const socket = FakeSocket.all.at(-1) as FakeSocket;
    socket.open();
    socket.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 1, participants: [{ id: 1, display_name: "ada" }] },
    });
    socket.deliver({ type: "records", records: { small: "ok" }, next_after: null });
    const initial = socket.sent("selected_records").at(-1)!;
    socket.deliver({
      type: "selected_records",
      requestId: initial.requestId,
      sequence: 1,
      selection: [{ id: "small", status: "granted" }],
      records: { small: "ok" },
    });

    q<HTMLInputElement>("[data-world-working-set-ids]").value = "small";
    q<HTMLInputElement>("[data-world-working-set-max-objects]").value = "1";
    q<HTMLInputElement>("[data-world-working-set-max-bytes]").value = "20";
    q<HTMLButtonElement>("[data-world-working-set-plan]").click();
    const save = socket.sent("selected_records").at(-1)!;
    expect(save.requestId).not.toBe(initial.requestId);
    localStorage.setItem(snapshotKey, "separate snapshot bytes");
    q<HTMLButtonElement>("[data-world-working-set-forget]").click();
    expect(socket.sent("selected_records").at(-1)?.requestId).toBe(save.requestId);
    socket.deliver({
      type: "selected_records",
      requestId: save.requestId,
      sequence: 1,
      selection: [{ id: "small", status: "granted" }],
      records: { small: "ok" },
    });

    expect(localStorage.getItem(key)).toBeNull();
    expect(localStorage.getItem(otherKey)).toBe(cached);
    expect(localStorage.getItem(snapshotKey)).toBe("separate snapshot bytes");
    expect(q<HTMLInputElement>("[data-world-working-set-ids]").value).toBe("");
    expect(q<HTMLOutputElement>("[data-world-working-set-status]").textContent).toContain("forgotten");
    q<HTMLInputElement>("[data-world-capability]").value = "";
    socket.close();
    await vi.waitFor(() => {
      expect(q<HTMLOutputElement>("[data-world-working-set-status]").textContent).toContain("No saved working set");
    });
    expect(
      forgetOfflineWorkingSet(
        {
          removeItem: () => {},
          getItem: () => cached,
        } as unknown as Storage,
        host,
        null,
      ),
    ).toBe(false);
  });

  it("keeps input effects gated through reconnects and allows an explicit joined action", async () => {
    // Oracle: connection/open/snapshot/records transitions emit zero game
    // input frames; an explicit form submit after the joined snapshot emits
    // exactly one input frame on the current socket.
    vi.resetModules();
    FakeSocket.all.length = 0;
    serviceWorker = new FakeServiceWorkerContainer();
    Object.defineProperty(navigator, "serviceWorker", { configurable: true, value: serviceWorker });
    sessionStorage.clear();
    localStorage.clear();
    document.body.innerHTML = worldPageMarkup();
    await import("./world");
    root = document.querySelector<HTMLElement>("[data-world-app]") as HTMLElement;
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    await clickWorldJoin(root);

    const first = FakeSocket.all.at(-1) as FakeSocket;
    first.open();
    q<HTMLInputElement>("[data-world-input]").value = "inc";
    q<HTMLFormElement>("[data-world-input-form]").dispatchEvent(
      new Event("submit", { bubbles: true, cancelable: true }),
    );
    expect(first.sent("input")).toHaveLength(0);
    first.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 1, participants: [{ id: 1, display_name: "ada" }] },
    });
    first.deliver({ type: "records", records: { note: "first" }, next_after: null });
    expect(first.sent("input")).toHaveLength(0);

    q<HTMLInputElement>("[data-world-capability]").value = "";
    first.close();
    await vi.waitFor(() => expect(status()).toBe("Disconnected; retrying…"));
    expect(first.sent("input")).toHaveLength(0);

    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    await clickWorldJoin(root);
    const second = FakeSocket.all.at(-1) as FakeSocket;
    second.open();
    second.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 2, participants: [{ id: 1, display_name: "ada" }] },
    });
    second.deliver({ type: "records", records: { note: "second" }, next_after: null });
    expect(second.sent("input")).toHaveLength(0);

    q<HTMLInputElement>("[data-world-capability]").value = "";
    second.close();
    await vi.waitFor(() => expect(status()).toBe("Disconnected; retrying…"));
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    await clickWorldJoin(root);
    const third = FakeSocket.all.at(-1) as FakeSocket;
    third.open();
    third.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 3, participants: [{ id: 1, display_name: "ada" }] },
    });
    third.deliver({ type: "records", records: { note: "third" }, next_after: null });

    expect(first.sent("input")).toHaveLength(0);
    expect(second.sent("input")).toHaveLength(0);
    expect(third.sent("input")).toHaveLength(0);
    q<HTMLInputElement>("[data-world-input]").value = "inc";
    q<HTMLFormElement>("[data-world-input-form]").dispatchEvent(
      new Event("submit", { bubbles: true, cancelable: true }),
    );
    expect(third.sent("input")).toHaveLength(1);
    expect(third.sent("input")[0]?.data_hex).toBe("696e63");
  });
});
