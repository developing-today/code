// The Durable Object around BlobHolderLedger (#29536, slice 2). One
// object per (jurisdiction, shard), named `<jurisdiction>:<shard>` in
// the jurisdiction-restricted BLOB_HOLDERS namespace by
// routing.blobHolderStub. Only UserDO (upload admit, delete release)
// and the worker's scheduled handler call it, always with the internal
// header below; the front door never routes to it, and strips the
// header from client requests.

import { BlobHolderLedger } from "./blob-holder.ts";
import type { GcPolicy } from "./gc-sweep.ts";
import { type BlobsEnv, FailClosed, type Jurisdiction, SUPPORTED_JURISDICTIONS, blobsBindingFor } from "./routing.ts";

export const HDR_BLOB_HOLDER = "x-blob-holder";
export const BLOB_HOLDER_PATH = "/v1/internal/blob-holders/";

interface SqlStorage {
  exec(query: string, ...params: unknown[]): { toArray(): Record<string, unknown>[] };
}

interface DOState {
  id: { name?: string };
  storage: { sql: SqlStorage };
  blockConcurrencyWhile<T>(fn: () => Promise<T>): Promise<T>;
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "private, no-store" },
  });
}

/** Parse `<jurisdiction>:<shard>`; null when malformed. */
export function parseHolderName(name: string | null | undefined): { jurisdiction: Jurisdiction; shard: string } | null {
  if (typeof name !== "string") return null;
  const m = name.match(/^([a-z]+):([0-9a-f]{2})$/);
  if (!m || !(SUPPORTED_JURISDICTIONS as readonly string[]).includes(m[1])) return null;
  return { jurisdiction: m[1] as Jurisdiction, shard: m[2] };
}

async function body(req: Request): Promise<Record<string, unknown>> {
  let parsed: unknown;
  try {
    parsed = await req.json();
  } catch {
    throw new FailClosed(400, "invalid_body", "request body must be JSON");
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    throw new FailClosed(400, "invalid_body", "request body must be a JSON object");
  }
  return parsed as Record<string, unknown>;
}

function str(value: Record<string, unknown>, key: string): string {
  const raw = value[key];
  if (typeof raw !== "string" || raw.length === 0) {
    throw new FailClosed(400, "invalid_body", `request body field ${key} must be a non-empty string`);
  }
  return raw;
}

export class BlobHolderDO {
  private state: DOState;
  private ledger: BlobHolderLedger | null = null;
  private unavailable: FailClosed | null = null;
  private ready: Promise<void>;
  private gate: Promise<void> = Promise.resolve();
  private pendingOps = 0;
  private completedOps = { admit: 0, release: 0, sweep: 0, backfill: 0, promote: 0 };

  /** `overrides.policy` exists for tests (a zero grace); the
   *  platform constructs the object with two arguments. */
  constructor(state: DOState, env: BlobsEnv, overrides: { policy?: Partial<GcPolicy> } = {}) {
    this.state = state;
    this.ready = state.blockConcurrencyWhile(async () => {
      const name = parseHolderName(state.id.name);
      if (name === null) {
        this.unavailable = new FailClosed(503, "blob_holder_unavailable", "blob holder object has no valid name");
        return;
      }
      try {
        const ledger = new BlobHolderLedger(this.state.storage.sql, {
          jurisdiction: name.jurisdiction,
          shard: name.shard,
          bucket: blobsBindingFor(env, name.jurisdiction),
          ...(overrides.policy === undefined ? {} : { policy: overrides.policy }),
        });
        ledger.ensureSchema();
        this.ledger = ledger;
      } catch (e) {
        this.unavailable =
          e instanceof FailClosed
            ? e
            : new FailClosed(503, "blob_holder_unavailable", "blob holder failed to initialise");
      }
    });
  }

  /** Admit, release and sweep for one shard never interleave. */
  private async serialized<T>(fn: () => Promise<T>): Promise<T> {
    this.pendingOps++;
    let release!: () => void;
    const next = new Promise<void>((resolve) => {
      release = resolve;
    });
    const prev = this.gate;
    this.gate = prev.then(() => next);
    await prev;
    try {
      return await fn();
    } finally {
      this.pendingOps--;
      release();
    }
  }

  async fetch(req: Request): Promise<Response> {
    await this.ready;
    try {
      if (req.headers.get(HDR_BLOB_HOLDER) !== "1") {
        throw new FailClosed(404, "not_found", "no such route");
      }
      if (this.unavailable !== null) throw this.unavailable;
      const ledger = this.ledger as BlobHolderLedger;
      const path = new URL(req.url).pathname;
      if (!path.startsWith(BLOB_HOLDER_PATH)) throw new FailClosed(404, "not_found", "no such route");
      const route = path.slice(BLOB_HOLDER_PATH.length);
      if (req.method === "GET" && route === "state") {
        return json({
          jurisdiction: ledger.jurisdiction,
          shard: ledger.shard,
          mode: ledger.mode(),
          pendingOps: this.pendingOps,
          completedOps: { ...this.completedOps },
        });
      }
      if (req.method !== "POST") throw new FailClosed(404, "not_found", "no such route");
      if (
        route !== "admit" &&
        route !== "release" &&
        route !== "sweep" &&
        route !== "backfill" &&
        route !== "promote"
      ) {
        throw new FailClosed(404, "not_found", "no such route");
      }
      const input = await body(req);
      return await this.serialized(async () => {
        if (route === "admit") {
          const out = ledger.admit(str(input, "hash"), str(input, "binding"));
          this.completedOps.admit++;
          return json(out);
        }
        if (route === "release") {
          const out = { released: ledger.release(str(input, "hash"), str(input, "binding")) };
          this.completedOps.release++;
          return json(out);
        }
        if (route === "sweep") {
          const limit = input.limit;
          if (limit !== undefined && (typeof limit !== "number" || !Number.isSafeInteger(limit) || limit < 1)) {
            throw new FailClosed(400, "invalid_body", "limit must be a positive integer");
          }
          const out = await ledger.sweep(limit === undefined ? {} : { limit });
          this.completedOps.sweep++;
          return json(out);
        }
        if (route === "backfill") {
          ledger.recordBackfill(str(input, "epoch"));
          this.completedOps.backfill++;
          return json({ mode: ledger.mode() });
        }
        ledger.promote();
        this.completedOps.promote++;
        return json({ mode: ledger.mode() });
      });
    } catch (e) {
      if (e instanceof FailClosed) return json({ error: e.code, message: e.message }, e.status);
      throw e;
    }
  }
}
