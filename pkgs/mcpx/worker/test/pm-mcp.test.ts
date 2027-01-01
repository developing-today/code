import { describe, expect, it } from "vitest";
import {
  PM_TOOL_DEFINITIONS,
  PM_TOOL_REQUIRED_SCOPES,
  handlePmToolCall,
  isPmToolName,
  type PmAdapterEnv,
} from "../src/pm-mcp";
import type { PmManagedAuthorityBinding } from "../src/managed-mcp";
import { handleManagedMcp } from "../src/managed-mcp";

function makeRecordingAuthority() {
  const calls: Array<{ tool: string; args: Record<string, unknown>; tenantBindingId?: string }> = [];
  const binding: PmManagedAuthorityBinding = {
    async exchange() {
      return { ok: false, reason: "invalid_client" };
    },
    async discover() {
      return {
        ok: true,
        aliases: ["pm_projects"],
        tools: [
          {
            alias: "pm_projects",
            tool: "pm.projects.list",
            params: ["tenant"],
          },
        ],
      };
    },
    async authorize(_token, _resource, alias, args) {
      if (alias !== "pm_projects") return { ok: false, reason: "not_allowed" };
      return {
        ok: true,
        clientId: "pm_test_client",
        alias: "pm_projects",
        tool: "pm.projects.list",
        args: (args && typeof args === "object" ? args : {}) as Record<string, unknown>,
        scopes: ["pm:read", "tenant:alpha"],
        capabilities: ["pm.projects.list"],
        tenant: "alpha",
      };
    },
    async readPmApi(tool, args, tenantBindingId) {
      calls.push({ tool, args, tenantBindingId });
      return { ok: true, status: 200, data: { ok: true, tool, tenantBindingId: tenantBindingId ?? null, args } };
    },
  };
  return { calls, binding };
}

describe("mcpx/worker pm.* adapter (pm-mcp.ts)", () => {
  it("oracle: exposes all 13 PM Read API tools under pm:read", () => {
    expect(PM_TOOL_DEFINITIONS.length).toBe(13);
    expect(Object.keys(PM_TOOL_REQUIRED_SCOPES).length).toBe(13);
    for (const def of PM_TOOL_DEFINITIONS) {
      expect(isPmToolName(def.name)).toBe(true);
      expect(def.readOnly).toBe(true);
      expect(PM_TOOL_REQUIRED_SCOPES[def.name]).toBe("pm:read");
    }
    expect(isPmToolName("fleet.queue.list")).toBe(false);
  });

  it("oracle: rejects missing pm:read scope fail-closed with 403", async () => {
    const { calls, binding } = makeRecordingAuthority();
    const env: PmAdapterEnv = { PM_MANAGED_AUTHORITY: binding };
    const res = await handlePmToolCall("pm.projects.list", {}, env, {
      clientId: "c1",
      ownerVerified: false,
      grantedScopes: new Set(["fleet:read"]),
    });
    expect(res.ok).toBe(false);
    if (!res.ok) {
      expect(res.status).toBe(403);
      expect(res.error).toBe("insufficient_scope");
    }
    expect(calls.length).toBe(0);
  });

  it("oracle: enforces tenant isolation across single-tenant, multi-tenant, mismatch, and wildcard scopes", async () => {
    const { calls, binding } = makeRecordingAuthority();
    const env: PmAdapterEnv = { PM_MANAGED_AUTHORITY: binding };

    // Single-tenant omitted args.tenant auto-binds to granted tenant
    const r1 = await handlePmToolCall("pm.projects.list", {}, env, {
      clientId: "c1",
      ownerVerified: false,
      grantedScopes: new Set(["pm:read", "tenant:alpha"]),
    });
    expect(r1.ok).toBe(true);
    expect(calls[0]?.tenantBindingId).toBe("alpha");

    // Cross-tenant attempt refused 403
    const r2 = await handlePmToolCall("pm.projects.list", { tenant: "beta" }, env, {
      clientId: "c1",
      ownerVerified: false,
      grantedScopes: new Set(["pm:read", "tenant:alpha"]),
    });
    expect(r2.ok).toBe(false);
    if (!r2.ok) {
      expect(r2.status).toBe(403);
      expect(r2.error).toBe("tenant_mismatch");
    }

    // Multi-tenant omitted args.tenant refused 400
    const r3 = await handlePmToolCall("pm.projects.list", {}, env, {
      clientId: "c1",
      ownerVerified: false,
      grantedScopes: new Set(["pm:read", "tenant:alpha", "tenant:beta"]),
    });
    expect(r3.ok).toBe(false);
    if (!r3.ok) {
      expect(r3.status).toBe(400);
      expect(r3.error).toBe("tenant_required");
    }

    // Wildcard tenant allows explicit target tenant
    const r4 = await handlePmToolCall("pm.item.get", { ref: "code#1", tenant: "beta" }, env, {
      clientId: "owner",
      ownerVerified: true,
      grantedScopes: new Set(["pm:read", "tenant:*"]),
    });
    expect(r4.ok).toBe(true);
    expect(calls[1]?.tenantBindingId).toBe("beta");
    expect(calls[1]?.args).toEqual({ ref: "code#1" });

    // Invalid tenant id rejected 400
    const r5 = await handlePmToolCall("pm.projects.list", { tenant: "../escape" }, env, {
      clientId: "owner",
      ownerVerified: true,
      grantedScopes: new Set(["pm:read", "tenant:*"]),
    });
    expect(r5.ok).toBe(false);
    if (!r5.ok) {
      expect(r5.status).toBe(400);
      expect(r5.error).toBe("invalid_args");
    }
  });

  it("oracle: returns 503 when PM_MANAGED_AUTHORITY.readPmApi is missing", async () => {
    const res = await handlePmToolCall(
      "pm.projects.list",
      {},
      {},
      {
        clientId: "c1",
        ownerVerified: false,
        grantedScopes: new Set(["pm:read"]),
      },
    );
    expect(res.ok).toBe(false);
    if (!res.ok) {
      expect(res.status).toBe(503);
      expect(res.error).toBe("pm_unavailable");
    }
  });

  it("oracle: pmat_ managed MCP discovers and invokes pm.* through authority binding", async () => {
    const { calls, binding } = makeRecordingAuthority();
    const token = "pmat_" + "a".repeat(43);

    const listReq = new Request("https://mcpx.security.cab/mcp", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
    });
    const listResp = await handleManagedMcp(listReq, token, binding, {});
    expect(listResp.status).toBe(200);
    const listBody = (await listResp.json()) as { result: { tools: Array<{ name: string }> } };
    expect(listBody.result.tools.map((t) => t.name)).toContain("pm_projects");

    const callReq = new Request("https://mcpx.security.cab/mcp", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        jsonrpc: "2.0",
        id: 2,
        method: "tools/call",
        params: { name: "pm_projects", arguments: { tenant: "alpha" } },
      }),
    });
    const callResp = await handleManagedMcp(callReq, token, binding, {});
    expect(callResp.status).toBe(200);
    const callBody = (await callResp.json()) as { result: { structuredContent: { tenantBindingId: string } } };
    expect(callBody.result.structuredContent.tenantBindingId).toBe("alpha");
    expect(calls.length).toBe(1);
  });
});
