#!/usr/bin/env bun
// Seat client for the hosted conductor door (#16851).
//
// Argument contract (operator-script contract, #3352): the whole
// command line is declared here and parsed strictly before any
// network or file step; anything unaccounted for is a usage error
// (exit 2).
//
//   conductor.ts driver
//   conductor.ts cycles [--limit <n>]
//   conductor.ts claim <driver> [--cadence-minutes <n>]
//   conductor.ts release <driver>
//   conductor.ts record-cycle <cycle.json>
//   conductor.ts identity
//
// Resolution order is hosted-first: every command talks to the
// fleet-conductor-hosted Worker (CONDUCTOR_URL overrides the base
// URL; default https://fleet-conductor-hosted.developing-today.workers.dev).
// The caller token comes from FLEET_CONDUCTOR_TOKEN or the 0600 file
// ~/.config/fleet/conductor-door-token (the token's plaintext lives
// in Bitwarden Secrets by the name fleet.conductor-hosted-token;
// only its SHA-256 is configured on the Worker).
//
// Laptop fallback (reads only): when the hosted door cannot be
// reached at all, `driver` and `cycles` fall back to the laptop
// conductor's own record — the tail of its conductor log, read over
// the standing laptop route — and label the output as the fallback
// it is. Writes have no laptop fallback: the laptop programme
// predates the lease rule, and it adopts claim-through-this-door
// when its scheduler is restored (#15123 family). A failed write
// exits non-zero naming the door failure; nothing is queued locally.
import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { resolveConductorClaimIdentity } from "./claim-identity.ts";

const DEFAULT_URL = "https://fleet-conductor-hosted.developing-today.workers.dev";
const LAPTOP_LOG = "~/hatch-personal/workspace/goals/keep-the-four-repos-healthy/hidden_files/conductor-log.md";

function usage(): never {
  console.error(
    "usage: conductor.ts driver | cycles [--limit <n>] | claim <driver> [--cadence-minutes <n>] | release <driver> | record-cycle <cycle.json> | identity",
  );
  process.exit(2);
}

function token(): string {
  const env = process.env.FLEET_CONDUCTOR_TOKEN;
  if (env && env.trim() !== "") return env.trim();
  try {
    return readFileSync(join(homedir(), ".config", "fleet", "conductor-door-token"), "utf8").trim();
  } catch {
    console.error("no conductor door token: set FLEET_CONDUCTOR_TOKEN or install ~/.config/fleet/conductor-door-token");
    process.exit(2);
  }
}

async function door(path: string, init: RequestInit = {}): Promise<{ status: number; body: unknown }> {
  const base = (process.env.CONDUCTOR_URL ?? DEFAULT_URL).replace(/\/+$/, "");
  const res = await fetch(`${base}${path}`, {
    ...init,
    headers: { Authorization: `Bearer ${token()}`, "content-type": "application/json", ...(init.headers ?? {}) },
  });
  const text = await res.text();
  try {
    return { status: res.status, body: JSON.parse(text) as unknown };
  } catch {
    return { status: res.status, body: { raw: text.slice(0, 500) } };
  }
}

async function laptopFallback(what: string): Promise<never> {
  console.error(`hosted conductor door unreachable; falling back to the laptop conductor log (${what})`);
  const { spawnSync } = await import("node:child_process");
  const r = spawnSync(join(homedir(), "tools", "laptop-ssh.sh"), [`tail -n 40 ${LAPTOP_LOG}`], {
    encoding: "utf8",
    timeout: 60_000,
  });
  if (r.status === 0 && r.stdout) {
    console.log(r.stdout);
  } else {
    console.error("laptop fallback also failed: the laptop conductor log could not be read");
  }
  process.exit(1);
}

async function main(): Promise<void> {
  const [cmd, ...rest] = process.argv.slice(2);
  if (cmd === "identity") {
    if (rest.length !== 0) usage();
    try {
      const identity = resolveConductorClaimIdentity(process.env.OPENCODE_SESSION_ID);
      console.log(JSON.stringify(identity, null, 2));
      return;
    } catch (e) {
      console.error(`conductor identity failed: ${String((e as Error)?.message ?? e)}`);
      process.exit(2);
    }
  }
  const isRead = cmd === "driver" || cmd === "cycles";
  try {
    if (cmd === "driver") {
      if (rest.length !== 0) usage();
      const r = await door("/driver");
      console.log(JSON.stringify(r.body, null, 2));
      process.exit(r.status === 200 ? 0 : 1);
    }
    if (cmd === "cycles") {
      let limit = "20";
      if (rest.length === 2 && rest[0] === "--limit" && /^\d+$/.test(rest[1])) limit = rest[1];
      else if (rest.length !== 0) usage();
      const r = await door(`/cycles?limit=${limit}`);
      console.log(JSON.stringify(r.body, null, 2));
      process.exit(r.status === 200 ? 0 : 1);
    }
    if (cmd === "claim" || cmd === "release") {
      const driver = rest[0];
      if (!driver || !/^[a-z0-9][a-z0-9-]{0,63}$/.test(driver)) usage();
      const body: Record<string, unknown> = { driver };
      if (cmd === "claim") {
        if (rest.length === 3 && rest[1] === "--cadence-minutes" && /^\d+$/.test(rest[2])) {
          body.cadence_minutes = Number(rest[2]);
        } else if (rest.length !== 1) usage();
      } else if (rest.length !== 1) usage();
      const r = await door(`/driver/${cmd}`, { method: "POST", body: JSON.stringify(body) });
      console.log(JSON.stringify(r.body, null, 2));
      process.exit(r.status === 200 ? 0 : 1);
    }
    if (cmd === "record-cycle") {
      if (rest.length !== 1) usage();
      const payload = JSON.parse(readFileSync(rest[0], "utf8")) as unknown;
      const r = await door("/cycles", { method: "POST", body: JSON.stringify(payload) });
      console.log(JSON.stringify(r.body, null, 2));
      process.exit(r.status === 201 ? 0 : 1);
    }
    usage();
  } catch (e) {
    if (isRead) await laptopFallback(cmd);
    console.error(`conductor door request failed: ${String((e as Error)?.message ?? e)}`);
    process.exit(1);
  }
}

await main();
