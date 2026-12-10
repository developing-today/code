import { beforeAll, describe, expect, it } from "vitest";
import { fetchMock } from "./fetch-mock";
import { searchService, ServiceError, type ServiceEnv } from "../src/service";
import { CANONICAL_CEILING, CEILINGS, reportsCeiling } from "../src/space";

// Effective-ceiling verification across the #13506 stage-4 output
// cutover: the search service reports `effective_ceiling` under the
// canonical ladder name (public < internal < private < sensitive),
// an older service under the legacy name. The Worker must accept
// exactly the requested rung in either spelling and refuse every
// other value with a 502 before anything can be cached. Oracle: the
// ladder recorded in #13506; the fixture service reports the value
// the test controls.

const env: ServiceEnv = {
  SERVICE_BASE: "https://ceiling.test",
  SERVICE_TOKEN: "test-token",
  ACCESS_CLIENT_ID: "test-access-id",
  ACCESS_CLIENT_SECRET: "test-access-secret",
};

let reported: unknown = "internal";

beforeAll(() => {
  fetchMock.activate();
  fetchMock.disableNetConnect();
  fetchMock
    .get("https://ceiling.test")
    .intercept({ path: "/v1/search", method: "POST" })
    .reply(() => ({
      statusCode: 200,
      data: JSON.stringify({ status: "complete", effective_ceiling: reported, total_results: 0, results: [] }),
      responseOptions: { headers: { "Content-Type": "application/json" } },
    }))
    .persist();
});

describe("reportsCeiling (#13506 stage 4)", () => {
  it("maps every rung to its canonical ladder name", () => {
    expect(CANONICAL_CEILING).toEqual({
      shareable: "public",
      personal: "internal",
      "local-only": "private",
      "secret-bearing": "sensitive",
    });
  });

  it("accepts exactly the same rung in either spelling", () => {
    for (const ceiling of CEILINGS) {
      for (const other of CEILINGS) {
        const same = other === ceiling;
        expect(reportsCeiling(other, ceiling)).toBe(same);
        expect(reportsCeiling(CANONICAL_CEILING[other], ceiling)).toBe(same);
      }
      expect(reportsCeiling(undefined, ceiling)).toBe(false);
      expect(reportsCeiling(ceiling.toUpperCase(), ceiling)).toBe(false);
    }
  });
});

describe("searchService effective_ceiling check across the output cutover", () => {
  it("accepts the canonical report of the pinned rung", async () => {
    reported = "internal";
    const { result } = await searchService(env, "q", 10);
    expect(result.effective_ceiling).toBe("internal");
  });

  it("still accepts the legacy report from an older service", async () => {
    reported = "personal";
    const { result } = await searchService(env, "q", 10);
    expect(result.effective_ceiling).toBe("personal");
  });

  it("refuses a different rung in either spelling", async () => {
    for (const value of ["private", "local-only", "sensitive", "public", "shareable", null]) {
      reported = value;
      const err = await searchService(env, "q", 10).catch((e: unknown) => e);
      expect(err).toBeInstanceOf(ServiceError);
      expect((err as ServiceError).status).toBe(502);
      expect((err as ServiceError).message).toContain("effective_ceiling");
    }
  });
});
