// What is held: actions the owner did while this side was turned
// away, kept for a machine or done here once this side can act
// again, and the relays' expired markers made into held actions.
// Split out of edge.ts (#16255, slice 22); the Edge keeps it fed
// with what only it has (its readiness, its own classes, its act
// log and audit, its scheduling), and the relays it shares a turn
// with.
import type { Act } from "../../src/docs.ts";
import {
  type EdgeConfig,
  type Held,
  type HeldFor,
  HELD_FOR_MS,
  HOLDABLE,
  type MachineCandidate,
  selectMachine,
  subjectOf,
} from "../../src/edge-proto.ts";
import { json } from "../../src/http.ts";
import {
  ACT_ID,
  type Acted,
  DRAIN_AGAIN_MS,
  HandOver,
  HELD_MAX,
  HELD_SAID,
  heldAbout,
  insertHeld,
  type KV,
  LAST_WINS,
  RESTARTED,
  StoredRecords,
  withMachine,
} from "./edge-shared.ts";
import type { RelayMarker, Relays } from "./relays.ts";

/** What the held store needs of the Edge: its store and clock, the
 * turns being taken about each subject, its readiness and its own
 * classes, its act log, audit and acted index, and its scheduling,
 * re-reads and section intake. */
export interface HeldHost {
  kv: KV;
  now: () => number;
  busy: Map<string, Promise<void>>;
  busyIds: Map<string, string | null>;
  doing: Set<string>;
  ready(): Promise<void>;
  config(): Promise<EdgeConfig | null>;
  primary(cfg: EdgeConfig | null): boolean;
  mine(cfg: EdgeConfig | null): unknown;
  does(kind: string): boolean;
  readyAt(kind: string): Promise<number>;
  logAct(act: Act): Promise<void>;
  audit(entry: Record<string, unknown>): Promise<void>;
  actedIndex(id: string): Promise<void>;
  onHeldSaved(): Promise<void>;
  once(id: string | null, kind: string, work: () => Promise<Response>): Promise<Response>;
  directAct(
    kind: string,
    args: Record<string, unknown>,
    by: string,
    via: string,
    id?: string | null,
  ): Promise<Response>;
  knownMachines(): Promise<MachineCandidate[]>;
  schedule(cfg: EdgeConfig | null): Promise<void>;
  reread(names: string[], cfg: EdgeConfig | null): Promise<void>;
  take(sections: unknown): Promise<string[]>;
  acceptHostActs(acts: Act[]): Promise<void>;
}

export class HeldStore {
  private held: Held[] | null = null;
  /** Held actions already handed to a machine in a report answer and not
   * yet acknowledged: the machine may be doing them, so the edge never
   * does them itself. Anything held and not in here was never handed
   * out, and the edge may do it itself first. Kept in storage under
   * "handed", so an object that starts again knows. */
  private handed: Set<string> | null = null;
  /** The handed names as storage holds them, kept beside `handed`
   * so a save writes only the names that changed (#14960). */
  private handedStored: Set<string> | null = null;
  /** Held actions this side has taken to do itself: out of the held
   * list, so that no machine is handed them, and not yet settled. Kept
   * in storage under "taken", so that an object that starts again
   * knows what became of each (see recoverTaken). Null until read. */
  private taken: Held[] | null = null;
  /** A pass over what is held is under way in this object. */
  private draining = false;
  /** No pass before this time: the last one could do nothing. */
  private drainNotBefore = 0;
  /** What is held and what this side has taken, each kept one record
   * per key with a small index (#14960). */
  private heldRecords: StoredRecords<Held>;
  private takenRecords: StoredRecords<Held>;

  constructor(
    private host: HeldHost,
    private relays: Relays,
  ) {
    this.heldRecords = new StoredRecords(host.kv, "held", (id) => `held:${id}`);
    this.takenRecords = new StoredRecords(host.kv, "taken", (id) => `taken:${id}`);
  }

  /** Whether the held list has been read back yet. */
  heldLoaded(): boolean {
    return this.held !== null;
  }

  /** Whether what this side has taken has been read back yet. */
  takenLoaded(): boolean {
    return this.taken !== null;
  }

  /** How much is held, as the shown state says it. */
  heldCount(): number {
    return (this.held ?? []).length;
  }

  /** What is held, as it stands (empty until read). */
  heldItems(): Held[] {
    return this.held ?? [];
  }

  /** What this side has taken, as it stands (empty until read). */
  takenItems(): Held[] {
    return this.taken ?? [];
  }

  /** What is held is this side's to do at once: the pause a failed
   * pass set is lifted. */
  allowDrainNow(): void {
    this.drainNotBefore = 0;
  }

  async heldList(): Promise<Held[]> {
    if (this.held === null) this.held = await this.heldRecords.load();
    return this.held;
  }

  async saveHeld(): Promise<void> {
    await this.heldRecords.save(this.held ?? []);
    await this.host.onHeldSaved();
  }

  /** Names of held actions already handed to a machine. Kept one
   * name per key (`handed:<id>`) with a small index of the names, so
   * a change writes the names that changed, never the whole set
   * (#14960); what an older copy kept as one array under "handed" is
   * taken in on first read and kept the new way from then on. */
  async handedList(): Promise<Set<string>> {
    if (this.handed === null) {
      const index = await this.host.kv.get("handed:index");
      if (Array.isArray(index)) {
        this.handed = new Set(index.filter((id) => typeof id === "string"));
      } else {
        const stored = await this.host.kv.get("handed");
        const names = ((stored as string[] | undefined) ?? []).filter((id) => typeof id === "string");
        this.handed = new Set(names);
        if (Array.isArray(stored)) {
          for (const id of this.handed) await this.host.kv.put(`handed:${id}`, id);
          await this.host.kv.put("handed:index", [...this.handed]);
          await this.host.kv.delete("handed");
        }
      }
      this.handedStored = new Set(this.handed);
    }
    return this.handed;
  }

  async saveHanded(): Promise<void> {
    if (this.handedStored === null) await this.handedList();
    const handed = this.handed ?? new Set<string>();
    const stored = this.handedStored as Set<string>;
    let changed = false;
    for (const id of handed) {
      if (!stored.has(id)) {
        await this.host.kv.put(`handed:${id}`, id);
        stored.add(id);
        changed = true;
      }
    }
    const gone = [...stored].filter((id) => !handed.has(id));
    if (changed || gone.length > 0) await this.host.kv.put("handed:index", [...handed]);
    for (const id of gone) {
      await this.host.kv.delete(`handed:${id}`);
      stored.delete(id);
    }
  }

  /** Forget handed names that are no longer held (acknowledged, dropped,
   * expired, or done here). */
  async pruneHanded(): Promise<void> {
    const held = await this.heldList();
    const handed = await this.handedList();
    let changed = false;
    for (const id of [...handed]) {
      if (!held.some((h) => h.id === id)) {
        handed.delete(id);
        changed = true;
      }
    }
    if (changed) await this.saveHanded();
  }

  async markHanded(ids: string[]): Promise<void> {
    if (ids.length === 0) return;
    const handed = await this.handedList();
    let changed = false;
    for (const id of ids) {
      if (!handed.has(id)) {
        handed.add(id);
        changed = true;
      }
    }
    if (changed) await this.saveHanded();
  }

  async unhand(ids: string[]): Promise<void> {
    if (ids.length === 0) return;
    const handed = await this.handedList();
    let changed = false;
    for (const id of ids) {
      if (handed.delete(id)) changed = true;
    }
    if (changed) await this.saveHanded();
  }

  // ---- what is held, done here ------------------------------------------
  //
  // What the owner did while this side was turned away and no machine
  // could be reached is held for a machine. When this side can act
  // again it does what it holds itself, so that nothing waits for a
  // machine that may not come. The rule that keeps anything from being
  // done twice is that an action is one side's or the other's, never
  // both. It is a machine's once it may have reached one: handed out in
  // a report's answer, or sent toward one with nothing to say that it
  // never arrived (see withMachine). It is this side's once it has been
  // taken out of the held list, which is done before anything is begun,
  // and only ever with one that certainly reached no machine.

  /** A machine has this, or may have. It was handed out in a report's
   * answer; or it is not known to have reached no machine (it went
   * toward one and nothing said that it never arrived, or it was kept
   * before that was written down). It is that machine's by name, which
   * sorts out whether it did it. This side never does it itself, and
   * nothing newer about the same thing goes ahead of it. */

  /** Who each held action waits for, as the owner is told it. The same
   * rule heldMine goes by: this side does the oldest about a thing, and
   * then the next, for as long as each is a kind it does and nothing
   * about the thing is, or may be, with a machine. */
  async heldWaits(cfg: EdgeConfig | null): Promise<Map<string, HeldFor>> {
    const held = await this.heldList();
    const handed = await this.handedList();
    const can = this.host.primary(cfg) && this.host.mine(cfg) !== null;
    const machineAbouts = new Set(held.filter((h) => withMachine(h, handed)).map((h) => heldAbout(h)));
    // Things with something ahead that only a machine can do.
    const behind = new Set<string>();
    const waits = new Map<string, HeldFor>();
    for (const h of held) {
      const about = heldAbout(h);
      if (withMachine(h, handed)) waits.set(h.id, "asked");
      else if (can && this.host.does(h.kind) && !machineAbouts.has(about) && !behind.has(about)) {
        waits.set(h.id, "either");
      } else {
        waits.set(h.id, "machine");
        behind.add(about);
      }
    }
    return waits;
  }

  /** Keep what this side has taken as it now stands (#14960). */
  private async saveTaken(): Promise<void> {
    await this.takenRecords.save(this.taken ?? []);
  }

  /** What this side has taken, read back when an object starts, and each
   * settled by what its record says. One that is in the held list again
   * (or never left it) is not taken. One whose record says it ended,
   * ended. One begun and not ended was being done by an object that was
   * put away: whether it happened is not known, and neither side does
   * it again; the owner is told to look. One never begun waits again,
   * where it was. */
  async recoverTaken(): Promise<void> {
    const stored = await this.takenRecords.load();
    this.taken = [];
    if (stored.length === 0) return;
    const held = await this.heldList();
    let back = false;
    for (const item of stored as Partial<Held>[]) {
      if (
        !item ||
        typeof item.id !== "string" ||
        typeof item.kind !== "string" ||
        typeof item.at !== "string" ||
        typeof item.who !== "string" ||
        item.args === null ||
        typeof item.args !== "object"
      ) {
        continue;
      }
      const was = item as Held;
      if (held.some((h) => h.id === was.id)) continue;
      const key = `a:${was.id}`;
      const record = ((await this.host.kv.get(key)) as Acted | undefined) ?? null;
      if (record?.state === "done") continue;
      if (record?.state === "running") {
        await this.host.kv.put(key, {
          at: this.host.now(),
          kind: was.kind,
          state: "done",
          status: 502,
          body: { error: RESTARTED },
        } satisfies Acted);
        await this.host.logAct({
          id: was.id,
          kind: was.kind,
          at: was.at,
          by: was.who,
          status: "failed",
          note: RESTARTED,
        });
        continue;
      }
      insertHeld(held, was);
      back = true;
      await this.host.kv.put(key, { at: this.host.now(), kind: was.kind, state: "given" } satisfies Acted);
    }
    if (back) await this.saveHeld();
    await this.saveTaken();
  }

  /** Take a held action to do here: out of the held list before anything
   * is begun, so that a machine reporting meanwhile is not handed it.
   * Null if it is not this side's to take: gone from the list, or a
   * machine's (see withMachine), which may be doing it. */
  private async takeHeld(id: string): Promise<{ item: Held; ended: () => void } | null> {
    await this.host.ready();
    const initial = await this.heldList();
    const found = initial.find((h) => h.id === id);
    if (!found) return null;
    const about = heldAbout(found);
    return this.relays.withRelayWrite(about, async () => {
      const relaying = await this.relays.readOutstandingRelays(about);
      if (relaying.some((mark) => mark.id !== found.id)) return null;
      const held = await this.heldList();
      const handed = await this.handedList();
      // From here until the lists are changed nothing is waited for: a
      // report answered meanwhile sees the list with it or without it,
      // and a newer action about the same thing finds this one being done.
      const at = held.findIndex((h) => h.id === id);
      if (at < 0 || withMachine(held[at], handed)) return null;
      const [item] = held.splice(at, 1);
      const taken = (this.taken ??= []);
      taken.push(item);
      const takingAbout = heldAbout(item);
      let over: () => void = () => {};
      const doing = new Promise<void>((resolve) => {
        over = resolve;
      });
      this.host.busy.set(takingAbout, doing);
      this.host.busyIds.set(takingAbout, item.id);
      const ended = () => {
        if (this.host.busy.get(takingAbout) === doing) {
          this.host.busy.delete(takingAbout);
          this.host.busyIds.delete(takingAbout);
        }
        over();
      };
      try {
        // Written down as taken before it leaves the held list: an object
        // put away between the two finds it in both, and it was not begun.
        await this.saveTaken();
        await this.saveHeld();
      } catch (error) {
        // It could not be written down: it was not taken, and waits as
        // it did (nothing was handed out meanwhile that is about the
        // same thing, since it was this side's for as long as this took).
        this.taken = (this.taken ?? []).filter((t) => t.id !== item.id);
        if (!held.some((h) => h.id === item.id)) insertHeld(held, item);
        ended();
        throw error;
      }
      return { item, ended };
    });
  }

  /** Do here a held action that never reached a machine. "done": it
   * ended here, well or badly, and its record and "What you did" say
   * how. "back": this side was turned away before anything was written,
   * and it waits again where it was, a machine's by name as before.
   * "gone": it was not this side's to take. */
  async doHeld(item: Held): Promise<"done" | "back" | "gone"> {
    const took = await this.takeHeld(item.id);
    if (!took) return "gone";
    const { item: taken, ended } = took;
    try {
      let outcome: "done" | "back" = "done";
      try {
        await this.host.once(taken.id, taken.kind, () =>
          this.host.directAct(taken.kind, taken.args, taken.who, "edge", taken.id),
        );
      } catch (error) {
        // Anything else is a failure of this side's own (its storage):
        // it stays taken, and the next object settles it by its record.
        if (!(error instanceof HandOver)) throw error;
        outcome = "back";
      }
      if (outcome === "back") {
        await this.host.kv.put(`a:${taken.id}`, {
          at: this.host.now(),
          kind: taken.kind,
          state: "given",
        } satisfies Acted);
        await this.host.actedIndex(taken.id);
        insertHeld(await this.heldList(), taken);
        await this.saveHeld();
      }
      this.taken = (this.taken ?? []).filter((t) => t.id !== taken.id);
      await this.saveTaken();
      return outcome;
    } finally {
      ended();
    }
  }

  /** A held action that a newer one of its kind, about the same thing,
   * makes pointless (a rank set twice ends at the last): dropped, and
   * said to have been replaced. */
  async replaceHeld(old: Held, by: string): Promise<void> {
    const list = await this.heldList();
    const at = list.findIndex((h) => h.id === old.id);
    if (at >= 0) list.splice(at, 1);
    await this.saveHeld();
    await this.unhand([old.id]);
    await this.host.audit({
      at: new Date(this.host.now()).toISOString(),
      who: old.who,
      via: "edge",
      action: old.kind,
      phase: "done",
      ok: false,
      error: `replaced by a newer ${by}: the last one wins`,
    });
    await this.host.logAct({
      id: old.id,
      kind: old.kind,
      at: old.at,
      by: old.who,
      status: "failed",
      note: `Replaced by a newer ${by}: the last one wins.`,
    });
    await this.host.kv.put(`a:${old.id}`, {
      at: this.host.now(),
      kind: old.kind,
      state: "done",
      status: 409,
      body: { error: "This was replaced by a newer action about the same thing." },
    } satisfies Acted);
    await this.host.actedIndex(old.id);
  }

  /** For each thing held actions are about (one that stands alone is
   * its own), the oldest of them, where it is one this side could do
   * itself: a kind it runs, that certainly reached no machine, and
   * nothing else about the same thing with a machine either. Only the
   * oldest about a thing can be done next, so these are all a pass can
   * begin with. */
  private async heldMine(cfg: EdgeConfig | null): Promise<Held[]> {
    if (!this.host.primary(cfg) || !this.host.mine(cfg)) return [];
    const held = await this.heldList();
    const handed = await this.handedList();
    const machineAbouts = new Set(held.filter((h) => withMachine(h, handed)).map((h) => heldAbout(h)));
    const seen = new Set<string>();
    const first: Held[] = [];
    for (const h of held) {
      const about = heldAbout(h);
      if (seen.has(about)) continue;
      seen.add(about);
      if (this.host.does(h.kind) && !machineAbouts.has(about)) first.push(h);
    }
    return first;
  }

  /** The time of the next thing to do about what is held: the first of
   * it this side could do itself, and the day's end of the oldest of it
   * whoever's it is. Null when nothing is held. */
  async heldDue(cfg: EdgeConfig | null): Promise<number | null> {
    const held = await this.heldList();
    if (held.length === 0) return null;
    const times = held.map((h) => Date.parse(h.at) + HELD_FOR_MS + 1000).filter((t) => Number.isFinite(t));
    for (const h of await this.heldMine(cfg)) {
      times.push(Math.max(await this.host.readyAt(h.kind), this.drainNotBefore));
    }
    return times.length > 0 ? Math.min(...times) : null;
  }

  /** What has waited more than a day is dropped, and said to have been. */
  async expireHeld(now: number): Promise<boolean> {
    const held = await this.heldList();
    const handed = await this.handedList();
    let dropped = false;
    for (const old of held.filter((h) => now - Date.parse(h.at) > HELD_FOR_MS)) {
      // Said before it leaves the list: whether a machine may have had it.
      const maybe = withMachine(old, handed);
      held.splice(held.indexOf(old), 1);
      dropped = true;
      await this.host.logAct({
        id: old.id,
        kind: old.kind,
        at: old.at,
        by: old.who,
        status: "failed",
        note: maybe
          ? "The laptop may have got this, and did not say what became of it within a day: check whether it happened before trying again."
          : "Not sent: the laptop was out of reach for more than a day.",
      });
    }
    return dropped;
  }

  /** What is held and never reached a machine is done here, now that
   * this side can: the oldest about each thing first, and nothing about
   * a thing behind one that could not be done. One pass at a time. */
  async drainHeld(cfg: EdgeConfig | null): Promise<void> {
    if (this.draining || this.host.now() < this.drainNotBefore) return;
    this.draining = true;
    let did = 0;
    let tried = false;
    try {
      await this.host.ready();
      // Left for another pass: what this one could not do, and
      // everything behind it about the same thing.
      const left = new Set<string>();
      for (let turn = 0; turn < 2 * HELD_MAX; turn++) {
        const now = this.host.now();
        let pick: Held | null = null;
        for (const h of await this.heldMine(cfg)) {
          const about = heldAbout(h);
          if (left.has(about)) continue;
          if (this.host.doing.has(h.id) || (await this.host.readyAt(h.kind)) > now) {
            left.add(about);
            continue;
          }
          pick = h;
          break;
        }
        if (!pick) break;
        tried = true;
        const about = subjectOf(pick.kind, pick.args);
        const one = pick;
        if (
          LAST_WINS.has(one.kind) &&
          about !== null &&
          (await this.heldList()).some(
            (h) => h.id !== one.id && h.kind === one.kind && subjectOf(h.kind, h.args) === about,
          )
        ) {
          await this.replaceHeld(one, one.kind);
          did++;
          continue;
        }
        const went = await this.doHeld(one);
        if (went === "done") did++;
        else left.add(about ?? `:${one.id}`);
      }
    } finally {
      this.draining = false;
      // A pass that tried and could do nothing is not tried again at
      // once. (One that found nothing due yet sets no such pause.)
      if (tried && did === 0) this.drainNotBefore = this.host.now() + DRAIN_AGAIN_MS;
    }
  }

  async heldCounts(cfg: EdgeConfig | null): Promise<Record<HeldFor, number>> {
    const counts: Record<HeldFor, number> = { either: 0, machine: 0, asked: 0 };
    for (const waits of (await this.heldWaits(cfg)).values()) counts[waits]++;
    return counts;
  }

  /** What is held, each with who it waits for. */
  async heldSaid(cfg: EdgeConfig | null): Promise<(Held & { waits: HeldFor })[]> {
    const waits = await this.heldWaits(cfg);
    return (await this.heldList()).map((h) => ({ ...h, waits: waits.get(h.id) ?? "machine" }));
  }

  /** The host did not answer: keep the action, if it is one that may be
   * done late. The stateless part, which saw what came back in the
   * host's place, says whether that was word that the host was never
   * reached. */
  async hold(req: Request): Promise<Response> {
    const body = (await req.json().catch(() => null)) as {
      id?: unknown;
      kind?: unknown;
      args?: unknown;
      who?: unknown;
      unreached?: unknown;
      named?: unknown;
      relayToken?: unknown;
      forKid?: unknown;
      for?: unknown;
    } | null;
    if (body?.unreached !== true) {
      const kept = await this.keep(body, "unknown");
      if (kept.ok) await this.relays.finishRelay(body?.kind, body?.args, body?.relayToken);
      return kept;
    }
    // Word that this asking never arrived says the action reached no
    // machine only if it set off this once: another asking under the
    // same name (the device offered it again meanwhile) may be at the
    // host now. A name given here, and not by the device, set off once.
    const record =
      body.named === false || typeof body.id !== "string"
        ? null
        : (((await this.host.kv.get(`a:${body.id}`)) as Acted | undefined) ?? null);
    const once = body.named === false || (record?.state === "given" && record.relays === 1);
    const kept = await this.keep(body, once ? "unreached" : "unknown");
    if (kept.ok) await this.relays.finishRelay(body?.kind, body?.args, body?.relayToken);
    return kept;
  }

  /** Keep an action for later, at the back of what already waits.
   * `went` is how far it got toward a machine. "nowhere": it was never
   * sent to one. "unreached": it was sent, and what answered in the
   * machine's place said it never arrived. "unknown": it was sent, and
   * nothing says what became of it, so the machine may have done it. */
  async keep(
    body: { id?: unknown; kind?: unknown; args?: unknown; who?: unknown; forKid?: unknown; for?: unknown } | null,
    went: "nowhere" | "unreached" | "unknown" = "nowhere",
    at?: string,
    forMachine?: MachineCandidate,
  ): Promise<Response> {
    const kind = typeof body?.kind === "string" ? body.kind : "";
    const args = body?.args;
    if (!HOLDABLE.has(kind) || args === null || typeof args !== "object" || Array.isArray(args)) {
      return json(
        // No answer is not "not done": the laptop may have got it and its
        // answer been lost. Nothing is kept to do later, and it says so.
        {
          error:
            "The laptop did not answer, and this is not something to do late, so it is not kept. Check whether it happened before trying again.",
        },
        503,
      );
    }
    await this.host.ready();
    const cfg = await this.host.config();
    const previous =
      typeof body?.id === "string" ? ((await this.host.kv.get(`a:${body.id}`)) as Acted | undefined) : undefined;
    if (previous?.state === "done") return json({ ...previous.body, again: true }, previous.status ?? 200);
    const held = await this.heldList();
    // Offered again under a name that is already waiting (the device
    // never heard that it was kept): it is kept once, as it is. (One
    // waiting here only sets off toward a machine again when it is a
    // machine's already, so there is nothing about it to change.)
    const waiting = typeof body?.id === "string" ? held.find((h) => h.id === body.id) : undefined;
    if (waiting) {
      const waits = (await this.heldWaits(cfg)).get(waiting.id) ?? "machine";
      return json({ ok: true, held: true, result: null, again: true, waits });
    }
    if (held.length >= HELD_MAX) {
      return json({ error: "The laptop cannot be reached, and too much is already waiting for it." }, 503);
    }
    // Held for the machine selected for its kind, when one is known
    // to declare it (#13492 slice 2): it is that machine's by name
    // from here on, and no other machine is handed it.
    const known = await this.host.knownMachines();
    const picked = known.length > 0 ? selectMachine(known, kind) : null;
    const target = forMachine ?? (picked !== null && picked.state !== "none" ? picked.machine : undefined);
    // A previous asking's identity takes precedence over today's selection.
    const forKid = typeof body?.forKid === "string" ? body.forKid : (previous?.forKid ?? target?.kid);
    const waitsFor = typeof body?.for === "string" ? body.for : (previous?.for ?? target?.name);
    const item: Held = {
      // The name it was relayed under, so the host can tell it has seen it.
      id: typeof body?.id === "string" && ACT_ID.test(body.id) ? body.id : crypto.randomUUID(),
      kind,
      args: args as Record<string, unknown>,
      who: String(body?.who ?? "owner"),
      at: at ?? new Date(this.host.now()).toISOString(),
      ...(waitsFor !== undefined ? { for: waitsFor } : {}),
      ...(forKid !== undefined ? { forKid } : {}),
      ...(went === "unknown" ? {} : { unsent: true as const }),
    };
    insertHeld(held, item);
    await this.saveHeld();
    if (forKid !== undefined) {
      await this.host.kv.put(`a:${item.id}`, {
        at: this.host.now(),
        kind,
        state: "given",
        relays: previous?.relays ?? (went === "unknown" ? 1 : 0),
        forKid,
        for: waitsFor,
      } satisfies Acted);
      await this.host.actedIndex(item.id);
    }
    const waits = (await this.heldWaits(cfg)).get(item.id) ?? "machine";
    await this.host.audit({
      at: item.at,
      who: item.who,
      via: "edge",
      action: kind,
      phase: "held",
      id: item.id,
      // Whether it is known to have reached no machine.
      unsent: item.unsent === true,
    });
    await this.host.logAct({ id: item.id, kind, at: item.at, by: item.who, status: "running", note: HELD_SAID[waits] });
    // If it is one this side could do itself when it can again, it
    // asks to be woken for that; and for the day's end of it either way.
    await this.host.schedule(cfg).catch(() => {});
    return json({ ok: true, held: true, result: null, waits });
  }

  /** A name this side has taken to do itself is not sent to a machine
   * as well: its doing is waited for, and the answer is what came of
   * it. If nothing did (this side was turned away again, or could not
   * write down how it went), the device is told it is not over, and
   * offers it again. (Called only for a name in the taken list.) */
  async takenSaid(id: string): Promise<Response> {
    const mine = (this.taken ?? []).find((t) => t.id === id);
    if (mine) await this.host.busy.get(heldAbout(mine));
    const after = ((await this.host.kv.get(`a:${id}`)) as Acted | undefined) ?? null;
    if (after?.state === "done") return json({ ...after.body, again: true }, after.status ?? 200);
    return json({ error: "This is still being done.", running: true }, 409);
  }

  /** After the host did a relayed action: the sections it read again and
   * its record of what was done, so the next document already shows it.
   * The relayed id is settled: a hold left behind by a lost answer for
   * the same name is dropped, since the host has now answered it. */
  async relayed(req: Request): Promise<Response> {
    const body = (await req.json().catch(() => null)) as {
      sections?: unknown;
      acts?: unknown;
      id?: unknown;
      kind?: unknown;
      args?: unknown;
      relayToken?: unknown;
    } | null;
    await this.host.ready();
    await this.relays.finishRelay(body?.kind, body?.args, body?.relayToken);
    if (typeof body?.id === "string") {
      const held = await this.heldList();
      const at = held.findIndex((h) => h.id === body.id);
      if (at >= 0) {
        held.splice(at, 1);
        await this.saveHeld();
        await this.unhand([body.id]);
      }
    }
    // What the machine read again after doing this, and this side reads
    // itself, is not taken from it. That it was sent says its source
    // has just changed, so it is read again here: first, so that one
    // this side turns out to be refused for is taken from this answer.
    const sent = (Array.isArray(body?.sections) ? body.sections : [])
      .map((section) => (section as { name?: unknown } | null)?.name)
      .filter((name): name is string => typeof name === "string");
    await this.host.reread(sent, await this.host.config());
    const changed = await this.host.take(body?.sections);
    if (Array.isArray(body?.acts)) await this.host.acceptHostActs(body.acts as Act[]);
    return json({ ok: true, changed });
  }
}
