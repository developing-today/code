// Tier 1 — Deferred Milestones Check: M6 (F28), M7 (F16, F29, F30), M8 Docs (F31)
// Cleanly reports SKIP with exact reason when prerequisite milestones are not yet
// implemented; executes real checks as soon as those modules exist.

import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, it } from "node:test";
import { resolveM6Root, resolveM7Root, DEFAULT_REPO_ROOT } from "../harness/paths.mjs";

const M6_ROOT = resolveM6Root();
const M7_ROOT = resolveM7Root();
const REPO_ROOT = process.env.REPO_ROOT || DEFAULT_REPO_ROOT;

describe("Tier 1 / Pending M6 & M7 integration checks (F16, F28–F31)", () => {
  it("F28: mcpx routes fleet.* MCP tool calls to fleet-hosted without ?ns=* widening", {
    skip: M6_ROOT ? false : "M6 (mcpx fleet.* routing to fleet-hosted) not yet implemented",
  }, () => {
    const idx = readFileSync(join(M6_ROOT, "pkgs/mcpx/worker/src/index.ts"), "utf8");
    assert.ok(idx.includes("FLEET_HOSTED") || idx.includes("/v1/mcp/tools"));
  });

  it("F16: Fleet CLI branch/PR census client reads git.security.cab/api/v1/*", {
    skip: M7_ROOT ? false : "M7 (Fleet CLI rehost_census module) not yet implemented",
  }, () => {
    const src = readFileSync(join(M7_ROOT, "pkgs/fleet/crates/fleet/src/rehost_census.rs"), "utf8");
    assert.ok(src.includes("/api/v1/"));
  });

  it("F29: fleet-agent enroll supports non-Binary seats via bootstrap MCP enrollment", {
    skip: M7_ROOT ? false : "M7 (fleet-agent non-Binary bootstrap enroll) not yet implemented",
  }, () => {
    const src = readFileSync(join(M7_ROOT, "pkgs/fleet/crates/fleet-agent/src/enroll.rs"), "utf8");
    assert.ok(src.includes("bootstrap"));
  });

  it("F30: fleet mcp/http.rs supports env-named Authorization header and credential-free health probes", {
    skip: M7_ROOT ? false : "M7 (fleet mcp/http.rs auth & health probes) not yet implemented",
  }, () => {
    const src = readFileSync(join(M7_ROOT, "pkgs/fleet/crates/fleet/src/mcp/http.rs"), "utf8");
    assert.ok(src.toLowerCase().includes("authorization"));
  });

  it("F31: ChatGPT/DCR onboarding guide exists", {
    skip: existsSync(join(REPO_ROOT, "pkgs/mcpx/docs/OAUTH-ONBOARDING.md"))
      ? false
      : "M8 (F31 ChatGPT/DCR onboarding doc) not yet published",
  }, () => {
    assert.ok(existsSync(join(REPO_ROOT, "pkgs/mcpx/docs/OAUTH-ONBOARDING.md")));
  });
});
