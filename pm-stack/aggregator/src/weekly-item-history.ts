import { captureItemHistory, type ItemHistoryCutoff, type ItemHistoryStore } from "./item-history.ts";
import type { ProjectPoolItem } from "./model.ts";

export interface WeeklyItemHistoryInput {
  pool: ProjectPoolItem[];
  poolAvailable: boolean;
  /** Stable coverage anchor; changes only when the coverage week rotates. */
  anchorAt: string;
  /** Time the pool observation was read by the aggregator. */
  fetchedAt: string;
}

/**
 * Persist the project's weekly item-history observation. The stable anchor
 * is also the store's idempotency key, so repeated requests and retries
 * cannot count the same week twice. An unavailable pool is recorded as an
 * explicit incomplete cutoff with no items, never as a complete zero week.
 *
 * Append errors are intentionally returned to the caller: a server-owned
 * writer can log them and retry the same anchor on its next pass.
 */
export async function persistWeeklyItemHistory(
  store: Pick<ItemHistoryStore, "append">,
  input: WeeklyItemHistoryInput,
): Promise<boolean> {
  const cutoff: ItemHistoryCutoff = captureItemHistory(
    input.poolAvailable ? input.pool : [],
    {
      source: "projects-pool",
      fetchedAt: input.fetchedAt,
      complete: input.poolAvailable,
      unavailable: !input.poolAvailable,
    },
    input.anchorAt,
  );
  return store.append(cutoff);
}
