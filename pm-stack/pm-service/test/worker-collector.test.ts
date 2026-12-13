import { expect, test } from "bun:test";
import worker, { type PmServiceEnv } from "../src/worker.ts";
import type { CollectorDeps } from "../src/collector/collector.ts";
import { IngestDO, MemoryIngestStorage } from "../src/collector/ingest-do.ts";
import type { BoardDef } from "../src/tenant-store/schema.ts";

const NOW = "2026-12-11T09:00:00.000Z";

type ScheduledWorker = {
  scheduled?: (event: { cron: string; scheduledTime: number }, env: PmServiceEnv) => Promise<unknown>;
};
const scheduled = (worker as unknown as ScheduledWorker).scheduled;

const BOARD: BoardDef = {
  id: "board-1",
  org: "example",
  number: 1,
  nodeId: "PVT_board-1",
  url: "https://github.com/orgs/example/projects/1",
  role: "project",
  siblingOrder: 0,
  title: "Example",
};

test("scheduled Worker edge awaits the injected async collector and returns its report", async () => {
  const calls: string[] = [];
  const ingest = new IngestDO(new MemoryIngestStorage());
  const deps: CollectorDeps = {
    store: {
      async loadRegistry() {
        calls.push("registry");
        return [BOARD];
      },
      async landSnapshot() {
        calls.push("land");
      },
      async recordIngestFinding() {
        calls.push("finding");
      },
    },
    async tokens() {
      calls.push("token");
      return "fixture-token";
    },
    async fetchFn() {
      calls.push("fetch");
      return Response.json({
        data: {
          node: {
            title: BOARD.title,
            number: BOARD.number,
            url: BOARD.url,
            fields: { nodes: [] },
            views: { nodes: [] },
            items: { totalCount: 0, pageInfo: { hasNextPage: false, endCursor: null }, nodes: [] },
          },
        },
      });
    },
    ingestDoFor() {
      return ingest;
    },
    boardDoFor() {
      return {
        async snapshotLanded() {
          calls.push("notified");
        },
      };
    },
    now: () => NOW,
  };

  expect(scheduled).toBeFunction();
  if (!scheduled) return;
  const report = await scheduled({ cron: "0 * * * *", scheduledTime: Date.parse(NOW) }, {
    HOSTED_COLLECTOR: deps,
  } as PmServiceEnv);

  expect(report).toEqual({
    generatedAt: NOW,
    boards: [
      {
        boardId: BOARD.id,
        outcome: "landed",
        snapshotId: `snap-${BOARD.id}-${NOW}`,
        emittedEntries: 0,
        pagesFetched: 1,
      },
    ],
    landedBoardIds: [BOARD.id],
    failedBoardIds: [],
  });
  expect(calls).toEqual(["registry", "token", "fetch", "land", "notified"]);
});

test("scheduled Worker edge fails clearly when collector composition is absent", async () => {
  expect(scheduled).toBeFunction();
  if (!scheduled) return;
  await expect(scheduled({ cron: "0 * * * *", scheduledTime: Date.parse(NOW) }, {} as PmServiceEnv)).rejects.toThrow(
    "hosted collector is not configured",
  );
});
