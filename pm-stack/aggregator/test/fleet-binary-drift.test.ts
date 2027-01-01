// #5760 item 2: fleet-binary drift classification. The deployed fleet
// binaries are manual flips of Nix outputs and self-report their source
// rev (`fleet version` prints "Source rev: <sha>"); nothing compares it
// against pkgs/fleet on main. The git runner is faked — these tests pin
// the honesty contract: in-sync / behind-by-N / unknown-with-reason,
// never an invented state, and no state without a parseable rev.
import { describe, expect, test } from "bun:test";
import {
  computeFleetBinaryDrift,
  FLEET_BINARY_DRIFT_STALE_MS,
  parseFleetSourceRev,
  type GitRun,
} from "../src/fleet-binary-drift.ts";

const REV = "a".repeat(40);
const MAIN = "b".repeat(40);

function fakeGit(table: Record<string, string>): GitRun {
  return async (_cwd, args) => {
    const key = args.join(" ");
    if (key in table) return table[key];
    throw new Error(`unexpected git call: ${key}`);
  };
}

function versionOutput(rev: string): string {
  return [
    `fleet 0.4.3-dev.7+g${rev.slice(0, 7)}`,
    "Build: 0.4.3-dev.7 (fleet-static)",
    `Derived version: 0.4.3-dev.7+g${rev.slice(0, 7)}`,
    `Source rev: ${rev}`,
    "Enabled capabilities: fleet-queue, fleet-secrets",
    "",
  ].join("\n");
}

describe("parseFleetSourceRev", () => {
  test("reads the Source rev line", () => {
    expect(parseFleetSourceRev(versionOutput(REV))).toBe(REV);
  });

  test("tolerates surrounding noise and blank lines", () => {
    expect(parseFleetSourceRev(`\nbuild log noise\n  Source rev: ${MAIN}  \n\nmore\n`)).toBe(MAIN);
  });

  test("no Source rev line → undefined", () => {
    expect(parseFleetSourceRev("fleet 0.1.0-dev\nEnabled capabilities: none\n")).toBeUndefined();
    expect(parseFleetSourceRev("")).toBeUndefined();
  });

  test("malformed rev → undefined (not guessed)", () => {
    expect(parseFleetSourceRev("Source rev: abc123\n")).toBeUndefined();
    expect(parseFleetSourceRev(`Source rev: ${"z".repeat(40)}\n`)).toBeUndefined();
  });
});

describe("computeFleetBinaryDrift", () => {
  test("in-sync: deployed rev is origin/main, zero drift", async () => {
    const run = fakeGit({
      "rev-parse --verify origin/main^{commit}": REV,
      "git log -1 --format=%cI origin/main": "2026-11-29T04:00:00+00:00",
    });
    const drift = await computeFleetBinaryDrift(versionOutput(REV), "/x", run);
    expect(drift.state).toBe("in-sync");
    expect(drift.sourceRev).toBe(REV);
    expect(drift.mainHead).toBe(REV);
    expect(drift.behindBy).toBe(0);
    expect(drift.driftMs).toBe(0);
    expect(drift.stale).toBe(false);
  });

  test("behind: exact count, timestamps, and threshold classification", async () => {
    const run = fakeGit({
      "rev-parse --verify origin/main^{commit}": MAIN,
      "git merge-base --is-ancestor " + REV + " origin/main": "",
      "rev-list --count " + REV + "..origin/main": "7",
      "git log -1 --format=%cI " + REV: "2026-11-29T00:00:00+00:00",
      "git log -1 --format=%cI origin/main": "2026-11-29T01:00:00+00:00",
    });
    const fresh = await computeFleetBinaryDrift(versionOutput(REV), "/x", run);
    expect(fresh.state).toBe("behind");
    expect(fresh.behindBy).toBe(7);
    expect(fresh.driftMs).toBe(3_600_000);
    expect(fresh.stale).toBe(false);

    const stale = await computeFleetBinaryDrift(versionOutput(REV), "/x", run, 1_000);
    expect(stale.stale).toBe(true);
    expect(stale.state).toBe("behind");
  });

  test("default threshold is the edition-drift-shaped six hours", () => {
    expect(FLEET_BINARY_DRIFT_STALE_MS).toBe(6 * 3_600_000);
  });

  test("unparseable version output is unknown with a reason, and no git runs", async () => {
    const run: GitRun = async () => {
      throw new Error("unexpected git call");
    };
    const drift = await computeFleetBinaryDrift(
      "fleet 0.1.0-dev\nEnabled capabilities: none\n",
      "/x",
      run,
    );
    expect(drift.state).toBe("unknown");
    expect(drift.sourceRev).toBeUndefined();
    expect(drift.reason).toContain("Source rev");
    expect(drift.stale).toBe(false);
  });

  test("unreadable origin/main is unknown with a reason", async () => {
    const run: GitRun = async () => {
      throw new Error("fatal: bad revision 'origin/main'");
    };
    const drift = await computeFleetBinaryDrift(versionOutput(REV), "/x", run);
    expect(drift.state).toBe("unknown");
    expect(drift.sourceRev).toBe(REV);
    expect(drift.reason).toContain("origin/main");
  });

  test("a rev that is not an ancestor is unknown with a reason", async () => {
    const run = fakeGit({
      "rev-parse --verify rev^{commit}": "c".repeat(40),
      "git merge-base --is-ancestor " + REV + " origin/main": null,
    });
    const drift = await computeFleetBinaryDrift(versionOutput(REV), "/x", run);
    expect(drift.state).toBe("unknown");
    expect(drift.sourceRev).toBe(REV);
    expect(drift.mainHead).toBe("c".repeat(40));
    expect(drift.reason).toContain("not an ancestor");
  });

  test("measurement failure after the ancestry check is unknown with a reason", async () => {
    const run: GitRun = async (_cwd, args) => {
      if (args.join(" ") === "rev-parse --verify origin/main^{commit}") return MAIN;
      if (args.join(" ") === `git merge-base --is-ancestor ${REV} origin/main`) return "";
      throw new Error("git rev-list --count returned junk");
    };
    const drift = await computeFleetBinaryDrift(versionOutput(REV), "/x", run);
    expect(drift.state).toBe("unknown");
    expect(drift.reason).toContain("drift measurement failed");
  });
});
