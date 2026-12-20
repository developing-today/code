/**
 * E5 slice 1 (#12800): the public plane's ingest — `PublishIndex`.
 *
 * Design record: `doc/2026-11-17T16-55-00Z_design_hosted-tenancy-architecture`
 * §6 (the public database), §3 (the `PublishIndex` row of the DO
 * inventory: "accepts a signed publish, validates, writes the row,
 * updates the public index, records the `publish_record` back-link")
 * and §8 (the #9106 federation amendment, mapped).
 *
 * One publish operation, end to end:
 *
 *   1. The publisher presents a signed artifact: the artifact bytes,
 *      their SHA-256 digest, an envelope id, and an Ed25519 signature
 *      over the canonical preimage (`publishPreimage`) binding the
 *      tenant, the publisher binding, the content hash, the kind, the
 *      digest and the envelope id — so mutating any of them after
 *      signing invalidates the signature.
 *   2. The #9106 gate runs in the B32 order (id-sync
 *      `federation/slices/b32_ingest_gate.rs`, statements S1.12–S1.20),
 *      before any write:
 *        (1) signature presence — an unsigned artifact is not an
 *            assertion;
 *        (2) signer binding — the signing key must be the publisher
 *            binding's bound key (`binding.iroh_id`); an unknown or
 *            inactive binding fails closed;
 *        (3) signature validity over the preimage;
 *        (4) semantic validation — the declared digest must equal the
 *            digest of the presented bytes, the content hash must be
 *            a content address (64 lowercase hex), and the kind must
 *            be in the schema's closed vocabulary;
 *        (5) authorization — the tenant must be active, the publisher
 *            binding must hold a live `publisher` role grant scoped
 *            to this tenant (or `*`), and the #9106/B31 tenancy
 *            projection must admit the tenant's signed data (below);
 *        (6) replay — an envelope id already recorded, or content
 *            this tenant already has live in the public plane, is a
 *            replay, not a second grant.
 *   3. Only then, in one transaction on the seam: exactly one
 *      `publish_record` row (the tenancy DB; the row is the only
 *      grant) and exactly one `publish_index_entry` (the public
 *      index this singleton maintains). Every refusal above returns
 *      before the transaction, so a refused publish writes neither.
 *
 * The #9106 gate in tenancy projection (§8): the applicable row is
 * the newest `peer_policy` version with `peer_id` and `tenant_id`
 * both the publishing tenant — the tenant presenting its own signed
 * data to the public plane. Class is a ceiling, configuration is
 * the grant: the class must be one that can have signed data
 * accepted (`fully_trusted` or `accept_signed_from`; `send_only`
 * and `unknown` cannot), the `accept_data` operation must be
 * configured, and the row must be inside its validity window. No
 * row, an expired row, or a class/operation mismatch is a refusal —
 * no tenancy row can bypass the gate; it can only refuse more. The
 * admitted row's `policy_version` is recorded on the publish_record.
 *
 * The peer principle (§0, tenancy README): nothing here branches on
 * `participant_kind` or `backend`. A hosted, native or self-hosted
 * tenant publishes by exactly these rules.
 *
 * Slice 2 (#16889) adds `retract` below: the owning tenant's
 * publisher retracts its own live publish — `retracted_at` set,
 * index entry removed, record row kept. Deliberately NOT in these
 * slices (the remaining #12800 criteria, follow-ons): the public
 * DB read token (§7/E4 already mints scoped tokens; wiring the
 * public audience is its own slice), moderation takedown by
 * another party (F's tier policy, #6007), F's tier-policy hook,
 * and the Worker route / `PublishIndexDO` wiring — this module is
 * the service those land on, in the shape the other tenancy
 * services (credentials.ts, identity-link.ts) established: pure
 * functions over the DO SqlStorage seam, domain refusals returned
 * `{ ok: false, reason }`, never thrown, never partially applied.
 */

import { bytesToHex, hexToBytes, verifyEd25519 } from "./ed25519.ts";

/** The minimal SQL surface (DO SqlStorage shape; see identity-link.ts). */
export interface PublishIndexSql {
  exec(query: string, ...params: (string | number | null)[]): { toArray(): Record<string, unknown>[] };
  transaction?: <T>(fn: () => T) => T;
}

/**
 * The public index the singleton maintains: one live entry per
 * content hash. The entry is a reference (content hash + the
 * publish_record that grants it), never a copy of the content —
 * §6's "references, not copies" invariant.
 */
export const PUBLISH_INDEX_SCHEMA_STATEMENTS: readonly string[] = [
  `CREATE TABLE IF NOT EXISTS publish_index_entry (
     content_hash TEXT PRIMARY KEY,
     publish_id   TEXT NOT NULL UNIQUE,
     tenant_id    TEXT NOT NULL,
     kind         TEXT NOT NULL,
     published_at TEXT NOT NULL
   )`,
  `CREATE INDEX IF NOT EXISTS publish_index_tenant_published
     ON publish_index_entry(tenant_id, published_at DESC)`,
];

/** The publish_record kind vocabulary (tenancy baseline §2.1). */
export const PUBLISH_KINDS: readonly string[] = ["document", "note", "tag", "artifact"];

export interface SignedArtifactInput {
  /** Caller-chosen unique envelope id; bound into the signed
   *  preimage, so a replay cannot rebind it (B32). Recorded as the
   *  `publish_record.publish_id`. */
  envelopeId: string;
  /** Hex SHA-256 of `artifactBytes`, as declared by the publisher. */
  digest: string;
  /** The signed artifact bytes as presented at ingest. The bytes
   *  themselves live in the public DB; the tenancy DB records only
   *  the digest + envelope id (`publish_record.signed_artifact`). */
  artifactBytes: Uint8Array;
  /** Hex Ed25519 public key the artifact claims for its signer. */
  signerKeyHex: string;
  /** Hex Ed25519 signature over `publishPreimage(input)`. Absent
   *  means the artifact is unsigned. */
  signatureHex?: string;
}

export interface PublishInput {
  tenantId: string;
  /** The binding presenting the publish; its `role_grant` and bound
   *  key are what authorize and authenticate the operation. */
  publisherBindingId: string;
  /** Content address of the published object (64 lowercase hex). */
  contentHash: string;
  kind: string;
  artifact: SignedArtifactInput;
}

export type PublishResult =
  | { ok: true; publishId: string; contentHash: string; publishedAt: string }
  | {
      ok: false;
      reason:
        | "unsigned"
        | "signer_unbound"
        | "bad_signature"
        | "invalid_artifact"
        | "tenant_not_active"
        | "not_publisher"
        | "gate_refused"
        | "replay";
    };

export interface PublishIndexDeps {
  now?: () => Date;
}

export interface PublishIndexEntry {
  contentHash: string;
  publishId: string;
  tenantId: string;
  kind: string;
  publishedAt: string;
}

const PREIMAGE_DOMAIN_BYTES = new TextEncoder().encode("id/hosted-tenancy/publish/v1");
const TEXT_ENCODER = new TextEncoder();

/**
 * The canonical signed preimage: domain-separated, every field the
 * admission decision depends on bound in, length-prefixed — the
 * B32 preimage discipline, so no signed field can be mutated after
 * signing without invalidating the signature.
 */
export function publishPreimage(input: PublishInput): Uint8Array {
  const fields = [
    TEXT_ENCODER.encode(input.tenantId),
    TEXT_ENCODER.encode(input.publisherBindingId),
    TEXT_ENCODER.encode(input.contentHash),
    TEXT_ENCODER.encode(input.kind),
    TEXT_ENCODER.encode(input.artifact.digest),
    TEXT_ENCODER.encode(input.artifact.envelopeId),
  ];
  let totalBytes = PREIMAGE_DOMAIN_BYTES.byteLength;
  for (const field of fields) totalBytes += 8 + field.byteLength;
  const out = new Uint8Array(totalBytes);
  const view = new DataView(out.buffer);
  let offset = PREIMAGE_DOMAIN_BYTES.byteLength;
  out.set(PREIMAGE_DOMAIN_BYTES, 0);
  for (const field of fields) {
    const len = field.byteLength;
    view.setUint32(offset, Math.floor(len / 0x100000000), false);
    view.setUint32(offset + 4, len >>> 0, false);
    offset += 8;
    out.set(field, offset);
    offset += len;
  }
  return out;
}

function one(sql: PublishIndexSql, query: string, ...params: (string | number | null)[]) {
  return sql.exec(query, ...params).toArray()[0] ?? null;
}

const seamsInTransaction = new WeakSet<object>();

/** Run `fn` atomically on the seam (#15024 pattern, as identity-link.ts). */
function atomically<T>(sql: PublishIndexSql, fn: () => T): T {
  if (seamsInTransaction.has(sql)) return fn();
  seamsInTransaction.add(sql);
  try {
    if (typeof sql.transaction === "function") return sql.transaction(fn);
    sql.exec("BEGIN IMMEDIATE");
    try {
      const out = fn();
      sql.exec("COMMIT");
      return out;
    } catch (err) {
      try {
        sql.exec("ROLLBACK");
      } catch {
        // The original error is the one the caller needs.
      }
      throw err;
    }
  } finally {
    seamsInTransaction.delete(sql);
  }
}

function decodeHex(hex: string): Uint8Array | null {
  if (!/^(?:[0-9a-fA-F]{2})*$/.test(hex)) return null;
  try {
    return hexToBytes(hex);
  } catch {
    return null;
  }
}

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return bytesToHex(new Uint8Array(digest));
}

/**
 * Admit one signed publish. All gate stages run before any write;
 * an admitted publish writes exactly one publish_record and one
 * index entry in a single transaction.
 */
export async function publish(
  sql: PublishIndexSql,
  input: PublishInput,
  deps: PublishIndexDeps = {},
): Promise<PublishResult> {
  const artifact = input.artifact;

  // (1) Signature presence: an unsigned artifact is not an assertion.
  if (!artifact.signatureHex) return { ok: false, reason: "unsigned" };

  // (2) Signer binding: the claimed key must be the publisher
  // binding's bound key. A missing or inactive binding, or a key
  // mismatch, fails closed — signature presence alone is not identity.
  const binding = one(sql, "SELECT iroh_id, status FROM binding WHERE binding_id = ?", input.publisherBindingId);
  if (
    binding?.status !== "active" ||
    typeof binding.iroh_id !== "string" ||
    binding.iroh_id.toLowerCase() !== artifact.signerKeyHex.toLowerCase()
  )
    return { ok: false, reason: "signer_unbound" };

  // (3) Signature validity over the canonical preimage.
  const signerKey = decodeHex(artifact.signerKeyHex);
  const signature = decodeHex(artifact.signatureHex);
  if (!signerKey || !signature || !(await verifyEd25519(signerKey, signature, publishPreimage(input))))
    return { ok: false, reason: "bad_signature" };

  // (4) Semantic validation: the declared digest must match the
  // presented bytes, the content hash must be a content address,
  // and the kind must be in the closed vocabulary.
  if (
    !/^[0-9a-f]{64}$/.test(input.contentHash) ||
    !PUBLISH_KINDS.includes(input.kind) ||
    !artifact.envelopeId ||
    artifact.digest.toLowerCase() !== (await sha256Hex(artifact.artifactBytes))
  )
    return { ok: false, reason: "invalid_artifact" };

  // (5) Authorization. Tenant state first (cheap), then the
  // publisher role grant, then the #9106 gate.
  const tenant = one(sql, "SELECT state FROM tenant_db WHERE tenant_id = ?", input.tenantId);
  if (tenant?.state !== "active") return { ok: false, reason: "tenant_not_active" };
  const grant = one(
    sql,
    "SELECT binding_id FROM role_grant WHERE binding_id = ? AND role = 'publisher' AND revoked_at IS NULL AND (scope = ? OR scope = '*')",
    input.publisherBindingId,
    input.tenantId,
  );
  if (!grant) return { ok: false, reason: "not_publisher" };

  const now = (deps.now ?? (() => new Date()))();
  const nowIso = now.toISOString();
  const policy = one(
    sql,
    "SELECT class, operations, policy_version, valid_from, expires_at FROM peer_policy WHERE peer_id = ? AND tenant_id = ? ORDER BY policy_version DESC LIMIT 1",
    input.tenantId,
    input.tenantId,
  );
  let operations: unknown = null;
  try {
    operations = typeof policy?.operations === "string" ? JSON.parse(policy.operations) : null;
  } catch {
    operations = null;
  }
  if (
    !policy ||
    (policy.class !== "fully_trusted" && policy.class !== "accept_signed_from") ||
    !Array.isArray(operations) ||
    !operations.includes("accept_data") ||
    (typeof policy.valid_from === "string" && policy.valid_from > nowIso) ||
    (typeof policy.expires_at === "string" && policy.expires_at <= nowIso)
  )
    return { ok: false, reason: "gate_refused" };

  // (6) Replay: an admitted envelope id is spent, and content this
  // tenant already has live in the public plane is already granted —
  // a second grant for it is a replay, not a new publish.
  if (one(sql, "SELECT publish_id FROM publish_record WHERE publish_id = ?", artifact.envelopeId))
    return { ok: false, reason: "replay" };
  if (
    one(
      sql,
      "SELECT publish_id FROM publish_record WHERE tenant_id = ? AND content_hash = ? AND retracted_at IS NULL",
      input.tenantId,
      input.contentHash,
    ) ||
    one(sql, "SELECT publish_id FROM publish_index_entry WHERE content_hash = ?", input.contentHash)
  )
    return { ok: false, reason: "replay" };

  // Admitted: the record and the index entry commit together or
  // not at all.
  atomically(sql, () => {
    sql.exec(
      "INSERT INTO publish_record (publish_id, tenant_id, content_hash, kind, signed_artifact, published_at, retracted_at, policy_version) VALUES (?, ?, ?, ?, ?, ?, NULL, ?)",
      artifact.envelopeId,
      input.tenantId,
      input.contentHash,
      input.kind,
      `${artifact.digest.toLowerCase()}:${artifact.envelopeId}`,
      nowIso,
      policy.policy_version as number,
    );
    sql.exec(
      "INSERT INTO publish_index_entry (content_hash, publish_id, tenant_id, kind, published_at) VALUES (?, ?, ?, ?, ?)",
      input.contentHash,
      artifact.envelopeId,
      input.tenantId,
      input.kind,
      nowIso,
    );
  });
  return { ok: true, publishId: artifact.envelopeId, contentHash: input.contentHash, publishedAt: nowIso };
}

export interface RetractInput {
  /** The publish to retract (its publish_record.publish_id). */
  publishId: string;
  /** The binding presenting the retraction; it must hold the
   *  publisher role for the tenant that owns the record. */
  publisherBindingId: string;
}

export type RetractResult =
  | { ok: true; publishId: string; retractedAt: string }
  | { ok: false; reason: "not_found" | "already_retracted" | "not_publisher" };

/**
 * Retract one publish (E5 slice 2, #16889; design §6: "the
 * append-only publish log plus the `publish_record.retracted_at`
 * marker" is the takedown substrate).
 *
 * Only the owning tenant's publisher retracts in this slice:
 * moderation takedown by another party is F's tier policy (#6007),
 * not a tenancy-plane operation. The record row stays — retraction
 * removes readability of the public address, it does not delete
 * the publisher's history — while the index entry is removed, so
 * the public plane stops serving the content at once. Both writes
 * commit in one transaction; every refusal writes nothing.
 */
export function retract(sql: PublishIndexSql, input: RetractInput, deps: PublishIndexDeps = {}): RetractResult {
  const record = one(sql, "SELECT tenant_id, retracted_at FROM publish_record WHERE publish_id = ?", input.publishId);
  if (!record) return { ok: false, reason: "not_found" };
  if (record.retracted_at !== null) return { ok: false, reason: "already_retracted" };
  const grant = one(
    sql,
    "SELECT binding_id FROM role_grant WHERE binding_id = ? AND role = 'publisher' AND revoked_at IS NULL AND (scope = ? OR scope = '*')",
    input.publisherBindingId,
    record.tenant_id as string,
  );
  if (!grant) return { ok: false, reason: "not_publisher" };

  const nowIso = (deps.now ?? (() => new Date()))().toISOString();
  atomically(sql, () => {
    sql.exec(
      "UPDATE publish_record SET retracted_at = ? WHERE publish_id = ? AND retracted_at IS NULL",
      nowIso,
      input.publishId,
    );
    sql.exec("DELETE FROM publish_index_entry WHERE publish_id = ?", input.publishId);
  });
  return { ok: true, publishId: input.publishId, retractedAt: nowIso };
}

/**
 * The public index lookup: the live entry for a content hash, or
 * null. An entry whose publish_record has been retracted is not
 * live (retraction itself is a follow-on slice; the read side
 * honours the marker from the start).
 */
export function lookupPublish(sql: PublishIndexSql, contentHash: string): PublishIndexEntry | null {
  const row = one(
    sql,
    `SELECT e.content_hash, e.publish_id, e.tenant_id, e.kind, e.published_at
     FROM publish_index_entry e
     JOIN publish_record r ON r.publish_id = e.publish_id
     WHERE e.content_hash = ? AND r.retracted_at IS NULL`,
    contentHash,
  );
  if (!row) return null;
  return {
    contentHash: row.content_hash as string,
    publishId: row.publish_id as string,
    tenantId: row.tenant_id as string,
    kind: row.kind as string,
    publishedAt: row.published_at as string,
  };
}

export interface ListTenantPublishesOptions {
  limit?: number;
  beforePublishedAt?: string;
}

const DEFAULT_LIST_LIMIT = 50;
const MAX_LIST_LIMIT = 200;

/** Bounded reverse-chronological listing of live publishes for one tenant. */
export function listTenantPublishes(
  sql: PublishIndexSql,
  tenantId: string,
  options: ListTenantPublishesOptions = {},
): PublishIndexEntry[] {
  const rawLimit = options.limit ?? DEFAULT_LIST_LIMIT;
  const limit = Number.isInteger(rawLimit) ? Math.min(Math.max(rawLimit, 1), MAX_LIST_LIMIT) : DEFAULT_LIST_LIMIT;
  const rows =
    typeof options.beforePublishedAt === "string" && options.beforePublishedAt.length > 0
      ? sql
          .exec(
            `SELECT e.content_hash, e.publish_id, e.tenant_id, e.kind, e.published_at
             FROM publish_index_entry e
             JOIN publish_record r ON r.publish_id = e.publish_id
             WHERE e.tenant_id = ? AND r.retracted_at IS NULL AND e.published_at < ?
             ORDER BY e.published_at DESC, e.content_hash ASC
             LIMIT ?`,
            tenantId,
            options.beforePublishedAt,
            limit,
          )
          .toArray()
      : sql
          .exec(
            `SELECT e.content_hash, e.publish_id, e.tenant_id, e.kind, e.published_at
             FROM publish_index_entry e
             JOIN publish_record r ON r.publish_id = e.publish_id
             WHERE e.tenant_id = ? AND r.retracted_at IS NULL
             ORDER BY e.published_at DESC, e.content_hash ASC
             LIMIT ?`,
            tenantId,
            limit,
          )
          .toArray();
  return rows.map((row) => ({
    contentHash: row.content_hash as string,
    publishId: row.publish_id as string,
    tenantId: row.tenant_id as string,
    kind: row.kind as string,
    publishedAt: row.published_at as string,
  }));
}
