import { expect, test } from "bun:test";
import { FLEET_SCOPES, listToolsForCaller } from "../../../pkgs/fleet/hosted-worker/src/mcp-tools.ts";
import { EXTENDED_HOST_POOL_AGENT_TOOLS } from "../../../pkgs/fleet/hosted-worker/src/extended-mcp-tools.ts";
import { ATLAS_TOOL_DEFINITIONS, ATLAS_TOOL_REQUIRED_SCOPES } from "../../../pkgs/mcpx/worker/src/atlas-mcp.ts";
import { CF_TOOL_DEFINITIONS, CF_TOOL_REQUIRED_SCOPES } from "../../../pkgs/mcpx/worker/src/cf-mcp.ts";
import {
  GIT_REPLICA_TOOL_DEFINITIONS,
  GIT_REPLICA_TOOL_REQUIRED_SCOPES,
} from "../../../pkgs/mcpx/worker/src/git-replica-mcp.ts";
import { ID_NAV_SCHEMA, ID_TOOL_REQUIRED_SCOPES, ID_WHOAMI_SCHEMA } from "../../../pkgs/mcpx/worker/src/id-mcp.ts";
import {
  LAUNCHPAD_TOOL_DEFINITIONS,
  LAUNCHPAD_TOOL_REQUIRED_SCOPES,
} from "../../../pkgs/mcpx/worker/src/launchpad-mcp.ts";
import { PM_TOOL_DEFINITIONS, PM_TOOL_REQUIRED_SCOPES } from "../../../pkgs/mcpx/worker/src/pm-mcp.ts";
import { AI_TOOL_DEFINITIONS, AI_TOOL_REQUIRED_SCOPES } from "../../../pkgs/mcpx/worker/src/ai-mcp.ts";
import { TURSO_TOOL_DEFINITIONS, TURSO_TOOL_REQUIRED_SCOPES } from "../../../pkgs/mcpx/worker/src/turso-mcp.ts";
import { MCPX_ADMIN_CATALOG } from "../src/mcpx-client-configuration.ts";

// Oracle: every entry in MCPX_ADMIN_CATALOG has at least one scope, every required
// argument appears in params, and params/required contain no duplicates.
test("MCPX_ADMIN_CATALOG entries are structurally valid", () => {
  expect(MCPX_ADMIN_CATALOG.size).toBeGreaterThan(0);
  for (const [name, entry] of MCPX_ADMIN_CATALOG.entries()) {
    expect(name.length, name).toBeGreaterThan(0);
    expect(entry.scopes.length, `${name} scopes`).toBeGreaterThan(0);
    expect(new Set(entry.params).size, `${name} duplicate params`).toBe(entry.params.length);
    expect(new Set(entry.required).size, `${name} duplicate required`).toBe(entry.required.length);
    for (const req of entry.required) {
      expect(entry.params.includes(req), `${name} missing required param ${req}`).toBe(true);
    }
  }
});

// Oracle: MCPX_ADMIN_CATALOG matches the exact tool names and required scopes exported
// by fleet-hosted and every mcpx adapter (plus mcpx.bridge with the mcpx scope).
test("MCPX_ADMIN_CATALOG has exact tool-name and scope parity with backend adapters", () => {
  const expected = new Map<string, { scope: string; required: string[] }>();
  expected.set("mcpx.bridge", { scope: "mcpx", required: [] });

  const fleetCaller = {
    id: "parity-check",
    scopes: [...FLEET_SCOPES],
    capabilities: ["fleet.*"],
    repos: ["developing-today/code"],
    actor: "parity-check",
    surface: "mcp",
  };
  for (const tool of listToolsForCaller(fleetCaller as never)) {
    const t = tool as {
      name: string;
      required_scope?: string;
      scope?: string;
      inputSchema?: { required?: string[] };
    };
    const scope = t.required_scope ?? t.scope;
    expect(scope, `fleet tool ${t.name} scope`).toBeTruthy();
    expected.set(t.name, { scope: scope!, required: [...(t.inputSchema?.required ?? [])] });
  }
  for (const tool of EXTENDED_HOST_POOL_AGENT_TOOLS) {
    const req = Array.isArray(tool.inputSchema?.required) ? (tool.inputSchema.required as string[]) : [];
    expected.set(tool.name, { scope: tool.requiredScope, required: req });
  }

  const addAdapter = (
    defs: readonly { name: string; inputSchema?: { required?: readonly string[] } }[],
    scopes: Readonly<Record<string, string>>,
  ) => {
    for (const def of defs) {
      expected.set(def.name, { scope: scopes[def.name], required: [...(def.inputSchema?.required ?? [])] });
    }
  };

  addAdapter(GIT_REPLICA_TOOL_DEFINITIONS, GIT_REPLICA_TOOL_REQUIRED_SCOPES);
  addAdapter(ATLAS_TOOL_DEFINITIONS, ATLAS_TOOL_REQUIRED_SCOPES);
  addAdapter(CF_TOOL_DEFINITIONS, CF_TOOL_REQUIRED_SCOPES);
  addAdapter(TURSO_TOOL_DEFINITIONS, TURSO_TOOL_REQUIRED_SCOPES);
  addAdapter(LAUNCHPAD_TOOL_DEFINITIONS, LAUNCHPAD_TOOL_REQUIRED_SCOPES);
  addAdapter([ID_NAV_SCHEMA, ID_WHOAMI_SCHEMA], ID_TOOL_REQUIRED_SCOPES);
  addAdapter(PM_TOOL_DEFINITIONS, PM_TOOL_REQUIRED_SCOPES);
  addAdapter(AI_TOOL_DEFINITIONS, AI_TOOL_REQUIRED_SCOPES);

  const missingFromCatalog = [...expected.keys()].filter((name) => !MCPX_ADMIN_CATALOG.has(name)).sort();
  const phantomInCatalog = [...MCPX_ADMIN_CATALOG.keys()].filter((name) => !expected.has(name)).sort();
  expect(missingFromCatalog).toEqual([]);
  expect(phantomInCatalog).toEqual([]);

  for (const [name, spec] of expected.entries()) {
    const entry = MCPX_ADMIN_CATALOG.get(name)!;
    expect(entry.scopes, `${name} scopes`).toEqual([spec.scope]);
    expect(entry.required, `${name} required`).toEqual(spec.required);
  }
});
