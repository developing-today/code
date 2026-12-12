/** Code-only hosted collector composition. Registry rows must already come from
 * an authoritative source; this factory never invents or seeds them. Central
 * active tenancy chooses the jurisdiction; missing bindings never fall back.
 * Token and DO adapters remain explicitly injected until their deployment is wired. */
import type { CollectorDeps } from "./collector.ts";
import { asyncCollectorStore } from "./store.ts";
import { createD1TenantJurisdictionResolver } from "../tenant-routing.ts";
import { d1AtomicDb, type D1DatabaseLike, type D1AtomicDatabaseLike } from "../tenant-store/d1.ts";
import type { AsyncAtomicSqlDb } from "../tenant-store/atomic.ts";

export interface HostedCollectorEnvironment {
  TENANCY_DB?: D1DatabaseLike;
  PM_TENANT_US_D1?: D1DatabaseLike;
  PM_TENANT_EU_D1?: D1DatabaseLike;
  PM_TENANT_FEDRAMP_D1?: D1DatabaseLike;
}

export type HostedCollectorConfiguration = Pick<
  CollectorDeps,
  "tokens" | "fetchFn" | "ingestDoFor" | "boardDoFor" | "now"
> & {
  /** Explicit active hosted binding in central tenancy, not a jurisdiction hint. */
  bindingId: string;
};

function supportsAtomicBatch(database: D1DatabaseLike): database is D1AtomicDatabaseLike {
  return "batch" in database && typeof database.batch === "function";
}

export interface HostedCollectorComposition {
  collector: CollectorDeps;
  /** Same active-tenancy-selected store, with the D1 atomic batch capability. */
  atomicDb: AsyncAtomicSqlDb;
}

export async function createHostedCollectorComposition(
  env: HostedCollectorEnvironment,
  configuration: HostedCollectorConfiguration,
): Promise<HostedCollectorComposition> {
  if (typeof configuration.bindingId !== "string" || configuration.bindingId.trim().length === 0) {
    throw new Error("hosted collector binding identity is required");
  }
  for (const name of ["tokens", "fetchFn", "ingestDoFor", "boardDoFor"] as const) {
    if (typeof configuration[name] !== "function") throw new Error(`hosted collector ${name} adapter is required`);
  }
  if (!env.TENANCY_DB) throw new Error("hosted collector central tenancy is not configured");
  const jurisdiction = await createD1TenantJurisdictionResolver(env.TENANCY_DB)(configuration.bindingId);
  if (jurisdiction === null) throw new Error("hosted collector tenant is unresolved");
  const database = {
    us: env.PM_TENANT_US_D1,
    eu: env.PM_TENANT_EU_D1,
    fedramp: env.PM_TENANT_FEDRAMP_D1,
  }[jurisdiction];
  if (!database) throw new Error("hosted collector tenant store is not configured");
  if (!supportsAtomicBatch(database)) throw new Error("hosted collector requires atomic D1 batch support");
  const atomicDb = d1AtomicDb(database);
  return {
    atomicDb,
    collector: {
      store: asyncCollectorStore(atomicDb),
      tokens: configuration.tokens,
      fetchFn: configuration.fetchFn,
      ingestDoFor: configuration.ingestDoFor,
      boardDoFor: configuration.boardDoFor,
      now: configuration.now,
    },
  };
}
