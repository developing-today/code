import { beforeAll, describe, expect, it } from "vitest";
import { fetchMock } from "./fetch-mock";
import { searchService, ServiceError, type ServiceEnv } from "../src/service";
import { keyMaterial, queryKey } from "../src/key";
import { CEILING, CONTEXT, isLaunchpadUser } from "../src/space";

// Launchpad scope verification (#30921): when the caller states
// a Launchpad user, searchService must send it on the request
// and must refuse any answer whose reported
// effective_launchpad_user is not exactly that user — the mirror
// of the effective_ceiling / effective_corpora verifications.
// A service that ignored the scope (or scoped to someone else)
// must never have its answer served or cached as if it
// satisfied the scope. Oracle: the user the caller named; the
// fixture service reports scopes the test controls.

const env: ServiceEnv = {
  SERVICE_BASE: "https://service.test",
  SERVICE_TOKEN: "test-service-token",
  ACCESS_CLIENT_ID: "test-access-id",
  ACCESS_CLIENT_SECRET: "test-access-secret",
};

const ALICE = "alice-graph-id";
const BOB = "bob-graph-id";

let lastBody = "";
let reportedUser: unknown = ALICE;
let includeUser = true;

beforeAll(() => {
  fetchMock.activate();
  fetchMock.disableNetConnect();
  const origin = fetchMock.get("https://service.test");
  origin
    .intercept({
      path: "/v1/search",
      method: "POST",
      body: (b: string) => {
        lastBody = b;
        return true;
      },
    })
    .reply(() => ({
      statusCode: 200,
      data: JSON.stringify({
        status: "complete",
        effective_ceiling: "secret-bearing",
        ...(includeUser ? { effective_launchpad_user: reportedUser } : {}),
        total_results: 0,
        results: [],
      }),
      responseOptions: { headers: { "Content-Type": "application/json" } },
    }))
    .persist();
});

describe("searchService Launchpad scope (#30921)", () => {
  it("sends the user and accepts an exact effective_launchpad_user report", async () => {
    reportedUser = ALICE;
    includeUser = true;
    const { result } = await searchService(env, "q", 10, "secret-bearing", "hosted-per-user", undefined, ALICE);
    expect(JSON.parse(lastBody).launchpad_user).toBe(ALICE);
    expect(result.effective_launchpad_user).toBe(ALICE);
  });

  it("refuses an answer that reports no user (a service that ignored the scope)", async () => {
    includeUser = false;
    await expect(
      searchService(env, "q", 10, "secret-bearing", "hosted-per-user", undefined, ALICE),
    ).rejects.toMatchObject({ status: 502 });
  });

  it("refuses an answer scoped to a different user", async () => {
    includeUser = true;
    reportedUser = BOB;
    const err = await searchService(env, "q", 10, "secret-bearing", "hosted-per-user", undefined, ALICE).catch(
      (e: unknown) => e,
    );
    expect(err).toBeInstanceOf(ServiceError);
    expect((err as ServiceError).status).toBe(502);
    expect((err as ServiceError).message).toContain("effective_launchpad_user");
  });

  it("sends no launchpad_user on an unscoped request", async () => {
    reportedUser = ALICE;
    includeUser = true;
    await searchService(env, "q", 10, "secret-bearing", "hosted-per-user");
    expect(JSON.parse(lastBody).launchpad_user).toBeUndefined();
  });
});

describe("Launchpad key material (#30921)", () => {
  it("binds the user: scoped keys differ from unscoped and across users", async () => {
    const base = { q: "alpha", k: 10, ceiling: "secret-bearing" as const, context: CONTEXT, corpora: [] };
    const unscoped = await queryKey(base);
    const alice = await queryKey({ ...base, launchpadUser: ALICE });
    const bob = await queryKey({ ...base, launchpadUser: BOB });
    expect(alice).not.toBe(unscoped);
    expect(alice).not.toBe(bob);
    expect(alice).toBe(await queryKey({ ...base, launchpadUser: ALICE }));
  });

  it("leaves unscoped material byte-identical (schema 4)", () => {
    const material = keyMaterial({ q: "alpha", k: 10, ceiling: CEILING, context: CONTEXT, corpora: [] });
    expect(JSON.parse(material).v).toBe(4);
    expect(material).not.toContain("launchpad");
  });

  it("rejects a malformed user in key material", () => {
    expect(() =>
      keyMaterial({
        q: "alpha",
        k: 10,
        ceiling: "secret-bearing",
        context: CONTEXT,
        corpora: [],
        launchpadUser: "a/b",
      }),
    ).toThrow();
  });
});

describe("isLaunchpadUser (#30921)", () => {
  it("accepts graph-key and login shapes", () => {
    expect(isLaunchpadUser("a".repeat(64))).toBe(true);
    expect(isLaunchpadUser("dezren39")).toBe(true);
    expect(isLaunchpadUser(ALICE)).toBe(true);
  });

  it("rejects bad shapes, fail closed", () => {
    for (const bad of ["", "a b", "a/b", "a?b", "x".repeat(129), 42, null, undefined]) {
      expect(isLaunchpadUser(bad)).toBe(false);
    }
  });
});
