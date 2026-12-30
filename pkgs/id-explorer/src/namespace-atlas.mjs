// Private #32463 input. The scoped Atlas search supplies discovery hints
// only. Reader-specific trust and exact publication identity come from
// the host's independent, verified Atlas projection.
import { atlasSearchResponse } from "./store.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { stableId } from "./namespace-registry.mjs";
import { validPersonID } from "./linked-ids.mjs";

function check(ok) {
  if (!ok) throw Object.assign(Error("Namespace search refused"), { code: "atlas" });
}

export function atlasRanking({ env, permitted, publication }) {
  return async (scope, checkSession) => {
    const { reader, name, origin, ceiling, policy } = scope;
    const service = env?.PM_SEARCH_DOOR_SVC;
    const allowed = () => service === env.PM_SEARCH_DOOR_SVC && permitted(scope) === true;
    check(typeof service?.fetch === "function" && allowed() && name.length <= 256 && name.trim() === name);
    const request = new Request(origin + "/try/store/api/atlas", {
      method: "POST", headers: { origin, "content-type": "application/json", accept: "application/vnd.launchpad.atlas+json" },
      body: JSON.stringify({ q: name, limit: 10, launchpad_user: reader }),
    });
    // Do not pass an external fallback URL, session cookie or client headers.
    const response = await atlasSearchResponse(request,
      { PM_SEARCH_DOOR_SVC: service, ATLAS_DOOR_TOKEN: env.ATLAS_DOOR_TOKEN },
      { id: reader }, { sessionHints: true });
    check(response.ok);
    const { sessions } = await response.json();
    checkSession();
    check(Array.isArray(sessions) && sessions.length <= 10 && allowed());

    // Only a currently trusted ID publication with one independently
    // mapped owner stamp can vote. Never infer a graph key from an ID.
    function stamp(session) {
      const row = publication(session, scope);
      if (row === null) return null;
      check(row && typeof row.then !== "function");
      const { source, sensitivity, excluded, owners, principal, owner, proof, expires } = row;
      if (row.session !== session || row.reader !== reader || row.name !== name || row.policy !== policy ||
          source !== "graph" || excluded !== false || !["public", "internal"].includes(sensitivity) ||
          !canReadNamespace(sensitivity, ceiling) || row.trusted !== true || !validPersonID(owner) ||
          !Array.isArray(owners) || owners.length !== 1 || owners[0] !== principal ||
          typeof principal !== "string" || !/^[0-9a-f]{64}$/.test(principal) ||
          !Number.isSafeInteger(expires) || expires <= Date.now() ||
          typeof proof !== "string" || !stableId.test(proof)) return null;
      const { home, namespace, era, binding, target, path, kind, signature } = row;
      return { owner, proof, expires, principal, sensitivity, home, namespace, era, binding, target, path, kind, signature };
    }
    const observed = sessions.map(stamp);
    return {
      current() {
        return allowed() && sessions.every((session, i) =>
          JSON.stringify(stamp(session)) === JSON.stringify(observed[i]));
      },
      trusted(candidate, matchesOwner) {
        return observed.some(row => row && matchesOwner(row.owner) &&
          ["home", "namespace", "era", "binding", "target", "path", "kind", "signature"]
            .every(key => row[key] === candidate[key]));
      },
    };
  };
}
