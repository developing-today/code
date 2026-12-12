import { beforeAll, describe, expect, it } from "vitest";
import { fetchMock } from "./fetch-mock";
import { searchService } from "../src/service";
import { ceilingForAgent, corporaForAgent, parseAgentPolicy } from "../src/mcp_policy";
import { queryKey } from "../src/key";
import { SURFACE_POLICY, OUT_OF_SCOPE_CORPUS } from "./surface-policy";

// Four-surface policy coverage for #17146. The live issuance/probe is a
// hands operation; this test pins the repo-verifiable half: each surface
// resolves its own ceiling and corpus allowlist from one AGENT_POLICY blob,
// an above-ceiling policy still fails closed at parse time, and a backend
// that widens the requested corpus scope is refused at the service seam.
// Oracle: the surface-policy fixture and the scope the caller requested.

const agentPolicy = JSON.stringify(SURFACE_POLICY);

describe("Atlas four-surface policy (#17146)", () => {
  it("parses the four-surface policy into canonical per-agent ceilings and scopes", () => {
    const table = parseAgentPolicy(agentPolicy);
    expect(table).not.toBeNull();
    for (const [agent, policy] of Object.entries(SURFACE_POLICY)) {
      expect(table![agent].ceiling).toBe(policy.ceiling);
      expect(table![agent].corpora).toEqual([...policy.corpora]);
    }
  });

  it("keeps every surface at or below the personal pin and scoped to a non-empty allowlist", () => {
    const table = parseAgentPolicy(agentPolicy)!;
    for (const surface of Object.keys(SURFACE_POLICY)) {
      expect(["shareable", "personal"]).toContain(ceilingForAgent(table, surface));
      expect(corporaForAgent(table, surface)!.length).toBeGreaterThan(0);
    }
  });

  it("fails closed when any surface asks above the personal ceiling", () => {
    const above = JSON.parse(agentPolicy) as Record<string, unknown>;
    above.opencode = { ceiling: "secret-bearing", corpora: ["repo-docs"] };
    expect(parseAgentPolicy(JSON.stringify(above))).toBeNull();
  });

  it("fails closed when any surface names an empty corpus allowlist", () => {
    const empty = JSON.parse(agentPolicy) as Record<string, unknown>;
    empty.openclaw = { ceiling: "shareable", corpora: [] };
    expect(parseAgentPolicy(JSON.stringify(empty))).toBeNull();
  });
});

// The service seam enforces the corpus scope both ways: it must send the
// requested scope, and it must refuse an answer whose reported
// effective_corpora differs (a backend that ignored or widened the scope).
let reportedScope: unknown = ["agent-memory"];
let reportedCeiling: unknown = "personal";

beforeAll(() => {
  fetchMock.activate();
  fetchMock.disableNetConnect();
  fetchMock
    .get("https://service.test")
    .intercept({
      path: "/v1/search",
      method: "POST",
      body: () => true,
    })
    .reply(() => ({
      statusCode: 200,
      data: JSON.stringify({
        status: "complete",
        effective_ceiling: reportedCeiling,
        effective_corpora: reportedScope,
        total_results: 0,
        results: [],
      }),
      responseOptions: { headers: { "Content-Type": "application/json" } },
    }))
    .persist();
});

const env = {
  SERVICE_BASE: "https://service.test",
  SERVICE_TOKEN: "test-token",
  ACCESS_CLIENT_ID: "test-access-id",
  ACCESS_CLIENT_SECRET: "test-access-secret",
};

describe("Atlas four-surface corpus refusal (#17146)", () => {
  it("serves a surface whose backend enforces its exact allowlist", async () => {
    reportedScope = ["repo-docs"];
    const { result } = await searchService(env, "q", 5, "personal", "hosted-per-user", ["repo-docs"]);
    expect(result.effective_corpora).toEqual(["repo-docs"]);
  });

  it("refuses an out-of-allowlist corpus for every surface", async () => {
    for (const [agent, policy] of Object.entries(SURFACE_POLICY)) {
      const requested = [...policy.corpora];
      reportedCeiling = policy.ceiling; // serve the correct ceiling so the scope check is what fires
      reportedScope = [...requested, OUT_OF_SCOPE_CORPUS];
      const err = await searchService(env, "q", 5, policy.ceiling, "hosted-per-user", requested).catch(
        (e: unknown) => e,
      );
      expect(err, agent).toMatchObject({ status: 502 });
      expect((err as Error).message, agent).toContain("effective_corpora");
    }
  });

  it("keys each surface's cached answer by its own scope, so a wider entry cannot be served narrow", async () => {
    // The same normalized query under a wider scope must not collide with
    // the narrow surface's key (KEY_SCHEMA 4 binds corpora into the key).
    const wide = await queryKey({
      q: "lease expiry",
      ceiling: "personal",
      context: "hosted-per-user",
      corpora: ["repo-docs", OUT_OF_SCOPE_CORPUS],
      k: 5,
    });
    const narrow = await queryKey({
      q: "lease expiry",
      ceiling: "personal",
      context: "hosted-per-user",
      corpora: ["repo-docs"],
      k: 5,
    });
    expect(wide).not.toBe(narrow);
  });

  it("derives cache keys from policy scope: shared scopes share, distinct scopes differ", async () => {
    // The cache key is policy-derived, not identity-derived, so two
    // surfaces with the same ceiling+scope correctly share an entry,
    // while every distinct scope is isolated. Oracle: the fixture policy.
    const keyFor = (agent: keyof typeof SURFACE_POLICY) =>
      queryKey({
        q: "probe",
        ceiling: SURFACE_POLICY[agent].ceiling,
        context: "hosted-per-user",
        corpora: [...SURFACE_POLICY[agent].corpora],
        k: 5,
      });
    const [openclaw, opencode, openchamber, muse] = await Promise.all([
      keyFor("openclaw"),
      keyFor("opencode"),
      keyFor("openchamber"),
      keyFor("muse-lane"),
    ]);
    // OpenCode and OpenChamber are the same policy today -> same entry.
    expect(opencode).toBe(openchamber);
    // The other three scopes are isolated from one another.
    expect(new Set([openclaw, opencode, muse]).size).toBe(3);
  });
});
