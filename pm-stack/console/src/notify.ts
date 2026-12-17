// What is worth interrupting the owner for, and only once each.
//
// The state documents say how things stand; this compares them with what
// he has already been told and sends the difference: the fleet answered
// one of his prompts, something new needs his hands, new questions
// arrived, a unit failed. The first pass only takes stock, so turning
// notifications on never sets off a flood about things already there.
import type { Docs } from "./docs.ts";
import type { Class, Push } from "./push.ts";
import type { Store } from "./store.ts";
import type { TokenExpiry } from "./tokens.ts";
import { timed, unread } from "./timed.ts";

export interface Seen {
  primed: boolean;
  /** issue number -> time of the last fleet reply already announced */
  asks: Record<string, string>;
  hands: string[];
  questions: number;
  failed: string[];
  /** Units seen failed and not seen well since: when it was first seen,
   * and whether the owner has been told. Absent in a state written
   * before units that run on a timer were told apart. */
  failing?: Record<string, { since: number; told: boolean; last?: number }>;
  /** Store tokens the owner has been told are running out, by name, and
   * what he was told: that it soon will, or that it has. Absent in a
   * state written before tokens were watched. */
  tokens?: Record<string, "soon" | "expired">;
  /** Workers the owner has been told have stopped answering the
   * edge's checks (#13494 step 3), by name. Absent in a state written
   * before Workers were watched. */
  workersDown?: string[];
}
export const NOTHING_SEEN: Seen = { primed: false, asks: {}, hands: [], questions: 0, failed: [] };

/** #14084 S3: trouble is delivered by the dashboard's one sender, not
 * from here. Each trouble notice becomes a candidate whose objectRef
 * names the thing in trouble and whose stateFingerprint names its state;
 * neither holds a time read on this pass, so a pass that is repeated
 * because its batch was not accepted submits the same identity, and the
 * dashboard's dedupe holds an episode to one send. A thing seen well
 * again is `cleared`, which ends its episode there. */
export interface TroubleCandidate {
  class: "trouble";
  objectRef: string;
  stateFingerprint: string;
  title: string;
  body: string;
  url: string;
  observedAt: string;
  breakthrough: boolean;
}
export interface TroubleBatch {
  candidates: TroubleCandidate[];
  cleared: string[];
}
/** Where trouble goes. `submit` resolves only once the whole batch was
 * accepted; anything else throws. */
export interface TroubleSink {
  submit(batch: TroubleBatch): Promise<void>;
}

/** What each trouble candidate is about. The dashboard holds one item
 * to one send per six hours, so a notice that must not wait behind the
 * one before it (a unit working again, a token that has now run out) is
 * an item of its own. */
export const troubleRef = {
  unit: (unit: string) => `console:trouble:unit:${unit}`,
  unitMended: (unit: string) => `console:trouble:unit:${unit}:working-again`,
  token: (name: string, state: "soon" | "expired") => `console:trouble:token:${name}:${state}`,
  worker: (name: string) => `console:trouble:worker:${name}`,
};

/** The sections of `Seen` that record trouble. When a batch is not
 * accepted, these stay as they were so the next pass says it again. */
function keepTrouble(old: Seen, next: Seen): Seen {
  const out: Seen = { ...next, failed: old.failed };
  delete out.failing;
  delete out.tokens;
  delete out.workersDown;
  if (old.failing) out.failing = old.failing;
  if (old.tokens) out.tokens = old.tokens;
  if (old.workersDown) out.workersDown = old.workersDown;
  return out;
}

/** A unit that runs on a timer is only worth a message once it has kept
 * failing this long: one bad run that the next run mends is not. It is
 * also how long a failing may go unobserved and still count as the same
 * failing: after a longer gap nothing is known of what happened in
 * between, and the count starts again. */
export const SUSTAINED_MS = 5 * 60_000;

/** A button on a notification. Pressing it does one thing the owner
 * could do in the app (`kind` with its `args`, sent the way the app
 * sends it: kept on the device and sent again if there is no
 * connection), or goes somewhere (`url`). One that takes a line of text
 * (`reply`) puts it in `args.text`; where the device cannot take text
 * on a notification, pressing it goes to `url` instead. */
export interface PushAction {
  action: string;
  title: string;
  kind?: string;
  args?: Record<string, unknown>;
  reply?: boolean;
  url?: string;
}

export interface Message {
  cls: Class;
  title: string;
  body: string;
  url: string;
  tag: string;
  /** What can be done about it from the notification itself, most
   * useful first (a phone shows two). */
  actions?: PushAction[];
}

/** An item of the census is named `owner/repo#number`; anything else
 * that needs the owner's hands (a session waiting on him) is not
 * something "done" can be said of from here. */
const CENSUS_REF = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+#[1-9][0-9]*$/;

interface State {
  asks?: { issue: number; intent?: string; replies: { you: boolean; at: string; text: string }[] }[] | null;
  census?: { hands: { ref: string; title: string; action?: string }[] } | null;
  sessions?: { waiting: { id: string; title: string }[] } | null;
  questionCount?: { total: number } | null;
  services?: { unit: string; active: string; description?: string }[] | null;
  tokens?: TokenExpiry[] | null;
  /** The Workers the edge's last round of checks asked, and whether
   * each answered (#13494 step 3). Null where no round could be read. */
  workers?: { name: string; answering: boolean }[] | null;
}

const clip = (s: string, n: number) => (s.length > n ? `${s.slice(0, n - 1)}…` : s);

/** What can be done about a unit that failed, from its notification:
 * start it again (a machine's to do, kept and sent like anything else
 * while it is fresh), or look at it. */
const unitActions = (unit: string): PushAction[] => [
  { action: "restart", title: "Restart it", kind: "unit.act", args: { unit, action: "restart" } },
  { action: "open", title: "Look", url: "/console/#more/services" },
];

/** The messages owed for `now`, and what will have been seen once they
 * are sent. A section that could not be read (null) changes nothing.
 * `at` is when the services were last actually read: how long a unit
 * has been failing is counted between readings, so a list that has
 * stopped being read cannot make one old failure look sustained. */
export function changes(
  seen: Seen,
  now: State,
  at: number = Date.now(),
): { messages: Message[]; seen: Seen; trouble: TroubleBatch } {
  const next: Seen = {
    primed: true,
    asks: { ...seen.asks },
    hands: seen.hands,
    questions: seen.questions,
    failed: seen.failed,
    ...(seen.failing ? { failing: seen.failing } : {}),
    ...(seen.tokens ? { tokens: seen.tokens } : {}),
    ...(seen.workersDown ? { workersDown: seen.workersDown } : {}),
  };
  const messages: Message[] = [];
  const candidates = new Map<string, TroubleCandidate>();
  const cleared = new Set<string>();
  const observedAt = new Date(at).toISOString();
  /** A trouble message, and the candidate that carries it to the
   * dashboard's sender. */
  const trouble = (m: Omit<Message, "cls">, objectRef: string, stateFingerprint: string, breakthrough: boolean) => {
    messages.push({ cls: "trouble", ...m });
    cleared.delete(objectRef);
    candidates.set(objectRef, {
      class: "trouble",
      objectRef,
      stateFingerprint,
      title: m.title,
      body: m.body,
      url: m.url,
      observedAt,
      breakthrough,
    });
  };
  const clear = (objectRef: string) => {
    if (!candidates.has(objectRef)) cleared.add(objectRef);
  };
  for (const ask of now.asks ?? []) {
    const last = ask.replies[ask.replies.length - 1];
    if (!last || last.you || next.asks[ask.issue] === last.at) continue;
    next.asks[ask.issue] = last.at;
    messages.push({
      cls: "replies",
      // A question's reply is its answer.
      title:
        ask.intent === "question"
          ? `The fleet answered your question (#${ask.issue})`
          : `The fleet replied on #${ask.issue}`,
      // Enough of the reply to answer it from the notification.
      body: clip(last.text, 400),
      url: "/console/#ask",
      tag: `ask-${ask.issue}`,
      actions: [
        {
          action: "reply",
          title: "Reply",
          kind: "ask.reply",
          args: { issue: ask.issue },
          reply: true,
          url: "/console/#ask",
        },
        { action: "close", title: "Close it", kind: "ask.close", args: { issue: ask.issue } },
      ],
    });
  }
  if (now.census || now.sessions) {
    const hands = [
      ...(now.census?.hands ?? []).map((i) => ({ key: i.ref, text: i.action || i.title })),
      ...(now.sessions?.waiting ?? []).map((w) => ({ key: `session:${w.id}`, text: w.title })),
    ];
    for (const item of hands) {
      if (seen.hands.includes(item.key)) continue;
      const ref = CENSUS_REF.test(item.key) ? item.key : null;
      messages.push({
        cls: "needs",
        title: "Something needs you",
        // What to do, and on what.
        body: clip(ref ? `${item.text} (${ref})` : item.text, 300),
        url: "/console/#needs/hands",
        tag: `hands-${item.key}`,
        actions: [
          ...(ref ? [{ action: "done", title: "I did it", kind: "hands.done", args: { ref } }] : []),
          { action: "open", title: "Open", url: "/console/#needs/hands" },
        ],
      });
    }
    next.hands = hands.map((i) => i.key);
  }
  if (now.questionCount) {
    const total = now.questionCount.total;
    if (total > seen.questions) {
      const more = total - seen.questions;
      messages.push({
        cls: "questions",
        title: more === 1 ? "1 new question for you" : `${more} new questions for you`,
        body: `${total} open in all.`,
        url: "/console/#needs/questions",
        tag: "questions",
        actions: [{ action: "open", title: "Look at them", url: "/console/#needs/questions" }],
      });
    }
    next.questions = total;
  }
  if (now.services) {
    // A service with a timer of the same name runs now and then: between
    // runs it shows as failed if its last run failed, and for a moment
    // during a run it shows as starting. Neither moment alone says much.
    const timers = new Set(
      now.services.filter((u) => u.unit.endsWith(".timer")).map((u) => u.unit.slice(0, -".timer".length)),
    );
    const onTimer = (unit: string) => unit.endsWith(".service") && timers.has(unit.slice(0, -".service".length));
    // Units the owner was told of before this was kept are not told again.
    const failing: Record<string, { since: number; told: boolean; last?: number }> = {
      ...(seen.failing ?? Object.fromEntries(seen.failed.map((unit) => [unit, { since: at, told: true }]))),
    };
    const listed = new Set<string>();
    for (const u of now.services) {
      listed.add(u.unit);
      const before = failing[u.unit];
      if (u.active === "failed") {
        // The same failing only if it was seen recently enough; otherwise
        // this is where the count starts (again).
        const unbroken = before !== undefined && at - (before.last ?? before.since) <= SUSTAINED_MS;
        const entry = { since: unbroken ? before.since : at, told: before?.told ?? false, last: at };
        const sustained = at - entry.since >= SUSTAINED_MS;
        if (!entry.told && (!onTimer(u.unit) || sustained)) {
          entry.told = true;
          const timer = onTimer(u.unit);
          trouble(
            timer
              ? {
                  title: "A unit keeps failing",
                  body: clip(
                    `${u.unit}, every run for ${Math.round((at - entry.since) / 60_000)} minutes${u.description ? `. ${u.description}` : ""}`,
                    180,
                  ),
                  url: "/console/#more/services",
                  tag: `unit-${u.unit}`,
                  actions: unitActions(u.unit),
                }
              : {
                  title: "A unit failed",
                  // Which one, and what it is for.
                  body: clip(u.description ? `${u.unit}. ${u.description}` : u.unit, 300),
                  url: "/console/#more/services",
                  tag: `unit-${u.unit}`,
                  actions: unitActions(u.unit),
                },
            troubleRef.unit(u.unit),
            timer ? "keeps-failing" : "failed",
            true,
          );
          if (timer) clear(troubleRef.unitMended(u.unit));
        }
        failing[u.unit] = entry;
      } else if (u.active === "activating" || u.active === "deactivating" || u.active === "reloading") {
        // In the middle of a run: not failed, and not yet well either.
        // It is still a sighting of the unit not being well.
        if (before) failing[u.unit] = { ...before, last: at };
      } else if (before) {
        // Seen well again. One that was reported as failing run after
        // run gets its ending said too.
        if (before.told && onTimer(u.unit)) {
          trouble(
            {
              title: "A unit is working again",
              body: u.unit,
              url: "/console/#more/services",
              tag: `unit-${u.unit}`,
            },
            troubleRef.unitMended(u.unit),
            "working-again",
            false,
          );
        }
        if (before.told) clear(troubleRef.unit(u.unit));
        delete failing[u.unit];
      }
    }
    for (const unit of Object.keys(failing)) {
      if (listed.has(unit)) continue;
      if (failing[unit]?.told) clear(troubleRef.unit(unit));
      delete failing[unit];
    }
    next.failing = failing;
    next.failed = Object.keys(failing);
  }
  if (now.tokens) {
    // Once for each token as it comes within two weeks of running out,
    // and once more when it has run out: not on every reading. A token
    // seen fine again was rotated, and may be told of again later. One
    // that could not be read says nothing either way.
    const told: Record<string, "soon" | "expired"> = { ...(seen.tokens ?? {}) };
    const listed = new Set<string>();
    for (const t of now.tokens) {
      listed.add(t.name);
      if (t.state === "fine" || t.state === "none") {
        if (told[t.name]) {
          clear(troubleRef.token(t.name, "soon"));
          clear(troubleRef.token(t.name, "expired"));
        }
        delete told[t.name];
        continue;
      }
      if (t.state !== "soon" && t.state !== "expired") continue;
      if (told[t.name] === t.state || (told[t.name] === "expired" && t.state === "soon")) continue;
      told[t.name] = t.state;
      const stores = t.stores.join(", ");
      const day = t.expiresAt ? t.expiresAt.slice(0, 10) : "";
      trouble(
        {
          title: t.state === "expired" ? "A store token has run out" : "A store token runs out soon",
          // Which token, what uses it and when: never the token.
          body: clip(
            t.state === "expired"
              ? `${t.name} (${stores}) ran out on ${day}.`
              : `${t.name} (${stores}) runs out on ${day}.`,
            300,
          ),
          url: "/console/#more/platform",
          tag: `token-${t.name}`,
          actions: [{ action: "open", title: "Look", url: "/console/#more/platform" }],
        },
        troubleRef.token(t.name, t.state),
        `${t.state}:${t.expiresAt ?? ""}`,
        t.state === "expired",
      );
      if (t.state === "expired") clear(troubleRef.token(t.name, "soon"));
    }
    for (const name of Object.keys(told)) {
      if (listed.has(name)) continue;
      clear(troubleRef.token(name, "soon"));
      clear(troubleRef.token(name, "expired"));
      delete told[name];
    }
    next.tokens = told;
  }
  if (now.workers) {
    // A Worker that has stopped answering the edge's checks is told
    // of once, and not again until it has answered once more: the
    // round is the edge's own asking (#13494 step 3), so a name here
    // is a Worker in service that did not answer it. A round that
    // could not be read (null) changes nothing, and a Worker the
    // round no longer asks is forgotten, like a unit unlisted.
    const down = now.workers.filter((w) => !w.answering).map((w) => w.name);
    for (const name of down) {
      if ((seen.workersDown ?? []).includes(name)) continue;
      trouble(
        {
          title: "A Worker has stopped answering",
          body: clip(`${name} did not answer the edge's latest check.`, 300),
          url: "/console/#more/platform",
          tag: `worker-${name}`,
          actions: [{ action: "open", title: "Look", url: "/console/#more/platform" }],
        },
        troubleRef.worker(name),
        "not-answering",
        true,
      );
    }
    for (const name of seen.workersDown ?? []) if (!down.includes(name)) clear(troubleRef.worker(name));
    next.workersDown = down;
  }
  return {
    messages: seen.primed ? messages : [],
    seen: next,
    trouble: seen.primed
      ? { candidates: [...candidates.values()], cleared: [...cleared] }
      : { candidates: [], cleared: [] },
  };
}

/** Sections the notifier reads, whether or not anyone is looking. */
export const WATCHED = ["asks", "census", "sessions", "questionCount", "services"];

export class Notifier {
  private seen: Seen | null = null;
  private timer: ReturnType<typeof setInterval> | null = null;
  private busy = false;

  constructor(
    private docs: Docs,
    private push: Push,
    private store: Store,
    private now: () => number = Date.now,
    /** When the store tokens run out, where this side can read every
     * token (a machine); absent where it cannot. */
    private tokens?: () => Promise<TokenExpiry[]>,
    /** Whether each Worker answered the edge's last round of checks
     * (#13494 step 3); absent where no round can be read. */
    private workers?: () => Promise<{ name: string; answering: boolean }[] | null>,
    /** Where trouble goes instead of this side's own push (#14084 S3):
     * the dashboard's one sender. Absent where no dashboard is wired,
     * and trouble is then pushed from here as before. */
    private troubleSink?: TroubleSink,
  ) {}

  private async load(): Promise<Seen> {
    if (this.seen) return this.seen;
    try {
      this.seen = { ...NOTHING_SEEN, ...(JSON.parse((await this.store.read()) ?? "") as Seen) };
    } catch {
      this.seen = NOTHING_SEEN;
    }
    return this.seen;
  }

  /** One pass. Without a trouble sink it does nothing while no device
   * is subscribed here. With one, trouble reaches the dashboard's
   * devices whatever is subscribed here, so the pass runs, and what
   * only this side delivers is taken stock of without a send while
   * nothing here could take it. Sections in `skip` were just read from
   * their live source and are compared as they are, not reloaded from
   * the mirror first. Returns how many notices went out or were
   * accepted. */
  async tick(skip: string[] = []): Promise<number> {
    if (this.busy) return 0;
    this.busy = true;
    try {
      const devices = (await this.push.status()).devices;
      if (devices === 0 && !this.troubleSink) return 0;
      await this.docs.touch(WATCHED.filter((n) => !skip.includes(n)));
      const now = Object.fromEntries(WATCHED.map((n) => [n, this.docs.good(n)])) as State;
      // Tokens that could not be read this pass change nothing.
      if (this.tokens) now.tokens = await this.tokens().catch(() => null);
      // A round of Worker checks that could not be read this pass
      // changes nothing either.
      if (this.workers) now.workers = await this.workers().catch(() => null);
      // The services as of when they were last read, not as of now.
      const old = await this.load();
      const result = changes(old, now, this.docs.goodAt("services") || this.now());
      let seen = result.seen;
      let told = 0;
      for (const m of result.messages) {
        // Trouble goes to the dashboard's sender, never through this
        // side's push, once a sink is wired.
        if (this.troubleSink && m.cls === "trouble") continue;
        if (devices === 0) continue;
        await this.push.send(m.cls, m);
        told += 1;
      }
      const { candidates, cleared } = result.trouble;
      if (this.troubleSink && (candidates.length > 0 || cleared.length > 0)) {
        try {
          await this.troubleSink.submit(result.trouble);
          told += candidates.length;
        } catch (e) {
          // Not accepted: what was seen of trouble is not written down,
          // so the next pass submits the same identities again.
          console.error(`pm-console: notify: trouble not accepted: ${e instanceof Error ? e.message : String(e)}`);
          seen = keepTrouble(old, seen);
        }
      }
      // Written down only when it differs: most passes find nothing new.
      const before = JSON.stringify(this.seen);
      this.seen = seen;
      if (JSON.stringify(seen) !== before) await this.store.write(JSON.stringify(seen));
      return told;
    } finally {
      this.busy = false;
    }
  }

  /** True while a unit has been seen failing and the owner not yet told:
   * the time it has gone on is still being counted, so the next reading
   * matters even if it reads the same. */
  async pending(): Promise<boolean> {
    return Object.values((await this.load()).failing ?? {}).some((entry) => !entry.told);
  }

  start(everyMs = 60_000): void {
    this.timer ??= setInterval(
      () => void this.tick().catch((e) => console.error(`pm-console: notify: ${e.message}`)),
      everyMs,
    );
  }
}

/** The dashboard's console-candidate intake (#14084 S3), asked with the
 * alerts-intake bearer, which `token` fetches by name. A batch larger
 * than the intake takes is sent in parts; any part not accepted throws,
 * and the whole batch is submitted again on the next pass, where what
 * was already accepted dedupes. A refused bearer is forgotten so the
 * next pass fetches it afresh. */
export const TROUBLE_INTAKE_PATH = "/api/notifications/console-candidates";
export const TROUBLE_INTAKE_PART = 50;
export function dashboardTroubleSink(opts: {
  url: string;
  token: () => Promise<string>;
  forget?: () => void;
  fetchImpl?: typeof fetch;
  timeoutMs?: number;
}): TroubleSink {
  const fetchImpl = opts.fetchImpl ?? fetch;
  return {
    async submit(batch) {
      const parts: TroubleBatch[] = [];
      for (let i = 0; i < Math.max(batch.candidates.length, batch.cleared.length); i += TROUBLE_INTAKE_PART) {
        parts.push({
          candidates: batch.candidates.slice(i, i + TROUBLE_INTAKE_PART),
          cleared: batch.cleared.slice(i, i + TROUBLE_INTAKE_PART),
        });
      }
      const bearer = await opts.token();
      for (const part of parts) {
        const status = await timed(opts.timeoutMs ?? 10_000, async (signal) => {
          const res = await fetchImpl(`${opts.url}${TROUBLE_INTAKE_PATH}`, {
            method: "POST",
            redirect: "error",
            headers: { Authorization: `Bearer ${bearer}`, "Content-Type": "application/json" },
            body: JSON.stringify(part),
            signal,
          });
          // Only the status is read: the answer is the dashboard's.
          unread(res);
          return res.status;
        });
        if (status === 401) opts.forget?.();
        if (status < 200 || status > 299) throw new Error(`dashboard intake answered ${status}`);
      }
    },
  };
}
