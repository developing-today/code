import { validRoadmapDate, type RoadmapAnnotation } from "./roadmap-annotations.ts";
import { isObjectRef } from "./comments.ts";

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
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("roadmap annotations file must be an object envelope");
  }
  const envelope = value as Record<string, unknown>;
  if (envelope.version !== 1 || !Array.isArray(envelope.annotations)) {
    throw new Error("roadmap annotations file must have version 1 and an annotations array");
  }
  if (typeof envelope.aliases !== "object" || envelope.aliases === null || Array.isArray(envelope.aliases)) {
    throw new Error("roadmap annotations file must have an aliases object");
  }

  const ids = new Set<string>();
  const annotations = envelope.annotations.map((candidate, index) => {
    if (typeof candidate !== "object" || candidate === null || Array.isArray(candidate)) {
      throw new Error(`invalid annotation at row ${index}: expected an object`);
    }
    const row = candidate as Record<string, unknown>;
    const author = row.author;
    const authorRecord =
      typeof author === "object" && author !== null && !Array.isArray(author)
        ? (author as Record<string, unknown>)
        : null;
    const authorId = authorRecord?.id;
    const authorLabel = authorRecord?.label;
    const authorSessionId = authorRecord?.sessionId;
    if (
      typeof row.id !== "string" ||
      row.id.trim() === "" ||
      !isObjectRef(row.stableRef) ||
      (row.kind !== "decision" && row.kind !== "outcome" && row.kind !== "context") ||
      !validRoadmapDate(row.date) ||
      !authorRecord ||
      !["drew", "muse", "agent"].includes(String(authorRecord.kind)) ||
      typeof authorId !== "string" ||
      authorId.trim() === "" ||
      typeof authorLabel !== "string" ||
      authorLabel.trim() === "" ||
      (authorSessionId !== undefined && typeof authorSessionId !== "string") ||
      typeof row.body !== "string" ||
      row.body.trim() === "" ||
      row.body.length > 20_000 ||
      typeof row.createdAt !== "string" ||
      !Number.isFinite(Date.parse(row.createdAt))
    ) {
      throw new Error(`invalid annotation at row ${index}`);
    }
    if (ids.has(row.id)) throw new Error(`duplicate annotation id ${JSON.stringify(row.id)}`);
    ids.add(row.id);
    return {
      id: row.id,
      stableRef: row.stableRef,
      kind: row.kind as RoadmapAnnotation["kind"],
      date: row.date as string,
      author: author as RoadmapAnnotation["author"],
      body: row.body,
      createdAt: new Date(row.createdAt).toISOString(),
    };
  });

  const aliases: Record<string, string> = {};
  for (const [aliasRef, stableRef] of Object.entries(envelope.aliases as Record<string, unknown>)) {
    if (!isObjectRef(aliasRef) || !isObjectRef(stableRef) || aliasRef === stableRef) {
      throw new Error(`invalid alias ${JSON.stringify(aliasRef)}`);
    }
    Object.defineProperty(aliases, aliasRef, {
      value: stableRef,
      enumerable: true,
      writable: true,
      configurable: true,
    });
  }
  for (const aliasRef of Object.keys(aliases)) {
    const seen = new Set<string>();
    let current = aliasRef;
    while (aliases[current]) {
      if (seen.has(current)) throw new Error(`roadmap annotation alias cycle at ${JSON.stringify(current)}`);
      seen.add(current);
      current = aliases[current]!;
    }
  }
  const annotationRefs = new Set(annotations.map(({ stableRef }) => stableRef));
  for (const [aliasRef, stableRef] of Object.entries(aliases)) {
    if (annotationRefs.has(aliasRef)) {
      throw new Error(`invalid alias ${JSON.stringify(aliasRef)} already owns annotation history`);
    }
    if (aliases[stableRef] !== undefined) {
      throw new Error(`invalid alias ${JSON.stringify(aliasRef)} does not point directly to a canonical ref`);
    }
  }
  return { annotations, aliases };
}

export async function backfillRoadmapAnnotationsToRemote(
  source: readonly RoadmapAnnotation[],
  sourceAliases: Readonly<Record<string, string>>,
  remote: RoadmapAnnotationsRemote,
  apply: boolean,
): Promise<RoadmapAnnotationsBackfillReport> {
  const [existing, existingAliases] = await Promise.all([remote.loadAll(), remote.loadAliases()]);
  const sourceIds = new Set<string>();
  for (const row of source) {
    if (sourceIds.has(row.id)) throw new Error(`duplicate source annotation id ${JSON.stringify(row.id)}`);
    sourceIds.add(row.id);
  }
  const byId = new Map<string, RoadmapAnnotation>();
  for (const row of existing) {
    if (byId.has(row.id)) throw new Error(`duplicate remote annotation id ${JSON.stringify(row.id)}`);
    byId.set(row.id, row);
  }
  const imports: RoadmapAnnotation[] = [];
  const conflictingIds: string[] = [];
  let alreadyPresent = 0;
  for (const row of source) {
    const current = byId.get(row.id);
    if (!current) imports.push(row);
    else if (canonicalAnnotation(current) === canonicalAnnotation(row)) alreadyPresent++;
    else conflictingIds.push(row.id);
  }

  const aliasesToImport: { aliasRef: string; stableRef: string }[] = [];
  const conflictingAliases: string[] = [];
  let aliasesAlreadyPresent = 0;
  for (const [aliasRef, stableRef] of Object.entries(sourceAliases)) {
    const current = existingAliases[aliasRef];
    if (current === undefined) aliasesToImport.push({ aliasRef, stableRef });
    else if (current === stableRef) aliasesAlreadyPresent++;
    else conflictingAliases.push(aliasRef);
  }

  const hasConflicts = conflictingIds.length > 0 || conflictingAliases.length > 0;
  const report: RoadmapAnnotationsBackfillReport = {
    mode: apply ? "apply" : "dry-run",
    sourceCount: source.length,
    sourceAliasCount: Object.keys(sourceAliases).length,
    alreadyPresent,
    aliasesAlreadyPresent,
    imported: hasConflicts ? 0 : imports.length,
    aliasesImported: hasConflicts ? 0 : aliasesToImport.length,
    conflictingIds,
    conflictingAliases,
    verified: false,
  };
  if (hasConflicts || !apply) return report;

  if (imports.length > 0) await remote.insertAnnotations(imports);
  if (aliasesToImport.length > 0) await remote.insertAliases(aliasesToImport);

  const [readback, aliasReadback] = await Promise.all([remote.loadAll(), remote.loadAliases()]);
  const verifiedById = new Map(readback.map((row) => [row.id, row]));
  for (const row of source) {
    const actual = verifiedById.get(row.id);
    if (!actual || canonicalAnnotation(actual) !== canonicalAnnotation(row)) {
      throw new Error(`agg_roadmap_annotations readback mismatch for ${JSON.stringify(row.id)}`);
    }
  }
  for (const [aliasRef, stableRef] of Object.entries(sourceAliases)) {
    if (aliasReadback[aliasRef] !== stableRef) {
      throw new Error(`agg_roadmap_annotation_aliases readback mismatch for ${JSON.stringify(aliasRef)}`);
    }
  }
  report.verified = true;
  return report;
}

function canonicalAnnotation(row: RoadmapAnnotation): string {
  return JSON.stringify({
    id: row.id,
    stableRef: row.stableRef,
    kind: row.kind,
    date: row.date,
    author: {
      kind: row.author.kind,
      id: row.author.id,
      label: row.author.label,
      sessionId: row.author.sessionId ?? null,
    },
    body: row.body,
    createdAt: new Date(row.createdAt).toISOString(),
  });
}
