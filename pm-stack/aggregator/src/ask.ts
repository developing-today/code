// #18557 (#1255 v1 slice 1): the grounded, read-only /ask answer service.
//
// Design contract (doc/2026-12-02T21-58-34Z_design_conversational_layer):
// the service may read ONLY registered aggregator sources. It cannot issue
// raw SQL, fetch arbitrary URLs, call GitHub directly, run a shell command,
// or invoke any downstream/write API — this module imports no store, no
// fetch, and no actions surface, so a read-only turn structurally cannot
// write. Every factual answer item carries a canonical citation (ref,
// title, url) plus the source's observedAt and freshness state, both taken
// from the source read itself, never inferred. Fixture-backed, stale,
// missing, and unavailable sources are named explicitly. Unknown sources
// and unmatched questions are refused with a useful explanation (or a
// clarification request) instead of an answer filled from model memory.
// The server persists nothing here: a turn is a pure function of the
// registered readers' current reads.

export interface AskCitation {
  ref: string;
  title: string;
  url: string;
  observedAt: string | null;
  freshness: AskFreshness;
}

export type AskFreshness = "current" | "stale" | "fixture" | "missing" | "unavailable";

export interface AskSourceRow {
  ref: string;
  title: string;
  url: string;
  /** The factual text for this row, built from source fields only. */
  text: string;
  /** When the source last observed this row (ISO), when it carries one. */
  updatedAt?: string | null;
}

export interface AskSourceRead {
  rows: AskSourceRow[];
  /** When the source read was observed (ISO); null = the source carries
   *  no observation stamp, which the answer names as "missing". */
  observedAt: string | null;
  /** True when the read is fixture-backed rather than live. */
  fixture?: boolean;
}

export interface AskSource {
  /** Registry key; the only names a question may address. */
  name: string;
  /** Human label shown in refusals/clarifications listing what exists. */
  label: string;
  read(): Promise<AskSourceRead>;
}

export interface AskAnswerItem {
  text: string;
  citations: AskCitation[];
}

export type AskResponse =
  | {
      kind: "answer";
      source: string;
      freshness: AskFreshness;
      observedAt: string | null;
      items: AskAnswerItem[];
    }
  | {
      kind: "unavailable";
      source: string;
      freshness: "unavailable" | "missing";
      observedAt: null;
      message: string;
      items: [];
    }
  | {
      kind: "clarification" | "refusal";
      message: string;
      sources: string[];
      items: [];
    };

export interface AskOptions {
  /** Age past which a live read is named stale. Default 60 minutes. */
  staleAfterMs?: number;
  now?: Date;
  /** Cap on answer items per turn. Default 10. */
  limit?: number;
}

const DEFAULT_STALE_AFTER_MS = 60 * 60 * 1000;
const DEFAULT_LIMIT = 10;

export function freshnessOf(read: AskSourceRead, opts: AskOptions = {}): AskFreshness {
  if (read.fixture) return "fixture";
  if (read.observedAt === null) return "missing";
  const observed = Date.parse(read.observedAt);
  if (Number.isNaN(observed)) return "missing";
  const now = (opts.now ?? new Date()).getTime();
  return now - observed > (opts.staleAfterMs ?? DEFAULT_STALE_AFTER_MS) ? "stale" : "current";
}

const REF_PATTERN = /[\w.-]+\/[\w.-]+#\d+/g;
const TOKEN_SPLIT = /[^a-z0-9#]+/;

function tokens(text: string): string[] {
  return text
    .toLowerCase()
    .split(TOKEN_SPLIT)
    .filter((t) => t.length >= 3);
}

/** Score a row against the question: an exact canonical-ref mention is
 *  decisive; otherwise shared title/text tokens. Zero = no match. */
export function scoreRow(question: string, row: AskSourceRow): number {
  const refs: string[] = question.match(REF_PATTERN) ?? [];
  if (refs.includes(row.ref)) return 1000;
  const wanted = new Set(tokens(question));
  if (wanted.size === 0) return 0;
  const hay = new Set(tokens(`${row.title} ${row.text} ${row.ref}`));
  let score = 0;
  for (const t of wanted) if (hay.has(t)) score += 1;
  return score;
}

export class AskService {
  private readonly sources = new Map<string, AskSource>();

  constructor(sources: AskSource[]) {
    for (const source of sources) {
      if (this.sources.has(source.name)) throw new Error(`duplicate ask source: ${source.name}`);
      this.sources.set(source.name, source);
    }
  }

  sourceNames(): string[] {
    return [...this.sources.keys()];
  }

  /** #18559: the current row for one canonical ref in a registered
   *  source, or null when the source is unregistered, unreadable, or
   *  carries no such row. Proposal validation resolves its cited
   *  target through this read — the same registered readers as
   *  answer(), never a new fetch path. */
  async findRow(sourceName: string, ref: string): Promise<AskSourceRow | null> {
    const source = this.sources.get(sourceName);
    if (!source) return null;
    let read: AskSourceRead;
    try {
      read = await source.read();
    } catch {
      return null;
    }
    return read.rows.find((row) => row.ref === ref) ?? null;
  }

  /** Answer one stateless turn. `sourceName` must name a registered
   *  source; anything else is refused — there is no fallback reader, no
   *  arbitrary URL, and no model memory behind this service. */
  async answer(question: string, sourceName: string, opts: AskOptions = {}): Promise<AskResponse> {
    const names = this.sourceNames();
    const q = question.trim();
    if (q.length === 0) {
      return {
        kind: "clarification",
        message: "Ask a question about a registered aggregator source so the answer can cite it.",
        sources: names,
        items: [],
      };
    }
    const source = this.sources.get(sourceName);
    if (!source) {
      return {
        kind: "refusal",
        message:
          `No registered aggregator source named "${sourceName}". ` +
          `Answers are grounded only in registered sources (${names.join(", ") || "none registered"}); ` +
          "unregistered sources, arbitrary URLs, and model memory are not presented as observed fact.",
        sources: names,
        items: [],
      };
    }
    let read: AskSourceRead;
    try {
      read = await source.read();
    } catch {
      return {
        kind: "unavailable",
        source: source.name,
        freshness: "unavailable",
        observedAt: null,
        message: `The ${source.label} source is unavailable right now; no answer is offered rather than filling the gap from memory.`,
        items: [],
      };
    }
    const freshness = freshnessOf(read, opts);
    if (read.rows.length === 0) {
      return {
        kind: "unavailable",
        source: source.name,
        freshness: "missing",
        observedAt: null,
        message: `The ${source.label} source returned no records, so there is nothing citable to answer from.`,
        items: [],
      };
    }
    const limit = opts.limit ?? DEFAULT_LIMIT;
    const scored = read.rows.map((row) => ({ row, score: scoreRow(q, row) }));
    // An exact canonical-ref mention is decisive: when any row matches
    // it, token overlap with other rows must not dilute the answer.
    const exact = scored.filter((m) => m.score >= 1000);
    const matched = (exact.length > 0 ? exact : scored.filter((m) => m.score > 0))
      .sort((a, b) => b.score - a.score)
      .slice(0, limit);
    if (matched.length === 0) {
      return {
        kind: "clarification",
        message:
          `No ${source.label} record matches that question. Try naming a canonical ref (owner/repo#number) ` +
          "or a word from the record's title; unsupported questions are not answered from memory.",
        sources: names,
        items: [],
      };
    }
    return {
      kind: "answer",
      source: source.name,
      freshness,
      observedAt: read.observedAt,
      items: matched.map(({ row }) => ({
        text: row.text,
        citations: [
          { ref: row.ref, title: row.title, url: row.url, observedAt: read.observedAt, freshness },
        ],
      })),
    };
  }
}

function esc(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

/** The /ask page: a form plus, when a turn was run server-side, its
 *  answer items with citation links. The browser owns the visible
 *  transcript (session storage); the server stores no prompts or
 *  responses (#1255 design: no server-side transcript in v1).
 *  #18559: `proposalHtml` is the pre-rendered confirmation section for
 *  one typed action proposal (see ask-proposals.ts); the answer form
 *  itself still submits nothing — only a proposal's explicit confirm
 *  button can send an action. */
export function renderAsk(
  response: AskResponse | null,
  sourceNames: string[],
  question = "",
  source = "",
  proposalHtml = "",
): string {
  const options = sourceNames
    .map((name) => `<option value="${esc(name)}"${name === source ? " selected" : ""}>${esc(name)}</option>`)
    .join("");
  let result = "";
  if (response?.kind === "answer") {
    const items = response.items
      .map((item) => {
        const cites = item.citations
          .map(
            (c) =>
              `<a href="${esc(c.url)}">${esc(c.ref)}</a> <span class="ask-freshness">${esc(c.freshness)}` +
              `${c.observedAt ? ` · observed ${esc(c.observedAt)}` : " · no observation stamp"}</span>`,
          )
          .join(" ");
        return `<li><p>${esc(item.text)}</p><p class="ask-citations">${cites}</p></li>`;
      })
      .join("");
    result = `<section class="ask-answer"><h2>Answer</h2><p>Source: ${esc(response.source)} · freshness: ${esc(response.freshness)}</p><ul>${items}</ul></section>`;
  } else if (response) {
    result = `<section class="ask-answer"><h2>${response.kind === "clarification" ? "Clarification needed" : "No grounded answer"}</h2><p>${esc(response.message)}</p></section>`;
  }
  return (
    `<!doctype html><html><head><meta charset="utf-8"><title>Ask — PM aggregator</title></head><body>` +
    `<main><h1>Ask</h1>` +
    `<p>Grounded, read-only answers from registered aggregator sources only. Every factual item cites its source and freshness; asking never submits an action — a proposed action is sent only by its own explicit confirm button.</p>` +
    `<form method="get" action="/ask"><label>Question <input name="q" value="${esc(question)}" size="60"></label> ` +
    `<label>Source <select name="source">${options}</select></label> <button type="submit">Ask</button></form>` +
    result +
    proposalHtml +
    `</main></body></html>`
  );
}
