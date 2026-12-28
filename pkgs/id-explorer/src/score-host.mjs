// Private catalog binding. Only the operator can install it. Never copy
// request fields into the competition, input setup or storage handle.
import { primaryBoards } from "./score-boards.mjs";

const bindings = new WeakMap();

export function privateScoreHost({ competition, storage, inputSetup, issuer }) {
  if (typeof inputSetup !== "function" || !issuer || new URL(issuer).origin !== issuer)
    throw Error("Invalid private board host");
  const defaults = primaryBoards(competition);
  const sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
  sql(`CREATE TABLE IF NOT EXISTS private_board_receipts(
    issuer TEXT NOT NULL, owner TEXT NOT NULL, run_id TEXT NOT NULL, app_id TEXT NOT NULL,
    board_id TEXT NOT NULL, result_id TEXT NOT NULL, proof TEXT NOT NULL, updated_at INTEGER NOT NULL,
    PRIMARY KEY(issuer,owner,run_id))`);
  sql("CREATE INDEX IF NOT EXISTS private_board_lookup ON private_board_receipts(issuer,app_id,board_id)");
  const binding = Object.freeze({});
  let epoch = 0;
  bindings.set(binding, {
    storage, issuer, competition, inputSetup, defaults,
    epoch: () => epoch,
    retire(owner, ids) {
      epoch++;
      for (const id of ids)
        sql("DELETE FROM private_board_receipts WHERE issuer=? AND owner=? AND run_id=?", issuer, owner, id);
    },
    list(scope, id) {
      const [size] = sql(`SELECT count(*) AS n, sum(bytes) AS bytes FROM (
        SELECT length(CAST(proof AS BLOB)) AS bytes FROM private_board_receipts
        WHERE issuer=? AND app_id=? AND board_id=? LIMIT 513)`, issuer, scope, id);
      if (size.n > 512 || size.bytes > 4 << 20) throw Error("Competition capacity exceeded");
      const rows = sql(`SELECT owner,run_id,result_id,proof,updated_at FROM private_board_receipts
        WHERE issuer=? AND app_id=? AND board_id=? ORDER BY owner,run_id LIMIT 513`, issuer, scope, id);
      return rows;
    },
    async project(env, before, owner, row, receipt) {
      if (!row.public_graph || !row.private_archive || row.status !== "ended" || !row.replayed ||
          row.settings_changed || row.next_tick_assisted || row.restarted ||
          !isBoardReceipt(receipt) || receipt.playerId !== owner || receipt.runId !== row.run_id ||
          receipt.issuer !== issuer || receipt.appId !== row.app_id || receipt.board.appVersion !== row.app_version ||
          receipt.buildSha256 !== row.build_sha256 || receipt.settingsHash !== row.settings_hash ||
          receipt.finalStateHash !== row.final_state_hash || receipt.startedAt !== row.started_at ||
          receipt.startedAt + receipt.elapsedMs !== row.ended_at || receipt.score !== row.score ||
          receipt.metric !== row.metric || row.trust !== boardTrust(receipt) ||
          row.offline !== Number(receipt.recordedOffline)) return false;
      const { rows } = await competition.standings(env, [receipt], row.app_id, receipt.board.id);
      if (!rows.length || before !== epoch || scoreHost(env, row.app_id) !== this) return false;
      // Synchronous with the epoch check. A concurrent eviction or deletion
      // wins over any older in-flight verification, including a cached one.
      const proof = JSON.stringify(receipt);
      if (new TextEncoder().encode(proof).length > 65536) return false;
      const [prior] = sql("SELECT proof FROM private_board_receipts WHERE issuer=? AND owner=? AND run_id=?",
        issuer, owner, row.run_id);
      if (prior) return prior.proof === proof;
      sql("INSERT INTO private_board_receipts VALUES(?,?,?,?,?,?,?,?)",
        issuer, owner, row.run_id, row.app_id, receipt.board.id, receipt.resultId, proof, row.updated_at);
      return true;
    },
  });
  return binding;
}

export function scoreHost(env, scope) {
  const key = env?.PRIVATE_SCORE_HOST;
  if (key === undefined) return null;
  const host = bindings.get(key);
  if (!host || host.issuer !== env.RUN_ISSUER) throw Error("Private board host unavailable");
  return scope === undefined || host.defaults.has(scope) ? host : null;
}

export const boardTrust = receipt => receipt.mode === "live" ? "audited" : "verified";
export const isBoardReceipt = receipt => receipt?.format === "id.score.board/v1";
