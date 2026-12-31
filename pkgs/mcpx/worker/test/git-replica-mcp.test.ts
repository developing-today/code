import { describe, expect, it, vi } from "vitest";
import {
  GIT_REPLICA_TOOL_DEFINITIONS,
  GIT_REPLICA_TOOL_REQUIRED_SCOPES,
  handleGitReplicaToolCall,
} from "../src/git-replica-mcp";

const granted = {
  clientId: "test-client",
  ownerVerified: true,
  grantedScopes: new Set(["git:replica:read"]),
};

describe("git-replica-mcp", () => {
  it("exposes all 8 read-only git.replica.* tools under git:replica:read", () => {
    const names = GIT_REPLICA_TOOL_DEFINITIONS.map((d) => d.name);
    expect(names).toEqual([
      "git.replica.repos.list",
      "git.replica.status",
      "git.replica.refs.list",
      "git.replica.pulls.list",
      "git.replica.pulls.get",
      "git.replica.pulls.comments.list",
      "git.replica.pulls.reviews.list",
      "git.replica.pulls.checks.list",
    ]);
    for (const def of GIT_REPLICA_TOOL_DEFINITIONS) {
      expect(def.readOnly).toBe(true);
      expect(GIT_REPLICA_TOOL_REQUIRED_SCOPES[def.name]).toBe("git:replica:read");
    }
  });

  it("refuses calls without git:replica:read scope", async () => {
    const fetchSpy = vi.fn();
    const res = await handleGitReplicaToolCall(
      "git.replica.status",
      { repo: "developing-today/code" },
      {},
      { clientId: "c", ownerVerified: true, grantedScopes: new Set(["fleet:read"]) },
      fetchSpy,
    );
    expect(res.ok).toBe(false);
    if (!res.ok) {
      expect(res.status).toBe(403);
      expect(res.error).toBe("insufficient_scope");
    }
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it("validates repo and pull number arguments before fetching", async () => {
    const fetchSpy = vi.fn();
    const badRepo = await handleGitReplicaToolCall(
      "git.replica.status",
      { repo: "developing-today/*" },
      {},
      granted,
      fetchSpy,
    );
    expect(badRepo.ok).toBe(false);
    if (!badRepo.ok) expect(badRepo.status).toBe(400);

    const badNum = await handleGitReplicaToolCall(
      "git.replica.pulls.get",
      { repo: "developing-today/code", number: -1 },
      {},
      granted,
      fetchSpy,
    );
    expect(badNum.ok).toBe(false);
    if (!badNum.ok) expect(badNum.status).toBe(400);
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it("issues GET requests with redirect: manual to https://git.security.cab endpoints", async () => {
    const seenUrls: string[] = [];
    const mockFetch = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      seenUrls.push(String(input));
      expect(init?.method).toBe("GET");
      expect(init?.redirect).toBe("manual");
      return new Response(JSON.stringify({ ok: true, items: [] }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    });

    await handleGitReplicaToolCall("git.replica.repos.list", { limit: 10 }, {}, granted, mockFetch);
    await handleGitReplicaToolCall("git.replica.status", { repo: "developing-today/code" }, {}, granted, mockFetch);
    await handleGitReplicaToolCall(
      "git.replica.pulls.checks.list",
      { repo: "developing-today/code", number: 42, head_sha: "abc123" },
      {},
      granted,
      mockFetch,
    );

    expect(seenUrls).toEqual([
      "https://git.security.cab/api/v1/repos?limit=10",
      "https://git.security.cab/api/v1/developing-today/code/status",
      "https://git.security.cab/api/v1/developing-today/code/pulls/42/checks?head_sha=abc123",
    ]);
  });

  it("fails closed on invalid GIT_REPLICA_BASE and scrubs secrets from errors", async () => {
    const badBase = await handleGitReplicaToolCall(
      "git.replica.repos.list",
      {},
      { GIT_REPLICA_BASE: "ftp://invalid" },
      granted,
    );
    expect(badBase.ok).toBe(false);
    if (!badBase.ok) {
      expect(badBase.status).toBe(503);
      expect(badBase.error).toBe("git_replica_unconfigured");
    }

    const mockFetch = vi.fn(async () => new Response("oops replica-secret-xyz", { status: 500 }));
    const errRes = await handleGitReplicaToolCall(
      "git.replica.repos.list",
      {},
      { GIT_REPLICA_TOKEN: "replica-secret-xyz" },
      granted,
      mockFetch,
    );
    expect(errRes.ok).toBe(false);
    if (!errRes.ok) {
      expect(errRes.message).not.toContain("replica-secret-xyz");
      expect(errRes.message).toContain("[REDACTED]");
    }
  });
});
