/** Optional write capability, separate from the read-only AsyncSqlDb.
 * A batch must commit every statement in order, or roll back all of them;
 * its promise resolves only after commit and rejects on failure. Adapters
 * without a real atomic primitive must not implement this with a loop of
 * independent all()/run() calls. No async transaction callback is exposed.
 */
import type { AsyncSqlDb, AsyncSqlValue } from "./libsql-http.ts";

export interface SqlStatement {
  sql: string;
  params: readonly AsyncSqlValue[];
}

export interface AsyncAtomicSqlDb extends AsyncSqlDb {
  batch(statements: readonly SqlStatement[]): Promise<void>;
}
