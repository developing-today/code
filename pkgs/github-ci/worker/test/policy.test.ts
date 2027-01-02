import { describe, expect, it } from "vitest";
import { FLEET_REPOS, buildRunRow, dedupeKey, skipReason } from "../src/policy";

const failurePayload = {
  action: "completed",
  workflow_run: {
    id: 12345,
    run_attempt: 2,
    name: "CI",
    workflow_id: 777,
    head_branch: "main",
    head_sha: "abc123",
    status: "completed",
    conclusion: "failure",
    actor: { login: "dezren39" },
    html_url: "https://github.com/x/y/actions/runs/12345",
    run_started_at: "2026-11-07T10:00:00Z",
    updated_at: "2026-11-07T10:05:00Z",
  },
  repository: { full_name: "developing-today/code" },
};

describe("fleet repos", () => {
  // Oracle: P1-11 3-org enrollment list — preserves all 8 original EF/snapshot
  // slugs and enrolls all active repos across developing-today,
  // developing-today-forks, and dezren39 while excluding non-fleet repos.
  it("covers all active repos across developing-today, developing-today-forks, and dezren39", () => {
    const expected = [
      // developing-today
      "developing-today/code",
      "developing-today/fleet",
      "developing-today/opencode",
      "developing-today/openchamber",
      "developing-today/zulip-archive",
      "developing-today/nix-cache",
      "developing-today/zettel",
      "developing-today/opencode-auto-continue",
      "developing-today/hardware-doc",
      // developing-today-forks
      "developing-today-forks/fleet",
      "developing-today-forks/openchamber",
      "developing-today-forks/opencode",
      "developing-today-forks/nix-openclaw",
      "developing-today-forks/kaneo",
      "developing-today-forks/nixpkgs-vim-extra-plugins",
      // dezren39
      "dezren39/nix",
      "dezren39/fleet",
      "dezren39/darwin-nix",
      "dezren39/hatch",
      "dezren39/dezren39",
      "dezren39/magic-nix-cache",
    ];
    for (const r of expected) {
      expect(FLEET_REPOS.has(r)).toBe(true);
    }
    expect(FLEET_REPOS.size).toBe(expected.length);
    for (const excluded of [
      "developing-today/other",
      "developing-today-forks/other",
      "dezren39/other",
      "external/repo",
    ]) {
      expect(FLEET_REPOS.has(excluded)).toBe(false);
    }
  });
});

describe("v4 ingest policy", () => {
  it("stores completed non-skipped runs only", () => {
    expect(skipReason("completed", "success")).toBeNull();
    expect(skipReason("completed", "failure")).toBeNull();
    expect(skipReason("requested", null)).toBe("not_completed");
    expect(skipReason("completed", "skipped")).toBe("skipped_conclusion");
  });
  it("dedupe key matches the Edge Function format", () => {
    expect(dedupeKey("developing-today/code", 12345, 2, "completed")).toBe(
      "github:developing-today/code:12345:2:completed",
    );
  });
  it("keeps the raw payload only for failures", () => {
    const fail = buildRunRow(failurePayload, "developing-today/code", "workflow_run", "2026-11-07T16:05:00Z");
    expect(fail.row.payload).toContain("workflow_run");
    expect(fail.row.dedupe_key).toBe("github:developing-today/code:12345:2:completed");
    const okPayload = structuredClone(failurePayload) as typeof failurePayload;
    okPayload.workflow_run.conclusion = "success";
    const ok = buildRunRow(okPayload, "developing-today/code", "workflow_run", "2026-11-07T16:05:00Z");
    expect(ok.row.payload).toBe("{}");
  });
});
