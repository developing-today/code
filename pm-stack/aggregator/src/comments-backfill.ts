import { parseCommentsForBackfill, type CommentsRemote, commentProvenance } from "./comments.ts";
import type { DashComment } from "./model.ts";

export interface CommentsBackfillReport {
  mode: "dry-run" | "apply";
  sourceCount: number;
  alreadyPresent: number;
  imported: number;
  conflictingIds: string[];
  verified: boolean;
}

export function parseCommentsBackfillFile(value: unknown): DashComment[] {
  return parseCommentsForBackfill(value);
}

function normalizedInstant(value: string): string {
  const epoch = Date.parse(value);
  if (!Number.isFinite(epoch)) throw new Error("comment timestamp is not parseable");
  return new Date(epoch).toISOString();
}

function canonicalComment(comment: DashComment): string {
  return JSON.stringify({
    id: comment.id,
    objectRef: comment.objectRef,
    kind: comment.kind,
    author: {
      kind: comment.author.kind,
      id: comment.author.id,
      label: comment.author.label,
      sessionId: comment.author.sessionId ?? null,
    },
    authorVerified: comment.authorVerified === true,
    provenance: commentProvenance(comment),
    linkedIdentity: comment.linkedIdentity
      ? { source: comment.linkedIdentity.source, id: comment.linkedIdentity.id }
      : null,
    body: comment.body,
    createdAt: normalizedInstant(comment.createdAt),
    triageState: comment.triageState ?? null,
    githubRef: comment.githubRef ?? null,
    githubState: comment.githubState ?? null,
    githubUrl: comment.githubUrl ?? null,
    githubError: comment.githubError ?? null,
    githubFailedAt: comment.githubFailedAt ? normalizedInstant(comment.githubFailedAt) : null,
  });
}

export interface CommentsBackfillPlan {
  imports: DashComment[];
  alreadyPresent: number;
  conflictingIds: string[];
}

/**
 * The ID-keyed model oracle for comments.json → shared_comments. Existing
 * remote rows are canonical: identical rows are retained, missing rows are
 * additive, and a differing payload for the same stable ID is a conflict.
 */
export function planCommentsBackfill(
  source: readonly DashComment[],
  existing: readonly DashComment[],
): CommentsBackfillPlan {
  const sourceById = new Map<string, DashComment>();
  for (const row of source) {
    if (sourceById.has(row.id)) throw new Error(`duplicate source comment id ${JSON.stringify(row.id)}`);
    sourceById.set(row.id, row);
  }
  const existingById = new Map<string, DashComment>();
  for (const row of existing) {
    if (existingById.has(row.id)) throw new Error(`duplicate remote comment id ${JSON.stringify(row.id)}`);
    existingById.set(row.id, row);
  }

  const imports: DashComment[] = [];
  const conflictingIds: string[] = [];
  let alreadyPresent = 0;
  for (const row of source) {
    const current = existingById.get(row.id);
    if (!current) imports.push(row);
    else if (canonicalComment(current) === canonicalComment(row)) alreadyPresent++;
    else conflictingIds.push(row.id);
  }
  return { imports, alreadyPresent, conflictingIds };
}

export async function backfillCommentsToRemote(
  source: readonly DashComment[],
  remote: CommentsRemote,
  apply: boolean,
): Promise<CommentsBackfillReport> {
  const initial = planCommentsBackfill(source, await remote.loadAll());
  const report: CommentsBackfillReport = {
    mode: apply ? "apply" : "dry-run",
    sourceCount: source.length,
    alreadyPresent: initial.alreadyPresent,
    imported: initial.conflictingIds.length === 0 ? initial.imports.length : 0,
    conflictingIds: initial.conflictingIds,
    verified: false,
  };
  if (initial.conflictingIds.length > 0 || !apply) return report;

  if (initial.imports.length > 0) await remote.saveAll(initial.imports);
  const verified = planCommentsBackfill(source, await remote.loadAll());
  if (verified.conflictingIds.length > 0 || verified.alreadyPresent !== source.length) {
    throw new Error(
      `shared_comments readback mismatch (missing ${source.length - verified.alreadyPresent}, conflicts ${verified.conflictingIds.length})`,
    );
  }
  report.verified = true;
  return report;
}
