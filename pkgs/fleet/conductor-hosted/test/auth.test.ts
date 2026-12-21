// Caller-auth tests for fleet-conductor-hosted (#16851 scaffold).
// Oracle: fail closed — no configuration of the caller table
// authorizes a request without a matching, active, route-scoped
// record (the invariant stated in src/auth.ts).
import { describe, expect, test } from "bun:test";
import { authorizeCaller, callerTableState, sha256Hex } from "../src/auth.ts";

async function tableFor(token: string, routes: string[], active = true) {
  const sha = await sha256Hex(token);
  return callerTableState({ [sha]: { label: "t", routes, active } });
}

function headers(token?: string): Headers {
  return new Headers(token ? { Authorization: `Bearer ${token}` } : {});
}

describe("callerTableState", () => {
  test("absent and empty tables are unconfigured", () => {
    expect(callerTableState(undefined).kind).toBe("unconfigured");
    expect(callerTableState("").kind).toBe("unconfigured");
    expect(callerTableState({}).kind).toBe("unconfigured");
  });

  test("unparseable JSON is malformed", () => {
    expect(callerTableState("{nope").kind).toBe("malformed");
  });
});

describe("authorizeCaller", () => {
  test("unconfigured table authorizes nobody", async () => {
    const r = await authorizeCaller(callerTableState(undefined), headers("x"), "driver:read");
    expect(r.ok).toBe(false);
  });

  test("missing token is denied", async () => {
    const r = await authorizeCaller(await tableFor("tok", ["driver:read"]), headers(), "driver:read");
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.reason).toBe("no-token");
  });

  test("inactive record is denied", async () => {
    const r = await authorizeCaller(await tableFor("tok", ["driver:read"], false), headers("tok"), "driver:read");
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.reason).toBe("inactive");
  });

  test("a token scoped to another route is denied here", async () => {
    const r = await authorizeCaller(await tableFor("tok", ["other:read"]), headers("tok"), "driver:read");
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.reason).toBe("route-not-granted");
  });

  test("a matching active route-scoped token is authorized", async () => {
    const r = await authorizeCaller(await tableFor("tok", ["driver:read"]), headers("tok"), "driver:read");
    expect(r.ok).toBe(true);
  });
});
