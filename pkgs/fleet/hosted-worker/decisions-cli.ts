#!/usr/bin/env node
// Decisions client (#18224): the seat-side submit/read client for
// Decision Sets v2 (#9335), with the laptop-free Cloudflare
// decisions door as its middle route.
//
// Command line (the whole contract — anything else is a usage
// error, exit 2, before any file, network or subprocess work;
// #3352):
//   decisions-cli.ts submit --payload <path> [--refresh] [--route <leg>]
//   decisions-cli.ts feed
//   decisions-cli.ts show <setId>
//   decisions-cli.ts retire <setId>
// <leg> is aggregator | door | laptop; without it, submit tries
// the legs in resolution order and uses the first that serves:
//
//   1. aggregator — the laptop PM aggregator's submit API
//      (POST /api/decision-sets), exactly as
//      pm-stack/aggregator/scripts/submit-decision-set.ts calls
//      it. Base URL: ALERTS_INTAKE_URL (default
//      http://127.0.0.1:4870 — the aggregator itself, on a seat
//      where it runs). Intake token resolved BY NAME from the
//      vaults: `pm-aggregator.alerts-intake-token`.
//   2. door — this package's decisions door on the fleet-hosted
//      Worker (POST /v1/decisions/sets). Base URL:
//      DECISIONS_DOOR_URL, else ~/.config/fleet/decisions-door-url,
//      else https://fleet-hosted.developing-today.workers.dev.
//      Door token resolved BY NAME: `fleet.hosted-decisions-token`
//      (DECISIONS_DOOR_TOKEN wins when set).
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
// feed / show / retire are door-only: the read-back the ledger
// pipeline consumes exists only at the door (the aggregator's copy
// is its laptop store and its fleet-feed publisher).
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
const LEGS: readonly Leg[] = ["aggregator", "door", "laptop"];

interface ParsedArgs {
  verb: string;
  payload?: string;
  refresh: boolean;
  route?: Leg;
  setId?: string;
}

/** Strict parse of the declared command line (#3352): every token
 * must be accounted for by the contract above. */
function parseArgs(argv: string[]): ParsedArgs {
  const [verb, ...rest] = argv;
  if (verb !== "submit" && verb !== "feed" && verb !== "show" && verb !== "retire") {
    usageError(verb === undefined ? "a verb is required" : `unknown verb ${JSON.stringify(verb)}`);
  }
  if (verb === "feed") {
    if (rest.length) usageError("feed takes no arguments");
    return { verb, refresh: false };
  }
  if (verb === "show" || verb === "retire") {
    if (rest.length !== 1 || rest[0]!.startsWith("--")) usageError(`${verb} takes exactly one <setId>`);
    return { verb, refresh: false, setId: rest[0] };
  }
  // submit
  const parsed: ParsedArgs = { verb, refresh: false };
  const seen = new Set<string>();
  for (let i = 0; i < rest.length; i++) {
    const token = rest[i] as string;
    if (token === "--payload" || token === "--route") {
      if (seen.has(token)) usageError(`duplicate ${token}`);
      seen.add(token);
      const value = rest[++i];
      if (value === undefined || value === "" || value.startsWith("--")) {
        usageError(`${token} requires a value that is not a flag`);
      }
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
    res = await fetch(`${base}/v1/decisions/sets`, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify({ decisionSet: set, source: "decisions-ledger", ...(refresh ? { refresh: true } : {}) }),
      signal: AbortSignal.timeout(30_000),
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

async function doorCall(path: string, method: string): Promise<unknown> {
  const token = await doorToken();
  if (!token) fail("door token unavailable (fleet.hosted-decisions-token)");
  const res = await fetch(`${doorBaseUrl()}${path}`, {
    method,
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    ...(method === "POST" ? { body: "{}" } : {}),
    signal: AbortSignal.timeout(30_000),
  }).catch(() => fail(`door unreachable at ${doorBaseUrl()}`));
  if (!res.ok) fail(`door: HTTP ${res.status}: ${(await res.text().catch(() => "")).slice(0, 300)}`);
  return res.json().catch(() => null);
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
