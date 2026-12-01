#!/usr/bin/env node
// fleet-hosted decisions CLI entrypoint (#18224) — wires
// src/decisions-cli.ts's verbs to a real caller's machine: global
// fetch as the transport, the process environment, and the
// caller-local stores the issue names:
//   DECISIONS_DOOR_URL   the door's base URL (wins over the file)
//   ~/.config/fleet/decisions-door-url
//                        the door's base URL, when the env is unset
//   DECISIONS_DOOR_TOKEN the door's service token (wins over the
//                        vault lookup; a caller-local convenience)
//   the token otherwise resolves by Bitwarden Secrets NAME —
//   fleet.hosted-decisions-token — through the `bws` CLI, the
//   fleet's secrets-by-name route; the value is never logged,
//   printed, or written anywhere by this entrypoint.
// Run: node --experimental-transform-types decisions-cli.ts <verb> ...

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { requireHome } from "./src/home.ts";
import {
  DecisionsDoorClient,
  resolveDecisionsDoorUrl,
  runDecisionsCli,
} from "./src/decisions-cli.ts";
import { DECISIONS_TOKEN_BWS_NAME } from "./src/decisions-door.ts";

/** Resolve the door token by Bitwarden Secrets name: list the
 * vault's entries (names + ids only cross this process boundary
 * in the listing), then fetch the one entry's value. Any failure
 * — no bws, no entry, a locked vault — resolves to null and the
 * caller reports the door leg unconfigured; secrets by name only,
 * everywhere. */
function tokenFromVault(name: string): string | null {
  try {
    const listed = JSON.parse(
      execFileSync("bws", ["secret", "list"], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }),
    ) as { id?: string; key?: string; name?: string }[];
    const entry = listed.find((e) => (e.key ?? e.name) === name);
    if (!entry?.id) return null;
    const got = JSON.parse(
      execFileSync("bws", ["secret", "get", entry.id], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }),
    ) as { value?: string };
    const value = typeof got.value === "string" ? got.value.trim() : "";
    return value === "" ? null : value;
  } catch {
    return null;
  }
}

const env = process.env;
const home = requireHome("DECISIONS_DOOR_URL", env);

const doorUrl = resolveDecisionsDoorUrl({
  env: (name) => env[name],
  readFile: (path) => (existsSync(path) ? readFileSync(path, "utf8") : null),
  home,
});

const token = (env["DECISIONS_DOOR_TOKEN"]?.trim() || null) ?? tokenFromVault(DECISIONS_TOKEN_BWS_NAME);

if (!doorUrl || !token) {
  const missing = [
    ...(!doorUrl ? [`door URL (${"DECISIONS_DOOR_URL"} or ~/.config/fleet/decisions-door-url)`] : []),
    ...(!token ? [`door token (Bitwarden Secrets name ${DECISIONS_TOKEN_BWS_NAME})`] : []),
  ];
  process.stderr.write(
    `${JSON.stringify({ error: "decisions_client_unconfigured", message: `missing: ${missing.join("; ")}` }, null, 2)}\n`,
  );
  process.exit(1);
}

const client = new DecisionsDoorClient(doorUrl, token, (req) => fetch(req));
const outcome = await runDecisionsCli(process.argv.slice(2), {
  client,
  readFile: (path) => readFileSync(path, "utf8"),
});
if (outcome.stdout) process.stdout.write(outcome.stdout);
if (outcome.stderr) process.stderr.write(outcome.stderr);
process.exit(outcome.exitCode);
