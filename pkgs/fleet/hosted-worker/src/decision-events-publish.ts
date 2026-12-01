// Decision-events publishing for door-created sets (#18231 item 2).
//
// The laptop aggregator publishes every set it raises to the
// decision-events pipeline: its question definitions go to the
// decision-events Worker (pm-stack/decision-events-worker,
// PUT /sets/<setId>/definitions), whose D1 store is what the console
// edge renders the Questions surface from. Sets raised through this
// Worker's decisions door (#18224) never travelled that path, so a
// door-raised set was invisible on the console Questions surface
// until the laptop came back. This module is the door's outbound
// twin of the aggregator's publisher
// (pm-stack/aggregator/src/decision-definitions.ts): the same
// projection, the same PUT, the same Bearer shared secret (resolved
// by name `cloudflare.decision-events.webhook-secret` and installed
// as this Worker's DECISION_EVENTS_WEBHOOK_SECRET at deploy time;
// the value never lives in this repo).
//
// The projection is the security boundary, exactly as on the
// aggregator side:
//   - the set's page `token` (per-set page authority) is never part
//     of the document — it is not a field of the projection at all;
//   - a resolution contributes only its kind, chosen option ids /
//     labels, lean and time — never the owner's free text
//     (freeText / customAnswer / comment / note).
// The receiving Worker's own sanitizer enforces the same omissions,
// so a future field added here cannot leak by accident.
//
// The two implementations are deliberately independent (the
// decision-events Worker is a standalone package, and this module
// mirrors the aggregator's contract, not its import) — kept in step
// by the tests on both sides, the rule the event contract follows.
// Structural input types below mirror the door's stored set shape
// (src/decisions-door.ts) without importing it, so this module has
// no cycle with the door.

/** The subset of a resolution the definitions document may carry. */
export interface PublishableResolution {
  kind: "answered" | "deferred" | "request-info";
  optionId?: string;
  optionLabel?: string;
  optionIds?: string[];
  optionLabels?: string[];
  lean?: string;
  at: string;
}

export interface PublishableOption {
  id: string;
  label: string;
  tags?: string[];
  combinationOf?: string[];
}

export interface PublishableQuestion {
  qid: string;
  question: string;
  context?: string;
  description?: string;
  tags?: string[];
  mode?: "single" | "multi";
  recommendedOptionIds?: string[];
  options: PublishableOption[];
  resolution?: PublishableResolution & {
    freeText?: string;
    customAnswer?: string;
    note?: string;
    comment?: string;
  };
}

export interface PublishableItem {
  ledgerId: string;
  title: string;
  group: string;
  links: string[];
  questions: PublishableQuestion[];
}

/** A stored decision set as the door holds it. The `token` field is
 * part of the stored record and is accepted here only so callers can
 * hand the record over whole; the projection below never reads it. */
export interface PublishableSet {
  setId: string;
  title: string;
  token?: string;
  createdAt: string;
  items: PublishableItem[];
}

export interface DefinitionOption {
  id: string;
  label: string;
  tags?: string[];
  combinationOf?: string[];
}

export interface DefinitionResolution {
  kind: "answered" | "deferred" | "request-info";
  optionId?: string;
  optionLabel?: string;
  optionIds?: string[];
  optionLabels?: string[];
  lean?: string;
  at: string;
}

export interface DefinitionQuestion {
  qid: string;
  question: string;
  context?: string;
  description?: string;
  tags?: string[];
  mode?: "single" | "multi";
  recommendedOptionIds?: string[];
  options: DefinitionOption[];
  resolution?: DefinitionResolution;
}

export interface DefinitionItem {
  ledgerId: string;
  title: string;
  group: string;
  links: string[];
  questions: DefinitionQuestion[];
}

/** One set's definitions as published to the decision-events Worker
 * (its src/definitions.ts SetDefinitions contract). */
export interface SetDefinitions {
  setId: string;
  title: string;
  createdAt: string | null;
  publishedAt: string;
  items: DefinitionItem[];
}

/** The definitions document's freshness stamp: the latest moment
 * the set's publishable content changed — its creation, or the
 * newest resolution on it. Mirrors the aggregator's
 * definitionsPublishedAt. */
export function definitionsPublishedAt(set: PublishableSet): string {
  let latest = set.createdAt;
  for (const item of set.items) {
    for (const q of item.questions) {
      if (q.resolution && q.resolution.at > latest) latest = q.resolution.at;
    }
  }
  return latest;
}

/** Project a stored decision set into its publishable definitions
 * document. Pure: the same set always projects to the same document
 * for a given publishedAt, which is what makes the Worker's
 * unchanged-content no-op effective across publishes. The set's
 * token and every resolution free-text field are dropped here, by
 * construction. */
export function toSetDefinitions(set: PublishableSet, publishedAt: string): SetDefinitions {
  return {
    setId: set.setId,
    title: set.title,
    createdAt: set.createdAt,
    publishedAt,
    items: set.items.map((item) => ({
      ledgerId: item.ledgerId,
      title: item.title,
      group: item.group,
      links: [...item.links],
      questions: item.questions.map((q) => ({
        qid: q.qid,
        question: q.question,
        ...(q.context ? { context: q.context } : {}),
        ...(q.description ? { description: q.description } : {}),
        ...(q.tags ? { tags: [...q.tags] } : {}),
        ...(q.mode ? { mode: q.mode } : {}),
        ...(q.recommendedOptionIds ? { recommendedOptionIds: [...q.recommendedOptionIds] } : {}),
        options: q.options.map((o) => ({
          id: o.id,
          label: o.label,
          ...(o.tags ? { tags: [...o.tags] } : {}),
          ...(o.combinationOf ? { combinationOf: [...o.combinationOf] } : {}),
        })),
        ...(q.resolution
          ? {
              resolution: {
                kind: q.resolution.kind,
                ...(q.resolution.optionId ? { optionId: q.resolution.optionId } : {}),
                ...(q.resolution.optionLabel ? { optionLabel: q.resolution.optionLabel } : {}),
                ...(q.resolution.optionIds ? { optionIds: [...q.resolution.optionIds] } : {}),
                ...(q.resolution.optionLabels ? { optionLabels: [...q.resolution.optionLabels] } : {}),
                ...(q.resolution.lean ? { lean: q.resolution.lean } : {}),
                at: q.resolution.at,
              },
            }
          : {}),
      })),
    })),
  };
}

/** The decision-events Worker's base URL from its webhook URL: the
 * aggregator is configured with the /events endpoint; the
 * definitions routes live beside it on the same Worker. A base URL
 * passes through unchanged. */
export function workerBaseFromWebhookUrl(webhookUrl: string): string {
  return webhookUrl.replace(/\/(events|webhook)\/?$/, "").replace(/\/+$/, "");
}

export interface PushDefinitionsResult {
  setId: string;
  unchanged: boolean;
  questions: number;
}

/** The publisher seam the decisions door calls: one method, so a
 * test (or a future transport) stands in without touching the door.
 * Implementations throw on failure; the door treats publishing as
 * fail-soft (the submit has already succeeded against the door's own
 * store — a definitions outage must not fail a raise, it is recorded
 * as a door event instead). */
export interface DecisionEventsPublisher {
  publishDefinitions(set: PublishableSet): Promise<PushDefinitionsResult>;
}

type FetchFn = (url: string, init?: RequestInit) => Promise<Response>;

export interface DecisionEventsPublisherConfig {
  /** The decision-events Worker webhook URL (or its base URL). */
  webhookUrl: string;
  /** The shared webhook secret (Bearer). A Worker secret at deploy
   * time, resolved by name outside this repo; never logged. */
  webhookSecret: string;
  fetchFn?: FetchFn;
}

/** The production publisher: PUT the set's definitions document to
 * the decision-events Worker, the aggregator's own push
 * (pushSetDefinitions) with the same response contract. */
export function httpDecisionEventsPublisher(config: DecisionEventsPublisherConfig): DecisionEventsPublisher {
  const fetchFn = config.fetchFn ?? fetch;
  return {
    async publishDefinitions(set: PublishableSet): Promise<PushDefinitionsResult> {
      if (!config.webhookUrl || !config.webhookSecret) throw new Error("decision-events webhook url/secret unset");
      const definitions = toSetDefinitions(set, definitionsPublishedAt(set));
      const base = workerBaseFromWebhookUrl(config.webhookUrl);
      const res = await fetchFn(`${base}/sets/${encodeURIComponent(definitions.setId)}/definitions`, {
        method: "PUT",
        headers: { Authorization: `Bearer ${config.webhookSecret}`, "Content-Type": "application/json" },
        body: JSON.stringify(definitions),
        signal: AbortSignal.timeout(30_000),
      });
      if (!res.ok) {
        const detail = (await res.text().catch(() => "")).slice(0, 200);
        throw new Error(`definitions push failed: HTTP ${res.status}${detail ? ` ${detail}` : ""}`);
      }
      const out = (await res.json().catch(() => null)) as { unchanged?: unknown; questions?: unknown } | null;
      if (!out || typeof out.unchanged !== "boolean" || typeof out.questions !== "number") {
        throw new Error("definitions push failed: malformed response");
      }
      return { setId: definitions.setId, unchanged: out.unchanged, questions: out.questions };
    },
  };
}
