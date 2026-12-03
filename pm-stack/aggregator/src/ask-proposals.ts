// #18559 (#1255 v1 slice 2): confirmed action proposals for /ask.
//
// Design contract (doc/2026-12-02T21-58-34Z_design_conversational_layer):
// a write is a single typed proposal, never a command. The proposal
// names ONE target (objectRef), a DashAction kind/verb/payload, the
// cited source item it rests on, and the target version it was made
// against. Rendering or declining a proposal submits nothing; only an
// explicit confirm submits exactly one validated DashAction through
// the existing POST /api/actions contract, with the conversation
// session/turn/proposal IDs recorded as the action's `origin` (never
// the raw transcript). The confirm is idempotent: the clientToken is
// derived deterministically from the origin triple, so a repeated
// confirm replays to the same stored action instead of creating a
// second one. Unsupported verbs, multiple targets, missing citations,
// an unresolvable cited target, and a stale target version are all
// refused with an explanation, before anything is submitted.
//
// This module is pure validation + rendering + the store submit. The
// HTTP policy boundary (IdP write role, Access-derived author,
// outage queueing) stays in server-write-routes.ts, exactly as for
// POST /api/actions; the route hands this module the Access-derived
// author and its own store handle.

import {
  validateNewAction,
  type DashActionKind,
  type DashActionPayload,
  type DashActionVerb,
} from "./actions.ts";
import type { AskSourceRow } from "./ask.ts";
import type { DashAuthor } from "./model.ts";

export interface AskProposal {
  proposalId: string;
  sessionId: string;
  turnId: string;
  /** The registered ask source the cited target was read from. */
  source: string;
  /** The single DashAction target: orch:<id> | gh:<owner/repo#N> | session:<id>. */
  objectRef: string;
  kind: DashActionKind;
  verb: DashActionVerb;
  payload: DashActionPayload;
  /** The cited reason shown before confirmation. */
  why: string;
  /** Canonical refs the proposal rests on; must include the target row's ref. */
  citations: string[];
  /** The cited row's updatedAt at proposal time; confirm re-reads the
   *  row and refuses when it has moved (stale target version). */
  targetUpdatedAt: string | null;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function cleanId(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (trimmed.length === 0 || trimmed.length > 200) return null;
  return trimmed;
}

/** The deterministic idempotency key for a proposal confirm: the same
 *  origin triple always derives the same clientToken, so the action
 *  store's clientToken dedupe makes a repeated confirm a replay, not
 *  a second action. Sanitised to the token contract (no whitespace). */
export function proposalClientToken(proposal: Pick<AskProposal, "sessionId" | "turnId" | "proposalId">): string {
  const raw = `ask-${proposal.sessionId}-${proposal.turnId}-${proposal.proposalId}`;
  return raw.replace(/\s+/g, "-").slice(0, 200);
}

/** Validate an untrusted proposal body against the cited source row
 *  (resolved fresh by the caller through AskService.findRow). Every
 *  refusal names the defect; nothing here submits anything. */
export function validateAskProposal(
  body: unknown,
  row: AskSourceRow | null,
): { ok: true; proposal: AskProposal } | { ok: false; error: string } {
  if (!isRecord(body)) return { ok: false, error: "proposal must be a JSON object" };
  const proposalId = cleanId(body.proposalId);
  if (!proposalId) return { ok: false, error: "proposalId must be a non-empty string" };
  const sessionId = cleanId(body.sessionId);
  if (!sessionId) return { ok: false, error: "sessionId must be a non-empty string" };
  const turnId = cleanId(body.turnId);
  if (!turnId) return { ok: false, error: "turnId must be a non-empty string" };
  const source = cleanId(body.source);
  if (!source) return { ok: false, error: "source must name a registered ask source" };
  // One target only: an array, or a list-shaped string, is a
  // multi-target proposal and v1 refuses it outright.
  if (typeof body.objectRef !== "string" || body.objectRef.trim() === "" || /[,\n]/.test(body.objectRef)) {
    return { ok: false, error: "objectRef must be exactly one target ref (multi-target proposals are refused)" };
  }
  const objectRef = body.objectRef.trim();
  if (typeof body.why !== "string" || body.why.trim() === "") {
    return { ok: false, error: "why must state the cited reason for the proposal" };
  }
  if (!Array.isArray(body.citations) || body.citations.length === 0) {
    return { ok: false, error: "citations must name at least one source ref (missing citations are refused)" };
  }
  const citations: string[] = [];
  for (const citation of body.citations) {
    if (typeof citation !== "string" || citation.trim() === "") {
      return { ok: false, error: "citations must be non-empty ref strings" };
    }
    citations.push(citation.trim());
  }
  if (!row) {
    return {
      ok: false,
      error: `the cited target is not in the "${source}" source read; a proposal can only rest on a cited, resolvable source item`,
    };
  }
  if (!citations.includes(row.ref)) {
    return { ok: false, error: `citations must include the cited source item ${row.ref}` };
  }
  // The DashAction objectRef and the cited row must name the same
  // item: a gh: action targets the row's canonical ref; any other
  // objectRef form must still be cited by that ref.
  if (objectRef.startsWith("gh:") && objectRef.slice(3) !== row.ref) {
    return { ok: false, error: `objectRef ${objectRef} does not name the cited source item ${row.ref}` };
  }
  // Stale target version: when the row carries a version stamp, the
  // proposal must have been made against exactly that stamp.
  const rowUpdatedAt = row.updatedAt ?? null;
  const targetUpdatedAt = body.targetUpdatedAt ?? null;
  if (targetUpdatedAt !== null && typeof targetUpdatedAt !== "string") {
    return { ok: false, error: "targetUpdatedAt must be an ISO timestamp string" };
  }
  if (rowUpdatedAt !== null && targetUpdatedAt !== rowUpdatedAt) {
    return {
      ok: false,
      error:
        `stale target version: the proposal was made against ${targetUpdatedAt ?? "(no version)"} ` +
        `but ${row.ref} is now at ${rowUpdatedAt}; re-read the item and re-propose`,
    };
  }
  // Kind/verb/payload go through the exact DashAction boundary the
  // action route uses, so a proposal can never smuggle a shape the
  // store would refuse at confirm time.
  const probe = validateNewAction({
    clientToken: proposalClientToken({ sessionId, turnId, proposalId }),
    kind: body.kind,
    verb: body.verb,
    objectRef,
    payload: isRecord(body.payload) ? body.payload : {},
    author: { kind: "drew", id: "drew", label: "Drew" },
  });
  if (!probe.ok) return { ok: false, error: probe.error };
  return {
    ok: true,
    proposal: {
      proposalId,
      sessionId,
      turnId,
      source,
      objectRef,
      kind: probe.value.kind,
      verb: probe.value.verb,
      payload: probe.value.payload,
      why: body.why.trim(),
      citations,
      targetUpdatedAt: rowUpdatedAt,
    },
  };
}

/** The POST /api/actions body a confirm submits: one validated
 *  DashAction plus the conversational origin. The author here is a
 *  claim only — the route replaces it with the Access-derived author,
 *  exactly as the action route does. */
export function proposalActionBody(proposal: AskProposal, claimedAuthor: DashAuthor): Record<string, unknown> {
  return {
    clientToken: proposalClientToken(proposal),
    kind: proposal.kind,
    verb: proposal.verb,
    objectRef: proposal.objectRef,
    payload: proposal.payload,
    author: claimedAuthor,
    origin: {
      sessionId: proposal.sessionId,
      turnId: proposal.turnId,
      proposalId: proposal.proposalId,
    },
  };
}

function esc(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

/** The confirmation section rendered on /ask for one proposal: target,
 *  verb, payload/effect, and the cited reason, shown BEFORE any write.
 *  The confirm form posts the proposal to /api/ask/confirm; the
 *  decline control is a plain link back to /ask and submits nothing. */
export function renderProposal(proposal: AskProposal, row: AskSourceRow): string {
  const payloadText = JSON.stringify(proposal.payload);
  const cites = proposal.citations
    .map((ref) => (ref === row.ref ? `<a href="${esc(row.url)}">${esc(ref)}</a>` : esc(ref)))
    .join(" ");
  const fields: [string, string][] = [
    ["proposalId", proposal.proposalId],
    ["sessionId", proposal.sessionId],
    ["turnId", proposal.turnId],
    ["source", proposal.source],
    ["objectRef", proposal.objectRef],
    ["kind", proposal.kind],
    ["verb", proposal.verb],
    ["payload", payloadText],
    ["why", proposal.why],
    ["citations", JSON.stringify(proposal.citations)],
    ["targetUpdatedAt", proposal.targetUpdatedAt ?? ""],
  ];
  const hidden = fields
    .map(([name, value]) => `<input type="hidden" name="${esc(name)}" value="${esc(value)}">`)
    .join("");
  return (
    `<section class="ask-proposal"><h2>Proposed action — confirmation required</h2>` +
    `<p>Target: ${esc(proposal.objectRef)} · Action: ${esc(proposal.kind)} / ${esc(proposal.verb)} · ` +
    `Effect (payload): ${esc(payloadText)}</p>` +
    `<p>Why: ${esc(proposal.why)}</p>` +
    `<p class="ask-citations">Cited source: ${cites}` +
    `${proposal.targetUpdatedAt ? ` · target version ${esc(proposal.targetUpdatedAt)}` : ""}</p>` +
    `<p>Nothing has been submitted. Confirming sends exactly this one action; declining sends nothing.</p>` +
    `<form method="post" action="/api/ask/confirm">${hidden}<button type="submit">Confirm this action</button></form> ` +
    `<a href="/ask">Decline</a>` +
    `</section>`
  );
}

/** The unverified state the UI shows when the action route accepted
 *  an outage-queued claim instead of a verified action (#18559): the
 *  conversation cannot confirm it; only the claimant's fresh-login
 *  confirmation on the outage-queue surface can. */
export function outageQueuedProposalNotice(proposal: AskProposal): string {
  return (
    `Proposal ${proposal.proposalId} could not be confirmed: the write was accepted only as an ` +
    `outage-queued claim, which is unverified. It is NOT a confirmed action and does not appear in ` +
    `the action ledger as one; the claimant must confirm it with a fresh login before it counts.`
  );
}
