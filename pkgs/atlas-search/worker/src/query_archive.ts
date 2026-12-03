/**
 * The query archive (#9099 design record §4, build slice G3): the
 * served answer to every query, archived so the same query can be
 * compared across corpus, embedder and planner changes.
 *
 * Two placements, kept apart (§4.2):
 * - the archived answer itself, one JSON line per query in a daily
 *   file `atlas-query-archive-YYYY-MM-DD.jsonl.zst` in the cold tier
 *   (the sink compresses; this module names the file and builds the
 *   line), and
 * - one index row per query in the #9140 envelope tables, family
 *   `search_history` under the `query-archive` class (migration 0006),
 *   whose payload holds only the index fields and whose `inputs_ref`
 *   points at the archived answer.
 *
 * The writer builds on the search-history writer (#9140 slice 3): it
 * reuses `RetainedObjectStore` and the same draft shape, and adds the
 * §4.1 fields search history lacks — `query_id`, `served_set_hash`,
 * `embed_content_hash` per served entry, and the `versions` digest.
 * It writes for every answered search, not only ones naming a session.
 *
 * Like the index row it writes, archiving is best effort (§10
 * correction): it never changes or fails an answer. It is off unless
 * the Worker has a `RETAINED` D1 binding, a cold-tier sink, and the
 * `query-archive` class is enabled there. Query text appears in an
 * archived answer only when the class allows it (§4.2, #9140 Q1).
 */
import { RetainedObjectStore, type EnvelopeDraft } from "./retained_object";

/** The §6.3 short-form versions an answer cites; values may be null. */
export type Versions = Record<string, string | null>;

export interface ServedEntry {
  rank: number;
  chunk_id: string | number;
  embed_content_hash: string | null;
  embedding_model: string | null;
  fused_score: number | null;
  final_score: number | null;
}

/** One archived served answer (§4.1 layer 1), one line of the daily file. */
export interface ArchivedAnswer {
  schema: "atlas-query-archive/v1";
  query_id: string;
  ts: string;
  /** Present only under a class that allows query text. */
  query?: string;
  query_text_hash: string;
  parameters_hash: string;
  served_set_hash: string;
  versions: Versions;
  versions_digest: string;
  parameters: Record<string, unknown>;
  served: ServedEntry[];
}

/** The §4.2 index payload: index fields only, about 300 bytes. */
export interface QueryArchiveIndexPayload {
  query_id: string;
  query_text_hash: string;
  parameters_hash: string;
  served_set_hash: string;
  ts: string;
  versions_digest: string;
}

/**
 * The cold-tier file store. The production sink is the §B backup
 * mesh's archive source (daily zstd files); tests use the in-memory
 * sink below. `read` returns the whole file's text, or undefined when
 * the file does not exist.
 */
export interface ArchiveSink {
  append(fileName: string, line: string): Promise<void>;
  read(fileName: string): Promise<string | undefined>;
}

/** An ArchiveSink that keeps files in memory; for tests and dry runs. */
export class MemoryArchiveSink implements ArchiveSink {
  readonly files = new Map<string, string>();

  async append(fileName: string, line: string): Promise<void> {
    this.files.set(fileName, (this.files.get(fileName) ?? "") + line);
  }

  async read(fileName: string): Promise<string | undefined> {
    return this.files.get(fileName);
  }
}

/** Canonical JSON: sorted keys, no whitespace (§2, parameters_hash). */
export function canonicalJson(value: unknown): string {
  if (value === null || typeof value !== "object") return JSON.stringify(value) ?? "null";
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  const entries = Object.entries(value as Record<string, unknown>)
    .filter(([, v]) => v !== undefined)
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  return `{${entries.map(([k, v]) => `${JSON.stringify(k)}:${canonicalJson(v)}`).join(",")}}`;
}

async function sha256Hex(text: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export function queryArchiveObjectId(queryId: string): string {
  return `query-archive:${queryId}`;
}

/** The daily cold-tier file an answer lands in (§4.2), by its UTC day. */
export function archiveFileName(ts: string): string {
  return `atlas-query-archive-${ts.slice(0, 10)}.jsonl.zst`;
}

function inputsRef(fileName: string, queryId: string): string {
  return `archive-file:${fileName}#${queryId}`;
}

function numberOrNull(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function stringOrNull(value: unknown): string | null {
  return typeof value === "string" && value.length > 0 ? value : null;
}

/** The served list of a search result, in rank order (§4.1). */
export function servedEntries(result: unknown): ServedEntry[] {
  if (typeof result !== "object" || result === null) return [];
  const results = (result as { results?: unknown }).results;
  if (!Array.isArray(results)) return [];
  const served: ServedEntry[] = [];
  for (const entry of results) {
    if (typeof entry !== "object" || entry === null) continue;
    const e = entry as Record<string, unknown>;
    const chunkId = e.chunk_id;
    if (typeof chunkId !== "number" && !(typeof chunkId === "string" && chunkId.length > 0)) continue;
    served.push({
      rank: served.length + 1,
      chunk_id: chunkId,
      embed_content_hash: stringOrNull(e.embed_content_hash),
      embedding_model: stringOrNull(e.embedding_model) ?? stringOrNull(e.model),
      fused_score: numberOrNull(e.fused_score),
      final_score: numberOrNull(e.final_score) ?? numberOrNull(e.score),
    });
  }
  return served;
}

/**
 * Hash over the ordered served list (§2): (rank, chunk_id,
 * embed_content_hash or chunk_id when null) per entry.
 */
export async function servedSetHash(served: readonly ServedEntry[]): Promise<string> {
  return sha256Hex(canonicalJson(served.map((e) => [e.rank, e.chunk_id, e.embed_content_hash ?? e.chunk_id])));
}

export interface AnsweredQuery {
  queryId: string;
  query: string;
  /** The search's parameters; hashed into the series key (§4.3). */
  parameters: Record<string, unknown>;
  versions: Versions;
  result: unknown;
}

/** Build the archived answer and its index draft for one answered query. */
export async function buildArchivedAnswer(
  answered: AnsweredQuery,
  capturedAt: Date,
  allowsQueryText: boolean,
): Promise<{ answer: ArchivedAnswer; draft: EnvelopeDraft<QueryArchiveIndexPayload>; fileName: string }> {
  const ts = capturedAt.toISOString();
  const served = servedEntries(answered.result);
  const [queryTextHash, parametersHash, servedHash, versionsDigest] = await Promise.all([
    sha256Hex(answered.query),
    sha256Hex(canonicalJson(answered.parameters)),
    servedSetHash(served),
    sha256Hex(canonicalJson(answered.versions)),
  ]);
  const answer: ArchivedAnswer = {
    schema: "atlas-query-archive/v1",
    query_id: answered.queryId,
    ts,
    ...(allowsQueryText ? { query: answered.query } : {}),
    query_text_hash: queryTextHash,
    parameters_hash: parametersHash,
    served_set_hash: servedHash,
    versions: answered.versions,
    versions_digest: versionsDigest,
    parameters: answered.parameters,
    served,
  };
  const fileName = archiveFileName(ts);
  const draft: EnvelopeDraft<QueryArchiveIndexPayload> = {
    objectId: queryArchiveObjectId(answered.queryId),
    family: "search_history",
    class: "query-archive",
    capturedAt: ts,
    inputsRef: inputsRef(fileName, answered.queryId),
    payload: {
      query_id: answered.queryId,
      query_text_hash: queryTextHash,
      parameters_hash: parametersHash,
      served_set_hash: servedHash,
      ts,
      versions_digest: versionsDigest,
    },
  };
  return { answer, draft, fileName };
}

export type ArchiveOutcome =
  | { archived: true; version: number; fileName: string }
  | { archived: false };

/**
 * Archive one answered query: the answer line to the day's cold-tier
 * file first, then its index row (the row points at the file, so the
 * file must land first). Nothing is written without a binding, a sink,
 * or while the class is disabled.
 */
export async function recordArchivedAnswer(
  db: D1Database | undefined,
  sink: ArchiveSink | undefined,
  answered: AnsweredQuery,
  now: () => number = Date.now,
): Promise<ArchiveOutcome> {
  if (!db || !sink) return { archived: false };
  const store = new RetainedObjectStore(db, now);
  const rule = await store.getClass("query-archive");
  if (!rule?.enabled) return { archived: false };
  const { answer, draft, fileName } = await buildArchivedAnswer(answered, new Date(now()), rule.allowsQueryText);
  await sink.append(fileName, `${JSON.stringify(answer)}\n`);
  const stored = await store.append(draft);
  return { archived: true, version: stored.version, fileName };
}

/**
 * Round-trip (§9 G3 acceptance): resolve an index row through its
 * `inputs_ref` to the archived answer and verify the answer's hashes
 * against the index payload. Returns undefined when either side is
 * missing or the hashes disagree.
 */
export async function readArchivedAnswer(
  db: D1Database,
  sink: ArchiveSink,
  queryId: string,
): Promise<ArchivedAnswer | undefined> {
  const store = new RetainedObjectStore(db);
  const row = await store.current(queryArchiveObjectId(queryId));
  if (!row) return undefined;
  const payload = row.payload as QueryArchiveIndexPayload;
  const match = /^archive-file:(.+)#(.+)$/.exec(row.inputsRef);
  if (!match || match[2] !== queryId) return undefined;
  const text = await sink.read(match[1]!);
  if (text === undefined) return undefined;
  for (const line of text.split("\n")) {
    if (!line.trim()) continue;
    const answer = JSON.parse(line) as ArchivedAnswer;
    if (answer.query_id !== queryId) continue;
    if (
      answer.query_text_hash !== payload.query_text_hash ||
      answer.parameters_hash !== payload.parameters_hash ||
      answer.served_set_hash !== payload.served_set_hash ||
      answer.versions_digest !== payload.versions_digest ||
      answer.ts !== payload.ts
    ) {
      return undefined;
    }
    return answer;
  }
  return undefined;
}
