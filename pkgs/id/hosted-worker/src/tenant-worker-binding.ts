/** Workers for Platforms upload metadata for one tenant's D1-backed
 * User Worker. The D1 id is also the script selector used by the
 * platform dispatcher, so a registry lookup cannot accidentally
 * route tenant A to tenant B's binding. */

export const TENANT_D1_BINDING_NAME = "TENANT_DB";
export const TENANT_D1_ID_BINDING_NAME = "TENANT_DB_ID";
export const HDR_TENANT_DATABASE_ID = "x-tenant-database-id";
const BLOBS_BINDING: Record<string, string> = {
  us: "BLOBS_US",
  eu: "BLOBS_EU",
  fedramp: "BLOBS_FEDRAMP",
};

const D1_DATABASE_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function tenantWorkerScriptName(databaseId: string): string {
  if (!D1_DATABASE_ID.test(databaseId)) {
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
  const blobBinding = BLOBS_BINDING[jurisdiction];
  if (typeof blobBinding !== "string" || blobBucketName.trim() === "") {
    throw new Error("tenant Worker requires its jurisdiction's blob bucket binding");
  }
  return [
    { type: "d1", name: TENANT_D1_BINDING_NAME, database_id: databaseId.toLowerCase() },
    { type: "plain_text", name: TENANT_D1_ID_BINDING_NAME, text: databaseId.toLowerCase() },
    { type: "durable_object_namespace", name: "USERS", class_name: "UserDO" },
    { type: "r2_bucket", name: blobBinding, bucket_name: blobBucketName },
  ];
}
