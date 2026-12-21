// The edge's record of what was done: its own acts, the audit log,
// and the acted-once index.
//
// Split out of edge.ts for the production-line guard (#18197; the
// guard itself is #1411). The Edge hands this its store, its clock
// and a way to reach the documents the acts are shown in; everything
// kept here is kept exactly as the Edge kept it — its own acts one
// record per key with a small index, the audit log one entry per key
// under its number, and the acted names under "acted" (#14960).
import { type Act, type Docs } from "../../src/docs.ts";
import { OpError } from "../../src/errors.ts";
import { json } from "../../src/http.ts";
import {
  ACTED_BODY_CHARS,
  ACTED_FOR_MS,
  ACTED_KEPT,
  type Acted,
  ACTS_KEPT,
  AUDIT_KEPT,
  HandOver,
  type KV,
  RESTARTED,
  StoredRecords,
} from "./edge-shared.ts";

export class ActsLog {
  private ownActs: Act[] | null = null;
  /** The next audit entry's number, once read: the log is kept one
   * entry per key under it, so an event writes one entry, never the
   * whole log (#14960). */
  private auditNext: number | null = null;
  /** Its own acts, kept one record per key with a small index (#14960). */
  private actRecords: StoredRecords<Act>;
  private hostActs: Act[] = [];
  /** Names of actions taken for doing here and now, shared with the
   * stores the Edge builds (a name being done is refused a second
   * start, whoever asks). */
  readonly doing = new Set<string>();

  constructor(
    private kv: KV,
    private now: () => number,
    private docs: () => Docs,
  ) {
    this.actRecords = new StoredRecords(this.kv, "acts", (id) => `act:${id}`);
  }

  /** The host's own record of what it did, as last reported. */
  noteHostActs(acts: Act[]): void {
    this.hostActs = acts.slice(0, ACTS_KEPT);
  }

  /** What the owner did lately: this side's own record (what it ran or
   * is holding) together with the host's, newest first. */
  async show(): Promise<void> {
    if (this.ownActs === null) this.ownActs = await this.actRecords.load();
    const merged = [...this.ownActs, ...this.hostActs.filter((h) => !this.ownActs?.some((o) => o.id === h.id))];
    merged.sort((a, b) => (a.at < b.at ? 1 : a.at > b.at ? -1 : 0));
    this.docs().restoreActs(merged);
  }

  /** Show the acts if they have not been read back yet (after a
   * restart, before the first document is built). */
  async ensureShown(): Promise<void> {
    if (this.ownActs === null) await this.show();
  }

  async log(act: Act): Promise<void> {
    if (this.ownActs === null) this.ownActs = await this.actRecords.load();
    this.ownActs = [act, ...this.ownActs.filter((a) => a.id !== act.id)].slice(0, ACTS_KEPT);
    await this.actRecords.save(this.ownActs);
    await this.show();
  }

  async drop(id: string): Promise<void> {
    if (this.ownActs === null) this.ownActs = await this.actRecords.load();
    this.ownActs = this.ownActs.filter((a) => a.id !== id);
    await this.actRecords.save(this.ownActs);
    await this.show();
  }

  /** One entry in the audit log. The log is kept one entry per key
   * under its number (`audit:<n>`), with the next number kept beside
   * it: an event writes its entry and the number, and forgets the
   * entry that fell out of the kept window — never the whole log
   * (#14960). What an older copy kept as one array under "audit" is
   * taken in on first use and kept the new way from then on. */
  async audit(entry: Record<string, unknown>): Promise<void> {
    if (this.auditNext === null) this.auditNext = await this.auditStart();
    const at = this.auditNext;
    await this.kv.put(`audit:${at}`, entry);
    await this.kv.put("audit:next", at + 1);
    this.auditNext = at + 1;
    const out = at - AUDIT_KEPT;
    if (out >= 0) await this.kv.delete(`audit:${out}`);
  }

  /** The number the next audit entry takes: the one kept beside the
   * entries, or, for a log an older copy kept as one array, the
   * count of its kept entries once they are kept the new way. */
  private async auditStart(): Promise<number> {
    const next = await this.kv.get("audit:next");
    if (typeof next === "number") return next;
    const legacy = await this.kv.get("audit");
    if (Array.isArray(legacy)) {
      const kept = legacy.slice(-AUDIT_KEPT) as Record<string, unknown>[];
      for (let i = 0; i < kept.length; i++) await this.kv.put(`audit:${i}`, kept[i]);
      await this.kv.put("audit:next", kept.length);
      await this.kv.delete("audit");
      return kept.length;
    }
    return 0;
  }

  failed(error: unknown, what: string): Response {
    if (error instanceof OpError) return json({ ...error.said, error: error.message }, error.status);
    console.error(`pm-edge: ${what}: ${(error as Error).message}`);
    return json({ error: "the edge could not do that" }, 500);
  }

  /** Do something once under the name the device sent it with. A device
   * that is offline keeps what the owner did and sends it when it is
   * connected again, and sends it again if it never heard back: the
   * second arrival is answered from what was written down, not done
   * again. With no name it is simply done. `work` may hand the action
   * over to a machine (HandOver): then nothing was done here, nothing
   * is written down, and the machine keeps its own record under the
   * same name. */
  async once(id: string | null, kind: string, work: () => Promise<Response>): Promise<Response> {
    if (id === null) return work();
    // Taken for doing here and now, before anything is waited for: of
    // two arrivals under one name, only one can take it.
    if (this.doing.has(id)) return json({ error: "This is still being done.", running: true }, 409);
    this.doing.add(id);
    const key = `a:${id}`;
    try {
      const before = ((await this.kv.get(key)) as Acted | undefined) ?? null;
      if (before?.state === "done") return json({ ...before.body, again: true }, before.status ?? 200);
      if (before?.state === "running") {
        // Started, and not by this object (it would hold the name):
        // one that was put away before it ended. Whether it happened
        // is not known, and doing it again could do it twice.
        const body = { error: RESTARTED };
        await this.kv.put(key, { at: this.now(), kind, state: "done", status: 502, body } satisfies Acted);
        return json({ ...body, again: true }, 502);
      }
      await this.kv.put(key, { at: this.now(), kind, state: "running" } satisfies Acted);
      await this.actedIndex(id);
      let res: Response;
      try {
        res = await work();
      } catch (error) {
        if (error instanceof HandOver) {
          await this.kv.delete(key);
          throw error;
        }
        res = this.failed(error, `${kind} (${id})`);
      }
      const body = (await res
        .clone()
        .json()
        .catch(() => null)) as Record<string, unknown> | null;
      const small = body !== null && JSON.stringify(body).length <= ACTED_BODY_CHARS;
      await this.kv.put(key, {
        at: this.now(),
        kind,
        state: "done",
        status: res.status,
        // An answer too long to keep is kept as how it went, without what it said.
        body: small ? body : res.ok ? { ok: true, result: null } : { error: "it could not be done" },
      } satisfies Acted);
      return res;
    } finally {
      this.doing.delete(id);
    }
  }

  /** Note a name as used, and forget the ones that are too old or too many. */
  async actedIndex(id: string): Promise<void> {
    const now = this.now();
    // Once in the list, however often it is noted (a name given to a
    // machine after this side was turned away is noted twice).
    const index = (((await this.kv.get("acted")) as { id: string; at: number }[] | undefined) ?? []).filter(
      (entry) => entry.id !== id,
    );
    index.push({ id, at: now });
    const keep = index.filter((entry) => now - entry.at < ACTED_FOR_MS).slice(-ACTED_KEPT);
    const kept = new Set(keep.map((entry) => entry.id));
    for (const entry of index) if (!kept.has(entry.id)) await this.kv.delete(`a:${entry.id}`);
    await this.kv.put("acted", keep);
  }
}
