// Feed door routes (#18229; slice of #14866). The stored
// projection and its freshness envelope, over the shared
// plumbing (src/router.ts): service tokens need the `feed`
// door in their route scope — its own door id, so a token
// scoped to any other door is refused here and a feed-scoped
// token is refused everywhere else. The engine is
// src/feed-door.ts.

import type { AuthDeps, CallerContext } from "../auth.ts";
import { FailClosed } from "../errors.ts";
import { handleFeedGet, handleFeedHealth, handleFeedPublish } from "../feed-door.ts";
import type { RouteDef } from "../router.ts";

function caller(ctx: CallerContext | null): CallerContext {
  if (!ctx) {
    throw new FailClosed(401, "missing_token", "the feed door requires an authenticated caller");
  }
  return ctx;
}

export const routes: RouteDef[] = [
  {
    method: "POST",
    path: "/v1/feed/publish",
    door: "feed",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleFeedPublish(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/v1/feed",
    door: "feed",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleFeedGet(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/v1/feed/health",
    door: "feed",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleFeedHealth(req, caller(ctx), deps),
  },
];
