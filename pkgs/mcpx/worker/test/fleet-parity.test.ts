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

function parsePmAdminCatalog(): Map<string, string[]> {
  const src = readFileSync(
    fileURLToPath(new URL("../../../../pm-stack/pm-service/src/mcpx-client-configuration.ts", import.meta.url).href),
    "utf8",
  );
  const start = src.indexOf("export const MCPX_ADMIN_CATALOG");
  if (start < 0) throw new Error("MCPX_ADMIN_CATALOG not found in mcpx-client-configuration.ts");
  const end = src.indexOf("\n]);", start);
  const block = src.slice(start, end);
  const out = new Map<string, string[]>();
  const entryRe = /\[\s*"([^"]+)"\s*,\s*\{\s*scopes:\s*\[([^\]]*)\]/g;
  for (const m of block.matchAll(entryRe)) {
    const scopes = [...m[2].matchAll(/"([^"]+)"/g)].map((s) => s[1]);
    out.set(m[1], scopes);
  }
  return out;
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

function parseTypedCommanderOps(): string[] {
  const src = readFileSync(
    fileURLToPath(new URL("../../../fleet/hosted-worker/src/fleet-parity.ts", import.meta.url).href),
    "utf8",
  );
  const match = /export type TypedCommanderOp\s*=\s*([^;]+);/.exec(src);
  if (!match) throw new Error("TypedCommanderOp export not found in fleet-hosted fleet-parity.ts");
  return [...match[1].matchAll(/"([^"]+)"/g)].map((m) => `host.commander.${m[1]}`);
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

  it("FLEET_TOOL_REQUIRED_SCOPES and FLEET_TOOLS_REQUIRING_REPO match all 196 fleet-hosted tools 1:1 [oracle: mcp-tools.ts + extended-mcp-tools.ts + fleet-parity.ts]", () => {
    const hostedTools = parseHostedFleetTools();
    const extTools = parseExtendedTools();
    const typedCommanderTools = parseTypedCommanderOps();
    expect(hostedTools.length).toBe(125);
    expect(extTools.length).toBe(71);
    expect(typedCommanderTools.length).toBe(6);

    const hostedScopeByName = new Map<string, string>();
    for (const tool of hostedTools) hostedScopeByName.set(tool.name, tool.scope);
    for (const tool of extTools) hostedScopeByName.set(tool.name, tool.scope);
    expect(hostedScopeByName.size).toBe(196);

    for (const cmdTool of typedCommanderTools) {
      expect(hostedScopeByName.get(cmdTool), `${cmdTool} in fleet-hosted`).toBe("hosts:exec");
      expect(FLEET_TOOL_REQUIRED_SCOPES[cmdTool], `${cmdTool} in mcpx`).toBe("hosts:exec");
    }

    const hostedNames = new Set(hostedScopeByName.keys());
    const mcpxNames = new Set(Object.keys(FLEET_TOOL_REQUIRED_SCOPES));
    expect(mcpxNames.size).toBe(196);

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

  it("PM_TOOL_REQUIRED_SCOPES matches pm-service PM_READ_API_ROUTES and MCPX_ADMIN_CATALOG locks all 196 fleet/host/pool/agent tools and scopes 1:1 [oracle: mcp-tools.ts + extended-mcp-tools.ts + fleet-parity.ts + pm-mcp-rpc.ts + mcpx-client-configuration.ts]", () => {
    const hostedTools = parseHostedFleetTools();
    const extTools = parseExtendedTools();
    const typedCommanderTools = parseTypedCommanderOps();
    const rpcNames = parsePmReadApiRouteNames().sort();
    const mcpxPmNames = Object.keys(PM_TOOL_REQUIRED_SCOPES).sort();
    expect(mcpxPmNames).toEqual(rpcNames);

    const hostedScopeByName = new Map<string, string>();
    for (const tool of hostedTools) hostedScopeByName.set(tool.name, tool.scope);
    for (const tool of extTools) hostedScopeByName.set(tool.name, tool.scope);
    expect(hostedScopeByName.size).toBe(196);

    const catalog = parsePmAdminCatalog();
    const fleetPrefixes = ["fleet.", "host.", "pool.", "agent."];
    const catalogFleetNames = [...catalog.keys()].filter((name) => fleetPrefixes.some((p) => name.startsWith(p)));
    expect(catalogFleetNames.length).toBe(196);

    const missingInCatalog = [...hostedScopeByName.keys()].filter((name) => !catalog.has(name)).sort();
    const extraInCatalog = catalogFleetNames.filter((name) => !hostedScopeByName.has(name)).sort();
    expect(missingInCatalog).toEqual([]);
    expect(extraInCatalog).toEqual([]);

    const catalogScopeMismatches: Array<{ tool: string; hosted: string; pmCatalog: string[] | undefined }> = [];
    for (const [name, expectedScope] of hostedScopeByName.entries()) {
      const pmScopes = catalog.get(name);
      if (!pmScopes || pmScopes.length !== 1 || pmScopes[0] !== expectedScope) {
        catalogScopeMismatches.push({ tool: name, hosted: expectedScope, pmCatalog: pmScopes });
      }
    }
    expect(catalogScopeMismatches).toEqual([]);

    for (const cmdTool of typedCommanderTools) {
      expect(catalog.get(cmdTool), `${cmdTool} in pm-service MCPX_ADMIN_CATALOG`).toEqual(["hosts:exec"]);
    }

    const missingPmInCatalog = rpcNames.filter((name) => !catalog.has(name));
    expect(missingPmInCatalog).toEqual([]);
  });

  it("every consent-catalog tool has a short description, and all 196 fleet descriptions mirror fleet-hosted [oracle: mcp-tools.ts + extended-mcp-tools.ts]", () => {
    // A tick box with no description is not informed consent; a
    // description too long to scan is not short. 296 tools (196 fleet/host/pool/agent + 100 adapter/bridge incl. 11 ai.*), all shown.
    expect(CONSENT_CATALOG.length).toBe(296);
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
    expect(hosted.size).toBe(196);
    expect(Object.keys(FLEET_TOOL_DESCRIPTIONS).length).toBe(196);
    expect(Object.keys(FLEET_TOOL_DESCRIPTIONS).sort()).toEqual([...hosted.keys()].sort());
    const drift = [...hosted.entries()]
      .filter(([name, desc]) => FLEET_TOOL_DESCRIPTIONS[name] !== desc)
      .map(([name]) => name);
    expect(drift).toEqual([]);
  });

  it("initialize sends server instructions teaching discovery and grant refusals [oracle: MCP_SERVER_INSTRUCTIONS in fleet-mcp.ts]", () => {
    const outcome = handleFleetInitialize({ jsonrpc: "2.0", id: 1, method: "initialize", params: {} });
    const result = (outcome.message as { result: { instructions?: string } }).result;
    expect(result.instructions).toBe(MCP_SERVER_INSTRUCTIONS);
    expect(MCP_SERVER_INSTRUCTIONS).toContain("mcpx_search");
    expect(MCP_SERVER_INSTRUCTIONS.length).toBeLessThan(1200);
  });
});
