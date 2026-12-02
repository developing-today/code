// The actions-exec agent door (#18230): the public half of the
// fleet Actions exec engine (#13774) — the surface the runner
// agent calls at {broker_url}/actions-exec-<verb> while its job
// runs. The seat names this Worker as broker_url when it dispatches
// the workflow, exactly as it names exec.security.cab for the
// native door; from the agent's side the two doors are
// indistinguishable.
//
// These routes are public at the router (no service token): the
// caller authenticates itself, per request, with the GitHub OIDC
// JWT of its own job, carried in the X-Agent-Token header — the
// native broker's contract, kept exactly:
//  - the handler injects the header value as the body's
//    `_oidc_jwt`; a `_oidc_jwt` arriving IN the body is discarded
//    first, never honored (a token is only ever the header's);
//  - every verb verifies the JWT against GitHub's JWKS and binds
//    its claims (repository, workflow, run) to the session row
//    before acting (src/actions-exec.ts verifyAgent).
// The response is the broker envelope at HTTP 200 for every verb
// outcome, like the queue door: the envelope is the protocol.

import type { AuthDeps } from "../auth.ts";
import { readJsonBody } from "../body.ts";
import { FailClosed } from "../errors.ts";
import {
  AE_AGENT_VERBS,
  AE_DEFAULT_JWKS_URI,
  executeActionsExecVerb,
  type ActionsExecEnv,
} from "../actions-exec.ts";
import { fetchJwksDefault } from "../jwt.ts";
import type { JsonObject } from "../queue-validate.ts";
import type { RouteDef } from "../router.ts";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

async function jsonBody(req: Request): Promise<JsonObject> {
  const parsed: unknown = await readJsonBody(req);
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    throw new FailClosed(400, "invalid_body", "request body must be a JSON object");
  }
  return parsed as JsonObject;
}

function agentHandler(verb: string): RouteDef["handler"] {
  return async (req, _ctx, deps) => {
    if (!deps.actionsExecStore) {
      throw new FailClosed(
        503,
        "actions_exec_store_not_configured",
        "this deployment has no actions-exec store configured; failing closed",
      );
    }
    const body = await jsonBody(req);
    // The native broker's rule: the OIDC JWT is accepted only from
    // the X-Agent-Token header, never from the body.
    delete body["_oidc_jwt"];
    const headerToken = req.headers.get("x-agent-token");
    if (headerToken) body["_oidc_jwt"] = headerToken;
    const env: ActionsExecEnv = {
      nowEpoch: () => Math.floor((deps.now?.() ?? Date.now()) / 1000),
      jwksUri: deps.actionsExecJwksUri ?? AE_DEFAULT_JWKS_URI,
      jwksFetcher: fetchJwksDefault,
      applyKey: deps.actionsExecApplyKey ?? null,
    };
    return json(await executeActionsExecVerb(deps.actionsExecStore, env, verb, body));
  };
}

export const routes: RouteDef[] = AE_AGENT_VERBS.map((verb) => ({
  method: "POST",
  path: `/${verb}`,
  door: "actions-exec",
  public: true,
  handler: agentHandler(verb),
}));
