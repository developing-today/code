// The waking: when this side asks to be woken, what it does when
// woken, and saying to the connected app that documents changed.
// Split out of edge.ts (#16255, slice 22); the Edge keeps it fed
// with what only it has (its documents, its push, its own reads and
// the held list's dues), and with the alarm it was wired with.
import type { Action } from "../../src/actions.ts";
import { DOC_NAMES, type DocName, type Docs } from "../../src/docs.ts";
import type { EdgeConfig } from "../../src/edge-proto.ts";
import type { Phones } from "../../src/http.ts";
import { WATCHED as NOTIFIED } from "../../src/notify.ts";
import type { Push } from "../../src/push.ts";
import type { DirectClasses } from "./direct.ts";
import {
  ALARM_RETRY_MS,
  CLOCK_WAIT_MS,
  type EdgeOptions,
  type KV,
  LIVE_MS,
  SILENT_MS,
  TRENDS_EVERY_MS,
  TRENDS_PAGES_A_WAKE,
  TRENDS_WATCHED_MS,
} from "./edge-shared.ts";
import {
  QUEUE_TRANSPORT_TOLD_KEY,
  transportMessage,
  transportNotifyDecision,
  transportToldMarker,
  type QueueTransport,
} from "./queue-transport.ts";

/** What the waking needs of the Edge: its store and clock, its
 * documents, push and phones, who is connected, what the host last
 * said, its own classes and reads, and the held list's dues. */
export interface WakeHost {
  kv: KV;
  now: () => number;
  push: Push;
  phones: Phones;
  docs: Docs;
  sockets: EdgeOptions["sockets"] | null;
  hostSeen(): number | null;
  config(): Promise<EdgeConfig | null>;
  ready(): Promise<void>;
  primary(cfg: EdgeConfig | null): boolean;
  owned(cfg: EdgeConfig | null): string[];
  ownedTold(cfg: EdgeConfig | null): string[];
  refusedReads(): string[];
  unread: Map<string, number>;
  mine(cfg: EdgeConfig | null): (DirectClasses & { table: Record<string, Action> }) | null;
  tell(cfg: EdgeConfig | null): Promise<void>;
  lastQueueTransport(): Promise<QueueTransport | null>;
  heldDue(cfg: EdgeConfig | null): Promise<number | null>;
  expireHeld(now: number): Promise<boolean>;
  saveHeld(): Promise<void>;
  drainHeld(cfg: EdgeConfig | null): Promise<void>;
}

export class Wake {
  /** When what the owner is told about was last read by the clock. */
  private clockAt = 0;
  /** When the history behind the Trends screen was last read on by the clock. */
  private trendsAt = 0;
  /** When the Trends screen was last asked for (kept, so that an
   * object started again still knows somebody looks at it). */
  private trendsSeen: number | null = null;
  /** When this side last read by itself for those connected. */
  private liveAt = 0;
  /** Documents that changed and have not been said to the connected yet. */
  private changedDocs = new Set<DocName>();

  constructor(
    private host: WakeHost,
    private setAlarm: (at: number) => Promise<void>,
    private ownClockMs: number,
  ) {}

  /** The Trends screen was just looked at: kept, so that an object
   * started again still knows somebody looks at it. */
  async noteTrendsSeen(): Promise<void> {
    this.trendsSeen = this.host.now();
    await this.host.kv.put("trendsSeen", this.trendsSeen);
  }

  async someoneToTell(): Promise<boolean> {
    return (await this.host.push.status()).devices > 0 || (await this.host.phones.devices.list()).length > 0;
  }

  /** Ask to be woken next: to notice a machine gone quiet, and, while
   * this side does the core itself and there is someone to tell, to
   * read again what the owner is told about. */
  async schedule(cfg: EdgeConfig | null): Promise<void> {
    const now = this.host.now();
    const wakes: number[] = [];
    const hostSeen = this.host.hostSeen();
    if (hostSeen && (await this.host.kv.get("silent")) !== true) {
      // When the check would be due; or, if it was and the owner could
      // not be told, soon again.
      wakes.push(Math.max(hostSeen + SILENT_MS + 1000, now + ALARM_RETRY_MS));
    }
    // Scheduled transport reads are independent of host reports and the
    // document clock. An untold transition also supplies its own retry.
    if (await this.transportWanted()) wakes.push(now + ALARM_RETRY_MS);
    if (await this.clockWanted(cfg)) wakes.push(Math.max(now + 1000, this.clockAt + this.ownClockMs));
    // The app is connected: this side reads by itself what has gone
    // stale, so there is something to say when it changes.
    if (this.listening() > 0 && this.host.owned(cfg).length > 0)
      wakes.push(Math.max(now + 1000, this.liveAt + LIVE_MS));
    // Something the owner is told about that this side was turned away
    // for is tried again when its time is up; with nobody looking and
    // no machine reporting, only a wake would notice that it is.
    if (this.host.primary(cfg) && (await this.host.push.status()).devices > 0) {
      for (const name of this.host.refusedReads()) {
        if (NOTIFIED.includes(name)) wakes.push(Math.max(now + 1000, (this.host.unread.get(name) ?? now) + 1000));
      }
    }
    // What is held and never reached a machine is this side's to do
    // when it can, and what has waited a day is dropped: it wakes for
    // the first of either.
    const due = await this.host.heldDue(cfg);
    if (due !== null) wakes.push(Math.max(now + 1000, due));
    // The history behind the Trends screen is read on by this side's
    // own clock while somebody looks at that screen: a minute after
    // its last look until it is whole, then half an hour after it was
    // last read to its end. With nobody looking it does not wake for it.
    const trends = (await this.trendsWatched(now)) ? this.host.mine(cfg)?.trends : undefined;
    if (trends) {
      wakes.push(Math.max(now + 1000, this.trendsAt + this.ownClockMs, await trends.dueAt(TRENDS_EVERY_MS)));
    }
    if (wakes.length > 0) await this.setAlarm(Math.min(...wakes));
  }

  /** How many copies of the app are connected. */
  listening(): number {
    return this.host.sockets?.count() ?? 0;
  }

  /** Documents whose content has just changed: said once to everyone
   * connected, however many changes arrive together (a pass that reads
   * five lists says "core" once). The app reads the document again by
   * its tag, so a message that turns out to be about nothing new to it
   * costs it one "not modified". */
  changed(docs: DocName[]): void {
    for (const doc of docs) this.changedDocs.add(doc);
    // Said after whatever is running now has finished changing things:
    // the first to get there says all of it, and the rest find nothing left.
    queueMicrotask(() => {
      const names = DOC_NAMES.filter((doc) => this.changedDocs.has(doc));
      this.changedDocs.clear();
      if (names.length === 0 || this.listening() === 0) return;
      try {
        this.host.sockets?.send(JSON.stringify({ t: "changed", docs: names }));
      } catch (error) {
        console.error(`pm-edge: telling the app: ${(error as Error).message}`);
      }
    });
  }

  /** Somebody has looked at the Trends screen within the last day. */
  private async trendsWatched(now: number): Promise<boolean> {
    if (this.trendsSeen === null) this.trendsSeen = Number((await this.host.kv.get("trendsSeen")) ?? 0) || 0;
    return this.trendsSeen > 0 && now - this.trendsSeen < TRENDS_WATCHED_MS;
  }

  /** A transport transition remains pending until a device takes it.
   * Unknown verdicts never clear the outage marker or trigger a recovery. */
  private async transportWanted(): Promise<boolean> {
    const transport = await this.host.lastQueueTransport();
    const told = ((await this.host.kv.get(QUEUE_TRANSPORT_TOLD_KEY)) as string | undefined) ?? null;
    if (transportNotifyDecision(transport, told) === "quiet") return false;
    const status = await this.host.push.status();
    return status.devices > 0 && status.classes.trouble;
  }

  /** This side reads something the owner is told about, and a device
   * is there to be told: it has to wake by itself to read it. */
  async clockWanted(cfg: EdgeConfig | null): Promise<boolean> {
    return this.host.ownedTold(cfg).length > 0 && (await this.host.push.status()).devices > 0;
  }

  /** Woken. Two things are looked at, each when it is due. A machine
   * that has not reported for ten minutes: the owner is told once. And,
   * while this side does the core itself and someone is there to tell:
   * what it reads is read again, and the owner told of what changed.
   * That is what makes notifications need no machine. */
  async alarm(): Promise<void> {
    await this.host.ready();
    const cfg = await this.host.config();
    const now = this.host.now();
    const hostSeen = this.host.hostSeen();
    if (hostSeen && now - hostSeen >= SILENT_MS && (await this.host.kv.get("silent")) !== true) {
      try {
        const delivery = await this.host.push.send("trouble", {
          title: "The laptop has gone quiet",
          body: this.host.primary(cfg)
            ? "It has not reported for ten minutes. Cloudflare carries on with the board, your prompts, pull requests, the plan and what is labelled as needing you; what needs the laptop waits for it."
            : "It has not reported for ten minutes. The app still opens; what you do is held until it is back.",
          url: "/console/",
          tag: "host",
        });
        if (delivery.failed === 0) await this.host.kv.put("silent", true);
      } catch {
        // Leave the transition pending so a later alarm can retry it.
      }
    }
    // The queue transport's health, as this side's own probe stated
    // it (#13503 slice 2): told once per outage, and its ending said
    // too. This side is both the probe and what tells the owner.
    const transport = await this.host.lastQueueTransport();
    if (transport && (await this.transportWanted())) {
      const told = ((await this.host.kv.get(QUEUE_TRANSPORT_TOLD_KEY)) as string | undefined) ?? null;
      const decision = transportNotifyDecision(transport, told);
      if (decision === "notify") {
        try {
          const message = transportMessage(transport);
          const delivery = await this.host.push.send("trouble", { ...message, url: "/console/" });
          if (delivery.sent > 0 && delivery.failed === 0) {
            await this.host.kv.put(QUEUE_TRANSPORT_TOLD_KEY, transportToldMarker(transport));
          }
        } catch {
          // Leave the transition pending so a later alarm can retry it.
        }
      } else if (decision === "recovered") {
        try {
          const delivery = await this.host.push.send("trouble", {
            title: "Queue broker is back",
            body: "The repo-queue broker answers again.",
            url: "/console/",
            tag: "queue-transport",
          });
          if (delivery.sent > 0 && delivery.failed === 0) await this.host.kv.delete(QUEUE_TRANSPORT_TOLD_KEY);
        } catch {
          // Leave the transition pending so a later alarm can retry it.
        }
      }
    }
    if (now - this.clockAt >= this.ownClockMs && (await this.clockWanted(cfg))) {
      this.clockAt = now;
      // Read again what is stale, and wait for it: this wake is the
      // only thing looking. Twice, because the first look of an object
      // that has just started shows the copy kept from before, and it
      // is the second that reads.
      for (let look = 0; look < 2; look++) await this.host.docs.current(this.host.ownedTold(cfg), CLOCK_WAIT_MS);
      await this.host.tell(cfg).catch((error) => console.error(`pm-edge: notify: ${(error as Error).message}`));
    }
    // The history behind the Trends screen, while somebody looks at
    // that screen (within the last day): read on a little each minute
    // until it has been read to its end, then kept up every half hour,
    // so the screen has it when it is next opened. No machine is asked.
    const trends = (await this.trendsWatched(now)) ? this.host.mine(cfg)?.trends : undefined;
    if (trends && now - this.trendsAt >= this.ownClockMs && (await trends.due(TRENDS_EVERY_MS))) {
      this.trendsAt = now;
      await trends
        .advance(TRENDS_PAGES_A_WAKE)
        .catch((error) => console.error(`pm-edge: trends: ${(error as Error).message}`));
    }
    // The app is connected: what this side reads itself and has gone
    // stale is read again (each list by its own age; one that has not
    // changed costs nothing), and a change is said to the app as the
    // read ends.
    if (this.listening() > 0 && now - this.liveAt >= LIVE_MS) {
      this.liveAt = now;
      const mine = this.host.owned(cfg);
      if (mine.length > 0) {
        this.host.docs.keepAlive();
        await this.host.docs.current(mine, CLOCK_WAIT_MS);
      }
    }
    // What is held: the day's limit is kept with no machine reporting,
    // and what this side can now do itself, it does.
    if (await this.host.expireHeld(now)) await this.host.saveHeld();
    await this.host
      .drainHeld(cfg)
      .catch((error) => console.error(`pm-edge: doing what was held: ${(error as Error).message}`));
    await this.schedule(cfg);
  }

  // ---- requests ----------------------------------------------------------
}
