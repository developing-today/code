// Caller-auth tests (#16886). Oracle: the fail-closed contract of
// src/auth.ts — no configuration state (absent, empty, malformed,
// inactive, route-less, wrong token) authorizes a read; exactly one
// state does: an active record whose SHA-256 matches the presented
// bearer token and whose routes include the requested route.
import { describe, expect, test } from "bun:test";
import { authorizeCaller, callerTableState, sha256Hex, timingSafeEqual } from "../src/auth.ts";

const TOKEN = "caller-token-for-tests";
const OTHER_ROUTE_TOKEN = "other-route-token";

async function readyTable() {
  const sha = await sha256Hex(TOKEN);
  const otherSha = await sha256Hex(OTHER_ROUTE_TOKEN);
  const state = callerTableState(
    JSON.stringify({
      [sha]: { label: "pm-console", routes: ["jobs:read"], active: true },
      [otherSha]: { label: "metrics", routes: ["metrics:read"], active: true },
    }),
  );
  if (state.kind !== "ready") throw new Error("table should be ready");
  return state;
}

function headers(token?: string): Headers {
  return new Headers(token ? { Authorization: `Bearer ${token}` } : {});
}

describe("callerTableState", () => {
  test("absent, empty, and empty-object config are unconfigured (fail closed)", () => {
    expect(callerTableState(undefined).kind).toBe("unconfigured");
    expect(callerTableState(null).kind).toBe("unconfigured");
    expect(callerTableState("").kind).toBe("unconfigured");
    expect(callerTableState("{}").kind).toBe("unconfigured");
    expect(callerTableState({}).kind).toBe("unconfigured");
  });

  test("unparseable or non-object config is malformed (fail closed)", () => {
    expect(callerTableState("not json").kind).toBe("malformed");
    expect(callerTableState("[1,2]").kind).toBe("malformed");
    expect(callerTableState(42).kind).toBe("malformed");
  });

  test("records with non-SHA-256 keys are dropped; an all-junk table is unconfigured", () => {
    expect(callerTableState({ nope: { routes: ["jobs:read"], active: true } }).kind).toBe("unconfigured");
  });

  test("an object (non-string) var is accepted, as wrangler JSON vars arrive parsed", async () => {
    const sha = await sha256Hex(TOKEN);
    const state = callerTableState({ [sha]: { routes: ["jobs:read"], active: true } });
    expect(state.kind).toBe("ready");
  });
});

describe("authorizeCaller", () => {
  test("unconfigured and malformed states deny every request", async () => {
    const h = headers(TOKEN);
    expect((await authorizeCaller({ kind: "unconfigured" }, h, "jobs:read")).ok).toBe(false);
    expect((await authorizeCaller({ kind: "malformed" }, h, "jobs:read")).ok).toBe(false);
  });

  test("the matching active route-scoped token is authorized", async () => {
    const state = await readyTable();
    const r = await authorizeCaller(state, headers(TOKEN), "jobs:read");
    expect(r.ok).toBe(true);
    if (r.ok) expect(r.label).toBe("pm-console");
  });

  test("missing or non-boolean active fields cannot authorize a matching route-scoped token", async () => {
    const sha = await sha256Hex(TOKEN);
    const malformedActiveValues: unknown[] = [undefined, null, "true", 1];

    for (const active of malformedActiveValues) {
      const record: Record<string, unknown> = { routes: ["jobs:read"] };
      if (active !== undefined) record.active = active;
      const state = callerTableState(JSON.stringify({ [sha]: record }));
      expect(await authorizeCaller(state, headers(TOKEN), "jobs:read")).toEqual({ ok: false, reason: "inactive" });
    }
  });

  test("missing, wrong, inactive, and wrong-route tokens are each denied", async () => {
    const state = await readyTable();
    expect(await authorizeCaller(state, headers(), "jobs:read")).toEqual({ ok: false, reason: "no-token" });
    expect(await authorizeCaller(state, headers("wrong-token"), "jobs:read")).toEqual({
      ok: false,
      reason: "unknown-token",
    });
    expect(await authorizeCaller(state, headers(OTHER_ROUTE_TOKEN), "jobs:read")).toEqual({
      ok: false,
      reason: "route-not-granted",
    });

    const sha = await sha256Hex(TOKEN);
    const inactive = callerTableState({ [sha]: { routes: ["jobs:read"], active: false } });
    expect(await authorizeCaller(inactive, headers(TOKEN), "jobs:read")).toEqual({
      ok: false,
      reason: "inactive",
    });
  });
});

describe("timingSafeEqual", () => {
  test("equal strings match, different or different-length strings do not", () => {
    expect(timingSafeEqual("abc", "abc")).toBe(true);
    expect(timingSafeEqual("abc", "abd")).toBe(false);
    expect(timingSafeEqual("abc", "abcd")).toBe(false);
  });
});
