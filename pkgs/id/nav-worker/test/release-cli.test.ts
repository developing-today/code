import { execFileSync } from "node:child_process";
import { fileURLToPath, URL } from "node:url";
import { expect, test } from "vitest";

const cf = fileURLToPath(new URL("../node_modules/.bin/cf", import.meta.url));

// Oracle: id-nav-auto-release.yml and cf-worker-version-release.sh.
// Inspect the installed command parser without contacting a Cloudflare account.
const commands = [
  ["workers versions get", ["worker"]],
  ["workers versions create", ["worker", "tag", "message", "secrets-file"]],
  ["workers deployments list", ["worker"]],
  ["workers deployments create", ["worker", "strategy", "versions"]],
  ["deploy", ["secrets-file", "message"]],
  ["r2 buckets list", []],
  ["r2 buckets create", ["name"]],
] as const;

for (const [command, flags] of commands) {
  test(`cf supports release command ${command}`, () => {
    const help = execFileSync(cf, [...command.split(" "), "--help"], {
      encoding: "utf8",
      timeout: 30_000,
      env: { ...process.env, NO_COLOR: "1" },
    });
    expect(help).toContain(`cf ${command}`);
    for (const flag of flags) {
      expect(help).toMatch(new RegExp(`^\\s+--${flag}(?=[,\\s])`, "m"));
    }
  }, 35_000);
}
