// Smart HTTP Git proxy routes on fleet-hosted:
//   GET  /v1/git/:owner/:repo/info/refs?service=git-upload-pack|git-receive-pack
//   POST /v1/git/:owner/:repo/git-upload-pack
//   POST /v1/git/:owner/:repo/git-receive-pack
//
// Security invariants:
//   - Reuses the exact same caller resolution as /v1/mcp/tools (service token + delegated caller).
//   - Enforces repo allowlist, scope (fleet:read for upload-pack, fleet:pr:write for receive-pack),
//     and capability (fleet.repo.git.push / fleet.* for receive-pack).
//   - Parses pkt-line commands on receive-pack and refuses protected refs (main, master, traversal, non-refs/).
//   - Caps POST bodies at 16 MiB and never leaks GitHub App installation tokens.

import type { AuthDeps, CallerContext } from "../auth.ts";
import { FailClosed } from "../errors.ts";
import { parseReceivePackCommands, validatePushRef } from "../git-push.ts";
import { validateRepoName } from "../github.ts";
import { isRepoAllowed, resolveEffectiveCaller } from "../mcp-tools.ts";
import type { RouteDef } from "../router.ts";

const MAX_GIT_HTTP_BODY_BYTES = 16 * 1024 * 1024;
const GIT_HTTP_PATH = /^\/v1\/git\/([^/]+)\/([^/]+)\/(info\/refs|git-upload-pack|git-receive-pack)$/;

function parseGitHttpPath(
  pathname: string,
): { repo: string; endpoint: "info/refs" | "git-upload-pack" | "git-receive-pack" } | null {
  const m = pathname.match(GIT_HTTP_PATH);
  if (!m) return null;
  const owner = m[1]!;
  const rawRepo = m[2]!.endsWith(".git") ? m[2]!.slice(0, -4) : m[2]!;
  const endpoint = m[3]! as "info/refs" | "git-upload-pack" | "git-receive-pack";
  const repo = `${owner}/${rawRepo}`;
  validateRepoName(repo);
  return { repo, endpoint };
}

function queryList(url: URL, key: string): string[] | undefined {
  const values = url.searchParams
    .getAll(key)
    .flatMap((v) => v.split(","))
    .map((v) => v.trim())
    .filter(Boolean);
  return values.length > 0 ? values : undefined;
}

function callerHasScope(scopes: readonly string[], required: string): boolean {
  if (scopes.includes("*") || scopes.includes("fleet:*") || scopes.includes(required)) return true;
  return false;
}

function capabilityMatches(pattern: string, target: string): boolean {
  if (pattern === "*" || pattern === "fleet.*" || pattern === target) return true;
  if (pattern.endsWith(".*")) {
    return target.startsWith(pattern.slice(0, -1));
  }
  return false;
}

function callerHasGitPushCapability(capabilities: readonly string[]): boolean {
  if (capabilities.length === 0) return false;
  return capabilities.some((c) => capabilityMatches(c, "fleet.repo.git.push"));
}

function resolveGitCaller(req: Request, ctx: CallerContext | null, deps: AuthDeps) {
  if (!ctx) {
    throw new FailClosed(401, "missing_token", "git-http routes require an authenticated caller");
  }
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
  return resolveEffectiveCaller(req, ctx, bodyCaller, deps.config);
}

function authorizeGitOperation(
  effective: ReturnType<typeof resolveEffectiveCaller>,
  repo: string,
  service: "git-upload-pack" | "git-receive-pack",
): void {
  if (!isRepoAllowed(repo, effective.repos)) {
    throw new FailClosed(
      403,
      "forbidden_capability",
      `caller ${effective.agentId} is not authorized for repository ${repo}`,
    );
  }
  if (service === "git-upload-pack") {
    if (!callerHasScope(effective.scopes, "fleet:read")) {
      throw new FailClosed(
        403,
        "forbidden_capability",
        `caller ${effective.agentId} lacks fleet:read for git-upload-pack`,
      );
    }
    return;
  }
  if (!callerHasScope(effective.scopes, "fleet:pr:write")) {
    throw new FailClosed(
      403,
      "forbidden_capability",
      `caller ${effective.agentId} lacks fleet:pr:write for git-receive-pack`,
    );
  }
  if (!callerHasGitPushCapability(effective.capabilities)) {
    throw new FailClosed(
      403,
      "forbidden_capability",
      `caller ${effective.agentId} lacks fleet.repo.git.push capability`,
    );
  }
}

async function readBoundedBody(req: Request, maxBytes: number): Promise<Uint8Array> {
  const clHeader = req.headers.get("content-length");
  if (clHeader) {
    const parsed = Number.parseInt(clHeader, 10);
    if (Number.isFinite(parsed) && parsed > maxBytes) {
      throw new FailClosed(413, "payload_too_large", `request body exceeds ${maxBytes} bytes`);
    }
  }
  const buf = new Uint8Array(await req.arrayBuffer());
  if (buf.byteLength > maxBytes) {
    throw new FailClosed(413, "payload_too_large", `request body exceeds ${maxBytes} bytes`);
  }
  return buf;
}

async function handleInfoRefs(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  const url = new URL(req.url);
  const parsed = parseGitHttpPath(url.pathname);
  if (!parsed || parsed.endpoint !== "info/refs") {
    throw new FailClosed(404, "not_found", "invalid git info/refs path");
  }
  const service = url.searchParams.get("service");
  if (service !== "git-upload-pack" && service !== "git-receive-pack") {
    throw new FailClosed(400, "invalid_args", "query parameter service must be git-upload-pack or git-receive-pack");
  }
  const effective = resolveGitCaller(req, ctx, deps);
  authorizeGitOperation(effective, parsed.repo, service);

  const gh = deps.githubMcp;
  if (!gh || !gh.proxyGitSmartHttp) {
    throw new FailClosed(503, "github_not_configured", "GitHub Smart HTTP proxy is not configured");
  }
  const result = await gh.proxyGitSmartHttp(parsed.repo, {
    service,
    endpoint: "info/refs",
    method: "GET",
    accept: req.headers.get("accept") ?? `application/x-${service}-advertisement`,
  });
  return new Response(result.body as unknown as BodyInit, {
    status: result.status,
    headers: {
      "content-type": result.contentType,
      "cache-control": "no-cache",
    },
  });
}

async function handleUploadPack(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  const url = new URL(req.url);
  const parsed = parseGitHttpPath(url.pathname);
  if (!parsed || parsed.endpoint !== "git-upload-pack") {
    throw new FailClosed(404, "not_found", "invalid git-upload-pack path");
  }
  const effective = resolveGitCaller(req, ctx, deps);
  authorizeGitOperation(effective, parsed.repo, "git-upload-pack");

  const body = await readBoundedBody(req, MAX_GIT_HTTP_BODY_BYTES);
  const gh = deps.githubMcp;
  if (!gh || !gh.proxyGitSmartHttp) {
    throw new FailClosed(503, "github_not_configured", "GitHub Smart HTTP proxy is not configured");
  }
  const result = await gh.proxyGitSmartHttp(parsed.repo, {
    service: "git-upload-pack",
    endpoint: "git-upload-pack",
    method: "POST",
    body,
    contentType: req.headers.get("content-type") ?? "application/x-git-upload-pack-request",
    accept: req.headers.get("accept") ?? "application/x-git-upload-pack-result",
  });
  return new Response(result.body as unknown as BodyInit, {
    status: result.status,
    headers: {
      "content-type": result.contentType,
      "cache-control": "no-cache",
    },
  });
}

async function handleReceivePack(req: Request, ctx: CallerContext | null, deps: AuthDeps): Promise<Response> {
  const url = new URL(req.url);
  const parsed = parseGitHttpPath(url.pathname);
  if (!parsed || parsed.endpoint !== "git-receive-pack") {
    throw new FailClosed(404, "not_found", "invalid git-receive-pack path");
  }
  const effective = resolveGitCaller(req, ctx, deps);
  authorizeGitOperation(effective, parsed.repo, "git-receive-pack");

  const body = await readBoundedBody(req, MAX_GIT_HTTP_BODY_BYTES);
  const { commands } = parseReceivePackCommands(body);
  if (commands.length === 0) {
    throw new FailClosed(400, "invalid_args", "git-receive-pack body contains no ref update commands");
  }
  for (const cmd of commands) {
    try {
      validatePushRef(cmd.ref);
    } catch (err) {
      const msg = err instanceof Error ? err.message : "disallowed ref";
      throw new FailClosed(403, "forbidden_ref", msg);
    }
  }

  const gh = deps.githubMcp;
  if (!gh || !gh.proxyGitSmartHttp) {
    throw new FailClosed(503, "github_not_configured", "GitHub Smart HTTP proxy is not configured");
  }
  const result = await gh.proxyGitSmartHttp(parsed.repo, {
    service: "git-receive-pack",
    endpoint: "git-receive-pack",
    method: "POST",
    body,
    contentType: req.headers.get("content-type") ?? "application/x-git-receive-pack-request",
    accept: req.headers.get("accept") ?? "application/x-git-receive-pack-result",
  });
  return new Response(result.body as unknown as BodyInit, {
    status: result.status,
    headers: {
      "content-type": result.contentType,
      "cache-control": "no-cache",
    },
  });
}

export const routes: RouteDef[] = [
  {
    method: "GET",
    path: "/v1/git/:owner/:repo/info/refs",
    door: "mcp-tools",
    match: (pathname) => {
      const m = pathname.match(GIT_HTTP_PATH);
      return Boolean(m && m[3] === "info/refs");
    },
    handler: handleInfoRefs,
  },
  {
    method: "POST",
    path: "/v1/git/:owner/:repo/git-upload-pack",
    door: "mcp-tools",
    match: (pathname) => {
      const m = pathname.match(GIT_HTTP_PATH);
      return Boolean(m && m[3] === "git-upload-pack");
    },
    handler: handleUploadPack,
  },
  {
    method: "POST",
    path: "/v1/git/:owner/:repo/git-receive-pack",
    door: "mcp-tools",
    match: (pathname) => {
      const m = pathname.match(GIT_HTTP_PATH);
      return Boolean(m && m[3] === "git-receive-pack");
    },
    handler: handleReceivePack,
  },
];
