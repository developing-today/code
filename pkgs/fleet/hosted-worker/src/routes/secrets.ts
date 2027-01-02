// Secrets door routes (#17180; slice of #17141 item 1). The
// by-name lookup and the sync path's write side, over the shared
// plumbing (src/router.ts): service tokens need the `secrets`
// door in their route scope — its own door id, so a token scoped
// to any other door is refused here and a secrets-scoped token is
// refused everywhere else. The engine is src/secrets-door.ts.

import type { AuthDeps, CallerContext } from "../auth.ts";
import { FailClosed } from "../errors.ts";
import {
  handleActionsSecretsLookup,
  handleActionsSecretsSync,
  handleOidcGrantsDelete,
  handleOidcGrantsList,
  handleOidcGrantsUpsert,
  handleOidcVerifyForMcp,
  handleSecretsList,
  handleSecretsLookup,
  handleSecretsSync,
  handleSecretsSyncManaged,
} from "../secrets-door.ts";
import type { RouteDef } from "../router.ts";

function caller(ctx: CallerContext | null): CallerContext {
  if (!ctx) {
    throw new FailClosed(401, "missing_token", "the secrets door requires an authenticated caller");
  }
  return ctx;
}

export const routes: RouteDef[] = [
  {
    method: "GET",
    path: "/v1/secrets/actions/lookup",
    door: "secrets",
    public: true,
    handler: (req: Request, _ctx: CallerContext | null, deps: AuthDeps) => handleActionsSecretsLookup(req, deps),
  },
  {
    method: "POST",
    path: "/v1/secrets/actions/sync",
    door: "secrets",
    public: true,
    handler: (req: Request, _ctx: CallerContext | null, deps: AuthDeps) => handleActionsSecretsSync(req, deps),
  },
  {
    method: "GET",
    path: "/v1/secrets/list",
    door: "secrets",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleSecretsList(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/v1/secrets/lookup",
    door: "secrets",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleSecretsLookup(req, caller(ctx), deps),
  },
  {
    method: "POST",
    path: "/v1/secrets/sync",
    door: "secrets",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleSecretsSync(req, caller(ctx), deps),
  },
  {
    method: "POST",
    path: "/v1/secrets/sync-managed",
    door: "secrets",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      handleSecretsSyncManaged(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/v1/oidc/grants",
    door: "secrets",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleOidcGrantsList(req, caller(ctx), deps),
  },
  {
    method: "PUT",
    path: "/v1/oidc/grants",
    door: "secrets",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      handleOidcGrantsUpsert(req, caller(ctx), deps),
  },
  {
    method: "DELETE",
    path: "/v1/oidc/grants",
    door: "secrets",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      handleOidcGrantsDelete(req, caller(ctx), deps),
  },
  {
    method: "POST",
    path: "/v1/oidc/verify",
    door: "mcp-tools",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) =>
      handleOidcVerifyForMcp(req, caller(ctx), deps),
  },
];
