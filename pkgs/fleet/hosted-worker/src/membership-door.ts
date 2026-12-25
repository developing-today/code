// The KV tenancy operator door (#19904): authenticated kv-admin writes
// append-only membership and namespace-owner audit events to TENANCY_D1.

import type { AuthDeps, CallerContext } from "./auth.ts";
import { readBodyText } from "./body.ts";
import { FailClosed } from "./errors.ts";
import { MembershipMutationError, type MembershipAuditEvent, type NamespaceOwnershipAuditEvent } from "./membership.ts";
import { BINDING_ID_RE, normalizeGroupId } from "./tenancy.ts";
import { isKvAdmin } from "./kv-door.ts";

type JsonRecord = Record<string, unknown>;

function record(value: unknown): value is JsonRecord {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

async function jsonBody(req: Request): Promise<JsonRecord> {
  let value: unknown;
  try {
    value = JSON.parse(await readBodyText(req));
  } catch (error) {
    if (error instanceof FailClosed) throw error;
    throw new FailClosed(400, "kv_membership_malformed", "the body is not JSON");
  }
  if (!record(value)) throw new FailClosed(400, "kv_membership_malformed", "the body must be an object");
  return value;
}

function exactKeys(body: JsonRecord, keys: string[]): void {
  if (Object.keys(body).some((key) => !keys.includes(key))) {
    throw new FailClosed(400, "kv_membership_malformed", "the body has an unknown field");
  }
}

function requiredText(body: JsonRecord, key: string, max = 128): string {
  const value = body[key];
  if (typeof value !== "string" || value.length === 0 || value.length > max) {
    throw new FailClosed(
      400,
      "kv_membership_malformed",
      `${key} must be a non-empty string of at most ${max} characters`,
    );
  }
  return value;
}

function expectedRevision(body: JsonRecord): number {
  const value = body.expected_revision;
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new FailClosed(400, "kv_membership_malformed", "expected_revision must be a non-negative safe integer");
  }
  return value as number;
}

function admin(ctx: CallerContext): void {
  if (!isKvAdmin(ctx)) throw new FailClosed(403, "kv_admin_required", "the kv-admin role is required");
}

function authority(deps: AuthDeps) {
  if (!deps.kvTenancyAuthority) {
    throw new FailClosed(503, "kv_membership_unavailable", "authoritative tenancy membership is not configured");
  }
  return deps.kvTenancyAuthority;
}

function eventTime(deps: AuthDeps): string {
  return new Date(deps.now?.() ?? Date.now()).toISOString();
}

function mutationFailure(error: unknown): never {
  if (error instanceof MembershipMutationError) {
    if (error.code === "invalid_event") throw new FailClosed(400, "kv_membership_malformed", error.message);
    throw new FailClosed(
      409,
      error.code === "stale_revision" ? "kv_membership_stale" : "kv_membership_conflict",
      error.message,
    );
  }
  throw new FailClosed(503, "kv_membership_unavailable", "authoritative tenancy membership is unavailable");
}

export async function handleMembershipMutation(req: Request, ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = authority(deps);
  admin(ctx);
  const body = await jsonBody(req);
  exactKeys(body, ["operation", "mutation_id", "binding_id", "group_id", "expected_revision"]);
  const operation = body.operation;
  if (operation !== "add" && operation !== "remove") {
    throw new FailClosed(400, "kv_membership_malformed", "operation must be add or remove");
  }
  const subjectBindingId = requiredText(body, "binding_id", 32);
  if (!BINDING_ID_RE.test(subjectBindingId)) {
    throw new FailClosed(400, "kv_membership_malformed", "binding_id is not a minted binding id");
  }
  let groupId: string;
  try {
    groupId = normalizeGroupId(requiredText(body, "group_id"));
  } catch {
    throw new FailClosed(400, "kv_membership_malformed", "group_id is not a normalized group id");
  }
  const expected = expectedRevision(body);
  const event: MembershipAuditEvent = {
    mutationId: requiredText(body, "mutation_id"),
    actorBindingId: ctx.bindingId,
    subjectBindingId,
    groupId,
    operation,
    revision: expected + 1,
    recordedAt: eventTime(deps),
  };
  let saved: MembershipAuditEvent;
  try {
    saved = await store.appendMembership(event, expected);
  } catch (error) {
    mutationFailure(error);
  }
  return Response.json(
    {
      mutation_id: saved.mutationId,
      actor_binding_id: saved.actorBindingId,
      binding_id: saved.subjectBindingId,
      group_id: saved.groupId,
      operation: saved.operation,
      revision: saved.revision,
      recorded_at: saved.recordedAt,
    },
    { status: 200 },
  );
}

export async function handleNamespaceOwnershipMutation(
  req: Request,
  ctx: CallerContext,
  deps: AuthDeps,
): Promise<Response> {
  const store = authority(deps);
  admin(ctx);
  const body = await jsonBody(req);
  exactKeys(body, ["operation", "mutation_id", "registry", "namespace", "owner_binding_id", "expected_revision"]);
  const operation = body.operation;
  if (operation !== "assign" && operation !== "revoke") {
    throw new FailClosed(400, "kv_membership_malformed", "operation must be assign or revoke");
  }
  const ownerBindingId = requiredText(body, "owner_binding_id", 32);
  if (!BINDING_ID_RE.test(ownerBindingId)) {
    throw new FailClosed(400, "kv_membership_malformed", "owner_binding_id is not a minted binding id");
  }
  const expected = expectedRevision(body);
  const event: NamespaceOwnershipAuditEvent = {
    mutationId: requiredText(body, "mutation_id"),
    actorBindingId: ctx.bindingId,
    registry: requiredText(body, "registry"),
    namespace: requiredText(body, "namespace"),
    ownerBindingId,
    operation,
    revision: expected + 1,
    recordedAt: eventTime(deps),
  };
  let saved: NamespaceOwnershipAuditEvent;
  try {
    saved = await store.appendNamespaceOwnership(event, expected);
  } catch (error) {
    mutationFailure(error);
  }
  return Response.json(
    {
      mutation_id: saved.mutationId,
      actor_binding_id: saved.actorBindingId,
      registry: saved.registry,
      namespace: saved.namespace,
      owner_binding_id: saved.ownerBindingId,
      operation: saved.operation,
      revision: saved.revision,
      recorded_at: saved.recordedAt,
    },
    { status: 200 },
  );
}
