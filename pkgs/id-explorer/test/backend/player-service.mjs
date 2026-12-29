// Only loaded by the private placement fixture. Use the normal device
// challenge and the custody actor's real durable SQLite database.
import { PublisherAccounts } from "../../src/identity.mjs";
import { backendCapacity } from "../../src/backend/capacity.mjs";
import { placedExecutor } from "../../src/backend/placement.mjs";
import { privateBackendPlayer } from "../../src/backend/private-player.mjs";

export function playerService({ storage, binding, policy, instance, manifest, decision }) {
  const origin = "https://player.test";
  const accounts = new PublisherAccounts(storage);
  const now = () => 0;
  const pool = backendCapacity({ storage, policy, now, allowed: () => true });
  const slot = policy.slots.find(s => s.instance === instance);
  if (slot.host !== "operator") throw Error("Expected remote placement");
  const executor = placedExecutor({ storage, pool, local: { run() { throw Error("Local fallback"); } },
    route: (action, scope) => ["turn", "deliver"].includes(action) && scope.instance === instance &&
      scope.shard === slot.shard && scope.backend === manifest.backend && scope.version === manifest.version ?
      { binding, grant: decision, region: slot.region } : null });
  const world = privateBackendPlayer({ accounts, storage, origin, instance, now, pool, executor,
    artifact: manifest.clients[0],
    authority: {
      admitted: (backend, version) => backend === manifest.backend && version === manifest.version && manifest,
      region: () => slot.region,
      allowed: grant => grant.instance === instance && grant.actor?.kind === "app" &&
        grant.actor.artifact === manifest.clients[0] && ["join", "view", "call", "leave"].includes(grant.action),
    } });
  return request => request.url === origin + "/auth" ? accounts.handle(request) : world.fetch(request);
}
