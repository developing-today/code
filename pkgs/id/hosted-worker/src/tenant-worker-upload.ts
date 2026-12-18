/** Platform-only Workers for Platforms upload (#20353).
 * An upload receipt is NOT a readiness proof: it never switches routing or
 * activates the fresh script-local UserDO. Account credentials stay here. */
import { FailClosed, parseBindingId, parseJurisdiction, type Jurisdiction } from "./routing.ts";
import { tenantWorkerBindings, tenantWorkerScriptName } from "./tenant-worker-binding.ts";

export interface TenantWorkerUploadIntent {
  tenantId: string;
  databaseId: string;
  jurisdiction: Jurisdiction;
}

export interface TenantWorkerUploadReceipt extends TenantWorkerUploadIntent {
  scriptName: string;
  moduleDigest: string;
}

export interface TenantWorkerUploader {
  /** Same intent + module always addresses the same script and namespace.
   * The caller serializes updates for one tenant. No activation side effect. */
  moduleDigest(): Promise<string>;
  upload(intent: TenantWorkerUploadIntent): Promise<TenantWorkerUploadReceipt>;
}

export interface TenantWorkerUploadEnv {
  TENANT_WORKER_UPLOADER?: TenantWorkerUploader;
  WFP_PROVISIONING_ACCOUNT_ID?: string;
  WFP_PROVISIONING_API_TOKEN?: string;
  TENANT_WORKER_DISPATCH_NAMESPACE?: string;
  /** Trusted build output: one bundled JavaScript ES module exporting UserDO.
   * Never accepted from an owner request or a tenant's data path. */
  TENANT_WORKER_MODULE?: string;
  /** JSON jurisdiction -> bucket name. Trusted control-plane configuration. */
  TENANT_WORKER_BLOB_BUCKETS?: string;
}

export interface CloudflareTenantWorkerUploaderConfig {
  accountId: string;
  apiToken: string;
  dispatchNamespace: string;
  module: string;
  blobBuckets: Partial<Record<Jurisdiction, string>>;
  fetch?: (input: string, init?: RequestInit) => Promise<Response>;
}

const ACCOUNT_ID = /^[0-9a-f]{32}$/;
const NAMESPACE = /^[A-Za-z0-9_-]{1,128}$/;
const BUCKET = /^[a-z0-9][a-z0-9.-]{1,61}[a-z0-9]$/;

function unavailable(): FailClosed {
  return new FailClosed(503, "tenant_worker_upload_unavailable", "tenant Worker uploader is absent or misconfigured");
}

/** Fixed binding list; arbitrary request metadata or account secrets are never
 * spread into it. Declarative exports create SQLite storage on first upload
 * and retain that namespace on a retry/update (Cloudflare WFP upload API). */
export class CloudflareTenantWorkerUploader implements TenantWorkerUploader {
  private readonly fetchFn: (input: string, init?: RequestInit) => Promise<Response>;
  private readonly config: CloudflareTenantWorkerUploaderConfig;

  constructor(config: CloudflareTenantWorkerUploaderConfig) {
    if (
      !ACCOUNT_ID.test(config.accountId) ||
      !config.apiToken.trim() ||
      !NAMESPACE.test(config.dispatchNamespace) ||
      !config.module.trim()
    )
      throw unavailable();
    // Take a private copy so mutation of the caller's config cannot change an
    // in-flight control-plane operation or redirect its account credential.
    this.config = { ...config, blobBuckets: { ...config.blobBuckets } };
    this.fetchFn = config.fetch ?? ((input, init) => fetch(input, init));
  }

  async moduleDigest(): Promise<string> {
    const bytes = new TextEncoder().encode(this.config.module);
    return Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)), (b) =>
      b.toString(16).padStart(2, "0"),
    ).join("");
  }

  async upload(intent: TenantWorkerUploadIntent): Promise<TenantWorkerUploadReceipt> {
    const tenantId = parseBindingId(intent.tenantId);
    const jurisdiction = parseJurisdiction(intent.jurisdiction);
    const scriptName = tenantWorkerScriptName(intent.databaseId);
    const databaseId = intent.databaseId.toLowerCase();
    const bucket = this.config.blobBuckets[jurisdiction];
    if (typeof bucket !== "string" || !BUCKET.test(bucket)) throw unavailable();
    const moduleDigest = await this.moduleDigest();
    const metadata = {
      main_module: "tenant.js",
      compatibility_date: "2026-11-01",
      bindings: tenantWorkerBindings(databaseId, jurisdiction, bucket),
      exports: { UserDO: { type: "durable-object", storage: "sqlite" } },
    };
    const body = new FormData();
    body.set("metadata", new Blob([JSON.stringify(metadata)], { type: "application/json" }), "metadata.json");
    body.set("tenant.js", new Blob([this.config.module], { type: "application/javascript+module" }), "tenant.js");
    const url = `https://api.cloudflare.com/client/v4/accounts/${this.config.accountId}/workers/dispatch/namespaces/${this.config.dispatchNamespace}/scripts/${scriptName}`;
    let response: Response;
    try {
      response = await this.fetchFn(url, {
        method: "PUT",
        headers: { authorization: `Bearer ${this.config.apiToken}` },
        body,
        // A redirect may not send the account credential to another endpoint.
        redirect: "error",
      });
    } catch {
      throw new FailClosed(
        503,
        "tenant_worker_upload_failed",
        "tenant Worker upload could not reach the management API",
      );
    }
    // Provider bodies can contain arbitrary diagnostics; do not echo them or
    // mint a receipt on a 2xx envelope carrying failure/missing identity.
    const envelope = (await response.json().catch(() => null)) as {
      success?: unknown;
      result?: { id?: unknown };
    } | null;
    if (!response.ok || envelope?.success !== true || envelope.result?.id !== scriptName) {
      throw new FailClosed(
        503,
        "tenant_worker_upload_failed",
        "tenant Worker upload was not acknowledged for the expected script",
      );
    }
    return { tenantId, databaseId, jurisdiction, scriptName, moduleDigest };
  }
}

/** No production API call is possible until every control-plane binding is
 * explicitly configured. Tenant scripts never receive these bindings. */
export function tenantWorkerUploaderFromEnv(env: TenantWorkerUploadEnv): TenantWorkerUploader | null {
  if (env.TENANT_WORKER_UPLOADER) return env.TENANT_WORKER_UPLOADER;
  if (
    !env.WFP_PROVISIONING_ACCOUNT_ID ||
    !env.WFP_PROVISIONING_API_TOKEN ||
    !env.TENANT_WORKER_DISPATCH_NAMESPACE ||
    !env.TENANT_WORKER_MODULE ||
    !env.TENANT_WORKER_BLOB_BUCKETS
  )
    return null;
  let buckets: unknown;
  try {
    buckets = JSON.parse(env.TENANT_WORKER_BLOB_BUCKETS);
  } catch {
    throw unavailable();
  }
  if (typeof buckets !== "object" || buckets === null || Array.isArray(buckets)) throw unavailable();
  return new CloudflareTenantWorkerUploader({
    accountId: env.WFP_PROVISIONING_ACCOUNT_ID,
    apiToken: env.WFP_PROVISIONING_API_TOKEN,
    dispatchNamespace: env.TENANT_WORKER_DISPATCH_NAMESPACE,
    module: env.TENANT_WORKER_MODULE,
    blobBuckets: buckets as Partial<Record<Jurisdiction, string>>,
  });
}
