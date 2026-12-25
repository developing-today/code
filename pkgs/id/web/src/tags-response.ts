/**
 * Validating parser for the GET /api/tags response (#7841).
 *
 * The endpoint may return a flat array of tags or an object carrying a
 * `tags` array. Anything else — a wrong-shape 200, a null body, entries
 * without a string `key`, entries whose `value` is not a string or
 * null — is a contract violation, and this parser fails closed by
 * returning null instead of handing the renderer data it would have to
 * guess at. Callers must treat null as a load failure (an explicit
 * error state), never as "the file has no tags": before this parser
 * existed, loadFileTags shape-trusted the body, so a wrong-shape 200
 * rendered the file as untagged, left the previous file's pills on
 * screen, or rendered coerced "[object Object]" pill labels.
 */
export interface FileTag {
  key: string;
  value: string | null;
  /**
   * Provenance (#26228): the iroh-docs author that wrote the tag and
   * when, in microseconds since the epoch. Present only when the server
   * sent it, so older servers and hand-built tags still parse.
   */
  author?: string;
  timestamp?: number;
}

export function parseTagsResponse(raw: unknown): FileTag[] | null {
  const list: unknown = Array.isArray(raw)
    ? raw
    : typeof raw === "object" && raw !== null
      ? (raw as { tags?: unknown }).tags
      : undefined;
  if (!Array.isArray(list)) return null;
  const tags: FileTag[] = [];
  for (const entry of list) {
    if (typeof entry !== "object" || entry === null) return null;
    const { key, value, author, timestamp } = entry as {
      key?: unknown;
      value?: unknown;
      author?: unknown;
      timestamp?: unknown;
    };
    if (typeof key !== "string") return null;
    if (value !== undefined && value !== null && typeof value !== "string") return null;
    if (author !== undefined && (typeof author !== "string" || author === "")) return null;
    if (timestamp !== undefined && !(Number.isSafeInteger(timestamp) && (timestamp as number) >= 0)) return null;
    const tag: FileTag = { key, value: value ?? null };
    if (author !== undefined) tag.author = author;
    if (timestamp !== undefined) tag.timestamp = timestamp as number;
    tags.push(tag);
  }
  return tags;
}

/**
 * The node an uploaded file came from (#26228). Uploads record it as the
 * system `origin` tag; it describes the file rather than labelling it,
 * so the header shows it on its own line instead of as a removable pill.
 */
export function fileOrigin(tags: readonly FileTag[]): string | null {
  const origin = tags.find((tag) => tag.key === "origin" && tag.value !== null && tag.value !== "");
  return origin?.value ?? null;
}

/** A long author or node id shortened for display; the full id stays in the tooltip. */
export function shortId(id: string): string {
  return id.length > 12 ? `${id.slice(0, 8)}…` : id;
}

/**
 * One line saying who applied a tag and when (#26228), or null when the
 * server sent neither. Timestamps are microseconds since the epoch and
 * are shown as a UTC minute so the text is the same in every time zone.
 */
export function tagProvenance(tag: FileTag): string | null {
  const parts: string[] = [];
  if (tag.author !== undefined) parts.push(`set by ${shortId(tag.author)}`);
  if (tag.timestamp !== undefined && tag.timestamp > 0) {
    const when = new Date(Math.floor(tag.timestamp / 1000));
    if (!Number.isNaN(when.getTime())) parts.push(`on ${when.toISOString().slice(0, 16).replace("T", " ")} UTC`);
  }
  return parts.length > 0 ? parts.join(" ") : null;
}

/**
 * Shape guard for `/ws/tags` broadcast events (#7983 item 2).
 *
 * The socket is server → client only and every `TagEvent` frame is a
 * JSON object carrying a string `type` tag (`set`, `del`, `del_all`,
 * `transfer`; see `book/reference/websockets.md`). `subject` identifies
 * the file a tag change belongs to (`transfer` frames carry `from`/`to`
 * instead), while `key`/`value` are log-only on this surface. Anything
 * else — a scalar, an array, null, an object without a string `type`,
 * or a present-but-wrong-typed `subject`/`key`/`value` — is not a tag
 * event, and this guard fails closed by returning null so the caller
 * ignores the frame instead of refreshing against fields it guessed at.
 */
export interface TagWsEvent {
  type: string;
  subject: string | null;
  key: string | null;
  value: string | null;
}

const isStringOrNull = (value: unknown): value is string | null => typeof value === "string" || value === null;

export function parseTagWsEvent(raw: unknown): TagWsEvent | null {
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) return null;
  const { type, subject, key, value } = raw as {
    type?: unknown;
    subject?: unknown;
    key?: unknown;
    value?: unknown;
  };
  if (typeof type !== "string") return null;
  if (subject !== undefined && !isStringOrNull(subject)) return null;
  if (key !== undefined && !isStringOrNull(key)) return null;
  if (value !== undefined && !isStringOrNull(value)) return null;
  return { type, subject: subject ?? null, key: key ?? null, value: value ?? null };
}
