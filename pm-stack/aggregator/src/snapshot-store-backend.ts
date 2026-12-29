// The usage-snapshot store a batch job should read, chosen by the same
// PM_AGG_STORE_BACKEND switch the aggregator uses (store-backend.ts).
//
// Under PM_AGG_STORE_BACKEND=turso the aggregator drains the gatherer's
// outbox into Turso fleet-platform and the laptop snapshot directory
// stops growing. A job that kept reading the directory scored a frozen
// history: the 2026-12-07 quota weekly review (#12694, #13591) would
// have reported the week ending 2026-12-04, the directory's last line.
import { createTursoSnapshotsRemote } from "./remote-stores.ts";
import type { SqlClient } from "./sql-client.ts";
import { SnapshotStore } from "./snapshots.ts";
import { parseStoreBackend, type StoreBackendKind } from "./store-backend.ts";
import { getTursoStoreClient } from "./turso-stores.ts";

export interface SelectedSnapshotStore {
  backend: StoreBackendKind;
  store: SnapshotStore;
  /** One line naming where records come from, for the job's log. */
  describe: string;
}

/** The snapshot store for `dir` under the configured backend. In turso
 *  mode the directory is neither read nor written, and an unavailable
 *  Turso client fails the read rather than falling back to the frozen
 *  directory. An unknown backend value throws, as at aggregator start. */
export function selectSnapshotStore(
  dir: string,
  env: Record<string, string | undefined> = process.env,
  getClient: () => Promise<SqlClient | null> = getTursoStoreClient,
): SelectedSnapshotStore {
  const backend = parseStoreBackend(env);
  if (backend === "turso") {
    return {
      backend,
      store: new SnapshotStore(dir, createTursoSnapshotsRemote(getClient)),
      describe: "snapshot store: Turso fleet-platform (PM_AGG_STORE_BACKEND=turso)",
    };
  }
  return { backend, store: new SnapshotStore(dir), describe: `snapshot store: files in ${dir}` };
}
