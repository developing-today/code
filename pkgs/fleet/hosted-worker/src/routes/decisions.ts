// Decisions door routes (#18224; slice of the #14866
// Cloudflare-first programme). The producer-side submit path, the
// read-back, the resolutions feed and the retire path run over the
// shared plumbing (src/router.ts): service tokens need the
// `decisions` door in their route scope — its own door id, so a
// token scoped to any other door is refused here and a
// decisions-scoped token is refused everywhere else. The two set
// page routes are public at the router: their credential is the
// per-set token in the query string, checked by the handlers
// against the stored set (the aggregator page's own trust model).
// The engine is src/decisions-door.ts.

import type { AuthDeps, CallerContext } from "../auth.ts";
import { FailClosed } from "../errors.ts";
import {
  handleDecisionsAnswers,
  handleDecisionsFeed,
  handleDecisionsGetSet,
  handleDecisionsPage,
  handleDecisionsRetire,
  handleDecisionsSubmit,
  pageSetIdFromPath,
} from "../decisions-door.ts";
import type { RouteDef } from "../router.ts";

function caller(ctx: CallerContext | null): CallerContext {
  if (!ctx) {
    throw new FailClosed(401, "missing_token", "the decisions door requires an authenticated caller");
  }
  return ctx;
}

const SET_PATH = /^\/v1\/decisions\/sets\/[^/]+$/;
const RETIRE_PATH = /^\/v1\/decisions\/sets\/[^/]+\/retire$/;
const PAGE_PATH = /^\/decisions\/[^/]+$/;
const ANSWERS_PATH = /^\/decisions\/[^/]+\/answers$/;

export const routes: RouteDef[] = [
  {
    method: "POST",
    path: "/v1/decisions/sets",
    door: "decisions",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleDecisionsSubmit(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/v1/decisions/sets/<setId>",
    match: (pathname: string) => SET_PATH.test(pathname),
    door: "decisions",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleDecisionsGetSet(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/v1/decisions/feed",
    door: "decisions",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleDecisionsFeed(req, caller(ctx), deps),
  },
  {
    method: "POST",
    path: "/v1/decisions/sets/<setId>/retire",
    match: (pathname: string) => RETIRE_PATH.test(pathname),
    door: "decisions",
    handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => handleDecisionsRetire(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/decisions/<setId>",
    match: (pathname: string) => PAGE_PATH.test(pathname) && pageSetIdFromPath(pathname) !== null,
    door: null,
    public: true,
    handler: (req: Request, _ctx: CallerContext | null, deps: AuthDeps) => handleDecisionsPage(req, deps),
  },
  {
    method: "POST",
    path: "/decisions/<setId>/answers",
    match: (pathname: string) => ANSWERS_PATH.test(pathname) && pageSetIdFromPath(pathname) !== null,
    door: null,
    public: true,
    handler: (req: Request, _ctx: CallerContext | null, deps: AuthDeps) => handleDecisionsAnswers(req, deps),
  },
];
