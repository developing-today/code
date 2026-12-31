// Bridge door (#14373; design §4.8; P1-5 full parity).
// Exposes all 17 message-bridge operations over the BRIDGE service binding:
//   POST /v1/bridge/send
//   GET  /v1/bridge/agents
//   GET  /v1/bridge/messages
//   GET  /v1/bridge/health
//   POST /v1/bridge/offer
//   GET  /v1/bridge/offers
//   GET  /v1/bridge/pipeline
//   GET  /v1/bridge/directory
//   GET  /v1/bridge/credentials
//   GET  /v1/bridge/enroll-tokens
//   GET  /v1/bridge/wake-hooks
//   POST /v1/bridge/hello
//   GET  /v1/bridge/inbox
//   POST /v1/bridge/ack
//   POST /v1/bridge/claim
//   GET  /v1/bridge/notes
//   POST /v1/bridge/notes

import type { AuthDeps, CallerContext } from "../auth.ts";
import {
  bridgeSurfaceFrom,
  parseBridgeAckRequest,
  parseBridgeClaimRequest,
  parseBridgeHelloRequest,
  parseBridgeInboxQuery,
  parseBridgeMessagesQuery,
  parseBridgeNotesListQuery,
  parseBridgeNotesPostRequest,
  parseBridgeOfferRequest,
  parseBridgeOffersQuery,
  parseBridgePipelineQuery,
  parseBridgeSendRequest,
  requireBridgeOp,
} from "../bridge.ts";
import { readJsonBody } from "../body.ts";
import { FailClosed } from "../errors.ts";
import type { RouteDef } from "../router.ts";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function caller(ctx: CallerContext | null): CallerContext {
  if (!ctx) {
    throw new FailClosed(401, "missing_token", "bridge routes require an authenticated caller");
  }
  return ctx;
}

async function jsonBody(req: Request): Promise<unknown> {
  return readJsonBody(req);
}

async function send(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  const input = parseBridgeSendRequest(await jsonBody(req));
  return json(await bridge.send(input), 201);
}

async function agents(_req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  return json(await bridgeSurfaceFrom(deps).agents());
}

async function messages(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  return json(await bridge.messages(parseBridgeMessagesQuery(new URL(req.url))));
}

async function health(_req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  return json(await requireBridgeOp(bridge, "health")());
}

async function offer(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  const input = parseBridgeOfferRequest(await jsonBody(req));
  return json(await requireBridgeOp(bridge, "offer")(input), 201);
}

async function offers(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  return json(await requireBridgeOp(bridge, "offers")(parseBridgeOffersQuery(new URL(req.url))));
}

async function pipeline(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  return json(await requireBridgeOp(bridge, "pipeline")(parseBridgePipelineQuery(new URL(req.url))));
}

async function directory(_req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  return json(await requireBridgeOp(bridge, "directory")());
}

async function credentials(_req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  return json(await requireBridgeOp(bridge, "credentials")());
}

async function enrollTokens(_req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  return json(await requireBridgeOp(bridge, "enrollTokens")());
}

async function wakeHooks(_req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  return json(await requireBridgeOp(bridge, "wakeHooks")());
}

async function hello(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  const input = parseBridgeHelloRequest(await jsonBody(req));
  return json(await requireBridgeOp(bridge, "hello")(input));
}

async function inbox(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  const query = parseBridgeInboxQuery(new URL(req.url), req.headers.get("x-bridge-agent-token"));
  return json(await requireBridgeOp(bridge, "inbox")(query));
}

async function ack(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  const input = parseBridgeAckRequest(await jsonBody(req));
  return json(await requireBridgeOp(bridge, "ack")(input));
}

async function claim(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  const input = parseBridgeClaimRequest(await jsonBody(req));
  return json(await requireBridgeOp(bridge, "claim")(input));
}

async function notesList(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  const query = parseBridgeNotesListQuery(new URL(req.url), req.headers.get("x-bridge-notes-token"));
  return json(await requireBridgeOp(bridge, "notesList")(query));
}

async function notesPost(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  caller(ctx);
  const bridge = bridgeSurfaceFrom(deps);
  const input = parseBridgeNotesPostRequest(await jsonBody(req), req.headers.get("x-bridge-notes-token"));
  return json(await requireBridgeOp(bridge, "notesPost")(input), 201);
}

export const routes: RouteDef[] = [
  { method: "POST", path: "/v1/bridge/send", door: "bridge", handler: send },
  { method: "GET", path: "/v1/bridge/agents", door: "bridge", handler: agents },
  { method: "GET", path: "/v1/bridge/messages", door: "bridge", handler: messages },
  { method: "GET", path: "/v1/bridge/health", door: "bridge", handler: health },
  { method: "POST", path: "/v1/bridge/offer", door: "bridge", handler: offer },
  { method: "GET", path: "/v1/bridge/offers", door: "bridge", handler: offers },
  { method: "GET", path: "/v1/bridge/pipeline", door: "bridge", handler: pipeline },
  { method: "GET", path: "/v1/bridge/directory", door: "bridge", handler: directory },
  { method: "GET", path: "/v1/bridge/credentials", door: "bridge", handler: credentials },
  { method: "GET", path: "/v1/bridge/enroll-tokens", door: "bridge", handler: enrollTokens },
  { method: "GET", path: "/v1/bridge/wake-hooks", door: "bridge", handler: wakeHooks },
  { method: "POST", path: "/v1/bridge/hello", door: "bridge", handler: hello },
  { method: "GET", path: "/v1/bridge/inbox", door: "bridge", handler: inbox },
  { method: "POST", path: "/v1/bridge/ack", door: "bridge", handler: ack },
  { method: "POST", path: "/v1/bridge/claim", door: "bridge", handler: claim },
  { method: "GET", path: "/v1/bridge/notes", door: "bridge", handler: notesList },
  { method: "POST", path: "/v1/bridge/notes", door: "bridge", handler: notesPost },
];
