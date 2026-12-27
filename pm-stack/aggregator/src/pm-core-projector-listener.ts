// Optional in-process Projector listener for the pm-core consolidation.
// The standalone pm-projector service remains the default until the later
// deployment slice switches its unit over.
import { openDb, migrate } from "../../projector/src/store.ts";
import { serve as serveProjector, type ServerEnv } from "../../projector/src/server.ts";
import { parsePort } from "../../projector/src/config.ts";

/**
 * Start the Projector HTTP listener only when pm-core explicitly opts in.
 * It always binds loopback, and it must use the same configured store as
 * the aggregator's in-process ProjectorReader rather than creating a second
 * default file database.
 */
export async function startPmCoreProjectorListener(
  env: Record<string, string | undefined>,
  reservedPorts: readonly number[],
): Promise<Bun.Server<unknown> | null> {
  const rawPort = env.PM_CORE_PROJECTOR_PORT;
  if (rawPort === undefined) return null;

  const port = parsePort(rawPort);
  if (reservedPorts.includes(port)) {
    throw new Error(`PM_CORE_PROJECTOR_PORT ${port} conflicts with an aggregator listener`);
  }

  const databaseUrl = env.PM_CORE_PROJECTOR_DATABASE_URL?.trim();
  if (!databaseUrl) {
    throw new Error("PM_CORE_PROJECTOR_PORT requires PM_CORE_PROJECTOR_DATABASE_URL");
  }

  const projectorEnv: ServerEnv = {
    ...env,
    HOSTNAME: "127.0.0.1",
    DATABASE_URL: databaseUrl,
    TURSO_AUTH_TOKEN: env.PM_CORE_PROJECTOR_TURSO_AUTH_TOKEN,
  };
  const db = openDb(projectorEnv);
  try {
    await migrate(db);

    // Keep health and reconciliation traffic off the serialized request
    // client, matching the standalone projector's production wiring.
    const healthDb = openDb(projectorEnv);
    const reconcileDb = openDb(projectorEnv);
    try {
      return serveProjector(db, projectorEnv, port, { healthDb, reconcileDb });
    } catch (error) {
      await Promise.all([healthDb.close(), reconcileDb.close()]);
      throw error;
    }
  } catch (error) {
    await db.close();
    throw error;
  }
}
