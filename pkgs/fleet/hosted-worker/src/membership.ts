// Authoritative-source seam for KV group membership (#19904, completing
// the production wiring started for #19892 / PR #19903).
//
// #19903 landed the read contract: `TenancyDirectory.lookupGroupMembership`
// keyed by canonical bindingId + normalized groupId, with fixture records
// for tests, and the KV door refusing `grants.upsert` until an
// authoritative source is configured. This module is the write side of
// that contract:
//
//   * `AppendOnlyMembershipLog` — an append-only event log is the source
//     of truth. Every mutation is an audit event naming the actor
//     binding, the subject binding, the normalized group, the operation,
//     a unique mutation id, the resulting revision, and a UTC time.
//     Replays of the same mutation id with the same payload are
//     idempotent; the same id with a different payload is a typed
//     conflict. Revisions are monotonic per (group, subject): a stale
//     revision is refused, never applied. The log derives the current
//     membership record from its events, so a removal is simply the
//     latest event — no older active record can restore membership.
//   * `NamespaceOwnershipDirectory` — the explicit namespace-ownership
//     source grant admission consults. The fixture implementation is a
//     test/local seam only; production stays unconfigured (and therefore
//     refused) until an authoritative backend is wired behind the same
//     interface.
//   * `evaluateGrantAdmission` — the pure admission decision the door
//     will make before any `kv_grants` write: the caller must be an
//     active principal, must hold `kv-admin` independently of
//     membership, must be a current member of the group, and the
//     namespace must have a recorded owner. Every failure is a typed
//     refusal and no grant is written on a refusal — this function
//     performs no writes at all.
//
// Nothing here enables production admission by itself: the door keeps
// refusing `grants.upsert` until an operator configures an authoritative
// backend behind these interfaces (#19904, final provisioning step).

import {
  BINDING_ID_RE,
  MembershipLookupError,
  normalizeGroupId,
  type GroupMembershipRecord,
  type TenancyDirectory,
} from "./tenancy.ts";

export type MembershipOperation = "add" | "remove";

/** One append-only audit event. `revision` is the membership revision
 * the event produces for its (groupId, subjectBindingId) pair. */
export interface MembershipAuditEvent {
  mutationId: string;
  actorBindingId: string;
  subjectBindingId: string;
  groupId: string;
  operation: MembershipOperation;
  revision: number;
  recordedAt: string;
}

export type MembershipMutationErrorCode = "conflict" | "stale_revision" | "invalid_event";

export class MembershipMutationError extends Error {
  constructor(
    readonly code: MembershipMutationErrorCode,
    message: string,
  ) {
    super(message);
    this.name = "MembershipMutationError";
  }
}

function checkedBinding(raw: string, where: string): string {
  if (!BINDING_ID_RE.test(raw)) {
    throw new MembershipMutationError("invalid_event", `membership event: ${where} is not a minted binding id`);
  }
  return raw;
}

function normalizeEventGroupId(raw: string): string {
  try {
    return normalizeGroupId(raw);
  } catch {
    throw new MembershipMutationError("invalid_event", "membership event: group_id is not a normalized group id");
  }
}

function checkedEvent(event: MembershipAuditEvent): MembershipAuditEvent {
  if (typeof event.mutationId !== "string" || event.mutationId.length === 0) {
    throw new MembershipMutationError("invalid_event", "membership event: mutation_id is required");
  }
  if (event.operation !== "add" && event.operation !== "remove") {
    throw new MembershipMutationError("invalid_event", "membership event: operation must be add or remove");
  }
  if (!Number.isSafeInteger(event.revision) || event.revision < 1) {
    throw new MembershipMutationError("invalid_event", "membership event: revision must be a positive safe integer");
  }
  if (!Number.isFinite(Date.parse(event.recordedAt)) || !event.recordedAt.endsWith("Z")) {
    throw new MembershipMutationError("invalid_event", "membership event: recorded_at must be a UTC timestamp");
  }
  return {
    mutationId: event.mutationId,
    actorBindingId: checkedBinding(event.actorBindingId, "actor binding_id"),
    subjectBindingId: checkedBinding(event.subjectBindingId, "subject binding_id"),
    groupId: normalizeEventGroupId(event.groupId),
    operation: event.operation,
    revision: event.revision,
    recordedAt: event.recordedAt,
  };
}

function sameEvent(a: MembershipAuditEvent, b: MembershipAuditEvent): boolean {
  return (
    a.actorBindingId === b.actorBindingId &&
    a.subjectBindingId === b.subjectBindingId &&
    a.groupId === b.groupId &&
    a.operation === b.operation &&
    a.revision === b.revision &&
    a.recordedAt === b.recordedAt
  );
}

/** Append-only membership source. Implements the membership half of the
 * tenancy read contract by deriving current state from its audit events;
 * pair it with a subject/token directory (e.g. in a composite) for the
 * full `TenancyDirectory` shape. */
export class AppendOnlyMembershipLog {
  private readonly events: MembershipAuditEvent[] = [];
  private readonly byMutationId = new Map<string, MembershipAuditEvent>();
  private readonly current = new Map<string, GroupMembershipRecord>();

  constructor(events: readonly MembershipAuditEvent[] = []) {
    for (const event of events) this.append(event);
  }

  /** Append one audit event. Returns the stored event: an exact replay
   * returns the original without appending a duplicate. Throws
   * `MembershipMutationError` on a conflicting mutation id, a stale
   * revision, or a malformed event — the log is unchanged on a throw. */
  append(rawEvent: MembershipAuditEvent): MembershipAuditEvent {
    const event = checkedEvent(rawEvent);
    const prior = this.byMutationId.get(event.mutationId);
    if (prior !== undefined) {
      if (sameEvent(prior, event)) return prior;
      throw new MembershipMutationError(
        "conflict",
        `membership event: mutation_id ${event.mutationId} already recorded with a different payload`,
      );
    }
    const key = `${event.groupId}\n${event.subjectBindingId}`;
    const existing = this.current.get(key);
    if (existing !== undefined && event.revision <= existing.revision) {
      throw new MembershipMutationError(
        "stale_revision",
        `membership event: revision ${event.revision} does not advance current revision ${existing.revision}`,
      );
    }
    this.events.push(event);
    this.byMutationId.set(event.mutationId, event);
    this.current.set(key, {
      bindingId: event.subjectBindingId,
      groupId: event.groupId,
      active: event.operation === "add",
      revision: event.revision,
      recordedAt: event.recordedAt,
    });
    return event;
  }

  /** The audit trail, in append order. Callers get copies. */
  auditEvents(): MembershipAuditEvent[] {
    return this.events.map((event) => ({ ...event }));
  }

  async lookupGroupMembership(bindingId: string, groupId: string): Promise<GroupMembershipRecord | null> {
    if (!BINDING_ID_RE.test(bindingId)) {
      throw new MembershipLookupError("unavailable", "membership lookup: binding_id is not a minted binding id");
    }
    const normalized = normalizeGroupId(groupId);
    const record = this.current.get(`${normalized}\n${bindingId}`);
    return record === undefined ? null : { ...record };
  }
}

/** A namespace's recorded owner: the canonical bindingId that owns the
 * namespace in the given registry. Ownership is never derived from a
 * caller-supplied name or label. */
export interface NamespaceOwnershipRecord {
  registry: string;
  namespace: string;
  ownerBindingId: string;
  active: boolean;
  revision: number;
}

export interface NamespaceOwnershipDirectory {
  lookupNamespaceOwner(registry: string, namespace: string): Promise<NamespaceOwnershipRecord | null>;
}

/** Audited owner changes use the same append-only/revision contract as
 * membership. A revoke retains the prior owner in the record for audit. */
export interface NamespaceOwnershipAuditEvent {
  mutationId: string;
  actorBindingId: string;
  registry: string;
  namespace: string;
  ownerBindingId: string;
  operation: "assign" | "revoke";
  revision: number;
  recordedAt: string;
}

/** Production authority required by grant admission and group-door reads.
 * Fixtures deliberately do not implement this interface. */
export interface KvTenancyAuthority extends NamespaceOwnershipDirectory {
  lookupGroupMembership(bindingId: string, groupId: string): Promise<GroupMembershipRecord | null>;
  appendMembership(event: MembershipAuditEvent, expectedRevision: number): Promise<MembershipAuditEvent>;
  appendNamespaceOwnership(
    event: NamespaceOwnershipAuditEvent,
    expectedRevision: number,
  ): Promise<NamespaceOwnershipAuditEvent>;
}

export interface FixtureNamespaceOwnership {
  registry: string;
  namespace: string;
  owner_binding_id: string;
  active: boolean;
  revision: number;
}

/** Fixture ownership directory — tests and local development only, the
 * same standing as the tenancy fixtures: it is not an authoritative
 * production source and must never enable grant admission. */
export class FixtureNamespaceOwnershipDirectory implements NamespaceOwnershipDirectory {
  private readonly records = new Map<string, NamespaceOwnershipRecord>();

  constructor(fixture: readonly FixtureNamespaceOwnership[] = []) {
    for (const record of fixture) {
      if (!BINDING_ID_RE.test(record.owner_binding_id)) {
        throw new Error("namespace ownership fixture: owner binding_id is not a minted binding id");
      }
      if (!Number.isSafeInteger(record.revision) || record.revision < 1) {
        throw new Error("namespace ownership fixture: revision must be a positive safe integer");
      }
      this.records.set(`${record.registry}\n${record.namespace}`, {
        registry: record.registry,
        namespace: record.namespace,
        ownerBindingId: record.owner_binding_id,
        active: record.active === true,
        revision: record.revision,
      });
    }
  }

  async lookupNamespaceOwner(registry: string, namespace: string): Promise<NamespaceOwnershipRecord | null> {
    const record = this.records.get(`${registry}\n${namespace}`);
    return record === undefined ? null : { ...record };
  }
}

export type GrantAdmissionRefusalCode =
  | "principal_inactive"
  | "kv_admin_required"
  | "membership_unavailable"
  | "membership_absent"
  | "membership_inactive"
  | "namespace_owner_unknown"
  | "namespace_owner_inactive"
  | "namespace_owner_mismatch";

export type GrantAdmissionDecision =
  | {
      admitted: true;
      membership: GroupMembershipRecord;
      ownership: NamespaceOwnershipRecord;
    }
  | { admitted: false; code: GrantAdmissionRefusalCode; message: string };

export interface GrantAdmissionRequest {
  /** The authenticated caller's canonical bindingId. */
  callerBindingId: string;
  /** Whether the caller's tenancy subject record is active. */
  callerActive: boolean;
  /** Whether the caller holds the kv-admin role — checked independently
   * of membership; membership alone never satisfies this. */
  callerIsKvAdmin: boolean;
  groupId: string;
  registry: string;
  namespace: string;
}

/** The admission decision made before any grant row is written. Pure:
 * reads current membership and namespace ownership through the given
 * directories and writes nothing, on either outcome. */
export async function evaluateGrantAdmission(
  tenancy: Pick<TenancyDirectory, "lookupGroupMembership">,
  ownership: NamespaceOwnershipDirectory,
  request: GrantAdmissionRequest,
): Promise<GrantAdmissionDecision> {
  if (!request.callerActive) {
    return {
      admitted: false,
      code: "principal_inactive",
      message: "grant admission: the caller's tenancy record is not active",
    };
  }
  if (!request.callerIsKvAdmin) {
    return {
      admitted: false,
      code: "kv_admin_required",
      message: "grant admission: the kv-admin role is required",
    };
  }
  let membership: GroupMembershipRecord | null;
  try {
    membership = await tenancy.lookupGroupMembership(request.callerBindingId, request.groupId);
  } catch (error) {
    if (error instanceof MembershipLookupError) {
      return {
        admitted: false,
        code: "membership_unavailable",
        message: `grant admission: membership lookup failed closed (${error.code})`,
      };
    }
    throw error;
  }
  if (membership === null) {
    return {
      admitted: false,
      code: "membership_absent",
      message: "grant admission: no membership record for the caller in this group",
    };
  }
  if (!membership.active) {
    return {
      admitted: false,
      code: "membership_inactive",
      message: "grant admission: the caller's membership is not active",
    };
  }
  let ownershipRecord: NamespaceOwnershipRecord | null;
  try {
    ownershipRecord = await ownership.lookupNamespaceOwner(request.registry, request.namespace);
  } catch (error) {
    if (error instanceof MembershipLookupError) {
      return {
        admitted: false,
        code: "membership_unavailable",
        message: `grant admission: namespace ownership lookup failed closed (${error.code})`,
      };
    }
    throw error;
  }
  if (ownershipRecord === null) {
    return {
      admitted: false,
      code: "namespace_owner_unknown",
      message: "grant admission: the namespace has no recorded owner",
    };
  }
  if (!ownershipRecord.active) {
    return {
      admitted: false,
      code: "namespace_owner_inactive",
      message: "grant admission: the namespace ownership record is not active",
    };
  }
  if (ownershipRecord.ownerBindingId !== request.callerBindingId) {
    return {
      admitted: false,
      code: "namespace_owner_mismatch",
      message: "grant admission: the caller does not own the namespace",
    };
  }
  return { admitted: true, membership, ownership: ownershipRecord };
}
