import { describe, expect, it } from "vitest";
import {
  FLEET_SCOPES,
  FLEET_TOOLS_REQUIRING_REPO,
  FLEET_TOOL_REQUIRED_SCOPES,
  isForbiddenFleetTool,
} from "../src/fleet-mcp.js";
import { PM_TOOL_REQUIRED_SCOPES } from "../src/pm-mcp.js";
import { ALL_CANONICAL_SCOPES, UPSTREAM_REGISTRY } from "../src/upstream-registry.js";
import { FLEET_TOOLS } from "../../../fleet/hosted-worker/src/mcp-tools.ts";
import { PM_READ_API_ROUTES } from "../../../../pm-stack/pm-service/src/pm-mcp-rpc.ts";
import { MCPX_ADMIN_CATALOG } from "../../../../pm-stack/pm-service/src/mcpx-client-configuration.ts";

describe("mcpx/worker cross-repo API <-> MCP parity", () => {
  it("allows fleet.secrets.sync and metadata-only secret tools while forbidding value-reading tools [oracle: FLEET_SECRETS_ALLOWED_TOOLS + FORBIDDEN_TOOL_PATTERNS]", () => {
    expect(isForbiddenFleetTool("fleet.secrets.list")).toBe(false);
    expect(isForbiddenFleetTool("fleet.secrets.exists")).toBe(false);
    expect(isForbiddenFleetTool("fleet.secrets.sync_status")).toBe(false);
    expect(isForbiddenFleetTool("fleet.secrets.sync")).toBe(false);

    // Value-reading / arbitrary secret tools must remain strictly forbidden.
    expect(isForbiddenFleetTool("fleet.secrets.get")).toBe(true);
    expect(isForbiddenFleetTool("fleet.secrets.export")).toBe(true);
    expect(isForbiddenFleetTool("fleet.secrets.dump")).toBe(true);
    expect(isForbiddenFleetTool("fleet.secrets.read")).toBe(true);
    expect(isForbiddenFleetTool("fleet.secrets.delete")).toBe(true);
  });

  it("UPSTREAM_REGISTRY covers all non-bridge ALL_CANONICAL_SCOPES [oracle: ALL_CANONICAL_SCOPES in upstream-registry.ts]", () => {
    const registryScopes = new Set<string>(UPSTREAM_REGISTRY.flatMap((entry) => entry.scopes));
    const expectedNonBridge = ALL_CANONICAL_SCOPES.filter((scope) => scope !== "mcpx");
    const missing = expectedNonBridge.filter((scope) => !registryScopes.has(scope));
    expect(missing).toEqual([]);

    const fleetEntry = UPSTREAM_REGISTRY.find((entry) => entry.namespace === "fleet");
    expect(fleetEntry).toBeDefined();
    expect(fleetEntry!.scopes).toContain("fleet:secrets:write");
    expect(fleetEntry!.scopes).toContain("fleet:oidc:admin");
    for (const scope of FLEET_SCOPES) {
      expect(fleetEntry!.scopes).toContain(scope);
    }

    const pmEntry = UPSTREAM_REGISTRY.find((entry) => entry.namespace === "pm");
    expect(pmEntry).toBeDefined();
    expect(pmEntry!.scopes).toContain("pm:read");
  });

  it("FLEET_TOOL_REQUIRED_SCOPES and FLEET_TOOLS_REQUIRING_REPO match fleet-hosted FLEET_TOOLS 1:1 [oracle: pkgs/fleet/hosted-worker/src/mcp-tools.ts]", () => {
    expect(FLEET_TOOLS.length).toBe(125);
    const hostedNames = new Set(FLEET_TOOLS.map((t) => t.name));
    const mcpxNames = new Set(Object.keys(FLEET_TOOL_REQUIRED_SCOPES));

    const missingInMcpx = [...hostedNames].filter((n) => !mcpxNames.has(n));
    const orphanInMcpx = [...mcpxNames].filter((n) => !hostedNames.has(n));
    expect(missingInMcpx).toEqual([]);
    expect(orphanInMcpx).toEqual([]);

    const scopeMismatches: Array<{ tool: string; hosted: string; mcpx: string }> = [];
    const reqRepoMismatches: Array<{ tool: string; hosted: boolean; mcpx: boolean }> = [];
    const forbidden: string[] = [];

    for (const tool of FLEET_TOOLS) {
      const mcpxScope = FLEET_TOOL_REQUIRED_SCOPES[tool.name];
      if (mcpxScope !== tool.scope) {
        scopeMismatches.push({ tool: tool.name, hosted: tool.scope, mcpx: mcpxScope });
      }
      const mcpxReqRepo = FLEET_TOOLS_REQUIRING_REPO.has(tool.name);
      if (mcpxReqRepo !== tool.requiresRepo) {
        reqRepoMismatches.push({ tool: tool.name, hosted: tool.requiresRepo, mcpx: mcpxReqRepo });
      }
      if (isForbiddenFleetTool(tool.name)) {
        forbidden.push(tool.name);
      }
    }

    expect(scopeMismatches).toEqual([]);
    expect(reqRepoMismatches).toEqual([]);
    expect(forbidden).toEqual([]);
  });

  it("PM_TOOL_REQUIRED_SCOPES matches pm-service PM_READ_API_ROUTES and MCPX_ADMIN_CATALOG covers all fleet.* and pm.* tools [oracle: pm-mcp-rpc.ts + mcpx-client-configuration.ts]", () => {
    const rpcNames = Object.keys(PM_READ_API_ROUTES).sort();
    const mcpxPmNames = Object.keys(PM_TOOL_REQUIRED_SCOPES).sort();
    expect(mcpxPmNames).toEqual(rpcNames);

    const missingInCatalog: string[] = [];
    for (const tool of FLEET_TOOLS) {
      if (!MCPX_ADMIN_CATALOG.has(tool.name)) missingInCatalog.push(tool.name);
    }
    for (const name of rpcNames) {
      if (!MCPX_ADMIN_CATALOG.has(name)) missingInCatalog.push(name);
    }
    expect(missingInCatalog).toEqual([]);
  });
});
