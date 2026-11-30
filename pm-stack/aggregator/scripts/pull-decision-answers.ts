#!/usr/bin/env bun
// Pull edge-recorded decision answers back into the local store
// (#17084): the inbound twin of scripts/sync-decision-events.ts.
//
// Since #13491's answer write path, Drew can answer a set's
// questions at the edge while this machine is away: the
// decision-events Worker records each applied ruling in the set's
// D1 event log (type submit / defer / request-info, the laptop's
// payload shape). This script reads those events back per set and
// applies them to the local decisions file through the same
// recording rules as a local submit (first resolution wins; a
// question already resolved locally is untouched), so the laptop's
// next definitions publish — projected from the local file — keeps
// the edge rulings instead of reverting them. Events this
// aggregator emitted itself (their ids are in the local event log)
// are skipped: they are already recorded.
//
// Consumption is marked by a per-set cursor state file: the cursor
// advances only over pages that were fetched and judged, so
// re-running (timer, cron, by hand) is always safe, and a lost
// cursor re-judges history into already-resolved no-ops.
//
// Command-line contract (#3352 — declared in full, parsed strictly
// before any network/file work; anything unaccounted for is a
// usage error, exit 2):
//
//   bun run scripts/pull-decision-answers.ts
//     [--decisions-file <path>]   decisions store to apply to
//                                 (default: the aggregator's own)
//     [--events-file <path>]      local event log used to recognise
//                                 self-emitted events (default:
//                                 beside the decisions store)
//     [--state <path>]            per-set pull-cursor state file
//     [--set <setId>]...          only these sets; repeatable
//                                 (default: every set the Worker
//                                 lists, intersected with the local
//                                 store — a set with no local
//                                 questions cannot be judged here)
//     [--dry-run]                 report what would be pulled only
//
// The webhook secret is resolved BY NAME from Bitwarden Secrets
// Manager (src/secrets.ts) — `cloudflare.decision-events.webhook-
// secret`, the same name the outbound sync uses — or taken from
// the DECISION_EVENTS_WEBHOOK_SECRET env override. The value is
// never printed.
//
// Env: DECISION_EVENTS_WEBHOOK_URL (the Worker's /events endpoint;
//   required — the read routes live on the same Worker),
//   DECISION_EVENTS_PULL_STATE_FILE, DECISION_EVENTS_PULL=0
//   (kill switch: no-op, exit 0).
//
// Exit 0 = every pulled set applied cleanly (or had nothing new);
// exit 1 = at least one set failed (details on stdout).
import {
  defaultDecisionEventsPullStateFile,
  listWorkerSets,
  loadPullState,
  pullSetAnswers,
  savePullState,
  type PullSetReport,
} from "../src/decision-events-pull.ts";
import { DECISION_EVENTS_WEBHOOK_SECRET_NAME } from "../src/decision-events-sync.ts";
import { defaultDecisionEventsFile, readDecisionEvents } from "../src/decision-events.ts";
import { defaultDecisionsFile, listDecisionSets } from "../src/decisions.ts";
import { resolveBwsSecret } from "../src/secrets.ts";

const USAGE =
  "usage: pull-decision-answers.ts [--decisions-file <path>] [--events-file <path>] [--state <path>] [--set <setId>]... [--dry-run]";

function usageError(message: string): never {
  console.error(`pull-decision-answers: ${message}`);
  console.error(USAGE);
  process.exit(2);
}

const VALUE_FLAGS = new Set(["--decisions-file", "--events-file", "--state", "--set"]);

function parseArgs(): {
  decisionsFile?: string;
  eventsFile?: string;
  state?: string;
  sets: string[];
  dryRun: boolean;
} {
  const args = process.argv.slice(2);
  const sets: string[] = [];
  let decisionsFile: string | undefined;
  let eventsFile: string | undefined;
  let state: string | undefined;
  let dryRun = false;
  const seenSingleton = new Set<string>();
  for (let i = 0; i < args.length; i++) {
    const token = args[i] as string;
    if (token === "--dry-run") {
      if (dryRun) usageError("duplicate --dry-run");
      dryRun = true;
      continue;
    }
    if (!VALUE_FLAGS.has(token)) usageError(`unknown argument ${JSON.stringify(token)}`);
    const value = args[i + 1];
    if (value === undefined || value === "" || value.startsWith("--")) usageError(`${token} requires a value`);
    i++;
    if (token === "--set") {
      sets.push(value);
    } else {
      if (seenSingleton.has(token)) usageError(`duplicate ${token}`);
      seenSingleton.add(token);
      if (token === "--decisions-file") decisionsFile = value;
      else if (token === "--events-file") eventsFile = value;
      else state = value;
    }
  }
  return { decisionsFile, eventsFile, state, sets, dryRun };
}

async function main(): Promise<number> {
  // Parse first, kill switch second (#9794): a typo'd flag must
  // exit 2, not silently succeed because the pull is switched off.
  const opts = parseArgs();
  if (process.env.DECISION_EVENTS_PULL === "0") {
    console.log("pull-decision-answers: disabled by DECISION_EVENTS_PULL=0");
    return 0;
  }
  const webhookUrl = process.env.DECISION_EVENTS_WEBHOOK_URL?.trim() || undefined;
  if (!webhookUrl) {
    console.error("pull-decision-answers: DECISION_EVENTS_WEBHOOK_URL is not set (the Worker's /events endpoint)");
    return 1;
  }
  const decisionsFile = opts.decisionsFile ?? defaultDecisionsFile();
  const eventsFile = opts.eventsFile ?? defaultDecisionEventsFile(process.env, decisionsFile);
  const statePath = opts.state ?? defaultDecisionEventsPullStateFile();
  const state = await loadPullState(statePath);

  const localSets = await listDecisionSets(decisionsFile).catch(() => []);
  const localSetIds = new Set(localSets.map((s) => s.setId));

  const webhookSecret = process.env.DECISION_EVENTS_WEBHOOK_SECRET?.trim()
    ? process.env.DECISION_EVENTS_WEBHOOK_SECRET.trim()
    : await resolveBwsSecret(DECISION_EVENTS_WEBHOOK_SECRET_NAME);
  if (!webhookSecret) {
    console.error(
      `pull-decision-answers: webhook secret unresolved by name (${DECISION_EVENTS_WEBHOOK_SECRET_NAME})`,
    );
    return 1;
  }

  let setIds: string[];
  if (opts.sets.length > 0) {
    setIds = opts.sets;
  } else {
    let workerSets: string[];
    try {
      workerSets = await listWorkerSets(webhookUrl, webhookSecret);
    } catch (err) {
      console.error(`pull-decision-answers: ${err instanceof Error ? err.message : String(err)}`);
      return 1;
    }
    setIds = workerSets.filter((id) => localSetIds.has(id));
    const unknown = workerSets.filter((id) => !localSetIds.has(id));
    for (const id of unknown) {
      console.log(`pull-decision-answers: set=${id} skipped (not in the local store — nothing to judge against)`);
    }
  }

  if (opts.dryRun) {
    for (const setId of setIds) {
      console.log(
        `pull-decision-answers: dry-run set=${setId} cursor=${state.cursors[setId] ?? "start"} would pull`,
      );
    }
    console.log(`pull-decision-answers: dry-run sets=${setIds.length}`);
    return 0;
  }

  let failed = false;
  for (const setId of setIds) {
    const own = await readDecisionEvents(eventsFile, setId, { limit: 1000 }).catch(() => null);
    const ownEventIds = new Set((own?.events ?? []).map((e) => e.eventId));
    const report: PullSetReport = await pullSetAnswers({
      decisionsFile,
      setId,
      webhookUrl,
      webhookSecret,
      state,
      ownEventIds,
    });
    await savePullState(statePath, state);
    if (report.error) {
      failed = true;
      console.log(`pull-decision-answers: set=${setId} FAILED fetched=${report.fetched}: ${report.error}`);
    } else {
      console.log(
        `pull-decision-answers: set=${setId} fetched=${report.fetched} judged=${report.judged} applied=${report.applied} skippedOwn=${report.skippedOwn} skippedOther=${report.skippedNotAnswer} invalid=${report.invalid}${report.truncated ? " truncated=page-cap" : ""}`,
      );
      for (const o of report.outcomes) {
        if (!o.applied) {
          console.log(`pull-decision-answers: set=${setId} event=${o.eventId} qid=${o.qid} not-applied (${o.reason ?? "?"})`);
        }
      }
    }
  }
  return failed ? 1 : 0;
}

process.exit(await main());
