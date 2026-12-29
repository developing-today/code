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
  `CREATE INDEX IF NOT EXISTS publish_index_entry_by_tenant
     ON publish_index_entry (tenant_id, published_at DESC, content_hash)`,
  `CREATE INDEX IF NOT EXISTS publish_index_entry_by_tenant_kind
     ON publish_index_entry (tenant_id, kind, published_at DESC, content_hash)`,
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

export const DEFAULT_PUBLISH_LIST_LIMIT = 100;
export const MAX_PUBLISH_LIST_LIMIT = 500;
const BATCH_LOOKUP_CHUNK_SIZE = 100;

export interface PublishListCursor {
  publishedAt: string;
  contentHash: string;
}

export interface PublishListOptions {
  kind?: string;
  cursor?: PublishListCursor;
  limit?: number;
}

export interface PublishListPage {
  items: PublishIndexEntry[];
  hasMore: boolean;
  nextCursor: PublishListCursor | null;
}

export interface TenantPublishStats {
  tenantId: string;
  liveEntries: number;
  byKind: Record<string, number>;
}

export interface PublishIndexStats {
  liveEntries: number;
  distinctTenants: number;
  byKind: Record<string, number>;
}

const PREIMAGE_DOMAIN = "id/hosted-tenancy/publish/v1";
const TEXT_ENCODER = new TextEncoder();
const PREIMAGE_DOMAIN_BYTES = TEXT_ENCODER.encode(PREIMAGE_DOMAIN);
const PUBLISH_KIND_SET: ReadonlySet<string> = new Set(PUBLISH_KINDS);
const EVEN_HEX_RE = /^(?:[0-9a-fA-F]{2})*$/;
const CONTENT_HASH_RE = /^[0-9a-f]{64}$/;
const DIGEST_HEX_RE = /^[0-9a-fA-F]{64}$/;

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
  let total = PREIMAGE_DOMAIN_BYTES.length;
  for (const f of fields) total += 8 + f.length;
  const out = new Uint8Array(total);
  const view = new DataView(out.buffer);
  out.set(PREIMAGE_DOMAIN_BYTES, 0);
  let pos = PREIMAGE_DOMAIN_BYTES.length;
  for (const f of fields) {
    const hi = Math.floor(f.length / 0x1_0000_0000);
    const lo = f.length >>> 0;
    view.setUint32(pos, hi, false);
    view.setUint32(pos + 4, lo, false);
    pos += 8;
    out.set(f, pos);
    pos += f.length;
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
  if (!EVEN_HEX_RE.test(hex)) return null;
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
  // and the kind must be in the closed vocabulary. Reject malformed
  // hex digests before hashing potentially large artifact payloads.
  if (
    !CONTENT_HASH_RE.test(input.contentHash) ||
    !PUBLISH_KIND_SET.has(input.kind) ||
    !artifact.envelopeId ||
    !DIGEST_HEX_RE.test(artifact.digest) ||
    artifact.digest.toLowerCase() !== (await sha256Hex(artifact.artifactBytes))
  )
    return { ok: false, reason: "invalid_artifact" };

  // (5) Authorization. Tenant state first (cheap), then the
  // publisher role grant, then the #9106 gate.
  const tenant = one(sql, "SELECT state FROM tenant_db WHERE tenant_id = ?", input.tenantId);
  if (tenant?.state !== "active") return { ok: false, reason: "tenant_not_active" };
  const grant = one(
    sql,
    "SELECT binding_id FROM role_grant WHERE binding_id = ? AND role = 'publisher' AND revoked_at IS NULL AND (scope = ? OR scope = '*') LIMIT 1",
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

  // (6) Replay + atomic commit: consolidate the three replay probes
  // into a single EXISTS query inside the transaction so concurrent
  // publishes cannot race between replay verification and insertion.
  const admitted = atomically(sql, () => {
    const replay = one(
      sql,
      `SELECT 1 AS hit
       WHERE EXISTS (SELECT 1 FROM publish_record WHERE publish_id = ?)
          OR EXISTS (SELECT 1 FROM publish_record WHERE tenant_id = ? AND content_hash = ? AND retracted_at IS NULL)
          OR EXISTS (SELECT 1 FROM publish_index_entry WHERE content_hash = ?)`,
      artifact.envelopeId,
      input.tenantId,
      input.contentHash,
      input.contentHash,
    );
    if (replay) return false;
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
    return true;
  });
  if (!admitted) return { ok: false, reason: "replay" };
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
  return atomically(sql, (): RetractResult => {
    const record = one(sql, "SELECT tenant_id, retracted_at FROM publish_record WHERE publish_id = ?", input.publishId);
    if (!record) return { ok: false, reason: "not_found" };
    if (record.retracted_at !== null) return { ok: false, reason: "already_retracted" };
    const grant = one(
      sql,
      "SELECT binding_id FROM role_grant WHERE binding_id = ? AND role = 'publisher' AND revoked_at IS NULL AND (scope = ? OR scope = '*') LIMIT 1",
      input.publisherBindingId,
      record.tenant_id as string,
    );
    if (!grant) return { ok: false, reason: "not_publisher" };

    const nowIso = (deps.now ?? (() => new Date()))().toISOString();
    sql.exec(
      "UPDATE publish_record SET retracted_at = ? WHERE publish_id = ? AND retracted_at IS NULL",
      nowIso,
      input.publishId,
    );
    sql.exec("DELETE FROM publish_index_entry WHERE publish_id = ?", input.publishId);
    return { ok: true, publishId: input.publishId, retractedAt: nowIso };
  });
}

/**
 * The public index lookup: the live entry for a content hash, or
 * null. An entry whose publish_record has been retracted is not
 * live (retraction itself is a follow-on slice; the read side
 * honours the marker from the start).
 */
function rowToPublishEntry(row: Record<string, unknown>): PublishIndexEntry {
  return {
    contentHash: row.content_hash as string,
    publishId: row.publish_id as string,
    tenantId: row.tenant_id as string,
    kind: row.kind as string,
    publishedAt: row.published_at as string,
  };
}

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
  return rowToPublishEntry(row);
}

/**
 * Batched live lookup across multiple content hashes. Chunked to stay well
 * below SQLite's bind-parameter ceiling while avoiding N sequential queries
 * when hydrating feeds or index views.
 */
export function lookupPublishBatch(
  sql: PublishIndexSql,
  contentHashes: readonly string[],
): Map<string, PublishIndexEntry> {
  const out = new Map<string, PublishIndexEntry>();
  const unique = [...new Set(contentHashes)];
  if (unique.length === 0) return out;
  for (let i = 0; i < unique.length; i += BATCH_LOOKUP_CHUNK_SIZE) {
    const chunk = unique.slice(i, i + BATCH_LOOKUP_CHUNK_SIZE);
    const placeholders = chunk.map(() => "?").join(", ");
    const rows = sql
      .exec(
        `SELECT e.content_hash, e.publish_id, e.tenant_id, e.kind, e.published_at
         FROM publish_index_entry e
         JOIN publish_record r ON r.publish_id = e.publish_id
         WHERE e.content_hash IN (${placeholders}) AND r.retracted_at IS NULL`,
        ...chunk,
      )
      .toArray();
    for (const row of rows) {
      const entry = rowToPublishEntry(row);
      out.set(entry.contentHash, entry);
    }
  }
  return out;
}

/**
 * Keyset-paginated listing of live published entries for one tenant,
 * newest first (`published_at DESC, content_hash ASC`), backed by
 * `publish_index_entry_by_tenant`.
 */
export function listPublishedByTenant(
  sql: PublishIndexSql,
  tenantId: string,
  opts: PublishListOptions = {},
): PublishListPage {
  const limit = opts.limit ?? DEFAULT_PUBLISH_LIST_LIMIT;
  if (!Number.isSafeInteger(limit) || limit < 1 || limit > MAX_PUBLISH_LIST_LIMIT) {
    throw new Error(`publish list limit must be an integer in 1..=${MAX_PUBLISH_LIST_LIMIT}`);
  }
  if (opts.kind !== undefined && !PUBLISH_KIND_SET.has(opts.kind)) {
    throw new Error(`unknown publish kind: ${opts.kind}`);
  }
  const where: string[] = ["e.tenant_id = ?", "r.retracted_at IS NULL"];
  const params: (string | number | null)[] = [tenantId];
  if (opts.kind !== undefined) {
    where.push("e.kind = ?");
    params.push(opts.kind);
  }
  if (opts.cursor !== undefined) {
    where.push("(e.published_at < ? OR (e.published_at = ? AND e.content_hash > ?))");
    params.push(opts.cursor.publishedAt, opts.cursor.publishedAt, opts.cursor.contentHash);
  }
  params.push(limit + 1);
  const rows = sql
    .exec(
      `SELECT e.content_hash, e.publish_id, e.tenant_id, e.kind, e.published_at
       FROM publish_index_entry e
       JOIN publish_record r ON r.publish_id = e.publish_id
       WHERE ${where.join(" AND ")}
       ORDER BY e.published_at DESC, e.content_hash ASC
       LIMIT ?`,
      ...params,
    )
    .toArray();
  const hasMore = rows.length > limit;
  const items = (hasMore ? rows.slice(0, limit) : rows).map(rowToPublishEntry);
  const last = items[items.length - 1];
  const nextCursor = hasMore && last ? { publishedAt: last.publishedAt, contentHash: last.contentHash } : null;
  return { items, hasMore, nextCursor };
}

/** Aggregate live entry telemetry for public-plane observability in a single join scan. */
export function publishIndexStats(sql: PublishIndexSql): PublishIndexStats {
  const rows = sql
    .exec(
      `SELECT e.tenant_id, e.kind, COUNT(*) AS n
       FROM publish_index_entry e
       JOIN publish_record r ON r.publish_id = e.publish_id
       WHERE r.retracted_at IS NULL
       GROUP BY e.tenant_id, e.kind`,
    )
    .toArray();
  const byKind: Record<string, number> = {};
  const tenants = new Set<string>();
  let liveEntries = 0;
  for (const row of rows) {
    const n = Number(row.n ?? 0);
    if (n <= 0) continue;
    const kind = String(row.kind);
    tenants.add(String(row.tenant_id));
    byKind[kind] = (byKind[kind] ?? 0) + n;
    liveEntries += n;
  }
  return {
    liveEntries,
    distinctTenants: tenants.size,
    byKind,
  };
}

/**
 * Count live published entries for a single tenant (optionally filtered by kind)
 * using the tenant-scoped composite index instead of scanning the global index.
 */
export function countPublishedByTenant(sql: PublishIndexSql, tenantId: string, kind?: string): number {
  if (kind !== undefined && !PUBLISH_KIND_SET.has(kind)) {
    throw new Error(`unknown publish kind: ${kind}`);
  }
  const row =
    kind !== undefined
      ? one(
          sql,
          `SELECT COUNT(*) AS n
           FROM publish_index_entry e
           JOIN publish_record r ON r.publish_id = e.publish_id
           WHERE e.tenant_id = ? AND e.kind = ? AND r.retracted_at IS NULL`,
          tenantId,
          kind,
        )
      : one(
          sql,
          `SELECT COUNT(*) AS n
           FROM publish_index_entry e
           JOIN publish_record r ON r.publish_id = e.publish_id
           WHERE e.tenant_id = ? AND r.retracted_at IS NULL`,
          tenantId,
        );
  const count = Number(row?.n ?? 0);
  return Number.isFinite(count) && count > 0 ? count : 0;
}

/** Per-tenant live entry breakdown backed by `publish_index_entry_by_tenant`. */
export function publishIndexStatsForTenant(sql: PublishIndexSql, tenantId: string): TenantPublishStats {
  const rows = sql
    .exec(
      `SELECT e.kind, COUNT(*) AS n
       FROM publish_index_entry e
       JOIN publish_record r ON r.publish_id = e.publish_id
       WHERE e.tenant_id = ? AND r.retracted_at IS NULL
       GROUP BY e.kind`,
      tenantId,
    )
    .toArray();
  const byKind: Record<string, number> = {};
  let liveEntries = 0;
  for (const row of rows) {
    const n = Number(row.n ?? 0);
    if (!Number.isFinite(n) || n <= 0) continue;
    const kind = String(row.kind);
    byKind[kind] = (byKind[kind] ?? 0) + n;
    liveEntries += n;
  }
  return { tenantId, liveEntries, byKind };
}

const VALID_CONTENT_HASH_RE = /^[0-9a-f]{64}$/;

/** Return true if `kind` is one of the canonical supported publish kinds. */
export function isValidPublishKind(kind: string): boolean {
  return PUBLISH_KIND_SET.has(kind);
}

/** Return true if `contentHash` is a canonical 64-character lowercase SHA-256 hex digest. */
export function isValidContentHash(contentHash: string): boolean {
  return VALID_CONTENT_HASH_RE.test(contentHash);
}

/**
 * Lightweight live-existence probe for a content hash using the primary key
 * without hydrating full `PublishIndexEntry` rows.
 */
export function existsPublished(sql: PublishIndexSql, contentHash: string): boolean {
  if (!VALID_CONTENT_HASH_RE.test(contentHash)) return false;
  const row = one(
    sql,
    `SELECT 1 AS found
     FROM publish_index_entry e
     JOIN publish_record r ON r.publish_id = e.publish_id
     WHERE e.content_hash = ? AND r.retracted_at IS NULL
     LIMIT 1`,
    contentHash,
  );
  return row !== undefined;
}

/**
 * Point lookup for a live published entry by `publish_id` using the unique
 * `publish_id` index. Returns `null` when missing or retracted.
 */
export function lookupPublishById(sql: PublishIndexSql, publishId: string): PublishIndexEntry | null {
  if (typeof publishId !== "string" || publishId.trim() === "") return null;
  const row = one(
    sql,
    `SELECT e.content_hash, e.publish_id, e.tenant_id, e.kind, e.published_at
     FROM publish_index_entry e
     JOIN publish_record r ON r.publish_id = e.publish_id
     WHERE e.publish_id = ? AND r.retracted_at IS NULL
     LIMIT 1`,
    publishId,
  );
  return row ? rowToPublishEntry(row) : null;
}
