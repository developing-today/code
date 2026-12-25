/**
 * Hosted reconcile engine, verify-only (#19427).
 *
 * Oracle: the fixture cases in test/fixtures/reconcile-conformance.json,
 * each a board snapshot with the findings and mutation plan the
 * specification requires (#9060 §3, §7, §10, §12; component A design §5
 * and §7 invariants 2 and 5). The suite also pins the properties that
 * hold for every case: nothing is applied, no planned operation removes
 * a label, every mutation carries its writer and epoch, every generated
 * block passes the v1 Metadata validator, and input order does not
 * change the report.
 */
import { describe, expect, test } from "bun:test";
import type { ProjectPoolItem } from "../src/collector/pool.ts";
import { findingRow, RECONCILE_ENGINE, type ReconcileInput, reconcileBoard } from "../src/reconcile/engine.ts";
import { validateMetadataBlock } from "../src/tenant-store/schema.ts";
import fixtures from "./fixtures/reconcile-conformance.json";

interface FixtureCase {
  name: string;
  spec: string;
  items: { item: Partial<ProjectPoolItem> & { ref: string }; metadata: unknown }[];
  findings: { kind: string; subjectRef: string; blockers?: unknown }[];
  plan: { op: string; ref: string; labels?: string[]; replacesInvalidBlock?: boolean; direct_parent?: unknown }[];
}

const NOW = "2026-12-04T00:00:00.000Z";

function poolItem(partial: Partial<ProjectPoolItem> & { ref: string }): ProjectPoolItem {
  const at = partial.ref.lastIndexOf("#");
  const repo = partial.ref.slice(0, at);
  const number = Number(partial.ref.slice(at + 1));
  return {
    id: `item-${number}`,
    url: `https://github.com/${repo}/issues/${number}`,
    projectUrl: "https://github.com/orgs/developing-today/projects/4",
    repo,
    number,
    issueUrl: `https://github.com/${repo}/issues/${number}`,
    title: `item ${number}`,
    state: "open",
    contentKind: "issue",
    status: null,
    area: null,
    horizon: null,
    kind: null,
    ...partial,
  };
}

function inputFor(fixture: FixtureCase): ReconcileInput {
  return {
    boardId: "fixture-board",
    writer: "hosted",
    epoch: 3,
    now: NOW,
    items: fixture.items.map((entry) => ({ item: poolItem(entry.item), metadata: entry.metadata })),
  };
}

const cases = (fixtures as { cases: FixtureCase[] }).cases;

describe("reconcile engine conformance fixtures (#19427)", () => {
  for (const fixture of cases) {
    test(`${fixture.name} [${fixture.spec}]`, () => {
      const report = reconcileBoard(inputFor(fixture));
      expect(
        report.findings.map((finding) => ({
          kind: finding.kind,
          subjectRef: finding.subjectRef,
          ...(finding.kind === "closure-gate-skipped" ? { blockers: finding.detail.blockers } : {}),
        })),
      ).toEqual(fixture.findings);
      expect(
        report.plan.map((mutation) =>
          mutation.op === "add-labels"
            ? { op: mutation.op, ref: mutation.ref, labels: mutation.labels }
            : {
                op: mutation.op,
                ref: mutation.ref,
                replacesInvalidBlock: mutation.replacesInvalidBlock,
                direct_parent: mutation.block.direct_parent,
              },
        ),
      ).toEqual(fixture.plan);
    });
  }
});

describe("reconcile engine invariants over every fixture", () => {
  test("verify-only: nothing is applied", () => {
    for (const fixture of cases) {
      const report = reconcileBoard(inputFor(fixture));
      expect(report.mode).toBe("verify-only");
      expect(report.applied).toBe(0);
    }
  });

  test("labels are only ever added (design §7 invariant 5)", () => {
    for (const fixture of cases) {
      for (const mutation of reconcileBoard(inputFor(fixture)).plan) {
        expect(["add-labels", "write-metadata"]).toContain(mutation.op);
        if (mutation.op === "add-labels") expect(mutation.labels.length).toBeGreaterThan(0);
      }
    }
  });

  test("every mutation carries its writer, epoch and check (design §7 invariant 2)", () => {
    for (const fixture of cases) {
      for (const mutation of reconcileBoard(inputFor(fixture)).plan) {
        expect(mutation.provenance).toMatchObject({ writer: "hosted", epoch: 3, engine: RECONCILE_ENGINE });
        expect(mutation.provenance.check.length).toBeGreaterThan(0);
      }
    }
  });

  test("every generated block passes the v1 Metadata validator and names its writer", () => {
    let blocks = 0;
    for (const fixture of cases) {
      for (const mutation of reconcileBoard(inputFor(fixture)).plan) {
        if (mutation.op !== "write-metadata") continue;
        blocks++;
        expect(validateMetadataBlock(mutation.block)).toEqual([]);
        expect(mutation.block.provenance).toMatchObject({ writer: "hosted", epoch: 3, ingested_at: NOW });
      }
    }
    expect(blocks).toBeGreaterThan(0);
  });

  test("input order does not change the report", () => {
    for (const fixture of cases) {
      const input = inputFor(fixture);
      const reversed = { ...input, items: [...input.items].reverse() };
      expect(reconcileBoard(reversed)).toEqual(reconcileBoard(input));
    }
  });

  test("finding rows fit pm_reconcile_findings and are stable across re-runs", () => {
    const closure = cases.find((fixture) => fixture.findings.some((f) => f.kind === "closure-gate-skipped"));
    expect(closure).toBeDefined();
    const report = reconcileBoard(inputFor(closure as FixtureCase));
    const rows = report.findings.map((finding) => findingRow(report, finding, NOW));
    const again = reconcileBoard(inputFor(closure as FixtureCase)).findings.map((finding) =>
      findingRow(report, finding, NOW),
    );
    expect(rows).toEqual(again);
    expect(rows[0]).toMatchObject({
      board_id: "fixture-board",
      kind: "closure-gate-skipped",
      severity: "error",
      writer: "hosted",
      epoch: 3,
      recorded_at: NOW,
    });
    expect(JSON.parse(rows[0]?.detail_json ?? "{}")).toHaveProperty("blockers");
  });
});

describe("non-record-writer check (#19428)", () => {
  const epic = {
    item: poolItem({ ref: "developing-today/code#1", kind: "Epic", labels: ["kind/epic", "epic/alpha"] }),
    metadata: null,
  };
  const stamped = (writer: string, epoch: number) => ({
    item: poolItem({ ref: "developing-today/code#2", parentRef: "developing-today/code#1" }),
    metadata: {
      pm_meta: 1,
      direct_parent: { repo: "developing-today/code", number: 1, kind: "epic" },
      links: [],
      lineage: { design: null, roadmap_item: null, priority: null },
      provenance: { writer, epoch },
    },
  });
  const run = (writer: string, epoch: number) =>
    reconcileBoard({
      boardId: "fixture-board",
      writer: "hosted",
      epoch: 4,
      now: NOW,
      items: [epic, stamped(writer, epoch)],
      lease: { boardId: "fixture-board", writer: "hosted", epoch: 4, heartbeatAt: NOW },
    }).findings.filter((finding) => finding.kind === "non-record-writer");

  test("the writer of record at the current epoch, or any writer at an earlier epoch, is not flagged", () => {
    expect(run("hosted", 4)).toEqual([]);
    expect(run("laptop", 3)).toEqual([]);
  });

  test("another writer at the current epoch, or any writer at a later epoch, is flagged", () => {
    expect(run("laptop", 4).map((finding) => finding.subjectRef)).toEqual(["developing-today/code#2"]);
    expect(run("hosted", 5)).toHaveLength(1);
  });

  test("without a lease the check does not run", () => {
    const report = reconcileBoard({
      boardId: "b",
      writer: "hosted",
      epoch: 4,
      now: NOW,
      items: [epic, stamped("laptop", 9)],
    });
    expect(report.findings.filter((finding) => finding.kind === "non-record-writer")).toEqual([]);
  });
});
