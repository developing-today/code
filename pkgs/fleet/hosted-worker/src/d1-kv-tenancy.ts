// The dedicated TENANCY_D1 store for KV membership and namespace ownership
// (#19904). Reads always consult the latest event; mutations use one guarded
// INSERT so the revision check and append are atomic in SQLite/D1.

import { D1DatabaseClient, type D1DatabaseLike } from "./d1-queue-store.ts";
import { MembershipLookupError, normalizeGroupId, BINDING_ID_RE, type GroupMembershipRecord } from "./tenancy.ts";
import {
  MembershipMutationError,
  type KvTenancyAuthority,
  type MembershipAuditEvent,
  type NamespaceOwnershipAuditEvent,
  type NamespaceOwnershipRecord,
} from "./membership.ts";

const MEMBERSHIP_DDL = [
  "CREATE TABLE IF NOT EXISTS kv_membership_events (" +
    "seq INTEGER PRIMARY KEY AUTOINCREMENT, " +
    "mutation_id TEXT NOT NULL UNIQUE, actor_binding_id TEXT NOT NULL, " +
    "subject_binding_id TEXT NOT NULL, group_id TEXT NOT NULL, operation TEXT NOT NULL " +
    "CHECK (operation IN ('add', 'remove')), revision INTEGER NOT NULL CHECK (revision >= 1), " +
    "recorded_at TEXT NOT NULL, UNIQUE (group_id, subject_binding_id, revision))",
  "CREATE INDEX IF NOT EXISTS kv_membership_current " +
    "ON kv_membership_events (group_id, subject_binding_id, revision DESC)",
];

const OWNERSHIP_DDL = [
  "CREATE TABLE IF NOT EXISTS kv_namespace_ownership_events (" +
    "seq INTEGER PRIMARY KEY AUTOINCREMENT, " +
    "mutation_id TEXT NOT NULL UNIQUE, actor_binding_id TEXT NOT NULL, " +
    "registry TEXT NOT NULL, namespace TEXT NOT NULL, owner_binding_id TEXT NOT NULL, " +
    "operation TEXT NOT NULL CHECK (operation IN ('assign', 'revoke')), " +
    "revision INTEGER NOT NULL CHECK (revision >= 1), recorded_at TEXT NOT NULL, " +
    "UNIQUE (registry, namespace, revision))",
  "CREATE INDEX IF NOT EXISTS kv_namespace_owner_current " +
    "ON kv_namespace_ownership_events (registry, namespace, revision DESC)",
];

function stringColumn(row: Record<string, unknown>, name: string): string {
  const value = row[name];
  if (typeof value !== "string") throw new Error(`TENANCY_D1: ${name} is not text`);
  return value;
}

function numberColumn(row: Record<string, unknown>, name: string): number {
  const value = row[name];
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw new Error(`TENANCY_D1: ${name} is not an integer`);
  }
  return value;
}

function checkedMutation(event: MembershipAuditEvent): MembershipAuditEvent {
  if (!event.mutationId || event.mutationId.length > 128) {
    throw new MembershipMutationError(
      "invalid_event",
      "membership event: mutation_id must contain 1 to 128 characters",
    );
  }
  if (!BINDING_ID_RE.test(event.actorBindingId) || !BINDING_ID_RE.test(event.subjectBindingId)) {
    throw new MembershipMutationError(
      "invalid_event",
      "membership event: actor and subject must be minted binding ids",
    );
  }
  let groupId: string;
  try {
    groupId = normalizeGroupId(event.groupId);
  } catch {
    throw new MembershipMutationError("invalid_event", "membership event: group_id is not normalized");
  }
  if (event.operation !== "add" && event.operation !== "remove") {
    throw new MembershipMutationError("invalid_event", "membership event: operation must be add or remove");
  }
  if (!Number.isSafeInteger(event.revision) || event.revision < 1) {
    throw new MembershipMutationError("invalid_event", "membership event: revision must be a positive safe integer");
  }
  if (!Number.isFinite(Date.parse(event.recordedAt)) || !event.recordedAt.endsWith("Z")) {
    throw new MembershipMutationError("invalid_event", "membership event: recorded_at must be UTC");
  }
  return { ...event, groupId };
}

function checkedOwnership(event: NamespaceOwnershipAuditEvent): NamespaceOwnershipAuditEvent {
  if (!event.mutationId || event.mutationId.length > 128) {
    throw new MembershipMutationError(
      "invalid_event",
      "namespace ownership event: mutation_id must contain 1 to 128 characters",
    );
  }
  if (!BINDING_ID_RE.test(event.actorBindingId) || !BINDING_ID_RE.test(event.ownerBindingId)) {
    throw new MembershipMutationError(
      "invalid_event",
      "namespace ownership event: actor and owner must be minted binding ids",
    );
  }
  if (!event.registry || event.registry.length > 128 || !event.namespace || event.namespace.length > 128) {
    throw new MembershipMutationError(
      "invalid_event",
      "namespace ownership event: registry and namespace are required",
    );
  }
  if (event.operation !== "assign" && event.operation !== "revoke") {
    throw new MembershipMutationError("invalid_event", "namespace ownership event: operation must be assign or revoke");
  }
  if (!Number.isSafeInteger(event.revision) || event.revision < 1) {
    throw new MembershipMutationError(
      "invalid_event",
      "namespace ownership event: revision must be a positive safe integer",
    );
  }
  if (!Number.isFinite(Date.parse(event.recordedAt)) || !event.recordedAt.endsWith("Z")) {
    throw new MembershipMutationError("invalid_event", "namespace ownership event: recorded_at must be UTC");
  }
  return { ...event };
}

function sameMembershipPayload(a: MembershipAuditEvent, b: MembershipAuditEvent): boolean {
  return (
    a.actorBindingId === b.actorBindingId &&
    a.subjectBindingId === b.subjectBindingId &&
    a.groupId === b.groupId &&
    a.operation === b.operation &&
    a.revision === b.revision
  );
}

function sameOwnershipPayload(a: NamespaceOwnershipAuditEvent, b: NamespaceOwnershipAuditEvent): boolean {
  return (
    a.actorBindingId === b.actorBindingId &&
    a.registry === b.registry &&
    a.namespace === b.namespace &&
    a.ownerBindingId === b.ownerBindingId &&
    a.operation === b.operation &&
    a.revision === b.revision
  );
}

function readMembership(row: Record<string, unknown>): MembershipAuditEvent {
  return {
    mutationId: stringColumn(row, "mutation_id"),
    actorBindingId: stringColumn(row, "actor_binding_id"),
    subjectBindingId: stringColumn(row, "subject_binding_id"),
    groupId: stringColumn(row, "group_id"),
    operation: stringColumn(row, "operation") as MembershipAuditEvent["operation"],
    revision: numberColumn(row, "revision"),
    recordedAt: stringColumn(row, "recorded_at"),
  };
}

function readOwnership(row: Record<string, unknown>): NamespaceOwnershipAuditEvent {
  return {
    mutationId: stringColumn(row, "mutation_id"),
    actorBindingId: stringColumn(row, "actor_binding_id"),
    registry: stringColumn(row, "registry"),
    namespace: stringColumn(row, "namespace"),
    ownerBindingId: stringColumn(row, "owner_binding_id"),
    operation: stringColumn(row, "operation") as NamespaceOwnershipAuditEvent["operation"],
    revision: numberColumn(row, "revision"),
    recordedAt: stringColumn(row, "recorded_at"),
  };
}

/** Append-only membership and namespace-owner authority over a dedicated
 * D1 database. No in-memory fallback is used when this binding is absent. */
export class D1KvTenancyStore implements KvTenancyAuthority {
  private readonly client: D1DatabaseClient;
  private schemaReady: Promise<void> | null = null;

  constructor(db: D1DatabaseLike) {
    this.client = new D1DatabaseClient(db);
  }

  private ready(): Promise<void> {
    if (!this.schemaReady) {
      this.schemaReady = (async () => {
        for (const sql of [...MEMBERSHIP_DDL, ...OWNERSHIP_DDL]) {
          await this.client.execute({ sql, args: [] });
        }
      })();
      this.schemaReady.catch(() => {
        this.schemaReady = null;
      });
    }
    return this.schemaReady;
  }

  async lookupGroupMembership(bindingId: string, groupId: string): Promise<GroupMembershipRecord | null> {
    if (!BINDING_ID_RE.test(bindingId)) {
      throw new MembershipLookupError("unavailable", "membership lookup: binding_id is not a minted binding id");
    }
    let normalized: string;
    try {
      normalized = normalizeGroupId(groupId);
    } catch {
      throw new MembershipLookupError("unavailable", "membership lookup: group_id is malformed");
    }
    try {
      await this.ready();
      const { rows } = await this.client.execute({
        sql:
          "SELECT subject_binding_id, group_id, operation, revision, recorded_at " +
          "FROM kv_membership_events WHERE subject_binding_id = ? AND group_id = ? " +
          "ORDER BY revision DESC LIMIT 2",
        args: [bindingId, normalized],
      });
      if (rows.length === 0) return null;
      const latest = rows[0]!;
      const revision = numberColumn(latest, "revision");
      if (rows.length > 1 && numberColumn(rows[1]!, "revision") === revision) {
        throw new MembershipLookupError("ambiguous", "membership lookup: latest revision is ambiguous");
      }
      const operation = stringColumn(latest, "operation");
      if (operation !== "add" && operation !== "remove") {
        throw new MembershipLookupError("ambiguous", "membership lookup: latest event has an invalid operation");
      }
      return {
        bindingId: stringColumn(latest, "subject_binding_id"),
        groupId: stringColumn(latest, "group_id"),
        active: operation === "add",
        revision,
        recordedAt: stringColumn(latest, "recorded_at"),
      };
    } catch (error) {
      if (error instanceof MembershipLookupError) throw error;
      throw new MembershipLookupError("unavailable", "membership lookup: TENANCY_D1 is unavailable");
    }
  }

  async lookupNamespaceOwner(registry: string, namespace: string): Promise<NamespaceOwnershipRecord | null> {
    try {
      await this.ready();
      const { rows } = await this.client.execute({
        sql:
          "SELECT registry, namespace, owner_binding_id, operation, revision " +
          "FROM kv_namespace_ownership_events WHERE registry = ? AND namespace = ? " +
          "ORDER BY revision DESC LIMIT 2",
        args: [registry, namespace],
      });
      if (rows.length === 0) return null;
      const latest = rows[0]!;
      const revision = numberColumn(latest, "revision");
      if (rows.length > 1 && numberColumn(rows[1]!, "revision") === revision) {
        throw new MembershipLookupError("ambiguous", "namespace ownership lookup: latest revision is ambiguous");
      }
      const operation = stringColumn(latest, "operation");
      if (operation !== "assign" && operation !== "revoke") {
        throw new MembershipLookupError(
          "ambiguous",
          "namespace ownership lookup: latest event has an invalid operation",
        );
      }
      return {
        registry: stringColumn(latest, "registry"),
        namespace: stringColumn(latest, "namespace"),
        ownerBindingId: stringColumn(latest, "owner_binding_id"),
        active: operation === "assign",
        revision,
      };
    } catch (error) {
      if (error instanceof MembershipLookupError) throw error;
      throw new MembershipLookupError("unavailable", "namespace ownership lookup: TENANCY_D1 is unavailable");
    }
  }

  async appendMembership(raw: MembershipAuditEvent, expectedRevision: number): Promise<MembershipAuditEvent> {
    const event = checkedMutation(raw);
    if (!Number.isSafeInteger(expectedRevision) || expectedRevision < 0 || event.revision !== expectedRevision + 1) {
      throw new MembershipMutationError("invalid_event", "membership event: revision must be expected_revision + 1");
    }
    await this.ready();
    const result = await this.client.execute({
      sql:
        "INSERT INTO kv_membership_events " +
        "(mutation_id, actor_binding_id, subject_binding_id, group_id, operation, revision, recorded_at) " +
        "SELECT ?, ?, ?, ?, ?, ?, ? WHERE NOT EXISTS " +
        "(SELECT 1 FROM kv_membership_events WHERE mutation_id = ?) AND ? = " +
        "COALESCE((SELECT MAX(revision) FROM kv_membership_events WHERE group_id = ? AND subject_binding_id = ?), 0)",
      args: [
        event.mutationId,
        event.actorBindingId,
        event.subjectBindingId,
        event.groupId,
        event.operation,
        event.revision,
        event.recordedAt,
        event.mutationId,
        expectedRevision,
        event.groupId,
        event.subjectBindingId,
      ],
    });
    if (result.affectedRowCount === 1) return event;
    const prior = await this.client.execute({
      sql:
        "SELECT mutation_id, actor_binding_id, subject_binding_id, group_id, operation, revision, recorded_at " +
        "FROM kv_membership_events WHERE mutation_id = ?",
      args: [event.mutationId],
    });
    if (prior.rows.length > 0) {
      const stored = readMembership(prior.rows[0]!);
      if (sameMembershipPayload(stored, event)) return stored;
      throw new MembershipMutationError(
        "conflict",
        "membership event: mutation_id was replayed with a different payload",
      );
    }
    const current = await this.client.execute({
      sql: "SELECT COALESCE(MAX(revision), 0) AS revision FROM kv_membership_events WHERE group_id = ? AND subject_binding_id = ?",
      args: [event.groupId, event.subjectBindingId],
    });
    const revision = numberColumn(current.rows[0] ?? {}, "revision");
    if (revision !== expectedRevision) {
      throw new MembershipMutationError(
        "stale_revision",
        `membership event: expected revision ${expectedRevision}, current revision is ${revision}`,
      );
    }
    throw new MembershipMutationError("conflict", "membership event: append did not commit");
  }

  async appendNamespaceOwnership(
    raw: NamespaceOwnershipAuditEvent,
    expectedRevision: number,
  ): Promise<NamespaceOwnershipAuditEvent> {
    const event = checkedOwnership(raw);
    if (!Number.isSafeInteger(expectedRevision) || expectedRevision < 0 || event.revision !== expectedRevision + 1) {
      throw new MembershipMutationError(
        "invalid_event",
        "namespace ownership event: revision must be expected_revision + 1",
      );
    }
    await this.ready();
    const result = await this.client.execute({
      sql:
        "INSERT INTO kv_namespace_ownership_events " +
        "(mutation_id, actor_binding_id, registry, namespace, owner_binding_id, operation, revision, recorded_at) " +
        "SELECT ?, ?, ?, ?, ?, ?, ?, ? WHERE NOT EXISTS " +
        "(SELECT 1 FROM kv_namespace_ownership_events WHERE mutation_id = ?) AND ? = " +
        "COALESCE((SELECT MAX(revision) FROM kv_namespace_ownership_events WHERE registry = ? AND namespace = ?), 0)",
      args: [
        event.mutationId,
        event.actorBindingId,
        event.registry,
        event.namespace,
        event.ownerBindingId,
        event.operation,
        event.revision,
        event.recordedAt,
        event.mutationId,
        expectedRevision,
        event.registry,
        event.namespace,
      ],
    });
    if (result.affectedRowCount === 1) return event;
    const prior = await this.client.execute({
      sql:
        "SELECT mutation_id, actor_binding_id, registry, namespace, owner_binding_id, operation, revision, recorded_at " +
        "FROM kv_namespace_ownership_events WHERE mutation_id = ?",
      args: [event.mutationId],
    });
    if (prior.rows.length > 0) {
      const stored = readOwnership(prior.rows[0]!);
      if (sameOwnershipPayload(stored, event)) return stored;
      throw new MembershipMutationError(
        "conflict",
        "namespace ownership event: mutation_id was replayed with a different payload",
      );
    }
    const current = await this.client.execute({
      sql: "SELECT COALESCE(MAX(revision), 0) AS revision FROM kv_namespace_ownership_events WHERE registry = ? AND namespace = ?",
      args: [event.registry, event.namespace],
    });
    const revision = numberColumn(current.rows[0] ?? {}, "revision");
    if (revision !== expectedRevision) {
      throw new MembershipMutationError(
        "stale_revision",
        `namespace ownership event: expected revision ${expectedRevision}, current revision is ${revision}`,
      );
    }
    throw new MembershipMutationError("conflict", "namespace ownership event: append did not commit");
  }
}

export function openD1KvTenancyStore(db: D1DatabaseLike): D1KvTenancyStore {
  return new D1KvTenancyStore(db);
}
