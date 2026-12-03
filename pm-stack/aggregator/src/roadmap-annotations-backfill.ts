import type { RoadmapAnnotation } from "./roadmap-annotations.ts";

export interface RoadmapAnnotationsRemote {
  loadAll(): Promise<RoadmapAnnotation[]>;
  loadAliases(): Promise<Record<string, string>>;
  insertAnnotations(rows: readonly RoadmapAnnotation[]): Promise<void>;
  insertAliases(rows: readonly { aliasRef: string; stableRef: string }[]): Promise<void>;
}

export interface RoadmapAnnotationsBackfillReport {
  mode: "dry-run" | "apply";
  sourceCount: number;
  sourceAliasCount: number;
  alreadyPresent: number;
  aliasesAlreadyPresent: number;
  imported: number;
  aliasesImported: number;
  conflictingIds: string[];
  conflictingAliases: string[];
  verified: boolean;
}

export function parseRoadmapAnnotationsBackfillFile(value: unknown): {
  annotations: RoadmapAnnotation[];
  aliases: Record<string, string>;
} {
  throw new Error("not implemented");
}

export async function backfillRoadmapAnnotationsToRemote(
  source: readonly RoadmapAnnotation[],
  sourceAliases: Readonly<Record<string, string>>,
  remote: RoadmapAnnotationsRemote,
  apply: boolean,
): Promise<RoadmapAnnotationsBackfillReport> {
  throw new Error("not implemented");
}
