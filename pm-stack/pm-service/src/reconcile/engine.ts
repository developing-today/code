/**
 * Hosted reconcile engine, verify-only (#19427, engine-first half of
 * #12831's ReconcileDO port).
 *
 * The laptop's `project-reconcile.sh` is the incumbent single writer of
 * the boards (#9060 §10). Component A design §5 has the hosted edition
 * run "the same checks, same additive-labels rule, same Metadata
 * mirroring" as that script. This logic is shared by specification and
 * conformance fixtures (§7 invariant 1), not by a shared runtime. This
 * module is that specification in code. It is a pure function from a
 * board snapshot to a report.
 *
 * Spec sections implemented, by check:
 *
 * - **Primary parent (#9060 §3).** There is at most one
 *   `primary-parent/<slug>` label. The label names a known epic. When a
 *   native parent exists, the label agrees with it or names one of its
 *   ancestors. Violations are reported and never resolved. This is a
 *   port of the laptop's `collectPrimaryParentViolations`
 *   (aggregator/src/metadata-ingestion.ts).
 * - **Metadata mirroring (#9060 §12).**
 *   - An item with no Metadata block, or with one that fails the v1
 *     shape, gets a planned block write. The parent comes from the
 *     native parent, or from a single resolvable `primary-parent/` or
 *     `epic/` label. This is a port of the laptop's `runMetadataCheck`
 *     and `ascertain`.
 *   - An item whose parent cannot be resolved is a needs-triage
 *     finding, not a guess.
 *   - A valid block that disagrees with the native parent is reported,
 *     because the block is canonical and divergence is "a reconcile
 *     finding, not a second truth".
 * - **Additive labels (#9060 §10; design §7 invariant 5).**
 *   - A block that names an epic parent which the native slot does not
 *     carry is mirrored to the item's `primary-parent/<slug>` label, by
 *     adding it.
 *   - When mirroring would need a label removed, the engine reports a
 *     finding instead. The plan has no operation that removes a label.
 * - **Closure gates (#9060 §7).** A closed epic whose subtree in this
 *   pool still holds open work is reported. Each open descendant is
 *   named under the gate condition it breaks. This is a port of the
 *   laptop's `deriveEpicClosureGateFacts` / `evaluateEpicClosureGate`
 *   (aggregator/src/epics.ts).
 *
 * Provenance (design §7 invariant 2): every planned mutation carries the
 * writer and epoch it would be written under, and the check that
 * produced it.
 *
 * - **Non-record writers (design §5 "stated limitation", #19428).**
 *   - When the caller passes the board's current lease, a block whose
 *     provenance names the current epoch under another writer, or a
 *     later epoch, is reported.
 *   - GitHub cannot fence a writer that ignores the lease, so this
 *     finding is the enforcement surface.
 *
 * Verify-only: `reconcileBoard` computes and reports, and its `applied`
 * is always 0. Applying a plan under the lease, with its epoch
 * re-checks, is `applyReconcilePlan` in ./apply.ts.
 */
import type { ProjectPoolItem, RefKey } from "../collector/pool.ts";
import { validateMetadataBlock, type WriterKind, type WriterLease } from "../tenant-store/schema.ts";

export const RECONCILE_ENGINE = "pm-service/reconcile-engine/v1";

/** One board item as the engine sees it: the pool row plus the parsed
 * Metadata block from its body. `metadata` is `null` when the body has
 * no block, and `"malformed"` when the block's markers are present but
 * carry no parseable JSON. */
export interface ReconcileItem {
  item: ProjectPoolItem;
  metadata: unknown;
}

export interface ReconcileInput {
  boardId: string;
  /** The writer this run would write as, and its lease epoch. Stamped on
   * every planned mutation; never checked here (#19428 wires the lease). */
  writer: WriterKind;
  epoch: number;
  /** ISO timestamp of the run, recorded in generated provenance. */
  now: string;
  items: readonly ReconcileItem[];
  /** The board's writer-of-record lease as read for this run, when the
   * caller has it. Enables the non-record-writer check. */
  lease?: WriterLease | null;
}

export type FindingKind =
  | "primary-parent-multiple"
  | "primary-parent-unresolved"
  | "primary-parent-native-disagreement"
  | "metadata-needs-triage"
  | "metadata-native-divergence"
  | "label-mirror-needs-removal"
  | "closure-gate-skipped"
  | "non-record-writer"
  | "lease-abort";

export interface ReconcileFinding {
  kind: FindingKind;
  severity: "info" | "warning" | "error";
  subjectRef: RefKey;
  summary: string;
  detail: Record<string, unknown>;
}

export interface MutationProvenance {
  writer: WriterKind;
  epoch: number;
  engine: typeof RECONCILE_ENGINE;
  check: string;
}

export type ReconcileMutation =
  | { op: "add-labels"; ref: RefKey; labels: string[]; provenance: MutationProvenance }
  | {
      op: "write-metadata";
      ref: RefKey;
      replacesInvalidBlock: boolean;
      block: Record<string, unknown>;
      provenance: MutationProvenance;
    };

export interface ReconcileReport {
  boardId: string;
  writer: WriterKind;
  epoch: number;
  mode: "verify-only";
  findings: ReconcileFinding[];
  plan: ReconcileMutation[];
  /** Mutations applied by this run. Always 0 in verify-only mode. */
  applied: 0;
}

interface EpicRef {
  ref: RefKey;
  repo: string;
  number: number;
}

const PRIMARY = "primary-parent/";

function labelsOf(item: ProjectPoolItem): string[] {
  return item.labels ?? [];
}

function isEpic(item: ProjectPoolItem): boolean {
  return item.kind === "Epic" || labelsOf(item).includes("kind/epic");
}

function slugOf(label: string, prefix: string): string | null {
  if (!label.startsWith(prefix)) return null;
  const slug = label.slice(prefix.length).trim().toLowerCase();
  return slug || null;
}

/** Epic slug -> the epic carrying `epic/<slug>`. First ref in sort order
 * wins per slug, as the laptop's buildEpicSlugMap keeps the first row. */
function epicSlugMap(items: readonly ProjectPoolItem[]): Map<string, EpicRef> {
  const slugs = new Map<string, EpicRef>();
  for (const item of [...items].filter(isEpic).sort((a, b) => a.ref.localeCompare(b.ref))) {
    for (const label of labelsOf(item)) {
      const slug = slugOf(label, "epic/");
      if (slug && !slugs.has(slug)) slugs.set(slug, { ref: item.ref, repo: item.repo, number: item.number });
    }
  }
  return slugs;
}

function refOf(target: { repo: string; number: number }): RefKey {
  return `${target.repo}#${target.number}`;
}

function sameRef(a: RefKey, b: RefKey): boolean {
  return a.toLowerCase() === b.toLowerCase();
}

/** The native parent's ancestors within the pool, or `undefined` when
 * the chain leaves the pool. An unreadable chain must not manufacture a
 * disagreement finding. */
function ancestorsOf(start: RefKey, byRef: Map<string, ProjectPoolItem>): Set<string> | undefined {
  const out = new Set<string>();
  let cursor = byRef.get(start.toLowerCase());
  if (!cursor) return undefined;
  while (cursor.parentRef) {
    const next = cursor.parentRef.toLowerCase();
    if (out.has(next)) return out;
    out.add(next);
    const parent = byRef.get(next);
    if (!parent) return undefined;
    cursor = parent;
  }
  return out;
}

function parentKind(ref: RefKey, byRef: Map<string, ProjectPoolItem>): string {
  const parent = byRef.get(ref.toLowerCase());
  if (!parent) return "issue";
  return isEpic(parent) ? "epic" : parent.contentKind;
}

/** Native parent first, then exactly one resolvable label candidate
 * (port of resolveAscertainedParent). */
function resolveParent(
  item: ProjectPoolItem,
  slugs: Map<string, EpicRef>,
  byRef: Map<string, ProjectPoolItem>,
): { parent: { repo: string; number: number; kind: string } | null; ambiguous: RefKey[] } {
  if (item.parentRef && !sameRef(item.parentRef, item.ref)) {
    const [repo, number] = splitRef(item.parentRef);
    return { parent: { repo, number, kind: parentKind(item.parentRef, byRef) }, ambiguous: [] };
  }
  const resolved = new Map<string, EpicRef>();
  for (const label of labelsOf(item)) {
    const slug = slugOf(label, PRIMARY) ?? slugOf(label, "epic/");
    const epic = slug ? slugs.get(slug) : undefined;
    if (epic && !sameRef(epic.ref, item.ref)) resolved.set(epic.ref.toLowerCase(), epic);
  }
  if (resolved.size > 1) return { parent: null, ambiguous: [...resolved.values()].map((e) => e.ref).sort() };
  const only = [...resolved.values()][0];
  return { parent: only ? { repo: only.repo, number: only.number, kind: "epic" } : null, ambiguous: [] };
}

function splitRef(ref: RefKey): [string, number] {
  const at = ref.lastIndexOf("#");
  return [ref.slice(0, at), Number(ref.slice(at + 1))];
}

function isOpen(item: ProjectPoolItem): boolean {
  return item.state === "open";
}

/** Run every check over one board snapshot. Pure and deterministic: the
 * same snapshot in any order yields the same report. */
export function reconcileBoard(input: ReconcileInput): ReconcileReport {
  const pool = input.items.map((entry) => entry.item);
  const byRef = new Map<string, ProjectPoolItem>();
  for (const item of [...pool].sort((a, b) => a.ref.localeCompare(b.ref))) {
    if (!byRef.has(item.ref.toLowerCase())) byRef.set(item.ref.toLowerCase(), item);
  }
  const slugs = epicSlugMap(pool);
  const findings: ReconcileFinding[] = [];
  const plan: ReconcileMutation[] = [];
  const provenance = (check: string): MutationProvenance => ({
    writer: input.writer,
    epoch: input.epoch,
    engine: RECONCILE_ENGINE,
    check,
  });
  const seen = new Set<string>();

  for (const { item, metadata } of input.items) {
    const key = item.ref.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    const labels = labelsOf(item);
    const primaryLabels = labels.filter((label) => label.startsWith(PRIMARY));

    // #9060 §3: primary-parent invariants.
    const unresolved = primaryLabels.filter((label) => {
      const slug = slugOf(label, PRIMARY);
      return !slug || !slugs.has(slug);
    });
    if (unresolved.length > 0) {
      findings.push({
        kind: "primary-parent-unresolved",
        severity: "warning",
        subjectRef: item.ref,
        summary: `primary-parent label(s) name no known epic: ${unresolved.join(", ")}`,
        detail: { labels: unresolved },
      });
    }
    const labelParents = [
      ...new Set(
        primaryLabels.flatMap((label) => {
          const slug = slugOf(label, PRIMARY);
          const epic = slug ? slugs.get(slug) : undefined;
          return epic ? [epic.ref] : [];
        }),
      ),
    ];
    if (primaryLabels.length > 1) {
      findings.push({
        kind: "primary-parent-multiple",
        severity: "warning",
        subjectRef: item.ref,
        summary: `${primaryLabels.length} primary-parent labels present; at most one is allowed`,
        detail: { labels: primaryLabels, parents: labelParents },
      });
    }
    if (item.parentRef && labelParents.length > 0) {
      const ancestors = ancestorsOf(item.parentRef, byRef);
      const agrees = labelParents.some((ref) => sameRef(ref, item.parentRef as RefKey));
      if (ancestors !== undefined && !agrees && !labelParents.some((ref) => ancestors.has(ref.toLowerCase()))) {
        findings.push({
          kind: "primary-parent-native-disagreement",
          severity: "warning",
          subjectRef: item.ref,
          summary: `primary-parent label names ${labelParents.join(", ")} but the native parent is ${item.parentRef} and the label is not one of its ancestors`,
          detail: { labelParents, nativeParent: item.parentRef },
        });
      }
    }

    // #9060 §12: Metadata mirroring.
    const blockProblems = metadata === null ? null : validateMetadataBlock(metadata);
    if (blockProblems === null || blockProblems.length > 0) {
      const replacesInvalidBlock = blockProblems !== null;
      const { parent, ambiguous } = resolveParent(item, slugs, byRef);
      if (parent) {
        plan.push({
          op: "write-metadata",
          ref: item.ref,
          replacesInvalidBlock,
          block: {
            pm_meta: 1,
            direct_parent: parent,
            links: [],
            lineage: { design: null, roadmap_item: null, priority: null },
            provenance: {
              ingested_by: RECONCILE_ENGINE,
              ingested_at: input.now,
              writer: input.writer,
              epoch: input.epoch,
            },
          },
          provenance: provenance("metadata-mirroring"),
        });
      } else {
        const reasons = [
          ...(replacesInvalidBlock ? [`existing metadata block is invalid: ${blockProblems.join("; ")}`] : []),
          ambiguous.length > 0
            ? `ambiguous program: ${ambiguous.length} distinct parent candidates (${ambiguous.join(", ")})`
            : "no resolvable parent (no native parent; no primary-parent/<slug> or epic/<slug> label resolves to an epic)",
        ];
        findings.push({
          kind: "metadata-needs-triage",
          severity: "info",
          subjectRef: item.ref,
          summary: reasons.join("; "),
          detail: { reasons, ambiguous },
        });
      }
      continue;
    }

    const block = metadata as {
      direct_parent: { repo: string; number: number; kind: string } | null;
      provenance: Record<string, unknown>;
    };
    const stamped = block.provenance;
    if (
      input.lease &&
      (stamped.writer === "laptop" || stamped.writer === "hosted") &&
      Number.isInteger(stamped.epoch) &&
      ((stamped.epoch as number) > input.lease.epoch ||
        (stamped.epoch === input.lease.epoch && stamped.writer !== input.lease.writer))
    ) {
      findings.push({
        kind: "non-record-writer",
        severity: "error",
        subjectRef: item.ref,
        summary: `Metadata was written by ${stamped.writer} at epoch ${stamped.epoch}, but the writer of record is ${input.lease.writer} at epoch ${input.lease.epoch}`,
        detail: {
          stamped: { writer: stamped.writer, epoch: stamped.epoch },
          lease: { writer: input.lease.writer, epoch: input.lease.epoch },
        },
      });
    }
    const blockParent = block.direct_parent ? refOf(block.direct_parent) : null;
    if (item.parentRef && blockParent && !sameRef(blockParent, item.parentRef)) {
      findings.push({
        kind: "metadata-native-divergence",
        severity: "warning",
        subjectRef: item.ref,
        summary: `Metadata names ${blockParent} as the direct parent but the native parent is ${item.parentRef}`,
        detail: { metadataParent: blockParent, nativeParent: item.parentRef },
      });
      continue;
    }

    // Additive labels: mirror a block-named epic parent the native slot
    // does not carry onto its primary-parent label.
    if (!item.parentRef && blockParent && block.direct_parent?.kind === "epic") {
      const epicItem = byRef.get(blockParent.toLowerCase());
      const slug = epicItem ? [...slugs.entries()].find(([, epic]) => sameRef(epic.ref, blockParent))?.[0] : undefined;
      if (!slug) continue;
      const want = `${PRIMARY}${slug}`;
      if (primaryLabels.some((label) => slugOf(label, PRIMARY) === slug)) continue;
      if (primaryLabels.length > 0) {
        findings.push({
          kind: "label-mirror-needs-removal",
          severity: "warning",
          subjectRef: item.ref,
          summary: `Metadata names ${blockParent} (${want}) but the item carries ${primaryLabels.join(", ")}; labels are only ever added, so this is left for a person`,
          detail: { want, present: primaryLabels },
        });
        continue;
      }
      plan.push({ op: "add-labels", ref: item.ref, labels: [want], provenance: provenance("additive-labels") });
    }
  }

  // #9060 §7: closure gates over closed epics.
  const children = new Map<string, ProjectPoolItem[]>();
  for (const item of byRef.values()) {
    if (!item.parentRef) continue;
    const parent = item.parentRef.toLowerCase();
    children.set(parent, [...(children.get(parent) ?? []), item]);
  }
  for (const epic of [...byRef.values()].filter((item) => isEpic(item) && !isOpen(item))) {
    const designsIncomplete: RefKey[] = [];
    const qualifyingOpen: RefKey[] = [];
    const childrenWithoutDestination: RefKey[] = [];
    const visited = new Set<string>([epic.ref.toLowerCase()]);
    const queue = [...(children.get(epic.ref.toLowerCase()) ?? [])];
    while (queue.length > 0) {
      const child = queue.shift() as ProjectPoolItem;
      if (visited.has(child.ref.toLowerCase())) continue;
      visited.add(child.ref.toLowerCase());
      queue.push(...(children.get(child.ref.toLowerCase()) ?? []));
      const set = new Set(labelsOf(child));
      const design = set.has("kind/design") || set.has("design");
      if (design && isOpen(child) && !set.has("user/escalated")) designsIncomplete.push(child.ref);
      if (!isOpen(child)) continue;
      const bug = (set.has("kind/bug") || set.has("bug")) && (set.has("priority/high") || set.has("priority/critical"));
      if (bug || set.has("meta/follow-up")) qualifyingOpen.push(child.ref);
      if (child.parentRef && sameRef(child.parentRef, epic.ref)) childrenWithoutDestination.push(child.ref);
    }
    const blockers = [
      { condition: "designs_incomplete", refs: designsIncomplete.sort() },
      { condition: "qualifying_open_descendants", refs: qualifyingOpen.sort() },
      { condition: "unfinished_children_without_reparent_destination", refs: childrenWithoutDestination.sort() },
    ].filter((blocker) => blocker.refs.length > 0);
    if (blockers.length === 0) continue;
    findings.push({
      kind: "closure-gate-skipped",
      severity: "error",
      subjectRef: epic.ref,
      summary: `closed epic still holds open work: ${blockers.map((b) => `${b.condition} (${b.refs.length})`).join(", ")}`,
      detail: { blockers },
    });
  }

  findings.sort((a, b) => a.subjectRef.localeCompare(b.subjectRef) || a.kind.localeCompare(b.kind));
  plan.sort((a, b) => a.ref.localeCompare(b.ref) || a.op.localeCompare(b.op));
  return {
    boardId: input.boardId,
    writer: input.writer,
    epoch: input.epoch,
    mode: "verify-only",
    findings,
    plan,
    applied: 0,
  };
}

/** The pm_reconcile_findings row a finding would be recorded as. The id
 * is deterministic per board, kind and subject, so a re-run of the same
 * snapshot names the same rows. */
export function findingRow(report: ReconcileReport, finding: ReconcileFinding, recordedAt: string) {
  return {
    finding_id: `reconcile:${report.boardId}:${finding.kind}:${finding.subjectRef}`,
    board_id: report.boardId,
    kind: finding.kind,
    severity: finding.severity,
    subject_ref: finding.subjectRef,
    summary: finding.summary,
    detail_json: JSON.stringify(finding.detail),
    writer: report.writer,
    epoch: report.epoch,
    recorded_at: recordedAt,
  };
}
