import { beforeAll, describe, expect, it } from "vitest";
import { fetchMock } from "./fetch-mock";
import { searchService, ServiceError, type ServiceEnv } from "../src/service";
import { VECTOR_BACKEND } from "../src/space";

// Corpus-scope verification at the service seam (#16880): when the
// caller requests a scope, searchService must send it on the
// request and must refuse any answer whose reported
// effective_corpora is not exactly that scope — the mirror of the
// effective_ceiling verification. Oracle: the scope the caller
// named; the fixture service reports scopes the test controls.

const env: ServiceEnv = {
  SERVICE_BASE: "https://service.test",
  SERVICE_TOKEN: "test-token",
  ACCESS_CLIENT_ID: "test-access-id",
  ACCESS_CLIENT_SECRET: "test-access-secret",
};

let lastBody = "";
let reportedScope: unknown = ["agent-memory"];
let includeScope = true;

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
        effective_ceiling: "personal",
        ...(includeScope ? { effective_corpora: reportedScope } : {}),
        total_results: 0,
        results: [],
      }),
      responseOptions: { headers: { "Content-Type": "application/json" } },
    }))
    .persist();
});

describe("searchService corpus scope (#16880)", () => {
  it("sends the canonical scope and accepts an exact effective_corpora report", async () => {
    reportedScope = ["agent-memory", "fleet-memory"];
    includeScope = true;
    const { result } = await searchService(env, "q", 10, "personal", "hosted-per-user", [
      "fleet-memory",
      "agent-memory",
      "fleet-memory",
    ]);
    expect(JSON.parse(lastBody).corpora).toEqual(["agent-memory", "fleet-memory"]);
    expect(result.effective_corpora).toEqual(["agent-memory", "fleet-memory"]);
    // The pinned vector strategy (#32979) rides every request.
    expect(JSON.parse(lastBody).vector_backend).toBe(VECTOR_BACKEND);
  });

  it("refuses an answer that reports no scope (a service that ignored the scope)", async () => {
    includeScope = false;
    await expect(searchService(env, "q", 10, "personal", "hosted-per-user", ["agent-memory"])).rejects.toMatchObject({
      status: 502,
    });
  });

  it("refuses an answer computed over a wider scope than requested", async () => {
    includeScope = true;
    reportedScope = ["agent-memory", "fleet-memory"];
    const err = await searchService(env, "q", 10, "personal", "hosted-per-user", ["agent-memory"]).catch(
      (e: unknown) => e,
    );
    expect(err).toBeInstanceOf(ServiceError);
    expect((err as ServiceError).status).toBe(502);
    expect((err as ServiceError).message).toContain("effective_corpora");
  });

  it("sends no corpora field and skips the check when unscoped", async () => {
    includeScope = false;
    const { result } = await searchService(env, "q", 10);
    expect(JSON.parse(lastBody)).not.toHaveProperty("corpora");
    expect(result.effective_ceiling).toBe("personal");
  });
});
