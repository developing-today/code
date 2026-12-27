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
  /** Optional per-upload timeout in milliseconds (positive safe integer). */
  timeoutMs?: number;
}

/** Per-upload cancellation and timeout overrides. */
export interface TenantWorkerUploadOptions {
  signal?: AbortSignal;
  timeoutMs?: number;
}

/** In-memory operational telemetry for `CloudflareTenantWorkerUploader`. */
export interface TenantWorkerUploadStats {
  uploadsAttempted: number;
  uploadsSucceeded: number;
  uploadsFailed: number;
  uploadsTimedOut: number;
  uploadsAborted: number;
  digestCacheHits: number;
  digestCacheMisses: number;
}

const TEXT_ENCODER = new TextEncoder();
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
  private readonly moduleBytes: Uint8Array;
  private cachedDigest: Promise<string> | null = null;
  private readonly metrics: TenantWorkerUploadStats = {
    uploadsAttempted: 0,
    uploadsSucceeded: 0,
    uploadsFailed: 0,
    uploadsTimedOut: 0,
    uploadsAborted: 0,
    digestCacheHits: 0,
    digestCacheMisses: 0,
  };

  constructor(config: CloudflareTenantWorkerUploaderConfig) {
    if (
      !ACCOUNT_ID.test(config.accountId) ||
      !config.apiToken.trim() ||
      !NAMESPACE.test(config.dispatchNamespace) ||
      !config.module.trim()
    )
      throw unavailable();
    if (config.timeoutMs !== undefined && (!Number.isSafeInteger(config.timeoutMs) || config.timeoutMs <= 0)) {
      throw unavailable();
    }
    // Take a private copy so mutation of the caller's config cannot change an
    // in-flight control-plane operation or redirect its account credential.
    this.config = { ...config, blobBuckets: { ...config.blobBuckets } };
    this.moduleBytes = TEXT_ENCODER.encode(this.config.module);
    this.fetchFn = config.fetch ?? ((input, init) => fetch(input, init));
  }

  /** Snapshot of cumulative operational counters for this uploader instance. */
  stats(): TenantWorkerUploadStats {
    return { ...this.metrics };
  }

  async moduleDigest(): Promise<string> {
    if (this.cachedDigest !== null) {
      this.metrics.digestCacheHits++;
      return this.cachedDigest;
    }
    this.metrics.digestCacheMisses++;
    const pending = crypto.subtle
      .digest("SHA-256", this.moduleBytes as BufferSource)
      .then((digest) => Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join(""))
      .catch((err) => {
        this.cachedDigest = null;
        throw err;
      });
    this.cachedDigest = pending;
    return pending;
  }

  async upload(
    intent: TenantWorkerUploadIntent,
    opts: TenantWorkerUploadOptions = {},
  ): Promise<TenantWorkerUploadReceipt> {
    const tenantId = parseBindingId(intent.tenantId);
    const jurisdiction = parseJurisdiction(intent.jurisdiction);
    const scriptName = tenantWorkerScriptName(intent.databaseId);
    const databaseId = intent.databaseId.toLowerCase();
    const bucket = this.config.blobBuckets[jurisdiction];
    if (typeof bucket !== "string" || !BUCKET.test(bucket)) throw unavailable();
    const timeoutMs = opts.timeoutMs ?? this.config.timeoutMs;
    if (timeoutMs !== undefined && (!Number.isSafeInteger(timeoutMs) || timeoutMs <= 0)) {
      throw unavailable();
    }
    this.metrics.uploadsAttempted++;
    if (opts.signal?.aborted) {
      this.metrics.uploadsAborted++;
      throw new FailClosed(503, "tenant_worker_upload_aborted", "tenant Worker upload was aborted");
    }
    const moduleDigest = await this.moduleDigest();
    const metadata = {
      main_module: "tenant.js",
      compatibility_date: "2026-11-01",
      bindings: tenantWorkerBindings(databaseId, jurisdiction, bucket),
      exports: { UserDO: { type: "durable-object", storage: "sqlite" } },
    };
    const body = new FormData();
    body.set("metadata", new Blob([JSON.stringify(metadata)], { type: "application/json" }), "metadata.json");
    body.set(
      "tenant.js",
      new Blob([this.moduleBytes as BlobPart], { type: "application/javascript+module" }),
      "tenant.js",
    );
    const url = `https://api.cloudflare.com/client/v4/accounts/${this.config.accountId}/workers/dispatch/namespaces/${this.config.dispatchNamespace}/scripts/${scriptName}`;
    let timedOut = false;
    let externallyAborted = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let controller: AbortController | undefined;
    const onExternalAbort = () => {
      externallyAborted = true;
      controller?.abort();
    };
    if (timeoutMs !== undefined || opts.signal !== undefined) {
      controller = new AbortController();
      if (opts.signal !== undefined) {
        opts.signal.addEventListener("abort", onExternalAbort, { once: true });
      }
      if (timeoutMs !== undefined) {
        timer = setTimeout(() => {
          timedOut = true;
          controller?.abort();
        }, timeoutMs);
      }
    }
    let response: Response;
    try {
      const init: RequestInit = {
        method: "PUT",
        headers: { authorization: `Bearer ${this.config.apiToken}` },
        body,
        // A redirect may not send the account credential to another endpoint.
        redirect: "error",
        ...(controller ? { signal: controller.signal } : {}),
      };
      response = await this.fetchFn(url, init);
    } catch {
      if (timedOut) {
        this.metrics.uploadsTimedOut++;
        throw new FailClosed(503, "tenant_worker_upload_timeout", "tenant Worker upload timed out");
      }
      if (externallyAborted || opts.signal?.aborted) {
        this.metrics.uploadsAborted++;
        throw new FailClosed(503, "tenant_worker_upload_aborted", "tenant Worker upload was aborted");
      }
      this.metrics.uploadsFailed++;
      throw new FailClosed(
        503,
        "tenant_worker_upload_failed",
        "tenant Worker upload could not reach the management API",
      );
    } finally {
      if (timer !== undefined) clearTimeout(timer);
      if (opts.signal !== undefined) opts.signal.removeEventListener("abort", onExternalAbort);
    }
    // Provider bodies can contain arbitrary diagnostics; do not echo them or
    // mint a receipt on a 2xx envelope carrying failure/missing identity.
    const envelope = (await response.json().catch(() => null)) as {
      success?: unknown;
      result?: { id?: unknown };
    } | null;
    if (!response.ok || envelope?.success !== true || envelope.result?.id !== scriptName) {
      this.metrics.uploadsFailed++;
      throw new FailClosed(
        503,
        "tenant_worker_upload_failed",
        "tenant Worker upload was not acknowledged for the expected script",
      );
    }
    this.metrics.uploadsSucceeded++;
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
