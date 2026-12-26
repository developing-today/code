// Trusted login-service write path for a first hosted account and binding (#15480).

import { FailClosed } from "./routing.ts";
import { TenancyRegistry, type TenancyDatabase } from "./tenancy-registry.ts";

const PATH = "/v1/internal/tenancy/initial-binding";
const PREFIX = "/v1/internal/tenancy/";
const ACCOUNT_READ_PATH = "/v1/internal/tenancy/account";
const BINDING_READ_PATH = "/v1/internal/tenancy/binding";
const MAX_BODY_BYTES = 4096;
const ACCOUNT_KEYS = ["account_id", "sub", "email_contact", "created_at", "tier"];
const BINDING_KEYS = ["binding_id", "account_id", "iroh_id", "bound_at"];

export interface InitialBindingRouteEnv {
  TENANCY_DB?: TenancyDatabase;
  /** Shared only with the login service after it verifies provider identity and ID-key proof. */
  TENANCY_REGISTRY_WRITE_TOKEN?: string;
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function enabled(
  env: InitialBindingRouteEnv,
): env is InitialBindingRouteEnv & { TENANCY_REGISTRY_WRITE_TOKEN: string } {
  return typeof env.TENANCY_REGISTRY_WRITE_TOKEN === "string" && /^\S{1,4096}$/.test(env.TENANCY_REGISTRY_WRITE_TOKEN);
}

async function sameToken(candidate: string, configured: string): Promise<boolean> {
  const encoder = new TextEncoder();
  const [left, right] = await Promise.all([
    crypto.subtle.digest("SHA-256", encoder.encode(candidate)),
    crypto.subtle.digest("SHA-256", encoder.encode(configured)),
  ]);
  const a = new Uint8Array(left);
  const b = new Uint8Array(right);
  let difference = 0;
  for (let i = 0; i < a.length; i++) difference |= a[i]! ^ b[i]!;
  return difference === 0;
}

async function bodyObject(req: Request): Promise<Record<string, unknown>> {
  const declared = req.headers.get("content-length");
  if (declared !== null && (!/^\d+$/.test(declared) || Number(declared) > MAX_BODY_BYTES)) {
    throw new FailClosed(413, "body_too_large", "initial-binding body exceeds 4096 bytes");
  }
  const reader = req.body?.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  if (reader) {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > MAX_BODY_BYTES) {
        await reader.cancel();
        throw new FailClosed(413, "body_too_large", "initial-binding body exceeds 4096 bytes");
      }
      chunks.push(value);
    }
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  let value: unknown;
  try {
    value = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch {
    throw new FailClosed(400, "invalid_body", "initial-binding body must be JSON");
  }
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new FailClosed(400, "invalid_body", "initial-binding body must be an object");
  }
  return value as Record<string, unknown>;
}

function exactKeys(value: Record<string, unknown>, keys: string[], label: string): void {
  if (Object.keys(value).some((key) => !keys.includes(key)) || keys.some((key) => !(key in value))) {
    throw new FailClosed(400, "invalid_initial_binding", `${label} must contain exactly: ${keys.join(", ")}`);
  }
}

function initialRecords(body: Record<string, unknown>) {
  exactKeys(body, ["account", "binding"], "request body");
  if (
    body.account === null ||
    typeof body.account !== "object" ||
    Array.isArray(body.account) ||
    body.binding === null ||
    typeof body.binding !== "object" ||
    Array.isArray(body.binding)
  ) {
    throw new FailClosed(400, "invalid_initial_binding", "account and binding must be objects");
  }
  const account = body.account as Record<string, unknown>;
  const binding = body.binding as Record<string, unknown>;
  exactKeys(account, ACCOUNT_KEYS, "account");
  exactKeys(binding, BINDING_KEYS, "binding");
  if (
    ACCOUNT_KEYS.some((key) => key !== "email_contact" && typeof account[key] !== "string") ||
    (account.email_contact !== null && typeof account.email_contact !== "string") ||
    BINDING_KEYS.some((key) => typeof binding[key] !== "string")
  ) {
    throw new FailClosed(400, "invalid_initial_binding", "account and binding fields have invalid types");
  }
  if (account.account_id !== binding.account_id) {
    throw new FailClosed(400, "account_binding_mismatch", "account and binding must name the same account id");
  }
  if (typeof binding.iroh_id !== "string" || !/^[0-9a-f]{64}$/.test(binding.iroh_id)) {
    throw new FailClosed(400, "invalid_initial_binding", "iroh_id must be a 64-character lowercase Ed25519 key");
  }
  return {
    account: {
      accountId: account.account_id as string,
      sub: account.sub as string,
      emailContact: account.email_contact as string | null,
      createdAt: account.created_at as string,
      tier: account.tier as string,
    },
    binding: {
      bindingId: binding.binding_id as string,
      accountId: binding.account_id as string,
      irohId: binding.iroh_id as string,
      boundAt: binding.bound_at as string,
    },
  };
}

/** Handle the first account/binding write after the trusted login service verifies the ceremony. */
export async function handleInitialBindingRequest(req: Request, env: InitialBindingRouteEnv): Promise<Response> {
  try {
    const url = new URL(req.url);
    if (!url.pathname.startsWith(PREFIX)) return json({ error: "not_found" }, 404);
    if (url.pathname === ACCOUNT_READ_PATH || url.pathname === BINDING_READ_PATH) {
      if (req.method !== "GET") throw new FailClosed(405, "method_not_allowed", "registry read route requires GET");
      if (!enabled(env))
        throw new FailClosed(503, "registry_read_unconfigured", "trusted registry read token is required");
      const match = /^Bearer (\S{1,4096})$/.exec(req.headers.get("authorization") ?? "");
      if (!match || !(await sameToken(match[1]!, env.TENANCY_REGISTRY_WRITE_TOKEN))) {
        throw new FailClosed(401, "registry_read_auth_required", "valid registry authorization is required");
      }
      const registry = new TenancyRegistry(env.TENANCY_DB);
      if (url.pathname === ACCOUNT_READ_PATH) {
        const sub = url.searchParams.get("sub");
        // A blank subject names no provider identity: refuse it before
        // the registry is read.
        if (sub === null || sub.trim() === "") {
          throw new FailClosed(400, "invalid_account_subject", "provider subject is required");
        }
        const account = await registry.accountBySubject(sub);
        return account ? json({ result: "found", ...account }) : json({ result: "missing" });
      }
      const bindingId = url.searchParams.get("binding_id");
      if (bindingId === null || bindingId.trim() === "") {
        throw new FailClosed(400, "invalid_binding_record", "binding id is required");
      }
      const binding = await registry.bindingDetails(bindingId);
      return binding ? json({ result: "found", ...binding }) : json({ result: "missing" });
    }
    if (url.pathname !== PATH) throw new FailClosed(404, "not_found", "no such tenancy registry route");
    if (req.method !== "POST") throw new FailClosed(405, "method_not_allowed", "initial-binding route requires POST");
    if ((req.headers.get("content-type") ?? "").split(";")[0]?.trim().toLowerCase() !== "application/json") {
      throw new FailClosed(415, "content_type_required", "initial-binding route requires application/json");
    }
    if (!enabled(env)) {
      throw new FailClosed(503, "registry_write_unconfigured", "trusted login-service write token is required");
    }
    const match = /^Bearer (\S{1,4096})$/.exec(req.headers.get("authorization") ?? "");
    if (!match || !(await sameToken(match[1]!, env.TENANCY_REGISTRY_WRITE_TOKEN))) {
      throw new FailClosed(401, "registry_write_auth_required", "valid login-service authorization is required");
    }
    const { account, binding } = initialRecords(await bodyObject(req));
    const registry = new TenancyRegistry(env.TENANCY_DB);
    const storedAccount = await registry.createOrGetAccount(account);
    const storedBinding = await registry.createInitialBinding(binding);
    return json({
      result: "registered",
      account_id: storedAccount.accountId,
      sub: storedAccount.sub,
      binding_id: storedBinding.bindingId,
      iroh_id: binding.irohId,
      binding_status: storedBinding.bindingStatus,
    });
  } catch (error) {
    if (error instanceof FailClosed) return json({ error: error.code, message: error.message }, error.status);
    throw error;
  }
}
