// Admission selectors can narrow an exact operation, never select a new
// object by name. Guest requests still carry just the operation and ref.
import { paymentOp, paymentScope, paymentKey, paymentTerms } from "./currency-scope.mjs";
import { scopePattern } from "./conditions.mjs";
import { check } from "./instrument.mjs";

const own = (object, names) => object && Object.getPrototypeOf(object) === Object.prototype &&
  Object.keys(object).length === names.length && names.every(key => Object.hasOwn(object, key));
const positive = n => Number.isSafeInteger(n) && n > 0;
export const keyOf = scope => paymentOp(scope.op) ? paymentKey(scope) : scope.op === "graph.get" ? scope.ref : scope.op;

function canonical(scope) {
  if (paymentOp(scope?.op)) return paymentScope(scope);
  const graph = scope?.op === "graph.get";
  const terminal = scope?.op === "terminal.sandboxed" || scope?.op === "terminal.direct";
  check(graph ? typeof scope.ref === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(scope.ref)
    : scope?.op === "time.tick" || terminal, "capability");
  const result = graph ? { op: scope.op, ref: scope.ref } : { op: scope.op };
  if (Object.hasOwn(scope, "namespace") || Object.hasOwn(scope, "path")) {
    check(graph, "capability");
    try {
      scopePattern(scope.namespace);
      scopePattern(scope.path);
    } catch { check(false, "capability"); }
    result.namespace = scope.namespace;
    result.path = scope.path;
  }
  if (Object.hasOwn(scope, "maxUses")) {
    check(positive(scope.maxUses), "capability");
    result.maxUses = scope.maxUses;
  }
  if (Object.hasOwn(scope, "expires")) {
    check(positive(scope.expires) && scope.expires <= 8_640_000_000_000_000, "capability");
    result.expires = scope.expires;
  }
  check(own(scope, Object.keys(result)), "capability");
  return Object.freeze(result);
}

export function privileges(input) {
  check(own(input, ["askedFor", "canAskFor", "noAdditional"]) &&
    typeof input.noAdditional === "boolean", "privileges");
  const seen = new Set();
  function zone(items) {
    check(Array.isArray(items) && items.length <= 256, "privileges");
    return Object.freeze(Array.from(items, item => {
      const scope = canonical(item), key = keyOf(scope);
      check(!seen.has(key), "duplicate-scope");
      seen.add(key);
      return scope;
    }));
  }
  return Object.freeze({ askedFor: zone(input.askedFor), canAskFor: zone(input.canAskFor),
    noAdditional: input.noAdditional });
}

// The authority is a synchronous local inventory in the trusted graph
// adapter. A guest string, stale binding or absent proof cannot grant access.
export function activeScope(scope, { app, publisher, buildSha256 }, host, now = Date.now()) {
  if (scope.expires !== undefined && now >= scope.expires) return false;
  if (scope.namespace === undefined) return true;
  try {
    const { op, ref } = scope;
    const graph = host.publicGraph;
    if (typeof graph?.resolve !== "function") return false;
    const location = graph.scopeFor({ app, publisher, buildSha256, op, ref });
    return scopePattern(scope.namespace)(location.namespace) && scopePattern(scope.path)(location.path);
  } catch { return false; }
}

export function ceiling(scope) {
  return scope.namespace !== undefined || scope.maxUses !== undefined || scope.expires !== undefined;
}

export function scopeText(scope, period = "run") {
  if (paymentOp(scope.op)) return paymentTerms(scope);
  return [
    scope.namespace && "Namespace " + scope.namespace + ", path " + scope.path,
    scope.maxUses && "At most " + scope.maxUses + (scope.maxUses === 1 ? " use per " : " uses per ") + period,
    scope.expires && "Until " + new Date(scope.expires).toISOString(),
  ].filter(Boolean).join(" · ");
}
