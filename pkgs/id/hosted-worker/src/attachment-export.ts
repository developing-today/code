// Read-only building block for moving attachments between placements.
// Never issue a grant based on this enumeration. Resolve the source
// database and authorize each read outside the export, as for normal reads.
import { liveReferencePage, type AttachmentSource } from "./attachment-availability.ts";
import { sha256Hex, type ObjectReadCapability, type Partition, type ReadResult } from "./object-plane.ts";
import { FailClosed } from "./routing.ts";
import { type Checked, unavailable, verificationRefusal } from "./storage-contract.ts";

export const MAX_EXPORT_BYTES = 8 * 1024 * 1024;

interface BoundedReader {
  readonly partition: Partition;
  // Verify the capability first and enforce maxBytes before buffering.
  readBounded(contentId: string, capability: ObjectReadCapability, maxBytes: number): Promise<ReadResult>;
}

export interface AttachmentExport {
  partition: Partition;
  objects: { contentId: string; bytes: Uint8Array; servedFromReplica: number }[];
  sizeBytes: number;
  next: string | null;
}

export interface AttachmentExportMetrics {
  listMs: number;
  authorizeMs: number;
  readMs: number;
  verifyMs: number;
  totalMs: number;
  objectCount: number;
  totalBytes: number;
  replicaReads: number;
}

export type ExportResult =
  | Checked<AttachmentExport>
  | { ok: false; refusal: { kind: "attachment"; reason: "denied" | "byte_limit" | "no_verified_copy" } };

export type ExportWithMetricsResult =
  | Checked<{ export: AttachmentExport; metrics: AttachmentExportMetrics }>
  | { ok: false; refusal: { kind: "attachment"; reason: "denied" | "byte_limit" | "no_verified_copy" } };

function grantMatchesTarget(
  grant: ObjectReadCapability | null,
  contentId: string,
  partition: Partition,
): grant is ObjectReadCapability {
  return (
    grant !== null &&
    grant.contentId === contentId &&
    grant.jurisdiction === partition.jurisdiction &&
    grant.sensitivityTier === partition.tier &&
    grant.operation === "read" &&
    grant.rangeStart === undefined &&
    grant.rangeEnd === undefined
  );
}

export async function exportAttachmentPageWithMetrics(
  source: AttachmentSource,
  plane: BoundedReader,
  authorize: (contentId: string) => Promise<ObjectReadCapability | null>,
  opts: { after?: string; limit?: number; maxBytes?: number; now?: () => number } = {},
): Promise<ExportWithMetricsResult> {
  const maxBytes = opts.maxBytes ?? MAX_EXPORT_BYTES;
  if (!Number.isSafeInteger(maxBytes) || maxBytes < 1 || maxBytes > MAX_EXPORT_BYTES) {
    return { ok: false, refusal: verificationRefusal("malformed", "expected a byte limit from 1 to 8 MiB") };
  }
  const clock = opts.now ?? Date.now;
  const startedAt = clock();
  const page = await liveReferencePage(source, plane, opts);
  const listMs = Math.max(0, clock() - startedAt);
  if (!page.ok) return page;
  const objects: AttachmentExport["objects"] = [];
  let sizeBytes = 0;
  let authorizeMs = 0;
  let readMs = 0;
  let verifyMs = 0;
  let replicaReads = 0;
  // Sequential reads bound peak live data. No partial result or cursor on
  // failure: reduce the page size and retry from the last successful cursor.
  for (const contentId of page.value.ids) {
    const remaining = maxBytes - sizeBytes;
    if (remaining < 0) {
      return { ok: false, refusal: { kind: "attachment", reason: "byte_limit" } };
    }
    try {
      const authStart = clock();
      const grant = await authorize(contentId);
      if (
        !grant ||
        grant.operation !== "read" ||
        grant.contentId !== contentId ||
        grant.jurisdiction !== plane.partition.jurisdiction ||
        grant.sensitivityTier !== plane.partition.tier ||
        grant.rangeStart !== undefined ||
        grant.rangeEnd !== undefined
      ) {
        return { ok: false, refusal: { kind: "attachment", reason: "denied" } };
      }
      const remaining = maxBytes - sizeBytes;
      const readResult = await plane.readBounded(contentId, grant, remaining);
      if (!readResult || !readResult.head || typeof readResult.head !== "object") {
        return { ok: false, refusal: { kind: "attachment", reason: "no_verified_copy" } };
      }
      const { bytes, head } = readResult;
      if (
        !(bytes instanceof Uint8Array) ||
        bytes.length > remaining ||
        head.contentId !== contentId ||
        head.sizeBytes !== bytes.length ||
        !Number.isSafeInteger(head.servedFromReplica) ||
        head.servedFromReplica < 0 ||
        (await sha256Hex(bytes)) !== contentId
      ) {
        return { ok: false, refusal: { kind: "attachment", reason: "no_verified_copy" } };
      }
      if (head.servedFromReplica > 0) replicaReads++;
      sizeBytes += bytes.length;
      objects.push({ contentId, bytes, servedFromReplica: head.servedFromReplica });
    } catch (error) {
      if (error instanceof FailClosed) {
        if (error.code === "object_too_large")
          return { ok: false, refusal: { kind: "attachment", reason: "byte_limit" } };
        if (error.code === "object_not_found") {
          return { ok: false, refusal: { kind: "attachment", reason: "no_verified_copy" } };
        }
        if (error.status === 401 || error.status === 403) {
          return { ok: false, refusal: { kind: "attachment", reason: "denied" } };
        }
      }
      return { ok: false, refusal: unavailable("store_unreachable", "could not export attachments") };
    }
  }
  const totalMs = Math.max(0, clock() - startedAt);
  return {
    ok: true,
    value: {
      export: { partition: { ...plane.partition }, objects, sizeBytes, next: page.value.next },
      metrics: {
        listMs,
        authorizeMs,
        readMs,
        verifyMs,
        totalMs,
        objectCount: objects.length,
        totalBytes: sizeBytes,
        replicaReads,
      },
    },
  };
}

export async function exportAttachmentPage(
  source: AttachmentSource,
  plane: BoundedReader,
  authorize: (contentId: string) => Promise<ObjectReadCapability | null>,
  opts: { after?: string; limit?: number; maxBytes?: number } = {},
): Promise<ExportResult> {
  const result = await exportAttachmentPageWithMetrics(source, plane, authorize, opts);
  if (!result.ok) return result;
  return { ok: true, value: result.value.export };
}

export interface AttachmentExportBudgetSummary {
  objectCount: number;
  totalBytes: number;
  maxBytes: number;
  remainingBytes: number;
  utilizationRatio: number;
  replicaReadRatio: number;
  avgBytesPerObject: number;
  throughputBytesPerSec: number;
  phaseShare: {
    list: number;
    authorize: number;
    read: number;
    verify: number;
    overhead: number;
  };
}

const nonNegativeFinite = (value: number): number => (Number.isFinite(value) && value >= 0 ? value : 0);

/** Compute byte-budget utilization, replica fallback ratio, throughput, and phase
 *  latency shares from a page export's metrics without throwing. */
export function summarizeAttachmentExportMetrics(
  metrics: AttachmentExportMetrics,
  maxBytes: number = MAX_EXPORT_BYTES,
): AttachmentExportBudgetSummary {
  const limit = Number.isSafeInteger(maxBytes) && maxBytes >= 1 ? maxBytes : MAX_EXPORT_BYTES;
  const objectCount = nonNegativeFinite(metrics.objectCount);
  const totalBytes = nonNegativeFinite(metrics.totalBytes);
  const replicaReads = Math.min(objectCount, nonNegativeFinite(metrics.replicaReads));
  const listMs = nonNegativeFinite(metrics.listMs);
  const authorizeMs = nonNegativeFinite(metrics.authorizeMs);
  const readMs = nonNegativeFinite(metrics.readMs);
  const verifyMs = nonNegativeFinite(metrics.verifyMs);
  const totalMs = nonNegativeFinite(metrics.totalMs);
  const accountedMs = listMs + authorizeMs + readMs + verifyMs;
  const overheadMs = Math.max(0, totalMs - accountedMs);

  return {
    objectCount,
    totalBytes,
    maxBytes: limit,
    remainingBytes: Math.max(0, limit - totalBytes),
    utilizationRatio: Math.min(1, totalBytes / limit),
    replicaReadRatio: objectCount === 0 ? 0 : replicaReads / objectCount,
    avgBytesPerObject: objectCount === 0 ? 0 : totalBytes / objectCount,
    throughputBytesPerSec: totalMs <= 0 ? 0 : (totalBytes * 1000) / totalMs,
    phaseShare:
      totalMs <= 0
        ? { list: 0, authorize: 0, read: 0, verify: 0, overhead: 0 }
        : {
            list: listMs / totalMs,
            authorize: authorizeMs / totalMs,
            read: readMs / totalMs,
            verify: verifyMs / totalMs,
            overhead: overheadMs / totalMs,
          },
  };
}

/** Merge metrics across sequential cursor pages of an attachment export pass. */
export function mergeAttachmentExportMetrics(pages: readonly AttachmentExportMetrics[]): AttachmentExportMetrics {
  let listMs = 0;
  let authorizeMs = 0;
  let readMs = 0;
  let verifyMs = 0;
  let totalMs = 0;
  let objectCount = 0;
  let totalBytes = 0;
  let replicaReads = 0;
  for (const page of pages) {
    listMs += nonNegativeFinite(page.listMs);
    authorizeMs += nonNegativeFinite(page.authorizeMs);
    readMs += nonNegativeFinite(page.readMs);
    verifyMs += nonNegativeFinite(page.verifyMs);
    totalMs += nonNegativeFinite(page.totalMs);
    objectCount += nonNegativeFinite(page.objectCount);
    totalBytes += nonNegativeFinite(page.totalBytes);
    replicaReads += nonNegativeFinite(page.replicaReads);
  }
  return { listMs, authorizeMs, readMs, verifyMs, totalMs, objectCount, totalBytes, replicaReads };
}
