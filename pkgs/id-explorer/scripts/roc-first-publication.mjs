// The trusted host alone can choose to publish an admitted candidate.
// This is a package write, not a name signature or a launch permission.
import { putPackage, reserve, scheduleSweep } from "../src/r2.mjs";
import { manifest } from "../src/store.mjs";

export function firstListing(draft, app, publisher) {
  const listing = manifest(JSON.parse(draft.metadata));
  if (draft.id !== app || listing.namespace !== publisher || listing.namespace !== draft.namespace ||
      listing.name !== draft.name || listing.shards !== draft.shards || listing.kind !== "app" || listing.launch)
    throw Error("submission-profile");
  return listing;
}

// Use only freshly reverified cache bytes, never the candidate or mutable
// packet returned to the caller. The catalog enforces the final package
// limits and checks for a competing publication inside the write.
export async function publishFirstRoc({ actor, listing, draft, catalog, profile }, {
  origin, storage, bucket, recheck, beforeCommit, onPublished,
}) {
  if (bucket) await scheduleSweep(storage);
  const { record, bytes } = await recheck();
  const { buildSha256: sha256 } = JSON.parse(record);
  const command = { listing, filename: profile.sourceRoot + ".wasm", sha256 };
  if (bytes.length <= (1 << 20)) {
    return storage.transactionSync(() => {
      const result = catalog.publish(actor, {
        ...command, bytes: bytes.slice().buffer,
      }, undefined, Date.now(), draft, beforeCommit);
      onPublished?.(result.id);
      return result;
    });
  }
  if (!bucket) throw Error("large-package-unavailable");
  const { upload } = storage.transactionSync(() => reserve(catalog, actor, { ...command, size: bytes.length }));
  const request = new Request(origin + "/package?upload=" + upload, {
    method: "PUT", body: bytes, headers: { origin,
      "content-type": "application/octet-stream", "content-length": String(bytes.length) },
  });
  return putPackage(request, catalog, storage, actor, bucket, { draft, recheck, beforeCommit, onPublished });
}
