/** Workers for Platforms upload metadata for one tenant's D1-backed
 * User Worker. The D1 id is also the script selector used by the
 * platform dispatcher, so a registry lookup cannot accidentally
 * route tenant A to tenant B's binding. */

export const TENANT_D1_BINDING_NAME = "TENANT_DB";
export const TENANT_D1_ID_BINDING_NAME = "TENANT_DB_ID";
export const HDR_TENANT_DATABASE_ID = "x-tenant-database-id";
/** The hosted worker script that owns shared Durable Object classes
 * tenant scripts bind across scripts (wrangler.deploy.toml `name`). */
export const HOSTED_WORKER_SCRIPT_NAME = "id-hosted-worker";
const BLOBS_BINDING: Record<string, string> = {
  us: "BLOBS_US",
  eu: "BLOBS_EU",
  fedramp: "BLOBS_FEDRAMP",
};

const D1_DATABASE_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const R2_BUCKET_NAME = /^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$/;

export function tenantWorkerScriptName(databaseId: string): string {
  if (typeof databaseId !== "string" || !D1_DATABASE_ID.test(databaseId)) {
    throw new Error("tenant Worker requires a Cloudflare D1 database id");
  }
  return `tenant-d1-${databaseId.toLowerCase()}`;
}

/** The plain-text id is an integrity check inside the per-tenant Worker;
 * it is an identifier, never an account credential. */
export function tenantWorkerBindings(
  databaseId: string,
  jurisdiction: "us" | "eu" | "fedramp",
  blobBucketName: string,
): Array<Record<string, string>> {
  tenantWorkerScriptName(databaseId);
  const normalizedDatabaseId = databaseId.toLowerCase();
  const blobBinding = Object.prototype.hasOwnProperty.call(BLOBS_BINDING, jurisdiction)
    ? BLOBS_BINDING[jurisdiction]
    : undefined;
  const bucketName = typeof blobBucketName === "string" ? blobBucketName.trim() : "";
  if (typeof blobBinding !== "string" || !R2_BUCKET_NAME.test(bucketName)) {
    throw new Error("tenant Worker requires its jurisdiction's blob bucket binding");
  }
  return [
    { type: "d1", name: TENANT_D1_BINDING_NAME, database_id: normalizedDatabaseId },
    { type: "plain_text", name: TENANT_D1_ID_BINDING_NAME, text: normalizedDatabaseId },
    { type: "durable_object_namespace", name: "USERS", class_name: "UserDO" },
    { type: "r2_bucket", name: blobBinding, bucket_name: bucketName },
    // #29536: the tenant's plaintext uploads share bare-hash keys with
    // every other tenant in the jurisdiction, so they must admit and
    // release holders in the hosted worker's own ledger.
    {
      type: "durable_object_namespace",
      name: "BLOB_HOLDERS",
      class_name: "BlobHolderDO",
      script_name: HOSTED_WORKER_SCRIPT_NAME,
    },
    // #30203: the script's UserDO reads its registry stamp here, so
    // the front door can route this tenant on a cached row.
    {
      type: "durable_object_namespace",
      name: "TENANT_OPS",
      class_name: "TenantOpsDO",
      script_name: HOSTED_WORKER_SCRIPT_NAME,
    },
  ];
}
