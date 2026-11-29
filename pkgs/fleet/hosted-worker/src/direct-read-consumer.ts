// The bulk-consumer half of the direct-Turso Metadata read path
// (#12592; design §3.3). src/direct-read.ts is the token half — the
// mint and the scope inspector. This module is the consumer half: a
// MetadataStore whose reads travel the direct path — Hrana pipeline
// calls against the metadata DB's sqld endpoint, authorized by one
// minted direct-read token — so a high-volume consumer (the
// collector, whose read path is the query surface in src/query.ts)
// can run its real query load without REST-per-query through the
// service, exactly the shape §3.3 rule 1 exists for.
//
// PRUDENCE, enforced here, not merely documented:
//   - Connect only on "ok". Before the first query, the store runs
//     the scope inspector over its token (the check direct-read.ts
//     describes: "a bulk consumer connects only on ok") and refuses
//     — before any byte reaches the DB — a token the inspector
//     refuses, or one minted for a different account than the
//     consumer's. The inspector's reason rides the refusal.
//   - Tenancy is scoped twice. The list/get SQL binds the token's
//     binding_id, AND every decoded row is re-checked against it
//     before it is served: a misbehaving or misconfigured server
//     cannot leak another tenancy's rows through this store. A row
//     for another account reads as absent, the same posture the
//     inspector takes toward withheld content.
//   - The cross-tenancy seams refuse outright. `list` for any
//     binding but the token's, and `listRepo` (the operator seam,
//     cross-tenancy by design), throw before any query runs.
//   - Writes do not exist here. `insert` throws: a direct-read
//     store has no write path, and the token's `ro` claim means
//     sqld would refuse the write anyway — the store refuses first,
//     with a named code, so the refusal is visible in the caller's
//     own log rather than only in a server response.
//
// The store speaks the metadata store's own dialect: the same
// fleet_metadata table (DDL in src/d1-metadata-stores.ts), the same
// record shape oracle (readMetadataRow), and the same filter
// matcher (matchesMetadataFilter) the D1 store applies, so a filter
// means the same thing over the direct path as over the service's
// store. Rows come back in insertion order (rowid), as the other
// stores return them.
//
// TRANSPORT: the Hrana-over-HTTP pipeline endpoint (POST
// /v2/pipeline), the same wire the live conformance test drives.
// The endpoint is the metadata DB's own base URL — deployment
// configuration, like the DB ids in DirectReadConfig; the token's
// `id` claim is what binds the credential to that DB server-side.

import type { DirectReadConfig } from "./config.ts";
import { readMetadataRow } from "./d1-metadata-stores.ts";
import { inspectDirectReadToken } from "./direct-read.ts";
import { FailClosed } from "./errors.ts";
import { matchesMetadataFilter, type MetadataFilter, type MetadataRecord, type MetadataStore } from "./stamping.ts";

export interface DirectReadConsumerOptions {
  /** The direct-read configuration the token was minted under. */
  config: DirectReadConfig;
  /** The minted direct-read token (see mintDirectReadToken). */
  token: string;
  /** The tenancy account this consumer runs for. The token must
   *  have been minted for exactly this binding_id. */
  bindingId: string;
  /** Base URL of the metadata DB's sqld endpoint, no trailing
   *  slash (e.g. https://metadata-db.example or, for a namespaced
   *  self-hosted sqld, the namespace's Host-routed URL). */
  endpoint: string;
  /** Injectable transport for tests; defaults to global fetch. */
  fetchImpl?: typeof fetch;
  /** Injectable clock (epoch seconds) for the preflight inspection. */
  now?: () => number;
}

type HranaValue = { type: "null" } | { type: "text"; value: string } | { type: "integer"; value: string };

function hranaArg(value: string | number): HranaValue {
  if (typeof value === "string") return { type: "text", value };
  if (!Number.isSafeInteger(value)) {
    throw new FailClosed(400, "direct_read_bad_arg", "direct-read query arguments must be text or safe integers");
  }
  return { type: "integer", value: String(value) };
}

interface PipelineResult {
  results: {
    type: string;
    response?: { type: string; result?: { rows?: HranaValue[][] }; error?: { message?: string } };
  }[];
}

/**
 * A MetadataStore over the direct-Turso read path. Construct it
 * with a minted token; the first read runs the preflight scope
 * inspection, and every read after it is one pipeline call under
 * that token.
 */
export class DirectReadMetadataStore implements MetadataStore {
  private readonly config: DirectReadConfig;
  private readonly token: string;
  private readonly bindingId: string;
  private readonly endpoint: string;
  private readonly fetchImpl: typeof fetch;
  private readonly now: (() => number) | undefined;
  private preflight: Promise<void> | null = null;

  constructor(options: DirectReadConsumerOptions) {
    this.config = options.config;
    this.token = options.token;
    this.bindingId = options.bindingId;
    this.endpoint = options.endpoint.replace(/\/+$/, "");
    this.fetchImpl = options.fetchImpl ?? fetch;
    this.now = options.now;
  }

  /** The §3.3 gate, run once before the first query: the inspector
   *  must accept the token, and the token's account must be this
   *  consumer's. A refusal here means no query ever ran. The
   *  inspection promise is kept for the store's lifetime — a
   *  refused preflight is not a transient outage — while a token
   *  that expires mid-run is still refused per-request by sqld. */
  private async ready(): Promise<void> {
    this.preflight ??= (async () => {
      const inspection = await inspectDirectReadToken(this.token, this.config, this.now?.());
      if (inspection.status === "refused") {
        throw new FailClosed(
          403,
          "direct_read_token_refused",
          `the direct-read scope inspector refused this consumer's token: ${inspection.reason}`,
        );
      }
      if (inspection.bindingId !== this.bindingId) {
        throw new FailClosed(
          403,
          "direct_read_binding_mismatch",
          "the direct-read token was minted for a different tenancy account than this consumer runs for",
        );
      }
    })();
    return this.preflight;
  }

  /** One pipeline execute under the token. Any sqld refusal (401
   *  expired/invalid, 403 read-only, ...) surfaces as a named
   *  FailClosed carrying the server's HTTP status — the refusal is
   *  the server's, shown, not asserted. */
  private async execute(sql: string, args: (string | number)[]): Promise<HranaValue[][]> {
    await this.ready();
    let response: Response;
    try {
      response = await this.fetchImpl(`${this.endpoint}/v2/pipeline`, {
        method: "POST",
        headers: { authorization: `Bearer ${this.token}`, "content-type": "application/json" },
        body: JSON.stringify({ requests: [{ type: "execute", stmt: { sql, args: args.map(hranaArg) } }] }),
      });
    } catch (error) {
      throw new FailClosed(
        502,
        "direct_read_unreachable",
        `the metadata DB endpoint did not answer: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
    const text = await response.text();
    if (!response.ok) {
      throw new FailClosed(
        502,
        "direct_read_query_refused",
        `sqld refused the direct-read query (HTTP ${response.status}): ${text.slice(0, 200)}`,
      );
    }
    let parsed: PipelineResult;
    try {
      parsed = JSON.parse(text) as PipelineResult;
    } catch {
      throw new FailClosed(502, "direct_read_bad_response", "the metadata DB endpoint returned non-JSON");
    }
    const first = parsed.results?.[0];
    if (!first || first.type !== "ok" || first.response?.type !== "execute") {
      const message = first?.response?.error?.message ?? "unknown pipeline error";
      throw new FailClosed(502, "direct_read_query_refused", `sqld refused the direct-read query: ${message}`);
    }
    return first.response.result?.rows ?? [];
  }

  /** Decode one row and re-check its tenancy: a row whose record
   *  belongs to another account is not this consumer's to serve. */
  private ownRow(row: HranaValue[]): MetadataRecord | null {
    const cell = row[0];
    if (!cell || cell.type !== "text") {
      throw new FailClosed(502, "direct_read_bad_response", "fleet_metadata row did not carry record_json text");
    }
    let record: MetadataRecord;
    try {
      record = readMetadataRow({ record_json: cell.value });
    } catch (error) {
      throw new FailClosed(
        502,
        "direct_read_bad_response",
        `fleet_metadata row is not a metadata record: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
    return record.bindingId === this.bindingId ? record : null;
  }

  async list(bindingId: string, filter: MetadataFilter): Promise<MetadataRecord[]> {
    if (bindingId !== this.bindingId) {
      throw new FailClosed(
        403,
        "direct_read_cross_tenant_refused",
        "a direct-read consumer can only list its own tenancy's rows (design §3.3 rule 2)",
      );
    }
    const rows = await this.execute("SELECT record_json FROM fleet_metadata WHERE binding_id = ? ORDER BY rowid", [
      bindingId,
    ]);
    const out: MetadataRecord[] = [];
    for (const row of rows) {
      const record = this.ownRow(row);
      if (record !== null && matchesMetadataFilter(record, filter)) out.push(record);
    }
    return out;
  }

  async get(repo: string, kind: "issue" | "pr", number: number): Promise<MetadataRecord | null> {
    const rows = await this.execute(
      "SELECT record_json FROM fleet_metadata WHERE repo = ? AND kind = ? AND number = ? AND binding_id = ?",
      [repo, kind, number, this.bindingId],
    );
    const row = rows[0];
    return row ? this.ownRow(row) : null;
  }

  async insert(_record: MetadataRecord): Promise<void> {
    throw new FailClosed(
      403,
      "direct_read_write_refused",
      "the direct-Turso read path never writes (design §3.3 rule 2); writes go through the stamping service",
    );
  }

  async listRepo(_repo: string): Promise<MetadataRecord[]> {
    throw new FailClosed(
      403,
      "direct_read_cross_tenant_refused",
      "the cross-tenancy repo seam is an operator surface; a tenant-scoped direct-read token cannot serve it (design §3.3 rule 2)",
    );
  }
}

/** Open the collector's direct-read store: the consumer wiring in
 *  one call, so call sites name the path they are taking. */
export function openDirectReadMetadataStore(options: DirectReadConsumerOptions): DirectReadMetadataStore {
  return new DirectReadMetadataStore(options);
}
