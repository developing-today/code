/**
 * Cross-time comparison over the query archive (design
 * doc/2026-12-02T22-57-34Z_design_atlas_query_as_data_9099 §4.3, slice
 * G6 of #9099).
 *
 * A series is every archived execution of the "same query": the series
 * key is (query_text_hash, parameters_hash). The report walks one
 * series in time order and, for each change of the served set, lists
 * the rank diff (entered, left, moved) and which `versions` fields
 * changed between the two answers — so a reader can say why an answer
 * changed: the corpus moved, the embedder moved, or the build moved.
 *
 * The report is derived from the archive only; it is never a second
 * counting path (#6027 invariant 5). The functions here are pure and
 * deterministic: the same archive always yields the same report,
 * whatever order the answers are handed in.
 */
import type { ArchivedAnswer, ArchiveSink, ServedEntry, Versions } from "./query_archive";

/** The §4.3 series key: two executions with the same pair are one series. */
export interface SeriesKey {
  query_text_hash: string;
  parameters_hash: string;
}

export function seriesKeyOf(answer: ArchivedAnswer): SeriesKey {
  return { query_text_hash: answer.query_text_hash, parameters_hash: answer.parameters_hash };
}

function sameSeriesKey(a: SeriesKey, b: SeriesKey): boolean {
  return a.query_text_hash === b.query_text_hash && a.parameters_hash === b.parameters_hash;
}

export interface RankedChunk {
  chunk_id: string | number;
  rank: number;
}

export interface MovedChunk {
  chunk_id: string | number;
  from_rank: number;
  to_rank: number;
}

/** How the served list changed between two answers of one series. */
export interface RankDiff {
  entered: RankedChunk[];
  left: RankedChunk[];
  moved: MovedChunk[];
}

function rankByChunk(served: readonly ServedEntry[]): Map<string, { chunk_id: string | number; rank: number }> {
  const byChunk = new Map<string, { chunk_id: string | number; rank: number }>();
  for (const entry of served) {
    const key = String(entry.chunk_id);
    if (!byChunk.has(key)) byChunk.set(key, { chunk_id: entry.chunk_id, rank: entry.rank });
  }
  return byChunk;
}

/** The rank diff between two served lists, in deterministic order. */
export function rankDiff(from: readonly ServedEntry[], to: readonly ServedEntry[]): RankDiff {
  const before = rankByChunk(from);
  const after = rankByChunk(to);
  const entered: RankedChunk[] = [];
  const left: RankedChunk[] = [];
  const moved: MovedChunk[] = [];
  for (const [key, now] of after) {
    const was = before.get(key);
    if (!was) entered.push({ chunk_id: now.chunk_id, rank: now.rank });
    else if (was.rank !== now.rank) moved.push({ chunk_id: now.chunk_id, from_rank: was.rank, to_rank: now.rank });
  }
  for (const [key, was] of before) {
    if (!after.has(key)) left.push({ chunk_id: was.chunk_id, rank: was.rank });
  }
  entered.sort((a, b) => a.rank - b.rank);
  left.sort((a, b) => a.rank - b.rank);
  moved.sort((a, b) => a.to_rank - b.to_rank);
  return { entered, left, moved };
}

/** One `versions` field that changed between two answers. */
export interface VersionChange {
  field: string;
  from: string | null;
  to: string | null;
}

/**
 * Which `versions` fields changed between two answers (§4.3: corpus
 * watermark, embedder, search build or schema). A field absent on one
 * side reads as null there. Fields are listed in name order.
 */
export function versionsDiff(from: Versions, to: Versions): VersionChange[] {
  const fields = [...new Set([...Object.keys(from), ...Object.keys(to)])].sort();
  const changes: VersionChange[] = [];
  for (const field of fields) {
    const a = from[field] ?? null;
    const b = to[field] ?? null;
    if (a !== b) changes.push({ field, from: a, to: b });
  }
  return changes;
}

/** One served-set change inside a series, with its attribution. */
export interface SeriesChange {
  from_query_id: string;
  to_query_id: string;
  from_ts: string;
  to_ts: string;
  from_served_set_hash: string;
  to_served_set_hash: string;
  rank_diff: RankDiff;
  versions_changed: VersionChange[];
}

/** The §4.3 comparison report for one series. */
export interface SeriesReport {
  series: SeriesKey;
  /** Every archived execution of the series, in time order. */
  executions: number;
  /** One entry per served-set change, in time order. */
  changes: SeriesChange[];
}

function byTimeThenId(a: ArchivedAnswer, b: ArchivedAnswer): number {
  if (a.ts !== b.ts) return a.ts < b.ts ? -1 : 1;
  if (a.query_id !== b.query_id) return a.query_id < b.query_id ? -1 : 1;
  return 0;
}

/**
 * Build the comparison report for one series from its archived
 * answers. Answers from other series are ignored, so a whole archive
 * may be handed in. Executions whose served set is unchanged from the
 * previous execution are not changes (§4.3 lists served-set changes);
 * they still count as executions.
 */
export function compareSeries(answers: readonly ArchivedAnswer[], key?: SeriesKey): SeriesReport {
  const series = key ?? (answers.length > 0 ? seriesKeyOf(answers[0]!) : { query_text_hash: "", parameters_hash: "" });
  const mine = answers.filter((a) => sameSeriesKey(seriesKeyOf(a), series)).sort(byTimeThenId);
  const changes: SeriesChange[] = [];
  for (let i = 1; i < mine.length; i++) {
    const prev = mine[i - 1]!;
    const next = mine[i]!;
    if (prev.served_set_hash === next.served_set_hash) continue;
    changes.push({
      from_query_id: prev.query_id,
      to_query_id: next.query_id,
      from_ts: prev.ts,
      to_ts: next.ts,
      from_served_set_hash: prev.served_set_hash,
      to_served_set_hash: next.served_set_hash,
      rank_diff: rankDiff(prev.served, next.served),
      versions_changed: versionsDiff(prev.versions, next.versions),
    });
  }
  return { series, executions: mine.length, changes };
}

/**
 * Comparison reports for every series in an archive, ordered by
 * series key so a rerun over the same archive is byte-stable.
 */
export function compareArchive(answers: readonly ArchivedAnswer[]): SeriesReport[] {
  const keys = new Map<string, SeriesKey>();
  for (const answer of answers) {
    const key = seriesKeyOf(answer);
    keys.set(`${key.query_text_hash}\n${key.parameters_hash}`, key);
  }
  return [...keys.values()]
    .sort((a, b) => {
      if (a.query_text_hash !== b.query_text_hash) return a.query_text_hash < b.query_text_hash ? -1 : 1;
      if (a.parameters_hash !== b.parameters_hash) return a.parameters_hash < b.parameters_hash ? -1 : 1;
      return 0;
    })
    .map((key) => compareSeries(answers, key));
}

/**
 * Read one series' archived answers from archive files through a
 * sink (the §4.2 cold-tier daily files). Lines that do not parse or
 * belong to another series are skipped; a missing file contributes
 * nothing.
 */
export async function readSeriesFromSink(
  sink: ArchiveSink,
  fileNames: readonly string[],
  key: SeriesKey,
): Promise<ArchivedAnswer[]> {
  const found: ArchivedAnswer[] = [];
  for (const fileName of fileNames) {
    const text = await sink.read(fileName);
    if (text === undefined) continue;
    for (const line of text.split("\n")) {
      if (!line.trim()) continue;
      let parsed: ArchivedAnswer;
      try {
        parsed = JSON.parse(line) as ArchivedAnswer;
      } catch {
        continue;
      }
      if (parsed.schema !== "atlas-query-archive/v1") continue;
      if (sameSeriesKey(seriesKeyOf(parsed), key)) found.push(parsed);
    }
  }
  return found.sort(byTimeThenId);
}
