// #34301. Stateful session host only. The front door owns credentials.
// The receiver owns this separate registry handle and the admitted roster.
import { GraphSessionReceiver, type GraphSocketGrant } from "./graph-session-service.ts";
import { parseBindingId } from "./routing.ts";
import { TenancyRegistry, type RegistryBinding, type TenancyDatabase } from "./tenancy-registry.ts";
import type { WorldCallerContextConfig } from "./world-caller-context.ts";

export interface TenantGraphGrant extends Omit<GraphSocketGrant, "verifyTenant"> {
  // Pin the key from the independently verified membership record.
  readonly irohId: string;
}

type Lease = {
  current(row: RegistryBinding | null): boolean;
  retire(): void;
};

export function tenantGraphReceiver(config: WorldCallerContextConfig, database: TenancyDatabase) {
  if (typeof database?.prepare !== "function") throw new Error("missing graph tenancy registry");
  const registry = new TenancyRegistry(database);
  const receiver = new GraphSessionReceiver(config);
  const leases = new Map<string, Set<Lease>>();
  return Object.freeze({
    get pending() {
      return receiver.pending;
    },
    fetch: (request: Request) => receiver.fetch(request),
    // Private host notification, never a Worker route. Snapshot before
    // the read so a delayed result cannot retire a subsequent admission.
    async revalidate(bindingId: string) {
      const selected = [...(leases.get(parseBindingId(bindingId)) ?? [])];
      if (!selected.length) return 0;
      let row: RegistryBinding | null;
      try {
        row = await registry.binding(bindingId);
      } catch (error) {
        for (const lease of selected) lease.retire();
        throw error;
      }
      let retired = 0;
      for (const lease of selected) {
        if (!leases.get(bindingId)?.has(lease)) continue;
        try {
          if (lease.current(row)) continue;
        } catch {
          // A failed local roster check cannot keep a stream authorized.
        }
        lease.retire();
        retired++;
      }
      return retired;
    },
    authority(session: { signal: AbortSignal; current(): boolean }) {
      const issuer = receiver.authority(session);
      return Object.freeze({
        issue(grant: TenantGraphGrant) {
          const { bindingId, jurisdiction, irohId, signal } = grant;
          if (typeof irohId !== "string" || !/^[0-9a-f]{64}$/.test(irohId)) {
            throw new Error("missing graph member identity");
          }
          const matches = (row: RegistryBinding | null) =>
            row?.bindingId === bindingId &&
            row.irohId === irohId &&
            row.accountState === "active" &&
            row.bindingStatus === "active" &&
            row.tenantState === "active" &&
            row.tenantJurisdiction === jurisdiction;
          return issuer.issue(
            {
              bindingId,
              jurisdiction,
              signal,
              current: () => grant.current(),
              open: (channel, live, retirePair) => grant.open(channel, live, retirePair),
              verifyTenant: async () => matches(await registry.binding(bindingId)),
            },
            (lifetime, retire) => {
              const group = leases.get(bindingId) ?? new Set<Lease>();
              const lease = {
                current: (row: RegistryBinding | null) =>
                  matches(row) && session.current() === true && grant.current() === true,
                retire,
              };
              leases.set(bindingId, group);
              group.add(lease);
              lifetime.addEventListener(
                "abort",
                () => {
                  group.delete(lease);
                  if (!group.size) leases.delete(bindingId);
                },
                { once: true },
              );
            },
          );
        },
      });
    },
  });
}
