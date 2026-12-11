/**
 * Streaming body caps for the console's write routes (#21697).
 *
 * A write route must never buffer an unbounded body: check the
 * announced length first, then read chunk by chunk while counting
 * UTF-8 bytes, and cancel the reader the moment the cap is crossed.
 * This is the console's copy of the shape already hardened in
 * `pm-stack/dispatch/src/server.ts` (#10646) and
 * `pm-stack/aggregator/src/request-body.ts`: each of those services
 * deploys as its own bundle, so the helper is local rather than
 * imported across packages.
 *
 * The cap counts bytes, not `String.length`: a multibyte body can be
 * far larger in bytes than in UTF-16 code units (#3010).
 */

/** The cap the console's JSON write routes (`/console/api/*`) apply.
 * The largest legitimate action payload bounds an issue comment at
 * 20,000 characters (`Ops.comment`) and owner text at 8000, so even
 * at six bytes per escaped JSON code unit it uses at most 120 KB.
 * 256 KiB matches the dispatch sibling and covers JSON scaffolding
 * while keeping a hostile body small. */
export const MAX_JSON_BODY_BYTES = 256 * 1024;

export type BodyRead = { ok: true; bytes: Uint8Array } | { ok: false; tooLarge: true };

/** Read a request body without ever holding more than `limit` bytes.
 * An announced `content-length` over the cap is refused before a
 * chunk is pulled; an unannounced (chunked) body is bounded by the
 * same streaming count and its reader cancelled as soon as the cap
 * is crossed. */
export async function readBodyBytes(req: Request, limit: number): Promise<BodyRead> {
  const declaredLength = req.headers.get("content-length");
  if (declaredLength !== null) {
    const parsed = Number(declaredLength);
    if (Number.isFinite(parsed) && parsed > limit) {
      // Announced too large: never pull a chunk, but release the
      // connection where the runtime supports it.
      await req.body?.cancel().catch(() => {});
      return { ok: false, tooLarge: true };
    }
  }

  const reader = req.body?.getReader();
  const chunks: Uint8Array[] = [];
  let byteLength = 0;
  if (reader) {
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        byteLength += value.byteLength;
        if (byteLength > limit) {
          await reader.cancel().catch(() => {});
          return { ok: false, tooLarge: true };
        }
        chunks.push(value);
      }
    } finally {
      reader.releaseLock();
    }
  }

  const bytes = new Uint8Array(byteLength);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return { ok: true, bytes };
}
