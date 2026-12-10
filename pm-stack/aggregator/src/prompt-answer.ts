// Writes a worker's answer back onto a stored prompt (#10032 S1, design
// #9539 §3.5). A `kind: prompt` fleet task names its answer route in
// `payload.prompt.answer` (PATCH /api/prompt/:id, see prompt-queue.ts); the
// lane that claimed the task runs the prompt and then calls this, so the
// submission leaves `queued` as `answered` with the answer text or `failed`
// with the reason. That PATCH is also what fires the completion push and
// releases a sync-block waiter, so it is the one way an answer lands.
//
// Pure apart from the injected fetch: argument parsing and the request are
// built here and tested without a network.

/** The aggregator's own loopback listener, as the stack sentinel probes it. */
export const DEFAULT_AGGREGATOR_BASE = "http://127.0.0.1:4870";

export type PromptOutcome = { kind: "answered"; answer: string } | { kind: "failed"; error: string };

export type PromptAnswerArgs = {
  id: string;
  base: string;
  /** Exactly one of the three outcome sources. */
  answer?: string;
  answerFile?: string;
  error?: string;
};

export type ParseResult = { ok: true; value: PromptAnswerArgs } | { ok: false; error: string };

export const PROMPT_ANSWER_USAGE =
  "usage: prompt-answer.ts <prompt-id> (--answer <text> | --answer-file <path> | --error <text>) [--base <url>]";

const FLAGS = ["--answer", "--answer-file", "--error", "--base"] as const;
type Flag = (typeof FLAGS)[number];

/** Strict parse: one positional prompt id, one outcome flag, no repeats. */
export function parsePromptAnswerArgs(argv: readonly string[]): ParseResult {
  let id: string | undefined;
  const values = new Map<Flag, string>();
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i] as string;
    if (!arg.startsWith("--")) {
      if (id !== undefined) return { ok: false, error: `unexpected argument ${JSON.stringify(arg)}` };
      id = arg;
      continue;
    }
    if (!FLAGS.includes(arg as Flag)) return { ok: false, error: `unknown flag ${JSON.stringify(arg)}` };
    const flag = arg as Flag;
    if (values.has(flag)) return { ok: false, error: `duplicate ${flag}` };
    const value = argv[++i];
    // An empty value is refused so a blank answer is never recorded as a
    // success. Answer and error text may start with "--"; paths and URLs may not.
    if (value === undefined || value === "" || (flag !== "--answer" && flag !== "--error" && value.startsWith("--"))) {
      return { ok: false, error: `${flag} requires a value` };
    }
    values.set(flag, value);
  }
  if (id === undefined || id.trim() === "") return { ok: false, error: "missing prompt id" };
  const outcomes = (["--answer", "--answer-file", "--error"] as const).filter((f) => values.has(f));
  if (outcomes.length !== 1) {
    return { ok: false, error: "give exactly one of --answer, --answer-file or --error" };
  }
  const base = values.get("--base") ?? DEFAULT_AGGREGATOR_BASE;
  let parsed: URL;
  try {
    parsed = new URL(base);
  } catch {
    return { ok: false, error: `--base is not a URL: ${JSON.stringify(base)}` };
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return { ok: false, error: "--base must be an http or https URL" };
  }
  return {
    ok: true,
    value: {
      id,
      base,
      answer: values.get("--answer"),
      answerFile: values.get("--answer-file"),
      error: values.get("--error"),
    },
  };
}

/** The PATCH a worker sends for one outcome. */
export function promptAnswerRequest(
  base: string,
  id: string,
  outcome: PromptOutcome,
): { url: string; init: { method: "PATCH"; headers: Record<string, string>; body: string } } {
  const url = new URL(`/api/prompt/${encodeURIComponent(id)}`, base).toString();
  const body =
    outcome.kind === "answered"
      ? { status: "answered", answer: outcome.answer }
      : { status: "failed", error: outcome.error };
  return {
    url,
    init: { method: "PATCH", headers: { "content-type": "application/json" }, body: JSON.stringify(body) },
  };
}

export type FetchLike = (
  url: string,
  init: { method: string; headers: Record<string, string>; body: string },
) => Promise<{
  status: number;
  text(): Promise<string>;
}>;

export type SendResult = { ok: true; status: string } | { ok: false; error: string };

/** Sends the PATCH and checks the aggregator recorded the outcome asked for. */
export async function sendPromptAnswer(
  fetchFn: FetchLike,
  base: string,
  id: string,
  outcome: PromptOutcome,
): Promise<SendResult> {
  const { url, init } = promptAnswerRequest(base, id, outcome);
  let res: Awaited<ReturnType<FetchLike>>;
  try {
    res = await fetchFn(url, init);
  } catch (err) {
    return { ok: false, error: `request failed: ${err instanceof Error ? err.message : String(err)}` };
  }
  const text = await res.text().catch(() => "");
  if (res.status === 404) return { ok: false, error: `prompt ${id} not found` };
  if (res.status < 200 || res.status >= 300) {
    return { ok: false, error: `aggregator answered HTTP ${res.status}: ${text.slice(0, 200)}` };
  }
  let status: unknown;
  try {
    status = (JSON.parse(text) as { prompt?: { status?: unknown } }).prompt?.status;
  } catch {
    return { ok: false, error: "aggregator reply was not JSON" };
  }
  if (status !== outcome.kind) {
    return { ok: false, error: `prompt ${id} reads ${JSON.stringify(status)} after the update, not ${outcome.kind}` };
  }
  return { ok: true, status: outcome.kind };
}
