// #34301. Stateful session host only. The front door owns credentials.
// The receiver owns this separate registry handle and the admitted roster.
import { GraphSessionReceiver, type GraphSocketGrant } from "./graph-session-service.ts";
import { TenancyRegistry, type TenancyDatabase } from "./tenancy-registry.ts";
import type { WorldCallerContextConfig } from "./world-caller-context.ts";

export interface TenantGraphGrant extends Omit<GraphSocketGrant, "verifyTenant"> {
  // Pin the key from the independently verified membership record.
  readonly irohId: string;
}

export function tenantGraphReceiver(config: WorldCallerContextConfig, database: TenancyDatabase) {
  if (typeof database?.prepare !== "function") throw new Error("missing graph tenancy registry");
  const registry = new TenancyRegistry(database);
  const receiver = new GraphSessionReceiver(config);
  return Object.freeze({
    get pending() {
      return receiver.pending;
    },
    fetch: (request: Request) => receiver.fetch(request),
    authority(session: { signal: AbortSignal; current(): boolean }) {
      const issuer = receiver.authority(session);
      return Object.freeze({
        issue(grant: TenantGraphGrant) {
          const { bindingId, jurisdiction, irohId, signal } = grant;
          if (typeof irohId !== "string" || !/^[0-9a-f]{64}$/.test(irohId)) {
            throw new Error("missing graph member identity");
          }
          return issuer.issue({
            bindingId,
            jurisdiction,
            signal,
            current: () => grant.current(),
            open: (channel, live, retirePair) => grant.open(channel, live, retirePair),
            async verifyTenant() {
              // One joined, uncached read per decision. An active rebind
              // does not transfer an existing document grant to a new key.
              const row = await registry.binding(bindingId);
              return (
                row?.bindingId === bindingId &&
                row.irohId === irohId &&
                row.accountState === "active" &&
                row.bindingStatus === "active" &&
                row.tenantState === "active" &&
                row.tenantJurisdiction === jurisdiction
              );
            },
          });
        },
      });
    },
  });
}
