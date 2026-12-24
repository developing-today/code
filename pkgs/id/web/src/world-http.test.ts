import { describe, expect, it, vi } from "vitest";
import {
  advanceHostViewCursor,
  HOST_VIEW_MAX_PAGES,
  parseGrantPageResponse,
  parseWorldHostViewPage,
  parseWorldInviteResponse,
  resolveCurrentWorldRelease,
  verifyCurrentReleasePayload,
  WorldRequestTimeoutError,
} from "./world-http";
import { TEST_RELEASE_IDENTITY, verifiedWorldReleaseFixture } from "./world-test-connect";

// Oracle: the server contracts in pkgs/id/src/web/world_ws.rs —
// HostViewResponse (all fields always present; snapshot/view/surface/
// next_after nullable) and the invite handler's { capability,
// display_name } with a non-empty string capability. The malformed cases
// are the ones issue #7833 probed live against the unguarded page.

const validSnapshot = {
  world_id: "arena",
  current_sequence: 7,
  active_module_hash: null,
  participants: [{ id: 1, display_name: "ann" }],
};

const validPage = {
  snapshot: validSnapshot,
  view: "hello",
  surface: null,
  records_sequence: 42,
  records: { greeting: "hi" },
  next_after: null,
};

describe("parseWorldHostViewPage", () => {
  it("accepts a well-formed page (control)", () => {
    expect(parseWorldHostViewPage(validPage)).toEqual(validPage);
  });

  it("accepts a later page with null snapshot/view/surface and a string next_after", () => {
    const page = { ...validPage, snapshot: null, view: null, next_after: "greeting" };
    expect(parseWorldHostViewPage(page)).toEqual(page);
  });

  it.each([null, {}, [], "abc", 42])("rejects a non-object or empty body: %j", (payload) => {
    expect(() => parseWorldHostViewPage(payload)).toThrow(/^Host view unavailable/);
  });

  it("rejects records that are not a plain object (the per-character render case)", () => {
    expect(() => parseWorldHostViewPage({ ...validPage, records: "abc" })).toThrow(/^Host view unavailable/);
    expect(() => parseWorldHostViewPage({ ...validPage, records: null })).toThrow(/^Host view unavailable/);
    expect(() => parseWorldHostViewPage({ ...validPage, records: [] })).toThrow(/^Host view unavailable/);
  });

  it("rejects a non-number records_sequence", () => {
    expect(() => parseWorldHostViewPage({ ...validPage, records_sequence: "42" })).toThrow(/^Host view unavailable/);
    expect(() => parseWorldHostViewPage({ ...validPage, records_sequence: Number.NaN })).toThrow(
      /^Host view unavailable/,
    );
  });

  it("rejects a wrong-typed next_after", () => {
    expect(() => parseWorldHostViewPage({ ...validPage, next_after: 3 })).toThrow(/^Host view unavailable/);
  });

  it("rejects a snapshot that fails the snapshot guard", () => {
    expect(() => parseWorldHostViewPage({ ...validPage, snapshot: { world_id: "arena" } })).toThrow(
      /^Host view unavailable/,
    );
    expect(() =>
      parseWorldHostViewPage({ ...validPage, snapshot: { ...validSnapshot, participants: [{ id: "1" }] } }),
    ).toThrow(/^Host view unavailable/);
  });
});

describe("parseWorldInviteResponse", () => {
  it("accepts a well-formed invite (control)", () => {
    expect(parseWorldInviteResponse({ capability: "cap-abc-123", display_name: "guest" })).toEqual({
      capability: "cap-abc-123",
      display_name: "guest",
    });
  });

  it.each([null, {}, [], "abc", 42])("rejects a non-object or empty body: %j", (payload) => {
    expect(() => parseWorldInviteResponse(payload)).toThrow(/^Invite failed/);
  });

  it("rejects a missing, empty, or non-string capability (the persisted-'undefined' case)", () => {
    expect(() => parseWorldInviteResponse({ display_name: "guest" })).toThrow(/^Invite failed/);
    expect(() => parseWorldInviteResponse({ capability: "" })).toThrow(/^Invite failed/);
    expect(() => parseWorldInviteResponse({ capability: 123 })).toThrow(/^Invite failed/);
    expect(() => parseWorldInviteResponse({ capability: null })).toThrow(/^Invite failed/);
  });

  it("falls back to a null display_name when it is absent or wrong-typed", () => {
    expect(parseWorldInviteResponse({ capability: "cap-abc-123" })).toEqual({
      capability: "cap-abc-123",
      display_name: null,
    });
    expect(parseWorldInviteResponse({ capability: "cap-abc-123", display_name: 7 })).toEqual({
      capability: "cap-abc-123",
      display_name: null,
    });
  });
});

describe("parseGrantPageResponse", () => {
  it("accepts the fixed-text current permissions and baseline history", () => {
    const payload = {
      worlds: [
        {
          world_id: "arena",
          current: [
            { class: "device.location", message: "Use this device's location.", deniable: true, load_bearing: false },
          ],
          history: [{ at: "2026-11-25T08:00:00Z", kind: "accept", message_set: ["device.location"] }],
        },
      ],
    };
    expect(parseGrantPageResponse(payload)).toEqual(payload);
  });

  it.each([null, {}, { worlds: [{}] }, { worlds: [{ world_id: "arena", current: [null], history: [] }] }])(
    "rejects malformed listing data without returning a partial page: %j",
    (payload) => expect(() => parseGrantPageResponse(payload)).toThrow(/^Grant page unavailable:/),
  );
});

describe("advanceHostViewCursor (#9043)", () => {
  it("ends paging on a null cursor (control)", () => {
    expect(advanceHostViewCursor({ previous: null, next: null, page: 1 })).toBeNull();
    expect(advanceHostViewCursor({ previous: "a", next: null, page: 2 })).toBeNull();
  });

  it("passes an advancing cursor through (control)", () => {
    expect(advanceHostViewCursor({ previous: null, next: "a", page: 1 })).toBe("a");
    expect(advanceHostViewCursor({ previous: "a", next: "b", page: 2 })).toBe("b");
  });

  it("refuses a cursor that repeats the one just requested", () => {
    expect(() => advanceHostViewCursor({ previous: "a", next: "a", page: 2 })).toThrow(
      /^Host view unavailable: records cursor did not advance/,
    );
  });

  it("refuses to page past the named bound even with advancing cursors", () => {
    expect(() => advanceHostViewCursor({ previous: "a", next: "b", page: HOST_VIEW_MAX_PAGES })).toThrow(
      /^Host view unavailable: records paging exceeded/,
    );
    expect(advanceHostViewCursor({ previous: "a", next: "b", page: HOST_VIEW_MAX_PAGES - 1 })).toBe("b");
  });
});

// Oracle: the current-release GETs are idempotent, so a transport failure
// earns exactly one retry; a request that never answers must fail with the
// typed timeout error inside its bound instead of wedging world loading.
describe("resolveCurrentWorldRelease request bounds", () => {
  const jsonResponse = (body: unknown) =>
    ({ ok: true, status: 200, json: async () => body, arrayBuffer: async () => new ArrayBuffer(0) }) as Response;

  it("fails a never-resolving request with the typed timeout error inside the bound", async () => {
    const fetcher = vi.fn(
      (_url: string, init: RequestInit) =>
        new Promise<Response>((_resolve, reject) => {
          init.signal?.addEventListener("abort", () => reject(new Error("aborted")));
        }),
    ) as unknown as typeof fetch;
    const started = Date.now();
    const error = await resolveCurrentWorldRelease(null, "cap", fetcher, { timeoutMs: 25 }).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(WorldRequestTimeoutError);
    expect((error as WorldRequestTimeoutError).timeoutMs).toBe(25);
    expect((error as WorldRequestTimeoutError).url).toContain("/api/world/current-release?");
    // One initial attempt plus the single bounded retry — no more.
    expect(fetcher).toHaveBeenCalledTimes(2);
    expect(Date.now() - started).toBeLessThan(5_000);
  });

  it("retries a transport failure once and then resolves the release", async () => {
    const { proof, moduleBytes } = verifiedWorldReleaseFixture();
    let proofCalls = 0;
    const fetcher = vi.fn(async (url: string) => {
      if (url.includes("/module?")) {
        const body = new ArrayBuffer(moduleBytes.byteLength);
        new Uint8Array(body).set(moduleBytes);
        return { ok: true, status: 200, arrayBuffer: async () => body } as Response;
      }
      proofCalls++;
      if (proofCalls === 1) throw new TypeError("network down");
      return jsonResponse(proof);
    }) as unknown as typeof fetch;
    const release = await resolveCurrentWorldRelease(null, "cap", fetcher, { timeoutMs: 1_000 });
    expect(proofCalls).toBe(2);
    expect(release.moduleHash).toBe("ab".repeat(32));
  });

  it("rejects a whitespace-only capability before issuing any request", async () => {
    const fetcher = vi.fn() as unknown as typeof fetch;
    await expect(resolveCurrentWorldRelease(null, "   ", fetcher)).rejects.toThrow(
      "Release unavailable: a join capability is required",
    );
    expect(fetcher).not.toHaveBeenCalled();
  });

  it("fails closed with Release unavailable when the 200 proof body is not valid JSON", async () => {
    const fetcher = vi.fn(async () => ({
      ok: true,
      status: 200,
      json: async () => {
        throw new SyntaxError("Unexpected token < in JSON");
      },
    })) as unknown as typeof fetch;
    await expect(resolveCurrentWorldRelease(null, "cap", fetcher, { timeoutMs: 1_000 })).rejects.toThrow(
      "Release unavailable: current release response is not valid JSON",
    );
  });

  it("does not retry an HTTP error response", async () => {
    const fetcher = vi.fn(
      async () => ({ ok: false, status: 503, json: async () => ({}) }) as Response,
    ) as unknown as typeof fetch;
    await expect(resolveCurrentWorldRelease(null, "cap", fetcher, { timeoutMs: 1_000 })).rejects.toThrow(
      "Release unavailable: proof request returned 503",
    );
    expect(fetcher).toHaveBeenCalledTimes(1);
  });
});

describe("current release proof", () => {
  it("verifies signed publisher provenance, the exact payload bytes, and the capability table", async () => {
    const { proof, moduleBytes } = verifiedWorldReleaseFixture();
    await expect(verifyCurrentReleasePayload(proof, moduleBytes)).resolves.toEqual({
      moduleHash: "ab".repeat(32),
      releaseIdentity: TEST_RELEASE_IDENTITY,
      publisher: "2b2d6e752cf9ac96bb7372560943765048be42cd581b107051bd8548673218e1",
      messageSet: [
        "app.ipc",
        "chat.read",
        "chat.write",
        "device.clipboard.read",
        "device.clipboard.write",
        "device.form",
        "device.keyboard",
        "device.location",
        "device.microphone.capture",
        "device.notify",
        "device.screen",
        "device.speaker",
        "exec.python",
        "fs.read.selected",
        "fs.sandbox",
        "layout.background",
        "layout.integrate",
        "net.out",
        "stream.write",
        "world.notify",
        "world.portal",
        "world.presence",
        "world.records",
        "world.schedule",
        "world.storage",
      ],
      tableVersion: 3,
    });
  });

  it("holds when active bytes, publisher trust, or the signed capability table is unknown", async () => {
    const { proof, moduleBytes } = verifiedWorldReleaseFixture();
    const changedBytes = moduleBytes.slice();
    changedBytes[0] ^= 1;
    await expect(verifyCurrentReleasePayload(proof, changedBytes)).rejects.toThrow(/module bytes/);

    const missing = structuredClone(proof) as Record<string, unknown>;
    missing.active_module_provenance = null;
    await expect(verifyCurrentReleasePayload(missing, moduleBytes)).rejects.toThrow(/provenance/);

    const unsupported = structuredClone(proof) as Record<string, any>;
    const build = unsupported.active_module_provenance.build;
    const manifest = JSON.parse(build.release_manifest);
    manifest.capability_release.table_version = 99;
    build.release_manifest = JSON.stringify(manifest);
    await expect(verifyCurrentReleasePayload(unsupported, moduleBytes)).rejects.toThrow(/unsupported/);

    const underdeclared = structuredClone(proof) as Record<string, any>;
    const underdeclaredManifest = JSON.parse(underdeclared.active_module_provenance.build.release_manifest);
    underdeclaredManifest.capability_release.message_set = ["chat.write"];
    underdeclared.active_module_provenance.build.release_manifest = JSON.stringify(underdeclaredManifest);
    await expect(verifyCurrentReleasePayload(underdeclared, moduleBytes)).rejects.toThrow(/message set/);
  });
});
