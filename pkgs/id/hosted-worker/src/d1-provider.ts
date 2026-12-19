// The Cloudflare D1 database provider for tenant provisioning (#15538).
//
// #15538's provisioning line: "tenancy plane creates one D1 database
// per tenant via the Cloudflare API; registry row records `backend =
// d1` + `database_id`". PR #18959 taught TenantOpsDO to record a d1
// tenant's database; this module is the provider that actually creates
// one, behind the existing TenantDatabaseProvider seam.
//
// The rules it keeps, and where they come from:
//
//   - The account-level API token is held only by the tenancy plane,
//     never in a tenant path (#15538, "Credential story"). It reaches
//     this module as a Worker secret binding read inside TenantOpsDO,
//     is sent only in the Authorization header of the three D1
//     management calls below, and is never logged, returned or put in
//     an error message.
//   - Every operation is idempotent, because the state machine
//     retries (tenant-ops.ts). The database name is a pure function of
//     the provisioning request id, so findDatabase is an exact-name
//     lookup; a create that collides with an existing database is
//     reported as a failure and the machine's adoption lookup finds
//     that database. dropDatabase of a database that is already gone
//     succeeds.
//   - Retryable vs permanent follows HTTP: network faults, 408, 429
//     and 5xx are retryable; any other refusal is permanent. The state
//     machine looks for an already-created database before it fails a
//     tenant, so a permanent refusal of a duplicate create still ends
//     in adoption.
//   - The tenant's jurisdiction is the D1 database's jurisdiction. The
//     tenancy vocabulary (us | eu | fedramp) is exactly D1's, so a
//     tenant's data is created inside the boundary its row names.
//
// Endpoints (Cloudflare API reference, read 2026-12-03):
//   POST   /accounts/{account_id}/d1/database          body {name, jurisdiction}
//   GET    /accounts/{account_id}/d1/database?name=…   result[] of {uuid, name, …}
//   DELETE /accounts/{account_id}/d1/database/{uuid}

import { ProviderError, type TenantDatabaseHandle, type TenantDatabaseProvider } from "./tenant-ops.ts";
import type { Jurisdiction } from "./routing.ts";

export const CLOUDFLARE_API_BASE = "https://api.cloudflare.com/client/v4";

/** The name prefix every tenant database carries, so an operator can
 * tell tenant databases from everything else in the account. */
export const TENANT_D1_NAME_PREFIX = "id-tenant-";

export type FetchLike = (input: string, init?: RequestInit) => Promise<Response>;

export interface CloudflareD1ProviderConfig {
  accountId: string;
  /** The account-level API token. Never logged or echoed. */
  apiToken: string;
  fetch?: FetchLike;
  apiBase?: string;
  /** Optional per-request timeout in milliseconds for Cloudflare D1 API calls. */
  timeoutMs?: number;
}

const ACCOUNT_ID = /^[0-9a-f]{32}$/;
const REQUEST_ID = /^tenant-db:([0-9a-z]{1,64})$/;
const DB_ID = /^[0-9a-f-]{1,64}$/i;
const MAX_LOOKUP_PAGES = 20;

/** The D1 database name for a provisioning request id: deterministic,
 * so a retry in any process names the same database. */
export function tenantDatabaseName(requestId: string): string {
  const match = REQUEST_ID.exec(requestId);
  if (match === null) {
    throw new ProviderError("provisioning request id is not a tenant-db request id", false);
  }
  return `${TENANT_D1_NAME_PREFIX}${match[1]}`;
}

interface D1Database {
  uuid?: unknown;
  name?: unknown;
}

interface ResultInfo {
  page?: unknown;
  total_pages?: unknown;
}

interface Envelope {
  success?: unknown;
  result?: unknown;
  result_info?: ResultInfo;
}

function retryableStatus(status: number): boolean {
  return status === 408 || status === 429 || status >= 500;
}

export class CloudflareD1Provider implements TenantDatabaseProvider {
  private readonly accountId: string;
  private readonly apiToken: string;
  private readonly fetchFn: FetchLike;
  private readonly apiBase: string;
  private readonly timeoutMs?: number;

  constructor(config: CloudflareD1ProviderConfig) {
    if (!ACCOUNT_ID.test(config.accountId)) {
      throw new Error("D1 provider: the account id is not a 32-character Cloudflare account id");
    }
    if (config.apiToken === "") {
      throw new Error("D1 provider: no API token is bound");
    }
    if (config.timeoutMs !== undefined && (!Number.isSafeInteger(config.timeoutMs) || config.timeoutMs <= 0)) {
      throw new Error("D1 provider: timeoutMs must be a positive safe integer");
    }
    this.accountId = config.accountId;
    this.apiToken = config.apiToken;
    this.fetchFn = config.fetch ?? ((input, init) => fetch(input, init));
    this.apiBase = (config.apiBase ?? CLOUDFLARE_API_BASE).replace(/\/+$/, "");
    this.timeoutMs = config.timeoutMs;
  }

  private databasesUrl(): string {
    return `${this.apiBase}/accounts/${this.accountId}/d1/database`;
  }

  /** One management call. Returns the parsed envelope on success, or
   * the HTTP status for the caller to interpret; throws ProviderError
   * for network faults and malformed answers. */
  private async call(
    what: string,
    url: string,
    init: { method: string; body?: unknown },
  ): Promise<{ ok: true; envelope: Envelope } | { ok: false; status: number }> {
    let res: Response;
    try {
      const signal =
        this.timeoutMs !== undefined && typeof AbortSignal !== "undefined" && typeof AbortSignal.timeout === "function"
          ? AbortSignal.timeout(this.timeoutMs)
          : undefined;
      res = await this.fetchFn(url, {
        method: init.method,
        headers: {
          authorization: `Bearer ${this.apiToken}`,
          ...(init.body === undefined ? {} : { "content-type": "application/json" }),
        },
        body: init.body === undefined ? undefined : JSON.stringify(init.body),
        ...(signal === undefined ? {} : { signal }),
      });
    } catch {
      throw new ProviderError(`D1 ${what}: the Cloudflare API could not be reached`, true);
    }
    if (!res.ok) return { ok: false, status: res.status };
    let envelope: Envelope;
    try {
      envelope = (await res.json()) as Envelope;
    } catch {
      throw new ProviderError(`D1 ${what}: the Cloudflare API answered with a body that is not JSON`, true);
    }
    if (envelope.success !== true) {
      throw new ProviderError(`D1 ${what}: the Cloudflare API reported failure`, true);
    }
    return { ok: true, envelope };
  }

  private static handle(db: D1Database, what: string): TenantDatabaseHandle {
    if (typeof db.uuid !== "string" || db.uuid === "") {
      throw new ProviderError(`D1 ${what}: the answer carries no database id`, true);
    }
    return { dbId: db.uuid };
  }

  async createDatabase(intent: {
    requestId: string;
    tenantId: string;
    jurisdiction: Jurisdiction;
    backend: string;
  }): Promise<TenantDatabaseHandle> {
    if (intent.backend !== "d1") {
      throw new ProviderError(`D1 provider: cannot create a ${intent.backend} database`, false);
    }
    const name = tenantDatabaseName(intent.requestId);
    const answer = await this.call("create", this.databasesUrl(), {
      method: "POST",
      body: { name, jurisdiction: intent.jurisdiction },
    });
    if (!answer.ok) {
      throw new ProviderError(
        `D1 create: the Cloudflare API refused with HTTP ${answer.status}`,
        retryableStatus(answer.status),
      );
    }
    return CloudflareD1Provider.handle((answer.envelope.result ?? {}) as D1Database, "create");
  }

  async findDatabase(requestId: string): Promise<TenantDatabaseHandle | null> {
    const name = tenantDatabaseName(requestId);
    const baseQuery = `${this.databasesUrl()}?name=${encodeURIComponent(name)}&per_page=100`;
    const matches: D1Database[] = [];
    let page = 1;
    let totalPages = 1;
    for (;;) {
      const url = page === 1 ? baseQuery : `${baseQuery}&page=${page}`;
      const answer = await this.call("lookup", url, { method: "GET" });
      if (!answer.ok) {
        throw new ProviderError(
          `D1 lookup: the Cloudflare API refused with HTTP ${answer.status}`,
          retryableStatus(answer.status),
        );
      }
      const result = answer.envelope.result;
      if (!Array.isArray(result)) {
        throw new ProviderError("D1 lookup: the answer carries no database list", true);
      }
      // The API's name filter is a search, not an equality test: only an
      // exact name is this request's database.
      for (const db of result as D1Database[]) {
        if (db.name === name) matches.push(db);
      }
      if (matches.length > 1) {
        // Names are unique within an account; two answers means the
        // lookup cannot be trusted, so nothing is adopted on a guess.
        throw new ProviderError("D1 lookup: more than one database carries this tenant's name", false);
      }
      const reportedPages = answer.envelope.result_info?.total_pages;
      if (typeof reportedPages === "number" && Number.isSafeInteger(reportedPages) && reportedPages > totalPages) {
        totalPages = reportedPages;
      }
      if (page >= totalPages) break;
      if (page >= MAX_LOOKUP_PAGES) {
        throw new ProviderError("D1 lookup: search exceeded maximum pagination bound", true);
      }
      page++;
    }
    if (matches.length === 0) return null;
    return CloudflareD1Provider.handle(matches[0], "lookup");
  }

  async dropDatabase(dbId: string): Promise<void> {
    if (!DB_ID.test(dbId)) {
      throw new ProviderError("D1 drop: the database id is not a D1 database id", false);
    }
    const answer = await this.call("drop", `${this.databasesUrl()}/${dbId}`, { method: "DELETE" });
    if (answer.ok) return;
    if (answer.status === 404) return; // already gone: an idempotent success
    throw new ProviderError(
      `D1 drop: the Cloudflare API refused with HTTP ${answer.status}`,
      retryableStatus(answer.status),
    );
  }
}

/** The provider TenantOpsDO builds from its Worker bindings: the
 * account id as a plain var and the API token as a secret, each
 * referenced by name. Either one missing, or an account id that is not
 * one, means no provider, and provisioning keeps failing closed. */
export function cloudflareD1ProviderFromEnv(
  env: { D1_PROVISIONING_ACCOUNT_ID?: string; D1_PROVISIONING_API_TOKEN?: string },
  fetchFn?: FetchLike,
): CloudflareD1Provider | null {
  const accountId = env.D1_PROVISIONING_ACCOUNT_ID;
  const apiToken = env.D1_PROVISIONING_API_TOKEN;
  if (!accountId || !apiToken) return null;
  // A malformed account id is a misconfiguration, not a reason to
  // call the API: no provider, so provisioning fails closed.
  if (!ACCOUNT_ID.test(accountId)) return null;
  return new CloudflareD1Provider({ accountId, apiToken, fetch: fetchFn });
}
