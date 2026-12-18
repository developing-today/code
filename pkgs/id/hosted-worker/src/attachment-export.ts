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

type ExportResult =
  | Checked<AttachmentExport>
  | { ok: false; refusal: { kind: "attachment"; reason: "denied" | "byte_limit" | "no_verified_copy" } };

export async function exportAttachmentPage(
  source: AttachmentSource,
  plane: BoundedReader,
  authorize: (contentId: string) => Promise<ObjectReadCapability | null>,
  opts: { after?: string; limit?: number; maxBytes?: number } = {},
): Promise<ExportResult> {
  const maxBytes = opts.maxBytes ?? MAX_EXPORT_BYTES;
  if (!Number.isSafeInteger(maxBytes) || maxBytes < 1 || maxBytes > MAX_EXPORT_BYTES) {
    return { ok: false, refusal: verificationRefusal("malformed", "expected a byte limit from 1 to 8 MiB") };
  }
  const page = await liveReferencePage(source, plane, opts);
  if (!page.ok) return page;
  const objects: AttachmentExport["objects"] = [];
  let sizeBytes = 0;
  // Sequential reads bound peak live data. No partial result or cursor on
  // failure: reduce the page size and retry from the last successful cursor.
  for (const contentId of page.value.ids) {
    try {
      const grant = await authorize(contentId);
      if (!grant || grant.rangeStart !== undefined || grant.rangeEnd !== undefined) {
        return { ok: false, refusal: { kind: "attachment", reason: "denied" } };
      }
      const remaining = maxBytes - sizeBytes;
      const { bytes, head } = await plane.readBounded(contentId, grant, remaining);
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
  return { ok: true, value: { partition: { ...plane.partition }, objects, sizeBytes, next: page.value.next } };
}
