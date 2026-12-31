import { describe, expect, it } from "vitest";
import {
  FLEET_SCOPES,
  FLEET_TOOL_REQUIRED_SCOPES,
  isForbiddenFleetTool,
  type FleetScope,
} from "../src/fleet-mcp.js";
import { ALL_CANONICAL_SCOPES, UPSTREAM_REGISTRY } from "../src/upstream-registry.js";

// Authoritative snapshot of all 105 fleet.* tools and required scopes from
// pkgs/fleet/hosted-worker/src/mcp-tools.ts at origin/main (034b153422).
const EXPECTED_HOSTED_FLEET_TOOLS: Readonly<Record<string, FleetScope>> = {
  // fleet:read (28)
  "fleet.enrollment.status": "fleet:read",
  "fleet.replica.repos": "fleet:read",
  "fleet.repo.branches.list": "fleet:read",
  "fleet.repo.pulls.list": "fleet:read",
  "fleet.repo.pulls.get": "fleet:read",
  "fleet.repo.pulls.diff": "fleet:read",
  "fleet.repo.pulls.comments.list": "fleet:read",
  "fleet.repo.pulls.reviews.list": "fleet:read",
  "fleet.repo.checks.list": "fleet:read",
  "fleet.repo.issues.get": "fleet:read",
  "fleet.repo.issues.list": "fleet:read",
  "fleet.repo.issues.comments.list": "fleet:read",
  "fleet.repo.issues.graph": "fleet:read",
  "fleet.repo.commits.list": "fleet:read",
  "fleet.repo.commits.get": "fleet:read",
  "fleet.repo.compare": "fleet:read",
  "fleet.repo.file.get": "fleet:read",
  "fleet.repo.tree": "fleet:read",
  "fleet.repo.metadata": "fleet:read",
  "fleet.repo.labels.list": "fleet:read",
  "fleet.repo.milestones.list": "fleet:read",
  "fleet.repo.assignees.list": "fleet:read",
  "fleet.repo.releases.list": "fleet:read",
  "fleet.repo.tags.list": "fleet:read",
  "fleet.github.search": "fleet:read",
  "fleet.github.rate_limit": "fleet:read",
  "fleet.query": "fleet:read",
  "fleet.sessions.resolve": "fleet:read",
  // fleet:pr:write (8)
  "fleet.repo.branch.create": "fleet:pr:write",
  "fleet.repo.file.put": "fleet:pr:write",
  "fleet.repo.commit.create": "fleet:pr:write",
  "fleet.repo.branch.delete": "fleet:pr:write",
  "fleet.pr.create": "fleet:pr:write",
  "fleet.pr.update": "fleet:pr:write",
  "fleet.pr.comment": "fleet:pr:write",
  "fleet.pr.review": "fleet:pr:write",
  // fleet:pr:merge (1)
  "fleet.pr.merge": "fleet:pr:merge",
  // fleet:issue:write (5)
  "fleet.issue.create": "fleet:issue:write",
  "fleet.issue.update": "fleet:issue:write",
  "fleet.issue.comment": "fleet:issue:write",
  "fleet.issue.labels.update": "fleet:issue:write",
  "fleet.issue.assignees.set": "fleet:issue:write",
  // fleet:github:admin (1)
  "fleet.repo.milestones.create": "fleet:github:admin",
  // fleet:queue (30)
  "fleet.queue.enqueue": "fleet:queue",
  "fleet.queue.claim": "fleet:queue",
  "fleet.queue.status": "fleet:queue",
  "fleet.queue.readback": "fleet:queue",
  "fleet.queue.verb": "fleet:queue",
  "fleet.queue.list": "fleet:queue",
  "fleet.queue.show": "fleet:queue",
  "fleet.queue.health": "fleet:queue",
  "fleet.queue.timeline": "fleet:queue",
  "fleet.queue.meta": "fleet:queue",
  "fleet.queue.staleness": "fleet:queue",
  "fleet.queue.needs_user": "fleet:queue",
  "fleet.queue.signal_count": "fleet:queue",
  "fleet.queue.lane_share_rows": "fleet:queue",
  "fleet.queue.outbox.list": "fleet:queue",
  "fleet.queue.outbox.metrics": "fleet:queue",
  "fleet.queue.note.list": "fleet:queue",
  "fleet.queue.note.add": "fleet:queue",
  "fleet.queue.link.list": "fleet:queue",
  "fleet.queue.link.add": "fleet:queue",
  "fleet.queue.stack.list": "fleet:queue",
  "fleet.queue.heartbeat": "fleet:queue",
  "fleet.queue.checkpoint": "fleet:queue",
  "fleet.queue.park": "fleet:queue",
  "fleet.queue.release": "fleet:queue",
  "fleet.queue.wake": "fleet:queue",
  "fleet.queue.block": "fleet:queue",
  "fleet.queue.unblock": "fleet:queue",
  "fleet.queue.fail": "fleet:queue",
  "fleet.queue.complete": "fleet:queue",
  // fleet:queue:admin (6)
  "fleet.queue.cancel": "fleet:queue:admin",
  "fleet.queue.revive": "fleet:queue:admin",
  "fleet.queue.reprioritize": "fleet:queue:admin",
  "fleet.queue.repair": "fleet:queue:admin",
  "fleet.queue.lane": "fleet:queue:admin",
  "fleet.sync.queue_github": "fleet:queue:admin",
  // fleet:secrets:meta (2)
  "fleet.secrets.list": "fleet:secrets:meta",
  "fleet.secrets.exists": "fleet:secrets:meta",
  // fleet:secrets:write (1)
  "fleet.secrets.sync": "fleet:secrets:write",
  // fleet:oidc:admin (3)
  "fleet.oidc.grants.list": "fleet:oidc:admin",
  "fleet.oidc.grants.upsert": "fleet:oidc:admin",
  "fleet.oidc.grants.delete": "fleet:oidc:admin",
  // fleet:test (9)
  "fleet.workflow.dispatch": "fleet:test",
  "fleet.test.dispatch": "fleet:test",
  "fleet.test.status": "fleet:test",
  "fleet.test.logs": "fleet:test",
  "fleet.test.artifacts.list": "fleet:test",
  "fleet.actions.workflows.list": "fleet:test",
  "fleet.actions.runs.list": "fleet:test",
  "fleet.actions.runs.rerun": "fleet:test",
  "fleet.actions.runs.cancel": "fleet:test",
  // fleet:decisions (4)
  "fleet.decisions.sets.list": "fleet:decisions",
  "fleet.decisions.sets.get": "fleet:decisions",
  "fleet.decisions.drafts.list": "fleet:decisions",
  "fleet.decisions.feed": "fleet:decisions",
  // fleet:feed (3)
  "fleet.feed.get": "fleet:feed",
  "fleet.feed.health": "fleet:feed",
  "fleet.feed.ainventory_sources": "fleet:feed",
  // fleet:bridge (3)
  "fleet.bridge.agents": "fleet:bridge",
  "fleet.bridge.messages": "fleet:bridge",
  "fleet.bridge.send": "fleet:bridge",
  // fleet:kv (1)
  "fleet.kv.pipeline": "fleet:kv",
};

describe("mcpx/worker Fleet parity and secrets allowlist", () => {
  it("allows fleet.secrets.sync and metadata-only secret tools while forbidding value-reading tools [oracle: FLEET_SECRETS_ALLOWED_TOOLS + FORBIDDEN_TOOL_PATTERNS]", () => {
    expect(isForbiddenFleetTool("fleet.secrets.list")).toBe(false);
    expect(isForbiddenFleetTool("fleet.secrets.exists")).toBe(false);
    expect(isForbiddenFleetTool("fleet.secrets.sync_status")).toBe(false);
    expect(isForbiddenFleetTool("fleet.secrets.sync")).toBe(false);

    // Value-reading / arbitrary secret tools must remain strictly forbidden.
    expect(isForbiddenFleetTool("fleet.secrets.get")).toBe(true);
    expect(isForbiddenFleetTool("fleet.secrets.export")).toBe(true);
    expect(isForbiddenFleetTool("fleet.secrets.dump")).toBe(true);
    expect(isForbiddenFleetTool("fleet.secrets.read")).toBe(true);
    expect(isForbiddenFleetTool("fleet.secrets.delete")).toBe(true);
  });

  it("UPSTREAM_REGISTRY covers all non-bridge ALL_CANONICAL_SCOPES [oracle: ALL_CANONICAL_SCOPES in upstream-registry.ts]", () => {
    const registryScopes = new Set<string>(UPSTREAM_REGISTRY.flatMap((entry) => entry.scopes));
    const expectedNonBridge = ALL_CANONICAL_SCOPES.filter((scope) => scope !== "mcpx");
    const missing = expectedNonBridge.filter((scope) => !registryScopes.has(scope));
    expect(missing).toEqual([]);

    const fleetEntry = UPSTREAM_REGISTRY.find((entry) => entry.namespace === "fleet");
    expect(fleetEntry).toBeDefined();
    expect(fleetEntry!.scopes).toContain("fleet:secrets:write");
    expect(fleetEntry!.scopes).toContain("fleet:oidc:admin");
    for (const scope of FLEET_SCOPES) {
      expect(fleetEntry!.scopes).toContain(scope);
    }
  });

  it("FLEET_TOOL_REQUIRED_SCOPES covers all 105 fleet.* tools exported by fleet-hosted mcp-tools.ts with matching scopes [oracle: pkgs/fleet/hosted-worker/src/mcp-tools.ts]", () => {
    const expectedEntries = Object.entries(EXPECTED_HOSTED_FLEET_TOOLS);
    expect(expectedEntries.length).toBe(105);

    const missing: string[] = [];
    const mismatched: Array<{ tool: string; expected: string; actual: string }> = [];
    const forbidden: string[] = [];

    for (const [tool, expectedScope] of expectedEntries) {
      const actualScope = FLEET_TOOL_REQUIRED_SCOPES[tool];
      if (actualScope === undefined) {
        missing.push(tool);
      } else if (actualScope !== expectedScope) {
        mismatched.push({ tool, expected: expectedScope, actual: actualScope });
      }
      if (isForbiddenFleetTool(tool)) {
        forbidden.push(tool);
      }
    }

    expect(missing).toEqual([]);
    expect(mismatched).toEqual([]);
    expect(forbidden).toEqual([]);
  });
});
