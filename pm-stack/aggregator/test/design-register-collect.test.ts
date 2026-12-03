import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { auditDesignRegister } from "../src/design-register-audit.ts";
import {
  collectRegisterInput,
  extractBacklinks,
  extractDocLinks,
  parseExceptionLedger,
  parseRegisterBody,
  EXCEPTION_LEDGER_PATH,
  type RestIssue,
} from "../src/design-register-collect.ts";
import { renderRegisterReport } from "../src/design-register-report.ts";
import type { BoardSnapshot } from "../src/design-boards.ts";

const REPO = "https://github.com/developing-today/code/issues/";
const API = "https://api.github.com/repos/developing-today/code/issues/";
const runAt = "2026-12-02T12:00:00.000Z";

test("register body: checklist members and the exception issue only", () => {
  const body = [
    "Linking exceptions: #8833 — natively parented under the epic/storage epic (#8988).",
    "- [ ] Every child below carries the label",
    "- [x] #8864",
    "- [ ] #8833",
    "* [X] #8811 trailing text",
  ].join("\n");
  expect(parseRegisterBody(body)).toEqual({ checklist: [8864, 8833, 8811], exceptionIssues: [8833] });
});

test("exception ledger: the committed slice 1 ledger yields #8833 under #8988", () => {
  const ledger = readFileSync(join(import.meta.dir, "../../..", EXCEPTION_LEDGER_PATH), "utf8");
  expect(parseExceptionLedger(ledger).map(({ issue, parent }) => ({ issue, parent }))).toEqual([
    { issue: 8833, parent: 8988 },
  ]);
  expect(parseExceptionLedger("# nothing here")).toEqual([]);
});

test("doc links: paths and blob URLs, a stated doc-gap reason, no traversal", () => {
  const body =
    "Design: doc/2026-11-25_design_x.md and https://github.com/developing-today/code/blob/main/pm-stack/y.md\n" +
    "Also doc/../secret.md\n- doc-gap: design not yet written";
  expect(extractDocLinks(body)).toEqual({
    paths: ["doc/2026-11-25_design_x.md", "pm-stack/y.md"],
    docGapReason: "design not yet written",
  });
  expect(extractDocLinks("no links")).toEqual({ paths: [], docGapReason: null });
});

test("backlinks: bare refs resolve to this repository, full URLs keep theirs", () => {
  expect(extractBacklinks("Tracking: #8820. See https://github.com/dezren39/nix/issues/12 and a#9 x/#7")).toEqual([
    "https://github.com/developing-today/code/issues/8820",
    "https://github.com/dezren39/nix/issues/12",
  ]);
});

// ---- collector over a fake GitHub -------------------------------------------------
const issue = (n: number, extra: Partial<RestIssue> = {}): RestIssue => ({
  number: n,
  html_url: `${REPO}${n}`,
  state: "open",
  body: `Design record: doc/d${n}.md`,
  labels: [{ name: "design" }, { name: "epic/design-register" }],
  parent_issue_url: `${API}8986`,
  ...extra,
});
const LEDGER = [
  "### 2.3 Cross-epic exception (1)",
  "",
  "| Issue | State | Canonical doc | Native parent | Exception |",
  "| ----- | ----- | ------------- | ------------- | --------- |",
  "| #3    | OPEN  | doc/d3.md     | #8988 (`epic/storage`) | cross-epic |",
].join("\n");

interface World {
  epicBody: string;
  subIssues: RestIssue[];
  labelled: RestIssue[];
  extra: Record<number, RestIssue>;
  docs: Record<string, string>;
  failPaths?: RegExp;
  docThrows?: boolean;
}
const world = (over: Partial<World> = {}): World => ({
  epicBody: "Linking exceptions: #3 — under the storage epic.\n- [ ] #1\n- [ ] #2\n- [ ] #3",
  subIssues: [issue(1), issue(2)],
  labelled: [issue(1), issue(2), issue(3, { parent_issue_url: `${API}8988` })],
  extra: { 8988: issue(8988, { body: "Cross-label member: #3 stays here." }) },
  docs: {
    [EXCEPTION_LEDGER_PATH]: LEDGER,
    "doc/d1.md": "Tracking issue: #1",
    "doc/d2.md": "Tracking issue: #2",
    "doc/d3.md": "Tracking issue: #3",
  },
  ...over,
});
const board = (urls: string[]): BoardSnapshot => ({
  number: 4,
  url: "https://github.com/orgs/developing-today/projects/4",
  generatedAt: "2026-12-02T11:00:00.000Z",
  totalItems: urls.length,
  views: [{ id: "v", name: "Design Register", layout: "TABLE_LAYOUT", filter: "label:design" }],
  items: urls.map((url) => ({
    id: url,
    title: url,
    url,
    status: null,
    area: null,
    theme: null,
    repo: "developing-today/code",
    milestone: null,
    labels: ["design"],
    start: null,
    target: null,
  })),
});
function fakeFetch(w: World) {
  const calls: string[] = [];
  const fn = async (input: string | URL | Request) => {
    const url = new URL(String(input));
    calls.push(url.pathname + url.search);
    if (w.failPaths?.test(url.pathname + url.search)) return new Response("{}", { status: 502 });
    const page = Number(url.searchParams.get("page") ?? "1");
    const paged = (rows: RestIssue[]) => rows.slice((page - 1) * 100, page * 100);
    const m = /\/issues\/([0-9]+)(\/sub_issues)?$/.exec(url.pathname);
    if (url.pathname.endsWith("/issues")) return Response.json(paged(w.labelled));
    if (m?.[2]) return Response.json(paged(w.subIssues));
    if (m) {
      const n = Number(m[1]);
      if (n === 8986) return Response.json(issue(8986, { body: w.epicBody, parent_issue_url: null }));
      const found = w.extra[n] ?? [...w.labelled, ...w.subIssues].find((i) => i.number === n);
      return found ? Response.json(found) : new Response("{}", { status: 404 });
    }
    return new Response("{}", { status: 404 });
  };
  return { fn, calls };
}
async function run(w: World, boardUrls: string[] | null = [`${REPO}1`, `${REPO}2`, `${REPO}3`], maxPages?: number) {
  const { fn } = fakeFetch(w);
  const input = await collectRegisterInput({
    token: "t",
    fetchFn: fn as typeof fetch,
    readDoc: async (p) => {
      if (w.docThrows && p !== EXCEPTION_LEDGER_PATH) throw new Error("EIO");
      return w.docs[p] ?? null;
    },
    board: boardUrls ? board(boardUrls) : null,
    runAt,
    maxPages,
  });
  return auditDesignRegister(input);
}

test("a clean, complete register reports zero findings", async () => {
  const r = await run(world());
  expect(r.status).toBe("clean");
  expect(r.findings).toEqual([]);
  expect(r.counts).toMatchObject({ candidates: 3, checked: 3, exceptionsApplied: 1 });
});

test("injected drift produces exactly the expected findings", async () => {
  const w = world();
  delete w.docs["doc/d2.md"]; // #2's record is not on main
  w.labelled.push(issue(4, { body: "no record yet", parent_issue_url: null })); // stray labelled design
  w.extra[8988] = issue(8988, { body: "storage epic, no cross-listing note" }); // exception unrecorded on parent
  const r = await run(w);
  expect(r.status).toBe("findings");
  expect(r.findings.map((f) => f.key)).toEqual([
    "developing-today/code#2:doc-missing",
    "developing-today/code#3:exception-gap",
    "developing-today/code#4:doc-gap",
    "developing-today/code#4:mirror-gap",
    "developing-today/code#4:parent-link",
  ]);
});

test("rerunning the same input renders the same report", async () => {
  const a = renderRegisterReport(await run(world()));
  const b = renderRegisterReport(await run(world()));
  expect(b).toBe(a);
  expect(a).toContain("# Design register audit, 2026-12-02");
  expect(a).toContain("- **Status:** clean");
});

test("unavailable data yields incomplete, never clean", async () => {
  const listingDown = await run(world({ failPaths: /\/issues\?state=all/ }));
  expect(listingDown.status).toBe("incomplete");
  expect(listingDown.gaps.map((g) => g.detail)).toContain("Candidate set incomplete (pagination did not finish)");
  const docsDown = await run(world({ docThrows: true }));
  expect(docsDown.status).toBe("incomplete");
  const noBoard = await run(world(), null);
  expect(noBoard.status).toBe("incomplete");
  expect(renderRegisterReport(noBoard)).toContain("not a clean bill of health");
  const memberDown = await run(
    world({
      failPaths: /\/issues\/2$/,
      subIssues: [issue(1)],
      labelled: [issue(1), issue(3, { parent_issue_url: `${API}8988` })],
    }),
  );
  expect(memberDown.status).toBe("incomplete");
  expect(memberDown.gaps.map((g) => g.detail)).toContain("developing-today/code#2 unreadable");
});

test("listings follow pages, and a capped listing is incomplete", async () => {
  const many = Array.from({ length: 150 }, (_, i) => issue(1000 + i, { parent_issue_url: null, body: "" }));
  const w = world({ labelled: many });
  const { fn, calls } = fakeFetch(w);
  const input = await collectRegisterInput({
    token: "t",
    fetchFn: fn as typeof fetch,
    readDoc: async (p) => w.docs[p] ?? null,
    board: null,
    runAt,
  });
  expect(input.candidates.length).toBeGreaterThanOrEqual(150);
  expect(calls.some((c) => c.includes("page=2"))).toBe(true);
  expect(input.candidatesComplete).toBe(true);
  const capped = await run(w, null, 1);
  expect(capped.gaps.map((g) => g.detail)).toContain("Candidate set incomplete (pagination did not finish)");
});

test("report escapes table cells and lists not-eligible issues", () => {
  const md = renderRegisterReport({
    status: "findings",
    runAt,
    scope: "s",
    boardGeneratedAt: null,
    counts: { candidates: 1, checked: 1, boardEligible: 0, notBoardEligible: 1, exceptionsApplied: 0, findings: 1 },
    gaps: [],
    findings: [
      {
        key: "o/r#1:label-missing",
        issueUrl: "https://github.com/o/r/issues/1",
        invariant: "label-missing",
        kind: "missing",
        expected: "a | b",
        observed: "line1\nline2",
        evidence: ["https://github.com/o/r/issues/1"],
      },
    ],
    eligibility: [
      {
        issueUrl: "https://github.com/o/r/issues/1",
        boardEligible: false,
        reason: "personal",
        boardCheck: "not-eligible",
      },
    ],
  });
  expect(md).toContain("| `o/r#1:label-missing` | missing | a \\| b | line1 line2 |");
  expect(md).toContain("## Not board-eligible\n\n- https://github.com/o/r/issues/1: personal");
});
