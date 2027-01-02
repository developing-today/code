import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import {
  FLEET_SCOPES,
  FLEET_TOOLS_REQUIRING_REPO,
  FLEET_TOOL_REQUIRED_SCOPES,
  isForbiddenFleetTool,
} from "../src/fleet-mcp.js";
import { PM_TOOL_REQUIRED_SCOPES } from "../src/pm-mcp.js";
import { CONSENT_CATALOG } from "../src/consent.js";
import { FLEET_TOOL_DESCRIPTIONS } from "../src/fleet-tool-descriptions.js";
import { MCP_SERVER_INSTRUCTIONS, handleFleetInitialize } from "../src/fleet-mcp.js";
import { ALL_CANONICAL_SCOPES, UPSTREAM_REGISTRY } from "../src/upstream-registry.js";

// Parse cross-package sources with readFileSync instead of importing .ts files
// so mcpx/worker's tsc project never pulls fleet/hosted-worker or pm-service into
// its compilation graph.
function parseHostedFleetTools(): Array<{ name: string; scope: string; requiresRepo: boolean }> {
  const src = readFileSync(
    fileURLToPath(new URL("../../../fleet/hosted-worker/src/mcp-tools.ts", import.meta.url).href),
    "utf8",
  );
  const start = src.indexOf("export const FLEET_TOOLS: readonly FleetToolDef[] = [");
  if (start < 0) throw new Error("FLEET_TOOLS export not found in fleet-hosted mcp-tools.ts");
  const end = src.indexOf("\n];", start);
  const block = src.slice(start, end);
  const tools: Array<{ name: string; scope: string; requiresRepo: boolean }> = [];
  const entryRe = /name:\s*"(fleet\.[^"]+)"[\s\S]*?scope:\s*"([^"]+)"[\s\S]*?requiresRepo:\s*(true|false)/g;
  for (const m of block.matchAll(entryRe)) {
    tools.push({ name: m[1], scope: m[2], requiresRepo: m[3] === "true" });
  }
  return tools;
}

function parsePmReadApiRouteNames(): string[] {
  const src = readFileSync(
    fileURLToPath(new URL("../../../../pm-stack/pm-service/src/pm-mcp-rpc.ts", import.meta.url).href),
    "utf8",
  );
  const start = src.indexOf("export const PM_READ_API_ROUTES");
  if (start < 0) throw new Error("PM_READ_API_ROUTES not found in pm-mcp-rpc.ts");
  const end = src.indexOf("\n};", start);
  const block = src.slice(start, end);
  return [...block.matchAll(/"(pm\.[^"]+)":\s*\{/g)].map((m) => m[1]);
}

function parsePmAdminCatalogNames(): Set<string> {
  const src = readFileSync(
    fileURLToPath(new URL("../../../../pm-stack/pm-service/src/mcpx-client-configuration.ts", import.meta.url).href),
    "utf8",
  );
  const start = src.indexOf("export const MCPX_ADMIN_CATALOG");
  if (start < 0) throw new Error("MCPX_ADMIN_CATALOG not found in mcpx-client-configuration.ts");
  const end = src.indexOf("\n]);", start);
  const block = src.slice(start, end);
  return new Set([...block.matchAll(/\[\s*"([^"]+)"\s*,\s*\{/g)].map((m) => m[1]));
}

function parseExtendedTools(): Array<{ name: string; scope: string }> {
  const src = readFileSync(
    fileURLToPath(new URL("../../../fleet/hosted-worker/src/extended-mcp-tools.ts", import.meta.url).href),
    "utf8",
  );
  const start = src.indexOf("export const EXTENDED_HOST_POOL_AGENT_TOOLS");
  if (start < 0) throw new Error("EXTENDED_HOST_POOL_AGENT_TOOLS export not found");
  const end = src.indexOf("\n];", start);
  const block = src.slice(start, end);
  const tools: Array<{ name: string; scope: string }> = [];
  const entryRe = /name:\s*"([^"]+)"[\s\S]*?requiredScope:\s*"([^"]+)"/g;
  for (const m of block.matchAll(entryRe)) {
    tools.push({ name: m[1], scope: m[2] });
  }
  return tools;
}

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
    for (const scope of FLEET_SCOPES.filter((s) => s.startsWith("fleet:"))) {
      expect(fleetEntry!.scopes).toContain(scope);
    }

    const pmEntry = UPSTREAM_REGISTRY.find((entry) => entry.namespace === "pm");
    expect(pmEntry).toBeDefined();
    expect(pmEntry!.scopes).toContain("pm:read");
  });

  it("FLEET_TOOL_REQUIRED_SCOPES and FLEET_TOOLS_REQUIRING_REPO match fleet-hosted FLEET_TOOLS + EXTENDED_HOST_POOL_AGENT_TOOLS 1:1 [oracle: mcp-tools.ts + extended-mcp-tools.ts]", () => {
    const hostedTools = parseHostedFleetTools();
    const extTools = parseExtendedTools();
    expect(hostedTools.length).toBe(125);
    expect(extTools.length).toBeGreaterThanOrEqual(40);
    const hostedNames = new Set([...hostedTools.map((t) => t.name), ...extTools.map((t) => t.name)]);
    const mcpxNames = new Set(Object.keys(FLEET_TOOL_REQUIRED_SCOPES));

    const missingInMcpx = [...hostedNames].filter((n) => !mcpxNames.has(n));
    const orphanInMcpx = [...mcpxNames].filter((n) => !hostedNames.has(n));
    expect(missingInMcpx).toEqual([]);
    expect(orphanInMcpx).toEqual([]);

    const scopeMismatches: Array<{ tool: string; hosted: string; mcpx: string }> = [];
    const reqRepoMismatches: Array<{ tool: string; hosted: boolean; mcpx: boolean }> = [];
    const forbidden: string[] = [];

    for (const tool of hostedTools) {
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
    for (const tool of extTools) {
      const mcpxScope = FLEET_TOOL_REQUIRED_SCOPES[tool.name];
      if (mcpxScope !== tool.scope) {
        scopeMismatches.push({ tool: tool.name, hosted: tool.scope, mcpx: mcpxScope });
      }
      if (isForbiddenFleetTool(tool.name)) {
        forbidden.push(tool.name);
      }
    }

    expect(scopeMismatches).toEqual([]);
    expect(reqRepoMismatches).toEqual([]);
    expect(forbidden).toEqual([]);
  });

  it("PM_TOOL_REQUIRED_SCOPES matches pm-service PM_READ_API_ROUTES and MCPX_ADMIN_CATALOG covers all fleet.*, host.*, pool.*, agent.*, and pm.* tools [oracle: pm-mcp-rpc.ts + mcpx-client-configuration.ts]", () => {
    const hostedTools = parseHostedFleetTools();
    const extTools = parseExtendedTools();
    const rpcNames = parsePmReadApiRouteNames().sort();
    const mcpxPmNames = Object.keys(PM_TOOL_REQUIRED_SCOPES).sort();
    expect(mcpxPmNames).toEqual(rpcNames);

    const catalogNames = parsePmAdminCatalogNames();
    const missingInCatalog: string[] = [];
    for (const tool of hostedTools) {
      if (!catalogNames.has(tool.name)) missingInCatalog.push(tool.name);
    }
    for (const tool of extTools) {
      if (!catalogNames.has(tool.name)) missingInCatalog.push(tool.name);
    }
    for (const name of rpcNames) {
      if (!catalogNames.has(name)) missingInCatalog.push(name);
    }
    expect(missingInCatalog).toEqual([]);
  });

  it("every consent-catalog tool has a short description, and fleet descriptions mirror fleet-hosted [oracle: mcp-tools.ts + extended-mcp-tools.ts]", () => {
    // A tick box with no description is not informed consent; a
    // description too long to scan is not short. 261 tools, all shown.
    expect(CONSENT_CATALOG.length).toBe(261);
    for (const tool of CONSENT_CATALOG) {
      expect(tool.description.trim().length, tool.name).toBeGreaterThan(10);
      expect(tool.description.length, tool.name).toBeLessThanOrEqual(300);
    }
    const parseDescriptions = (rel: string): Map<string, string> => {
      const src = readFileSync(fileURLToPath(new URL(rel, import.meta.url).href), "utf8");
      const out = new Map<string, string>();
      const re =
        /name:\s*"([\w.:-]+)",\s*\n\s*description:\s*(?:"((?:[^"\\]|\\.)*)"|`([^`]*)`|\n\s*"((?:[^"\\]|\\.)*)")/g;
      for (const m of src.matchAll(re)) {
        const desc = (m[2] ?? m[3] ?? m[4] ?? "").trim().replace(/\$\{[^}]+\}/g, "…");
        if (!out.has(m[1])) out.set(m[1], desc);
      }
      return out;
    };
    const hosted = new Map([
      ...parseDescriptions("../../../fleet/hosted-worker/src/mcp-tools.ts"),
      ...parseDescriptions("../../../fleet/hosted-worker/src/extended-mcp-tools.ts"),
    ]);
    expect(Object.keys(FLEET_TOOL_DESCRIPTIONS).sort()).toEqual([...hosted.keys()].sort());
    const drift = [...hosted.entries()]
      .filter(([name, desc]) => FLEET_TOOL_DESCRIPTIONS[name] !== desc)
      .map(([name]) => name);
    expect(drift).toEqual([]);
  });

  it("initialize sends server instructions teaching discovery and grant refusals", () => {
    const outcome = handleFleetInitialize({ jsonrpc: "2.0", id: 1, method: "initialize", params: {} });
    const result = (outcome.message as { result: { instructions?: string } }).result;
    expect(result.instructions).toBe(MCP_SERVER_INSTRUCTIONS);
    expect(MCP_SERVER_INSTRUCTIONS).toContain("mcpx_search");
    expect(MCP_SERVER_INSTRUCTIONS.length).toBeLessThan(1200);
  });
});
