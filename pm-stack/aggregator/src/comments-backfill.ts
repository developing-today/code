import type { CommentsRemote } from "./comments.ts";
import type { DashComment } from "./model.ts";

export interface CommentsBackfillReport {
  mode: "dry-run" | "apply";
  sourceCount: number;
  alreadyPresent: number;
  imported: number;
  conflictingIds: string[];
  verified: boolean;
}

export function parseCommentsBackfillFile(_value: unknown): DashComment[] {
  return [];
}

export async function backfillCommentsToRemote(
  _source: readonly DashComment[],
  _remote: CommentsRemote,
  apply: boolean,
): Promise<CommentsBackfillReport> {
  return {
    mode: apply ? "apply" : "dry-run",
    sourceCount: 0,
    alreadyPresent: 0,
    imported: 0,
    conflictingIds: [],
    verified: false,
  };
}
