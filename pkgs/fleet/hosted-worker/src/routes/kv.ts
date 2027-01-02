// Kv door (#13316; design doc/2026-11-23T12-45-00Z_design_fleet_kv §4,
// §9; P1-5 ergonomic CRUD parity).
// Raw Hrana v2 pipeline + group pipeline + blob upload/capability/purge +
// ergonomic catalogued CRUD routes (/v1/kv/{get,set,list,delete,namespaces,grants}).

import type { AuthDeps, CallerContext } from "../auth.ts";
import { readJsonBody } from "../body.ts";
import { FailClosed } from "../errors.ts";
import { handleKvBlobCapability, handleKvBlobPurge, handleKvBlobPut, handleKvBlobRead } from "../kv-blobs.ts";
import { handleKvGroupPipeline, handleKvPipeline } from "../kv-door.ts";
import { kvDelete, kvGet, kvGrants, kvList, kvNamespaces, kvSet } from "../kv-ergonomic.ts";
import { handleMembershipMutation, handleNamespaceOwnershipMutation } from "../membership-door.ts";
import type { RouteDef } from "../router.ts";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function caller(ctx: CallerContext | null): CallerContext {
  if (!ctx) {
    throw new FailClosed(401, "missing_token", "the kv door requires an authenticated caller");
  }
  return ctx;
}

async function jsonObjectBody(req: Request): Promise<Record<string, unknown>> {
  const parsed: unknown = await readJsonBody(req);
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    throw new FailClosed(400, "invalid_body", "request body must be a JSON object");
  }
  return parsed as Record<string, unknown>;
}

/** The group door's path shape: the database name is the one
 * parameterized segment (src/kv-door.ts validates the name itself). */
const KV_GROUP_PATH = /^\/v1\/kv\/groups\/[^/]+\/v2\/pipeline$/;

function groupDatabase(req: Request): string {
  return new URL(req.url).pathname.split("/")[4] ?? "";
}

export const routes: RouteDef[] = [
  {
    method: "POST",
    path: "/v1/kv/memberships",
    door: "kv",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      handleMembershipMutation(req, caller(ctx), deps),
  },
  {
    method: "POST",
    path: "/v1/kv/namespace-owners",
    door: "kv",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      handleNamespaceOwnershipMutation(req, caller(ctx), deps),
  },
  {
    method: "POST",
    path: "/v1/kv/v2/pipeline",
    door: "kv",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleKvPipeline(req, caller(ctx), deps),
  },
  // The group door (#13316, design D014): a granted group database
  // behind the same kv door scope. The handler grant-checks every
  // namespace against the shared primary before forwarding.
  {
    method: "POST",
    path: "/v1/kv/groups/:database/v2/pipeline",
    match: (pathname: string) => KV_GROUP_PATH.test(pathname),
    door: "kv",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      handleKvGroupPipeline(req, caller(ctx), deps, groupDatabase(req)),
  },
  // P1-5 ergonomic catalogued KV routes:
  {
    method: "POST",
    path: "/v1/kv/get",
    door: "kv",
    handler: async (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      json(await kvGet(deps, caller(ctx), await jsonObjectBody(req))),
  },
  {
    method: "POST",
    path: "/v1/kv/set",
    door: "kv",
    handler: async (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      json(await kvSet(deps, caller(ctx), await jsonObjectBody(req))),
  },
  {
    method: "POST",
    path: "/v1/kv/list",
    door: "kv",
    handler: async (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      json(await kvList(deps, caller(ctx), await jsonObjectBody(req))),
  },
  {
    method: "POST",
    path: "/v1/kv/delete",
    door: "kv",
    handler: async (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      json(await kvDelete(deps, caller(ctx), await jsonObjectBody(req))),
  },
  {
    method: "GET",
    path: "/v1/kv/namespaces",
    door: "kv",
    handler: async (req: Request, ctx: CallerContext | null, deps: AuthDeps) => {
      const registry = new URL(req.url).searchParams.get("registry") ?? undefined;
      return json(await kvNamespaces(deps, caller(ctx), registry ? { registry } : {}));
    },
  },
  {
    method: "GET",
    path: "/v1/kv/grants",
    door: "kv",
    handler: async (req: Request, ctx: CallerContext | null, deps: AuthDeps) => {
      const groupId = new URL(req.url).searchParams.get("group_id") ?? "";
      return json(await kvGrants(deps, caller(ctx), { group_id: groupId }));
    },
  },
  // The blob upload door (#13318, src/kv-blobs.ts): service tokens need
  // the `kv-upload` door in their route scope.
  {
    method: "PUT",
    path: "/v1/kv/blobs",
    door: "kv-upload",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleKvBlobPut(req, caller(ctx), deps),
  },
  // The read capability mint (#13318): a reader proves it may read the
  // row before it gets a five-minute, one-object read capability.
  {
    method: "POST",
    path: "/v1/kv/blobs/capability",
    door: "kv",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      handleKvBlobCapability(req, caller(ctx), deps),
  },
  // The purge (#13318): removes the bytes of blobs GC already deleted
  // centrally. kv-admin only, like the pipeline's admin statements.
  {
    method: "POST",
    path: "/v1/kv/blobs/purge",
    door: "kv",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleKvBlobPurge(req, caller(ctx), deps),
  },
  // The read itself is authorized by the capability alone: no other
  // credential, so the route is public and the handler fails closed
  // (401) on a capability that does not verify or has expired.
  {
    method: "GET",
    path: "/v1/kv/blobs/read",
    door: null,
    public: true,
    handler: (req: Request, _ctx: CallerContext | null, deps: AuthDeps) => handleKvBlobRead(req, deps),
  },
];
