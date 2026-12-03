#!/usr/bin/env bun
// Usage: send-notify.ts --event-id ID --class CLASS --title TITLE --body BODY [--object-ref REF] [--url URL] [--relay-url URL]
// Strict arguments before I/O. Raises one producer event at the
// pm-notify hosted door (POST /notify, #14950 — Drew's 2026-12-01
// laptop-independence order): the relay's Durable Object delivers
// the event to the mirrored subscription set at the point of
// detection, with no laptop in the path. The eventId is the
// dedupe key — a retry with the same id never double-sends, so
// producers should derive it from the event they are raising
// (e.g. `decisions:<setId>`), not mint a fresh one per attempt.
//
// --event-id:   producer-stable id, at most 160 chars (required).
// --class:      one of the preference classes (NOTIFY_CLASS_IDS in
//               src/relay.ts; the legacy `needs-drew` is accepted
//               and normalized) (required).
// --title:      notification title, at most 200 chars (required).
// --body:       notification body, at most 2000 chars (required).
// --object-ref: the item the event is about (default notify:<id>).
// --url:        landing — an https URL or a path beginning with /.
// --relay-url:  the relay origin (default: PM_NOTIFY_URL env, else
//               https://pm-notify.developing-today.workers.dev).
//
// The shared secret is resolved by name only
// (`pm-aggregator.notify-relay-shared-secret`): PM_NOTIFY_SECRET
// when the host provides it, else `fleet secrets get`. The value
// is never printed. Output is the relay's JSON outcome:
// outcome "sent" (delivered), "held" (queued — no deliverable
// target yet; it flushes when one appears), or "duplicate".
// Exit codes: 0 raised (any outcome), 1 transport/relay failure,
// 2 usage error.
import { NOTIFY_CLASS_ALIASES, NOTIFY_CLASS_IDS } from "../src/relay.ts";

const USAGE =
  "Usage: send-notify.ts --event-id ID --class CLASS --title TITLE --body BODY [--object-ref REF] [--url URL] [--relay-url URL]";
const usageError = (): never => {
  console.error(USAGE);
  process.exit(2);
};

const raw = process.argv.slice(2);
const args: Record<string, string> = {};
const VALUE_FLAGS = new Set(["--event-id", "--class", "--title", "--body", "--object-ref", "--url", "--relay-url"]);
for (let i = 0; i < raw.length; i++) {
  const arg = raw[i] as string;
  if (!VALUE_FLAGS.has(arg)) usageError();
  const value = raw[++i];
  if (!value || value.startsWith("--")) usageError();
  const key = arg.slice(2);
  if (args[key] !== undefined) usageError();
  args[key] = value;
}

const eventId = args["event-id"];
const cls = args["class"] ? (NOTIFY_CLASS_ALIASES[args["class"]] ?? args["class"]) : undefined;
const title = args["title"];
const body = args["body"];
if (!eventId || eventId.length > 160) usageError();
if (!cls || !NOTIFY_CLASS_IDS.includes(cls)) usageError();
if (!title || title.length > 200) usageError();
if (!body || body.length > 2000) usageError();
if (args["object-ref"] !== undefined && args["object-ref"].length > 512) usageError();
if (args["url"] !== undefined && args["url"].length > 1024) usageError();

const relayUrl = (
  args["relay-url"] ??
  process.env.PM_NOTIFY_URL ??
  "https://pm-notify.developing-today.workers.dev"
).replace(/\/+$/, "");
if (!/^https:\/\/[^/@\s]+$/.test(relayUrl)) usageError();

const resolveSecret = async (): Promise<string | null> => {
  const fromEnv = process.env.PM_NOTIFY_SECRET?.trim();
  if (fromEnv) return fromEnv;
  const proc = Bun.spawnSync(["fleet", "secrets", "get", "pm-aggregator.notify-relay-shared-secret"], {
    stdout: "pipe",
    stderr: "pipe",
  });
  if (proc.exitCode !== 0) return null;
  const value = new TextDecoder().decode(proc.stdout).trim();
  return value.length > 0 ? value : null;
};

const secret = await resolveSecret();
if (!secret) {
  console.error("send-notify: relay shared secret unresolved by name (pm-aggregator.notify-relay-shared-secret)");
  process.exit(1);
}

const payload: Record<string, string> = { eventId, class: cls, title, body };
if (args["object-ref"] !== undefined) payload.objectRef = args["object-ref"];
if (args["url"] !== undefined) payload.url = args["url"];

let response: Response;
try {
  response = await fetch(`${relayUrl}/notify`, {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${secret}` },
    body: JSON.stringify(payload),
    signal: AbortSignal.timeout(30_000),
  });
} catch (err) {
  console.error(`send-notify: relay unreachable: ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
}
const text = await response.text();
console.log(text);
if (!response.ok) process.exit(1);
