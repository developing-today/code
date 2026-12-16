// The decisions door's route table (#18224): the API surface is
// service-token authenticated under the `decisions` door scope; the
// set page and its answers endpoint are public routes whose
// authority is the per-set page token (the aggregator page's trust
// model), checked inside the handlers.

import type { AuthDeps, CallerContext } from "../auth.ts";
import {
  DECISIONS_DOOR_ID,
  handleDecisionsFeed,
  handleDecisionsGetDraft,
  handleDecisionsGetSet,
  handleDecisionsImport,
  handleDecisionsListDrafts,
  handleDecisionsListSets,
  handleDecisionsPage,
  handleDecisionsPageAnswers,
  handleDecisionsPutDraft,
  handleDecisionsRetire,
  handleDecisionsSubmit,
} from "../decisions-door.ts";
import { FailClosed } from "../errors.ts";
import type { RouteDef } from "../router.ts";

function caller(ctx: CallerContext | null): CallerContext {
  if (!ctx) {
    throw new FailClosed(401, "missing_token", "the decisions door requires an authenticated caller");
  }
  return ctx;
}

const SET_PATH = /^\/v1\/decisions\/sets\/[^/]+$/;
const RETIRE_PATH = /^\/v1\/decisions\/sets\/[^/]+\/retire$/;
const DRAFT_PATH = /^\/v1\/decisions\/sets\/[^/]+\/draft$/;
const PAGE_PATH = /^\/decisions\/[^/]+$/;
const PAGE_ANSWERS_PATH = /^\/decisions\/[^/]+\/answers$/;

export const DECISIONS_ROUTES: RouteDef[] = [
  {
    method: "POST",
    path: "/v1/decisions/sets",
    door: DECISIONS_DOOR_ID,
    handler: (req, ctx, deps) => handleDecisionsSubmit(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/v1/decisions/sets/:setId",
    match: (pathname) => SET_PATH.test(pathname),
    door: DECISIONS_DOOR_ID,
    handler: (req, ctx, deps) => handleDecisionsGetSet(req, caller(ctx), deps),
  },
  {
    method: "POST",
    path: "/v1/decisions/import",
    door: DECISIONS_DOOR_ID,
    handler: (req, ctx, deps) => handleDecisionsImport(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/v1/decisions/sets",
    door: DECISIONS_DOOR_ID,
    handler: (req, ctx, deps) => handleDecisionsListSets(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/v1/decisions/sets/:setId/draft",
    match: (pathname) => DRAFT_PATH.test(pathname),
    door: DECISIONS_DOOR_ID,
    handler: (req, ctx, deps) => handleDecisionsGetDraft(req, caller(ctx), deps),
  },
  {
    method: "PUT",
    path: "/v1/decisions/sets/:setId/draft",
    match: (pathname) => DRAFT_PATH.test(pathname),
    door: DECISIONS_DOOR_ID,
    handler: (req, ctx, deps) => handleDecisionsPutDraft(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/v1/decisions/drafts",
    door: DECISIONS_DOOR_ID,
    handler: (req, ctx, deps) => handleDecisionsListDrafts(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/v1/decisions/feed",
    door: DECISIONS_DOOR_ID,
    handler: (req, ctx, deps) => handleDecisionsFeed(req, caller(ctx), deps),
  },
  {
    method: "POST",
    path: "/v1/decisions/sets/:setId/retire",
    match: (pathname) => RETIRE_PATH.test(pathname),
    door: DECISIONS_DOOR_ID,
    handler: (req, ctx, deps) => handleDecisionsRetire(req, caller(ctx), deps),
  },
  {
    method: "GET",
    path: "/decisions/:setId",
    match: (pathname) => PAGE_PATH.test(pathname),
    door: DECISIONS_DOOR_ID,
    public: true,
    handler: (req, _ctx, deps) => handleDecisionsPage(req, deps),
  },
  {
    method: "POST",
    path: "/decisions/:setId/answers",
    match: (pathname) => PAGE_ANSWERS_PATH.test(pathname),
    door: DECISIONS_DOOR_ID,
    public: true,
    handler: (req, _ctx, deps) => handleDecisionsPageAnswers(req, deps),
  },
];
