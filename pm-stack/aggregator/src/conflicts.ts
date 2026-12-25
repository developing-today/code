// Source-conflict inbox (#1282, slices 1-3): ONE queue over every
// disagreement the facets already record, instead of a ⚠ badge that only
// exists where it happens to render.
//
// Slice 1 projects; it never resolves. Slice 2 adds per-class trust
// rulings for the Project-vs-derived class (see conflict-rulings.ts):
// when a ruling stands, that class's entries are suppressed from the
// inbox and renders apply the trusted value instead of showing both
// sides as a clash. Slice 3 adds the Kaneo-vs-GitHub class, built from
// the same canonical comparison the Today view's status note uses
// (derive.ts sourceGithubDisagreement), with its own ruling. The quota
// class has no ruling path and is never suppressed.
//
// Honesty rules, same as the rest of the dashboard:
// - Only disagreements a facet ACTUALLY reports become entries. We do not
//   invent a facet adapter (packet scope: "collect what exists").
// - "Age" is measured from the newest timestamp the source itself carries
//   for the pair (the Project item's `updatedAt`, the service's
//   `measuredAt`). That is a FLOOR on how long the values have disagreed —
//   the item may have been edited for another reason yesterday while the
//   clash is months old — so every entry states its ageBasis and the page
//   says "at least", never "exactly".
import type { BoardItem, GhItem, OrchestrationSection, ProjectPoolItem, RefKey, SaasService } from "./model.ts";
import { RULING_CLASS_IDS, type ConflictRuling, type TrustedSource } from "./conflict-rulings.ts";
import { sourceGithubDisagreement } from "./derive.ts";
import { derivedProjectState, projectDisagreement } from "./projects.ts";

/** Closed set of disagreement classes this slice knows how to collect. */
export type ConflictClassId = "project-vs-derived" | "quota-records" | "kaneo-vs-github";

export interface ConflictClassDef {
  id: ConflictClassId;
  /** Human label, used as the inbox's grouping heading. */
  label: string;
}

export const CONFLICT_CLASSES: ConflictClassDef[] = [
  { id: "project-vs-derived", label: "Project Status vs derived state" },
  { id: "quota-records", label: "Quota records vs recorded reads" },
  { id: "kaneo-vs-github", label: "Kaneo card vs GitHub state" },
];

function classLabel(id: ConflictClassId): string {
  return CONFLICT_CLASSES.find((c) => c.id === id)?.label ?? id;
}

/** The pair of sources and both of their values — what the queue shows. */
export interface ConflictEntry {
  /** Stable within one projection: `<class>:<subject>`. */
  id: string;
  classId: ConflictClassId;
  classLabel: string;
  /** The item the disagreement is about; ref is null when the facet has none. */
  item: { ref: RefKey | null; title: string; url: string | null };
  /** The two sources, named as the facet names them. */
  sources: { a: string; b: string };
  /** What each source says. */
  values: { a: string; b: string };
  /** When the pair was last on record (source timestamp), or null when undated. */
  observedAt: string | null;
  /** Whole days since observedAt; null when the source carries no date. */
  ageDays: number | null;
  /** Which timestamp ageDays is measured from — always a floor, never an exact age. */
  ageBasis: "project-item-updated-at" | "service-measured-at" | "kaneo-card-updated-at" | "undated";
  /** Where a human goes to see the underlying records. */
  href: string | null;
}

export interface ConflictCountByClass {
  classId: ConflictClassId;
  label: string;
  count: number;
}

/** The inbox as both /conflicts and /api/conflicts.json serve it. */
export interface ConflictInbox {
  generatedAt: string;
  total: number;
  byClass: ConflictCountByClass[];
  /** Oldest entry's ageDays, or null when no entry carries a date. */
  oldestAgeDays: number | null;
  entries: ConflictEntry[];
  /** Rulings that were applied to build this inbox (slice 2, data not code). */
  rulings: ConflictRuling[];
  /** Entries suppressed by a ruling — same shape, kept for audit, never counted. */
  suppressed: ConflictEntry[];
  /** How many entries each class suppressed (only classes with a ruling path can be non-zero). */
  suppressedByClass: ConflictCountByClass[];
}

export interface ConflictInputs {
  /** The org Project pool — the Project-vs-derived facet. */
  pool: ReadonlyArray<ProjectPoolItem>;
  /** The canonical orchestration section the derived state is read against. */
  orchestration?: OrchestrationSection | null;
  /** Refs the dashboard additionally counts as in progress (#1206 convention). */
  additionalInProgressRefs?: ReadonlySet<RefKey>;
  /** Family-2 SaaS services — the only facet with recorded conflict lines today. */
  services?: ReadonlyArray<SaasService>;
  /** Injectable clock (tests); defaults to now. */
  now?: number;
  /** Trust rulings (data). Only the classes in RULING_CLASS_IDS are honored. */
  rulings?: ReadonlyArray<ConflictRuling>;
  /** The board — its Kaneo cards are the Kaneo-vs-GitHub facet (slice 3). */
  board?: ReadonlyArray<BoardItem>;
  /** The GitHub items the board's links point at. */
  items?: ReadonlyMap<RefKey, GhItem>;
}

const DAY_MS = 86_400_000;

function ageDaysFrom(iso: string | null | undefined, nowMs: number): number | null {
  if (!iso) return null;
  // Accept canonical ISO timestamps only; Date.parse normalizes impossible dates
  // such as February 30 into a later month instead of rejecting them.
  if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,3})?(?:Z|[+-]\d{2}:\d{2})$/.test(iso)) return null;
  const at = Date.parse(iso);
  if (!Number.isFinite(at)) return null;
  const date = new Date(at);
  const datePart = iso.slice(0, 10);
  if (
    `${date.getUTCFullYear().toString().padStart(4, "0")}-${(date.getUTCMonth() + 1).toString().padStart(2, "0")}-${date.getUTCDate().toString().padStart(2, "0")}` !==
    datePart
  )
    return null;
  return Math.max(0, Math.floor((nowMs - at) / DAY_MS));
}

function projectEntries(inputs: ConflictInputs, nowMs: number): ConflictEntry[] {
  const out: ConflictEntry[] = [];
  for (const item of inputs.pool) {
    const clash = projectDisagreement(item, inputs.orchestration, inputs.additionalInProgressRefs);
    if (!clash) continue;
    out.push({
      id: `project-vs-derived:${item.ref}`,
      classId: "project-vs-derived",
      classLabel: classLabel("project-vs-derived"),
      item: { ref: item.ref, title: item.title, url: item.issueUrl || item.url || null },
      sources: { a: "GitHub Project Status", b: "dashboard-derived state" },
      values: { a: clash.project, b: clash.derived },
      observedAt: item.updatedAt ?? null,
      ageDays: ageDaysFrom(item.updatedAt, nowMs),
      ageBasis: item.updatedAt ? "project-item-updated-at" : "undated",
      href: item.issueUrl || item.url || null,
    });
  }
  return out;
}

function quotaEntries(inputs: ConflictInputs, nowMs: number): ConflictEntry[] {
  const out: ConflictEntry[] = [];
  for (const svc of inputs.services ?? []) {
    if (!svc.conflicts.length) continue;
    const freshestRead = svc.reads[0]?.text ?? null;
    svc.conflicts.forEach((line, index) => {
      out.push({
        id: `quota-records:${svc.id}:${index}`,
        classId: "quota-records",
        classLabel: classLabel("quota-records"),
        item: { ref: null, title: svc.name, url: `/quota/service/${svc.id}` },
        sources: {
          a: svc.sources?.quotaViewSection?.replace(/^#+\s*/, "") ?? "quota view",
          b: freshestRead ? "freshest dated read" : "dated reads",
        },
        values: { a: line, b: freshestRead ?? "no dated read on record" },
        observedAt: svc.measuredAt,
        ageDays: ageDaysFrom(svc.measuredAt, nowMs),
        ageBasis: svc.measuredAt ? "service-measured-at" : "undated",
        href: `/quota/service/${svc.id}`,
      });
    });
  }
  return out;
}

/**
 * Kaneo-vs-GitHub (slice 3): a Kaneo card's column against its first
 * linked GitHub item, compared canonically exactly as the Today view's
 * status note compares them, so the inbox and the note never disagree
 * about whether a clash exists. Age is measured from the card's own
 * updatedAt, a floor like every other class.
 */
function kaneoEntries(inputs: ConflictInputs, nowMs: number): ConflictEntry[] {
  const out: ConflictEntry[] = [];
  const items = inputs.items;
  if (!items) return out;
  for (const card of inputs.board ?? []) {
    if (card.source !== "kaneo") continue;
    const clash = sourceGithubDisagreement("kaneo", card.status, card.links, items);
    if (!clash) continue;
    out.push({
      id: `kaneo-vs-github:${card.id}`,
      classId: "kaneo-vs-github",
      classLabel: classLabel("kaneo-vs-github"),
      item: { ref: clash.linked.ref, title: card.title, url: card.kaneoUrl ?? clash.linked.url ?? null },
      sources: {
        a: "Kaneo board column",
        b: clash.githubSide === "derived" ? "GitHub derived state" : "GitHub Project Status",
      },
      values: { a: clash.raw, b: clash.github },
      observedAt: card.updatedAt ?? null,
      ageDays: ageDaysFrom(card.updatedAt, nowMs),
      ageBasis: card.updatedAt ? "kaneo-card-updated-at" : "undated",
      href: card.kaneoUrl ?? clash.linked.url ?? null,
    });
  }
  return out;
}

/**
 * Collect every disagreement the facets already report. Read-only and pure
 * apart from the injected clock: the same inputs always yield the same
 * inbox, which is what lets the page and /api/conflicts.json be one truth.
 * Rulings never change detection — they only suppress at the inbox layer.
 */
export function detectConflicts(inputs: ConflictInputs): ConflictEntry[] {
  const nowMs = inputs.now ?? Date.now();
  return [...projectEntries(inputs, nowMs), ...quotaEntries(inputs, nowMs), ...kaneoEntries(inputs, nowMs)];
}

/** The ruling that suppresses a class's entries, if one stands. */
export function rulingForClass(
  rulings: ReadonlyArray<ConflictRuling> | undefined,
  classId: string,
): ConflictRuling | null {
  if (!rulings) return null;
  return rulings.find((r) => r.classId === classId) ?? null;
}

/**
 * The disagreement to display for one item after applying the ruling.
 * Null means "no clash to show": either the sources agree (slice 1 rule)
 * or a ruling trusts one side (slice 2 rule). Callers that render the
 * effective value use resolveTrustedProjectValue for the display value.
 */
export function effectiveProjectDisagreement(
  item: ProjectPoolItem,
  orchestration?: OrchestrationSection | null,
  additionalInProgressRefs?: ReadonlySet<RefKey>,
  ruling?: ConflictRuling | null,
): { project: string; derived: string } | null {
  const clash = projectDisagreement(item, orchestration, additionalInProgressRefs);
  if (!clash) return null;
  if (ruling && ruling.classId === "project-vs-derived") return null;
  return clash;
}

/**
 * The value renders apply while a project-vs-derived ruling stands: the
 * trusted side's value for an item that currently disagrees, or the
 * agreed value (either side) when the sources already agree. Null when
 * the item carries no Project Status to rule on.
 */
export function resolveTrustedProjectValue(
  item: ProjectPoolItem,
  orchestration?: OrchestrationSection | null,
  additionalInProgressRefs?: ReadonlySet<RefKey>,
  ruling?: ConflictRuling | null,
): string | null {
  if (!item.status) return null;
  if (!ruling || ruling.classId !== "project-vs-derived") return null;
  const trusted: TrustedSource = ruling.trusted;
  if (trusted === "project") return item.status;
  return derivedProjectState(item, orchestration, additionalInProgressRefs);
}

// The inbox summary the health surface counts and /conflicts renders. */
export function conflictInbox(inputs: ConflictInputs): ConflictInbox {
  const nowMs = inputs.now ?? Date.now();
  const all = detectConflicts(inputs);
  const applied = RULING_CLASS_IDS.map((id) => rulingForClass(inputs.rulings, id)).filter(
    (r): r is ConflictRuling => r !== null,
  );
  const ruled = new Set<string>(applied.map((r) => r.classId));
  const suppressed = all.filter((e) => ruled.has(e.classId));
  const entries = all.filter((e) => !ruled.has(e.classId));
  const byClass = CONFLICT_CLASSES.map((cls) => ({
    classId: cls.id,
    label: cls.label,
    count: entries.filter((e) => e.classId === cls.id).length,
  }));
  const suppressedByClass = CONFLICT_CLASSES.map((cls) => ({
    classId: cls.id,
    label: cls.label,
    count: suppressed.filter((e) => e.classId === cls.id).length,
  }));
  const ages = entries.map((e) => e.ageDays).filter((d): d is number => d !== null);
  return {
    generatedAt: new Date(nowMs).toISOString(),
    total: entries.length,
    byClass,
    oldestAgeDays: ages.length ? Math.max(...ages) : null,
    entries,
    rulings: applied,
    suppressed,
    suppressedByClass,
  };
}
