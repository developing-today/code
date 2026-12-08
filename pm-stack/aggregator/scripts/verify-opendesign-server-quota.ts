#!/usr/bin/env bun
// Argument contract: --expected-active-credential ID (required), --help only.
// Both --option=value and --option value are accepted; unknown, duplicate,
// positional, empty, and flag-like values fail with exit 2 BEFORE any IO.
// Env (same discovery as gather-quota): OPENCODE_AUTH_FILE, OPENCODE_URL, HOME.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { verifyOpenDesignServer } from "../src/opendesign-server-verification.ts";

export function parseVerifierArgs(args: string[]): { help: true } | { expectedActiveCredential: string } {
  let expectedActiveCredential: string | undefined;
  let help = false;
  for (let i = 0; i < args.length; i++) {
    const arg = args[i]!;
    if (arg === "--help") {
      if (help) throw new Error("duplicate help");
      help = true;
      continue;
    }
    if (arg !== "--expected-active-credential" && !arg.startsWith("--expected-active-credential=")) {
      const flag = arg.split("=")[0]!;
      throw new Error(
        /^--[a-z-]{1,60}$/.test(flag) ? `unknown flag ${flag}` : `unexpected argument at position ${i + 1}`,
      );
    }
    if (expectedActiveCredential !== undefined) throw new Error("duplicate --expected-active-credential");
    const value = arg.includes("=") ? arg.slice(arg.indexOf("=") + 1) : args[++i];
    if (!value || !/^cred_[A-Za-z0-9_-]+$/.test(value))
      throw new Error("invalid value for --expected-active-credential");
    expectedActiveCredential = value;
  }
  if (help && args.length === 1) return { help: true };
  if (help || !expectedActiveCredential) throw new Error("required option");
  return { expectedActiveCredential };
}

export async function runVerifier(
  args: string[],
  deps: {
    readAuth?: (path: string) => Promise<string>;
    output?: (text: string) => void;
    env?: Record<string, string | undefined>;
    fetchImpl?: typeof fetch;
  } = {},
): Promise<number> {
  const output = deps.output ?? console.log;
  let parsed: ReturnType<typeof parseVerifierArgs>;
  try {
    parsed = parseVerifierArgs(args);
  } catch (error) {
    output(
      `FAIL arguments: ${error instanceof Error ? error.message : "invalid arguments"}; use --expected-active-credential ID or --help`,
    );
    return 2;
  }
  if ("help" in parsed) {
    output(
      "Usage: bun run scripts/verify-opendesign-server-quota.ts --expected-active-credential ID\nRead-only GET verification; no deployment, binding, activation, renewal, or gatherer tick.",
    );
    return 0;
  }
  const env = deps.env ?? process.env;
  try {
    const baseUrl = env.OPENCODE_URL ?? "http://127.0.0.1:13420";
    const url = new URL(baseUrl);
    if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.search || url.hash)
      throw Error("config");
    if (!env.OPENCODE_AUTH_FILE && !env.HOME) throw Error("config");
    const path = env.OPENCODE_AUTH_FILE ?? join(env.HOME!, ".local/state/opencode/service-prod.json");
    const auth = JSON.parse(await (deps.readAuth ?? ((p: string) => readFile(p, "utf8")))(path));
    if (!auth || typeof auth.password !== "string" || !auth.password) throw Error("config");
    const result = await verifyOpenDesignServer({
      baseUrl,
      expectedActiveCredential: parsed.expectedActiveCredential,
      auth: {
        username: typeof auth.username === "string" && auth.username ? auth.username : "opencode",
        password: auth.password,
      },
      fetchImpl: deps.fetchImpl,
    });
    output(`${result.ok ? "PASS" : "FAIL"} ${result.guard}`);
    return result.ok ? 0 : 1;
  } catch {
    output("FAIL configuration");
    return 1;
  }
}
if (import.meta.main) process.exitCode = await runVerifier(process.argv.slice(2));
