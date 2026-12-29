// Trusted wallet policy (#32570 / #32571). This classifies prompt grouping
// only. It cannot add an effect, change a request, or authorize an action.
import { check } from "./instrument.mjs";

const policies = new WeakSet();
const required = ok => check(ok, "ride-along-policy");
const text = s => typeof s === "string" && s.length > 0 && s.length <= 256 &&
  !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(s);
const names = ["namespace", "path", "purpose", "currency", "rateType"];
const amounts = ["cap", "cumulativeCap"];
const numbers = ["rateLimit", "rateWindowMs"];
const extra = [...names, ...amounts, ...numbers, "capabilities"];
const fixed = ["publisher", "app", "op", "ref", "maxUses", "expires"];
const numeric = new Set([...amounts, ...numbers, "maxUses", "expires"]);

// Accept only inert data and bound compilation, lookups and pattern work.
function own(record, fields) {
  required(record && Object.getPrototypeOf(record) === Object.prototype);
  const keys = Reflect.ownKeys(record);
  for (const key of keys) {
    const d = Object.getOwnPropertyDescriptor(record, key);
    required(fields.includes(key) && d.enumerable && Object.hasOwn(d, "value"));
  }
  return keys;
}
function list(items) {
  required(Array.isArray(items) && Object.getPrototypeOf(items) === Array.prototype &&
    items.length <= 64 && Reflect.ownKeys(items).length === items.length + 1);
  for (let i = 0; i < items.length; ++i) {
    const d = Object.getOwnPropertyDescriptor(items, i);
    required(d?.enumerable && Object.hasOwn(d, "value"));
  }
  return items;
}
function number(field, value) {
  // Monetary quantities are exact integer minor units, including above 2^53.
  if (amounts.includes(field) && typeof value === "string") {
    required(/^(?:0|[1-9][0-9]{0,38})$/.test(value));
    return BigInt(value);
  }
  required(Number.isSafeInteger(value) && value >= 0 && !Object.is(value, -0));
  return BigInt(value);
}
function segments(s) {
  required(text(s) && !s.includes("\\"));
  const parts = s.split("/");
  required(parts.every(p => p && p !== "." && p !== ".."));
  return parts;
}

// A trailing * stays within one segment. A final ** spans whole segments.
// No regular expressions or backtracking over user patterns.
function pattern(s) {
  const parts = segments(s);
  const rest = parts.at(-1) === "**";
  if (rest) parts.pop();
  required(parts.every(p => !p.slice(0, -1).includes("*")));
  return value => {
    const actual = value.split("/");
    return (rest ? actual.length >= parts.length : actual.length === parts.length) &&
      parts.every((p, i) => p.endsWith("*") ? actual[i].startsWith(p.slice(0, -1)) : actual[i] === p);
  };
}

// Admission selectors use exactly the same bounded segment grammar as
// user policy. Inventory entries must be concrete canonical paths.
export function scopePattern(value) {
  const match = pattern(value);
  return actual => {
    segments(actual);
    return !actual.includes("*") && match(actual);
  };
}

// Unknown is distinct from false. In particular, negating an unknown
// currency or cap must never turn it into evidence for sharing a prompt.
// Both wallet grouping and payment grants use this bounded three-valued
// predicate language. Each caller supplies its own trusted attributes and
// interprets a match. Payment fields do not extend the prompt vocabulary.
export function conditionPredicates({ strings = [], quantities = [], sets = [] } = {}) {
  let remaining = 256;
  function predicate(node, depth) {
    required(depth <= 8 && --remaining >= 0);
    const keys = own(node, ["all", "any", "not", "field", "is", "like", "lte", "gte"]);
    if (keys.length === 1) {
      if (keys[0] === "not") {
        const child = predicate(node.not, depth + 1);
        return data => {
          const result = child(data);
          return result === null ? null : !result;
        };
      }
      const all = keys[0] === "all";
      required(all || keys[0] === "any");
      const children = list(node[keys[0]]).map(n => predicate(n, depth + 1));
      required(children.length);
      return data => {
        let result = all;
        for (const child of children) {
          const match = child(data);
          if (match === !all) return !all;
          if (match === null) result = null;
        }
        return result;
      };
    }
    const { field } = node;
    required(keys.length === 2 && keys.includes("field") &&
      (extra.includes(field) || fixed.includes(field) || strings.includes(field) ||
        quantities.includes(field) || sets.includes(field)));
    const op = keys.find(k => k !== "field"), value = node[op];
    let match;
    if (numeric.has(field) || quantities.includes(field)) {
      required(["is", "lte", "gte"].includes(op));
      const bound = number(quantities.includes(field) ? "cap" : field, value);
      match = n => op === "is" ? n === bound : op === "lte" ? n <= bound : n >= bound;
    } else {
      required(["is", "like"].includes(op) && text(value));
      match = op === "like" ? pattern(value) : v => v === value;
    }
    return data => !Object.hasOwn(data, field) ? null :
      field === "capabilities" || sets.includes(field) ? data[field].some(match) : match(data[field]);
  }
  return node => predicate(node, 1);
}

function compile(rules) {
  const predicate = conditionPredicates();
  return list(rules).map(rule => {
    required(own(rule, ["when", "effect"]).length === 2);
    const { effect } = rule;
    required(["share", "separate", "block"].includes(effect));
    return { effect, test: predicate(rule.when) };
  });
}

export function rideAlongPolicy({ user, rules = [], attributes }) {
  required(text(user) && user.length <= 128 && (attributes === undefined || typeof attributes === "function"));
  const conditions = compile(rules);
  function classify({ scope, maxUses, expires }, { app, publisher, buildSha256 }) {
    try {
      const { op, ref } = scope;
      required(text(app) && text(publisher) && text(op));
      const data = { app, publisher, op, maxUses: number("maxUses", maxUses), expires: number("expires", expires) };
      if (ref !== undefined) {
        required(text(ref));
        data.ref = ref;
      }
      // The lookup key excludes all app-supplied explanations and metadata.
      const metadata = attributes ? attributes(Object.freeze({ app, publisher, buildSha256, op, ref })) : {};
      for (const field of own(metadata, extra)) {
        const value = metadata[field];
        if (numeric.has(field)) data[field] = number(field, value);
        else if (field === "capabilities") {
          required(list(value).every(text));
          data[field] = [...value];
        } else {
          required(text(value));
          if (field === "path") segments(value);
          data[field] = value;
        }
      }
      if (op === "currency.charge" || op === "currency.balance.read") {
        // These fields are projected by the host from the signed record.
        required(text(scope.currency));
        data.currency = scope.currency;
        if (op === "currency.charge") {
          if (scope.purpose !== undefined) {
            // The verified charge scope and any host policy must agree.
            required(text(scope.purpose) && (data.purpose === undefined || data.purpose === scope.purpose));
            data.purpose = scope.purpose;
          }
          if (scope.rateLimit !== undefined || scope.rateWindowMs !== undefined) {
            required(Object.hasOwn(data, "rateLimit") === Object.hasOwn(data, "rateWindowMs"));
            for (const field of numbers) {
              const value = number(field, scope[field]);
              required(value > 0n && (data[field] === undefined || data[field] === value));
              data[field] = value;
            }
          }
          data.cap = number("cap", scope.per_tx);
          data.cumulativeCap = number("cumulativeCap", scope.total);
        }
      }
      required(Object.hasOwn(data, "rateLimit") === Object.hasOwn(data, "rateWindowMs") &&
        (!Object.hasOwn(data, "rateWindowMs") || data.rateWindowMs > 0n));
      let share = false, separate = false;
      for (const { effect, test } of conditions) {
        const match = test(data);
        if (match === false) continue;
        // Restrictions win regardless of rule order. Missing evidence can
        // never waive a restriction or satisfy a positive sharing rule.
        if (effect === "block") return "block";
        if (effect === "separate") separate = true;
        if (effect === "share" && match === true) share = true;
      }
      return share && !separate ? "share" : "separate";
    } catch { return "block"; }
  }
  const policy = Object.freeze({ user, classify });
  policies.add(policy);
  return policy;
}

export function checkRideAlong(policy, user) {
  required(policy === undefined || (policies.has(policy) && policy.user === user));
}
