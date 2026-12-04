import { expect, test } from "bun:test";
import type { BoardEntry, BoardSnapshot } from "../src/design-boards.ts";
import {
  auditDesignRegister,
  REGISTER_EPIC_URL,
  type RegisterAuditInput,
  type RegisterCandidate,
} from "../src/design-register-audit.ts";
import {
  exitCodeForAuditStatus,
  parseDesignRegisterAuditArgs,
  reportPaths,
} from "../src/design-register-audit-cli.ts";

const CODE = "https://github.com/developing-today/code/issues/";
const runAt = "2026-12-02T12:00:00.000Z";
const fresh = "2026-12-02T11:50:00.000Z";

const candidate = (number: number, extra: Partial<RegisterCandidate> = {}): RegisterCandidate => ({
  repo: "developing-today/code",
  number,
  url: `${CODE}${number}`,
  readable: true,
  state: "open",
  labels: ["design", "epic/design-register"],
  nativeParentUrl: REGISTER_EPIC_URL,
  docLinks: [`doc/2026-11-01_design_${number}.md`],
  onBodyChecklist: true,
  ...extra,
});
const card = (url: string, labels = ["design"]): BoardEntry => ({
  id: url,
  title: url,
  url,
  status: "Proposed",
  area: null,
  theme: null,
  repo: "developing-today/code",
  milestone: null,
  labels,
  start: null,
  target: null,
});
const board = (items: BoardEntry[], extra: Partial<BoardSnapshot> = {}): BoardSnapshot => ({
  number: 4,
  url: "https://github.com/orgs/developing-today/projects/4",
  generatedAt: fresh,
  totalItems: items.length,
  views: [{ id: "v1", name: "Design Register", layout: "TABLE_LAYOUT", filter: "label:design" }],
  items,
  ...extra,
});
const input = (candidates: RegisterCandidate[], extra: Partial<RegisterAuditInput> = {}): RegisterAuditInput => {
  const docs = candidates.flatMap((c) => c.docLinks);
  return {
    runAt,
    scope: "label:design OR parent:#8986",
    candidates,
    candidatesComplete: true,
    committedDocs: docs,
    docBacklinks: Object.fromEntries(
      candidates.flatMap((c) => c.docLinks.map((p) => [p, [c.url]] as [string, string[]])),
    ),
    exceptions: [],
    board: board(candidates.filter((c) => c.repo === "developing-today/code").map((c) => card(c.url))),
    boardEligibleRepos: ["developing-today/code"],
    maxSnapshotAgeMs: 15 * 60_000,
    ...extra,
  };
};
const invariants = (r: ReturnType<typeof auditDesignRegister>) => r.findings.map((f) => f.key);

test("correctly linked member is clean", () => {
  const r = auditDesignRegister(input([candidate(8820)]));
  expect(r.status).toBe("clean");
  expect(r.findings).toEqual([]);
  expect(r.gaps).toEqual([]);
  expect(r.eligibility).toEqual([
    {
      issueUrl: `${CODE}8820`,
      boardEligible: true,
      reason: "developing-today/code issues can be placed on org Project #4",
      boardCheck: "member",
    },
  ]);
  expect(r.counts).toMatchObject({ candidates: 1, checked: 1, boardEligible: 1, findings: 0 });
});

test("missing doc: linked record not on main, and no record linked at all", () => {
  const notOnMain = candidate(8821);
  const noRecord = candidate(8822, { docLinks: [] });
  const stated = candidate(8823, { docLinks: [], docGapReason: "design not yet written" });
  const r = auditDesignRegister(input([notOnMain, noRecord, stated], { committedDocs: [] }));
  expect(r.status).toBe("findings");
  expect(invariants(r)).toEqual(["developing-today/code#8821:doc-missing", "developing-today/code#8822:doc-gap"]);
  expect(r.findings[0]).toMatchObject({ kind: "missing", observed: "not on main: doc/2026-11-01_design_8821.md" });
  expect(r.findings[0]!.evidence).toContain(
    "https://github.com/developing-today/code/blob/main/doc/2026-11-01_design_8821.md",
  );
});

test("doc without a reciprocal link is a backlink finding", () => {
  const c = candidate(8824);
  const r = auditDesignRegister(input([c], { docBacklinks: { [c.docLinks[0]!]: [`${CODE}1`] } }));
  expect(invariants(r)).toEqual(["developing-today/code#8824:backlink-missing"]);
});

test("missing label names exactly the absent labels, area epic included", () => {
  const c = candidate(8825, { labels: ["design"], areaEpicLabel: "epic/storage" });
  const r = auditDesignRegister(input([c]));
  expect(invariants(r)).toEqual(["developing-today/code#8825:label-missing"]);
  expect(r.findings[0]!.observed).toBe("missing epic/design-register, epic/storage");
});

test("wrong parent and missing parent are distinct invariants", () => {
  const wrong = candidate(8826, { nativeParentUrl: `${CODE}8988` });
  const none = candidate(8827, { nativeParentUrl: null });
  const r = auditDesignRegister(input([wrong, none]));
  expect(invariants(r)).toEqual(["developing-today/code#8826:wrong-parent", "developing-today/code#8827:parent-link"]);
  expect(r.findings[0]!.kind).toBe("mismatched");
});

test("documented cross-epic exception (#8833 under #8988) is clean", () => {
  const c = candidate(8833, { nativeParentUrl: `${CODE}8988`, onBodyChecklist: false });
  const exceptions = [
    {
      issueUrl: `${CODE}8833`,
      parentUrl: `${CODE}8988`,
      recordedOnRegister: true,
      recordedOnParent: true,
      reason: "storage epic owns the native parent link",
    },
  ];
  const r = auditDesignRegister(input([c], { exceptions }));
  expect(r.status).toBe("clean");
  expect(r.counts.exceptionsApplied).toBe(1);

  const half = auditDesignRegister(input([c], { exceptions: [{ ...exceptions[0]!, recordedOnParent: false }] }));
  expect(invariants(half)).toEqual(["developing-today/code#8833:exception-gap"]);
  const moved = auditDesignRegister(
    input([{ ...c, nativeParentUrl: REGISTER_EPIC_URL, onBodyChecklist: true }], { exceptions }),
  );
  expect(invariants(moved)).toEqual(["developing-today/code#8833:wrong-parent"]);
});

test("native sub-issue missing from the body checklist", () => {
  const r = auditDesignRegister(input([candidate(8828, { onBodyChecklist: false })]));
  expect(invariants(r)).toEqual(["developing-today/code#8828:checklist-gap"]);
});

test("two open issues on one doc are a duplicate home for each", () => {
  const a = candidate(8829, { docLinks: ["doc/shared.md"] });
  const b = candidate(8830, { docLinks: ["doc/shared.md"] });
  const r = auditDesignRegister(input([a, b], { docBacklinks: { "doc/shared.md": [a.url, b.url] } }));
  expect(invariants(r)).toEqual([
    "developing-today/code#8829:duplicate-home",
    "developing-today/code#8830:duplicate-home",
  ]);
});

test("unsupported view filter is incomplete, never a mirror gap", () => {
  const b = board([], {
    views: [{ id: "v", name: "Design Register", layout: "TABLE_LAYOUT", filter: "label:design*" }],
  });
  const r = auditDesignRegister(input([candidate(8831)], { board: b }));
  expect(r.status).toBe("incomplete");
  expect(r.gaps).toEqual([
    {
      source: "board",
      kind: "unavailable",
      detail: "View filter unsupported; open the GitHub view",
      evidence: ["https://github.com/orgs/developing-today/projects/4"],
    },
  ]);
  expect(r.findings).toEqual([]);
  expect(r.eligibility[0]!.boardCheck).toBe("unavailable");
});

test("absent snapshot is incomplete, never an empty board", () => {
  const r = auditDesignRegister(input([candidate(8832)], { board: null }));
  expect(r.status).toBe("incomplete");
  expect(r.gaps.map((g) => g.detail)).toEqual(["Board data unavailable"]);
  expect(r.findings).toEqual([]);
  expect(r.boardGeneratedAt).toBeNull();
});

test("malformed snapshot and missing named view are unavailable", () => {
  const malformed = auditDesignRegister(input([candidate(8834)], { board: { ...board([]), totalItems: -1 } }));
  expect(malformed.gaps.map((g) => g.detail)).toEqual(["Project #4 snapshot is malformed"]);
  const noView = auditDesignRegister(input([candidate(8834)], { board: board([], { views: [] }) }));
  expect(noView.gaps.map((g) => g.detail)).toEqual(["Named view unavailable in the cached board"]);
  expect([malformed.status, noView.status]).toEqual(["incomplete", "incomplete"]);
});

test("personal-repository issue is not board-eligible and gets no false mirror finding", () => {
  const personal = candidate(12, {
    repo: "dezren39/hatch-personal",
    url: "https://github.com/dezren39/hatch-personal/issues/12",
  });
  const r = auditDesignRegister(input([personal]));
  expect(r.status).toBe("clean");
  expect(r.findings).toEqual([]);
  expect(r.eligibility[0]).toEqual({
    issueUrl: "https://github.com/dezren39/hatch-personal/issues/12",
    boardEligible: false,
    reason: "dezren39/hatch-personal is outside the org; its issues cannot be placed on Project #4",
    boardCheck: "not-eligible",
  });
  expect(r.counts.notBoardEligible).toBe(1);
});

test("stale snapshot is incomplete, never clean", () => {
  const r = auditDesignRegister(
    input([candidate(8835)], { board: board([card(`${CODE}8835`)], { generatedAt: "2026-12-01T00:00:00.000Z" }) }),
  );
  expect(r.status).toBe("incomplete");
  expect(r.gaps[0]).toMatchObject({ source: "board", kind: "stale" });
  expect(r.eligibility[0]!.boardCheck).toBe("stale");
});

test("eligible issue off the board, or outside the view, is a mirror gap", () => {
  const off = candidate(8836);
  const outside = candidate(8837);
  const r = auditDesignRegister(input([off, outside], { board: board([card(outside.url, ["epic/design-register"])]) }));
  expect(r.findings.map((f) => [f.key, f.kind])).toEqual([
    ["developing-today/code#8836:mirror-gap", "missing"],
    ["developing-today/code#8837:mirror-gap", "mismatched"],
  ]);
  expect(r.eligibility.map((e) => e.boardCheck)).toEqual(["missing", "outside-view"]);
});

test("partial snapshot cannot prove absence", () => {
  const r = auditDesignRegister(input([candidate(8838)], { board: board([], { totalItems: 3 }) }));
  expect(r.status).toBe("incomplete");
  expect(r.findings).toEqual([]);
  expect(r.eligibility[0]!.boardCheck).toBe("unavailable");
});

test("snapshot timestamps are judged against runAt, not the wall clock", () => {
  const ahead = board([card(`${CODE}8843`)], { generatedAt: "2026-12-02T13:00:00.000Z" });
  const r = auditDesignRegister(input([candidate(8843)], { board: ahead }));
  expect(r.status).toBe("incomplete");
  expect(r.gaps.map((g) => g.detail)).toEqual(["Project #4 snapshot is malformed"]);
  expect(r.boardGeneratedAt).toBeNull();
  const old = auditDesignRegister(
    input([candidate(8843)], {
      runAt: "2020-01-01T00:10:00.000Z",
      board: board([card(`${CODE}8843`)], { generatedAt: "2020-01-01T00:05:00.000Z" }),
    }),
  );
  expect(old.status).toBe("clean");
  expect(old.boardGeneratedAt).toBe("2020-01-01T00:05:00.000Z");
});

test("an unread backlink entry is a gap, not a backlink finding", () => {
  const c = candidate(8844);
  const unread = auditDesignRegister(input([c], { docBacklinks: {} }));
  expect(unread.status).toBe("incomplete");
  expect(unread.findings).toEqual([]);
  expect(unread.gaps).toEqual([
    {
      source: "docs",
      kind: "unavailable",
      detail: "Backlinks unread for doc/2026-11-01_design_8844.md",
      evidence: [c.url],
    },
  ]);
  const two = candidate(8845, { docLinks: ["doc/a.md", "doc/b.md"] });
  const covered = auditDesignRegister(input([two], { docBacklinks: { "doc/a.md": [two.url] } }));
  expect(covered.status).toBe("clean");
});

test("incomplete inputs never produce a clean bill of health", () => {
  const cases: Partial<RegisterAuditInput>[] = [
    { candidatesComplete: false },
    { committedDocs: null },
    { docBacklinks: null },
    { board: null },
  ];
  for (const extra of cases) expect(auditDesignRegister(input([candidate(8839)], extra)).status).toBe("incomplete");
  const unreadable = auditDesignRegister(input([candidate(8840, { readable: false })]));
  expect(unreadable.status).toBe("incomplete");
  expect(unreadable.counts).toMatchObject({ candidates: 1, checked: 0, boardEligible: 1 });
  expect(unreadable.findings).toEqual([]);
  expect(unreadable.eligibility).toEqual([
    {
      issueUrl: `${CODE}8840`,
      boardEligible: true,
      reason: "developing-today/code issues can be placed on org Project #4",
      boardCheck: "unavailable",
    },
  ]);
});

test("rerunning the same input is idempotent with stable keys", () => {
  const i = input([candidate(8841, { labels: [] }), candidate(8842, { nativeParentUrl: null })]);
  const a = auditDesignRegister(i);
  const b = auditDesignRegister(structuredClone(i));
  expect(b).toEqual(a);
  expect(new Set(a.findings.map((f) => f.key)).size).toBe(a.findings.length);
});

test("cli_exit_nonzero_on_incomplete_audit", async () => {
  // Oracle: an incomplete audit is not a successful scheduled run, even
  // though its dated report is still written for recovery inspection.
  const report = auditDesignRegister(input([candidate(8843)], { board: null }));
  expect(report.status).toBe("incomplete");
  expect(exitCodeForAuditStatus(report.status)).toBe(1);
  expect(exitCodeForAuditStatus("clean")).toBe(0);
  expect(exitCodeForAuditStatus("findings")).toBe(0);
});

test("audit CLI parses the complete command before any work", () => {
  expect(
    parseDesignRegisterAuditArgs([
      "--feed",
      "feed.json",
      "--repo-root",
      "/repo",
      "--out-dir",
      "reports",
    ]),
  ).toEqual({
    ok: true,
    args: { feedPath: "feed.json", repoRoot: "/repo", outDir: "reports" },
  });
  expect(
    parseDesignRegisterAuditArgs(["--feed", "feed.json", "--repo-root", "/repo", "--out", "x.md", "--typo"])
      .ok,
  ).toBe(false);
  expect(parseDesignRegisterAuditArgs(["--feed", "--repo-root", "/repo", "--out", "x.md"]).ok).toBe(false);
  expect(
    parseDesignRegisterAuditArgs(["--feed", "a", "--feed", "b", "--repo-root", "/repo", "--out", "x.md"])
      .ok,
  ).toBe(false);
  expect(
    parseDesignRegisterAuditArgs([
      "--feed",
      "feed.json",
      "--repo-root",
      "/repo",
      "--out",
      "x.md",
      "--out-dir",
      "reports",
    ]).ok,
  ).toBe(false);
});

test("dated audit reports are stable by day and status", () => {
  const parsed = parseDesignRegisterAuditArgs([
    "--feed",
    "feed.json",
    "--repo-root",
    "/repo",
    "--out-dir",
    "reports",
  ]);
  if (!parsed.ok) throw new Error(parsed.error);
  const runAt = "2026-12-04T10:00:00.000Z";
  expect(reportPaths(parsed.args, "incomplete", runAt)).toEqual({
    markdown: "reports/design-register-audit-2026-12-04-incomplete.md",
    json: "reports/design-register-audit-2026-12-04-incomplete.json",
  });
  expect(reportPaths(parsed.args, "clean", runAt).markdown).toBe(
    "reports/design-register-audit-2026-12-04-clean.md",
  );
});
