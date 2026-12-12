/**
 * Boot schedulers extracted from server.ts (#19013 S3, production-line
 * guard): the server-owned writer ticks and the escalation wiring that
 * used to sit inline at the bottom of server.ts. server.ts calls each
 * of these once at boot; behaviour is unchanged.
 */
import { classEnabled, getAlertsStore, type PushPayload } from "./alerts.ts";
import { sendPush } from "./push.ts";
import type { EscalationSink } from "./escalation.ts";
import { createEscalationTicker, escalationDelivery, escalationJournalLine } from "./escalation-tick.ts";
import { emptyState } from "./remediation.ts";
import { sampleSloFacets } from "./slo-sampler.ts";
import type { recordActivity, sloJournal, source } from "./server-wiring.ts";
import type { healthContext, sloSummaries } from "./server-contexts.ts";

type IngestSnapshotsFn = (typeof source)["ingestSnapshots"];

export interface WeeklyItemHistoryCaptureRuntime {
  runNow(): Promise<void>;
  stop(): void;
}

/** Capture the active coverage anchor at startup and on the feed cadence. */
export function startWeeklyItemHistoryCapture(
  capture: () => Promise<void>,
  options: {
    setInterval?: (callback: () => void, delayMs: number) => ReturnType<typeof setInterval>;
    clearInterval?: (timer: ReturnType<typeof setInterval>) => void;
  } = {},
): WeeklyItemHistoryCaptureRuntime {
  const intervalMs = 5 * 60_000;
  const setTimer =
    options.setInterval ??
    ((callback, delayMs) => {
      const timer = setInterval(callback, delayMs);
      timer.unref?.();
      return timer;
    });
  const clearTimer = options.clearInterval ?? clearInterval;
  let inFlight: Promise<void> | null = null;
  const runNow = (): Promise<void> => {
    if (inFlight) return inFlight;
    inFlight = (async () => {
      try {
        await capture();
      } catch (error) {
        console.error(
          `[item-history] WARNING: scheduled weekly capture failed; it will retry next pass: ${error instanceof Error ? error.message : String(error)}`,
        );
      } finally {
        inFlight = null;
      }
    })();
    return inFlight;
  };
  const timer = setTimer(() => void runNow(), intervalMs);
  void runNow();
  return { runNow, stop: () => clearTimer(timer) };
}

export function startSnapshotIngestion(ingestSnapshotsFn: IngestSnapshotsFn): void {
  // Collector feeds are replaced on a ~5-minute cadence. Land their
  // snapshot records from a server-owned writer tick rather than from
  // usage() so GET /quota and /quota/service/* never require store writes.
  const SNAPSHOT_INGEST_INTERVAL_MS = 5 * 60_000;
  if (ingestSnapshotsFn) {
    let snapshotIngestRunning = false;
    const ingestSnapshots = async (): Promise<void> => {
      if (snapshotIngestRunning) return;
      snapshotIngestRunning = true;
      try {
        await ingestSnapshotsFn();
      } catch {
        // Feed and store failures are retried on the next tick; reads stay up.
      } finally {
        snapshotIngestRunning = false;
      }
    };
    void ingestSnapshots(); // recover the latest feed immediately on startup
    setInterval(() => void ingestSnapshots(), SNAPSHOT_INGEST_INTERVAL_MS);
  }
}

export function startSloSampler(deps: {
  enabled: boolean;
  healthContext: typeof healthContext;
  sloJournal: typeof sloJournal;
}): void {
  const { enabled, healthContext, sloJournal } = deps;
  // SLO sampler (#9988): one sample per facet per minute, appended to the
  // journal from the same health view /health renders. Live mode only.
  const SLO_SAMPLE_INTERVAL_MS = 60_000;
  if (enabled) {
    let sloSampling = false;
    const sampleSlo = async (): Promise<void> => {
      if (sloSampling) return;
      sloSampling = true;
      try {
        const view = await healthContext(false);
        await sloJournal.append(sampleSloFacets(view, Date.now()));
      } catch (error) {
        console.error(`[slo] WARNING: SLO sample failed: ${error instanceof Error ? error.message : String(error)}`);
      } finally {
        sloSampling = false;
      }
    };
    void sampleSlo();
    const timer = setInterval(() => void sampleSlo(), SLO_SAMPLE_INTERVAL_MS);
    timer.unref?.();
  }
}

export function buildEscalationTicker(deps: {
  sloJournal: typeof sloJournal;
  recordActivity: typeof recordActivity;
  sloSummaries: typeof sloSummaries;
  publicOrigin: string;
}) {
  const { sloJournal, recordActivity, sloSummaries, publicOrigin } = deps;
  // #9991: the §4 escalation sinks — the real journal/feed/push surfaces
  // escalation.ts's delivery step was built against. Journal: the
  // aggregator's append-only watchdog journal (the SLO journal file,
  // where the watchdog heartbeat already rides). Feed: the activity
  // stream #1148's watchdog reports into. Push: the page-health-push
  // path — sendPush fanned out over the alerts store's subscriptions
  // with the incident class enabled, sends logged like the test-push
  // path (design §6 question 1 is unanswered, so the interim channel is
  // the existing one, per #9991's acceptance). The push sink receives
  // only the page payload, so its sends-ledger rows carry the stable
  // objectRef below; the journal and feed entries carry the facet.
  const ESCALATION_PAGE_OBJECT_REF = "watchdog-escalation";
  const escalationSink: EscalationSink = {
    journal: async (entry) => {
      await sloJournal.append([escalationJournalLine(entry)]);
    },
    feedEvent: async (entry) => {
      const result = await recordActivity([escalationDelivery(entry)]);
      if (result.failed > 0) {
        throw new Error(`activity ingestion failed for ${result.failedIds.join(", ")}`);
      }
    },
    push: async (page) => {
      const store = await getAlertsStore();
      if (!store) return { ok: false, gone: false, error: "alerts store unavailable" };
      const subs = (await store.listSubscriptions()).filter((sub) => classEnabled(sub, "incident"));
      if (subs.length === 0) {
        return { ok: false, gone: false, error: "no push subscription has the incident class enabled" };
      }
      const payload: PushPayload = {
        class: "incident",
        objectRef: ESCALATION_PAGE_OBJECT_REF,
        url: `${publicOrigin}/alerts`,
        title: page.title,
        body: page.body,
      };
      let sent = 0;
      let lastError = "push was not delivered";
      for (const sub of subs) {
        const outcome = await sendPush({ endpoint: sub.endpoint, p256dh: sub.p256dh, auth: sub.auth }, payload);
        if (outcome.ok) {
          sent += 1;
          await store.logSend({ class: "incident", objectRef: ESCALATION_PAGE_OBJECT_REF, outcome: "sent" });
          await store.noteSubscriptionAlive(sub.endpoint);
        } else if (outcome.gone) {
          await store.logSend({ class: "incident", objectRef: ESCALATION_PAGE_OBJECT_REF, outcome: "gone" });
          await store.noteSubscriptionGone(sub.endpoint);
          lastError = outcome.error;
        } else {
          await store.logSend({ class: "incident", objectRef: ESCALATION_PAGE_OBJECT_REF, outcome: "error" });
          lastError = outcome.error;
        }
      }
      return sent > 0 ? { ok: true, status: 201 } : { ok: false, gone: false, error: lastError };
    },
  };

  const escalationTicker = createEscalationTicker({
    summaries: (now) => sloSummaries(now),
    // No remediation executor host exists yet (escalation-tick.ts's seam
    // note): the empty state is the stack's actual remediation
    // condition — nothing attempted, nothing in flight, no breaker open.
    remediationState: (now) => emptyState(now),
    sink: escalationSink,
  });

  return escalationTicker;
}
