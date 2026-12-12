import { describe, expect, it } from "vitest";
import { ceilingForAgent, corporaForAgent, parseAgentPolicy } from "../src/mcp_policy";
import { CEILING } from "../src/space";

describe("Atlas MCP per-agent ceiling policy (#8625)", () => {
  it("maps canonical and legacy ceiling names to the same pinned runtime rungs", () => {
    expect(parseAgentPolicy(JSON.stringify({ openclaw: { ceiling: "shareable" } }))).toEqual({
      openclaw: { ceiling: "shareable" },
    });
    expect(parseAgentPolicy(JSON.stringify({ openclaw: { ceiling: "public" } }))).toEqual({
      openclaw: { ceiling: "shareable" },
    });
    expect(parseAgentPolicy(JSON.stringify({ "muse-lane": { ceiling: "personal" } }))).toEqual({
      "muse-lane": { ceiling: "personal" },
    });
    expect(parseAgentPolicy(JSON.stringify({ "muse-lane": { ceiling: "internal" } }))).toEqual({
      "muse-lane": { ceiling: "personal" },
    });
    expect(parseAgentPolicy("{}")).toEqual({});
  });

  it("fails closed on malformed policy: non-objects, bad identities, unknown or above-pin ceilings", () => {
    for (const raw of [
      "not-json",
      "[]",
      "3",
      '"x"',
      '{"openclaw":"shareable"}',
      '{"openclaw":null}',
      '{"openclaw":[]}',
      '{"openclaw":{}}',
      '{"openclaw":{"ceiling":"everyone"}}',
      '{"openclaw":{"ceiling":"private"}}',
      '{"openclaw":{"ceiling":"sensitive"}}',
      '{"openclaw":{"ceiling":"local-only"}}',
      '{"openclaw":{"ceiling":"secret-bearing"}}',
      '{"bad identity":{"ceiling":"shareable"}}',
      '{"__proto__":{"ceiling":"shareable"}}',
    ]) {
      expect(parseAgentPolicy(raw), raw).toBeNull();
    }
  });

  it("resolves an agent's ceiling, defaulting to the surface pin", () => {
    const table = parseAgentPolicy(JSON.stringify({ openclaw: { ceiling: "shareable" } }))!;
    expect(ceilingForAgent(table, "openclaw")).toBe("shareable");
    // Unknown agents search under the pin — never above it.
    expect(ceilingForAgent(table, "muse-lane")).toBe(CEILING);
    expect(ceilingForAgent(table, "muse-lane")).toBe("personal");
  });

  it("parses a corpus allowlist into canonical form (#16880)", () => {
    const table = parseAgentPolicy(
      JSON.stringify({
        "muse-lane": { ceiling: "personal", corpora: ["fleet-memory", "agent-memory", "fleet-memory"] },
      }),
    )!;
    expect(table["muse-lane"].corpora).toEqual(["agent-memory", "fleet-memory"]);
    expect(corporaForAgent(table, "muse-lane")).toEqual(["agent-memory", "fleet-memory"]);
  });

  it("fails closed on a malformed corpus allowlist (#16880)", () => {
    for (const corpora of [
      '"agent-memory"',
      "[]",
      "[1]",
      "[null]",
      '[""]',
      '["has space"]',
      '["slash/name"]',
      `["${"x".repeat(129)}"]`,
    ]) {
      const raw = `{"openclaw":{"ceiling":"shareable","corpora":${corpora}}}`;
      expect(parseAgentPolicy(raw), raw).toBeNull();
    }
  });

  it("leaves agents without an allowlist unscoped (#16880)", () => {
    const table = parseAgentPolicy(JSON.stringify({ openclaw: { ceiling: "shareable" } }))!;
    expect(corporaForAgent(table, "openclaw")).toBeUndefined();
    expect(corporaForAgent(table, "muse-lane")).toBeUndefined();
  });
});
