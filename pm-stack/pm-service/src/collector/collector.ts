/**
 * The hosted collector (component A design §3): a Cron-Trigger run
 * that ingests every board in the tenant DB's registry into the
 * tenant DB, fail-soft per board.
 *
 * Per run, per board (serialized through the board's IngestDO):
 * the tenancy seam mints a per-org App installation token for the
 * board's org — minted per run, used for that board's fetch, and
 * dropped; no token value is stored in the tenant DB, in DO state,
 * or anywhere else (E §2.3, test-pinned). A board whose budget is
 * spent defers; a board whose fetch fails records an ingest-failure
 * finding and keeps its previous pool rows; neither touches the
 * other boards. Snapshots are collected first and landed after
 * epic/spawn resolution over the MERGED pool, so cross-board
 * ancestry resolves exactly as it does on the laptop edition.
 *
 * Everything external is injected — collector store (or legacy SqlDb), token
 * provider, fetch, IngestDO factory, clock — so the whole run is
 * exercised in tests with no network and no Workers runtime. The
 * Worker entrypoint binds these to the real tenancy Worker token
 * function, the global fetch, and Durable Object namespaces.
 */
import type { SqlDb } from "../tenant-store/migrate.ts";
import type { BoardDef } from "../tenant-store/schema.ts";
import { fetchBoardSnapshot, type CollectorFetch, type RateBudget } from "./fetch.ts";
import { budgetExhausted, IngestDO, type IngestState } from "./ingest-do.ts";
import { resolveEpicRefs, resolveSpawnRollups, type ProjectAudit, type ProjectPoolItem } from "./pool.ts";
import { syncCollectorStore, type CollectorStore, type IngestFinding } from "./store.ts";

/**
 * The tenancy seam (design §3): mint a per-org GitHub App
 * installation token through the fleet rotation machinery. In
 * production this is the tenancy Worker's function; the returned
 * token lives only in the caller's frame for one board's fetch.
 */
export type TokenProvider = (org: string) => Promise<string>;

/** Supply exactly one storage mode; existing synchronous DB callers remain valid. */
export type CollectorDeps = CollectorRuntimeDeps &
  ({ db: SqlDb; store?: never } | { store: CollectorStore; db?: never });

interface CollectorRuntimeDeps {
  tokens: TokenProvider;
  fetchFn: CollectorFetch;
  /** The board's IngestDO (real DO stub in the Worker; an IngestDO
   * over MemoryIngestStorage in tests). */
  ingestDoFor: (boardId: string) => IngestDO;
  /** Poke the board's live-state DO after its tenant-DB snapshot commits. */
  boardDoFor: (boardId: string) => { snapshotLanded(snapshotId: string): Promise<void> };
  now?: () => string;
}

export type BoardOutcome =
  | {
      boardId: string;
      outcome: "landed";
      snapshotId: string;
      emittedEntries: number;
      pagesFetched: number;
      /** DB commit succeeded, but derived cursor persistence failed; next run re-fetches. */
      cursorError?: string;
    }
  | { boardId: string; outcome: "unchanged" }
  | { boardId: string; outcome: "deferred"; resetAt: number | null }
  | { boardId: string; outcome: "failed"; error: string };

export interface CollectorRunReport {
  generatedAt: string;
  boards: BoardOutcome[];
  /** Boards whose snapshots landed this run. */
  landedBoardIds: string[];
  failedBoardIds: string[];
}

interface CollectedBoard {
  board: BoardDef;
  snapshotId: string;
  items: ProjectPoolItem[];
  audit: ProjectAudit;
  counts: { reportedTotal: number; emittedEntries: number };
  bodies: Map<string, string>;
  pagesFetched: number;
  etag: string | null;
  revision: number;
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

async function recordIngestFinding(store: CollectorStore, input: IngestFinding): Promise<void> {
  try {
    await store.recordIngestFinding(input);
  } catch {
    // The DB may also reject diagnostic writes. The board's failure stays
    // in the run report; diagnostics must not abort unrelated boards.
  }
}

/** One full collector run over the registry. Never throws for a
 * per-board failure (those land in the report + findings); throws
 * only when the run itself cannot start (e.g. a corrupt registry). */
export async function runHostedCollector(deps: CollectorDeps): Promise<CollectorRunReport> {
  const now = deps.now ?? (() => new Date().toISOString());
  const generatedAt = now();
  const store = deps.store !== undefined ? deps.store : syncCollectorStore(deps.db);
  const boards = await store.loadRegistry();
  const outcomes = new Map<string, BoardOutcome>();
  const collected: CollectedBoard[] = [];

  for (const board of boards) {
    const outcome = await deps.ingestDoFor(board.id).runSerialized<BoardOutcome>(async (state) => {
      const runAt = now();
      const fail = async (error: unknown, rate: RateBudget): Promise<{ result: BoardOutcome; next: IngestState }> => {
        const message = errorMessage(error);
        await recordIngestFinding(store, {
          findingId: `ingest-${board.id}-${runAt}`,
          boardId: board.id,
          kind: "ingest-failure",
          severity: "error",
          summary: `hosted collector ingest failed for board ${board.id}: ${message}`,
          detail: { error: message },
          now: runAt,
        });
        return {
          result: { boardId: board.id, outcome: "failed", error: message },
          next: { ...state, rate, lastOutcome: "failed", lastRunAt: runAt },
        };
      };

      if (budgetExhausted(state.rate, runAt)) {
        await recordIngestFinding(store, {
          findingId: `ingest-${board.id}-${runAt}`,
          boardId: board.id,
          kind: "ingest-deferred",
          severity: "warning",
          summary: `hosted collector deferred board ${board.id}: GitHub rate budget exhausted until ${new Date(
            (state.rate.resetAt as number) * 1000,
          ).toISOString()}`,
          detail: { resetAt: state.rate.resetAt },
          now: runAt,
        });
        return {
          result: { boardId: board.id, outcome: "deferred", resetAt: state.rate.resetAt },
          next: { ...state, lastOutcome: "deferred", lastRunAt: runAt },
        };
      }

      let token: string;
      try {
        token = await deps.tokens(board.org);
      } catch (error) {
        return fail(error, state.rate);
      }
      let fetched: Awaited<ReturnType<typeof fetchBoardSnapshot>>;
      try {
        fetched = await fetchBoardSnapshot({
          token,
          fetchFn: deps.fetchFn,
          generatedAt,
          board,
          etag: state.etag,
        });
      } catch (error) {
        return fail(error, state.rate);
      }
      // The token's last use for this board is above; nothing below
      // receives it, and it is never written to any store.

      if (fetched.kind === "unchanged") {
        return {
          result: { boardId: board.id, outcome: "unchanged" },
          next: { ...state, etag: fetched.etag, rate: fetched.rate, lastOutcome: "unchanged", lastRunAt: runAt },
        };
      }
      // The zero-item guard the laptop collector applies to the
      // overall board: an empty export there is a broken read, not
      // a snapshot — fail the board rather than emptying its pool.
      if (!fetched.items.length && board.role === "overall") {
        return fail(new Error("board returned zero resolvable items"), fetched.rate);
      }
      const snapshotId = `snap-${board.id}-${generatedAt}`;
      collected.push({
        board,
        snapshotId,
        items: fetched.items,
        audit: fetched.audit,
        counts: fetched.counts,
        bodies: fetched.bodies,
        pagesFetched: fetched.pagesFetched,
        etag: fetched.etag,
        revision: (state.revision ?? 0) + 1,
      });
      return {
        result: {
          boardId: board.id,
          outcome: "landed",
          snapshotId,
          emittedEntries: fetched.counts.emittedEntries,
          pagesFetched: fetched.pagesFetched,
        },
        // Candidate only: a crash or failed DB transaction must leave the
        // conditional-fetch cursor pointing at the last committed snapshot.
        next: { ...state, rate: fetched.rate },
      };
    });
    outcomes.set(board.id, outcome);
  }

  // Cross-board ancestry resolves over the merged pool: epic and
  // spawn resolution run once over the union of this run's boards,
  // then each board's rows land with the resolved fields.
  if (collected.length) {
    const merged = resolveSpawnRollups(resolveEpicRefs(collected.flatMap((entry) => entry.items)));
    const resolvedByBoard = new Map<string, ProjectPoolItem[]>();
    for (const item of merged) {
      const list = resolvedByBoard.get(item.boardId as string) ?? [];
      list.push(item);
      resolvedByBoard.set(item.boardId as string, list);
    }
    for (const entry of collected) {
      let committed = false;
      let outcome: BoardOutcome;
      try {
        outcome = await deps.ingestDoFor(entry.board.id).runSerialized<BoardOutcome>(async (state) => {
          // A newer fetch/run owns the board now. In particular, do not land
          // stale rows, publish a stale cursor, or invalidate its revision.
          if (
            state.revision !== entry.revision ||
            (state.lastSnapshotAt !== null && state.lastSnapshotAt >= generatedAt)
          ) {
            return { result: { boardId: entry.board.id, outcome: "deferred", resetAt: null }, next: state };
          }
          const runAt = now();
          try {
            await store.landSnapshot({
              snapshotId: entry.snapshotId,
              boardId: entry.board.id,
              generatedAt,
              audit: entry.audit,
              counts: entry.counts,
              items: resolvedByBoard.get(entry.board.id) ?? [],
              bodies: entry.bodies,
              now: runAt,
            });
            committed = true;
          } catch (error) {
            const message = errorMessage(error);
            await recordIngestFinding(store, {
              findingId: `ingest-${entry.board.id}-${runAt}`,
              boardId: entry.board.id,
              kind: "ingest-failure",
              severity: "error",
              summary: `hosted collector landing failed for board ${entry.board.id}: ${message}`,
              detail: { error: message },
              now: runAt,
            });
            return {
              result: { boardId: entry.board.id, outcome: "failed", error: message },
              next: { ...state, lastOutcome: "failed", lastRunAt: runAt },
            };
          }
          return {
            result: {
              boardId: entry.board.id,
              outcome: "landed",
              snapshotId: entry.snapshotId,
              emittedEntries: entry.counts.emittedEntries,
              pagesFetched: entry.pagesFetched,
            },
            next: {
              ...state,
              etag: entry.etag,
              lastSnapshotAt: generatedAt,
              lastSnapshotId: entry.snapshotId,
              lastOutcome: "landed",
              lastRunAt: runAt,
            },
          };
        });
      } catch (error) {
        // runSerialized includes the storage read/write, not just the
        // callback. A cursor put can reject after a successful DB commit.
        // Keep that distinction explicit: committed data is landed, and
        // the old derived cursor remains safe to retry on the next run.
        const message = errorMessage(error);
        outcome = committed
          ? {
              boardId: entry.board.id,
              outcome: "landed",
              snapshotId: entry.snapshotId,
              emittedEntries: entry.counts.emittedEntries,
              pagesFetched: entry.pagesFetched,
              cursorError: message,
            }
          : { boardId: entry.board.id, outcome: "failed", error: message };
      }
      outcomes.set(entry.board.id, outcome);
      if (outcome.outcome === "landed") {
        // Notification is best-effort after DB commit and the cursor
        // persistence attempt. Failure cannot turn committed data into a failed land.
        try {
          await deps.boardDoFor(entry.board.id).snapshotLanded(entry.snapshotId);
        } catch {
          // A later live-state refresh can observe the committed snapshot.
        }
      }
    }
  }

  const boardOutcomes = boards.map((board) => outcomes.get(board.id) as BoardOutcome);
  return {
    generatedAt,
    boards: boardOutcomes,
    landedBoardIds: boardOutcomes.filter((o) => o.outcome === "landed").map((o) => o.boardId),
    failedBoardIds: boardOutcomes.filter((o) => o.outcome === "failed").map((o) => o.boardId),
  };
}

/**
 * The Cron Trigger entrypoint shape: a Worker `scheduled` handler
 * calls this with its bound deps. Kept as a factory so the binding
 * lives at the Worker edge and the run itself stays testable.
 */
export function createScheduledHandler(
  deps: CollectorDeps,
): (event: { cron: string; scheduledTime: number }) => Promise<CollectorRunReport> {
  return () => runHostedCollector(deps);
}
