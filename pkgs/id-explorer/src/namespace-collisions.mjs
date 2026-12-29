// Rank *claims*, not the objects bound underneath them. The logical
// "claim" refers to the genesis itself. A namespace spelling is Unicode
// data and is never parsed as an executable graph path.
import { rankNamespaces } from "./namespace-ranking.mjs";

export function rankClaims(claims, { facts, social, weights, mode, state, asOf, ceiling, precisionMs }) {
  const originals = new Map(), observations = [];
  for (const item of claims) {
    const { namespace, home, era, normalized, mirror, proof, registration } = item;
    const signals = facts(namespace);
    if (originals.has(namespace) || !signals || signals.home !== home || signals.era !== era ||
      signals.namespace !== namespace || signals.canonical || !!signals.mirror !== mirror ||
      (mirror && signals.registration !== registration) ||
      (signals.claimClass !== "primary" && signals.normalized !== normalized) ||
      signals.claimClass !== item.claimClass || signals.classification !== item.classification ||
      item.normalized !== claims[0].normalized) throw Error("Stale namespace collision");
    originals.set(namespace, item);
    observations.push({ name: "claim", kind: "namespace", namespace, era,
      binding: registration ?? proof, target: namespace, version: "",
      created: item.provenance.claim.event.timestamp, signals, social: social?.(item) });
  }
  const result = rankNamespaces({ name: "claim", kind: "namespace" }, observations, {
    mode, state, asOf, precisionMs, ceiling, weights, admit: item => originals.has(item.namespace),
  });
  if (result.ranked.length !== claims.length) throw Error("Namespace eligibility changed");
  return Object.freeze({ ...result, ordered: Object.freeze(result.ranked.map(row => originals.get(row.namespace))) });
}
