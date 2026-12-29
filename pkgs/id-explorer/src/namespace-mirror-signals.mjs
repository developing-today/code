// Foreign facts are claims made by a particular home. A verified foreign
// spelling is neither a local reservation nor a verified executable object.
// Keep unobserved foreign history unknown, including after an owner change.
import { canReadNamespace } from "./namespace-policy.mjs";
import { stableId } from "./namespace-registry.mjs";

export class MirrorSignals {
  #federation;
  #registry;
  #trust;

  constructor(federation, registry, trust) {
    this.#federation = federation;
    this.#registry = registry;
    this.#trust = trust;
  }

  async read(namespace, reader) {
    const trust = this.#trust;
    const eligible = () => canReadNamespace("public", trust.ceiling(reader)) &&
      trust.eligible(namespace, reader) === true;
    if (typeof namespace !== "string" || !stableId.test(namespace) || !eligible()) return null;
    const resolve = () => this.#federation.resolve(namespace, "public");
    const candidate = await resolve();
    if (!candidate?.mirror || !candidate.readOnly) return null;
    const proof = candidate.provenance.registration;
    const head = await this.#registry.recognize(proof.entry, proof);
    const current = await resolve();
    if (!current?.mirror || current.registration !== head.id || !eligible() ||
        !this.#registry.current(head.id)) return null;
    const { home, era, normalized, raw, claimClass, issued, expires } = head;
    const name = trust.normalize(raw);
    if (name.normalized !== normalized) return null;
    const primary = claimClass === "primary";
    return Object.freeze({
      namespace, home, era, classification: "public", claimClass, canonical: false,
      mirror: true, readOnly: true, registration: head.id, issued, expires,
      verified: claimClass === "verified", normalized: primary ? null : normalized,
      skeleton: primary ? null : name.skeleton, length: [...normalized].length,
      firstPublished: null, ageMs: null, edits: null, reverts: null, latestEdit: null,
      activity: null, editTimes: null, eras: null, dormant: null, lapsed: null,
      annotations: null, similarity: null, asOf: Date.now(),
    });
  }
}
