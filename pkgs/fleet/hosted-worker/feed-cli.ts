#!/usr/bin/env node
// Feed client (#18229): the seat-side read/publish client for
// the fleet feed's hosted read path — the feed door on the
// fleet-hosted Worker (src/feed-door.ts).
//
// Command line (the whole contract — anything else is a usage
// error, exit 2, before any file, network or subprocess work;
// #3352):
//   feed-cli.ts get                 the stored projection with
//                                   its freshness envelope
//   feed-cli.ts health              the health equivalent:
//                                   state ok | stale | absent
//   feed-cli.ts publish <path>      publish one projection file
//                                   (the collector's write side;
//                                   used by hand for probes —
//                                   the collector publishes
//                                   through src/feed-publisher.ts
//                                   in pm-stack/aggregator)
//
// Door base URL: FEED_DOOR_URL, else
// ~/.config/fleet/feed-door-url, else
// https://fleet-hosted.developing-today.workers.dev.
// Door token resolved BY NAME: `fleet.hosted-feed-token`
// (FEED_DOOR_TOKEN wins when set), through `fleet secrets get`
// (the seat's broker-first fetch route). The value is used only
// as an Authorization header and never printed.
//
// The resolution order consumers are wired to (follow-up on
// #18229): this door first, the laptop feed file as fallback —
// a door answer of found:false or state "absent" is the signal
// to fall through, exactly like the other doors' chains.
//
// Run: node --experimental-transform-types feed-cli.ts <verb> ...

import { execFile } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { parseFeedPublish } from "./src/feed-door.ts";

const execFileAsync = promisify(execFile);

const USAGE = [
  "usage:",
  "  feed-cli.ts get",
  "  feed-cli.ts health",
  "  feed-cli.ts publish <path>",
].join("\n");

function usageError(message: string): never {
  console.error(`feed-cli: ${message}; ${USAGE}`);
  process.exit(2);
}

/** Resolve a secret BY NAME through the seat's fetch route. The
 * value is returned for immediate use as a credential and never
 * printed; an unresolvable name is null, not an error. (The
 * decisions-cli.ts secretByName idiom.) */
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
  const env = process.env.FEED_DOOR_URL;
  if (env) return env.replace(/\/+$/, "");
  const file = join(homedir(), ".config", "fleet", "feed-door-url");
  if (existsSync(file)) {
    const value = readFileSync(file, "utf8").trim();
    if (value) return value.replace(/\/+$/, "");
  }
  return "https://fleet-hosted.developing-today.workers.dev";
}

async function doorToken(): Promise<string> {
  const fromEnv = process.env.FEED_DOOR_TOKEN;
  if (fromEnv) return fromEnv;
  const token = await secretByName("fleet.hosted-feed-token");
  if (!token) {
    console.error("feed-cli: could not resolve the door token by name (fleet.hosted-feed-token)");
    process.exit(1);
  }
  return token;
}

async function doorFetch(path: string, init?: RequestInit): Promise<unknown> {
  const token = await doorToken();
  const res = await fetch(`${doorBaseUrl()}${path}`, {
    ...init,
    headers: { authorization: `Bearer ${token}`, ...(init?.headers ?? {}) },
    signal: AbortSignal.timeout(30_000),
  });
  const body: unknown = await res.json().catch(() => null);
  if (!res.ok) {
    console.error(`feed-cli: door answered HTTP ${res.status}: ${JSON.stringify(body)}`);
    process.exit(1);
  }
  return body;
}

const [verb, ...rest] = process.argv.slice(2);

if (verb === "get" && rest.length === 0) {
  console.log(JSON.stringify(await doorFetch("/v1/feed"), null, 2));
} else if (verb === "health" && rest.length === 0) {
  console.log(JSON.stringify(await doorFetch("/v1/feed/health"), null, 2));
} else if (verb === "publish" && rest.length === 1) {
  const raw = await readFile(rest[0], "utf8");
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    usageError(`publish payload ${rest[0]} is not valid JSON`);
  }
  // Validate locally first, against the same validator the door
  // runs, so a malformed projection never reaches the wire.
  parseFeedPublish(parsed);
  const body = await doorFetch("/v1/feed/publish", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(parsed),
  });
  console.log(JSON.stringify(body, null, 2));
} else {
  usageError(verb ? `unknown or malformed command starting ${JSON.stringify(verb)}` : "no command given");
}
