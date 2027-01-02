// HTTP routes for typed fleet.* MCP tools (#32235, F27, IC-3):
//   GET  /v1/mcp/tools
//   POST /v1/mcp/tools/call

import type { AuthDeps, CallerContext } from "../auth.ts";
import { readJsonBody } from "../body.ts";
import { FailClosed } from "../errors.ts";
import {
  EXTENDED_HOST_POOL_AGENT_TOOLS,
  callExtendedHostPoolAgentTool,
  getExtendedToolDef,
} from "../extended-mcp-tools.ts";
import { callFleetTool, listToolsForCaller, resolveEffectiveCaller } from "../mcp-tools.ts";
import type { RouteDef } from "../router.ts";

function caller(ctx: CallerContext | null): CallerContext {
  if (!ctx) {
    throw new FailClosed(401, "missing_token", "mcp-tools routes require an authenticated caller");
  }
  return ctx;
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function queryList(url: URL, key: string): string[] | undefined {
  const values = url.searchParams
    .getAll(key)
    .flatMap((v) => v.split(","))
    .map((v) => v.trim())
    .filter(Boolean);
  return values.length > 0 ? values : undefined;
}

async function listTools(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  const me = caller(ctx);
  const url = new URL(req.url);
  const scopes = queryList(url, "scopes");
  const repos = queryList(url, "repos");
  const capabilities = queryList(url, "capabilities");
  const bodyCaller =
    scopes || repos || capabilities
      ? {
          ...(scopes ? { scopes } : {}),
          ...(repos ? { repos } : {}),
          ...(capabilities ? { capabilities } : {}),
        }
      : undefined;
  const effective = resolveEffectiveCaller(req, me, bodyCaller, deps.config);
  const scopeSet = new Set(effective.scopes);
  const tools = listToolsForCaller(effective);
  const extended = EXTENDED_HOST_POOL_AGENT_TOOLS.filter((t) => scopeSet.has(t.requiredScope)).map((t) => ({
    name: t.name,
    description: t.description,
    inputSchema: t.inputSchema,
  }));
  return json({
    ok: true,
    caller: {
      agent_id: effective.agentId,
      seat: effective.seat,
      scopes: effective.scopes,
      repos: effective.repos,
      capabilities: effective.capabilities,
    },
    tools: [...tools, ...extended],
  });
}

async function callTool(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  const me = caller(ctx);
  const parsed: unknown = await readJsonBody(req);
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    throw new FailClosed(400, "invalid_body", "request body must be a JSON object");
  }
  const body = parsed as Record<string, unknown>;
  const effective = resolveEffectiveCaller(req, me, body["caller"], deps.config);
  const toolName =
    typeof body["name"] === "string"
      ? body["name"].trim()
      : typeof body["tool"] === "string"
        ? body["tool"].trim()
        : "";
  const extDef = getExtendedToolDef(toolName);
  if (extDef) {
    if (!effective.scopes.includes(extDef.requiredScope)) {
      return json(
        {
          ok: false,
          error: "missing_scope",
          message: `tool '${toolName}' requires scope '${extDef.requiredScope}'`,
        },
        403,
      );
    }
    const argSource = body["arguments"] !== undefined ? body["arguments"] : body["args"];
    const rawArgs =
      argSource && typeof argSource === "object" && !Array.isArray(argSource)
        ? (argSource as Record<string, unknown>)
        : {};
    const extRes = await callExtendedHostPoolAgentTool(deps, toolName, rawArgs, {
      agentId: effective.agentId,
      bindingId: me.bindingId,
      repos: effective.repos,
    });
    return json(extRes.body, extRes.status);
  }
  const result = await callFleetTool(deps, effective, body);
  return json(result.body, result.status);
}

export const routes: RouteDef[] = [
  { method: "GET", path: "/v1/mcp/tools", door: "mcp-tools", handler: listTools },
  { method: "POST", path: "/v1/mcp/tools/call", door: "mcp-tools", handler: callTool },
];
