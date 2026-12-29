// Read only the latest committed sign-in decision. AccountAdministration
// verifies the independent grant, signature and predecessor on the write.
import { validPersonID } from "./linked-ids.mjs";

export function loginDecision(sql, kind, id) {
  const last = sql(`SELECT id,blocked,expires FROM account_login_decisions
    WHERE kind=? AND subject=? ORDER BY seq DESC LIMIT 1`, kind, id)[0];
  const blocked = !!last?.blocked && (last.expires === null || last.expires > Date.now());
  return { prior: last?.id ?? null, blocked, until: blocked ? last.expires : null };
}

// PublisherAccounts supplies null at challenge time, then the verified
// account ID. Catalogs without a private administration journal have no
// blocks. Do not install tables, infer an IP or cache a negative decision.
export function accountSignInAllowed(sql, actor) {
  if (actor === null) return true;
  if (!validPersonID(actor)) return false;
  if (!sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='account_login_decisions'").length)
    return true;
  return !loginDecision(sql, "user", actor).blocked;
}
