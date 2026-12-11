#!/usr/bin/env node
// Decisions client (#18224): the seat-side submit/read client for
// Decision Sets v2 (#9335), with the laptop-free Cloudflare
// decisions door as its first route.
//
// Command line (the whole contract — anything else is a usage
// error, exit 2, before any file, network or subprocess work;
// #3352):
//   decisions-cli.ts submit --payload <path> [--refresh] [--route <leg>]
//   decisions-cli.ts feed
//   decisions-cli.ts show <setId>
//   decisions-cli.ts retire <setId>
//   decisions-cli.ts list
//   decisions-cli.ts import --store <path> [--dry-run]
//   decisions-cli.ts draft <setId>
//   decisions-cli.ts draft-put <setId> --payload <path>
// <leg> is aggregator | door | laptop; without it, submit tries
// the legs in resolution order and uses the first that serves.
// Since the decisions-store Cloudflare migration (2026-12-10) the
// hosted door is the store of record for every set, so the
// default order is door first; the aggregator and laptop legs
// remain as explicit --route choices and as fallbacks only when
// the door cannot serve:
//
//   1. door — this package's decisions door on the fleet-hosted
//      Worker (POST /v1/decisions/sets). Base URL:
//      DECISIONS_DOOR_URL, else ~/.config/fleet/decisions-door-url,
//      else https://fleet-hosted.developing-today.workers.dev.
//      Door token resolved BY NAME: `fleet.hosted-decisions-token`
//      (DECISIONS_DOOR_TOKEN wins when set).
//   2. aggregator — the laptop PM aggregator's submit API
//      (POST /api/decision-sets), exactly as
//      pm-stack/aggregator/scripts/submit-decision-set.ts calls
//      it. Base URL: ALERTS_INTAKE_URL (default
//      http://127.0.0.1:4870 — the aggregator itself, on a seat
//      where it runs). Intake token resolved BY NAME from the
//      vaults: `pm-aggregator.alerts-intake-token`.
//   3. laptop — the aggregator's own submit script run on the
//      laptop over ~/tools/laptop-ssh.sh, with the payload carried
//      across as base64 chunks (the laptop route's argv limits).
//      Repo checkout on the laptop: DECISIONS_LAPTOP_REPO
//      (default ~/git/code).
//
// A leg is skipped only when it cannot serve: a transport failure
// or a 404/501/503 answer. A definitive refusal (400/401/403) stops
// the submit — falling through would mask contract drift. The
// payload is validated locally first, against the same validator
// the doors run (src/decisions-door.ts), so a malformed set never
// reaches any leg.
//
// feed / show / retire / list / draft / draft-put are door-only:
// the read-back the ledger pipeline consumes exists only at the
// door (the aggregator's copy is its laptop store and its
// fleet-feed publisher).
//
// Door calls retry transport failures (see fetchDoor below):
// the seat's egress drops individual connection attempts while
// the door itself is healthy, and a single attempt per call made
// every stall a consumer-visible "door unreachable".
//
// import is the migration verb (door route only, no leg
// fallback): it reads a laptop-store-shaped JSON file ({sets:
// [...] | {setId: record}, drafts: {setId: draft}}), posts every
// set to the door's full-record import route and every draft to
// the draft route, prints one JSON line per record ({setId,
// result: imported|exists|merged|error|draft-imported} — merged
// lines also carry resolutionsCopied and the conflict count) and
// a summary line ({sets, drafts, imported, exists, merged,
// conflicts, errors}). A set the door already holds is never
// replaced: the door merges the record's resolutions into its
// own copy and reports per-question conflicts (a differing
// resolution already at the door always wins). Exit is 1 when
// any record errored or any conflict was reported — a conflict
// means a ruling exists on both sides and a human reconciles.
// --dry-run prints the per-record lines without contacting the
// door at all.
//
// A set whose serialized import body exceeds 900,000 bytes (the
// door Worker's request limit is 1,048,576) is split
// automatically: its items go in sequential parts, each part a
// `{record, part}` envelope of at most 900,000 bytes with the
// set's header repeated, `final: true` only on the last part.
// The per-record line then gains `parts: n` (the --dry-run line
// reports the same split plan without sending anything). A
// single item larger than the cap is sent alone as its own
// part, so the door's own error (e.g. its 413) is what surfaces.
//
// Tokens are resolved through `fleet secrets get <name>` (the
// seat's broker-first fetch route), used only as Authorization
// headers, and never printed. The one credential-shaped value this
// client prints is the token-carrying pageUrl inside the submit
// answer, to the submitter's own stdout — the submit API's
// contract, the same discipline as submit-decision-set.ts.
//
// Run: node --experimental-transform-types decisions-cli.ts <verb> ...

import { execFile } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { validateDecisionSet, withGeneratedSetId, type DecisionSetInput } from "./src/decisions-door.ts";

const execFileAsync = promisify(execFile);

const USAGE = [
  "usage:",
  "  decisions-cli.ts submit --payload <path> [--refresh] [--route <aggregator|door|laptop>]",
  "  decisions-cli.ts feed",
  "  decisions-cli.ts show <setId>",
  "  decisions-cli.ts retire <setId>",
  "  decisions-cli.ts list",
  "  decisions-cli.ts import --store <path> [--dry-run]",
  "  decisions-cli.ts draft <setId>",
  "  decisions-cli.ts draft-put <setId> --payload <path>",
].join("\n");

function usageError(message: string): never {
  console.error(`decisions-cli: ${message}`);
  console.error(USAGE);
  process.exit(2);
}

function fail(message: string): never {
  console.error(`decisions-cli: ${message}`);
  process.exit(1);
}

type Leg = "aggregator" | "door" | "laptop";
const LEGS: readonly Leg[] = ["door", "aggregator", "laptop"];

interface ParsedArgs {
  verb: string;
  payload?: string;
  refresh: boolean;
  route?: Leg;
  setId?: string;
  store?: string;
  dryRun: boolean;
}

/** Consume a `--flag <value>` pair at rest[i]: the value must
 * exist and must not itself be a flag (#3352 discipline). */
function flagValue(rest: string[], i: number, flag: string, seen: Set<string>): string {
  if (seen.has(flag)) usageError(`duplicate ${flag}`);
  seen.add(flag);
  const value = rest[i + 1];
  if (value === undefined || value === "" || value.startsWith("--")) {
    usageError(`${flag} requires a value that is not a flag`);
  }
  return value;
}

/** Strict parse of the declared command line (#3352): every token
 * must be accounted for by the contract above. */
function parseArgs(argv: string[]): ParsedArgs {
  const [verb, ...rest] = argv;
  const VERBS = ["submit", "feed", "show", "retire", "list", "import", "draft", "draft-put"];
  if (!VERBS.includes(verb ?? "")) {
    usageError(verb === undefined ? "a verb is required" : `unknown verb ${JSON.stringify(verb)}`);
  }
  if (verb === "feed" || verb === "list") {
    if (rest.length) usageError(`${verb} takes no arguments`);
    return { verb, refresh: false, dryRun: false };
  }
  if (verb === "show" || verb === "retire" || verb === "draft") {
    if (rest.length !== 1 || rest[0]!.startsWith("--")) usageError(`${verb} takes exactly one <setId>`);
    return { verb, refresh: false, dryRun: false, setId: rest[0] };
  }
  if (verb === "draft-put") {
    const [setId, ...flags] = rest;
    if (setId === undefined || setId.startsWith("--")) usageError("draft-put takes a <setId> then --payload <path>");
    const parsed: ParsedArgs = { verb, refresh: false, dryRun: false, setId };
    const seen = new Set<string>();
    for (let i = 0; i < flags.length; i++) {
      if (flags[i] === "--payload") {
        parsed.payload = flagValue(flags, i, "--payload", seen);
        i++;
        continue;
      }
      usageError(`unknown argument ${JSON.stringify(flags[i])}`);
    }
    if (!parsed.payload) usageError("draft-put requires --payload <path>");
    return parsed;
  }
  if (verb === "import") {
    const parsed: ParsedArgs = { verb, refresh: false, dryRun: false };
    const seen = new Set<string>();
    for (let i = 0; i < rest.length; i++) {
      const token = rest[i] as string;
      if (token === "--store") {
        parsed.store = flagValue(rest, i, "--store", seen);
        i++;
        continue;
      }
      if (token === "--dry-run") {
        if (seen.has(token)) usageError("duplicate --dry-run");
        seen.add(token);
        parsed.dryRun = true;
        continue;
      }
      usageError(`unknown argument ${JSON.stringify(token)}`);
    }
    if (!parsed.store) usageError("import requires --store <path>");
    return parsed;
  }
  // submit
  const parsed: ParsedArgs = { verb, refresh: false, dryRun: false };
  const seen = new Set<string>();
  for (let i = 0; i < rest.length; i++) {
    const token = rest[i] as string;
    if (token === "--payload" || token === "--route") {
      const value = flagValue(rest, i, token, seen);
      i++;
      if (token === "--payload") parsed.payload = value;
      else {
        if (!(LEGS as readonly string[]).includes(value)) {
          usageError(`--route must be one of ${LEGS.join(" | ")}`);
        }
        parsed.route = value as Leg;
      }
      continue;
    }
    if (token === "--refresh") {
      if (seen.has(token)) usageError("duplicate --refresh");
      seen.add(token);
      parsed.refresh = true;
      continue;
    }
    usageError(`unknown argument ${JSON.stringify(token)}`);
  }
  if (!parsed.payload) usageError("submit requires --payload <path>");
  return parsed;
}

/** Resolve a secret BY NAME through the seat's fetch route. The
 * value is returned for immediate use as a credential and never
 * printed; an unresolvable name is null, not an error — a leg
 * whose token cannot be resolved simply cannot serve. */
async function secretByName(name: string): Promise<string | null> {
  try {
    const { stdout } = await execFileAsync("fleet", ["secrets", "get", name], { timeout: 30_000 });
    const value = stdout.trim();
    return value.length >= 16 ? value : null;
  } catch {
    return null;
  }
}

function doorBaseUrl(): string {
  const env = process.env.DECISIONS_DOOR_URL;
  if (env) return env.replace(/\/+$/, "");
  const file = join(homedir(), ".config", "fleet", "decisions-door-url");
  if (existsSync(file)) {
    const value = readFileSync(file, "utf8").trim();
    if (value) return value.replace(/\/+$/, "");
  }
  return "https://fleet-hosted.developing-today.workers.dev";
}

async function doorToken(): Promise<string | null> {
  const env = process.env.DECISIONS_DOOR_TOKEN;
  if (env && env.trim().length >= 16) return env.trim();
  return secretByName("fleet.hosted-decisions-token");
}

/** Door transport retry (worker-route fix, 2026-12-11): the
 * seat's egress to the door — direct to the resolver's fake-IP
 * range, or through the egress proxy when NODE_USE_ENV_PROXY is
 * set — drops or stalls individual connection attempts
 * (connect timeouts and multi-second proxy stalls measured on
 * the seat), while the door itself stays healthy. One attempt
 * per call turned every such stall into a consumer-visible
 * "door unreachable". Retry TRANSPORT failures only (fetch
 * rejects before any HTTP answer: connect, TLS, abort): an
 * HTTP answer of any status is the door speaking and is never
 * retried — the callers' status handling decides what it
 * means. Every door write is idempotent by contract (submit by
 * setId, import by merge, retire, draft-put), so re-sending
 * after a lost response is safe. Attempts: 3, backoff 1s / 3s,
 * each attempt with its own 30s abort. */
const DOOR_FETCH_ATTEMPTS = 3;
const DOOR_FETCH_BACKOFF_MS: readonly number[] = [1_000, 3_000];

async function fetchDoor(url: string, init: RequestInit): Promise<Response> {
  let lastError: unknown;
  for (let attempt = 0; attempt < DOOR_FETCH_ATTEMPTS; attempt++) {
    try {
      return await fetch(url, { ...init, signal: AbortSignal.timeout(30_000) });
    } catch (err) {
      lastError = err;
      if (attempt < DOOR_FETCH_ATTEMPTS - 1) {
        await new Promise((resolve) => setTimeout(resolve, DOOR_FETCH_BACKOFF_MS[attempt]));
      }
    }
  }
  throw lastError;
}

interface SubmitAnswer {
  setId: string;
  pageUrl: string;
  created: boolean;
  refreshed?: boolean;
  route: string;
}

/** One leg's verdict: served (the answer), skip (this leg cannot
 * serve — try the next), or a thrown definitive failure. */
type LegResult = { served: SubmitAnswer } | { skip: string };

function checkAnswer(body: unknown, route: string): SubmitAnswer {
  const out = body as { setId?: string; pageUrl?: string; created?: boolean; refreshed?: boolean } | null;
  if (!out?.setId || !out?.pageUrl) fail(`${route}: the answer carried no setId/pageUrl`);
  return {
    setId: out.setId,
    pageUrl: out.pageUrl,
    created: out.created ?? false,
    ...(out.refreshed !== undefined ? { refreshed: out.refreshed } : {}),
    route,
  };
}

async function tryAggregator(set: DecisionSetInput, refresh: boolean): Promise<LegResult> {
  const token = await secretByName("pm-aggregator.alerts-intake-token");
  if (!token) return { skip: "aggregator intake token unavailable" };
  const base = (process.env.ALERTS_INTAKE_URL ?? "http://127.0.0.1:4870").replace(/\/+$/, "");
  let res: Response;
  try {
    res = await fetch(`${base}/api/decision-sets`, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify({ decisionSet: set, source: "decisions-ledger", ...(refresh ? { refresh: true } : {}) }),
      signal: AbortSignal.timeout(30_000),
    });
  } catch {
    return { skip: `aggregator unreachable at ${base}` };
  }
  if (res.status === 404 || res.status === 501 || res.status === 503) {
    return { skip: `aggregator answered HTTP ${res.status}` };
  }
  if (!res.ok)
    fail(`aggregator: submit API returned HTTP ${res.status}: ${(await res.text().catch(() => "")).slice(0, 300)}`);
  return { served: checkAnswer(await res.json().catch(() => null), "aggregator") };
}

async function tryDoor(set: DecisionSetInput, refresh: boolean): Promise<LegResult> {
  const token = await doorToken();
  if (!token) return { skip: "door token unavailable (fleet.hosted-decisions-token)" };
  const base = doorBaseUrl();
  let res: Response;
  try {
    res = await fetchDoor(`${base}/v1/decisions/sets`, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify({ decisionSet: set, source: "decisions-ledger", ...(refresh ? { refresh: true } : {}) }),
    });
  } catch {
    return { skip: `door unreachable at ${base}` };
  }
  if (res.status === 404 || res.status === 501 || res.status === 503) {
    return { skip: `door answered HTTP ${res.status}` };
  }
  if (!res.ok) fail(`door: submit returned HTTP ${res.status}: ${(await res.text().catch(() => "")).slice(0, 300)}`);
  return { served: checkAnswer(await res.json().catch(() => null), "cloudflare-decisions-door") };
}

async function laptopSsh(command: string): Promise<string> {
  const script = join(homedir(), "tools", "laptop-ssh.sh");
  const { stdout } = await execFileAsync(script, [command], { timeout: 120_000, maxBuffer: 4 * 1024 * 1024 });
  return stdout;
}

async function tryLaptop(payloadJson: string, refresh: boolean): Promise<LegResult> {
  const repo = process.env.DECISIONS_LAPTOP_REPO ?? "~/git/code";
  const stamp = crypto.randomUUID().slice(0, 8);
  const remoteJson = `/tmp/decisions-cli-${stamp}.json`;
  const remoteB64 = `${remoteJson}.b64`;
  try {
    const b64 = Buffer.from(payloadJson, "utf8").toString("base64");
    await laptopSsh(`rm -f ${remoteB64} ${remoteJson}`);
    // The laptop route truncates long argv: carry the payload in
    // chunks well under its limit, appended in order.
    for (let i = 0; i < b64.length; i += 2400) {
      await laptopSsh(`printf %s '${b64.slice(i, i + 2400)}' >> ${remoteB64}`);
    }
    const out = await laptopSsh(
      `base64 -d ${remoteB64} > ${remoteJson} && cd ${repo}/pm-stack/aggregator && bun run scripts/submit-decision-set.ts --payload ${remoteJson}${refresh ? " --refresh" : ""}; rc=$?; rm -f ${remoteB64} ${remoteJson}; exit $rc`,
    );
    const line = out
      .split("\n")
      .map((l) => l.trim())
      .filter((l) => l.startsWith("{"))
      .pop();
    if (!line) return { skip: "laptop submit produced no answer line" };
    return { served: checkAnswer(JSON.parse(line), "laptop-aggregator") };
  } catch {
    return { skip: "laptop route unavailable" };
  }
}

/** One raw door call: resolves the door token BY NAME and returns
 * the Response for the caller to judge — import reads the answer
 * body itself (imported / exists / merged are all answers, not
 * failures). */
async function doorFetch(path: string, method: string, body?: unknown): Promise<Response> {
  const token = await doorToken();
  if (!token) fail("door token unavailable (fleet.hosted-decisions-token)");
  return fetchDoor(`${doorBaseUrl()}${path}`, {
    method,
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    ...(body !== undefined ? { body: JSON.stringify(body) } : {}),
  }).catch(() => fail(`door unreachable at ${doorBaseUrl()}`));
}

async function doorCall(path: string, method: string, body?: unknown): Promise<unknown> {
  const res = await doorFetch(path, method, body !== undefined ? body : method === "POST" ? {} : undefined);
  if (!res.ok) fail(`door: HTTP ${res.status}: ${(await res.text().catch(() => "")).slice(0, 300)}`);
  return res.json().catch(() => null);
}

/** The per-part byte cap for a split import (see the header
 * note): comfortably under the Worker's 1,048,576-byte request
 * limit, envelope included. */
const IMPORT_PART_MAX_BYTES = 900_000;

function utf8ByteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

/** Plan the split of one import record, or null when the record
 * needs no split (its serialized import body fits the cap, or
 * it carries no items array to split by — the door judges those
 * records itself, exactly as an unparted import). When a split
 * is needed, items are packed greedily in order into the fewest
 * sequential parts whose `{record, part}` envelopes fit the
 * cap; the header (every non-items field) is repeated on each
 * part record. Packing sizes each trial envelope with an
 * over-long placeholder part descriptor, so a part that fits
 * while packing still fits with its real descriptor. A single
 * item larger than the cap cannot be packed down: it forms a
 * part of its own, oversized, and the door's own error for it
 * is what the import reports. */
function splitImportRecord(record: unknown): Record<string, unknown>[] | null {
  if (!record || typeof record !== "object" || Array.isArray(record)) return null;
  const rec = record as Record<string, unknown>;
  if (!Array.isArray(rec.items) || rec.items.length === 0) return null;
  if (utf8ByteLength(JSON.stringify(record)) <= IMPORT_PART_MAX_BYTES) return null;
  const envelopeBytes = (items: unknown[]): number =>
    utf8ByteLength(
      JSON.stringify({ record: { ...rec, items }, part: { index: 999999, of: 999999, final: true } }),
    );
  const parts: Record<string, unknown>[] = [];
  let current: unknown[] = [];
  for (const item of rec.items) {
    if (current.length > 0 && envelopeBytes([...current, item]) > IMPORT_PART_MAX_BYTES) {
      parts.push({ ...rec, items: current });
      current = [item];
    } else {
      current.push(item);
    }
  }
  if (current.length > 0) parts.push({ ...rec, items: current });
  return parts.length > 0 ? parts : null;
}

/** The import verb: read a laptop-store-shaped file and move
 * every set and draft into the door, one JSON line per record.
 * The door validates each record; this verb only carries them and
 * reports the door's verdicts. */
async function runImport(args: ParsedArgs): Promise<void> {
  let raw: unknown;
  try {
    raw = JSON.parse(await readFile(args.store!, "utf8"));
  } catch (err) {
    fail(`cannot read/parse store file: ${err instanceof Error ? err.message : err}`);
  }
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    fail("store file must be a JSON object with sets and drafts");
  }
  const storeFile = raw as Record<string, unknown>;
  const setsRaw = storeFile.sets;
  const setRecords: unknown[] = Array.isArray(setsRaw)
    ? setsRaw
    : setsRaw && typeof setsRaw === "object"
      ? Object.values(setsRaw)
      : [];
  const draftsRaw = storeFile.drafts;
  const draftEntries: [string, unknown][] =
    draftsRaw && typeof draftsRaw === "object" && !Array.isArray(draftsRaw)
      ? Object.entries(draftsRaw as Record<string, unknown>)
      : [];

  let imported = 0;
  let exists = 0;
  let merged = 0;
  let conflicts = 0;
  let errors = 0;
  for (const record of setRecords) {
    const setId =
      record && typeof record === "object" && typeof (record as { setId?: unknown }).setId === "string"
        ? (record as { setId: string }).setId
        : "(unknown)";
    const splitParts = splitImportRecord(record);
    if (args.dryRun) {
      console.log(
        JSON.stringify({ setId, result: "dry-run", ...(splitParts ? { parts: splitParts.length } : {}) }),
      );
      continue;
    }
    if (splitParts) {
      // Split import: parts go in order, final:true only on the
      // last. The record's own verdict is the aggregate of its
      // parts — a part that created the set makes the whole
      // import "imported"; appends/copies across any part make
      // it "merged"; conflicts from every part are summed.
      const partsCount = splitParts.length;
      let anyCreated = false;
      let anyAppended = false;
      let totalCopied = 0;
      let totalConflicts = 0;
      let finalResult: string | undefined;
      let partError: string | undefined;
      for (let i = 0; i < splitParts.length; i++) {
        const isFinal = i === splitParts.length - 1;
        const res = await doorFetch("/v1/decisions/import", "POST", {
          record: splitParts[i],
          part: { index: i, of: partsCount, final: isFinal },
        });
        if (res.status !== 200 && res.status !== 201) {
          partError = `HTTP ${res.status}: ${(await res.text().catch(() => "")).slice(0, 300)}`;
          break;
        }
        const answer = (await res.json().catch(() => null)) as {
          result?: string;
          created?: boolean;
          itemsAppended?: number;
          resolutionsCopied?: number;
          conflicts?: unknown[];
        } | null;
        if (!answer || typeof answer.result !== "string") {
          partError = "the door's answer carried no result";
          break;
        }
        if (answer.created) anyCreated = true;
        if ((answer.itemsAppended ?? 0) > 0) anyAppended = true;
        totalCopied += answer.resolutionsCopied ?? 0;
        totalConflicts += answer.conflicts?.length ?? 0;
        finalResult = answer.result;
      }
      if (partError !== undefined) {
        errors++;
        console.log(JSON.stringify({ setId, result: "error", error: partError, parts: partsCount }));
        continue;
      }
      conflicts += totalConflicts;
      if (totalConflicts > 0) {
        merged++;
        console.log(
          JSON.stringify({
            setId,
            result: "merged",
            resolutionsCopied: totalCopied,
            conflicts: totalConflicts,
            parts: partsCount,
          }),
        );
      } else if (anyCreated) {
        imported++;
        console.log(JSON.stringify({ setId, result: "imported", parts: partsCount }));
      } else if (anyAppended || totalCopied > 0 || finalResult === "merged") {
        merged++;
        console.log(
          JSON.stringify({
            setId,
            result: "merged",
            resolutionsCopied: totalCopied,
            conflicts: 0,
            parts: partsCount,
          }),
        );
      } else {
        exists++;
        console.log(JSON.stringify({ setId, result: "exists", parts: partsCount }));
      }
      continue;
    }
    const res = await doorFetch("/v1/decisions/import", "POST", record);
    if (res.status === 201) {
      imported++;
      console.log(JSON.stringify({ setId, result: "imported" }));
    } else if (res.status === 200) {
      const answer = (await res.json().catch(() => null)) as {
        result?: string;
        resolutionsCopied?: number;
        conflicts?: unknown[];
      } | null;
      if (answer?.result === "merged") {
        merged++;
        const setConflicts = answer.conflicts?.length ?? 0;
        conflicts += setConflicts;
        console.log(
          JSON.stringify({
            setId,
            result: "merged",
            resolutionsCopied: answer.resolutionsCopied ?? 0,
            conflicts: setConflicts,
          }),
        );
      } else if (answer?.result === "exists") {
        exists++;
        console.log(JSON.stringify({ setId, result: "exists" }));
      } else {
        errors++;
        console.log(JSON.stringify({ setId, result: "error", error: "the door's answer carried no result" }));
      }
    } else {
      errors++;
      console.log(
        JSON.stringify({
          setId,
          result: "error",
          error: `HTTP ${res.status}: ${(await res.text().catch(() => "")).slice(0, 300)}`,
        }),
      );
    }
  }
  for (const [setId, draft] of draftEntries) {
    if (args.dryRun) {
      console.log(JSON.stringify({ setId, result: "dry-run" }));
      continue;
    }
    const res = await doorFetch(`/v1/decisions/sets/${encodeURIComponent(setId)}/draft`, "PUT", draft);
    if (res.ok) {
      console.log(JSON.stringify({ setId, result: "draft-imported" }));
    } else {
      errors++;
      console.log(
        JSON.stringify({
          setId,
          result: "error",
          error: `HTTP ${res.status}: ${(await res.text().catch(() => "")).slice(0, 300)}`,
        }),
      );
    }
  }
  console.log(
    JSON.stringify({
      sets: setRecords.length,
      drafts: draftEntries.length,
      imported,
      exists,
      merged,
      conflicts,
      errors,
    }),
  );
  if (errors > 0 || conflicts > 0) process.exit(1);
}

async function main(): Promise<void> {
  const args = parseArgs(process.argv.slice(2));

  if (args.verb === "feed") {
    console.log(JSON.stringify(await doorCall("/v1/decisions/feed", "GET")));
    return;
  }
  if (args.verb === "show") {
    console.log(JSON.stringify(await doorCall(`/v1/decisions/sets/${encodeURIComponent(args.setId!)}`, "GET")));
    return;
  }
  if (args.verb === "retire") {
    console.log(JSON.stringify(await doorCall(`/v1/decisions/sets/${encodeURIComponent(args.setId!)}/retire`, "POST")));
    return;
  }
  if (args.verb === "list") {
    console.log(JSON.stringify(await doorCall("/v1/decisions/sets", "GET")));
    return;
  }
  if (args.verb === "draft") {
    console.log(
      JSON.stringify(await doorCall(`/v1/decisions/sets/${encodeURIComponent(args.setId!)}/draft`, "GET")),
    );
    return;
  }
  if (args.verb === "draft-put") {
    let draft: unknown;
    try {
      draft = JSON.parse(await readFile(args.payload!, "utf8"));
    } catch (err) {
      fail(`cannot read/parse payload: ${err instanceof Error ? err.message : err}`);
    }
    console.log(
      JSON.stringify(await doorCall(`/v1/decisions/sets/${encodeURIComponent(args.setId!)}/draft`, "PUT", draft)),
    );
    return;
  }
  if (args.verb === "import") {
    await runImport(args);
    return;
  }

  // submit: read + validate locally before any leg is touched.
  let raw: unknown;
  try {
    raw = JSON.parse(await readFile(args.payload!, "utf8"));
  } catch (err) {
    fail(`cannot read/parse payload: ${err instanceof Error ? err.message : err}`);
  }
  const prepared = withGeneratedSetId(raw);
  const envelope =
    prepared && typeof prepared === "object" && !Array.isArray(prepared) ? (prepared as Record<string, unknown>) : {};
  const candidate = envelope.decisionSet !== undefined ? envelope.decisionSet : prepared;
  const v = validateDecisionSet(candidate);
  if (!v.ok) fail(`payload invalid: ${v.error}`);
  const payloadJson = JSON.stringify({
    decisionSet: v.value,
    source: "decisions-ledger",
    ...(args.refresh ? { refresh: true } : {}),
  });

  const order: Leg[] = args.route ? [args.route] : [...LEGS];
  const attempts: string[] = [];
  for (const leg of order) {
    const result =
      leg === "aggregator"
        ? await tryAggregator(v.value, args.refresh)
        : leg === "door"
          ? await tryDoor(v.value, args.refresh)
          : await tryLaptop(payloadJson, args.refresh);
    if ("served" in result) {
      // The one place the token page URL is printed: the
      // authenticated submitter's own stdout.
      console.log(JSON.stringify(result.served));
      return;
    }
    attempts.push(`${leg}: ${result.skip}`);
  }
  fail(`no leg served the submit — ${attempts.join("; ")}`);
}

await main();
