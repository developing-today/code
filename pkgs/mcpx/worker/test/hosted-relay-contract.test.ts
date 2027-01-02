import { describe, expect, it } from "vitest";
import {
  authorizeFleetToolCall,
  buildBoundFleetCaller,
  FLEET_TOOL_REQUIRED_SCOPES,
  isFleetToolPermitted,
} from "../src/fleet-mcp.js";
import { CONSENT_CATALOG } from "../src/consent.js";
import { FLEET_TOOL_DESCRIPTIONS } from "../src/fleet-tool-descriptions.js";
import type { TokenRecord } from "../src/oauth";

// Contract evidence v1: outer hosted gate only. No upstream, host, session,
// CLI or browser is called. The host/server/command-level grant remains #36467.
const operations = [
  { name: "host.local_mcp.servers", scope: "hosts:read" },
  { name: "host.local_mcp.search", scope: "hosts:read" },
  { name: "host.local_mcp.call", scope: "hosts:exec" },
] as const;

function token(operation: (typeof operations)[number], overrides: Partial<TokenRecord> = {}): TokenRecord {
  return {
    client_id: "fixture-client",
    agent_id: "fixture-agent",
    seat: "fixture-seat",
    resource: "https://mcpx.security.cab/mcp",
    scope: operation.scope + " tenant:alpha",
    repos: [],
    installations: [],
    capabilities: [operation.name],
    family_id: "fixture-family",
    issued_at: 0,
    expires_at: 9999999999,
    ...overrides,
  };
}

describe("hosted local relay contract v1 (outer gate only)", () => {
  for (const op of operations) {
    it(`${op.name}: explicit catalog and scope registration`, () => {
      expect(FLEET_TOOL_REQUIRED_SCOPES[op.name]).toBe(op.scope);
      expect(CONSENT_CATALOG.some((entry) => entry.name === op.name)).toBe(true);
      expect(FLEET_TOOL_DESCRIPTIONS[op.name].length).toBeGreaterThan(10);
    });

    it(`${op.name}: exact capability, scope and requested tenant at outer gate`, () => {
      const valid = token(op);
      expect(isFleetToolPermitted(valid, op.name)).toBe(true);
      expect(authorizeFleetToolCall(valid, op.name, { tenant: "alpha" }).ok).toBe(true);

      const differentScope = op.scope === "hosts:exec" ? "hosts:read" : "hosts:exec";
      expect(
        authorizeFleetToolCall(token(op, { scope: differentScope + " tenant:alpha" }), op.name, { tenant: "alpha" }).ok,
      ).toBe(false);
      expect(authorizeFleetToolCall(token(op, { capabilities: [] }), op.name, { tenant: "alpha" }).ok).toBe(false);
      expect(
        authorizeFleetToolCall(token(op, { capabilities: ["host.session.list"] }), op.name, { tenant: "alpha" }).ok,
      ).toBe(false);
      expect(authorizeFleetToolCall(valid, op.name, { tenant: "beta" }).ok).toBe(false);
      expect(authorizeFleetToolCall(valid, op.name, { tenant: 123 }).ok).toBe(false);
      expect(authorizeFleetToolCall(token(op, { expires_at: 1 }), op.name, { tenant: "alpha" }).ok).toBe(false);
    });
  }

  it("discovery credentials do not authorize invocation or unregistered operations", () => {
    const discovery = token(operations[1]);
    expect(authorizeFleetToolCall(discovery, operations[2].name, { tenant: "alpha" }).ok).toBe(false);
    const unknown = "host.local_mcp.fixture_not_registered";
    const candidate = token(operations[2], { capabilities: [unknown] });
    expect(isFleetToolPermitted(candidate, unknown)).toBe(false);
    expect(authorizeFleetToolCall(candidate, unknown, { tenant: "alpha" }).ok).toBe(false);
  });

  it("bound caller identity derives from the supplied authority record", () => {
    const discovery = token(operations[0]);
    const caller = buildBoundFleetCaller(discovery);
    expect(caller.agent_id).toBe(discovery.agent_id);
    expect(caller.seat).toBe(discovery.seat);
    expect(caller.repos).toEqual([]);
    expect(caller.capabilities).toEqual([operations[0].name]);
  });
});
