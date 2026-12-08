import { Container, getContainer } from "@cloudflare/containers";

// The `id` web interface (pkgs/id, `--features web`) running in a
// Cloudflare Container behind this Worker. The container runs its OWN
// node identity and data dir (see Dockerfile) — it is a public-network
// `id` node with a browser UI, not a window into any operator's node.
//
// Auth: the id web security layer's token gate is the control. The
// Worker holds the token as the ID_WEB_TOKEN secret and passes it to
// the container as its ID_WEB_TOKEN env var (the `id` CLI reads that
// variable natively); the browser signs in once via
// https://<host>/?token=<token>, which sets the `id_token` cookie.
// This Worker fails CLOSED when the secret is unset (503, before any
// container starts), mirroring the cf-container-hello gate (#955):
// without the token the id UI would be open to anyone who reaches it.
export class IdExplorerContainer extends Container {
  defaultPort = 8080;
  // An idle explorer need not burn container time; a cold start costs
  // a few seconds and the node re-joins the network on wake. NOTE: the
  // container disk is ephemeral — /data (node identity + store) does
  // not survive a restart. See README.md, "Persistence".
  sleepAfter = "10m";

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    if (env.ID_WEB_TOKEN) {
      this.envVars = { ID_WEB_TOKEN: env.ID_WEB_TOKEN };
    }
  }

  override onError(error: unknown) {
    console.log("IdExplorerContainer error:", error);
  }
}

interface Env {
  ID_EXPLORER: DurableObjectNamespace<IdExplorerContainer>;
  // Worker secret: `wrangler secret put ID_WEB_TOKEN` (deploy.mjs /
  // README.md). Optional in the type only so a misconfigured deploy
  // compiles — at runtime the gate below fails closed without it.
  ID_WEB_TOKEN?: string;
  // Plain var stamped per deploy (the deployed commit), read by the
  // public GET /version route (#15793 pattern). Not a secret.
  VERSION?: string;
}

const json = (data: unknown, status = 200) =>
  new Response(JSON.stringify(data, null, 2), {
    status,
    headers: { "content-type": "application/json" },
  });

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const { pathname } = new URL(request.url);

    // Plain Worker responses that touch no container, so Worker-served
    // vs container-served stays distinguishable without a token.
    if (pathname === "/worker-marker") {
      return new Response("served-by-worker\n");
    }
    if (pathname === "/version") {
      if (request.method !== "GET") {
        return json({ error: "method not allowed" }, 405);
      }
      return json({
        ok: true,
        service: "id-explorer",
        version: env.VERSION ?? "unknown",
      });
    }

    // Fail closed: no token configured means the container would serve
    // the id UI unauthenticated — refuse before any container starts.
    if (!env.ID_WEB_TOKEN) {
      return json(
        { error: "web token is not configured: set the ID_WEB_TOKEN Worker secret" },
        503,
      );
    }

    // One singleton node behind the name "main".
    return getContainer(env.ID_EXPLORER, "main").fetch(request);
  },
};
