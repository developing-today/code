// The hosted backstop's app-facing custody-state surface (#19097).
//
// The hosting-shape contract (book/design/hosting-shapes.md, "Hosted
// backstop / central") obliges this plane: "**Custody vocabulary
// verbatim.** The custody states of research-operations.md — saved /
// pending / accepted / retained-until — are surfaced to apps verbatim,
// never paraphrased into vaguer states." Until this module there was
// no such surface anywhere: the four words occurred only in the book,
// and every `custody` hit in code was key custody (id-core's
// CustodyProfile), a different concept. This module is the surface:
// the vocabulary, the evidence each word requires, and the pure
// derivation from evidence to the one state an app may be shown.
//
// The evidence rows are the client contract of
// book/research/research-operations.md ("What the app may show"):
//   saved          — the selected local adapter completed its
//                    documented commit boundary.
//   pending        — a durable local intent has a target and can be
//                    replayed after restart ("Delivery pending").
//   accepted       — a named accepting peer supplied verifiable
//                    evidence with an operation-specific meaning.
//   retained-until — a valid, scoped commitment binds a peer, object
//                    and time. At expiry the promise is removed; a
//                    signed historical receipt can remain an accurate
//                    record of what was promised.
//
// Everything here is pure: no IO, no clock (the caller supplies the
// observation time), no storage. The Durable Object (user-do.ts,
// GET /v1/custody) is the caller that assembles this plane's evidence
// and applies the derivation. Only erasable TypeScript syntax is
// used (no enums, namespaces or parameter properties) so the tests
// run under `node --experimental-transform-types`.

/** The four custody states, verbatim from research-operations.md.
 * These exact strings are the wire vocabulary: an app is shown one of
 * these words, never a paraphrase ("stored", "delivered", "held"). */
export const CUSTODY_STATES = ["saved", "pending", "accepted", "retained-until"] as const;

/** One of the four verbatim custody words. */
export type CustodyState = (typeof CUSTODY_STATES)[number];

const CUSTODY_STATE_SET: ReadonlySet<string> = new Set(CUSTODY_STATES);

export function isCustodyState(value: unknown): value is CustodyState {
  return typeof value === "string" && CUSTODY_STATE_SET.has(value);
}

/** Parse a word received on the wire. Anything that is not one of the
 * four verbatim states fails closed (null): an unknown word is never
 * mapped onto a vaguer known state. */
export function parseCustodyState(value: unknown): CustodyState | null {
  return isCustodyState(value) ? value : null;
}

/** The evidence a custody derivation reads. Each field is one row of
 * the research-operations.md client contract; a field is set only at
 * the strength of its evidence. */
export interface CustodyEvidence {
  /** The store's documented commit boundary completed for this
   * object's data (the `saved` row). */
  committed: boolean;
  /** A durable intent with a target is outstanding and replayable
   * (the `pending` row). */
  pendingDelivery: boolean;
  /** The named peer that supplied verifiable acceptance evidence
   * (the `accepted` row), or null when no peer has accepted. */
  acceptedBy: string | null;
  /** The time a valid, scoped retention commitment runs until, as an
   * ISO 8601 string (the `retained-until` row), or null when no
   * commitment binds. */
  retainedUntil: string | null;
}

/** The one custody state an app may be shown for an object, with the
 * naming evidence for the two states that carry some: the accepting
 * peer for `accepted`, the commitment's end for `retained-until`.
 * Fields that do not belong to the reported state are null. */
export interface CustodyReport {
  state: CustodyState;
  accepted_by: string | null;
  retained_until: string | null;
}

/**
 * Derive the custody state from evidence, at the strength of the
 * strongest evidence:
 *
 *   retained-until > accepted > pending > saved
 *
 * - A retention commitment that is still valid at `now` reports
 *   `retained-until` and names its end. At expiry the promise is
 *   removed (research-operations.md), so an expired commitment falls
 *   through to the weaker evidence instead of reporting a lapsed
 *   promise as current custody. A commitment whose time does not
 *   parse is not valid evidence and likewise falls through.
 * - Acceptance evidence reports `accepted` and names the peer.
 * - An outstanding durable intent reports `pending`.
 * - A completed commit boundary reports `saved`.
 * - No evidence at all reports null: no state is claimed for an
 *   object nothing is known about (fail closed, never a guess).
 *
 * `now` is an ISO 8601 observation time supplied by the caller; the
 * comparison is lexicographic on the canonical ISO strings the
 * caller supplies, matching how this package compares its other
 * ISO timestamps.
 */
export function custodyReport(evidence: CustodyEvidence, now: string): CustodyReport | null {
  const nowMs = Date.parse(now);
  if (evidence.retainedUntil !== null && !Number.isNaN(nowMs)) {
    const retainedMs = Date.parse(evidence.retainedUntil);
    if (!Number.isNaN(retainedMs) && retainedMs > nowMs) {
      return { state: "retained-until", accepted_by: null, retained_until: evidence.retainedUntil };
    }
  }
  if (evidence.acceptedBy !== null && evidence.acceptedBy.trim().length > 0) {
    return { state: "accepted", accepted_by: evidence.acceptedBy, retained_until: null };
  }
  if (evidence.pendingDelivery) {
    return { state: "pending", accepted_by: null, retained_until: null };
  }
  if (evidence.committed) {
    return { state: "saved", accepted_by: null, retained_until: null };
  }
  return null;
}
