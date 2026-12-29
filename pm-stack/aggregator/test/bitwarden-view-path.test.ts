// No-side-effect probes for collect-bitwarden-counts.ts's HOME-derived default.
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { afterEach, describe, expect, test } from "bun:test";
import { resolveBitwardenViewPath } from "../src/bitwarden-view-path.ts";
import { defaultQuotaViewPath } from "../src/default-paths.ts";

const SCRIPT = join(import.meta.dir, "../scripts/collect-bitwarden-counts.ts");
const VIEW = `### Bitwarden\n- **Plan / price / allowance:** Secrets Manager.\n- **Usage / dates:** Count not recorded yet.\n- **PAYG estimate:** not applicable.\n- **Last checked:** tracker.\n`;
const tempDirs: string[] = [];

afterEach(() => {
  for (const path of tempDirs.splice(0)) rmSync(path, { recursive: true, force: true });
});

function tempDir(): string {
  const path = mkdtempSync(join(tmpdir(), "bitwarden-home-probe-"));
  tempDirs.push(path);
  return path;
}

function run(args: string[], env: Record<string, string | undefined>) {
  return spawnSync("bun", ["run", SCRIPT, "--date", "2026-12-14", ...args], {
    encoding: "utf8",
    env: { PATH: process.env.PATH, ...env },
  });
}

describe("Bitwarden collector view path HOME contract (#25525)", () => {
  test("HOME unset or empty fails before bws or any view write", () => {
    for (const [label, home] of [
      ["unset", undefined],
      ["empty", ""],
    ] as const) {
      const dir = tempDir();
      const calls = join(dir, "bws-called");
      const bws = join(dir, "bws");
      writeFileSync(bws, `#!/bin/sh\nprintf called >> '${calls}'\nprintf '[]\\n'\n`);
      chmodSync(bws, 0o755);
      const view = join(dir, "quota-view.md");
      const env: Record<string, string | undefined> = { BWS_BIN: bws };
      if (home !== undefined) env.HOME = home;

      const result = run(["--view", ""], env);
      // An invalid explicit value is rejected by argv validation before home resolution.
      expect(result.status).toBe(2);
      expect(result.stderr).toContain("--view requires a non-empty value");
      expect(existsSync(calls)).toBe(false);
      expect(existsSync(view)).toBe(false);

      const noView = run([], env);
      expect(noView.status).toBe(2);
      expect(noView.stderr).toContain(`HOME is ${label}`);
      expect(noView.stderr).toContain("QUOTA_VIEW_PATH");
      expect(noView.stderr).toContain("no bws call made, no file written");
      expect(existsSync(calls)).toBe(false);
      expect(existsSync(view)).toBe(false);
    }
  });

  test("explicit --view works without HOME", () => {
    const dir = tempDir();
    const bws = join(dir, "bws");
    writeFileSync(bws, "#!/bin/sh\nprintf '[]\\n'\n");
    chmodSync(bws, 0o755);
    const view = join(dir, "quota-view.md");
    writeFileSync(view, VIEW);

    const result = run(["--view", view], { BWS_BIN: bws });
    expect(result.status).toBe(0);
    expect(readFileSync(view, "utf8")).toContain("bws count-only read 2026-12-14");
    expect(resolveBitwardenViewPath(view, {})).toBe(view);
  });

  test("set HOME preserves the previous default view path", () => {
    const home = "/home/probe";
    expect(resolveBitwardenViewPath(null, { HOME: home })).toBe(defaultQuotaViewPath(home));
  });
});
