// The relays: actions asked of a host, and the markers that say one
// is still out. Split out of edge.ts (#16255, slice 22); the Edge
// keeps the markers' keeper fed with what only it has (its store, its
// clock, its act log, and the held list an expired marker joins).
import type { Act } from "../../src/docs.ts";
import { HOLDABLE, subjectOf } from "../../src/edge-proto.ts";
import type { KV } from "./edge-shared.ts";
import { ACT_MS } from "./timings.ts";

/** One host asking currently out for an action about a subject. The
 * original deadline survives object passivation: once it passes, the
 * action is kept as the host's rather than being retried here. */
export interface RelayMarker {
  token: string;
  id: string;
  kind: string;
  args: Record<string, unknown>;
  who: string;
  /** Original order, used if an unanswered asking expires into held. */
  at: string;
  until: number;
  forKid?: string;
  for?: string;
}

/** What the relays need of the Edge: its store and clock, the map of
 * what is being done about each subject, its act log, and the way an
 * expired marker is kept as a held action. */
export interface RelayHost {
  kv: KV;
  now: () => number;
  busy: Map<string, Promise<void>>;
  logAct(act: Act): Promise<void>;
  keep(mark: RelayMarker, went: "unknown", at: string): Promise<Response>;
}

export class Relays {
  /** Serialize the marker's read/modify/write cycle for each subject. */
  private writes = new Map<string, Promise<void>>();

  constructor(private host: RelayHost) {}

  private relayKey(about: string): string {
    return `relaying:${encodeURIComponent(about)}`;
  }

  async withRelayWrite<T>(about: string, work: () => Promise<T>): Promise<T> {
    const previous = this.writes.get(about) ?? Promise.resolve();
    let release!: () => void;
    const current = new Promise<void>((resolve) => {
      release = resolve;
    });
    this.writes.set(about, current);
    await previous;
    try {
      return await work();
    } finally {
      release();
      if (this.writes.get(about) === current) this.writes.delete(about);
    }
  }

  /** The markers are in object storage, not memory, so another object's
   * wake still sees an asking. An expired one is made a host-owned held
   * action before the new action is allowed to choose a side. */
  async outstandingRelays(about: string): Promise<RelayMarker[]> {
    return this.withRelayWrite(about, () => this.readOutstandingRelays(about));
  }

  async readOutstandingRelays(about: string): Promise<RelayMarker[]> {
    const key = this.relayKey(about);
    const stored = ((await this.host.kv.get(key)) as RelayMarker[] | undefined) ?? [];
    const active: RelayMarker[] = [];
    let changed = false;
    for (const mark of stored) {
      if (mark.until > this.host.now()) {
        active.push(mark);
        continue;
      }
      changed = true;
      if (!HOLDABLE.has(mark.kind)) {
        // It cannot safely be replayed late. Treat it as still owned by
        // the host and make the unknown outcome explicit, but do not let
        // an expired marker block newer work forever.
        await this.host.logAct({
          id: mark.id,
          kind: mark.kind,
          at: mark.at ?? new Date(mark.until - ACT_MS).toISOString(),
          by: mark.who,
          status: "failed",
          note: "No answer before the host action deadline; not retried because this action cannot be held safely. Check whether it happened before trying again.",
        });
        continue;
      }
      const held = await this.host.keep(mark, "unknown", mark.at ?? new Date(mark.until - ACT_MS).toISOString());
      // If the held queue was full, fail closed: retain the expired mark
      // so this subject cannot pass it on a later request either.
      if (!held.ok) active.push(mark);
    }
    if (changed) {
      if (active.length > 0) await this.host.kv.put(key, active);
      else await this.host.kv.delete(key);
    }
    return active;
  }

  async beginRelay(mark: RelayMarker, about: string): Promise<boolean> {
    return this.withRelayWrite(about, async () => {
      // An edge action already admitted for this subject owns the turn
      // through its commit. Write the marker only after it ends.
      while (this.host.busy.get(about)) await this.host.busy.get(about);
      const active = await this.readOutstandingRelays(about);
      if (active.some((existing) => existing.id !== mark.id)) return false;
      await this.host.kv.put(this.relayKey(about), [...active, mark]);
      return true;
    });
  }

  async finishRelay(kind: unknown, args: unknown, token: unknown): Promise<void> {
    if (
      typeof token !== "string" ||
      typeof kind !== "string" ||
      args === null ||
      typeof args !== "object" ||
      Array.isArray(args)
    ) {
      return;
    }
    const about = subjectOf(kind, args as Record<string, unknown>);
    if (about === null) return;
    await this.withRelayWrite(about, async () => {
      const key = this.relayKey(about);
      const stored = ((await this.host.kv.get(key)) as RelayMarker[] | undefined) ?? [];
      const active = stored.filter((mark) => mark.token !== token);
      if (active.length === stored.length) return;
      if (active.length > 0) await this.host.kv.put(key, active);
      else await this.host.kv.delete(key);
    });
  }
}
