import { authorizePmRoute } from "./authz-gate.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import { normalizeMcpxIdentity, type McpxClientIdentity, type McpxClientRegistry } from "./mcpx-client-registry.ts";
import { normalizeHostConfig, type McpxClientHostConfig } from "./mcpx-host-config.ts";

export const MCPX_CLIENT_ADMIN_PATH = "/api/mcpx/clients";
const MAX_BODY = 140 * 1024;
const CLIENT_PATH = /^\/api\/mcpx\/clients\/(mcpx_[a-f0-9]{32})(?:\/(audit|rotate|renew|identity|host-config))?$/;
const IDENTITY_KEYS = ["id_graph_id", "id_public_key", "id_key_ref", "identity_created_at"] as const;
const HOST_CONFIG_KEYS = [
  "allowAsHost",
  "allow_as_host",
  "expectedCapabilities",
  "expected_capabilities",
  "disallowExtraCapabilities",
  "disallow_extra_capabilities",
  "autoPools",
  "auto_pools",
] as const;
type Obj = Record<string, unknown>;
type AdminRegistry = Pick<
  McpxClientRegistry,
  "canManage" | "create" | "list" | "audit" | "rotate" | "renew" | "revoke" | "replacePolicy"
> &
  Partial<Pick<McpxClientRegistry, "get" | "setIdentity" | "setHostConfig">>;
export const response = (body: unknown, status = 200): Response =>
  new Response(JSON.stringify(body), {
    status,
    headers: {
      "content-type": "application/json; charset=utf-8",
      "cache-control": "no-store",
      "x-content-type-options": "nosniff",
    },
  });
const only = (body: Obj, keys: readonly string[]): boolean => Object.keys(body).every((key) => keys.includes(key));
const validRevision = (value: unknown): value is number =>
  typeof value === "number" && Number.isSafeInteger(value) && value > 0;

function parseHostConfigInput(raw: unknown): McpxClientHostConfig | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const obj = raw as Obj;
  if (!only(obj, HOST_CONFIG_KEYS)) return null;
  for (const boolKey of ["allowAsHost", "allow_as_host", "disallowExtraCapabilities", "disallow_extra_capabilities"]) {
    if (obj[boolKey] !== undefined && typeof obj[boolKey] !== "boolean") return null;
  }
  return normalizeHostConfig(obj);
}

export function mutationAllowed(req: Request, origin: string): boolean {
  return (
    req.headers.get("origin") === origin &&
    req.headers.get("x-pm-mcpx-admin") === "1" &&
    req.headers.get("content-type")?.split(";", 1)[0]?.trim().toLowerCase() === "application/json"
  );
}

export async function loadBody(req: Request, maxBytes = MAX_BODY): Promise<Obj | null> {
  const stream = req.body?.getReader();
  if (!stream) return null;
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let text = "",
    length = 0;
  try {
    for (;;) {
      const part = await stream.read();
      if (part.done) break;
      length += part.value.byteLength;
      if (length > maxBytes) {
        await stream.cancel().catch(() => {});
        return null;
      }
      text += decoder.decode(part.value, { stream: true });
    }
    const body: unknown = JSON.parse(text + decoder.decode());
    return body && typeof body === "object" && !Array.isArray(body) ? (body as Obj) : null;
  } catch {
    return null;
  } finally {
    stream.releaseLock();
  }
}

export function isMcpxClientAdminPath(path: string): boolean {
  return path === MCPX_CLIENT_ADMIN_PATH || path.startsWith(MCPX_CLIENT_ADMIN_PATH + "/");
}

/** Called after PM's live browser session check. No token exchange or gateway access is exposed here. */
export async function handleMcpxClientAdmin(
  req: Request,
  principal: ResolvedPrincipal,
  registry: AdminRegistry,
  expectedOrigin: string,
): Promise<Response> {
  const url = new URL(req.url),
    path = url.pathname;
  if (
    url.origin !== expectedOrigin ||
    !authorizePmRoute(principal, "pm:mcpx:admin", principal.bindingId).allowed ||
    !registry.canManage(principal)
  ) {
    return response({ error: "forbidden" }, 403);
  }
  const base = path === MCPX_CLIENT_ADMIN_PATH;
  const match = path.match(CLIENT_PATH);
  if (!base && !match) return response({ error: "not_found" }, 404);
  const id = match?.[1] ?? "",
    action = match?.[2];
  try {
    if (req.method === "GET") {
      if (base) {
        if ([...url.searchParams.keys()].some((x) => x !== "after") || url.searchParams.getAll("after").length > 1)
          return response({ error: "invalid_cursor" }, 400);
        const clients = await registry.list(principal, url.searchParams.get("after") ?? "");
        return clients
          ? response({ clients, next: clients.length === 100 ? clients.at(-1)?.clientId : null })
          : response({ error: "invalid_cursor" }, 400);
      }
      if (action === "audit") {
        const before = url.searchParams.get("before");
        if (
          [...url.searchParams.keys()].some((x) => x !== "before") ||
          url.searchParams.getAll("before").length > 1 ||
          (before !== null && !/^[1-9][0-9]{0,15}$/.test(before))
        )
          return response({ error: "invalid_cursor" }, 400);
        const rows = await registry.audit(principal, id, before === null ? undefined : Number(before));
        return rows
          ? response({ rows, next: rows.length === 100 ? rows.at(-1)?.seq : null })
          : response({ error: "invalid_cursor" }, 400);
      }
      if (!base && !action) {
        if ([...url.searchParams.keys()].length > 0) return response({ error: "invalid_cursor" }, 400);
        if (!registry.get) return response({ error: "method_not_allowed" }, 405);
        const client = await registry.get(principal, id);
        return client ? response({ client }) : response({ error: "not_found" }, 404);
      }
      return response({ error: "method_not_allowed" }, 405);
    }
    if (
      !(base && req.method === "POST") &&
      !((action === "rotate" || action === "renew") && req.method === "POST") &&
      !((action === "identity" || action === "host-config") && req.method === "PUT") &&
      !(!base && !action && ["PATCH", "DELETE"].includes(req.method))
    ) {
      return response({ error: "method_not_allowed" }, 405);
    }
    if (url.search || !mutationAllowed(req, expectedOrigin))
      return response({ error: "invalid_origin_or_media_type" }, 403);
    const body = await loadBody(req);
    if (!body) return response({ error: "invalid_body" }, 400);
    if (base) {
      if (
        !only(body, ["policy", "ttlSeconds", "hostConfig"]) ||
        (body.ttlSeconds !== undefined && !validRevision(body.ttlSeconds))
      )
        return response({ error: "invalid_body" }, 400);
      let parsedHostConfig: McpxClientHostConfig | undefined;
      if (body.hostConfig !== undefined) {
        const normalized = parseHostConfigInput(body.hostConfig);
        if (!normalized) return response({ error: "invalid_host_config" }, 400);
        parsedHostConfig = normalized;
      }
      const created =
        parsedHostConfig !== undefined
          ? await registry.create(principal, body.policy, body.ttlSeconds as number | undefined, parsedHostConfig)
          : await registry.create(principal, body.policy, body.ttlSeconds as number | undefined);
      return created ? response(created, 201) : response({ error: "invalid_policy_or_ttl" }, 400);
    }
    if (action === "identity") {
      if (!registry.setIdentity) return response({ error: "client_admin_unavailable" }, 503);
      let identityInput: McpxClientIdentity | null;
      if (only(body, ["clear"]) && body.clear === true && Object.keys(body).length === 1) {
        identityInput = null;
      } else {
        if (!only(body, IDENTITY_KEYS)) return response({ error: "invalid_body" }, 400);
        const candidate: McpxClientIdentity = {
          id_graph_id: body.id_graph_id === undefined ? null : (body.id_graph_id as string | null),
          id_public_key: body.id_public_key === undefined ? null : (body.id_public_key as string | null),
          id_key_ref: body.id_key_ref === undefined ? null : (body.id_key_ref as string | null),
          identity_created_at:
            body.identity_created_at === undefined ? null : (body.identity_created_at as string | null),
        };
        const normalized = normalizeMcpxIdentity(candidate);
        if (normalized === undefined) return response({ error: "invalid_identity" }, 400);
        identityInput = normalized;
      }
      const updated = await registry.setIdentity(principal, id, identityInput);
      return updated ? response({ client: updated }) : response({ error: "not_found" }, 404);
    }
    if (action === "host-config") {
      if (!registry.setHostConfig) return response({ error: "client_admin_unavailable" }, 503);
      const parsedHostConfig = parseHostConfigInput(body);
      if (!parsedHostConfig) return response({ error: "invalid_host_config" }, 400);
      const updated = await registry.setHostConfig(principal, id, parsedHostConfig);
      return updated ? response({ client: updated }) : response({ error: "not_found" }, 404);
    }
    if (action === "renew") {
      if (!only(body, ["revision", "ttlSeconds"]) || !validRevision(body.revision) || !validRevision(body.ttlSeconds))
        return response({ error: "invalid_body" }, 400);
      const renewed = await registry.renew(principal, id, body.revision, body.ttlSeconds);
      return renewed ? response(renewed) : response({ error: "stale_or_invalid_client" }, 409);
    }
    const replacement = req.method === "PATCH";
    if (!validRevision(body.revision) || !only(body, replacement ? ["revision", "policy", "hostConfig"] : ["revision"]))
      return response({ error: "invalid_body" }, 400);
    let patchHostConfig: McpxClientHostConfig | undefined;
    if (replacement && body.hostConfig !== undefined) {
      const normalized = parseHostConfigInput(body.hostConfig);
      if (!normalized) return response({ error: "invalid_host_config" }, 400);
      patchHostConfig = normalized;
    }
    const result =
      action === "rotate"
        ? await registry.rotate(principal, id, body.revision)
        : replacement
          ? patchHostConfig !== undefined
            ? await registry.replacePolicy(principal, id, body.revision, body.policy, patchHostConfig)
            : await registry.replacePolicy(principal, id, body.revision, body.policy)
          : await registry.revoke(principal, id, body.revision);
    return result ? response(result) : response({ error: "stale_or_invalid_client" }, 409);
  } catch {
    return response({ error: "client_admin_unavailable" }, 503);
  }
}
