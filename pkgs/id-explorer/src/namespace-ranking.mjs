// #32463. This private resolver consumes the reader's already-authorized
// catalog view. It has no I/O, ambient clock, write capability or authority
// to attest a binding. Do not publish a reader's personalized score trace.
import { splitName, versionRank } from "./graph-names.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { stableId } from "./namespace-registry.mjs";

const day = 86_400_000;
const graphId = value => typeof value === "string" && stableId.test(value);
const instant = value => Number.isSafeInteger(value) && value >= 0 && !Object.is(value, -0);
const ascii = (a, b) => a < b ? -1 : a > b ? 1 : 0;
const printable = (text, length) => typeof text === "string" && text.length <= length && text.trim().length > 0 &&
  !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(text);

function check(ok) {
  if (!ok) throw Object.assign(Error("Invalid namespace ranking"), { code: "ranking" });
}

function keys(record) {
  check(record && [Object.prototype, null].includes(Object.getPrototypeOf(record)));
  const names = Reflect.ownKeys(record);
  for (const name of names) {
    const d = Object.getOwnPropertyDescriptor(record, name);
    check(typeof name === "string" && d?.enumerable && Object.hasOwn(d, "value"));
  }
  return names;
}

function request(input) {
  check(keys(input).every(key => ["name", "kind", "signature", "namespace"].includes(key)));
  const { name, kind = null, signature = null, namespace = null } = input;
  check((namespace === null || graphId(namespace)) && typeof name === "string" &&
    splitName((namespace ?? "u-" + "0".repeat(64)) + "/" + name)?.path === name &&
    (kind === null || printable(kind, 128)) && (signature === null || printable(signature, 1024)));
  return Object.freeze({ name, kind, signature, namespace });
}

function basis({ mode, asOf, state = null, precisionMs = null }) {
  check(["deterministic", "snapshot", "live"].includes(mode) && instant(asOf));
  check(mode === "live" ? state === null : graphId(state));
  check(mode === "snapshot" ? instant(precisionMs) && precisionMs > 0 : precisionMs === null);
  return { mode, asOf, state, precisionMs };
}

// Integer features use thousandths. A count reaches half scale at its
// named pivot and approaches 1000. Unknown observations stay null and
// contribute zero, including unobserved history on a foreign mirror.
function scale(n, pivot) {
  if (n == null) return null;
  check(instant(n));
  return Math.round(1000 * n / (n + pivot));
}

function flag(value) {
  if (value == null) return null;
  check(typeof value === "boolean");
  return value ? 1000 : 0;
}

function elapsed(at, then) {
  if (then == null) return null;
  check(instant(then) && then <= at);
  return at - then;
}

function fresh(at, then, period) {
  const age = scale(elapsed(at, then), period);
  return age === null ? null : 1000 - age;
}

// The host maps user identities to scoped graph IDs. Count each once,
// discounting new and inactive users independently. No IDs leave here.
function usage(users, at) {
  if (users == null) return null;
  check(Array.isArray(users));
  const seen = new Map();
  let total = 0;
  for (const user of users) {
    check(graphId(user?.id) && instant(user.firstSeen) && instant(user.activity));
    const prior = seen.get(user.id);
    if (prior) {
      check(prior.firstSeen === user.firstSeen && prior.activity === user.activity);
      continue;
    }
    seen.set(user.id, user);
    total += 200 + Math.round(0.4 * scale(elapsed(at, user.firstSeen), 365 * day)) +
      Math.round(0.4 * scale(user.activity, 20));
  }
  return scale(total, 10_000);
}

// Some social-graph adapters have already scoped the delegation to this
// query. Others expose verified category and namespace path areas. Keep
// the same segment boundary as the authorization layer, without issuing
// rights or inspecting any unverified grant here.
function delegated({ social, item, query }) {
  if (social.delegations == null) return flag(social.delegated);
  check(Array.isArray(social.delegations));
  let matched = false;
  for (const scope of social.delegations) {
    check(keys(scope).length === 2);
    const { kind, prefix } = scope;
    check((kind === null || printable(kind, 128)) && typeof prefix === "string" &&
      (!prefix || splitName(item.namespace + "/" + prefix)?.path === prefix));
    if ((kind === null || kind === item.kind) &&
        (!prefix || query.name === prefix || query.name.startsWith(prefix + "/"))) matched = true;
  }
  return flag(matched);
}

const metrics = Object.freeze({
  own: ({ social }) => flag(social.own),
  verifiedTrusted: ({ facts, social }) => flag(facts.verified) ? flag(social.trusted) : 0,
  delegated,
  trustedFriend: ({ social }) => flag(social.trustedFriend),
  friend: ({ social }) => flag(social.trustedFriend) || flag(social.friend),
  contact: ({ social }) => flag(social.contact),
  uniqueUsers: ({ social, at }) => usage(social.users, at),
  delegateFriend: ({ social }) => flag(social.delegateFriend),
  nameLength: ({ facts }) => scale(facts.nameLength ?? facts.length, 16),
  age: ({ facts, at }) => scale(elapsed(at, facts.firstPublished), 365 * day),
  edits: ({ facts }) => scale(facts.edits, 20),
  recency: ({ facts, at }) => fresh(at, facts.latestEdit, 30 * day),
  recentEdits: ({ facts, at }) => {
    if (facts.editTimes == null) return null;
    check(Array.isArray(facts.editTimes));
    let recent = 0;
    for (const time of facts.editTimes) {
      check(instant(time) && time <= at);
      if (time > at - 30 * day) recent++;
    }
    return scale(recent, 10);
  },
  reverts: ({ facts, social }) => scale(Object.hasOwn(social, "reverts") ? social.reverts : facts.reverts, 5),
  comments: ({ social }) => scale(social.comments, 20),
  links: ({ social }) => scale(social.links, 20),
  version: ({ version }) => version,
  date: ({ at, item }) => fresh(at, item.created, 365 * day),
  lookalike: ({ facts }) => scale(facts.similarity?.lookalikes, 1),
  disputed: ({ facts }) => facts.freeze === "control" ? 1000 :
    facts.annotations == null ? null : flag(facts.annotations.length > 0),
  dormant: ({ facts }) => flag(facts.dormant),
});

export const RANK_SIGNALS = Object.freeze(Object.keys(metrics));

// Extensions are host functions pinned with the policy and complete
// state. A new metric needs a name and weight, no comparator changes.
function policy(weights, extensions = {}) {
  check(graphId(weights?.version));
  const extra = keys(extensions).sort(ascii);
  for (const key of extra) check(/^[a-z][a-zA-Z0-9]{0,63}$/.test(key) &&
    !(key in metrics) && typeof extensions[key] === "function");
  const names = [...RANK_SIGNALS, ...extra];
  check(keys(weights.values).length === names.length);
  return names.map(signal => {
    const weight = weights.values[signal];
    check(Object.hasOwn(weights.values, signal) && Number.isSafeInteger(weight) &&
      !Object.is(weight, -0) && Math.abs(weight) <= 1_000_000);
    return { signal, weight, measure: metrics[signal] ?? extensions[signal] };
  });
}

function eligible(candidate, query, scope, options) {
  // admit is a trusted synchronous verifier over the exact binding and
  // target. Visibility, retraction, privilege and required closure checks
  // must succeed here before any popularity or social data is accessed.
  if (options.admit(candidate, query) !== true) return null;
  const { namespace, era, bindingEra = era, binding, target, name, kind, signature = null, version, created, signals } = candidate;
  const { ceiling = "public" } = options;
  if (name !== query.name || (query.namespace !== null && namespace !== query.namespace) ||
    (query.kind !== null && query.kind !== kind) || (query.signature !== null && query.signature !== signature)) return null;
  if (!signals || signals.revoked || signals.lapsed || signals.freeze === "full" ||
    !canReadNamespace(signals.classification, ceiling) ||
    signals.namespace !== namespace || signals.era !== era) return null;
  const { home, canonical, asOf } = signals;
  check([namespace, era, bindingEra, binding, target].every(graphId) && typeof home === "string" && /^[0-9a-f]{64}$/.test(home) &&
    printable(kind, 128) && (signature === null || printable(signature, 1024)) &&
    versionRank(version) !== null && instant(created) && created <= scope.asOf &&
    instant(asOf) && asOf <= scope.asOf && typeof canonical === "boolean");
  if (scope.mode === "snapshot") check(scope.asOf - asOf <= scope.precisionMs);
  if (signals.mirror === true) {
    if (signals.readOnly !== true || signals.classification !== "public" || !graphId(signals.registration) ||
        !instant(signals.issued) || signals.issued > scope.asOf || !instant(signals.expires) ||
        scope.asOf >= signals.expires || canonical) return null;
  }
  if (canonical !== (signals.claimClass === "reserved") ||
    (canonical && (signals.classification !== "public" || options.canonical?.(candidate, query) !== true))) return null;
  return { item: Object.freeze({ namespace, era, bindingEra, home, target, binding, kind, signature, version, created }),
    facts: signals, social: canonical || query.namespace !== null ? null : candidate.social ?? {}, canonical };
}

function order(a, b) {
  return b.score - a.score || ascii(a.home, b.home) || ascii(a.namespace, b.namespace) ||
    ascii(a.binding, b.binding) || ascii(a.target, b.target);
}

function score(row, version, query, at, rules) {
  const context = Object.freeze({ item: row.item, facts: row.facts, social: row.social, query, at, version });
  let score = 0;
  const contributions = rules.map(({ signal, weight, measure }) => {
    const value = measure(context);
    check(value === null || (instant(value) && value <= 1000));
    const points = (value ?? 0) * weight || 0;
    score += points;
    check(Number.isSafeInteger(score));
    if (row.social?.publicInteractions && ["uniqueUsers", "comments", "links"].includes(signal))
      return Object.freeze({ signal, weight, value, points, source: "public-interactions" });
    return Object.freeze({ signal, weight, value, points });
  });
  return Object.freeze({ ...row.item, score, contributions: Object.freeze(contributions) });
}

export function rankNamespaces(input, candidates, options) {
  const query = request(input), scope = basis(options);
  check(Array.isArray(candidates) && typeof options.admit === "function");
  const explicit = query.namespace !== null;
  const rules = explicit ? [] : policy(options.weights, options.extensions);
  const seen = new Set(), rows = [], versions = new Set();
  let canonical = null;
  for (const candidate of candidates) {
    const row = eligible(candidate, query, scope, options);
    if (!row) continue;
    check(!seen.has(row.item.binding));
    seen.add(row.item.binding);
    if (row.canonical) {
      check(canonical === null);
      canonical = row;
    } else rows.push(row);
    if (row.item.version && !row.canonical) versions.add(versionRank(row.item.version));
  }
  // Explicit resolution consumes a single head selected by the binding
  // authority. Ambiguous input cannot turn it into an implicit global vote.
  check(!explicit || seen.size <= 1);
  // Version is a relative signal over eligible distinct numeric versions.
  // Equivalent spellings (1 and 1.0.0) tie. Unversioned candidates get 0.
  const ordinal = new Map([...versions].sort(ascii).map((v, i) => [v, Math.round(1000 * (i + 1) / versions.size)]));
  const ranked = rows.map(row => score(row, ordinal.get(versionRank(row.item.version)) ?? 0,
    query, scope.asOf, rules)).sort(order);
  if (canonical) ranked.unshift(score(canonical, 0, query, scope.asOf, []));
  const winner = ranked[0] ?? null;
  const via = !winner ? "missing" : canonical ? "server-canonical" : explicit ? "explicit" : "ranked";
  const tied = via === "ranked" && ranked.length > 1 && winner.score === ranked[1].score;
  const trace = Object.freeze({
    schema: "id.namespace.ranking/v1", ...scope, via, explicit,
    weights: explicit ? null : options.weights.version,
    winner: winner?.binding ?? null, target: winner?.target ?? null,
    tied, tieBreak: tied ? "ascii-home-namespace-binding-target" : null,
  });
  return Object.freeze({ winner, ranked: Object.freeze(ranked), trace });
}
