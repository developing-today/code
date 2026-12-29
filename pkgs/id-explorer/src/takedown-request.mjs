// Data checks shared by the private confirmation and the independent
// authenticated intake. Only the catalog verifies standing and evidence.
import { stableId } from "./namespace-registry.mjs";

export const maxTargets = 16, maxEvidence = 32;
export const categories = Object.freeze({
  T1: "Impersonation", T2: "Misattribution of my work",
  T3: "Abuse in my namespace", T4: "Abuse I witnessed",
});

const graph = s => typeof s === "string" && stableId.test(s);

function check(ok) {
  if (!ok) throw Error("takedown-intake-refused");
}

function fields(data, expected) {
  check(data && !Array.isArray(data) && typeof data === "object" && Object.keys(data).sort().join() === expected);
}

export function validateTakedownRequest(event) {
  check(event.operation === "request-takedown");
  fields(event.data, Object.hasOwn(event.data, "copyright") ?
    "copyright,evidence,reason,targets,type" : "evidence,reason,targets,type");
  const { type, reason, targets, evidence } = event.data;
  check(typeof type === "string" && Object.hasOwn(categories, type) && typeof reason === "string" &&
    reason.trim().length && reason.length <= 2048 && !/[\p{Bidi_Control}\u0000]/u.test(reason));
  check(Array.isArray(targets) && targets.length >= 1 && targets.length <= maxTargets);
  const seen = new Set();
  for (const target of targets) {
    fields(target, "id,namespace,scope");
    const { scope, id, namespace } = target;
    check(["object", "binding", "name", "namespace-resolution"].includes(scope) && graph(id) &&
      (graph(namespace) || (scope === "object" && type !== "T3" && namespace === null)) &&
      (scope !== "namespace-resolution" || id === namespace));
    const key = scope + ":" + id + (scope === "object" ? "" : ":" + namespace);
    check(!seen.has(key));
    seen.add(key);
  }
  // A signed reason is the statement itself. Supporting material consists
  // of scoped immutable references, never direct URLs or inline attachments.
  check(Array.isArray(evidence) && evidence.length <= maxEvidence);
  const refs = new Set();
  for (const item of evidence) {
    fields(item, "id,kind");
    check(["provenance", "first-publish", "support"].includes(item.kind) && graph(item.id) && !refs.has(item.id));
    refs.add(item.id);
  }
}
