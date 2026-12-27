// #8986 slice 3: read-only design-register audit oracle. Pure: no I/O, no
// persistence, no writes. A collector (slice 4) gathers the inputs; this module
// only decides what they say.
//
// The report keeps the four states of the design's monitor contract apart:
// findings are **missing** or **mismatched** drift on one issue, while
// **unavailable** and **stale** inputs are run-level gaps that make the run
// `incomplete`. An unreadable, partial, stale or unfilterable input never
// yields `clean`, and never turns into a false missing-board finding.
import { boardFilter, isBoardSnapshotAt, type BoardSnapshot } from "./design-boards.ts";

export const REGISTER_EPIC_URL = "https://github.com/developing-today/code/issues/8986";
export const REGISTER_VIEW = "Design Register";
export const REQUIRED_LABELS = ["design", "epic/design-register"];
const DOC_BLOB = "https://github.com/developing-today/code/blob/main/";

/** Repair-item invariants, as defined in doc/living/design-register-intake-and-repair.md. */
export type RegisterInvariant =
  | "duplicate-home"
  | "doc-gap"
  | "doc-missing"
  | "backlink-missing"
  | "label-missing"
  | "parent-link"
  | "wrong-parent"
  | "exception-gap"
  | "mirror-gap"
  | "checklist-gap";

export interface RegisterCandidate {
  /** owner/name */
  repo: string;
  number: number;
  /** Canonical issue URL; also the board-item and backlink identity. */
  url: string;
  /** False when the collector could not read the issue (permission, rate limit). */
  readable: boolean;
  state: "open" | "closed";
  labels: string[];
  /** The area epic label the register expects, when one applies. */
  areaEpicLabel?: string | null;
  /** URL of the native parent issue, or null when it has none. */
  nativeParentUrl: string | null;
  /** Repository-relative paths of linked canonical docs on code's main. */
  docLinks: string[];
  /** A body line saying why no design record exists yet ("doc-gap: …"). */
  docGapReason?: string | null;
  /** Listed in the #8986 body checklist. */
  onBodyChecklist: boolean;
}

export interface RegisterException {
  issueUrl: string;
  parentUrl: string;
  /** Line present under "Linking exceptions" on #8986. */
  recordedOnRegister: boolean;
  /** Matching note on the native parent's tracking issue. */
  recordedOnParent: boolean;
  reason: string;
}

export interface RegisterAuditInput {
  runAt: string;
  /** Source query / scope the candidate set came from. */
  scope: string;
  candidates: RegisterCandidate[];
  /** False when candidate pagination did not finish. */
  candidatesComplete: boolean;
  /** Committed doc paths on main, or null when the tree could not be read. */
  committedDocs: string[] | null;
  /** Doc path → issue URLs the doc links to, or null when docs could not be read.
   * A committed linked path with no entry counts as unread; `[]` means read, no links. */
  docBacklinks: Record<string, string[]> | null;
  exceptions: RegisterException[];
  /** Cached Project #4 snapshot, or null when none was available. */
  board: BoardSnapshot | null;
  /** Repositories whose issues can be placed on org Project #4. */
  boardEligibleRepos: string[];
  maxSnapshotAgeMs: number;
}

export interface RegisterFinding {
  /** Stable dedupe key: issue + invariant. */
  key: string;
  issueUrl: string;
  invariant: RegisterInvariant;
  kind: "missing" | "mismatched";
  expected: string;
  observed: string;
  evidence: string[];
}

export interface RunGap {
  source: "candidates" | "issue" | "docs" | "board";
  kind: "unavailable" | "stale";
  detail: string;
  evidence: string[];
}

export type BoardCheck = "member" | "missing" | "outside-view" | "not-eligible" | "unavailable" | "stale";

export interface EligibilityRecord {
  issueUrl: string;
  boardEligible: boolean;
  reason: string;
  boardCheck: BoardCheck;
}

export interface RegisterAuditReport {
  status: "clean" | "findings" | "incomplete";
  runAt: string;
  scope: string;
  boardGeneratedAt: string | null;
  counts: {
    candidates: number;
    checked: number;
    boardEligible: number;
    notBoardEligible: number;
    exceptionsApplied: number;
    findings: number;
  };
  gaps: RunGap[];
  findings: RegisterFinding[];
  eligibility: EligibilityRecord[];
}

const shortRef = (c: RegisterCandidate) => `${c.repo}#${c.number}`;
const docUrl = (path: string) => DOC_BLOB + path.replace(/^\/+/, "");

type BoardState =
  | { usable: false; check: "unavailable" | "stale" }
  | { usable: true; inView: Set<string>; onBoard: Set<string>; complete: boolean };

function boardState(input: RegisterAuditInput, gaps: RunGap[]): BoardState {
  const board = input.board;
  if (!board || !isBoardSnapshotAt(board, Date.parse(input.runAt))) {
    gaps.push({
      source: "board",
      kind: "unavailable",
      detail: board ? "Project #4 snapshot is malformed" : "Board data unavailable",
      evidence: [],
    });
    return { usable: false, check: "unavailable" };
  }
  const age = Date.parse(input.runAt) - Date.parse(board.generatedAt);
  if (!(age <= input.maxSnapshotAgeMs)) {
    gaps.push({
      source: "board",
      kind: "stale",
      detail: `Project #4 snapshot from ${board.generatedAt} is older than the ${input.maxSnapshotAgeMs} ms limit`,
      evidence: [board.url],
    });
    return { usable: false, check: "stale" };
  }
  const view = board.views.find((v) => v.name === REGISTER_VIEW);
  const matches = view ? boardFilter(view.filter) : null;
  if (!view || !matches) {
    gaps.push({
      source: "board",
      kind: "unavailable",
      detail: view ? "View filter unsupported; open the GitHub view" : "Named view unavailable in the cached board",
      evidence: [board.url],
    });
    return { usable: false, check: "unavailable" };
  }
  const complete = board.totalItems === board.items.length;
  if (!complete)
    gaps.push({
      source: "board",
      kind: "unavailable",
      detail: `${board.totalItems - board.items.length} of ${board.totalItems} board items unreadable`,
      evidence: [board.url],
    });
  return {
    usable: true,
    inView: new Set(board.items.filter(matches).map((i) => i.url)),
    onBoard: new Set(board.items.map((i) => i.url)),
    complete,
  };
}

export function auditDesignRegister(input: RegisterAuditInput): RegisterAuditReport {
  const gaps: RunGap[] = [];
  const findings = new Map<string, RegisterFinding>();
  const add = (c: RegisterCandidate, f: Omit<RegisterFinding, "key" | "issueUrl">) => {
    const key = `${shortRef(c)}:${f.invariant}`;
    if (!findings.has(key)) findings.set(key, { key, issueUrl: c.url, ...f });
  };

  if (!input.candidatesComplete)
    gaps.push({
      source: "candidates",
      kind: "unavailable",
      detail: "Candidate set incomplete (pagination did not finish)",
      evidence: [],
    });
  if (input.committedDocs === null)
    gaps.push({ source: "docs", kind: "unavailable", detail: "Committed doc tree unavailable", evidence: [] });
  if (input.docBacklinks === null)
    gaps.push({ source: "docs", kind: "unavailable", detail: "Doc contents unavailable for backlinks", evidence: [] });

  const board = boardState(input, gaps);
  const committed = input.committedDocs ? new Set(input.committedDocs) : null;
  const eligibleRepos = new Set(input.boardEligibleRepos.map((r) => r.toLowerCase()));
  const readable = input.candidates.filter((c) => c.readable);
  const eligibility = new Map<RegisterCandidate, EligibilityRecord>();
  let exceptionsApplied = 0;

  const eligibilityOf = (c: RegisterCandidate, check: () => BoardCheck): EligibilityRecord => {
    const eligible = eligibleRepos.has(c.repo.toLowerCase());
    return {
      issueUrl: c.url,
      boardEligible: eligible,
      reason: eligible
        ? `${c.repo} issues can be placed on org Project #4`
        : `${c.repo} is outside the org; its issues cannot be placed on Project #4`,
      boardCheck: eligible ? check() : "not-eligible",
    };
  };

  // duplicate-home: two open issues claim the same canonical doc.
  const homes = new Map<string, RegisterCandidate[]>();
  for (const c of readable)
    if (c.state === "open") for (const p of new Set(c.docLinks)) homes.set(p, [...(homes.get(p) ?? []), c]);
  for (const [path, owners] of homes)
    if (owners.length > 1)
      for (const c of owners)
        add(c, {
          invariant: "duplicate-home",
          kind: "mismatched",
          expected: `one open tracking issue for ${path}`,
          observed: `${owners.length} open issues: ${owners.map(shortRef).join(", ")}`,
          evidence: [docUrl(path), ...owners.filter((o) => o !== c).map((o) => o.url)],
        });

  for (const c of readable) {
    // Canonical doc and reciprocal link.
    if (c.docLinks.length === 0) {
      if (!c.docGapReason)
        add(c, {
          invariant: "doc-gap",
          kind: "missing",
          expected: "a linked design record, or a stated doc-gap reason",
          observed: "no design record linked",
          evidence: [c.url],
        });
    } else if (committed) {
      const absent = c.docLinks.filter((p) => !committed.has(p));
      if (absent.length)
        add(c, {
          invariant: "doc-missing",
          kind: "missing",
          expected: "linked design record committed on main",
          observed: `not on main: ${absent.join(", ")}`,
          evidence: [c.url, ...absent.map(docUrl)],
        });
      const present = c.docLinks.filter((p) => committed.has(p));
      const backlinks = input.docBacklinks;
      const read = backlinks ? present.filter((p) => Array.isArray(backlinks[p])) : [];
      const linksBack = read.some((p) => backlinks![p]!.includes(c.url));
      if (backlinks && !linksBack && read.length < present.length)
        gaps.push({
          source: "docs",
          kind: "unavailable",
          detail: `Backlinks unread for ${present.filter((p) => !read.includes(p)).join(", ")}`,
          evidence: [c.url],
        });
      else if (present.length && backlinks && !linksBack)
        add(c, {
          invariant: "backlink-missing",
          kind: "missing",
          expected: `a linked design record links back to ${shortRef(c)}`,
          observed: `no backlink in ${present.join(", ")}`,
          evidence: [c.url, ...present.map(docUrl)],
        });
    }

    // Labels.
    const have = new Set(c.labels.map((l) => l.toLowerCase()));
    const want = [...REQUIRED_LABELS, ...(c.areaEpicLabel ? [c.areaEpicLabel] : [])];
    const lacking = want.filter((l) => !have.has(l.toLowerCase()));
    if (lacking.length)
      add(c, {
        invariant: "label-missing",
        kind: "missing",
        expected: `labels ${want.join(", ")}`,
        observed: `missing ${lacking.join(", ")}`,
        evidence: [c.url],
      });

    // Parent, exceptions and body checklist.
    const exception = input.exceptions.find((e) => e.issueUrl === c.url);
    if (exception) {
      exceptionsApplied++;
      if (c.nativeParentUrl !== exception.parentUrl)
        add(c, {
          invariant: "wrong-parent",
          kind: c.nativeParentUrl ? "mismatched" : "missing",
          expected: `native parent ${exception.parentUrl} (recorded exception)`,
          observed: c.nativeParentUrl ? `native parent ${c.nativeParentUrl}` : "no native parent",
          evidence: [c.url, exception.parentUrl],
        });
      if (!exception.recordedOnRegister || !exception.recordedOnParent)
        add(c, {
          invariant: "exception-gap",
          kind: "missing",
          expected: "exception recorded on #8986 and on the native parent",
          observed: [
            exception.recordedOnRegister ? null : "absent from #8986 Linking exceptions",
            exception.recordedOnParent ? null : "absent from the native parent",
          ]
            .filter(Boolean)
            .join("; "),
          evidence: [c.url, REGISTER_EPIC_URL, exception.parentUrl],
        });
    } else if (c.nativeParentUrl === null) {
      add(c, {
        invariant: "parent-link",
        kind: "missing",
        expected: `native parent ${REGISTER_EPIC_URL}`,
        observed: "no native parent and no exception row",
        evidence: [c.url, REGISTER_EPIC_URL],
      });
    } else if (c.nativeParentUrl !== REGISTER_EPIC_URL) {
      add(c, {
        invariant: "wrong-parent",
        kind: "mismatched",
        expected: `native parent ${REGISTER_EPIC_URL}`,
        observed: `native parent ${c.nativeParentUrl}`,
        evidence: [c.url, c.nativeParentUrl],
      });
    }
    if (c.nativeParentUrl === REGISTER_EPIC_URL && !c.onBodyChecklist)
      add(c, {
        invariant: "checklist-gap",
        kind: "missing",
        expected: "listed in the #8986 body checklist",
        observed: "native sub-issue absent from the checklist",
        evidence: [c.url, REGISTER_EPIC_URL],
      });

    // Board mirror, only for issues that can be placed on Project #4.
    const record = eligibilityOf(c, () =>
      !board.usable
        ? board.check
        : board.inView.has(c.url)
          ? "member"
          : board.onBoard.has(c.url)
            ? "outside-view"
            : board.complete
              ? "missing"
              : "unavailable",
    );
    eligibility.set(c, record);
    const check = record.boardCheck;
    if (check === "missing" || check === "outside-view")
      add(c, {
        invariant: "mirror-gap",
        kind: check === "missing" ? "missing" : "mismatched",
        expected: `in the Project #4 "${REGISTER_VIEW}" view`,
        observed: check === "missing" ? "not on Project #4" : "on Project #4 but outside the view's filter",
        evidence: [c.url, input.board!.url],
      });
  }
  for (const c of input.candidates)
    if (!c.readable) {
      gaps.push({ source: "issue", kind: "unavailable", detail: `${shortRef(c)} unreadable`, evidence: [c.url] });
      eligibility.set(
        c,
        eligibilityOf(c, () => "unavailable"),
      );
    }

  const sorted = [...findings.values()].sort((a, b) => a.key.localeCompare(b.key));
  const decisions = input.candidates.map((c) => eligibility.get(c)!);
  const generatedAt =
    input.board && isBoardSnapshotAt(input.board, Date.parse(input.runAt)) ? input.board.generatedAt : null;
  return {
    status: gaps.length ? "incomplete" : sorted.length ? "findings" : "clean",
    runAt: input.runAt,
    scope: input.scope,
    boardGeneratedAt: generatedAt,
    counts: {
      candidates: input.candidates.length,
      checked: readable.length,
      boardEligible: decisions.filter((e) => e.boardEligible).length,
      notBoardEligible: decisions.filter((e) => !e.boardEligible).length,
      exceptionsApplied,
      findings: sorted.length,
    },
    gaps,
    findings: sorted,
    eligibility: decisions,
  };
}
