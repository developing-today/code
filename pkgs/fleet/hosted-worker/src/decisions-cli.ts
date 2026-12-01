// TS CLI decisions verbs (#18224) — the CLI side of the decisions
// door, on the sync-cli/backfill-cli pattern. The thin CLI owns
// rendering: it takes the flags an agent workflow types, builds
// the same request documents the REST door validates
// (src/decisions-door.ts's parseSubmitBody is the one validation
// path for both shapes), and renders the door's response document
// JSON-first, exactly as the service answered it. This module is
// the verb logic plus the door client; the entrypoint
// (decisions-cli.ts at the package root) wires it to argv/stdout,
// the caller's files, and the token's vault lookup.
//
// The submit path's resolution order is the one the pending-
// questions job will use when it is wired to this client (the
// recorded follow-up on #18224): local aggregator -> Cloudflare
// door -> laptop. submitWithRouteFallback below is that order as a
// function — the first route that answers wins and names itself in
// the result; a route that refuses or cannot be reached falls
// through to the next. The door's own URL resolves from
// DECISIONS_DOOR_URL, else ~/.config/fleet/decisions-door-url;
// its token resolves by Bitwarden Secrets name only
// (fleet.hosted-decisions-token, src/decisions-door.ts) — the
// entrypoint performs that lookup, this module never sees a vault.

import { FailClosed } from "./errors.ts";
import { checkedSetId, DECISIONS_TOKEN_BWS_NAME } from "./decisions-door.ts";

export { DECISIONS_TOKEN_BWS_NAME };

/** Environment variable naming the door's base URL (wins over the
 * URL file). */
export const DECISIONS_DOOR_URL_ENV = "DECISIONS_DOOR_URL";

/** The URL file's path under the caller's home, when
 * DECISIONS_DOOR_URL is unset. */
export const DECISIONS_DOOR_URL_FILE_SUFFIX = ".config/fleet/decisions-door-url";

function usage(message: string): FailClosed {
  return new FailClosed(400, "invalid_cli", message);
}

function nonempty(value: string | null | undefined): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed === "" ? null : trimmed;
}

/** Resolve the door's base URL: DECISIONS_DOOR_URL, else the
 * caller's ~/.config/fleet/decisions-door-url file, else null
 * (the door leg of the submit chain is then unconfigured, and the
 * chain falls through to the next route). */
export function resolveDecisionsDoorUrl(sources: {
  env: (name: string) => string | null | undefined;
  readFile: (path: string) => string | null;
  home: string;
}): string | null {
  const fromEnv = nonempty(sources.env(DECISIONS_DOOR_URL_ENV));
  if (fromEnv) return fromEnv.replace(/\/+$/, "");
  const fromFile = nonempty(sources.readFile(`${sources.home.replace(/\/+$/, "")}/${DECISIONS_DOOR_URL_FILE_SUFFIX}`));
  return fromFile ? fromFile.replace(/\/+$/, "") : null;
}

export interface DecisionsSubmitArgs {
  /** The submit payload: the aggregator envelope or the bare set
   * shape, exactly as the door accepts it. */
  payload: unknown;
  refresh: boolean;
  source?: string;
}

/** Parse `decisions submit` verb arguments:
 *   --file <path> | --json <document>
 *   [--refresh] [--source <name>]
 * Exactly one payload source: a set document is data, never a
 * flag soup; an unknown flag or a missing value refuses (the
 * sync-cli idiom). The payload is parsed as JSON here so a
 * malformed document refuses before any route is consulted; the
 * door validates the shape itself. */
export function parseDecisionsSubmitArgs(
  argv: string[],
  readFile: (path: string) => string,
): DecisionsSubmitArgs {
  let payload: unknown;
  let havePayload = false;
  let refresh = false;
  let source: string | undefined;
  const takePayload = (raw: string, where: string) => {
    if (havePayload) throw usage(`decisions submit takes one payload (--file or --json), got a second at ${where}`);
    try {
      payload = JSON.parse(raw);
    } catch {
      throw usage(`decisions submit payload at ${where} is not JSON`);
    }
    havePayload = true;
  };
  for (let i = 0; i < argv.length; i++) {
    const flag = argv[i];
    switch (flag) {
      case "--file": {
        const value = argv[i + 1];
        if (value === undefined || value.startsWith("--")) throw usage("decisions submit flag --file requires a value");
        takePayload(readFile(value), "--file");
        i++;
        break;
      }
      case "--json": {
        const value = argv[i + 1];
        if (value === undefined) throw usage("decisions submit flag --json requires a value");
        takePayload(value, "--json");
        i++;
        break;
      }
      case "--refresh":
        refresh = true;
        break;
      case "--source": {
        const value = argv[i + 1];
        if (value === undefined || value.startsWith("--")) {
          throw usage("decisions submit flag --source requires a value");
        }
        source = value;
        i++;
        break;
      }
      default:
        throw usage(`unknown decisions submit flag: ${flag}`);
    }
  }
  if (!havePayload) throw usage("decisions submit requires a payload: --file <path> or --json <document>");
  return { payload, refresh, ...(source ? { source } : {}) };
}

/** Parse the `--set <setId>` argument shared by the `get` and
 * `retire` verbs. The id is checked against the door's own set-id
 * shape, so a malformed id refuses before any route is consulted. */
export function parseDecisionsSetArgs(argv: string[], verb: string): string {
  let setId: string | undefined;
  for (let i = 0; i < argv.length; i++) {
    const flag = argv[i];
    if (flag !== "--set") throw usage(`unknown decisions ${verb} flag: ${flag}`);
    const value = argv[i + 1];
    if (value === undefined || value.startsWith("--")) {
      throw usage(`decisions ${verb} flag --set requires a value`);
    }
    setId = checkedSetId(value);
    i++;
  }
  if (!setId) throw usage(`decisions ${verb} requires --set <setId>`);
  return setId;
}

/** Build the submit envelope the door (and the aggregator)
 * accept: a bare set document is wrapped, an envelope passes
 * through, and the verb's --refresh / --source flags win over the
 * document's own fields — the operator's flags are the intent. */
export function buildSubmitEnvelope(args: DecisionsSubmitArgs): Record<string, unknown> {
  const payload = args.payload;
  const isEnvelope =
    typeof payload === "object" &&
    payload !== null &&
    !Array.isArray(payload) &&
    "decisionSet" in (payload as Record<string, unknown>);
  const envelope: Record<string, unknown> = isEnvelope
    ? { ...(payload as Record<string, unknown>) }
    : { decisionSet: payload };
  if (args.refresh) envelope["refresh"] = true;
  if (args.source) envelope["source"] = args.source;
  return envelope;
}

export interface DecisionsSubmitAnswer {
  setId: string;
  pageUrl: string;
  created: boolean;
  refreshed?: boolean;
  route?: string;
}

/** The door client: one authenticated fetch per verb, the door's
 * own error documents thrown as FailClosed with the door's code —
 * the ServiceClient idiom of src/cli.ts, over the door's base URL
 * and its service token. */
export class DecisionsDoorClient {
  constructor(
    private readonly baseUrl: string,
    private readonly token: string,
    private readonly fetchFn: (req: Request) => Promise<Response>,
  ) {}

  async submit(envelope: Record<string, unknown>): Promise<DecisionsSubmitAnswer> {
    return (await this.call("POST", "/v1/decisions/sets", envelope)) as unknown as DecisionsSubmitAnswer;
  }

  async getSet(setId: string): Promise<Record<string, unknown>> {
    return this.call("GET", `/v1/decisions/sets/${encodeURIComponent(setId)}`, undefined);
  }

  async feed(): Promise<Record<string, unknown>> {
    return this.call("GET", "/v1/decisions/feed", undefined);
  }

  async retire(setId: string): Promise<Record<string, unknown>> {
    return this.call("POST", `/v1/decisions/sets/${encodeURIComponent(setId)}/retire`, {});
  }

  private async call(
    method: "GET" | "POST",
    path: string,
    body: Record<string, unknown> | undefined,
  ): Promise<Record<string, unknown>> {
    const res = await this.fetchFn(
      new Request(`${this.baseUrl}${path}`, {
        method,
        headers: {
          authorization: `Bearer ${this.token}`,
          ...(body !== undefined ? { "content-type": "application/json" } : {}),
        },
        ...(body !== undefined ? { body: JSON.stringify(body) } : {}),
      }),
    );
    const doc: unknown = await res.json().catch(() => null);
    if (!res.ok) {
      const error = (doc as { error?: string } | null)?.error ?? "decisions_door_error";
      const message = (doc as { message?: string } | null)?.message ?? `decisions door answered ${res.status}`;
      throw new FailClosed(res.status, error, message);
    }
    return doc as Record<string, unknown>;
  }
}

/** One leg of the submit chain: a named route that can accept a
 * submit envelope. */
export interface DecisionsSubmitRoute {
  name: string;
  submit: (envelope: Record<string, unknown>) => Promise<DecisionsSubmitAnswer>;
}

/** The submit resolution order — local aggregator -> Cloudflare
 * door -> laptop: the first route that answers wins, and the
 * result names it; a route that refuses or cannot be reached
 * falls through. When every route fails, the refusal names the
 * routes tried (names only — a route's error may carry a URL, and
 * URLs are not secrets, but the chain's answer stays a route
 * list, matching the doors' names-only posture). */
export async function submitWithRouteFallback(
  routes: DecisionsSubmitRoute[],
  envelope: Record<string, unknown>,
): Promise<{ route: string; answer: DecisionsSubmitAnswer }> {
  const tried: string[] = [];
  for (const route of routes) {
    tried.push(route.name);
    try {
      const answer = await route.submit(envelope);
      return { route: route.name, answer };
    } catch {
      // Fall through to the next route in the order.
    }
  }
  throw new FailClosed(
    502,
    "decisions_submit_unrouted",
    `no submit route answered; tried in order: ${tried.join(" -> ") || "(none configured)"}`,
  );
}

export interface DecisionsCliDeps {
  /** The door client for this invocation (already resolved: URL +
   * token + transport). */
  client: DecisionsDoorClient;
  /** Read a caller-named file (--file). */
  readFile: (path: string) => string;
}

export interface DecisionsCliOutcome {
  exitCode: number;
  stdout: string;
  stderr: string;
}

function renderJson(doc: unknown): string {
  return `${JSON.stringify(doc, null, 2)}\n`;
}

const DECISIONS_USAGE = [
  "usage: fleet-hosted-decisions <verb> ...",
  "  submit --file <path> | --json <document> [--refresh] [--source <name>]",
  "  get --set <setId>",
  "  feed",
  "  retire --set <setId>",
  "the full command line is declared in src/decisions-cli.ts (#3352)",
].join("\n");

/** Run one decisions invocation. Refusals render as the package's
 * error document ({error, message}) on stderr with a non-zero
 * exit; results render JSON-first on stdout (design §3.2). */
export async function runDecisionsCli(argv: string[], deps: DecisionsCliDeps): Promise<DecisionsCliOutcome> {
  try {
    const [verb, ...rest] = argv;
    switch (verb) {
      case "submit": {
        const args = parseDecisionsSubmitArgs(rest, deps.readFile);
        const answer = await deps.client.submit(buildSubmitEnvelope(args));
        return { exitCode: 0, stdout: renderJson(answer), stderr: "" };
      }
      case "get": {
        const doc = await deps.client.getSet(parseDecisionsSetArgs(rest, "get"));
        return { exitCode: 0, stdout: renderJson(doc), stderr: "" };
      }
      case "feed": {
        if (rest.length > 0) throw usage(`decisions feed takes no arguments, got: ${rest.join(" ")}`);
        const doc = await deps.client.feed();
        return { exitCode: 0, stdout: renderJson(doc), stderr: "" };
      }
      case "retire": {
        const doc = await deps.client.retire(parseDecisionsSetArgs(rest, "retire"));
        return { exitCode: 0, stdout: renderJson(doc), stderr: "" };
      }
      case undefined:
        throw usage(DECISIONS_USAGE);
      default:
        throw usage(`unknown decisions verb: ${verb}\n${DECISIONS_USAGE}`);
    }
  } catch (e) {
    if (e instanceof FailClosed) {
      return { exitCode: 1, stdout: "", stderr: renderJson({ error: e.code, message: e.message }) };
    }
    throw e;
  }
}
