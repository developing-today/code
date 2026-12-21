// #8986 slice 4: read-only collector for the design-register audit. It reads
// issues over GitHub REST, docs from a checkout and the cached Project #4
// snapshot from the fleet feed, and builds the input that
// design-register-audit.ts judges. It never writes to GitHub or the board.
//
// Anything it cannot read is reported as unread (`candidatesComplete: false`,
// a null doc set, an unreadable candidate or a missing snapshot), so the audit
// says `incomplete` rather than inventing a clean or a drift result.
import type { ProjectFetch } from "./projects.ts";
import type { BoardSnapshot } from "./design-boards.ts";
import {
  REGISTER_EPIC_URL,
  type RegisterAuditInput,
  type RegisterCandidate,
  type RegisterException,
} from "./design-register-audit.ts";

export const REGISTER_REPO = "developing-today/code";
export const REGISTER_EPIC = 8986;
export const REGISTER_LABEL = "epic/design-register";
export const EXCEPTION_LEDGER_PATH = "doc/2026-11-27_design_8986-register-schema.md";

const ISSUE_REF = /(?<![\w/#])#([1-9][0-9]*)\b/g;

/** Body checklist members and the issues named on its "Linking exceptions" lines. */
export function parseRegisterBody(body: string): { checklist: number[]; exceptionIssues: number[] } {
  const checklist: number[] = [];
  const exceptionIssues: number[] = [];
  for (const line of body.split(/\r?\n/)) {
    const item = /^\s*[-*]\s+\[[ xX]\]\s+#([1-9][0-9]*)\b/.exec(line);
    if (item) checklist.push(Number(item[1]));
    const exc = /^\s*linking exceptions?\s*:(.*)$/i.exec(line);
    if (exc) {
      // Only the issue named before the dash is the exception; refs after it describe the parent.
      const head = exc[1]!.split(/\s[—–-]\s/)[0]!;
      for (const m of head.matchAll(ISSUE_REF)) exceptionIssues.push(Number(m[1]));
    }
  }
  return { checklist: [...new Set(checklist)], exceptionIssues: [...new Set(exceptionIssues)] };
}

/** Rows of the ledger's cross-epic exception table: issue and recorded native parent. */
export function parseExceptionLedger(markdown: string): { issue: number; parent: number; reason: string }[] {
  const lines = markdown.split(/\r?\n/);
  const start = lines.findIndex((l) => /^#{2,4}\s.*cross-epic exception/i.test(l));
  if (start < 0) return [];
  const rows: { issue: number; parent: number; reason: string }[] = [];
  let header: string[] | null = null;
  for (const line of lines.slice(start + 1)) {
    if (/^#{1,4}\s/.test(line)) break;
    if (!line.trim().startsWith("|")) continue;
    const cells = line
      .trim()
      .replace(/^\||\|$/g, "")
      .split("|")
      .map((c) => c.trim());
    if (cells.every((c) => /^:?-+:?$/.test(c))) continue;
    if (!header) {
      header = cells.map((c) => c.toLowerCase());
      continue;
    }
    const col = (name: string) => cells[header!.findIndex((h) => h.includes(name))] ?? "";
    const issue = /#([1-9][0-9]*)/.exec(col("issue"));
    const parent = /#([1-9][0-9]*)/.exec(col("native parent"));
    if (issue && parent) rows.push({ issue: Number(issue[1]), parent: Number(parent[1]), reason: col("exception") });
  }
  return rows;
}

/** Repository-relative design-record paths linked from an issue body, and a stated doc-gap reason. */
export function extractDocLinks(body: string, repo = REGISTER_REPO): { paths: string[]; docGapReason: string | null } {
  const paths = new Set<string>();
  const blob = new RegExp(`https://github\\.com/${repo.replace("/", "\\/")}/blob/main/([\\w./-]+\\.md)`, "g");
  for (const m of body.matchAll(blob)) paths.add(m[1]!);
  for (const m of body.replace(blob, " ").matchAll(/(?<![\w/.-])((?:doc|docs|pm-stack)\/[\w./-]+\.md)\b/g))
    paths.add(m[1]!);
  const gap = /^\s*(?:[-*]\s+)?doc-gap\s*:\s*(.+)$/im.exec(body);
  return { paths: [...paths].filter((p) => !p.includes("..")).sort(), docGapReason: gap ? gap[1]!.trim() : null };
}

/** Issue URLs a design record links to: bare `#N` refs (this repo) and full issue URLs. */
export function extractBacklinks(text: string, repo = REGISTER_REPO): string[] {
  const urls = new Set<string>();
  for (const m of text.matchAll(/https:\/\/github\.com\/([\w.-]+\/[\w.-]+)\/issues\/([1-9][0-9]*)/g))
    urls.add(`https://github.com/${m[1]}/issues/${m[2]}`);
  for (const m of text.matchAll(ISSUE_REF)) urls.add(`https://github.com/${repo}/issues/${m[1]}`);
  return [...urls].sort();
}

/** One issue as GitHub REST returns it (only the fields the register reads). */
export interface RestIssue {
  number: number;
  html_url: string;
  state: string;
  body?: string | null;
  labels?: ({ name?: string } | string)[];
  parent_issue_url?: string | null;
  pull_request?: unknown;
}

const htmlIssueUrl = (apiUrl: string | null | undefined) => {
  const m = apiUrl ? /^https:\/\/api\.github\.com\/repos\/([^/]+\/[^/]+)\/issues\/([0-9]+)$/.exec(apiUrl) : null;
  return m ? `https://github.com/${m[1]}/issues/${m[2]}` : null;
};
const repoOf = (htmlUrl: string) =>
  /^https:\/\/github\.com\/([^/]+\/[^/]+)\/issues\//.exec(htmlUrl)?.[1] ?? REGISTER_REPO;

export interface CollectDeps {
  token: string;
  fetchFn?: ProjectFetch;
  /** Text of a repository-relative path on main; null when it does not exist; throws when unreadable. */
  readDoc: (path: string) => Promise<string | null>;
  /** The cached Project #4 snapshot from the fleet feed, or null. */
  board: BoardSnapshot | null;
  boardEligibleRepos?: string[];
  maxSnapshotAgeMs?: number;
  runAt?: string;
  /** Upper bound on pages per listing; a listing that hits it is incomplete. */
  maxPages?: number;
}

class ReadError extends Error {}

export async function collectRegisterInput(deps: CollectDeps): Promise<RegisterAuditInput> {
  const fetchFn = deps.fetchFn ?? fetch;
  const maxPages = deps.maxPages ?? 20;
  const get = async (path: string): Promise<unknown> => {
    const res = await fetchFn(`https://api.github.com${path}`, {
      headers: {
        Authorization: `Bearer ${deps.token}`,
        Accept: "application/vnd.github+json",
        "User-Agent": "pm-design-register-audit",
      },
      signal: AbortSignal.timeout(20_000),
    });
    if (!res.ok) throw new ReadError(`GitHub HTTP ${res.status} reading ${path}`);
    return res.json();
  };
  let complete = true;
  const list = async (path: string): Promise<RestIssue[]> => {
    const out: RestIssue[] = [];
    for (let page = 1; ; page++) {
      if (page > maxPages) {
        complete = false;
        return out;
      }
      const sep = path.includes("?") ? "&" : "?";
      const rows = await get(`${path}${sep}per_page=100&page=${page}`);
      if (!Array.isArray(rows)) throw new ReadError(`unexpected listing shape for ${path}`);
      out.push(...(rows as RestIssue[]));
      if (rows.length < 100) return out;
    }
  };

  const issues = new Map<number, RestIssue>();
  const unreadable = new Set<number>();
  let epicBody = "";
  try {
    const epic = (await get(`/repos/${REGISTER_REPO}/issues/${REGISTER_EPIC}`)) as RestIssue;
    epicBody = epic.body ?? "";
    for (const i of await list(`/repos/${REGISTER_REPO}/issues/${REGISTER_EPIC}/sub_issues`)) issues.set(i.number, i);
    const labelled = await list(
      `/repos/${REGISTER_REPO}/issues?state=all&labels=${encodeURIComponent(REGISTER_LABEL)}`,
    );
    for (const i of labelled) if (!i.pull_request && i.number !== REGISTER_EPIC) issues.set(i.number, i);
  } catch {
    // HTTP error, network failure or timeout: the candidate set is not known in full.
    complete = false;
  }
  const { checklist, exceptionIssues } = parseRegisterBody(epicBody);
  const fetchIssue = async (n: number) => {
    try {
      issues.set(n, (await get(`/repos/${REGISTER_REPO}/issues/${n}`)) as RestIssue);
    } catch {
      unreadable.add(n);
    }
  };
  for (const n of checklist) if (!issues.has(n)) await fetchIssue(n);
  // Refetch any listed issue whose listing row lacks the parent or body field.
  for (const [n, i] of issues) if (i.parent_issue_url === undefined || i.body === undefined) await fetchIssue(n);

  // Exception ledger: the committed file is the record of each cross-epic parent.
  let ledger: { issue: number; parent: number; reason: string }[] = [];
  let ledgerReadable = true;
  try {
    ledger = parseExceptionLedger((await deps.readDoc(EXCEPTION_LEDGER_PATH)) ?? "");
  } catch {
    ledgerReadable = false;
  }
  const parentBodies = new Map<number, string | null>();
  for (const row of ledger) {
    try {
      parentBodies.set(
        row.parent,
        ((await get(`/repos/${REGISTER_REPO}/issues/${row.parent}`)) as RestIssue).body ?? "",
      );
    } catch {
      parentBodies.set(row.parent, null);
      complete = false;
    }
  }
  const exceptions: RegisterException[] = ledger.map((row) => ({
    issueUrl: `https://github.com/${REGISTER_REPO}/issues/${row.issue}`,
    parentUrl: `https://github.com/${REGISTER_REPO}/issues/${row.parent}`,
    recordedOnRegister: exceptionIssues.includes(row.issue),
    recordedOnParent: [...(parentBodies.get(row.parent) ?? "").matchAll(ISSUE_REF)].some(
      (m) => Number(m[1]) === row.issue,
    ),
    reason: row.reason,
  }));

  const candidates: RegisterCandidate[] = [];
  for (const n of [...new Set([...issues.keys(), ...unreadable])].sort((a, b) => a - b)) {
    const i = issues.get(n);
    const url = i?.html_url ?? `https://github.com/${REGISTER_REPO}/issues/${n}`;
    if (!i || unreadable.has(n)) {
      candidates.push({
        repo: repoOf(url),
        number: n,
        url,
        readable: false,
        state: "open",
        labels: [],
        nativeParentUrl: null,
        docLinks: [],
        onBodyChecklist: checklist.includes(n),
      });
      continue;
    }
    const { paths, docGapReason } = extractDocLinks(i.body ?? "");
    candidates.push({
      repo: repoOf(url),
      number: n,
      url,
      readable: true,
      state: i.state === "closed" ? "closed" : "open",
      labels: (i.labels ?? []).map((l) => (typeof l === "string" ? l : (l.name ?? ""))).filter(Boolean),
      nativeParentUrl: htmlIssueUrl(i.parent_issue_url),
      docLinks: paths,
      docGapReason,
      onBodyChecklist: checklist.includes(n),
    });
  }

  // Committed docs and their backlinks, read from the checkout of main.
  let committedDocs: string[] | null = [];
  let docBacklinks: Record<string, string[]> | null = {};
  for (const path of [...new Set(candidates.flatMap((c) => c.docLinks))].sort()) {
    try {
      const text = await deps.readDoc(path);
      if (text !== null) {
        committedDocs!.push(path);
        docBacklinks![path] = extractBacklinks(text);
      }
    } catch {
      committedDocs = null;
      docBacklinks = null;
      break;
    }
  }
  // Without the ledger the exception set is unknown, so the candidate judgement is too.
  if (!ledgerReadable) complete = false;

  return {
    runAt: deps.runAt ?? new Date().toISOString(),
    scope: `${REGISTER_REPO}: native sub-issues of #${REGISTER_EPIC}, label ${REGISTER_LABEL} (all states), #${REGISTER_EPIC} body checklist`,
    candidates,
    candidatesComplete: complete,
    committedDocs,
    docBacklinks,
    exceptions,
    board: deps.board,
    boardEligibleRepos: deps.boardEligibleRepos ?? [REGISTER_REPO],
    maxSnapshotAgeMs: deps.maxSnapshotAgeMs ?? 24 * 60 * 60_000,
  };
}
